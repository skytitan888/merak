// SPDX-License-Identifier: MIT

//! Windows UIA 动作执行器（M1S25）。
//!
//! 承接 ADR-0028 spike 结论：in-process UIA（CoCreateInstance→ElementFromHandle→
//! FindAll→ValuePattern/InvokePattern）在 DSH 沙箱内验证成立。本模块把 spike 的
//! 验证代码产品化为实现 [`UiaActionExecutor`] 的受控执行器，并补齐 spike 移交的
//! 焦点缓解项（SetValue 后还原前台窗口）。
//!
//! # SAFETY 总则
//! workspace 默认 `deny(unsafe_code)`，本模块是 M1 唯一需要直接调 UIA/Win32 的
//! 生产代码，故模块级最小开口（`#![allow(unsafe_code)]`）。每个 unsafe 块就近注释
//! 调用约定：所有 HWND/COM 接口指针均由本模块受控创建或来自 UIA 调用，不接收
//! 裸指针入参；错误一律收敛为 [`ComputerUseError`]，不 panic、不静默。
#![allow(unsafe_code)]

use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
    IUIAutomationValuePattern, TreeScope_Subtree, UIA_ButtonControlTypeId, UIA_EditControlTypeId,
    UIA_InvokePatternId, UIA_ValuePatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

use super::{
    ActionOutcome, ComputerAction, ComputerUseError, ComputerUseResult, ElementSelector,
    UiaActionExecutor,
};

/// 逻辑控件类型名 → UIA ControlTypeId 的映射表（平台中立名见 [`ElementSelector`]）。
fn control_type_id(logical: &str) -> Option<i32> {
    match logical {
        "edit" => Some(UIA_EditControlTypeId.0),
        "button" => Some(UIA_ButtonControlTypeId.0),
        _ => None,
    }
}

/// 跨线程安全的窗口句柄包装。
///
/// `windows` crate 的 [`HWND`] 内含裸指针因而不实现 `Send`；但 Win32 窗口句柄
/// 是内核对象、本身可在同桌面的线程间传递（UIA Client 各线程独立初始化 COM）。
/// 用 newtype 显式声明这个事实，unsafe 仅落在把 isize 还原回 HWND 的一处。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SendHwnd(isize);

// SAFETY: HWND 是不透明内核句柄而非指向本进程内存的裸指针，跨线程传递不引发
// 数据竞争；句柄存活期由构造方（测试宿主/集成层）保证，与本包装无关。
unsafe impl Send for SendHwnd {}
// SAFETY: SendHwnd 是 Copy 的不可变整数，无内部可变性，Sync 自动成立。
unsafe impl Sync for SendHwnd {}

/// Windows UIA 执行器：以某个根窗口为作用域（None 表示 UIA 桌面根）。
///
/// 无内部可变状态、`Send + Sync`；每次 [`execute_action`](
/// UiaActionExecutor::execute_action) 独立初始化 COM 并创建 CUIAutomation，
/// 不缓存跨线程 COM 对象，规避 UIA 的 STA 线程亲和约束。
#[derive(Debug, Clone, Default)]
pub struct WindowsUiaExecutor {
    /// 限定查找范围的根窗口；None 时取 UIA 桌面根元素。
    root_hwnd: Option<SendHwnd>,
}

impl WindowsUiaExecutor {
    /// 以指定根窗口构造（集成测试/受控应用场景）。
    #[must_use]
    pub fn for_window(hwnd: HWND) -> Self {
        Self {
            root_hwnd: Some(SendHwnd(hwnd.0 as isize)),
        }
    }

    /// 把内部整数句柄还原为 Win32 HWND。
    ///
    /// # SAFETY
    /// 句柄值由真实 [`HWND`] 存入（见 [`for_window`]），未被伪造；调用方
    /// （UIA ElementFromHandle）只读取句柄、不解引用裸指针。
    fn native_hwnd(&self) -> Option<HWND> {
        self.root_hwnd
            .map(|SendHwnd(raw)| HWND(raw as *mut core::ffi::c_void))
    }

    /// 在当前线程初始化 STA COM，返回一个负责配对清理的守卫。
    ///
    /// # SAFETY
    /// CoInitializeEx/CoUninitialize 是线程局部配对调用；本守卫在 Drop 时
    /// 释放，且本模块不在线程间共享该守卫。
    fn enter_sta() -> ComGuard {
        // SAFETY: 当前线程此前未持有 COM 或已初始化为兼容套间；S_FALSE 被 ok() 吞掉。
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok();
        ComGuard
    }

    /// 创建 CUIAutomation 实例。
    ///
    /// # SAFETY
    /// CUIAutomation 是系统注册的本地服务器 CLSID，无聚合，CLSCTX_ALL 取可用上下文。
    fn automation() -> ComputerUseResult<IUIAutomation> {
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL) }
            .map_err(|e| ComputerUseError::Uia(format!("CoCreateInstance failed: {e}")))
    }

    /// 取作用域根元素：指定 HWND 时 ElementFromHandle，否则桌面根。
    ///
    /// # SAFETY
    /// root_hwnd 由构造方保证存活；ElementFromHandle 不接管所有权。
    fn root_element(
        automation: &IUIAutomation,
        hwnd: Option<HWND>,
    ) -> ComputerUseResult<IUIAutomationElement> {
        match hwnd {
            // SAFETY: hwnd 存活且为顶层/子窗口句柄；失败显式转 Uia 错误。
            Some(hwnd) => unsafe { automation.ElementFromHandle(hwnd) }
                .map_err(|e| ComputerUseError::Uia(format!("ElementFromHandle failed: {e}"))),
            // SAFETY: GetRootElement 无参，返回桌面根元素。
            None => unsafe { automation.GetRootElement() }
                .map_err(|e| ComputerUseError::Uia(format!("GetRootElement failed: {e}"))),
        }
    }

    /// 在根子树内按选择器过滤，返回第一个匹配元素（找不到 → ElementNotFound）。
    fn find_element(
        automation: &IUIAutomation,
        root: &IUIAutomationElement,
        selector: &ElementSelector,
    ) -> ComputerUseResult<IUIAutomationElement> {
        if selector.is_empty() {
            return Err(ComputerUseError::Invalid(
                "element selector must include at least one filter".into(),
            ));
        }
        if let Some(logical) = &selector.control_type {
            if control_type_id(logical).is_none() {
                return Err(ComputerUseError::Invalid(format!(
                    "unknown logical control type: {logical}"
                )));
            }
        }

        // SAFETY: TrueCondition 无参；FindAll 在 Subtree 内返回快照集合。
        let condition = unsafe { automation.CreateTrueCondition() }
            .map_err(|e| ComputerUseError::Uia(format!("CreateTrueCondition failed: {e}")))?;
        let all = unsafe { root.FindAll(TreeScope_Subtree, &condition) }
            .map_err(|e| ComputerUseError::Uia(format!("FindAll failed: {e}")))?;
        let length = unsafe { all.Length() }
            .map_err(|e| ComputerUseError::Uia(format!("Length failed: {e}")))?;

        for i in 0..length {
            // SAFETY: i 在 0..Length 范围内。
            let element = unsafe { all.GetElement(i) }
                .map_err(|e| ComputerUseError::Uia(format!("GetElement failed: {e}")))?;
            if Self::matches(&element, selector)? {
                return Ok(element);
            }
        }
        Err(ComputerUseError::element_not_found(selector))
    }

    /// 判定单个元素是否满足全部给出的选择器字段。
    fn matches(
        element: &IUIAutomationElement,
        selector: &ElementSelector,
    ) -> ComputerUseResult<bool> {
        if let Some(name) = &selector.name {
            // SAFETY: CurrentName 返回 BSTR 拷贝，不跨调用持有。
            let current = unsafe { element.CurrentName() }
                .map_err(|e| ComputerUseError::Uia(format!("CurrentName failed: {e}")))?;
            // BSTR 与 &str 直接比较，避免 to_string() 分配（clippy cmp_owned）。
            if current != name.as_str() {
                return Ok(false);
            }
        }
        if let Some(logical) = &selector.control_type {
            let expected = control_type_id(logical).expect("validated above");
            // SAFETY: CurrentControlType 读属性，无副作用。
            let current = unsafe { element.CurrentControlType() }
                .map_err(|e| ComputerUseError::Uia(format!("CurrentControlType failed: {e}")))?;
            if current.0 != expected {
                return Ok(false);
            }
        }
        if let Some(auto_id) = &selector.automation_id {
            // SAFETY: CurrentAutomationId 返回 BSTR 拷贝。
            let current = unsafe { element.CurrentAutomationId() }
                .map_err(|e| ComputerUseError::Uia(format!("CurrentAutomationId failed: {e}")))?;
            // BSTR 与 &str 直接比较，避免 to_string() 分配（clippy cmp_owned）。
            if current != auto_id.as_str() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// 后台 Invoke（不移动物理指针、不抢前台）。
    fn invoke(
        automation: &IUIAutomation,
        root_hwnd: Option<HWND>,
        selector: &ElementSelector,
    ) -> ComputerUseResult<String> {
        let root = Self::root_element(automation, root_hwnd)?;
        let element = Self::find_element(automation, &root, selector)?;
        // SAFETY: 按 UIA_InvokePatternId 查询模式，cast 失败显式报 PatternUnsupported。
        let pattern_unknown = unsafe { element.GetCurrentPattern(UIA_InvokePatternId) }
            .map_err(|e| ComputerUseError::Uia(format!("GetCurrentPattern(invoke) failed: {e}")))?;
        let invoke: IUIAutomationInvokePattern = pattern_unknown.cast().map_err(|_| {
            ComputerUseError::PatternUnsupported("element does not support InvokePattern".into())
        })?;
        let name = unsafe { element.CurrentName() }
            .map(|b| b.to_string())
            .unwrap_or_default();
        // SAFETY: Invoke 经 UIA Provider 后台触发，无输入注入。
        unsafe { invoke.Invoke() }
            .map_err(|e| ComputerUseError::Uia(format!("Invoke failed: {e}")))?;
        Ok(format!("invoked element {name:?}"))
    }

    /// 经 ValuePattern 后台写入文本并回读校验；含 ADR-0028 焦点缓解。
    fn input_text(
        automation: &IUIAutomation,
        root_hwnd: Option<HWND>,
        selector: &ElementSelector,
        text: &str,
    ) -> ComputerUseResult<String> {
        if text.is_empty() {
            return Err(ComputerUseError::Invalid(
                "input text must not be empty".into(),
            ));
        }
        let root = Self::root_element(automation, root_hwnd)?;
        let element = Self::find_element(automation, &root, selector)?;
        // SAFETY: 按 UIA_ValuePatternId 查询模式，cast 失败显式报 PatternUnsupported。
        let pattern_unknown = unsafe { element.GetCurrentPattern(UIA_ValuePatternId) }
            .map_err(|e| ComputerUseError::Uia(format!("GetCurrentPattern(value) failed: {e}")))?;
        let value: IUIAutomationValuePattern = pattern_unknown.cast().map_err(|_| {
            ComputerUseError::PatternUnsupported("element does not support ValuePattern".into())
        })?;

        // 焦点缓解（ADR-0028）：经典 EDIT 的 SetValue 可能激活宿主窗口，
        // 记录写入前后前台，若被带到目标窗口则尽力还原原前台。
        // SAFETY: 只读前台句柄，无 FFI 副作用。
        let foreground_before = unsafe { GetForegroundWindow() };
        let bstr = BSTR::from(text);
        // SAFETY: BSTR 在本次调用期间保活；SetValue 经 Provider 后台写。
        unsafe { value.SetValue(&bstr) }
            .map_err(|e| ComputerUseError::Uia(format!("SetValue failed: {e}")))?;
        // SAFETY: 回读 CurrentValue 校验写入确实生效，失败关闭而非假成功。
        let read_back = unsafe { value.CurrentValue() }
            .map_err(|e| ComputerUseError::Uia(format!("CurrentValue readback failed: {e}")))?;
        let actual = read_back.to_string();
        // SAFETY: 仅当 SetValue 把前台切走时尝试还原；SetForegroundWindow 受系统
        // 焦点规则限制，best-effort，失败不影响已验证的写入结果。
        let foreground_after = unsafe { GetForegroundWindow() };
        if foreground_after != foreground_before {
            let _ = unsafe { SetForegroundWindow(foreground_before) };
        }

        if actual != text {
            return Err(ComputerUseError::Uia(format!(
                "value readback mismatch: expected {text:?}, got {actual:?}"
            )));
        }
        Ok(format!(
            "wrote {} chars, readback verified",
            text.chars().count()
        ))
    }
}

impl UiaActionExecutor for WindowsUiaExecutor {
    fn execute_action(&self, action: &ComputerAction) -> ComputerUseResult<ActionOutcome> {
        // 选择器校验先于任何 COM/UIA 调用：空选择器是确定性入参错误，
        // 不应被下游 ElementFromHandle 的环境性失败掩盖错误码。
        if action.selector().is_empty() {
            return Err(ComputerUseError::Invalid(
                "element selector must include at least one filter".into(),
            ));
        }
        let _com = Self::enter_sta();
        let automation = Self::automation()?;
        let root_hwnd = self.native_hwnd();
        let detail = match action {
            ComputerAction::Invoke { selector } => Self::invoke(&automation, root_hwnd, selector)?,
            ComputerAction::InputText { selector, text } => {
                Self::input_text(&automation, root_hwnd, selector, text)?
            }
        };
        // action_index/duration_ms 由 run_plan 统一覆盖，这里给占位。
        Ok(ActionOutcome {
            action_index: 0,
            detail,
            duration_ms: 0,
        })
    }
}

/// COM 初始化守卫：Drop 时配对 CoUninitialize。
struct ComGuard;
impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: 与 enter_sta 的 CoInitializeEx 同线程配对，无其它 COM 引用逃逸。
        unsafe { CoUninitialize() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{GetLastError, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, PeekMessageW, RegisterClassW,
        ShowWindow, TranslateMessage, MSG, PM_REMOVE, SW_SHOWNOACTIVATE, WINDOW_EX_STYLE,
        WNDCLASSW, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    const TEST_CLASS: PCWSTR = w!("MerakComputerUseTestWindow");

    /// UIA/COM 集成测试的进程内串行锁。
    ///
    /// UIA Client 是 STA 亲和的全局服务，cargo test 多线程并行创建 CUIAutomation
    /// 会间歇性令 ElementFromHandle 返回 E_FAIL(0x80004005)。纯逻辑测试不持此锁，
    /// 只有自托管窗口的 UIA 集成测试经 [`TestHost`] 串行执行，换取确定性。
    static UIA_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// 最小窗口过程，全部交 DefWindowProcW。
    ///
    /// # SAFETY
    /// 系统消息派发回调，参数由系统保证合法，仅透传不解引用裸指针。
    unsafe extern "system" fn test_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        // SAFETY: DefWindowProcW 对任意 hwnd/msg 都是安全兜底。
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    /// 自托管含 EDIT + BUTTON 的离屏窗口（复刻 ADR-0028 spike 的 in-process 手法）。
    ///
    /// 构造即获取 [`UIA_TEST_LOCK`]，Drop 时随守卫释放，保证 UIA 集成测试串行。
    struct TestHost {
        hwnd: HWND,
        _com: ComGuard,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl TestHost {
        fn new() -> Self {
            let lock = UIA_TEST_LOCK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let com = WindowsUiaExecutor::enter_sta();
            // SAFETY: GetModuleHandleW(None) 取当前实例；HMODULE→HINSTANCE 无损转换。
            let module = unsafe { GetModuleHandleW(PCWSTR::null()) }.expect("module handle");
            let class = WNDCLASSW {
                lpfnWndProc: Some(test_wnd_proc),
                hInstance: module.into(),
                lpszClassName: TEST_CLASS,
                ..Default::default()
            };
            // SAFETY: 类名 NUL 结尾；测试并行运行时同名类可能已由另一线程注册，
            // 此时返回 atom=0 + ERROR_CLASS_ALREADY_EXISTS(1410)，复用既有类即可，
            // 只有“非已存在”的 0 才是真失败。
            let atom = unsafe { RegisterClassW(&class) };
            if atom == 0 {
                // SAFETY: 仅在 RegisterClassW 返回 0 后读取线程本地 last-error。
                let err = unsafe { GetLastError() };
                assert_eq!(
                    err.0, 1410,
                    "RegisterClassW failed with unexpected error {}",
                    err.0
                );
            }
            // SAFETY: 离屏坐标创建可见 overlapped 窗口，WS_VISIBLE 让子控件进 UIA 树。
            let hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    TEST_CLASS,
                    w!("Merak CU test host"),
                    WS_OVERLAPPEDWINDOW,
                    -32000,
                    -32000,
                    480,
                    320,
                    None,
                    None,
                    Some(module.into()),
                    None,
                )
            }
            .expect("host window");
            // SAFETY: EDIT/BUTTON 是系统类，WS_CHILD|WS_VISIBLE 成为可枚举子元素。
            let _edit = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("EDIT"),
                    PCWSTR::null(),
                    WS_CHILD | WS_VISIBLE,
                    12,
                    12,
                    440,
                    100,
                    Some(hwnd),
                    None,
                    Some(module.into()),
                    None,
                )
            }
            .expect("edit");
            // SAFETY: 同上，BUTTON 用于验证 InvokePattern。
            let _button = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("BUTTON"),
                    w!("确定"),
                    WS_CHILD | WS_VISIBLE,
                    12,
                    130,
                    120,
                    40,
                    Some(hwnd),
                    None,
                    Some(module.into()),
                    None,
                )
            }
            .expect("button");
            // SAFETY: SW_SHOWNOACTIVATE 不抢前台。
            let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
            pump(10);
            Self {
                hwnd,
                _com: com,
                _lock: lock,
            }
        }
    }

    fn pump(rounds: u32) {
        for _ in 0..rounds {
            let mut msg = MSG::default();
            // SAFETY: 栈上有效 MSG，PM_REMOVE 取出即派发。
            if unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                // SAFETY: msg 来自 PeekMessageW，字段有效。
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    }

    #[test]
    fn control_type_mapping_covers_known_logical_names() {
        assert_eq!(control_type_id("edit"), Some(UIA_EditControlTypeId.0));
        assert_eq!(control_type_id("button"), Some(UIA_ButtonControlTypeId.0));
        assert_eq!(control_type_id("treeview"), None);
    }

    #[test]
    fn empty_selector_is_rejected_before_uia_lookup() {
        let host = TestHost::new();
        let executor = WindowsUiaExecutor::for_window(host.hwnd);
        let err = executor
            .execute_action(&ComputerAction::Invoke {
                selector: ElementSelector::any(),
            })
            .unwrap_err();
        assert_eq!(err.code(), "computeruse.invalid_argument");
    }

    #[test]
    fn input_text_writes_and_verifies_via_value_pattern() {
        let host = TestHost::new();
        let executor = WindowsUiaExecutor::for_window(host.hwnd);
        let outcome = executor
            .execute_action(&ComputerAction::InputText {
                selector: ElementSelector {
                    control_type: Some("edit".into()),
                    ..Default::default()
                },
                text: "Merak UIA write".into(),
            })
            .expect("input text succeeds");
        assert!(outcome.detail.contains("readback verified"));
    }

    #[test]
    fn unknown_element_returns_not_found_and_fails_closed() {
        let host = TestHost::new();
        let executor = WindowsUiaExecutor::for_window(host.hwnd);
        let err = executor
            .execute_action(&ComputerAction::Invoke {
                selector: ElementSelector {
                    name: Some("不存在的控件".into()),
                    ..Default::default()
                },
            })
            .unwrap_err();
        assert_eq!(err.code(), "computeruse.element_not_found");
    }

    #[test]
    fn invoke_on_button_supports_invoke_pattern() {
        let host = TestHost::new();
        let executor = WindowsUiaExecutor::for_window(host.hwnd);
        let outcome = executor
            .execute_action(&ComputerAction::Invoke {
                selector: ElementSelector {
                    name: Some("确定".into()),
                    control_type: Some("button".into()),
                    ..Default::default()
                },
            })
            .expect("invoke succeeds");
        assert!(outcome.detail.contains("invoked"));
    }
}
