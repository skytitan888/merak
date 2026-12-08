// SPDX-License-Identifier: MIT

//! computer-use 动作执行器核心（M1S25）。
//!
//! 本模块是平台无关层：定义受控动作、统一结果/错误模型、执行器与观察者端口，
//! 以及“逐动作执行、任一失败即安全停机”的计划运行器。它不依赖 windows/tauri，
//! 因此三平台都能跑纯逻辑单测；真正的 UIA 调用在平台子模块（Windows），
//! 非 Windows 平台给返回 `NotSupported` 的桩实现。
//!
//! 设计边界（ADR-0045）：
//! - 失败停机由 [`run_plan`] 机械保证：某动作返回 Err 后不再执行后续动作，
//!   已完成动作的结果经 [`ActionObserver`] 逐条上报，不留“半完成且无记录”的状态。
//! - timeline（M1S8）/审计（M1S14 审批链）/hub 装配是 M1S28 跨应用演示的集成缝，
//!   本模块只定义 [`ActionObserver`] 端口，集成层实现该端口即可零改动复用运行器。

pub mod demo;
pub mod error;
pub mod frame_codec;
pub mod sandbox;
pub mod vision;
pub mod vlm;

pub use demo::{
    run_demo, AlwaysAllow, AlwaysDeny, CheckpointRecorder, DemoApp, DemoObserver, DemoPlan,
    DemoReport, DemoStep, DemoStopReason, MemoryCheckpointRecorder,
};
pub use error::{ComputerUseError, ComputerUseResult};
pub use sandbox::{
    is_within as is_path_within, normalize_absolute, IsolationLevel, ResourceKind, ResourceRequest,
    SandboxPolicy,
};

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::WindowsUiaExecutor;

#[cfg(not(windows))]
mod stub;
#[cfg(not(windows))]
pub use stub::StubUiaExecutor;

// 沙箱可行性探测：Windows 只读 Job 查询，其他平台同 API 桩（M1S27）。
#[cfg(windows)]
mod sandbox_win;
#[cfg(windows)]
pub use sandbox_win::{
    current_process_in_job, probe_isolation_support, require_os_boundary, IsolationProbe,
};

#[cfg(not(windows))]
mod sandbox_stub;
#[cfg(not(windows))]
pub use sandbox_stub::{
    current_process_in_job, probe_isolation_support, require_os_boundary, IsolationProbe,
};

// 视觉兜底通道（M1S26）：Windows GDI 截图器，其他平台失败关闭桩；定位端口平台无关。
#[cfg(windows)]
mod vision_win;
#[cfg(windows)]
pub use vision_win::GdiScreenCapturer;

#[cfg(not(windows))]
mod vision_stub;
#[cfg(not(windows))]
pub use vision_stub::StubScreenCapturer;

pub use vision::{
    LocatedElement, ScreenCapturer, ScreenFrame, UnavailableVisualLocator, VisualLocator,
};
pub use vlm::{parse_rect_reply, VlmLocatorConfig, VlmVisualLocator};

/// 元素定位选择器：所有字段可选，平台执行器按“全部给出的字段都匹配”过滤。
///
/// `control_type` 使用平台中立的逻辑名（如 `"edit"`、`"button"`），
/// 由 Windows 执行器映射到 UIA ControlTypeId；不直接泄漏 Win32 常量。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementSelector {
    /// UIA CurrentName 精确匹配（None 表示不按名称过滤）。
    pub name: Option<String>,
    /// 逻辑控件类型名（None 表示不按类型过滤）。
    pub control_type: Option<String>,
    /// UIA CurrentAutomationId 精确匹配（None 表示不按 AutomationId 过滤）。
    pub automation_id: Option<String>,
}

impl ElementSelector {
    /// 空选择器（无任何过滤条件），用于“取子树第一个可用元素”类场景。
    #[must_use]
    pub fn any() -> Self {
        Self::default()
    }

    /// 是否一个过滤条件都没有。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.name.is_none() && self.control_type.is_none() && self.automation_id.is_none()
    }
}

/// 受控动作枚举：M1 只覆盖 UIA 后台能力（点击=Invoke、文本输入、模式调用），
/// 不做物理鼠标/键盘合成（那是 VLM/沙箱 Story 的范围）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ComputerAction {
    /// 后台调用目标元素的 InvokePattern（不抢前台焦点）。
    Invoke { selector: ElementSelector },
    /// 经 ValuePattern 向可编辑元素写入文本（后台写入，平台层负责焦点缓解）。
    InputText {
        selector: ElementSelector,
        text: String,
    },
}

impl ComputerAction {
    /// 动作携带的选择器（三种动作都以定位元素为前提）。
    #[must_use]
    pub fn selector(&self) -> &ElementSelector {
        match self {
            ComputerAction::Invoke { selector } | ComputerAction::InputText { selector, .. } => {
                selector
            }
        }
    }
}

/// 单个动作的执行结果（成功路径）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionOutcome {
    /// 该动作在计划中的下标（从 0 起），便于与 timeline/审计对齐。
    pub action_index: u32,
    /// 人类/机器可读的执行细节（命中元素名、写入回读值等），不包含密钥。
    pub detail: String,
    /// 动作耗时（毫秒），由运行器测量。
    pub duration_ms: u64,
}

/// 观察者端口：动作开始/成功/失败三个时机的副作用出口（timeline 节点、审计记录）。
///
/// 核心层不规定副作用如何落盘；集成层（M1S28）实现该 trait 把事件桥到
/// `TimelineEmitter` 与 `AuditStore`。所有方法默认空实现，测试可用 recording 实现。
pub trait ActionObserver: Send + Sync {
    /// 动作即将执行。
    fn on_action_start(&self, _action_index: u32, _action: &ComputerAction) {}
    /// 动作成功完成。
    fn on_action_success(&self, _outcome: &ActionOutcome) {}
    /// 动作失败（运行器在此之后停机，不再执行后续动作）。
    fn on_action_failure(&self, _action_index: u32, _error: &ComputerUseError) {}
}

/// 空观察者：不产生任何副作用（测试与“先不要 timeline”的场景用）。
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopObserver;

impl ActionObserver for NoopObserver {}

/// 平台动作执行器端口：把一个受控动作落到具体 UIA 实现上。
///
/// 同步签名——UIA Client 要求 STA 线程上的同步调用；需要异步时由集成层
/// `spawn_blocking` 包裹，核心不绑定运行时。
pub trait UiaActionExecutor: Send + Sync {
    /// 执行单个动作；元素找不到、模式不支持、UIA 调用失败都返回 Err，
    /// 由 [`run_plan`] 决定停机，执行器自身不尝试“跳过继续”。
    fn execute_action(&self, action: &ComputerAction) -> ComputerUseResult<ActionOutcome>;
}

/// 按顺序执行动作计划，任一动作失败即安全停机。
///
/// 失败语义（验收硬要求）：
/// - 第 N 个动作 Err 时，立即返回该错误，第 N+1 及之后的动作**绝不执行**；
/// - 前 N-1 个成功结果已通过 observer 上报并包含在返回的成功前缀里（错误路径下
///   调用方仍可从 observer 拿到已完成动作，不存在无记录的半完成状态）；
/// - 全部成功时返回与输入等长、下标一一对应的结果序列。
pub fn run_plan<E, O>(
    executor: &E,
    observer: &O,
    actions: &[ComputerAction],
) -> ComputerUseResult<Vec<ActionOutcome>>
where
    E: UiaActionExecutor + ?Sized,
    O: ActionObserver + ?Sized,
{
    let mut outcomes = Vec::with_capacity(actions.len());
    for (index, action) in actions.iter().enumerate() {
        let action_index = u32::try_from(index).unwrap_or(u32::MAX);
        observer.on_action_start(action_index, action);
        let started = std::time::Instant::now();
        match executor.execute_action(action) {
            Ok(mut outcome) => {
                // 运行器统一测量耗时，执行器给出的占位值（0）被覆盖，保证口径单一。
                outcome.action_index = action_index;
                outcome.duration_ms = started.elapsed().as_millis() as u64;
                observer.on_action_success(&outcome);
                outcomes.push(outcome);
            }
            Err(err) => {
                observer.on_action_failure(action_index, &err);
                return Err(err);
            }
        }
    }
    Ok(outcomes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 脚本化执行器：按队列返回预置结果，用于纯逻辑单测（无窗口/无 COM）。
    #[derive(Default)]
    struct ScriptedExecutor {
        calls: std::sync::Mutex<Vec<ComputerAction>>,
        replies: std::sync::Mutex<Vec<ComputerUseResult<ActionOutcome>>>,
    }

    impl ScriptedExecutor {
        fn new(replies: Vec<ComputerUseResult<ActionOutcome>>) -> Self {
            Self {
                calls: std::sync::Mutex::new(Vec::new()),
                replies: std::sync::Mutex::new(replies),
            }
        }

        fn call_count(&self) -> usize {
            self.calls.lock().unwrap().len()
        }
    }

    impl UiaActionExecutor for ScriptedExecutor {
        fn execute_action(&self, action: &ComputerAction) -> ComputerUseResult<ActionOutcome> {
            self.calls.lock().unwrap().push(action.clone());
            self.replies.lock().unwrap().remove(0).map(|mut o| {
                o.detail = format!("scripted:{}", o.detail);
                o
            })
        }
    }

    /// 记录全部观察者事件的测试替身。
    #[derive(Default)]
    struct RecordingObserver {
        starts: std::sync::Mutex<Vec<u32>>,
        successes: std::sync::Mutex<Vec<u32>>,
        failures: std::sync::Mutex<Vec<u32>>,
    }

    impl ActionObserver for RecordingObserver {
        fn on_action_start(&self, action_index: u32, _action: &ComputerAction) {
            self.starts.lock().unwrap().push(action_index);
        }
        fn on_action_success(&self, outcome: &ActionOutcome) {
            self.successes.lock().unwrap().push(outcome.action_index);
        }
        fn on_action_failure(&self, action_index: u32, _error: &ComputerUseError) {
            self.failures.lock().unwrap().push(action_index);
        }
    }

    fn ok_outcome(detail: &str) -> ComputerUseResult<ActionOutcome> {
        Ok(ActionOutcome {
            action_index: 0,
            detail: detail.to_string(),
            duration_ms: 0,
        })
    }

    fn sample_actions() -> Vec<ComputerAction> {
        vec![
            ComputerAction::Invoke {
                selector: ElementSelector {
                    name: Some("确定".into()),
                    ..Default::default()
                },
            },
            ComputerAction::InputText {
                selector: ElementSelector {
                    control_type: Some("edit".into()),
                    ..Default::default()
                },
                text: "hello".into(),
            },
        ]
    }

    #[test]
    fn selector_empty_detects_any_filter() {
        assert!(ElementSelector::any().is_empty());
        assert!(!ElementSelector {
            name: Some("x".into()),
            ..Default::default()
        }
        .is_empty());
        let s = ElementSelector {
            automation_id: Some("id".into()),
            ..Default::default()
        };
        assert!(!s.is_empty());
    }

    #[test]
    fn action_serde_uses_stable_snake_case_tags() {
        let action = ComputerAction::InputText {
            selector: ElementSelector {
                control_type: Some("edit".into()),
                ..Default::default()
            },
            text: "abc".into(),
        };
        let json = serde_json::to_string(&action).unwrap();
        assert!(json.contains("\"kind\":\"input_text\""));
        let parsed: ComputerAction = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, action);
    }

    #[test]
    fn run_plan_all_success_returns_indexed_outcomes_and_events() {
        let executor = ScriptedExecutor::new(vec![ok_outcome("a"), ok_outcome("b")]);
        let observer = RecordingObserver::default();
        let outcomes = run_plan(&executor, &observer, &sample_actions()).unwrap();
        assert_eq!(outcomes.len(), 2);
        assert_eq!(outcomes[0].action_index, 0);
        assert_eq!(outcomes[1].action_index, 1);
        assert!(outcomes[0].detail.starts_with("scripted:"));
        assert_eq!(*observer.starts.lock().unwrap(), vec![0, 1]);
        assert_eq!(*observer.successes.lock().unwrap(), vec![0, 1]);
        assert!(observer.failures.lock().unwrap().is_empty());
        assert_eq!(executor.call_count(), 2);
    }

    #[test]
    fn run_plan_stops_on_first_failure_and_leaves_no_silent_half_state() {
        let executor = ScriptedExecutor::new(vec![
            ok_outcome("done"),
            Err(ComputerUseError::element_not_found(&ElementSelector {
                name: Some("missing".into()),
                ..Default::default()
            })),
            ok_outcome("must-not-run"),
        ]);
        let observer = RecordingObserver::default();
        let err = run_plan(&executor, &observer, &sample_actions()).unwrap_err();
        // 第 2 个动作（index 1）失败后停机：第三个动作从未交给执行器。
        assert_eq!(executor.call_count(), 2);
        assert!(matches!(err, ComputerUseError::ElementNotFound { .. }));
        assert_eq!(*observer.starts.lock().unwrap(), vec![0, 1]);
        assert_eq!(*observer.successes.lock().unwrap(), vec![0]);
        assert_eq!(*observer.failures.lock().unwrap(), vec![1]);
    }

    #[test]
    fn run_plan_empty_input_is_ok_without_calling_executor() {
        let executor = ScriptedExecutor::new(vec![]);
        let observer = RecordingObserver::default();
        let outcomes = run_plan(&executor, &observer, &[]).unwrap();
        assert!(outcomes.is_empty());
        assert_eq!(executor.call_count(), 0);
    }
}
