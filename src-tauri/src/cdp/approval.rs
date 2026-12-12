// SPDX-License-Identifier: MIT

//! 浏览器动作审批桥（M2S16）：把 CDP 受控动作接进 M1 已建的策略引擎与单一人工审批通道，
//! 不另造枚举、不另建人工通道。
//!
//! 数据流（agent 动作 → Merak → 人 → 动作是否放行）：
//! 1. 动作执行前，组合闸门 [`BrowserControlGate`] 先经 [`super::takeover::BrowserTakeover`]
//!    等待人工接管结束——人接管浏览器期间所有动作挂起，绝不发出隐藏 CDP 命令。
//! 2. [`BrowserPermissionRequest`] 从 [`BrowserAction`] 提炼领域视图；动作分类
//!    （[`classify_browser_action`]）复用与 MCP/ACP **同一套**
//!    [`crate::mcp::classify_sensitive_action`] 关键词表，保证三个通道的动作归类零漂移。
//! 3. 命中硬暂停动作时，[`PolicyEngine`] 在 Strict/Balanced 任一档都给 `Ask`——硬规则不可被
//!    档位关闭（与 ADR-0064 ACP 桥同语义）。
//! 4. 人工裁决经共享的 [`ApprovalRegistry`] + [`EventBus`] 推给前端，复用 M1S16 的
//!    `list_pending_approvals` / `submit_approval_decision` 两个 specta 命令与既有弹窗；
//!    `server_id` 槽固定为 `"cdp"` 与 MCP/ACP 通道区分，决策三态复用 [`PolicyDecision`]。
//! 5. 裁决 `Allow` 放行；`Deny`/`Ask`/通道关闭一律失败关闭为
//!    [`CdpError::ApprovalDenied`]，动作绝不执行，运行器机械停机。
//!
//! 隐私边界：输入文本（可能含密码、消息正文）**绝不**进入审计 target、弹窗工具槽或分类词；
//! 弹窗只展示动作种类、导航的 origin/path 与元素的可访问性选择器摘要。
//!
//! 审计（对齐 ACP `PermissionService` 的范式，复用 `tool_call.*` 族、`cdp.` 前缀 target，
//! 不新增审计枚举）：
//! - 每次授权恒落一条 `tool_call.approval`（result=pending，承载真实三态决策）；
//! - 人工 `Deny`/`Ask` 再补一条 `tool_call.result`（result=denied）。审计写失败只告警不阻断。
//!
//! 分层：纯函数（分类/策略/展示串）不做 IO、可离线穷举单测；async 的人工等待隔离在
//! [`BrowserApprovalPrompter`] 之后，平台无关状态机保持可离线驱动（内存库 + 脚本替身）。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use async_trait::async_trait;

use crate::core::audit::{AuditEntry, AuditStore, PolicyDecision};
use crate::core::config::{ApprovalMode, ConfigStore};
use crate::core::eventbus::{DomainEvent, EventBus};
use crate::core::policy::{PolicyEngine, PolicyRequest, SensitiveAction};
use crate::mcp::{classify_sensitive_action, ApprovalRegistry};

use super::action::BrowserAction;
use super::error::{CdpError, CdpResult};
use super::takeover::{BrowserActionGate, BrowserTakeover};

/// 人工审批通道（浏览器侧）：把一次权限请求呈现给用户并回收三态裁决。
///
/// 生产实现 [`IpcBrowserApprovalPrompter`] 复用共享审批注册表；测试用脚本替身，
/// 无 UI 的默认实现 [`DenyAllBrowserPrompter`] 失败关闭。
#[async_trait]
pub trait BrowserApprovalPrompter: Send + Sync {
    /// `action` 为命中的硬暂停动作（非敏感动作为 `None`）；实现返回最终人工裁决。
    async fn adjudicate(
        &self,
        request: &BrowserPermissionRequest,
        action: Option<SensitiveAction>,
    ) -> PolicyDecision;
}

/// 失败关闭的默认通道：没有真实审批 UI 时对任何请求一律 Deny，避免「通道缺失=放行」。
#[derive(Debug, Clone, Copy, Default)]
pub struct DenyAllBrowserPrompter;

#[async_trait]
impl BrowserApprovalPrompter for DenyAllBrowserPrompter {
    async fn adjudicate(
        &self,
        _request: &BrowserPermissionRequest,
        _action: Option<SensitiveAction>,
    ) -> PolicyDecision {
        PolicyDecision::Deny
    }
}

/// 一次浏览器动作的权限领域视图：隔离 [`BrowserAction`] 的传输结构，承载审批所需的最小信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserPermissionRequest {
    /// 触发审批的受控动作。
    pub action: BrowserAction,
}

impl BrowserPermissionRequest {
    #[must_use]
    pub fn new(action: BrowserAction) -> Self {
        Self { action }
    }

    /// 动作种类线值（审计/弹窗展示用，稳定、不随数据变化）。
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self.action {
            BrowserAction::Click { .. } => "click",
            BrowserAction::InputText { .. } => "input_text",
            BrowserAction::Navigate { .. } => "navigate",
        }
    }

    /// 审计/注册 target：`cdp.<kind>`，只含动作种类，绝不含输入文本或 URL 查询参数。
    #[must_use]
    pub fn audit_target(&self) -> String {
        format!("cdp.{}", self.kind())
    }

    /// 弹窗工具槽的人类可读摘要（可含导航 origin/path 与选择器，但绝不含输入文本）。
    #[must_use]
    pub fn display_tool(&self) -> String {
        match &self.action {
            BrowserAction::Navigate { url } => {
                // 只保留 origin + path，剥掉可能带敏感参数的 query/fragment。
                let stripped = url.split(['?', '#']).next().unwrap_or(url).to_string();
                format!("navigate {stripped}")
            }
            BrowserAction::Click { selector } => {
                format!("click {}", selector_summary(selector))
            }
            BrowserAction::InputText { selector, .. } => {
                // 刻意不输出 text：输入可能是密码/消息正文。
                format!("input_text {}", selector_summary(selector))
            }
        }
    }
}

/// 选择器的紧凑摘要：优先 AX role/name，否则 CSS 选择器；全空回 `<page>`。
fn selector_summary(selector: &super::locator::BrowserSelector) -> String {
    if let Some(name) = &selector.name {
        if let Some(role) = &selector.role {
            return format!("{role} \"{name}\"");
        }
        return format!("\"{name}\"");
    }
    if let Some(role) = &selector.role {
        return role.clone();
    }
    if let Some(css) = &selector.css_selector {
        return css.clone();
    }
    "<page>".to_string()
}

/// 为分类构造小写关键词词表：导航用 URL；点击/输入用选择器的 role/name/css。
///
/// **刻意排除输入文本**（`InputText.text`）——其内容是被保护的数据而非动作意图，
/// 纳入分类既会误报（在密码框里输入含 "pay" 的串）又会把敏感数据送入分类路径。
fn classification_haystack(action: &BrowserAction) -> String {
    match action {
        BrowserAction::Navigate { url } => url.to_ascii_lowercase(),
        BrowserAction::Click { selector } | BrowserAction::InputText { selector, .. } => {
            let mut parts = Vec::with_capacity(3);
            if let Some(role) = &selector.role {
                parts.push(role.to_ascii_lowercase());
            }
            if let Some(name) = &selector.name {
                parts.push(name.to_ascii_lowercase());
            }
            if let Some(css) = &selector.css_selector {
                parts.push(css.to_ascii_lowercase());
            }
            parts.join(" ")
        }
    }
}

/// 把浏览器动作归类到硬暂停动作；不命中返回 `None`（非敏感动作）。
///
/// 纯函数、无 IO，直接复用 MCP/ACP 的同一关键词分类器（单一关键词表，零漂移）。
#[must_use]
pub fn classify_browser_action(action: &BrowserAction) -> Option<SensitiveAction> {
    classify_sensitive_action(&classification_haystack(action))
}

/// 纯策略裁决：给定档位与请求，返回硬暂停动作（若命中）与策略引擎判定。
///
/// 硬暂停动作在任一档位都得到 `Ask`；非敏感动作 Balanced 自动 `Allow`、Strict 保守 `Ask`
/// （与 ACP/`PolicyApprovalGate` 同语义；本卡不持久化任何「始终允许」浏览器授权）。
#[must_use]
pub fn evaluate_permission(
    mode: ApprovalMode,
    request: &BrowserPermissionRequest,
) -> (Option<SensitiveAction>, PolicyDecision) {
    let engine = PolicyEngine::new();
    match classify_browser_action(&request.action) {
        Some(action) => {
            let verdict =
                engine.evaluate(mode, &PolicyRequest::new(action, request.audit_target()));
            (Some(action), verdict.decision)
        }
        None => {
            let decision = match mode {
                ApprovalMode::Balanced => PolicyDecision::Allow,
                ApprovalMode::Strict => PolicyDecision::Ask,
            };
            (None, decision)
        }
    }
}

/// 审批档位来源（与 ACP `ModeSource` 同构）：快照用于测试，Live 每次裁决热加载。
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

/// 浏览器权限审批门：组合无状态策略引擎、档位来源与人工通道，产出最终三态裁决。
pub struct BrowserPermissionGate {
    source: ModeSource,
    prompter: Arc<dyn BrowserApprovalPrompter>,
}

impl std::fmt::Debug for BrowserPermissionGate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserPermissionGate")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl BrowserPermissionGate {
    /// 快照构造：档位固定（测试与无配置装配）。
    #[must_use]
    pub fn new(mode: ApprovalMode, prompter: Arc<dyn BrowserApprovalPrompter>) -> Self {
        Self {
            source: ModeSource::Snapshot { mode },
            prompter,
        }
    }

    /// 热加载构造：每次裁决从配置存储读当前档位（生产装配）。
    #[must_use]
    pub fn with_config_store(
        store: Arc<ConfigStore>,
        prompter: Arc<dyn BrowserApprovalPrompter>,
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
                    tracing::warn!(error = %err, "browser approval config load failed; failing closed to Strict");
                    ApprovalMode::Strict
                }
            },
        }
    }

    /// 裁决一次请求，返回（硬暂停动作，最终决策）。
    async fn decide(
        &self,
        request: &BrowserPermissionRequest,
    ) -> (Option<SensitiveAction>, PolicyDecision) {
        let mode = self.current_mode();
        let (action, policy_decision) = evaluate_permission(mode, request);
        // 策略层已自动 Allow（仅 Balanced 的非敏感动作）→ 不打扰人工。
        if policy_decision == PolicyDecision::Allow {
            return (action, PolicyDecision::Allow);
        }
        // 其余（硬暂停 Ask，或 Strict 下非敏感 Ask）一律走人工通道。
        let human = self.prompter.adjudicate(request, action).await;
        (action, human)
    }
}

/// IPC 人工通道：经共享 [`ApprovalRegistry`] 登记待决请求、经 [`EventBus`] 发
/// `approval:request`，阻塞等前端 `submit_approval_decision` 回收裁决；通道关闭失败关闭。
///
/// 浏览器审批与 MCP/ACP 审批在前端是同一张待决列表、同一个弹窗，仅 `server_id="cdp"`
/// 与 `cdp.` target 前缀不同。
#[derive(Clone)]
pub struct IpcBrowserApprovalPrompter {
    registry: ApprovalRegistry,
    bus: Arc<EventBus>,
}

impl std::fmt::Debug for IpcBrowserApprovalPrompter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IpcBrowserApprovalPrompter")
            .finish_non_exhaustive()
    }
}

impl IpcBrowserApprovalPrompter {
    #[must_use]
    pub fn new(registry: ApprovalRegistry, bus: Arc<EventBus>) -> Self {
        Self { registry, bus }
    }
}

#[async_trait]
impl BrowserApprovalPrompter for IpcBrowserApprovalPrompter {
    async fn adjudicate(
        &self,
        request: &BrowserPermissionRequest,
        action: Option<SensitiveAction>,
    ) -> PolicyDecision {
        // 动作线值：命中硬暂停用其稳定线值；非敏感统一 "tool_call"（弹窗按此渲染）。
        let action_line = action.map_or("tool_call", SensitiveAction::as_str);
        let target = request.audit_target();
        // server_id 槽固定 cdp 区分通道；tool 槽承载不含敏感输入的人类可读动作摘要。
        let tool = request.display_tool();
        let (request_id, receiver) = self
            .registry
            .register(action_line, target.clone(), "cdp".to_string(), tool, None)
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

/// 组合动作闸门：接管等待 → 策略/人工审批 → 审计闭环，实现 [`BrowserActionGate`] 接缝。
///
/// 这是动作执行路径的唯一授权入口（与 [`super::action::run_browser_plan`] 衔接）：
/// 人接管期间挂起且不发命令；未放行时返回 [`CdpError::ApprovalDenied`]，运行器据此机械停机。
pub struct BrowserControlGate {
    takeover: BrowserTakeover,
    permission: BrowserPermissionGate,
    audit: Arc<AuditStore>,
    next_seq: AtomicU64,
}

impl std::fmt::Debug for BrowserControlGate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserControlGate")
            .field("takeover", &self.takeover)
            .finish_non_exhaustive()
    }
}

impl BrowserControlGate {
    /// 快照档位装配（测试与无配置场景）。
    #[must_use]
    pub fn new(
        takeover: BrowserTakeover,
        mode: ApprovalMode,
        prompter: Arc<dyn BrowserApprovalPrompter>,
        audit: Arc<AuditStore>,
    ) -> Self {
        Self::with_gate(takeover, BrowserPermissionGate::new(mode, prompter), audit)
    }

    /// 热加载档位装配（生产）。
    #[must_use]
    pub fn with_config_store(
        takeover: BrowserTakeover,
        store: Arc<ConfigStore>,
        prompter: Arc<dyn BrowserApprovalPrompter>,
        audit: Arc<AuditStore>,
    ) -> Self {
        Self::with_gate(
            takeover,
            BrowserPermissionGate::with_config_store(store, prompter),
            audit,
        )
    }

    fn with_gate(
        takeover: BrowserTakeover,
        permission: BrowserPermissionGate,
        audit: Arc<AuditStore>,
    ) -> Self {
        Self {
            takeover,
            permission,
            audit,
            next_seq: AtomicU64::new(1),
        }
    }

    fn next_id(&self) -> String {
        let seq = self.next_seq.fetch_add(1, Ordering::SeqCst);
        format!("cdp-call-{seq}")
    }

    fn record(&self, entry: AuditEntry) {
        if let Err(err) = self.audit.record(entry) {
            // 审计落库失败不改变安全裁决，仅记录。
            tracing::warn!(error = %err, "browser approval audit write failed");
        }
    }
}

#[async_trait]
impl BrowserActionGate for BrowserControlGate {
    async fn authorize(&self, action: &BrowserAction) -> CdpResult<()> {
        // 1. 人工接管优先：人控制浏览器时挂起等待恢复，期间绝不发任何 CDP 命令。
        self.takeover.wait_for_agent_control().await;

        let request = BrowserPermissionRequest::new(action.clone());
        let call_id = self.next_id();
        let target = request.audit_target();

        // 2. 策略 + 人工裁决。
        let (classified, decision) = self.permission.decide(&request).await;
        let _ = classified; // 动作已在 gate 内用于策略求值；审计 action 复用 tool_call 族。

        // 3. 审批态审计（真实三态决策）。
        self.record(AuditEntry {
            id: format!("{call_id}-approval"),
            action: "tool_call.approval".to_string(),
            target: target.clone(),
            decision,
            result: "pending".to_string(),
            session_id: None,
            checkpoint_id: None,
        });

        // 4. 非 Allow 一律失败关闭：补 denied 结果审计并返回稳定错误，动作绝不执行。
        if decision != PolicyDecision::Allow {
            self.record(AuditEntry {
                id: format!("{call_id}-result"),
                action: "tool_call.result".to_string(),
                target,
                decision: PolicyDecision::Deny,
                result: "denied".to_string(),
                session_id: None,
                checkpoint_id: None,
            });
            return Err(CdpError::ApprovalDenied {
                port: self.takeover.port(),
                detail: format!(
                    "browser action '{}' was not approved (decision={})",
                    request.kind(),
                    decision.as_str()
                ),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::audit::{AuditFilter, AuditStore};
    use crate::core::policy::SensitiveAction;
    use crate::core::storage::Db;

    /// 脚本化人工通道：按队列返回裁决，耗尽回落 Deny（失败关闭）。
    #[derive(Default)]
    struct ScriptedBrowserPrompter {
        decisions: std::sync::Mutex<Vec<PolicyDecision>>,
    }

    impl ScriptedBrowserPrompter {
        fn always(decision: PolicyDecision) -> Arc<dyn BrowserApprovalPrompter> {
            Arc::new(Self {
                decisions: std::sync::Mutex::new(vec![decision]),
            })
        }
    }

    #[async_trait]
    impl BrowserApprovalPrompter for ScriptedBrowserPrompter {
        async fn adjudicate(
            &self,
            _request: &BrowserPermissionRequest,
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

    fn navigate(url: &str) -> BrowserAction {
        BrowserAction::Navigate {
            url: url.to_string(),
        }
    }

    fn click(role: Option<&str>, name: Option<&str>) -> BrowserAction {
        BrowserAction::Click {
            selector: crate::cdp::locator::BrowserSelector {
                role: role.map(str::to_string),
                name: name.map(str::to_string),
                css_selector: None,
            },
        }
    }

    fn input_text(name: &str, secret: &str) -> BrowserAction {
        BrowserAction::InputText {
            selector: crate::cdp::locator::BrowserSelector {
                role: Some("textBox".into()),
                name: Some(name.into()),
                css_selector: None,
            },
            text: secret.into(),
        }
    }

    fn gate_with(
        mode: ApprovalMode,
        prompter: Arc<dyn BrowserApprovalPrompter>,
    ) -> (BrowserControlGate, Arc<Db>) {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let audit = Arc::new(AuditStore::new(Arc::clone(&db)));
        let takeover = BrowserTakeover::new(9222, Arc::clone(&audit));
        (BrowserControlGate::new(takeover, mode, prompter, audit), db)
    }

    #[test]
    fn classifier_reuses_mcp_keywords_across_action_kinds() {
        // 导航 URL 命中付款/删除/提交/发信关键词。
        assert_eq!(
            classify_browser_action(&navigate("https://shop.test/checkout/pay")),
            Some(SensitiveAction::Payment)
        );
        assert_eq!(
            classify_browser_action(&navigate("https://app.test/delete-account")),
            Some(SensitiveAction::Delete)
        );
        assert_eq!(
            classify_browser_action(&navigate("https://ci.test/deploy/prod")),
            Some(SensitiveAction::Commit)
        );
        // 点击按钮的可访问名命中删除。
        assert_eq!(
            classify_browser_action(&click(Some("button"), Some("Delete record"))),
            Some(SensitiveAction::Delete)
        );
        // 非敏感动作不命中。
        assert_eq!(
            classify_browser_action(&navigate("https://example.test/help")),
            None
        );
        assert_eq!(
            classify_browser_action(&click(Some("button"), Some("Open settings"))),
            None
        );
    }

    #[test]
    fn input_text_value_is_never_classified_or_displayed() {
        // 即使输入内容含硬暂停关键词，也不参与分类（选择器名是普通搜索框）→ None。
        let action = input_text("search", "pay my bill now");
        assert_eq!(classify_browser_action(&action), None);
        let request = BrowserPermissionRequest::new(action);
        let tool = request.display_tool();
        assert!(tool.contains("search"));
        assert!(
            !tool.contains("pay my bill now"),
            "secret text must not leak into display tool"
        );
        assert!(!request.audit_target().contains("pay my bill now"));
    }

    #[test]
    fn hard_gated_actions_ask_in_both_modes() {
        for mode in [ApprovalMode::Strict, ApprovalMode::Balanced] {
            let request = BrowserPermissionRequest::new(navigate("https://x.test/checkout"));
            let (action, decision) = evaluate_permission(mode, &request);
            assert_eq!(action, Some(SensitiveAction::Payment));
            assert_eq!(decision, PolicyDecision::Ask, "{mode:?} hard gate must Ask");
        }
    }

    #[test]
    fn non_sensitive_balanced_allows_but_strict_asks() {
        let request = BrowserPermissionRequest::new(navigate("https://x.test/help"));
        assert_eq!(
            evaluate_permission(ApprovalMode::Balanced, &request).1,
            PolicyDecision::Allow
        );
        assert_eq!(
            evaluate_permission(ApprovalMode::Strict, &request).1,
            PolicyDecision::Ask
        );
    }

    #[test]
    fn audit_target_and_display_strip_url_query() {
        let request =
            BrowserPermissionRequest::new(navigate("https://bank.test/pay?token=SECRET#frag"));
        assert_eq!(request.audit_target(), "cdp.navigate");
        let tool = request.display_tool();
        assert!(tool.contains("https://bank.test/pay"));
        assert!(
            !tool.contains("SECRET"),
            "query must be stripped from display"
        );
        assert!(!tool.contains('#'));
    }

    #[tokio::test]
    async fn gate_auto_allows_balanced_non_sensitive_without_prompting() {
        // prompter 恒 Deny：若错误地进了人工通道，授权会失败。
        let (gate, _db) = gate_with(
            ApprovalMode::Balanced,
            ScriptedBrowserPrompter::always(PolicyDecision::Deny),
        );
        gate.authorize(&navigate("https://x.test/help"))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn human_allow_passes_hard_gated_action() {
        let (gate, db) = gate_with(
            ApprovalMode::Strict,
            ScriptedBrowserPrompter::always(PolicyDecision::Allow),
        );
        gate.authorize(&navigate("https://x.test/delete-account"))
            .await
            .unwrap();
        let records = AuditStore::new(db)
            .query(&AuditFilter::default(), 50)
            .unwrap();
        // 仅一条审批记录，无 denied result。
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].action, "tool_call.approval");
        assert_eq!(records[0].decision, PolicyDecision::Allow);
        assert_eq!(records[0].target, "cdp.navigate");
    }

    #[tokio::test]
    async fn human_deny_fails_closed_with_denied_audit_and_stable_code() {
        let (gate, db) = gate_with(
            ApprovalMode::Strict,
            ScriptedBrowserPrompter::always(PolicyDecision::Deny),
        );
        let err = gate
            .authorize(&navigate("https://x.test/delete-account"))
            .await
            .unwrap_err();
        assert_eq!(err.code(), "cdp.approval_denied");
        assert_eq!(err.port(), Some(9222));

        let records = AuditStore::new(db)
            .query(&AuditFilter::default(), 50)
            .unwrap();
        assert_eq!(records.len(), 2, "approval + denied result");
        assert!(records
            .iter()
            .any(|r| r.action == "tool_call.approval" && r.decision == PolicyDecision::Deny));
        assert!(records
            .iter()
            .any(|r| r.action == "tool_call.result" && r.result == "denied"));
    }

    #[tokio::test]
    async fn ask_decision_is_treated_as_not_allowed() {
        // Ask（非 Allow）同样失败关闭，不放行动作。
        let (gate, _db) = gate_with(
            ApprovalMode::Strict,
            ScriptedBrowserPrompter::always(PolicyDecision::Ask),
        );
        let err = gate
            .authorize(&click(Some("button"), Some("Send email")))
            .await
            .unwrap_err();
        assert_eq!(err.code(), "cdp.approval_denied");
    }

    #[tokio::test]
    async fn deny_all_prompter_fails_closed() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let audit = Arc::new(AuditStore::new(Arc::clone(&db)));
        let takeover = BrowserTakeover::new(9222, Arc::clone(&audit));
        let gate = BrowserControlGate::new(
            takeover,
            ApprovalMode::Strict,
            Arc::new(DenyAllBrowserPrompter),
            audit,
        );
        assert!(gate
            .authorize(&navigate("https://x.test/deploy"))
            .await
            .is_err());
    }

    #[tokio::test]
    async fn takeover_pauses_authorization_until_resumed() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let audit = Arc::new(AuditStore::new(Arc::clone(&db)));
        let takeover = BrowserTakeover::new(9222, Arc::clone(&audit));
        // 控制机是 Clone（共享同一状态/通知/审计）：克隆一份给测试侧做 begin/end。
        let control = takeover.clone();
        let gate = BrowserControlGate::new(
            takeover,
            ApprovalMode::Balanced,
            ScriptedBrowserPrompter::always(PolicyDecision::Allow),
            audit,
        );
        // 人接管浏览器：即使是非敏感动作，授权也必须挂起。
        control.begin().unwrap();
        let action = navigate("https://x.test/help");
        let waiter = tokio::spawn(async move { gate.authorize(&action).await });
        // 确定性证明挂起：在接管保持期间，完成 future 必须超时未就绪（而非固定 sleep 竞态）。
        let mut waiter = waiter;
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_millis(100)) => {}
            res = &mut waiter => panic!("authorization must pause during takeover, got {res:?}"),
        }
        // 仍在挂起：授权未完成，故只有 begin() 自身的接管审计，绝无任何工具授权/结果审计。
        let paused = AuditStore::new(Arc::clone(&db))
            .query(
                &AuditFilter {
                    action: Some("tool_call".to_string()),
                    ..AuditFilter::default()
                },
                50,
            )
            .unwrap();
        assert!(
            paused.is_empty(),
            "no authorization audit may land while paused, got {paused:?}"
        );
        // 接管审计确实已落库（证明 begin 生命周期可观测，且上面的过滤是有效的而非恰好空库）。
        let takeover_audit = AuditStore::new(Arc::clone(&db))
            .query(
                &AuditFilter {
                    action: Some("browser.takeover".to_string()),
                    ..AuditFilter::default()
                },
                50,
            )
            .unwrap();
        assert_eq!(takeover_audit.len(), 1);
        control.end().unwrap();
        let outcome = tokio::time::timeout(std::time::Duration::from_secs(2), waiter)
            .await
            .expect("authorization resumes after takeover ends")
            .expect("task joins");
        assert!(outcome.is_ok());
        // 恢复并放行后，工具授权审计应当落库。
        let authorized = AuditStore::new(Arc::clone(&db))
            .query(
                &AuditFilter {
                    action: Some("tool_call.approval".to_string()),
                    ..AuditFilter::default()
                },
                50,
            )
            .unwrap();
        assert_eq!(authorized.len(), 1);
    }

    #[tokio::test]
    async fn sequential_authorizations_get_unique_audit_ids() {
        let (gate, db) = gate_with(
            ApprovalMode::Balanced,
            ScriptedBrowserPrompter::always(PolicyDecision::Allow),
        );
        let action = navigate("https://x.test/help");
        gate.authorize(&action).await.unwrap();
        gate.authorize(&action).await.unwrap();
        let records = AuditStore::new(db)
            .query(&AuditFilter::default(), 50)
            .unwrap();
        let ids: Vec<&str> = records.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
    }

    #[tokio::test]
    async fn live_store_read_failure_fails_closed_to_strict() {
        let dir = tempfile::tempdir().unwrap();
        // 指向已存在目录：load 必失败，gate 回落 Strict（非敏感动作保守 Ask → 进人工 → Deny）。
        let broken = Arc::new(ConfigStore::new(dir.path().to_path_buf()));
        let db = Arc::new(Db::open_in_memory().unwrap());
        let audit = Arc::new(AuditStore::new(Arc::clone(&db)));
        let takeover = BrowserTakeover::new(9222, Arc::clone(&audit));
        let gate = BrowserControlGate::with_config_store(
            takeover,
            broken,
            ScriptedBrowserPrompter::always(PolicyDecision::Deny),
            audit,
        );
        assert!(gate
            .authorize(&navigate("https://x.test/help"))
            .await
            .is_err());
    }
}
