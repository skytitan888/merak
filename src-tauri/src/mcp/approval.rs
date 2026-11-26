// SPDX-License-Identifier: MIT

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
//! - 非敏感动作（M1S15 起）：命中「始终允许」授权则自动 Allow（任一档位）；否则 Balanced 档
//!   自动 Allow、Strict 档保守 Ask。硬暂停四动作不被授权列表覆盖，恒走人工通道。
//!
//! 裁决语义（M1S14，与运行时拦截点对齐）：
//! - `Deny` → 工具不执行，返回 `mcp.runtime.approval_denied` 并落 denied 审计（本 Story 新增能力）。
//! - `Allow`/`Ask` → 放行，`Ask` 保留 M0「带审计放行」语义；M1S16 可把 Ask 收紧为「挂起不执行」。

use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::core::audit::PolicyDecision;
use crate::core::config::{ApprovalMode, ConfigStore, TrustedToolGrant};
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

/// 审批档位/授权的来源。
///
/// - [`ApprovalConfigSource::Snapshot`]：构造期固定档位、无授权列表（M1S14 形态，保留给单元测试
///   与无配置装配，行为与历史完全一致）。
/// - [`ApprovalConfigSource::Live`]：每次裁决前从 [`ConfigStore`] 热加载，档位切换与「始终允许」
///   授权在运行期即时生效（M1S15），无需重建 gate。
#[derive(Clone)]
enum ApprovalConfigSource {
    Snapshot { mode: ApprovalMode },
    Live { store: Arc<ConfigStore> },
}

impl std::fmt::Debug for ApprovalConfigSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApprovalConfigSource::Snapshot { mode } => {
                f.debug_struct("Snapshot").field("mode", mode).finish()
            }
            ApprovalConfigSource::Live { .. } => f.debug_struct("Live").finish_non_exhaustive(),
        }
    }
}

/// 真实策略审批门：组合无状态 [`PolicyEngine`]、审批档位与人工通道，实现 [`ApprovalGate`]。
pub struct PolicyApprovalGate {
    engine: PolicyEngine,
    source: ApprovalConfigSource,
    prompter: Arc<dyn ApprovalPrompter>,
}

impl std::fmt::Debug for PolicyApprovalGate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PolicyApprovalGate")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl PolicyApprovalGate {
    /// 快照构造：档位固定、不读授权列表（M1S14 语义，测试与无配置装配用）。
    #[must_use]
    pub fn new(mode: ApprovalMode, prompter: Arc<dyn ApprovalPrompter>) -> Self {
        Self {
            engine: PolicyEngine::new(),
            source: ApprovalConfigSource::Snapshot { mode },
            prompter,
        }
    }

    /// 热加载构造：每次裁决从配置存储读当前档位与「始终允许」授权（M1S15 生产装配）。
    #[must_use]
    pub fn with_config_store(store: Arc<ConfigStore>, prompter: Arc<dyn ApprovalPrompter>) -> Self {
        Self {
            engine: PolicyEngine::new(),
            source: ApprovalConfigSource::Live { store },
            prompter,
        }
    }

    /// 暴露分类器供运行时/审计/未来 IPC 层复用同一套动作归类。
    #[must_use]
    pub fn classify(request: &ToolCallRequest) -> Option<SensitiveAction> {
        classify_sensitive_action(&request.tool)
    }

    /// 读取当前档位与授权列表；读盘失败回落安全默认（Strict + 无授权），不阻断调用。
    fn current_config(&self) -> (ApprovalMode, Vec<TrustedToolGrant>) {
        match &self.source {
            ApprovalConfigSource::Snapshot { mode } => (*mode, Vec::new()),
            ApprovalConfigSource::Live { store } => match store.load() {
                Ok(config) => (config.approval_mode, config.trusted_tools),
                Err(err) => {
                    tracing::warn!(error = %err, "approval config load failed; failing closed to Strict");
                    (ApprovalMode::Strict, Vec::new())
                }
            },
        }
    }

    /// 该工具是否在「始终允许」授权列表内。
    fn is_trusted(grants: &[TrustedToolGrant], request: &ToolCallRequest) -> bool {
        let key = TrustedToolGrant::key(&request.server_id, &request.tool);
        grants.iter().any(|grant| grant.grant_key() == key)
    }
}

#[async_trait]
impl ApprovalGate for PolicyApprovalGate {
    async fn decide(&self, request: &ToolCallRequest) -> PolicyDecision {
        let (mode, grants) = self.current_config();
        let Some(action) = Self::classify(request) else {
            // 非硬暂停动作：
            // - 命中「始终允许」授权 → 自动 Allow（任一档位，授权是显式人工决定）。
            // - Balanced 档低风险动作 → 自动 Allow（M1S15 建模的宽松档位）。
            // - Strict 档且未授权 → 保守 Ask（保留 M0 审计语义）。
            if Self::is_trusted(&grants, request) {
                return PolicyDecision::Allow;
            }
            return match mode {
                ApprovalMode::Balanced => PolicyDecision::Allow,
                ApprovalMode::Strict => PolicyDecision::Ask,
            };
        };

        // 硬暂停四动作：即使被误记入授权列表也不自动放行——硬规则不可被授权关闭。
        // 授权对硬动作只在未来显式「本次放行」交互里有意义，这里恒走人工通道。
        let policy_request = PolicyRequest::new(action, request.audit_target());
        let verdict: PolicyVerdict = self.engine.evaluate(mode, &policy_request);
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

    // ---- M1S15：Balanced 自动放行 / Live 配置热加载 / 授权与硬规则边界 ----

    /// 测试用临时配置存储（tempfile 已是 dev-dependency）。
    fn temp_config_store() -> (Arc<ConfigStore>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(ConfigStore::new(dir.path().join("config.json")));
        (store, dir)
    }

    #[tokio::test]
    async fn balanced_mode_allows_non_sensitive_without_prompting() {
        // prompter 默认 Deny：若 Balanced 错误地进了人工通道，断言会失败。
        let gate = PolicyApprovalGate::new(
            ApprovalMode::Balanced,
            Arc::new(ScriptedPrompter::always(PolicyDecision::Deny)),
        );
        assert_eq!(
            gate.decide(&request_with_tool("read_file")).await,
            PolicyDecision::Allow
        );
    }

    #[tokio::test]
    async fn live_grant_allows_non_sensitive_even_in_strict_mode() {
        let (store, _dir) = temp_config_store();
        store
            .grant_trusted_tool("echo", "read_file", 1_700_000_000_000.0)
            .unwrap();
        // Strict 档默认对非敏感动作 Ask，但命中「始终允许」授权 → 自动 Allow。
        let gate = PolicyApprovalGate::with_config_store(
            Arc::clone(&store),
            Arc::new(ScriptedPrompter::always(PolicyDecision::Deny)),
        );
        assert_eq!(
            gate.decide(&request_with_tool("read_file")).await,
            PolicyDecision::Allow
        );
        // 未授权的另一工具在 Strict 下仍保守 Ask。
        assert_eq!(
            gate.decide(&request_with_tool("list_todos")).await,
            PolicyDecision::Ask
        );
    }

    #[tokio::test]
    async fn hard_gated_action_ignores_grant_and_always_reaches_prompter() {
        let (store, _dir) = temp_config_store();
        // 即使把删除动作本身写入授权，硬规则也不允许授权关闭人工裁决。
        store
            .grant_trusted_tool("echo", "delete_file", 1_700_000_000_000.0)
            .unwrap();
        let gate = PolicyApprovalGate::with_config_store(
            Arc::clone(&store),
            Arc::new(ScriptedPrompter::always(PolicyDecision::Allow)),
        );
        assert_eq!(
            gate.decide(&request_with_tool("delete_file")).await,
            PolicyDecision::Allow,
            "hard-gated action must be decided by the prompter, not the grant list"
        );
    }

    #[tokio::test]
    async fn live_store_read_failure_fails_closed_to_strict() {
        let dir = tempfile::tempdir().unwrap();
        // 把"配置文件"指向一个已存在的目录：load 必然读失败，gate 应回落 Strict 而非放行。
        let broken = Arc::new(ConfigStore::new(dir.path().to_path_buf()));
        let gate = PolicyApprovalGate::with_config_store(
            broken,
            Arc::new(ScriptedPrompter::always(PolicyDecision::Deny)),
        );
        // 非敏感动作在 Strict 回落下降级为保守 Ask，不自动 Allow。
        assert_eq!(
            gate.decide(&request_with_tool("read_file")).await,
            PolicyDecision::Ask
        );
    }
}
