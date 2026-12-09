// SPDX-License-Identifier: MIT

//! ACP 权限审批桥（M2S4）：把 agent 反向发来的 `session/request_permission`
//! 接进 M1 已建的策略引擎与单一人工审批通道，不另造枚举、不另建人工通道。
//!
//! 数据流（agent → Merak → 人 → agent）：
//! 1. 对端 agent 在工具调用前发反向 JSON-RPC 请求 `session/request_permission`，
//!    状态机把它收进 inbox（见 `session.rs`），平台读任务取出后交给本模块。
//! 2. [`AcpPermissionRequest`] 用 ACP v1 SDK 类型强类型解析请求，取出工具名与选项。
//! 3. 工具名经与 MCP **同一套** [`crate::mcp::classify_sensitive_action`] 归类到四个
//!    [`SensitiveAction`]；命中硬暂停动作时，[`PolicyEngine`] 在 Strict/Balanced 任一档
//!    都给出 `Ask`——硬规则不可被档位或「始终允许」关闭（ADR-0064）。
//! 4. 人工裁决经共享的 [`ApprovalRegistry`] + [`EventBus`] 推给前端，复用 M1S16 的
//!    `list_pending_approvals` / `submit_approval_decision` 两个 specta 命令与既有弹窗，
//!    target 以 `acp.` 前缀与 MCP 通道区分，决策三态复用 [`PolicyDecision`]。
//! 5. 裁决由 [`permission_response_value`] 映射回 ACP `RequestPermissionResponse`：
//!    `Allow*` → 选中对应的 allow 选项、`Reject*`/通道关闭 → 选中 reject 选项或回
//!    `cancelled`。`AllowAlways` 只被当作**这一次**放行，绝不据此持久授权硬动作。
//!
//! 分层：纯函数（解析/分类/选项映射）不做 IO、可离线穷举单测；async 的人工等待隔离在
//! [`AcpApprovalPrompter`] 之后，平台无关的状态机保持 sync、不持锁等人工。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use agent_client_protocol::v1::schema::{
    PermissionOption, PermissionOptionKind, RequestPermissionOutcome, RequestPermissionRequest,
    RequestPermissionResponse, SelectedPermissionOutcome,
};

use crate::core::audit::{AuditEntry, AuditStore, PolicyDecision};
use crate::core::config::{ApprovalMode, ConfigStore};
use crate::core::eventbus::{DomainEvent, EventBus};
use crate::core::policy::{PolicyEngine, PolicyRequest, SensitiveAction};
use crate::mcp::{classify_sensitive_action, ApprovalRegistry};

use super::error::{AcpRuntimeError, AcpRuntimeResult};

/// 方法名（SDK 常量为 `pub(crate)`，按 ACP v1 规范显式声明，与 `session::method` 对齐）。
pub const SESSION_REQUEST_PERMISSION: &str = "session/request_permission";

/// 从一条 ACP 权限请求中提炼的领域视图：只保留审批桥需要的字段，隔离 SDK 的
/// `non_exhaustive` 结构，使纯函数裁决不直接依赖传输层类型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpPermissionRequest {
    /// 对端会话 id（审计归属）。
    pub session_id: String,
    /// 触发审批的工具调用 id（ACP ToolCallId，审计关联用）。
    pub tool_call_id: String,
    /// 工具名（可能缺失——ACP 的 ToolCallUpdate 仅 toolCallId 必填，分类须容错 None）。
    pub tool_name: Option<String>,
    /// 人可读标题（透传给人工通道展示，可为空串）。
    pub title: Option<String>,
    /// 对端提供的可选项（含 optionId / name / kind）。
    pub options: Vec<PermissionOption>,
}

impl AcpPermissionRequest {
    /// 从 SDK 强类型请求构造领域视图。
    #[must_use]
    pub fn from_sdk(request: &RequestPermissionRequest) -> Self {
        Self {
            session_id: request.session_id.0.to_string(),
            tool_call_id: request.tool_call.tool_call_id.0.to_string(),
            tool_name: request.tool_call.fields.name.clone(),
            title: request.tool_call.fields.title.clone(),
            options: request.options.clone(),
        }
    }

    /// 从反向请求的原始 `params` JSON 强类型解析后构造；坏负载返回协议错误（失败关闭）。
    pub fn from_params_value(agent_id: &str, params: &Value) -> AcpRuntimeResult<Self> {
        let request: RequestPermissionRequest =
            serde_json::from_value(params.clone()).map_err(|e| AcpRuntimeError::Protocol {
                agent_id: agent_id.to_string(),
                detail: format!("invalid session/request_permission params: {e}"),
            })?;
        Ok(Self::from_sdk(&request))
    }

    /// 审计/展示用作用对象，`acp.` 前缀与 MCP 的 `mcp.` 通道区分。
    #[must_use]
    pub fn audit_target(&self) -> String {
        match &self.tool_name {
            Some(name) => format!("acp.{name}"),
            None => format!("acp.tool_call.{}", self.tool_call_id),
        }
    }
}

/// 从工具名解析硬暂停动作；工具名缺失或不命中关键词时返回 `None`（非敏感动作）。
///
/// 复用 MCP 的同一分类器，保证两个通道的动作归类零漂移（关键词表与优先级单一来源）。
#[must_use]
pub fn classify_acp_tool(tool_name: Option<&str>) -> Option<SensitiveAction> {
    tool_name.and_then(classify_sensitive_action)
}

/// 纯策略裁决：给定档位与权限请求，返回硬暂停动作（若命中）与策略引擎判定。
///
/// 这是无 IO 的核心，可离线穷举：硬暂停动作在任一档位都得到 `Ask`，
/// 非敏感动作在 Balanced 自动 `Allow`、Strict 保守 `Ask`（与 MCP PolicyApprovalGate 同语义）。
#[must_use]
pub fn evaluate_permission(
    mode: ApprovalMode,
    request: &AcpPermissionRequest,
) -> (Option<SensitiveAction>, PolicyDecision) {
    let engine = PolicyEngine::new();
    match classify_acp_tool(request.tool_name.as_deref()) {
        Some(action) => {
            // 硬暂停：硬规则恒 Ask，档位只改变理由码，绝不自动 Allow。
            let verdict =
                engine.evaluate(mode, &PolicyRequest::new(action, request.audit_target()));
            (Some(action), verdict.decision)
        }
        None => {
            // 非敏感动作：Balanced 自动放行，Strict 保守抬到人工（无独立 grant 列表，
            // ACP 的「始终允许」授权记忆留待后续 Story，本卡不持久化任何授权）。
            let decision = match mode {
                ApprovalMode::Balanced => PolicyDecision::Allow,
                ApprovalMode::Strict => PolicyDecision::Ask,
            };
            (None, decision)
        }
    }
}

/// 在对端给出的选项里找第一个匹配 kind 的 optionId。
fn first_option_id_of_kind(
    options: &[PermissionOption],
    want: PermissionOptionKind,
) -> Option<String> {
    options
        .iter()
        .find(|opt| opt.kind == want)
        .map(|opt| opt.option_id.0.to_string())
}

/// 把人工三态裁决映射为 ACP `RequestPermissionResponse` 的 JSON result。
///
/// 映射规则（失败关闭，绝不臆造放行）：
/// - [`PolicyDecision::Allow`]：优先 `allow_once`，其次 `allow_always`。注意 `allow_always`
///   仅表示「这一次回应选中该选项」，Merak **不**据此写入任何持久授权——硬动作下次仍走人工。
/// - [`PolicyDecision::Deny`] / [`PolicyDecision::Ask`]：优先 `reject_once`，其次
///   `reject_always`；对端未提供任何 reject 选项时回 `cancelled`（ACP 合法 outcome，
///   agent 据此中止本次工具调用，等效不放行）。
#[must_use]
pub fn permission_response_value(
    request: &AcpPermissionRequest,
    decision: PolicyDecision,
) -> Value {
    let outcome = match decision {
        PolicyDecision::Allow => {
            let option_id =
                first_option_id_of_kind(&request.options, PermissionOptionKind::AllowOnce).or_else(
                    || first_option_id_of_kind(&request.options, PermissionOptionKind::AllowAlways),
                );
            match option_id {
                Some(option_id) => {
                    RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(option_id))
                }
                // 对端连一个 allow 选项都没给：不能放行，失败关闭为 cancelled。
                None => RequestPermissionOutcome::Cancelled,
            }
        }
        PolicyDecision::Deny | PolicyDecision::Ask => {
            let option_id =
                first_option_id_of_kind(&request.options, PermissionOptionKind::RejectOnce)
                    .or_else(|| {
                        first_option_id_of_kind(
                            &request.options,
                            PermissionOptionKind::RejectAlways,
                        )
                    });
            match option_id {
                Some(option_id) => {
                    RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(option_id))
                }
                None => RequestPermissionOutcome::Cancelled,
            }
        }
    };
    serde_json::to_value(RequestPermissionResponse::new(outcome))
        .expect("RequestPermissionResponse is always serializable")
}

/// 无安全装配（未注入 [`PermissionService`]）时的失败关闭响应。
///
/// 回 ACP 合法的 `cancelled` outcome，让 agent 中止本次工具调用而不是永久挂起；
/// 绝不臆造一个 allow 选项放行。
#[must_use]
pub fn denied_response_value() -> Value {
    serde_json::to_value(RequestPermissionResponse::new(
        RequestPermissionOutcome::Cancelled,
    ))
    .expect("cancelled RequestPermissionResponse is always serializable")
}

/// 人工审批通道（ACP 侧）：把一次权限请求呈现给用户并回收三态裁决。
///
/// 与 [`crate::mcp::approval::ApprovalPrompter`] 同构但入参是 ACP 领域类型，避免 ACP 依赖
/// MCP 的 `ToolCallRequest`。生产实现 [`IpcAcpApprovalPrompter`] 复用共享审批注册表。
#[async_trait]
pub trait AcpApprovalPrompter: Send + Sync {
    /// `action` 为命中的硬暂停动作（非敏感动作为 `None`）；实现返回最终人工裁决。
    async fn adjudicate(
        &self,
        request: &AcpPermissionRequest,
        action: Option<SensitiveAction>,
    ) -> PolicyDecision;
}

/// 失败关闭的默认通道：没有真实审批 UI 时对任何权限请求一律 Deny，避免「通道缺失=放行」。
#[derive(Debug, Clone, Copy, Default)]
pub struct DenyAllAcpPrompter;

#[async_trait]
impl AcpApprovalPrompter for DenyAllAcpPrompter {
    async fn adjudicate(
        &self,
        _request: &AcpPermissionRequest,
        _action: Option<SensitiveAction>,
    ) -> PolicyDecision {
        PolicyDecision::Deny
    }
}

/// IPC 人工通道：经共享 [`ApprovalRegistry`] 登记待决请求、经 [`EventBus`] 发
/// `approval:request`，阻塞等前端 `submit_approval_decision` 回收裁决；通道关闭失败关闭。
///
/// 复用 M1S16 的注册表与两个 specta 命令，因此 ACP 审批与 MCP 审批在前端是同一张待决列表、
/// 同一个弹窗，仅 target/action 线值不同。
#[derive(Clone)]
pub struct IpcAcpApprovalPrompter {
    registry: ApprovalRegistry,
    bus: Arc<EventBus>,
}

impl std::fmt::Debug for IpcAcpApprovalPrompter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IpcAcpApprovalPrompter")
            .finish_non_exhaustive()
    }
}

impl IpcAcpApprovalPrompter {
    #[must_use]
    pub fn new(registry: ApprovalRegistry, bus: Arc<EventBus>) -> Self {
        Self { registry, bus }
    }
}

#[async_trait]
impl AcpApprovalPrompter for IpcAcpApprovalPrompter {
    async fn adjudicate(
        &self,
        request: &AcpPermissionRequest,
        action: Option<SensitiveAction>,
    ) -> PolicyDecision {
        // 动作线值：命中硬暂停用其稳定线值；非敏感动作统一归 "tool_call"（IPC 弹窗按此渲染）。
        let action_line = action.map_or("tool_call", SensitiveAction::as_str);
        let target = request.audit_target();
        // server_id 槽承载 ACP agent 工具名/工具调用坐标：用工具名（缺失则 toolCallId），
        // 与 MCP 的 (server_id, tool) 结构对齐，前端不从 target 反解。
        let tool = request
            .tool_name
            .clone()
            .unwrap_or_else(|| request.tool_call_id.clone());
        let (request_id, receiver) = self
            .registry
            .register(
                action_line,
                target.clone(),
                "acp".to_string(),
                tool,
                Some(request.session_id.clone()),
            )
            .await;
        self.bus.publish(&DomainEvent::ApprovalRequest {
            request_id,
            action: action_line.to_string(),
            target,
        });
        // oneshot 关闭（注册表被清/会话销毁）→ Deny，失败关闭，绝不静默放行。
        match receiver.await {
            Ok(decision) => decision,
            Err(_) => PolicyDecision::Deny,
        }
    }
}

/// 审批档位来源（与 MCP `ApprovalConfigSource` 同构）：快照用于测试，Live 每次裁决热加载。
#[derive(Clone)]
enum ModeSource {
    Snapshot { mode: ApprovalMode },
    Live { store: Arc<ConfigStore> },
}

impl std::fmt::Debug for ModeSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ModeSource::Snapshot { mode } => {
                f.debug_struct("Snapshot").field("mode", mode).finish()
            }
            ModeSource::Live { .. } => f.debug_struct("Live").finish_non_exhaustive(),
        }
    }
}

/// ACP 权限审批门：组合无状态策略引擎、档位来源与人工通道，产出最终三态裁决。
pub struct AcpPermissionGate {
    source: ModeSource,
    prompter: Arc<dyn AcpApprovalPrompter>,
}

impl std::fmt::Debug for AcpPermissionGate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AcpPermissionGate")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl AcpPermissionGate {
    /// 快照构造：档位固定（测试与无配置装配）。
    #[must_use]
    pub fn new(mode: ApprovalMode, prompter: Arc<dyn AcpApprovalPrompter>) -> Self {
        Self {
            source: ModeSource::Snapshot { mode },
            prompter,
        }
    }

    /// 热加载构造：每次裁决从配置存储读当前档位（生产装配）。
    #[must_use]
    pub fn with_config_store(
        store: Arc<ConfigStore>,
        prompter: Arc<dyn AcpApprovalPrompter>,
    ) -> Self {
        Self {
            source: ModeSource::Live { store },
            prompter,
        }
    }

    /// 读当前档位；读盘失败回落安全默认 Strict（不阻断、不放行）。
    fn current_mode(&self) -> ApprovalMode {
        match &self.source {
            ModeSource::Snapshot { mode } => *mode,
            ModeSource::Live { store } => match store.load() {
                Ok(config) => config.approval_mode,
                Err(err) => {
                    tracing::warn!(error = %err, "ACP approval config load failed; failing closed to Strict");
                    ApprovalMode::Strict
                }
            },
        }
    }

    /// 裁决一次 ACP 权限请求，返回（硬暂停动作，最终决策）。
    pub async fn decide(
        &self,
        request: &AcpPermissionRequest,
    ) -> (Option<SensitiveAction>, PolicyDecision) {
        let mode = self.current_mode();
        let (action, policy_decision) = evaluate_permission(mode, request);
        // 策略层已自动 Allow（仅可能发生在 Balanced 的非敏感动作）→ 不打扰人工。
        if policy_decision == PolicyDecision::Allow {
            return (action, PolicyDecision::Allow);
        }
        // 其余（硬暂停 Ask，或 Strict 下非敏感 Ask）一律走人工通道，由人做最终决定。
        let human = self.prompter.adjudicate(request, action).await;
        (action, human)
    }
}

/// ACP 权限服务：编排「策略裁决 → 人工通道 → 审计闭环 → ACP 响应」的完整一次审批。
///
/// 平台无关（不碰 tokio/tauri），平台读任务只负责把 inbox 里的请求喂给
/// [`PermissionService::handle`] 并把返回的 JSON 写回传输，因此整条审批链可用内存库离线单测。
///
/// 审计（对齐 MCP `McpHub::call_tool` 的双记录范式，action 复用 `tool_call.*` 族、
/// target 以 `acp.` 前缀区分通道，不新增审计枚举）：
/// - 每次审批恒落一条 `tool_call.approval`（result=pending，承载真实三态决策）；
/// - 人工 `Deny` 再补一条 `tool_call.result`（result=denied），且本服务返回 `cancelled`
///   让 agent 中止工具调用——拒绝时工具绝不执行。
///
/// 审计写失败不阻断审批本身（与 MCP 一致：记录失败经日志/总线暴露，但不改变安全决策）。
#[derive(Debug)]
pub struct PermissionService {
    gate: AcpPermissionGate,
    audit: Arc<AuditStore>,
    next_seq: AtomicU64,
}

impl PermissionService {
    #[must_use]
    pub fn new(gate: AcpPermissionGate, audit: Arc<AuditStore>) -> Self {
        Self {
            gate,
            audit,
            next_seq: AtomicU64::new(1),
        }
    }

    fn next_id(&self) -> String {
        let seq = self.next_seq.fetch_add(1, Ordering::SeqCst);
        format!("acp-call-{seq}")
    }

    fn record(&self, entry: AuditEntry) {
        if let Err(err) = self.audit.record(entry) {
            // 审计落库失败不改变安全裁决，仅记录（E1S6 日志底座负责落盘）。
            tracing::warn!(error = %err, "ACP approval audit write failed");
        }
    }

    /// 处理一条已解析的权限请求，返回应写回 agent 的 JSON-RPC `result` 负载。
    pub async fn handle(&self, request: &AcpPermissionRequest) -> Value {
        let call_id = self.next_id();
        let target = request.audit_target();
        let session_id = Some(request.session_id.clone());

        let (action, decision) = self.gate.decide(request).await;
        let _ = action; // 动作已在 gate 内用于策略求值；审计 action 线值复用 tool_call 族。

        // 1. 审批态审计（真实三态决策）。
        self.record(AuditEntry {
            id: format!("{call_id}-approval"),
            action: "tool_call.approval".to_string(),
            target: target.clone(),
            decision,
            result: "pending".to_string(),
            session_id: session_id.clone(),
            checkpoint_id: None,
        });

        // 2. 拒绝：补 denied 结果审计；ACP 响应回 cancelled/拒绝选项，agent 据此不执行工具。
        if decision == PolicyDecision::Deny {
            self.record(AuditEntry {
                id: format!("{call_id}-result"),
                action: "tool_call.result".to_string(),
                target,
                decision: PolicyDecision::Deny,
                result: "denied".to_string(),
                session_id,
                checkpoint_id: None,
            });
        }

        permission_response_value(request, decision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::ConfigStore;

    /// 脚本化人工通道：按队列返回裁决，耗尽回落 Deny（失败关闭）。
    #[derive(Default)]
    struct ScriptedAcpPrompter {
        decisions: std::sync::Mutex<Vec<PolicyDecision>>,
    }

    impl ScriptedAcpPrompter {
        fn always(decision: PolicyDecision) -> Arc<dyn AcpApprovalPrompter> {
            Arc::new(Self {
                decisions: std::sync::Mutex::new(vec![decision]),
            })
        }
    }

    #[async_trait]
    impl AcpApprovalPrompter for ScriptedAcpPrompter {
        async fn adjudicate(
            &self,
            _request: &AcpPermissionRequest,
            _action: Option<SensitiveAction>,
        ) -> PolicyDecision {
            let mut guard = self.decisions.lock().unwrap();
            if guard.is_empty() {
                PolicyDecision::Deny
            } else {
                guard.remove(0)
            }
        }
    }

    fn option(kind: PermissionOptionKind, id: &'static str) -> PermissionOption {
        PermissionOption::new(id, id, kind)
    }

    fn full_options() -> Vec<PermissionOption> {
        vec![
            option(PermissionOptionKind::AllowOnce, "allow-once"),
            option(PermissionOptionKind::AllowAlways, "allow-always"),
            option(PermissionOptionKind::RejectOnce, "reject-once"),
            option(PermissionOptionKind::RejectAlways, "reject-always"),
        ]
    }

    fn request_with_tool(tool: Option<&str>) -> AcpPermissionRequest {
        AcpPermissionRequest {
            session_id: "sess-1".into(),
            tool_call_id: "call-1".into(),
            tool_name: tool.map(str::to_string),
            title: Some("Approve?".into()),
            options: full_options(),
        }
    }

    #[test]
    fn classifier_reuses_mcp_keywords_and_tolerates_missing_name() {
        assert_eq!(
            classify_acp_tool(Some("stripe_create_payment")),
            Some(SensitiveAction::Payment)
        );
        assert_eq!(
            classify_acp_tool(Some("fs_delete_file")),
            Some(SensitiveAction::Delete)
        );
        // 工具名缺失（ACP 仅保证 toolCallId）→ None，不 panic。
        assert_eq!(classify_acp_tool(None), None);
        assert_eq!(classify_acp_tool(Some("read_file")), None);
    }

    #[test]
    fn hard_gated_actions_ask_in_both_modes_even_with_allow_always_option() {
        // 四动作 × 两档位：策略层恒 Ask，绝不因 Balanced 或选项里有 allow_always 而自动放行。
        for mode in [ApprovalMode::Strict, ApprovalMode::Balanced] {
            for action in SensitiveAction::ALL {
                let tool = match action {
                    SensitiveAction::Payment => "make_payment",
                    SensitiveAction::SendMessage => "send_email",
                    SensitiveAction::Delete => "delete_record",
                    SensitiveAction::Commit => "git_commit",
                };
                let request = request_with_tool(Some(tool));
                let (classified, decision) = evaluate_permission(mode, &request);
                assert_eq!(classified, Some(action));
                assert_eq!(
                    decision,
                    PolicyDecision::Ask,
                    "{action:?} in {mode:?} must Ask"
                );
                assert!(action.is_hard_gated());
            }
        }
    }

    #[test]
    fn non_sensitive_balanced_allows_but_strict_asks() {
        let request = request_with_tool(Some("read_file"));
        let (action, balanced) = evaluate_permission(ApprovalMode::Balanced, &request);
        assert_eq!(action, None);
        assert_eq!(balanced, PolicyDecision::Allow);
        let (_, strict) = evaluate_permission(ApprovalMode::Strict, &request);
        assert_eq!(strict, PolicyDecision::Ask);
    }

    #[test]
    fn allow_decision_prefers_allow_once_and_never_persists_allow_always() {
        let request = request_with_tool(Some("delete_record"));
        let value = permission_response_value(&request, PolicyDecision::Allow);
        // 优先 allow_once，而非 allow_always——硬动作不持久授权。
        // 线格式：RequestPermissionResponse{ outcome: <internally tagged> }，故多一层。
        assert_eq!(value["outcome"]["outcome"], serde_json::json!("selected"));
        assert_eq!(
            value["outcome"]["optionId"],
            serde_json::json!("allow-once")
        );
    }

    #[test]
    fn deny_prefers_reject_once_and_falls_back_to_cancelled() {
        let request = request_with_tool(Some("delete_record"));
        let value = permission_response_value(&request, PolicyDecision::Deny);
        assert_eq!(value["outcome"]["outcome"], serde_json::json!("selected"));
        assert_eq!(
            value["outcome"]["optionId"],
            serde_json::json!("reject-once")
        );

        // 对端只给 allow 选项、没有任何 reject 选项 → 回 cancelled（不放行）。
        let allow_only = AcpPermissionRequest {
            options: vec![option(PermissionOptionKind::AllowOnce, "only-allow")],
            ..request_with_tool(Some("delete_record"))
        };
        let cancelled = permission_response_value(&allow_only, PolicyDecision::Deny);
        assert_eq!(
            cancelled["outcome"]["outcome"],
            serde_json::json!("cancelled")
        );
    }

    #[test]
    fn allow_without_any_allow_option_fails_closed_to_cancelled() {
        let reject_only = AcpPermissionRequest {
            options: vec![option(PermissionOptionKind::RejectOnce, "only-reject")],
            ..request_with_tool(Some("pay"))
        };
        let value = permission_response_value(&reject_only, PolicyDecision::Allow);
        assert_eq!(value["outcome"]["outcome"], serde_json::json!("cancelled"));
    }

    #[test]
    fn audit_target_uses_acp_prefix_and_handles_missing_tool_name() {
        assert_eq!(request_with_tool(Some("bash")).audit_target(), "acp.bash");
        assert_eq!(
            request_with_tool(None).audit_target(),
            "acp.tool_call.call-1"
        );
    }

    #[tokio::test]
    async fn gate_auto_allows_balanced_non_sensitive_without_prompting() {
        // prompter 恒 Deny：若错误地进了人工通道，断言会失败。
        let gate = AcpPermissionGate::new(
            ApprovalMode::Balanced,
            ScriptedAcpPrompter::always(PolicyDecision::Deny),
        );
        let (action, decision) = gate.decide(&request_with_tool(Some("read_file"))).await;
        assert_eq!(action, None);
        assert_eq!(decision, PolicyDecision::Allow);
    }

    #[tokio::test]
    async fn gate_hard_gated_action_always_reaches_prompter() {
        let gate = AcpPermissionGate::new(
            ApprovalMode::Balanced,
            ScriptedAcpPrompter::always(PolicyDecision::Allow),
        );
        let (action, decision) = gate.decide(&request_with_tool(Some("delete_record"))).await;
        assert_eq!(action, Some(SensitiveAction::Delete));
        assert_eq!(decision, PolicyDecision::Allow);
    }

    #[tokio::test]
    async fn deny_all_prompter_fails_closed() {
        let gate = AcpPermissionGate::new(ApprovalMode::Strict, Arc::new(DenyAllAcpPrompter));
        let (_, decision) = gate.decide(&request_with_tool(Some("deploy_prod"))).await;
        assert_eq!(decision, PolicyDecision::Deny);
    }

    #[tokio::test]
    async fn live_store_read_failure_fails_closed_to_strict() {
        let dir = tempfile::tempdir().unwrap();
        // 指向已存在目录：load 必然失败，gate 回落 Strict（非敏感动作保守 Ask → 进人工）。
        let broken = Arc::new(ConfigStore::new(dir.path().to_path_buf()));
        let gate = AcpPermissionGate::with_config_store(
            broken,
            ScriptedAcpPrompter::always(PolicyDecision::Deny),
        );
        let (_, decision) = gate.decide(&request_with_tool(Some("read_file"))).await;
        assert_eq!(decision, PolicyDecision::Deny);
    }

    #[test]
    fn parses_permission_params_from_sdk_json() {
        let params = serde_json::json!({
            "sessionId": "sess-x",
            "toolCall": { "toolCallId": "call-7", "name": "rm_rf", "title": "delete" },
            "options": [
                { "optionId": "o1", "name": "Allow once", "kind": "allow_once" },
                { "optionId": "o2", "name": "Reject", "kind": "reject_once" }
            ]
        });
        let parsed = AcpPermissionRequest::from_params_value("agent", &params).unwrap();
        assert_eq!(parsed.session_id, "sess-x");
        assert_eq!(parsed.tool_call_id, "call-7");
        assert_eq!(parsed.tool_name.as_deref(), Some("rm_rf"));
        assert_eq!(parsed.options.len(), 2);
    }

    #[test]
    fn malformed_params_return_protocol_error() {
        let err =
            AcpPermissionRequest::from_params_value("agent", &serde_json::json!({})).unwrap_err();
        assert_eq!(err.code(), "acp.protocol_error");
    }

    // ---- PermissionService：审计闭环（内存库离线驱动）----

    use crate::core::audit::{AuditFilter, AuditStore};
    use crate::core::storage::Db;

    fn service_with(
        mode: ApprovalMode,
        prompter: Arc<dyn AcpApprovalPrompter>,
    ) -> (PermissionService, Arc<Db>) {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let audit = Arc::new(AuditStore::new(Arc::clone(&db)));
        let gate = AcpPermissionGate::new(mode, prompter);
        (PermissionService::new(gate, audit), db)
    }

    #[tokio::test]
    async fn deny_records_approval_and_denied_result_and_returns_reject_option() {
        let (service, db) = service_with(
            ApprovalMode::Strict,
            ScriptedAcpPrompter::always(PolicyDecision::Deny),
        );
        let request = request_with_tool(Some("delete_record"));
        let value = service.handle(&request).await;
        // 响应选中 reject-once（不放行）；线格式嵌套一层 outcome。
        assert_eq!(value["outcome"]["outcome"], serde_json::json!("selected"));
        assert_eq!(
            value["outcome"]["optionId"],
            serde_json::json!("reject-once")
        );

        let store = AuditStore::new(db);
        let records = store
            .query(&AuditFilter::default(), 50)
            .expect("audit query");
        // 双记录：approval(pending→deny 决策) + result(denied)。查询按时间倒序返回，
        // 用 action 定位而非下标，避免对排序的隐式依赖。
        assert_eq!(records.len(), 2);
        let approval = records
            .iter()
            .find(|r| r.action == "tool_call.approval")
            .expect("approval record");
        let result = records
            .iter()
            .find(|r| r.action == "tool_call.result")
            .expect("denied result record");
        assert_eq!(approval.decision, PolicyDecision::Deny);
        assert_eq!(approval.result, "pending");
        assert_eq!(approval.target, "acp.delete_record");
        assert_eq!(approval.session_id.as_deref(), Some("sess-1"));
        assert_eq!(result.decision, PolicyDecision::Deny);
        assert_eq!(result.result, "denied");
    }

    #[tokio::test]
    async fn allow_records_single_approval_without_denied_result() {
        let (service, db) = service_with(
            ApprovalMode::Strict,
            ScriptedAcpPrompter::always(PolicyDecision::Allow),
        );
        let request = request_with_tool(Some("git_commit"));
        let value = service.handle(&request).await;
        assert_eq!(
            value["outcome"]["optionId"],
            serde_json::json!("allow-once")
        );

        let store = AuditStore::new(db);
        let records = store.query(&AuditFilter::default(), 50).unwrap();
        // 仅一条审批记录，无 denied result。
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].action, "tool_call.approval");
        assert_eq!(records[0].decision, PolicyDecision::Allow);
    }

    #[tokio::test]
    async fn balanced_non_sensitive_auto_allows_without_prompt_and_audits() {
        // prompter 恒 Deny：Balanced 非敏感动作应自动 Allow，绝不进人工通道。
        let (service, db) = service_with(
            ApprovalMode::Balanced,
            ScriptedAcpPrompter::always(PolicyDecision::Deny),
        );
        let request = request_with_tool(Some("read_file"));
        let value = service.handle(&request).await;
        assert_eq!(
            value["outcome"]["optionId"],
            serde_json::json!("allow-once")
        );

        let store = AuditStore::new(db);
        let records = store.query(&AuditFilter::default(), 50).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].decision, PolicyDecision::Allow);
    }

    #[tokio::test]
    async fn sequential_calls_get_unique_audit_ids() {
        let (service, _db) = service_with(
            ApprovalMode::Balanced,
            ScriptedAcpPrompter::always(PolicyDecision::Allow),
        );
        let request = request_with_tool(Some("read_file"));
        service.handle(&request).await;
        service.handle(&request).await;
        // 不 panic 且两条审批 id 不同（由 AtomicU64 保证）；通过审计数量侧面验证。
        let records = service.audit.query(&AuditFilter::default(), 50).unwrap();
        let ids: Vec<&str> = records.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
    }
}
