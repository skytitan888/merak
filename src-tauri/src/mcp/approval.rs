//! 真实审批拦截器（M1S14，F3 核心）。
//!
//! 把 [`crate::core::policy::PolicyEngine`] 的硬暂停求值接进 [`super::ApprovalGate`]，
//! 替换 M0 的 `AskAndAllowGate` 占位（占位保留以兼容既有测试与无策略装配）。
//!
//! 分层与边界：
//! - **动作分类**（[`classify_sensitive_action`]）：M1 还没有工具级敏感性声明，按工具名
//!   关键词把调用归类到四个 [`SensitiveAction`] 之一；这是可单测的启发式占位，F3 最终形态
//!   改用工具清单上的显式动作注解，关键词表与优先级在 ADR-0029 登记。
//! - **策略求值**：命中硬暂停动作时交给无状态 `PolicyEngine`，四动作在 Strict/Balanced
//!   任一档位都得到 `Ask`（硬规则不可关）。
//! - **人工裁决**：[`ApprovalPrompter`] 是审批通道抽象，M1S14 只提供测试脚本替身与失败关闭
//!   默认实现；真实 IPC 弹窗通道在 M1S16 注入。
//! - 非敏感动作 M1S14 仍保守返回 `Ask`（与 M0 审计语义一致），Balanced 自动放行由 M1S15 建模。
//!
//! 裁决语义（M1S14，与运行时拦截点对齐）：
//! - `Deny` → 工具不执行，返回 `mcp.runtime.approval_denied` 并落 denied 审计（本 Story 新增能力）。
//! - `Allow`/`Ask` → 放行，`Ask` 保留 M0「带审计放行」语义；M1S16 可把 Ask 收紧为「挂起不执行」。

use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::core::audit::PolicyDecision;
use crate::core::config::ApprovalMode;
use crate::core::policy::{PolicyEngine, PolicyRequest, PolicyVerdict, SensitiveAction};

use super::runtime::ApprovalGate;
use super::types::ToolCallRequest;

/// 各硬暂停动作的关键词表（小写子串匹配）。
///
/// 顺序即优先级：当一个工具名同时命中多类时，按爆炸半径从大到小裁决
/// （付款 > 删除 > 提交 > 发信），保证分类是确定性的纯函数。
const PAYMENT_KEYWORDS: &[&str] = &[
    "pay",
    "charge",
    "invoice",
    "refund",
    "purchase",
    "transaction",
    "billing",
    "checkout",
];
const DELETE_KEYWORDS: &[&str] = &["delete", "remove", "drop", "destroy", "trash", "purge"];
const COMMIT_KEYWORDS: &[&str] = &["commit", "push", "merge", "deploy", "publish", "release"];
const SEND_MESSAGE_KEYWORDS: &[&str] = &["send", "mail", "email", "message", "sms", "notify"];

/// 按工具名把一次调用归类到硬暂停动作；不命中返回 `None`（非敏感动作）。
///
/// 纯函数、无 IO，便于穷举单测；匹配对小写工具名做子串包含判断。
#[must_use]
pub fn classify_sensitive_action(tool_name: &str) -> Option<SensitiveAction> {
    let name = tool_name.to_ascii_lowercase();
    // 显式优先级，新增关键词不改变裁决顺序。
    if PAYMENT_KEYWORDS.iter().any(|kw| name.contains(kw)) {
        Some(SensitiveAction::Payment)
    } else if DELETE_KEYWORDS.iter().any(|kw| name.contains(kw)) {
        Some(SensitiveAction::Delete)
    } else if COMMIT_KEYWORDS.iter().any(|kw| name.contains(kw)) {
        Some(SensitiveAction::Commit)
    } else if SEND_MESSAGE_KEYWORDS.iter().any(|kw| name.contains(kw)) {
        Some(SensitiveAction::SendMessage)
    } else {
        None
    }
}

/// 人工审批通道：对一个被硬暂停的调用给出最终三态裁决。
///
/// 实现方负责把 [`PolicyVerdict`] 呈现给用户并回收 Allow/Ask/Deny；M1S14 无 IPC 装配，
/// 测试用 [`ScriptedPrompter`]，无 UI 的默认装配用 [`DenyAllPrompter`] 失败关闭。
#[async_trait]
pub trait ApprovalPrompter: Send + Sync {
    /// `verdict` 是策略引擎对该硬暂停动作的求值结果（M1 恒为 Ask + 档位理由码）。
    async fn adjudicate(
        &self,
        request: &ToolCallRequest,
        action: SensitiveAction,
        verdict: &PolicyVerdict,
    ) -> PolicyDecision;
}

/// 失败关闭的默认通道：没有真实审批 UI 时，对任何硬暂停调用一律 Deny。
///
/// M1S16 接入 IPC 弹窗后由真实实现替换；显式 Deny 而非静默放行，避免「通道缺失=安全洞」。
#[derive(Debug, Clone, Copy, Default)]
pub struct DenyAllPrompter;

#[async_trait]
impl ApprovalPrompter for DenyAllPrompter {
    async fn adjudicate(
        &self,
        _request: &ToolCallRequest,
        _action: SensitiveAction,
        _verdict: &PolicyVerdict,
    ) -> PolicyDecision {
        PolicyDecision::Deny
    }
}

/// 测试脚本通道：按入队顺序返回预设裁决，用于确定性验证 Allow/Ask/Deny 三条路径。
#[derive(Debug, Default)]
pub struct ScriptedPrompter {
    decisions: Mutex<Vec<PolicyDecision>>,
}

impl ScriptedPrompter {
    #[must_use]
    pub fn new(decisions: Vec<PolicyDecision>) -> Self {
        Self {
            decisions: Mutex::new(decisions),
        }
    }

    /// 始终返回同一裁决的便捷构造。
    #[must_use]
    pub fn always(decision: PolicyDecision) -> Self {
        Self::new(vec![decision])
    }

    /// 取出下一个脚本裁决；队列耗尽时失败关闭（Deny），逼测试显式声明每次裁决。
    fn next_decision(&self) -> PolicyDecision {
        let mut guard = self.decisions.lock().expect("scripted prompter poisoned");
        if guard.is_empty() {
            PolicyDecision::Deny
        } else {
            guard.remove(0)
        }
    }
}

#[async_trait]
impl ApprovalPrompter for ScriptedPrompter {
    async fn adjudicate(
        &self,
        _request: &ToolCallRequest,
        _action: SensitiveAction,
        _verdict: &PolicyVerdict,
    ) -> PolicyDecision {
        self.next_decision()
    }
}

/// 真实策略审批门：组合无状态 [`PolicyEngine`]、审批档位与人工通道，实现 [`ApprovalGate`]。
pub struct PolicyApprovalGate {
    engine: PolicyEngine,
    mode: ApprovalMode,
    prompter: Arc<dyn ApprovalPrompter>,
}

impl std::fmt::Debug for PolicyApprovalGate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PolicyApprovalGate")
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}

impl PolicyApprovalGate {
    #[must_use]
    pub fn new(mode: ApprovalMode, prompter: Arc<dyn ApprovalPrompter>) -> Self {
        Self {
            engine: PolicyEngine::new(),
            mode,
            prompter,
        }
    }

    /// 暴露分类器供运行时/审计/未来 IPC 层复用同一套动作归类。
    #[must_use]
    pub fn classify(request: &ToolCallRequest) -> Option<SensitiveAction> {
        classify_sensitive_action(&request.tool)
    }
}

#[async_trait]
impl ApprovalGate for PolicyApprovalGate {
    async fn decide(&self, request: &ToolCallRequest) -> PolicyDecision {
        let Some(action) = Self::classify(request) else {
            // 非硬暂停动作：M1S14 保守 Ask（M0 兼容），Balanced 自动 Allow 留给 M1S15。
            return PolicyDecision::Ask;
        };
        let policy_request = PolicyRequest::new(action, request.audit_target());
        let verdict = self.engine.evaluate(self.mode, &policy_request);
        self.prompter.adjudicate(request, action, &verdict).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request_with_tool(tool: &str) -> ToolCallRequest {
        ToolCallRequest {
            server_id: "echo".into(),
            tool: tool.into(),
            arguments: serde_json::Map::new(),
            session_id: Some("s1".into()),
            timeout_ms: None,
        }
    }

    #[test]
    fn classifier_maps_tool_names_to_four_hard_gated_actions() {
        assert_eq!(
            classify_sensitive_action("stripe_create_payment"),
            Some(SensitiveAction::Payment)
        );
        assert_eq!(
            classify_sensitive_action("send_email"),
            Some(SensitiveAction::SendMessage)
        );
        assert_eq!(
            classify_sensitive_action("fs_delete_file"),
            Some(SensitiveAction::Delete)
        );
        assert_eq!(
            classify_sensitive_action("git_commit"),
            Some(SensitiveAction::Commit)
        );
        // 大小写不敏感。
        assert_eq!(
            classify_sensitive_action("DeleteFile"),
            Some(SensitiveAction::Delete)
        );
        // 非敏感工具不归类。
        assert_eq!(classify_sensitive_action("read_file"), None);
        assert_eq!(classify_sensitive_action("list_todos"), None);
    }

    #[test]
    fn classifier_prefers_payment_when_keywords_collide() {
        // 同时含 send 与 pay：付款爆炸半径更大，优先归 Payment。
        assert_eq!(
            classify_sensitive_action("send_payment"),
            Some(SensitiveAction::Payment)
        );
        // delete 与 message 冲突时删除优先于发信。
        assert_eq!(
            classify_sensitive_action("delete_message"),
            Some(SensitiveAction::Delete)
        );
    }

    #[tokio::test]
    async fn non_sensitive_tools_return_ask_without_prompting() {
        let prompter = Arc::new(ScriptedPrompter::always(PolicyDecision::Deny));
        let gate = PolicyApprovalGate::new(ApprovalMode::Strict, prompter);
        // 即使通道默认 Deny，非敏感动作也不进人工通道，保守 Ask。
        let decision = gate.decide(&request_with_tool("read_file")).await;
        assert_eq!(decision, PolicyDecision::Ask);
    }

    #[tokio::test]
    async fn all_four_actions_ask_in_both_modes_before_human_adjudication() {
        // 四动作 × 两档位全矩阵：硬规则保证策略层恒 Ask，再交人工裁决。
        for mode in [ApprovalMode::Strict, ApprovalMode::Balanced] {
            for action in SensitiveAction::ALL {
                let tool = match action {
                    SensitiveAction::Payment => "make_payment",
                    SensitiveAction::SendMessage => "send_message",
                    SensitiveAction::Delete => "delete_record",
                    SensitiveAction::Commit => "git_commit",
                };
                // 用脚本回显 Allow，验证 gate 不因档位不同而短路人工通道。
                let prompter = Arc::new(ScriptedPrompter::always(PolicyDecision::Allow));
                let gate = PolicyApprovalGate::new(mode, prompter);
                let decision = gate.decide(&request_with_tool(tool)).await;
                assert_eq!(
                    decision,
                    PolicyDecision::Allow,
                    "{action:?} in {mode:?} must reach the prompter"
                );
                assert!(action.is_hard_gated());
            }
        }
    }

    #[tokio::test]
    async fn human_deny_is_propagated_and_allow_and_ask_distinguished() {
        let request = request_with_tool("delete_file");
        let cases = [
            (PolicyDecision::Allow, PolicyDecision::Allow),
            (PolicyDecision::Ask, PolicyDecision::Ask),
            (PolicyDecision::Deny, PolicyDecision::Deny),
        ];
        for (scripted, expected) in cases {
            let prompter = Arc::new(ScriptedPrompter::always(scripted));
            let gate = PolicyApprovalGate::new(ApprovalMode::Strict, prompter);
            let decision = gate.decide(&request).await;
            assert_eq!(decision, expected);
        }
    }

    #[tokio::test]
    async fn deny_all_prompter_fails_closed_for_hard_gated_actions() {
        let gate = PolicyApprovalGate::new(ApprovalMode::Balanced, Arc::new(DenyAllPrompter));
        let decision = gate.decide(&request_with_tool("deploy_to_prod")).await;
        assert_eq!(decision, PolicyDecision::Deny);
    }

    #[tokio::test]
    async fn scripted_prompter_fails_closed_when_queue_exhausted() {
        // 只声明一次裁决，第二次调用队列耗尽 → Deny，防止测试漏声明却误放行。
        let prompter = Arc::new(ScriptedPrompter::new(vec![PolicyDecision::Allow]));
        let gate = PolicyApprovalGate::new(ApprovalMode::Strict, prompter);
        let req = request_with_tool("send_email");
        assert_eq!(gate.decide(&req).await, PolicyDecision::Allow);
        assert_eq!(gate.decide(&req).await, PolicyDecision::Deny);
    }
}
