//! M1S28 受控跨应用 computer-use 演示（in-process 可执行版）。
//!
//! 平台无关的演示编排（`run_demo`/`DemoPlan`/`DemoObserver`）在 `core::computeruse::demo`
//! 并有确定性单测覆盖；本 example 把它接到真实 UIA 执行器（M1S25 `WindowsUiaExecutor`），
//! 在本进程自托管的 Win32 窗口里模拟 Top7 场景#3 的两个目标：
//! 1. 「记事本」EDIT：后台 `InputText` 写入（动作前记检查点）；
//! 2. 「浏览器」BUTTON：后台 `Invoke` 触发（硬暂停，过审批闸）。
//!
//! 两个逻辑控件放在同一宿主窗口下，使单个 `for_window(hwnd)` 执行器的子树能同时命中
//! `control_type=edit` 与 `control_type=button`；`DemoApp` 仅作元数据、不参与路由。
//! 真机跨应用（各自独立 HWND/进程）的装配与 GUI 录屏在非沙箱 Windows/CI 验收，
//! DSH Job Object 沙箱内跨进程 UIA 树不可见（ADR-0028），不在此 example 虚构系统证据。
//!
//! 仅 Windows 有真实逻辑：windows crate 是 cfg(windows) target 依赖。非 Windows 平台
//! 编译为一个打印跳过提示的 no-op `main`（不是空 crate），保证三平台 CI 的
//! cargo check --all-targets 保持绿色（避免空 example 触发 E0601）。
//! 运行：`cargo run --example computeruse_demo`（建议经 .toolchain/cargo-msvc.bat）。
// 演示必须直接调 Win32/COM 的 unsafe FFI 建宿主窗口；workspace 默认 deny(unsafe_code)，实验目标内最小开口。
#[cfg(windows)]
#[allow(unsafe_code)]
mod platform {

    use std::sync::Arc;

    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, PeekMessageW, RegisterClassW,
        ShowWindow, TranslateMessage, MSG, PM_REMOVE, SW_SHOWNOACTIVATE, WINDOW_EX_STYLE, WS_CHILD,
        WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    use merak::core::audit::AuditStore;
    use merak::core::computeruse::{
        run_demo, AlwaysAllow, DemoObserver, DemoPlan, DemoReport, IsolationLevel,
        MemoryCheckpointRecorder, SandboxPolicy, WindowsUiaExecutor,
    };
    use merak::core::eventbus::EventBus;
    use merak::core::storage::Db;
    use merak::core::timeline::TimelineEmitter;

    /// 演示宿主窗口类名（仅本进程内注册，不与系统类冲突）。
    const CLASS_NAME: PCWSTR = w!("MerakComputerUseDemoWindow");
    /// 演示归属的逻辑会话 id（timeline/审计的 session_id）。
    const SESSION_ID: &str = "demo-session-top7-3";

    /// 一次性临时 sqlite 句柄：Drop 时删除整个临时目录，避免演示污染真实数据目录。
    struct TempDb {
        dir: std::path::PathBuf,
        db: Arc<Db>,
    }

    impl TempDb {
        fn new() -> windows::core::Result<Self> {
            let pid = std::process::id();
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!("merak-computeruse-demo-{pid}-{nanos}"));
            std::fs::create_dir_all(&dir).map_err(|err| {
                windows::core::Error::from(windows::core::HRESULT::from_win32(
                    err.raw_os_error().unwrap_or(1) as u32,
                ))
            })?;
            let db = Db::open(dir.join("demo.sqlite"))
                .expect("temp sqlite opens and migrates to latest schema");
            Ok(Self {
                dir,
                db: Arc::new(db),
            })
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            // 清理失败不 panic（演示进程即将退出），仅尽力删除。
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// 最小窗口过程：不处理自定义消息，全部交 DefWindowProcW。
    ///
    /// # SAFETY 调用约定
    /// 系统在 DispatchMessageW 内按 Win32 窗口过程签名回调，参数由系统保证合法；本函数仅透传。
    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        // SAFETY: 参数来自系统消息派发，DefWindowProcW 对任意 hwnd/msg 均为安全兜底。
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    /// 构造 WNDCLASSW（独立函数避免在 unsafe 块内堆大量结构体字面量）。
    fn window_class(instance: HINSTANCE) -> windows::Win32::UI::WindowsAndMessaging::WNDCLASSW {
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
            // SAFETY: msg 是本线程栈上有效 MSG；PM_REMOVE 取出后即 Translate/Dispatch。
            let has_message = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool();
            if has_message {
                // SAFETY: msg 来自 PeekMessageW，字段有效。
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// 创建含经典 EDIT（模拟记事本）与 BUTTON（模拟浏览器）两个子控件的离屏宿主窗口。
    ///
    /// # SAFETY 调用约定
    /// 全部为标准 Win32 注册/创建调用；返回 HWND 在本线程消息循环存活期间有效。
    /// 窗口建在离屏坐标 (-32000,-32000) 并以 SW_SHOWNOACTIVATE 显示：WS_VISIBLE 保证子控件
    /// 进入 UIA 可见子树，同时物理上不在任何监视器、不抢前台焦点。
    unsafe fn create_host_window() -> windows::core::Result<HWND> {
        // SAFETY: GetModuleHandleW(None) 取当前进程实例句柄；HMODULE→HINSTANCE 无损转换。
        let module = unsafe { GetModuleHandleW(PCWSTR::null())? };
        let instance: HINSTANCE = module.into();
        let class = window_class(instance);

        // SAFETY: 类名 NUL 结尾、wnd_proc 满足系统签名；原子 0 表示失败，读 last-error 上抛。
        let atom = unsafe { RegisterClassW(&class) };
        if atom == 0 {
            let code = unsafe { GetLastError() };
            return Err(windows::core::Error::from(
                windows::core::HRESULT::from_win32(code.0),
            ));
        }

        // SAFETY: 类已注册；离屏 overlapped 父窗，WS_VISIBLE 后子控件仍在 UIA 树内但不闪烁。
        let parent = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                CLASS_NAME,
                w!("Merak controlled computer-use demo host"),
                WS_OVERLAPPEDWINDOW,
                -32000,
                -32000,
                520,
                360,
                None,
                None,
                Some(instance),
                None,
            )?
        };

        // SAFETY: EDIT 是系统内置类，WS_CHILD|WS_VISIBLE 使其成为可枚举的 UIA Edit 子元素。
        let edit = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("EDIT"),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE,
                12,
                12,
                480,
                120,
                Some(parent),
                None,
                Some(instance),
                None,
            )?
        };
        debug_assert!(!edit.0.is_null());

        // SAFETY: BUTTON 是系统内置类，暴露 UIA InvokePattern（M1S25 已验证）。
        let button = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("BUTTON"),
                w!("提交检索"),
                WS_CHILD | WS_VISIBLE,
                12,
                160,
                160,
                40,
                Some(parent),
                None,
                Some(instance),
                None,
            )?
        };
        debug_assert!(!button.0.is_null());

        // SAFETY: parent 存活；SW_SHOWNOACTIVATE 不激活、不置前台，保住“后台不抢焦”前提。
        let _ = unsafe { ShowWindow(parent, SW_SHOWNOACTIVATE) };

        // 泵送消息让 UIA Provider 完成对子树的初始化。
        pump_messages(10);
        Ok(parent)
    }

    /// 装配临时文件 Db/事件总线/审计/timeline，跑 Top7#3 演示计划并返回报告。
    ///
    /// 内存版 `Db::open_in_memory` 是 `#[cfg(test)]` 门控，example 不是测试 target，
    /// 故由调用方在系统临时目录建一次性 sqlite 文件（进程退出后由 [`TempDb`] 删除）。
    ///
    /// # SAFETY 调用约定
    /// 调用前本线程已 STA 初始化 COM；hwnd 由 create_host_window 给出且仍存活。
    unsafe fn run_in_process_demo(hwnd: HWND, db: Arc<Db>) -> windows::core::Result<DemoReport> {
        // 事件总线：timeline 与审计都落在同一进程内，演示结束随临时库一起丢弃，不污染真实库。
        let bus = Arc::new(EventBus::new());
        let audit = Arc::new(AuditStore::with_bus(Arc::clone(&db), Arc::clone(&bus)));
        let timeline = Arc::new(TimelineEmitter::new(Arc::clone(&bus)));
        let observer = DemoObserver::new(SESSION_ID, Some(timeline), Some(Arc::clone(&audit)));

        // 执行器作用域限定在自托管宿主窗口；两逻辑控件都在其子树内。
        let executor = WindowsUiaExecutor::for_window(hwnd);
        let plan = DemoPlan::top7_scenario_3(SESSION_ID);
        let approval = AlwaysAllow;
        let checkpoints = MemoryCheckpointRecorder::default();
        // M1 UIA 演示只申请 UiAutomation 资源、零文件根，最小权限策略。
        let policy = SandboxPolicy::strict(IsolationLevel::InProcess);

        let report = run_demo(
            &executor,
            &observer,
            &plan,
            &approval,
            &checkpoints,
            &policy,
        );

        println!("== 检查点登记（内存） ==");
        for (index, label, checkpoint_id) in checkpoints.recorded() {
            println!("  step[{index}] {label} -> {checkpoint_id}");
        }
        println!("== 审计动作链（task_chain 正序） ==");
        // 审计读取失败不阻断演示主流程（与 McpHub/DemoObserver 的旁路策略一致），仅告警。
        match audit.task_chain(SESSION_ID, None, 64) {
            Ok(chain) => {
                for record in chain {
                    println!(
                        "  {} {} decision={} result={}",
                        record.action,
                        record.target,
                        record.decision.as_str(),
                        record.result
                    );
                }
            }
            Err(err) => eprintln!("[warn] 审计动作链读取失败（不影响演示结论）: {err}"),
        }
        Ok(report)
    }

    pub fn main() -> windows::core::Result<()> {
        println!("== M1S28 controlled cross-app computer-use demo (in-process) ==");

        // 临时库在整个演示期间存活，函数返回时 Drop 清理。
        let temp_db = TempDb::new()?;

        // SAFETY: 本线程此前未初始化 COM；STA 是 UIA Client 硬性要求，S_FALSE（已初始化）可接受。
        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let outcome = init.ok().and_then(|()| {
            // SAFETY: 窗口在 COM 初始化后创建；hwnd 仅在 run_in_process_demo 期间使用，返回即弃。
            match unsafe { create_host_window() } {
                Ok(hwnd) => unsafe { run_in_process_demo(hwnd, Arc::clone(&temp_db.db)) },
                Err(err) => Err(err),
            }
        });
        // 配对释放 COM，任何结果路径都执行。
        unsafe { CoUninitialize() };

        let report = outcome?;
        let json = serde_json::to_string_pretty(&report).expect("demo report serializes");
        println!("== DemoReport ==");
        println!("{json}");

        if report.is_complete() {
            println!("[ok] 演示计划完整执行（审批/检查点/沙箱/timeline/审计五保险均生效）");
            Ok(())
        } else {
            eprintln!(
                "[error] 演示未完整结束：stop_reason={:?} failed_at={:?}",
                report.stop_reason, report.failed_at
            );
            // 非零退出码表达未完成，便于 CI/脚本判定。
            std::process::exit(2);
        }
    }
}

// 双平台根入口：Windows 委托 platform 模块，非 Windows 提供 no-op main 避免空 crate（E0601）。
fn main() {
    #[cfg(windows)]
    {
        if let Err(err) = platform::main() {
            eprintln!("[error] computeruse_demo failed: {err}");
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    {
        println!("computeruse_demo is Windows-only; skipped on this platform.");
    }
}
