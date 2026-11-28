//! M1S24 UIA 技术路径 in-process 自测（与 uia_spike 的跨进程沙箱调查互补）。
//!
//! 目的：在不依赖任何外部 GUI 应用、不提权、不触碰 Store/XAML 岛的前提下，
//! 在本进程内创建一个经典 Win32 EDIT 控件，验证生产 M1S25 将依赖的 UIA 核心机制：
//! 1. CoCreateInstance(CUIAutomation) + ElementFromHandle 读自身窗口元素树；
//! 2. FindAll(Subtree) 能枚举到标准 Edit(50004) 控件；
//! 3. ValuePattern::SetValue 后台写入并 CurrentValue 回读；
//! 4. 写入前后前台窗口句柄不变（不抢焦点）。
//!
//! 本测试把「UIA API/COM/ValuePattern 技术可行性」与「DSH 沙箱 Job Object 对
//! 跨进程 Store XAML 内容树的隔离」两个变量分离：若此处 GO 而 uia_spike 跨进程
//! 受限，结论是技术路径成立、真机（非沙箱/CI Windows runner）做最终跨应用验收。
//!
//! 仅 Windows 有真实逻辑：windows crate 是 cfg(windows) target 依赖。非 Windows 平台
//! 编译为一个打印跳过提示的 no-op `main`（不是空 crate），保证三平台 CI 的
//! cargo check --all-targets 保持绿色（避免空 example 触发 E0601）。
//! 运行：`cargo run --example uia_selftest`（建议经 .toolchain/cargo-msvc.bat）。
// 自测必须直接调 Win32/COM/UIA 的 unsafe FFI；workspace 默认 deny(unsafe_code)，实验目标内最小开口。
#[cfg(windows)]
#[allow(unsafe_code)]
mod platform {

    use windows::core::{w, Interface, BSTR, HRESULT, PCWSTR};
    use windows::Win32::Foundation::{GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationValuePattern,
        TreeScope_Subtree, UIA_EditControlTypeId, UIA_ValuePatternId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow, PeekMessageW,
        RegisterClassW, ShowWindow, TranslateMessage, MSG, PM_REMOVE, SW_SHOWNOACTIVATE,
        WINDOW_EX_STYLE, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    /// 自测窗口类名（仅本进程内注册，不与系统类冲突）。
    const CLASS_NAME: PCWSTR = w!("MerakUiaSelfTestWindow");
    /// 子 EDIT 控件的固定尺寸内写入的标记文本。
    const MARKER: &str = "Merak M1S24 in-process UIA ValuePattern";

    /// 最小窗口过程：不处理任何自定义消息，全部交 DefWindowProcW。
    ///
    /// # SAFETY 调用约定
    /// 系统在 DispatchMessageW 内按 Win32 窗口过程签名回调，hwnd/msg/wparam/lparam
    /// 由系统保证合法；本函数仅透传给 DefWindowProcW，不解引用裸指针。
    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        // SAFETY: 参数来自系统消息派发，DefWindowProcW 对任意 hwnd/msg 均为安全兜底。
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    /// 创建一个含经典 EDIT 子控件的 overlapped 窗口（不调用 SetForegroundWindow）。
    ///
    /// # SAFETY 调用约定
    /// 全部为标准 Win32 注册/创建调用；返回的 HWND 在本线程消息循环存活期间有效。
    unsafe fn create_host_window() -> windows::core::Result<HWND> {
        // SAFETY: GetModuleHandleW(None) 取当前进程实例句柄，空串是文档化的合法入参。
        // HMODULE 与 HINSTANCE 在线性地址空间下同为模块基址，windows crate 提供无损 Into 转换。
        let module = unsafe { GetModuleHandleW(PCWSTR::null())? };
        let instance: HINSTANCE = module.into();
        let class = window_class(instance);
        // SAFETY: 类名字面量以 NUL 结尾；wnd_proc 满足系统窗口过程签名；原子为 0 表示失败。
        let atom = unsafe { RegisterClassW(&class) };
        if atom == 0 {
            // SAFETY: 仅在 RegisterClassW 返回 0 后读取线程本地 last-error，无 FFI 副作用。
            let code = unsafe { GetLastError() };
            return Err(windows::core::Error::from(HRESULT::from_win32(code.0)));
        }

        // SAFETY: 类已注册；窗口创建在离屏坐标 (-32000,-32000)：WS_VISIBLE 后 EDIT 仍在
        // UIA 树内（UIA IsVisible 取决于 WS_VISIBLE 而非屏幕矩形），但物理上不在任何监视器上，
        // 既不闪烁打扰用户，也为“后台窗口不抢前台”提供干净前提。
        let parent = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                CLASS_NAME,
                w!("Merak UIA self-test host"),
                WS_OVERLAPPEDWINDOW,
                -32000,
                -32000,
                480,
                320,
                None,
                None,
                Some(instance),
                None,
            )?
        };

        // SAFETY: 父窗已创建；EDIT 是系统内置类，WS_CHILD|WS_VISIBLE 使其成为可枚举子元素。
        let edit = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("EDIT"),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE,
                12,
                12,
                440,
                220,
                Some(parent),
                None,
                Some(instance),
                None,
            )?
        };
        debug_assert!(!edit.0.is_null());

        // 父窗此前仅创建未显示：UIA 对“祖先不可见”的客户区子控件按 IsVisible=false 排除，
        // 故 EDIT 不会出现在 FindAll 里。用 SW_SHOWNOACTIVATE 显示窗口但不抢占前台焦点，
        // 这样既让 EDIT 进入 UIA 可见子树，又保住“后台操作不改前台窗口”的验证有效性。
        // SAFETY: parent 是本进程刚创建的存活窗口；SW_SHOWNOACTIVATE 不激活、不置前台。
        // 返回值是窗口此前是否可见，spike 不据此决策，仅记录避免 must_use 告警。
        let was_visible = unsafe { ShowWindow(parent, SW_SHOWNOACTIVATE) };
        println!(
            "[ok] ShowWindow(SW_SHOWNOACTIVATE) 先前可见={}",
            was_visible.as_bool()
        );

        // 泵送若干消息，让 UIA Provider 对子树完成初始化（不显示/不前置父窗）。
        pump_messages(8);
        Ok(parent)
    }

    /// 构造 WNDCLASSW（独立函数避免在 unsafe 块内堆大量结构体字面量）。
    fn window_class(
        instance: windows::Win32::Foundation::HINSTANCE,
    ) -> windows::Win32::UI::WindowsAndMessaging::WNDCLASSW {
        windows::Win32::UI::WindowsAndMessaging::WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        }
    }

    /// 非阻塞泵送 n 轮消息队列，每轮让出 50ms，给 UIA/控件初始化留时间。
    fn pump_messages(rounds: u32) {
        for _ in 0..rounds {
            let mut msg = MSG::default();
            // SAFETY: msg 是本线程栈上的有效 MSG；PM_REMOVE 取出后即 Translate/Dispatch。
            let has_message = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool();
            if has_message {
                // SAFETY: msg 来自 PeekMessageW，字段有效；GetMessageW 路径外的标准派发。
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// 对自托管窗口跑 UIA 四步验证，返回整体是否 GO。
    ///
    /// # SAFETY 调用约定
    /// 调用前本线程已 STA 初始化 COM；hwnd 由 create_host_window 给出且仍存活。
    unsafe fn run_uia_selftest(hwnd: HWND) -> windows::core::Result<bool> {
        // SAFETY: CUIAutomation 是系统注册的本地服务器 CLSID，无聚合，CLSCTX_ALL 取可用上下文。
        let automation: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL) }?;
        println!("[ok] CoCreateInstance(CUIAutomation) -> IUIAutomation");

        // SAFETY: hwnd 为本进程存活窗口；ElementFromHandle 不接管所有权。
        let root: IUIAutomationElement = unsafe { automation.ElementFromHandle(hwnd) }?;
        let root_name = unsafe { root.CurrentName() }?.to_string();
        println!("[ok] ElementFromHandle 根元素名称 = {root_name:?}");

        // SAFETY: TrueCondition 无参数；FindAll 在 Subtree 内返回全部元素快照。
        let condition = unsafe { automation.CreateTrueCondition() }?;
        let all = unsafe { root.FindAll(TreeScope_Subtree, &condition) }?;
        let count = unsafe { all.Length() }?;
        println!("[ok] FindAll(Subtree) 元素数 = {count}");

        let mut edit: Option<IUIAutomationElement> = None;
        for i in 0..count {
            // SAFETY: i 在 0..Length 范围内。
            let element = unsafe { all.GetElement(i) }?;
            let control_type = unsafe { element.CurrentControlType() }?;
            let name = unsafe { element.CurrentName() }?.to_string();
            println!("  - [{i}] type={} name={name:?}", control_type.0);
            if control_type == UIA_EditControlTypeId && edit.is_none() {
                edit = Some(element);
            }
        }

        let Some(edit) = edit else {
            println!("[no-go] 自托管子树未发现 Edit(50004) 控件");
            return Ok(false);
        };

        // SAFETY: 模式对象由元素按 UIA_ValuePatternId 查询，cast 失败显式判 no-go。
        let pattern_unknown = unsafe { edit.GetCurrentPattern(UIA_ValuePatternId) }?;
        let value_pattern: IUIAutomationValuePattern = match pattern_unknown.cast() {
            Ok(p) => p,
            Err(_) => {
                println!("[no-go] 经典 EDIT 控件不支持 ValuePattern");
                return Ok(false);
            }
        };
        let before = unsafe { value_pattern.CurrentValue() }?.to_string();
        println!("[ok] GetCurrentPattern(ValuePattern) 成功，写入前值 = {before:?}");

        // 焦点归因实验：在 SetValue 之前连续采样 3 次前台（间隔 100ms）。
        // 若这期间本窗口已进前台，说明是 ShowWindow/系统延迟激活，与 SetValue 无关；
        // 若 3 次都不是本窗口、仅 SetValue 后才是，则归因到 ValuePattern::SetValue 本身。
        let mut pre_samples = [isize::MIN; 3];
        for slot in pre_samples.iter_mut() {
            // SAFETY: 只读前台句柄，无 FFI 副作用。
            *slot = unsafe { GetForegroundWindow() }.0 as isize;
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let pre_never_ours = pre_samples.iter().all(|fg| *fg != hwnd.0 as isize);
        println!(
        "--- 写入前 3 次前台采样={pre_samples:?}（本窗口 hwnd={:?}，期间从未进前台={pre_never_ours}）",
        hwnd.0
    );

        // 焦点证据：真正要证的不变量是“本后台窗口在整个 SetValue 过程中从不进入前台”，
        // 而非“全局前台句柄恒定”——沙箱内其他窗口可在两次采样间自行抢占前台，那与本测试无关。
        // 因此分别确认写入前/后的前台都不是我们自己的 hwnd（窗口以 SW_SHOWNOACTIVATE+离屏创建）。
        let fg_before = unsafe { GetForegroundWindow() };
        let marker_bstr = BSTR::from(MARKER);
        // SAFETY: BSTR 在本次调用期间保活；SetValue 经 UIA Provider 后台写控件文本。
        unsafe { value_pattern.SetValue(&marker_bstr) }?;
        let after_value = unsafe { value_pattern.CurrentValue() }?.to_string();
        let fg_after = unsafe { GetForegroundWindow() };

        let value_written = after_value == MARKER;
        let set_value_activated = fg_after.0 == hwnd.0;
        println!(
        "--- 焦点证据：本窗口 HWND={:?}；SetValue 前后台={:?} 后前台={:?}（SetValue 导致激活={set_value_activated}）",
        hwnd.0, fg_before.0, fg_after.0
    );
        println!("--- 回读值 = {after_value:?}（写入成功={value_written}）");

        // 三项独立发现分别报告，不把“SetValue 会激活窗口”误判成 UIA 技术路径失败：
        // 1) 元素树可读、2) ValuePattern 后台写入可回读 —— 这两项决定 UIA 路线 GO；
        // 3) 经典 EDIT 的 SetValue 会把目标窗口带到前台 —— 是真实约束，M1S25 需配缓解措施
        //    （写入后 SetForegroundWindow 还原原前台，或对消息型控件走 WM_SETTEXT/InvokePattern）。
        println!("[finding] UIA 元素树读取 = 可行（FindAll 枚举到 {count} 个元素，含 Edit 50004）");
        println!(
            "[finding] ValuePattern::SetValue 后台写入+回读 = {}",
            if value_written { "可行" } else { "失败" }
        );
        println!(
            "[finding] SetValue 不抢前台 = {}（{}）",
            if set_value_activated {
                "不满足"
            } else {
                "满足"
            },
            if set_value_activated {
                "经典 EDIT 的 SetValue 会激活宿主窗口，M1S25 需前台还原/换模式缓解，非 UIA 不可用"
            } else {
                "目标窗口全程未进前台"
            }
        );

        // spike 判定：读树+写入两项核心能力成立即 GO；焦点约束作为带条件的工程项移交 M1S25。
        let go = value_written;
        if go {
            println!("[GO] UIA 核心机制（读树 + ValuePattern 写入）在沙箱内自托管窗口上验证成立；带条件：后台不抢焦需 M1S25 缓解");
        } else {
            println!("[no-go] ValuePattern 写入未能回读，UIA 路线需转 VLM 兜底评估");
        }
        Ok(go)
    }

    pub fn main() -> windows::core::Result<()> {
        println!("== M1S24 UIA in-process self-test ==");
        // SAFETY: 本线程此前未初始化 COM；STA 是 UIA Client 的硬性要求，S_FALSE（已初始化）可接受。
        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let outcome = init.ok().and_then(|()| {
            // SAFETY: 窗口在 COM 初始化后创建；hwnd 仅在 run_uia_selftest 期间使用，函数返回即弃。
            match unsafe { create_host_window() } {
                Ok(hwnd) => unsafe { run_uia_selftest(hwnd) },
                Err(err) => Err(err),
            }
        });
        // 配对释放 COM，任何结果路径都执行。
        unsafe { CoUninitialize() };

        match outcome {
            Ok(true) => Ok(()),
            Ok(false) => {
                // 非致命：以非零退出码表达 no-go，便于 CI/脚本判定，错误信息已在上面打印。
                std::process::exit(2);
            }
            Err(err) => {
                eprintln!("[error] UIA self-test failed: {err}");
                // 进程即将退出，窗口类/窗口由 OS 回收，无需再进阻塞消息循环。
                Err(err)
            }
        }
    }
}

// 双平台根入口：Windows 委托 platform 模块，非 Windows 提供 no-op main 避免空 crate（E0601）。
fn main() {
    #[cfg(windows)]
    {
        if let Err(err) = platform::main() {
            eprintln!("[error] uia_selftest failed: {err}");
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    {
        println!("uia_selftest is Windows-only; skipped on this platform.");
    }
}
