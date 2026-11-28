//! M1S24 UIA 驱动可行性 spike（限时前置门，不进生产代码路径）。
//!
//! 验证三件事，结论决定 E5（基础 computer-use）在 M1 做还是顺延 M2：
//! 1. 经 UI Automation 读取目标窗口的无障碍元素树（名称/控件类型/可否聚焦）；
//! 2. 不经 SetFocus、不模拟键鼠，后台用 ValuePattern::SetValue 写入并读回；
//! 3. 写入前后前台窗口句柄不变，证明不抢占用户鼠标/焦点。
//!
//! 关键实测教训（2026-11-23/24 首跑）：
//! - Win11 Store 版记事本是 broker 多实例模型，`spawn(notepad)` 的 pid 是无窗口启动器，
//!   真实窗口挂在另一个常驻宿主进程上，按子进程 pid 枚举窗口必然落空；
//! - 更关键：Rust std::process::Command 的 CreateProcess 语义无法激活 App Execution
//!   Alias（Store 记事本别名），确定性地不起窗口；必须走 Shell 激活（ShellExecuteExW，
//!   等价 PowerShell Start-Process）。生产 M1S25 启动 AppX/别名应用应统一走 Shell 激活，
//!   并按窗口标题/UIA 元素而非 pid 定位。
//!
//! 仅 Windows 有真实逻辑：windows crate 是 cfg(windows) target 依赖。非 Windows 平台
//! 编译为一个打印跳过提示的 no-op `main`（不是空 crate），保证三平台 CI 的
//! cargo check --all-targets 保持绿色（避免空 example 触发 E0601）。
//! 运行：`cargo run --example uia_spike`（建议经 .toolchain/cargo-msvc.bat）。

// spike 必须直接调 COM/UIA 的 unsafe FFI；workspace 默认 deny(unsafe_code)，
// 在实验目标内最小开口，每条 unsafe 就近注释 SAFETY（纪律同 ipc/hotkey.rs）。
#[cfg(windows)]
#[allow(unsafe_code)]
mod platform {

    use std::mem::size_of;
    use std::time::Duration;

    use windows::core::{Interface, BOOL, BSTR, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationValuePattern,
        TreeScope_Subtree, UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_ValuePatternId,
    };
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SW_SHOWNORMAL, WM_CLOSE,
    };

    /// 轮询窗口就绪的总时长与间隔（broker 宿主冷启动可能慢于固定 sleep）。
    const LOCATE_ATTEMPTS: u32 = 40;
    const LOCATE_INTERVAL_MS: u64 = 250;

    /// 一个可见顶层窗口的枚举快照。
    struct WindowInfo {
        hwnd: HWND,
        pid: u32,
        title: String,
    }

    /// 标题命中记事本（Win11 Store 版标题形如 “无标题 - Notepad”，CreateProcess 路径下是纯中文“记事本”）。
    fn is_notepad_title(title: &str) -> bool {
        let lowered = title.to_lowercase();
        lowered.contains("notepad") || lowered.contains("记事本")
    }

    /// 把 &str 转 NUL 结尾的 UTF-16 宽串并包成 PCWSTR（返回 Vec 保活，调用方须让其活过 FFI）。
    fn wide_z(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// EnumWindows 回调：把可见顶层窗收集进 LPARAM 指向的 Vec。
    /// 返回 TRUE(1) 继续枚举。
    unsafe extern "system" fn enum_collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam 在 enum_visible_windows 内指向本调用独占的 Box<Vec>，枚举期间有效。
        let collected = &mut *(lparam.0 as *mut Vec<WindowInfo>);
        if unsafe { IsWindowVisible(hwnd) }.as_bool() {
            let mut pid: u32 = 0;
            // SAFETY: 传可变 u32 地址接进程 id，Win32 写入 4 字节，指针有效。
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid as *mut u32)) };
            collected.push(WindowInfo {
                hwnd,
                pid,
                title: window_text(hwnd),
            });
        }
        BOOL(1)
    }

    /// 读窗口标题（先取长度再按长度缓冲，避免固定 256 截断）。
    fn window_text(hwnd: HWND) -> String {
        // SAFETY: 纯只读 Win32 调用，hwnd 来自 EnumWindows 仍在枚举回调内有效。
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return String::new();
        }
        let mut buffer = vec![0u16; len as usize + 1];
        // SAFETY: 缓冲长度 >= len+1，GetWindowTextW 最多写 len 个字符加 NUL。
        let copied = unsafe { GetWindowTextW(hwnd, &mut buffer) };
        String::from_utf16_lossy(&buffer[..copied.max(0) as usize])
    }

    /// 枚举当前全部可见顶层窗口。
    fn enum_visible_windows() -> Vec<WindowInfo> {
        let collected: Box<Vec<WindowInfo>> = Box::default();
        // SAFETY: 回调与本线程同步执行，把 Box 内容地址经 LPARAM 传出，枚举结束前不释放。
        let result = unsafe {
            EnumWindows(
                Some(enum_collect),
                LPARAM(&*collected as *const Vec<WindowInfo> as isize),
            )
        };
        if let Err(err) = result {
            eprintln!("[warn] EnumWindows 失败：{err}");
        }
        *collected
    }

    /// 经 Shell 激活启动记事本（Store 别名必须走 Shell，CreateProcess 不起窗口）。
    /// 返回 NOCLOSEPROCESS 句柄（broker 下可能为空 HANDLE，调用方据此降级）。
    fn launch_notepad() -> windows::core::Result<HANDLE> {
        let file = wide_z("notepad.exe");
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: 宽串在本函数栈上保活到调用返回；hwnd/verb/params/directory 留空走默认 Shell 激活。
        info.lpFile = PCWSTR(file.as_ptr());
        unsafe { ShellExecuteExW(&mut info) }?;
        Ok(info.hProcess)
    }

    /// 在当前可见顶层窗里找一个记事本窗口（附加模式用）。
    fn find_existing_notepad() -> Option<WindowInfo> {
        enum_visible_windows()
            .into_iter()
            .find(|w| is_notepad_title(&w.title))
    }

    /// 轮询等待一个标题命中记事本、且不属于启动前既有窗口的新顶层窗。
    fn locate_new_notepad(preexisting_hwnds: &[isize]) -> Option<WindowInfo> {
        for attempt in 1..=LOCATE_ATTEMPTS {
            for info in enum_visible_windows() {
                let raw = info.hwnd.0 as isize;
                if is_notepad_title(&info.title) && !preexisting_hwnds.contains(&raw) {
                    println!(
                        "[ok] 第 {attempt} 次轮询定位到新记事本窗口 HWND={raw} pid={} title={:?}",
                        info.pid, info.title
                    );
                    return Some(info);
                }
            }
            std::thread::sleep(Duration::from_millis(LOCATE_INTERVAL_MS));
        }
        None
    }

    /// 关闭受控窗口，绝不误杀用户既有记事本：
    /// - 窗口宿主 pid 是本次新出现的进程 → TerminateProcess 精确结束（broker 宿主）；
    /// - 宿主 pid 在启动前已存在（broker 复用了用户的常驻宿主）→ 只对目标 hwnd 发 WM_CLOSE。
    fn close_target_window(target: &WindowInfo, preexisting_pids: &[u32]) {
        if preexisting_pids.contains(&target.pid) {
            println!(
                "[cleanup] 宿主 pid={} 为启动前既有进程，仅对目标窗口发 WM_CLOSE",
                target.pid
            );
            // SAFETY: 异步消息不保证处理结果，失败只记录不 panic。
            if let Err(err) =
                unsafe { PostMessageW(Some(target.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }
            {
                eprintln!("[warn] WM_CLOSE 失败：{err}");
            }
            return;
        }

        println!(
            "[cleanup] 宿主 pid={} 为本次新进程，OpenProcess+TerminateProcess 精确回收",
            target.pid
        );
        // SAFETY: 仅申请 PROCESS_TERMINATE 最小权限；句柄在函数结束 drop 关闭。
        let handle = unsafe { OpenProcess(PROCESS_TERMINATE, false, target.pid) };
        match handle {
            Ok(handle) => {
                // SAFETY: 句柄以 TERMINATE 权限打开，目标是本次 spike 拉起的宿主进程。
                if let Err(err) = unsafe { TerminateProcess(handle, 0) } {
                    eprintln!("[warn] TerminateProcess 失败：{err}");
                }
            }
            Err(err) => eprintln!("[warn] OpenProcess 失败，回退 WM_CLOSE：{err}"),
        }
    }

    pub fn main() -> windows::core::Result<()> {
        println!("== M1S24 UIA spike ==");

        // 0) 启动前快照：所有可见顶层窗的 hwnd，以及既有记事本宿主 pid（清理保护用）。
        let before = enum_visible_windows();
        let preexisting_hwnds: Vec<isize> = before.iter().map(|w| w.hwnd.0 as isize).collect();
        let preexisting_notepad_pids: Vec<u32> = before
            .iter()
            .filter(|w| is_notepad_title(&w.title))
            .map(|w| w.pid)
            .collect();
        println!(
            "[ok] 启动前快照：{} 个可见窗口，既有记事本宿主 pid={preexisting_notepad_pids:?}",
            before.len()
        );

        // 模式 A（附加，推荐且本沙箱可验证）：已存在记事本窗口则直接 attach，不自行启动。
        // 这同时贴近生产 M1S25 的真实语义——对“用户/系统已打开的窗口”做后台自动化，
        // 也绕开 DSH 沙箱作业对象内 AppX 别名激活被隔离、cargo run 子进程不起窗的环境限制。
        if let Some(existing) = find_existing_notepad() {
            println!(
                "[ok] 附加模式：复用已存在记事本窗口 HWND={:?} pid={} title={:?}",
                existing.hwnd.0, existing.pid, existing.title
            );
            // SAFETY: 本线程此前未初始化 COM；STA 是 UIA Provider/Client 的硬性要求。
            let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let result = init.ok().and_then(|()| run_uia(existing.hwnd));
            unsafe { CoUninitialize() };
            // 外部启动的窗口绝不用 TerminateProcess；仅发温和 WM_CLOSE（空记事本无未保存提示）。
            println!("[cleanup] 附加模式：对外部窗口仅发 WM_CLOSE，不结束进程");
            if let Err(err) =
                unsafe { PostMessageW(Some(existing.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }
            {
                eprintln!("[warn] WM_CLOSE 失败：{err}");
            }
            return result;
        }

        // 模式 B（自启动，交互桌面/CI 真机环境）：经 Shell 激活，CreateProcess 对 Store 别名确定性失败。
        // 1) 经 Shell 激活启动记事本（CreateProcess 对 Store 别名确定性失败）。
        //    不依赖返回 pid 定位窗口：真实窗口可能归另一 broker 宿主进程。
        let shell_process = match launch_notepad() {
            Ok(handle) => {
                println!(
                    "[ok] ShellExecuteExW 激活记事本（NOCLOSEPROCESS 句柄有效={})",
                    !handle.is_invalid()
                );
                Some(handle)
            }
            Err(err) => {
                println!("[no-go] ShellExecuteExW 启动记事本失败：{err}");
                return Err(err);
            }
        };

        // COM 在定位成功后才初始化；任何路径都必须走到末尾的句柄/窗口回收，故不用 `?` 提前返回。
        let located = locate_new_notepad(&preexisting_hwnds);
        let result = match located {
            Some(target) => {
                // SAFETY: 本线程此前未初始化 COM；STA 是 UIA Provider/Client 的硬性要求。
                // S_FALSE（已初始化）按可接受处理，退出时配对 CoUninitialize。
                let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                let run = init.ok().and_then(|()| run_uia(target.hwnd));
                unsafe { CoUninitialize() };
                close_target_window(&target, &preexisting_notepad_pids);
                run
            }
            None => {
                println!("[no-go] 轮询超时未发现新的记事本窗口，dump 当前可见窗口供诊断：");
                for info in enum_visible_windows() {
                    println!(
                        "  - hwnd={:?} pid={} title={:?}",
                        info.hwnd.0, info.pid, info.title
                    );
                }
                Ok(())
            }
        };

        // Shell 句柄仅 CloseHandle，绝不用它 Terminate（broker 下可能指向共享宿主）。
        if let Some(handle) = shell_process {
            if !handle.is_invalid() {
                // SAFETY: 句柄由 ShellExecuteExW 以 NOCLOSEPROCESS 交还本进程，关闭不影响目标运行。
                if let Err(err) = unsafe { CloseHandle(handle) } {
                    eprintln!("[warn] CloseHandle 失败：{err}");
                }
            }
        }
        result
    }

    fn run_uia(hwnd: HWND) -> windows::core::Result<()> {
        // SAFETY: COM 已在本线程 STA 初始化；CUIAutomation 是系统注册的本地服务器 CLSID，
        // 无聚合对象、CLSCTX_ALL 取进程内/本地任一可用上下文。
        let automation: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL) }?;
        println!("[ok] CoCreateInstance(CUIAutomation) -> IUIAutomation");

        // SAFETY: hwnd 来自轮询定位且仍存活的窗口；ElementFromHandle 不接管所有权。
        let root: IUIAutomationElement = unsafe { automation.ElementFromHandle(hwnd) }?;
        let root_name = unsafe { root.CurrentName() }?.to_string();
        println!("[ok] ElementFromHandle 根元素名称 = {root_name:?}");

        // 2) 读子树：TrueCondition 全量取回，Rust 侧按控件类型过滤（绕开 VARIANT 条件构造）。
        let condition = unsafe { automation.CreateTrueCondition() }?;
        let all = unsafe { root.FindAll(TreeScope_Subtree, &condition) }?;
        let count = unsafe { all.Length() }?;
        println!("[ok] FindAll(Subtree, TrueCondition) 元素数 = {count}");

        let mut printed = 0;
        let mut edit: Option<IUIAutomationElement> = None;
        for i in 0..count {
            // SAFETY: i 来自 0..Length，索引在数组范围内。
            let element = unsafe { all.GetElement(i) }?;
            let control_type = unsafe { element.CurrentControlType() }?;
            let name = unsafe { element.CurrentName() }?.to_string();
            let focusable = unsafe { element.CurrentIsKeyboardFocusable() }?.as_bool();
            if printed < 8 {
                println!(
                    "  - [{i}] type={} name={name:?} focusable={focusable}",
                    control_type.0
                );
                printed += 1;
            }
            // 新版记事本编辑区可能报 Edit(50004) 或 Document(50030)，两者都尝试 ValuePattern。
            if (control_type == UIA_EditControlTypeId || control_type == UIA_DocumentControlTypeId)
                && edit.is_none()
            {
                edit = Some(element);
            }
        }

        let Some(edit) = edit else {
            println!("[no-go] 子树未发现 Edit/Document 控件，无法验证后台 SetValue");
            return Ok(());
        };
        let edit_name = unsafe { edit.CurrentName() }?.to_string();
        println!("[ok] 选定可写控件 name={edit_name:?}");

        // 3) 取 ValuePattern（不经 SetFocus）。
        let pattern_unknown = unsafe { edit.GetCurrentPattern(UIA_ValuePatternId) }?;
        let value_pattern: IUIAutomationValuePattern = match pattern_unknown.cast() {
            Ok(p) => p,
            Err(_) => {
                println!(
                "[no-go] 该控件不支持 ValuePattern（可能仅 TextPattern），后台 SetValue 路径不通"
            );
                return Ok(());
            }
        };
        let before = unsafe { value_pattern.CurrentValue() }?.to_string();
        println!("[ok] GetCurrentPattern(ValuePattern) 成功，写入前值 = {before:?}");

        // 4) 焦点不抢占证据：记录前台窗口，后台写入，再读前台窗口与控件值。
        let fg_before = unsafe { GetForegroundWindow() };
        let marker = "Merak M1S24 UIA background write";
        // BSTR 实现 From<&str>；&BSTR 实现 Param<PCWSTR>，由 SetValue 内部转 PCWSTR。
        let marker_bstr = BSTR::from(marker);
        unsafe { value_pattern.SetValue(&marker_bstr) }?;
        let after_value = unsafe { value_pattern.CurrentValue() }?.to_string();
        let fg_after = unsafe { GetForegroundWindow() };

        let focus_unchanged = fg_before.0 == fg_after.0;
        let value_written = after_value == marker;
        println!(
            "--- 焦点证据：前台 HWND 写入前={:?} 写入后={:?}（不变={focus_unchanged}）",
            fg_before.0, fg_after.0
        );
        println!("--- 回读值 = {after_value:?}（写入成功={value_written}）");

        if focus_unchanged && value_written {
            println!("[GO] UIA 元素树可读 + 后台 ValuePattern 写入可回读 + 前台焦点未被抢占");
        } else {
            println!("[no-go] focus_unchanged={focus_unchanged} value_written={value_written}");
        }
        Ok(())
    }
}

// 双平台根入口：Windows 委托 platform 模块，非 Windows 提供 no-op main 避免空 crate（E0601）。
fn main() {
    #[cfg(windows)]
    {
        if let Err(err) = platform::main() {
            eprintln!("[error] uia_spike failed: {err}");
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    {
        println!("uia_spike is Windows-only; skipped on this platform.");
    }
}
