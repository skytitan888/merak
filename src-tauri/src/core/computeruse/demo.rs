// SPDX-License-Identifier: MIT

//! 受控跨应用 computer-use 演示编排（M1S28 / Top7 场景#3）。
//!
//! 本模块是平台无关层：把 M1S25 的动作执行器、M1S14 的审批闸、M1S17 的检查点
//! 回滚兜底、M1S27 的沙箱预闸、M1S8 的 timeline 与审计串成一条可演示、可单测的
//! 受控任务链。它不直接调用 UIA/Win32（那是平台执行器与 Windows example 的职责），
//! 因此三平台都能跑确定性单测；真机「记事本→浏览器」跨应用与 GUI 录屏在非沙箱
//! 环境/CI Windows runner 由 `examples/computeruse_demo.rs` 承接（ADR-0049 记边界）。
//!
//! 设计要点：
//! - 逐步骤编排（而非一次性 `run_plan` 整段），以便在动作之间插入审批/沙箱/检查点钩子；
//!   每个步骤仍复用 [`super::run_plan`] 的「失败即停机」语义与 [`ActionObserver`] 端口。
//! - [`DemoObserver`] 实现 [`ActionObserver`]，把动作三时机桥到 timeline（running/done/error）
//!   与审计（ask/pending、allow/ok、deny/error:<code>），是 M1S25 预留集成缝的落地。
//! - 审批与检查点是端口（trait）：单测用脚本化/内存实现，真机装配接 PolicyApprovalGate
//!   与 CheckpointStore；本模块不伪造系统级证据。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use super::error::ComputerUseError;
use super::sandbox::SandboxPolicy;
use super::{run_plan, ActionObserver, ActionOutcome, ComputerAction, UiaActionExecutor};
use crate::core::audit::{AuditEntry, AuditStore, PolicyDecision};
use crate::core::timeline::{now_epoch_ms, TimelineEmitter, TimelineNode, TimelineNodeStatus};

/// 演示里涉及的逻辑应用（跨应用任务的「应用」维度，不绑定真实进程名）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DemoApp {
    /// 文本记录类应用（Top7#3 的「记事本」角色）。
    Notepad,
    /// 浏览器类应用（Top7#3 的「浏览器」角色）。
    Browser,
    /// 进程内自托管控件（in-process 演示/测试用，不对应外部应用）。
    Generic,
}

impl DemoApp {
    /// 稳定线值，用于 timeline source / 审计 target。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            DemoApp::Notepad => "notepad",
            DemoApp::Browser => "browser",
            DemoApp::Generic => "generic",
        }
    }
}

/// 演示计划中的一个受控步骤。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoStep {
    /// 人类可读标签，同时作为 timeline 节点标题。
    pub label: String,
    /// 目标逻辑应用。
    pub target_app: DemoApp,
    /// 具体 UIA 后台动作。
    pub action: ComputerAction,
    /// 是否硬暂停敏感动作：为 true 时必须拿到显式 Allow 才执行（M1S14 四动作硬规则）。
    pub requires_approval: bool,
    /// 是否在动作前取检查点（M1S17 回滚兜底）。
    pub checkpoint_before: bool,
}

impl DemoStep {
    /// 便捷构造（默认不需要审批、不前置检查点）。
    pub fn new(label: impl Into<String>, target_app: DemoApp, action: ComputerAction) -> Self {
        Self {
            label: label.into(),
            target_app,
            action,
            requires_approval: false,
            checkpoint_before: false,
        }
    }

    /// 标记为硬暂停敏感步骤。
    #[must_use]
    pub fn with_approval(mut self) -> Self {
        self.requires_approval = true;
        self
    }

    /// 标记为动作前取检查点。
    #[must_use]
    pub fn with_checkpoint(mut self) -> Self {
        self.checkpoint_before = true;
        self
    }
}

/// 一个完整的受控跨应用演示计划。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoPlan {
    /// 计划稳定 id（同时作为 timeline/审计 id 前缀的命名空间）。
    pub id: String,
    /// 归属会话（timeline 节点 sessionId 与审计 session_id 用）。
    pub session_id: String,
    /// 人类可读标题。
    pub title: String,
    /// 有序步骤。
    pub steps: Vec<DemoStep>,
}

impl DemoPlan {
    /// Top7 场景#3 的规范计划骨架：先在记事本后台写入，再到浏览器后台触发动作。
    ///
    /// 选择器只给逻辑控件类型（edit/button），具体名称/automationId 由真机装配层
    /// 按目标应用细化；in-process 演示用自托管控件满足同样的逻辑选择器。
    #[must_use]
    pub fn top7_scenario_3(session_id: impl Into<String>) -> Self {
        let session_id = session_id.into();
        let steps = vec![
            DemoStep::new(
                "在记事本后台写入任务要点",
                DemoApp::Notepad,
                ComputerAction::InputText {
                    selector: super::ElementSelector {
                        control_type: Some("edit".into()),
                        ..Default::default()
                    },
                    text: "Merak 受控演示：后台录入，不抢焦点".into(),
                },
            )
            .with_checkpoint(),
            DemoStep::new(
                "在浏览器后台提交检索",
                DemoApp::Browser,
                ComputerAction::Invoke {
                    selector: super::ElementSelector {
                        control_type: Some("button".into()),
                        ..Default::default()
                    },
                },
            )
            .with_approval(),
        ];
        Self {
            id: "top7-scenario-3".into(),
            session_id,
            title: "受控跨应用 computer-use 演示（记事本→浏览器）".into(),
            steps,
        }
    }
}

/// 审批决策端口：真机接 M1S14 的 PolicyApprovalGate/IpcApprovalPrompter，单测用脚本化实现。
pub trait ApprovalDecider: Send + Sync {
    /// 对一个步骤给出三态决策；硬暂停步骤只有 Allow 才放行（Ask/Deny 都 fail-closed）。
    fn decide(&self, step: &DemoStep) -> PolicyDecision;
}

/// 恒允许决策器（非硬暂停步骤/已授权演示用）。
#[derive(Debug, Clone, Copy, Default)]
pub struct AlwaysAllow;

impl ApprovalDecider for AlwaysAllow {
    fn decide(&self, _step: &DemoStep) -> PolicyDecision {
        PolicyDecision::Allow
    }
}

/// 恒拒绝决策器（验证 fail-closed：硬暂停步骤拿不到 Allow 即停机）。
#[derive(Debug, Clone, Copy, Default)]
pub struct AlwaysDeny;

impl ApprovalDecider for AlwaysDeny {
    fn decide(&self, _step: &DemoStep) -> PolicyDecision {
        PolicyDecision::Deny
    }
}

/// 检查点记录端口：真机接 M1S17 `CheckpointStore`（git worktree 字节快照），
/// 单测/进程内演示用内存实现。返回检查点 id。
pub trait CheckpointRecorder: Send + Sync {
    /// 在某步骤动作前记录检查点，返回检查点标识。
    fn record(&self, step_index: u32, label: &str) -> String;
}

/// 内存检查点记录器：只登记 id/标签，不做真实文件快照（真实快照是 CheckpointStore 的职责）。
#[derive(Debug, Default)]
pub struct MemoryCheckpointRecorder {
    next: AtomicU64,
    recorded: Mutex<Vec<(u32, String, String)>>,
}

impl MemoryCheckpointRecorder {
    /// 已记录的 (step_index, label, checkpoint_id) 快照。
    pub fn recorded(&self) -> Vec<(u32, String, String)> {
        self.recorded.lock().unwrap().clone()
    }
}

impl CheckpointRecorder for MemoryCheckpointRecorder {
    fn record(&self, step_index: u32, label: &str) -> String {
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        let id = format!("cp-demo-{n}");
        self.recorded
            .lock()
            .unwrap()
            .push((step_index, label.to_string(), id.clone()));
        id
    }
}

/// 演示观察者：实现 [`ActionObserver`]，把动作三时机桥到 timeline 与审计。
///
/// - timeline：start 发 running 工具节点并留存，success/finish 补发同 id/seq 的 done/error；
/// - 审计：start 落 ask/pending，success 落 allow/ok，failure 落 deny/error:<稳定码>。
///
/// 审计/timeline 写入失败只 `tracing::warn`，不阻断演示主流程（与 McpHub 旁路策略一致）。
pub struct DemoObserver {
    timeline: Option<Arc<TimelineEmitter>>,
    audit: Option<Arc<AuditStore>>,
    session_id: String,
    running: Mutex<HashMap<u32, TimelineNode>>,
    audit_seq: AtomicU64,
}

impl std::fmt::Debug for DemoObserver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DemoObserver")
            .field("session_id", &self.session_id)
            .field("has_timeline", &self.timeline.is_some())
            .field("has_audit", &self.audit.is_some())
            .finish_non_exhaustive()
    }
}

impl DemoObserver {
    /// 仅 timeline + 审计（都可选，传 None 的面静默）。
    #[must_use]
    pub fn new(
        session_id: impl Into<String>,
        timeline: Option<Arc<TimelineEmitter>>,
        audit: Option<Arc<AuditStore>>,
    ) -> Self {
        Self {
            timeline,
            audit,
            session_id: session_id.into(),
            running: Mutex::new(HashMap::new()),
            audit_seq: AtomicU64::new(0),
        }
    }

    fn node_id(&self, action_index: u32) -> String {
        format!("demo-{}-action-{action_index}", self.session_id)
    }

    fn audit_id(&self) -> String {
        let n = self.audit_seq.fetch_add(1, Ordering::Relaxed);
        format!("demo-audit-{}-{n}", self.session_id)
    }

    fn write_audit(&self, action: &str, target: &str, decision: PolicyDecision, result: &str) {
        let Some(audit) = &self.audit else {
            return;
        };
        let entry = AuditEntry {
            id: self.audit_id(),
            action: action.to_string(),
            target: target.to_string(),
            decision,
            result: result.to_string(),
            session_id: Some(self.session_id.clone()),
            checkpoint_id: None,
        };
        if let Err(err) = audit.record(entry) {
            tracing::warn!(error = %err, "demo audit record failed");
        }
    }
}

impl ActionObserver for DemoObserver {
    fn on_action_start(&self, action_index: u32, action: &ComputerAction) {
        let started_at = now_epoch_ms();
        let title = format!("受控动作 #{action_index}");
        let detail = serde_json::to_string(action).ok();
        if let Some(timeline) = &self.timeline {
            let node = timeline.start_tool(
                self.node_id(action_index),
                self.session_id.clone(),
                title,
                started_at,
                "computer-use",
                detail,
            );
            self.running.lock().unwrap().insert(action_index, node);
        }
        self.write_audit(
            "computer_use.action",
            &format!("demo.action[{action_index}]"),
            PolicyDecision::Ask,
            "pending",
        );
    }

    fn on_action_success(&self, outcome: &ActionOutcome) {
        if let Some(timeline) = &self.timeline {
            if let Some(node) = self.running.lock().unwrap().remove(&outcome.action_index) {
                timeline.finish_tool(
                    node,
                    TimelineNodeStatus::Done,
                    outcome.duration_ms,
                    Some(outcome.detail.clone()),
                );
            }
        }
        self.write_audit(
            "computer_use.action",
            &format!("demo.action[{}]", outcome.action_index),
            PolicyDecision::Allow,
            "ok",
        );
    }

    fn on_action_failure(&self, action_index: u32, error: &ComputerUseError) {
        if let Some(timeline) = &self.timeline {
            // 失败也可能没有 running 节点（理论上 start 必先于 failure），容错移除。
            if let Some(node) = self.running.lock().unwrap().remove(&action_index) {
                timeline.finish_tool(
                    node,
                    TimelineNodeStatus::Error,
                    0,
                    Some(error.code().into()),
                );
            }
        }
        self.write_audit(
            "computer_use.action",
            &format!("demo.action[{action_index}]"),
            PolicyDecision::Deny,
            &format!("error:{}", error.code()),
        );
    }
}

/// 单步执行后停机的原因（用于报告与审计）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DemoStopReason {
    /// 全部步骤成功。
    Completed,
    /// 硬暂停步骤被人工/决策器拒绝（fail-closed，未触达执行器）。
    ApprovalDenied,
    /// 沙箱预闸拒绝（越界，未触达执行器）。
    SandboxDenied,
    /// 执行器返回错误（run_plan 失败停机）。
    ActionFailed,
}

/// 演示运行报告（可序列化入档，作为退出标准证据）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoReport {
    pub plan_id: String,
    pub session_id: String,
    /// 实际交给执行器并成功的动作数。
    pub succeeded_steps: u32,
    /// 计划总步数。
    pub total_steps: u32,
    /// 停机原因。
    pub stop_reason: DemoStopReason,
    /// 失败/拒绝发生的步骤下标（Completed 时为 None）。
    pub failed_at: Option<u32>,
    /// 过程中记录的检查点 id（按顺序）。
    pub checkpoints: Vec<String>,
    /// 触发回滚时还原的检查点 id（无回滚为 None）。
    pub rollback_checkpoint: Option<String>,
}

impl DemoReport {
    /// 是否全程无停机地完成。
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.stop_reason == DemoStopReason::Completed
    }
}

/// 运行受控演示计划。
///
/// 逐步骤：① 硬暂停步骤过审批闸（非 Allow fail-closed）；② 需要时记检查点；
/// ③ 沙箱预闸（[`SandboxPolicy::gate_actions`]）；④ 复用 [`run_plan`] 执行单动作，
/// 经 [`DemoObserver`] 落 timeline/审计。任一步骤被拒/失败即停机；失败时若已有检查点，
/// 登记回滚兜底（真实字节回滚由真机层的 CheckpointStore 执行）。
pub fn run_demo<E, A, C>(
    executor: &E,
    observer: &DemoObserver,
    plan: &DemoPlan,
    approval: &A,
    checkpoints: &C,
    policy: &SandboxPolicy,
) -> DemoReport
where
    E: UiaActionExecutor + ?Sized,
    A: ApprovalDecider + ?Sized,
    C: CheckpointRecorder + ?Sized,
{
    let mut succeeded = 0u32;
    let mut recorded_checkpoints: Vec<String> = Vec::new();
    let mut stop_reason = DemoStopReason::Completed;
    let mut failed_at: Option<u32> = None;

    for (index, step) in plan.steps.iter().enumerate() {
        let action_index = u32::try_from(index).unwrap_or(u32::MAX);

        // ① 硬暂停审批闸：敏感步骤必须显式 Allow，Ask 也按未授权 fail-closed。
        if step.requires_approval {
            let decision = approval.decide(step);
            if decision != PolicyDecision::Allow {
                stop_reason = DemoStopReason::ApprovalDenied;
                failed_at = Some(action_index);
                break;
            }
        }

        // ② 动作前检查点（回滚兜底）。
        if step.checkpoint_before {
            recorded_checkpoints.push(checkpoints.record(action_index, &step.label));
        }

        // ③ 沙箱预闸：越界在执行器之前拦截，不留半动作。
        if let Err(err) = policy.gate_actions(std::slice::from_ref(&step.action)) {
            let _ = err; // 错误细节经 observer/报告码承载，这里只取停机语义。
            stop_reason = DemoStopReason::SandboxDenied;
            failed_at = Some(action_index);
            break;
        }

        // ④ 单动作执行（复用 run_plan 的失败停机与 observer 三时机）。
        match run_plan(executor, observer, std::slice::from_ref(&step.action)) {
            Ok(_) => succeeded += 1,
            Err(_) => {
                stop_reason = DemoStopReason::ActionFailed;
                failed_at = Some(action_index);
                break;
            }
        }
    }

    // 失败停机且有检查点：登记回滚兜底（真机层据此调 CheckpointStore::rollback）。
    let rollback_checkpoint = if stop_reason == DemoStopReason::Completed {
        None
    } else {
        recorded_checkpoints.last().cloned()
    };

    DemoReport {
        plan_id: plan.id.clone(),
        session_id: plan.session_id.clone(),
        succeeded_steps: succeeded,
        total_steps: u32::try_from(plan.steps.len()).unwrap_or(u32::MAX),
        stop_reason,
        failed_at,
        checkpoints: recorded_checkpoints,
        rollback_checkpoint,
    }
}

#[cfg(test)]
mod tests {
    use super::super::ComputerUseResult;
    use super::*;
    use crate::core::audit::AuditStore;
    use crate::core::eventbus::{DomainEvent, EventBus};
    use crate::core::storage::Db;
    use crate::core::timeline::TimelineEmitter;
    use std::sync::Mutex;

    /// 脚本化执行器：按队列返回预置结果，记录调用数。
    struct ScriptedExecutor {
        replies: Mutex<Vec<ComputerUseResult<ActionOutcome>>>,
        calls: AtomicU64,
    }

    impl ScriptedExecutor {
        fn ok_n(n: usize) -> Self {
            let mut replies = Vec::new();
            for _ in 0..n {
                replies.push(Ok(ActionOutcome {
                    action_index: 0,
                    detail: "ok".into(),
                    duration_ms: 0,
                }));
            }
            Self {
                replies: Mutex::new(replies),
                calls: AtomicU64::new(0),
            }
        }

        fn fail_after(n_ok: usize, err: ComputerUseError) -> Self {
            let mut replies = Vec::new();
            for _ in 0..n_ok {
                replies.push(Ok(ActionOutcome {
                    action_index: 0,
                    detail: "ok".into(),
                    duration_ms: 0,
                }));
            }
            replies.push(Err(err));
            Self {
                replies: Mutex::new(replies),
                calls: AtomicU64::new(0),
            }
        }

        fn call_count(&self) -> u64 {
            self.calls.load(Ordering::Relaxed)
        }
    }

    impl UiaActionExecutor for ScriptedExecutor {
        fn execute_action(&self, _action: &ComputerAction) -> ComputerUseResult<ActionOutcome> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            self.replies.lock().unwrap().remove(0)
        }
    }

    /// 装配内存 Db + 事件总线 + 审计/timeline，返回观察者与事件收集器。
    fn harness() -> (DemoObserver, Arc<Mutex<Vec<DomainEvent>>>, Arc<AuditStore>) {
        let db = Arc::new(Db::open_in_memory().expect("in-memory db"));
        let bus = Arc::new(EventBus::new());
        let events: Arc<Mutex<Vec<DomainEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let events_inner = Arc::clone(&events);
        bus.subscribe(move |event| events_inner.lock().unwrap().push(event.clone()));

        let audit = Arc::new(AuditStore::with_bus(Arc::clone(&db), Arc::clone(&bus)));
        let timeline = Arc::new(TimelineEmitter::new(Arc::clone(&bus)));
        let observer = DemoObserver::new("s1", Some(timeline), Some(Arc::clone(&audit)));
        (observer, events, audit)
    }

    fn strict_policy() -> SandboxPolicy {
        // M1 UIA 演示只申请 UiAutomation 资源、零文件根，最小权限。
        SandboxPolicy::strict(super::super::IsolationLevel::InProcess)
    }

    #[test]
    fn demo_app_wire_values_are_stable() {
        assert_eq!(DemoApp::Notepad.as_str(), "notepad");
        assert_eq!(DemoApp::Browser.as_str(), "browser");
        assert_eq!(DemoApp::Generic.as_str(), "generic");
        assert_eq!(
            serde_json::to_string(&DemoApp::Browser).unwrap(),
            "\"browser\""
        );
    }

    #[test]
    fn top7_plan_has_checkpoint_then_approval_steps() {
        let plan = DemoPlan::top7_scenario_3("s1");
        assert_eq!(plan.steps.len(), 2);
        assert!(plan.steps[0].checkpoint_before);
        assert!(!plan.steps[0].requires_approval);
        assert!(plan.steps[1].requires_approval);
        assert!(!plan.steps[1].checkpoint_before);
        assert_eq!(plan.steps[0].target_app, DemoApp::Notepad);
        assert_eq!(plan.steps[1].target_app, DemoApp::Browser);
    }

    #[test]
    fn full_success_runs_all_steps_and_writes_timeline_and_audit() {
        let (observer, events, audit) = harness();
        let plan = DemoPlan::top7_scenario_3("s1");
        let executor = ScriptedExecutor::ok_n(2);
        let approval = AlwaysAllow;
        let checkpoints = MemoryCheckpointRecorder::default();

        let report = run_demo(
            &executor,
            &observer,
            &plan,
            &approval,
            &checkpoints,
            &strict_policy(),
        );

        assert!(report.is_complete());
        assert_eq!(report.succeeded_steps, 2);
        assert_eq!(report.total_steps, 2);
        assert_eq!(report.failed_at, None);
        assert_eq!(report.checkpoints.len(), 1);
        assert_eq!(report.rollback_checkpoint, None);
        assert_eq!(executor.call_count(), 2);
        assert_eq!(checkpoints.recorded().len(), 1);

        // 每个动作 start(running)+success(done) 两个 timeline 事件 = 4。
        let captured = events.lock().unwrap();
        let timeline_events: Vec<_> = captured
            .iter()
            .filter(|e| matches!(e, DomainEvent::Timeline { .. }))
            .collect();
        assert_eq!(timeline_events.len(), 4);

        // 审计：每动作 ask/pending + allow/ok = 4 行。
        let chain = audit.task_chain("s1", None, 50).expect("task chain query");
        assert_eq!(chain.len(), 4);
        assert!(chain.iter().any(|r| r.decision == PolicyDecision::Ask));
        assert!(chain.iter().any(|r| r.decision == PolicyDecision::Allow));
    }

    #[test]
    fn approval_deny_stops_before_executor_and_is_fail_closed() {
        let (observer, _events, _audit) = harness();
        let plan = DemoPlan::top7_scenario_3("s1");
        let executor = ScriptedExecutor::ok_n(2);
        let checkpoints = MemoryCheckpointRecorder::default();

        let report = run_demo(
            &executor,
            &observer,
            &plan,
            &AlwaysDeny,
            &checkpoints,
            &strict_policy(),
        );

        // 第二步是硬暂停步骤：被拒后停机，执行器只跑了第一步。
        assert_eq!(report.stop_reason, DemoStopReason::ApprovalDenied);
        assert_eq!(report.failed_at, Some(1));
        assert_eq!(report.succeeded_steps, 1);
        assert_eq!(executor.call_count(), 1);
        // 第一步的检查点成为回滚兜底。
        assert_eq!(report.rollback_checkpoint.as_deref(), Some("cp-demo-0"));
    }

    #[test]
    fn action_failure_stops_and_marks_rollback_checkpoint() {
        let (observer, _events, audit) = harness();
        let plan = DemoPlan::top7_scenario_3("s1");
        let executor = ScriptedExecutor::fail_after(
            1,
            ComputerUseError::element_not_found(&super::super::ElementSelector::any()),
        );
        let checkpoints = MemoryCheckpointRecorder::default();

        let report = run_demo(
            &executor,
            &observer,
            &plan,
            &AlwaysAllow,
            &checkpoints,
            &strict_policy(),
        );

        assert_eq!(report.stop_reason, DemoStopReason::ActionFailed);
        assert_eq!(report.failed_at, Some(1));
        assert_eq!(report.succeeded_steps, 1);
        assert_eq!(report.rollback_checkpoint.as_deref(), Some("cp-demo-0"));

        // 失败动作落了 deny/error:code 审计。
        let chain = audit.task_chain("s1", None, 50).unwrap();
        assert!(chain
            .iter()
            .any(|r| r.decision == PolicyDecision::Deny && r.result.starts_with("error:")));
    }

    #[test]
    fn observer_survives_missing_timeline_and_audit() {
        let observer = DemoObserver::new("sX", None, None);
        // 无 timeline/audit 装配时三时机不 panic。
        observer.on_action_start(
            0,
            &ComputerAction::Invoke {
                selector: super::super::ElementSelector::any(),
            },
        );
        observer.on_action_success(&ActionOutcome {
            action_index: 0,
            detail: "x".into(),
            duration_ms: 1,
        });
        observer.on_action_failure(1, &ComputerUseError::Invalid("bad".into()));
    }
}
