// SPDX-License-Identifier: MIT

//! 跨进程审批注册表与 IPC 人工通道（M1S16，F3）。
//!
//! M1S14 的 [`super::approval::ApprovalPrompter`] 只提供测试替身与失败关闭默认实现；
//! 本模块把人工裁决接到 Tauri IPC：工具调用在后端被硬暂停动作阻塞时，经事件总线发布
//! `approval:request`，前端弹窗（M1S11）展示并通过 `submit_approval_decision` 命令
//! 回传 Allow/Deny，后端 oneshot 被唤醒后继续或中止。
//!
//! 并发模型：
//! - 注册表以 `tokio::sync::Mutex` 守护一张 `request_id -> (元数据, oneshot::Sender)` 表，
//!   注册（prompter）与裁决（IPC 命令）发生在不同异步任务，锁只覆盖极短的表操作，
//!   不跨 `.await` 持锁。
//! - 每个待决请求一条 `oneshot`：prompter `await` 接收端，IPC 命令经发送端投递裁决。
//! - request_id 由注册表内原子计数器全局唯一发放，避免同一 server/tool 并发调用撞键。
//! - 失败关闭：裁决通道关闭（如条目被替换/注册表丢弃）时 prompter 收敛为 `Deny`，绝不静默放行。
//!
//! 本结构不依赖 tauri/specta，DTO 转换在 `ipc` 层完成，保持 mcp 模块可纯 Rust 单测。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::{oneshot, Mutex};

use crate::core::audit::PolicyDecision;
use crate::core::eventbus::{DomainEvent, EventBus};
use crate::core::policy::{PolicyVerdict, SensitiveAction};

use super::approval::ApprovalPrompter;
use super::types::ToolCallRequest;

/// 一个待人工裁决的审批请求快照（供 IPC 列表命令读取，不含 oneshot 发送端）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingApproval {
    pub request_id: String,
    /// 硬暂停动作线值（payment/send_message/delete/commit，对齐 SensitiveAction::as_str）。
    pub action: String,
    /// 审计对象，形如 `mcp.{server}.{tool}`。
    pub target: String,
    /// MCP server id（M1S15：供前端「始终允许」精确授权，不从 target 反解）。
    pub server_id: String,
    /// 工具名（不含 server 前缀）。
    pub tool: String,
    pub session_id: Option<String>,
}

struct PendingEntry {
    meta: PendingApproval,
    sender: oneshot::Sender<PolicyDecision>,
}

/// 进程内审批注册表：登记待决请求、挂起调用方、回收人工裁决。
///
/// 以 `Arc` 共享给 prompter（mcp 层）与 IPC 命令（tauri managed state），
/// 内部可变且 `Send + Sync`，覆盖应用生命周期。
#[derive(Clone)]
pub struct ApprovalRegistry {
    inner: Arc<Mutex<HashMap<String, PendingEntry>>>,
    /// 全局自增请求序号，保证并发审批的 request_id 唯一（配合动作线值可读）。
    next_seq: Arc<AtomicU64>,
}

impl std::fmt::Debug for ApprovalRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApprovalRegistry").finish_non_exhaustive()
    }
}

/// 裁决提交结果：让 IPC 层能区分"成功 / 未知或已处理请求"，给出稳定错误码。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalResolveOutcome {
    Resolved,
    Unknown,
}

impl ApprovalRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
            next_seq: Arc::new(AtomicU64::new(1)),
        }
    }

    /// 发放全局唯一 request_id（`approval-{seq}`），避免同名工具并发调用撞键。
    fn next_request_id(&self) -> String {
        let seq = self.next_seq.fetch_add(1, Ordering::SeqCst);
        format!("approval-{seq}")
    }

    /// 登记一个待决请求并返回 (request_id, 接收端)。request_id 由注册表唯一发放。
    pub async fn register(
        &self,
        action: &str,
        target: String,
        server_id: String,
        tool: String,
        session_id: Option<String>,
    ) -> (String, oneshot::Receiver<PolicyDecision>) {
        let request_id = self.next_request_id();
        let (sender, receiver) = oneshot::channel();
        let meta = PendingApproval {
            request_id: request_id.clone(),
            action: action.to_string(),
            target,
            server_id,
            tool,
            session_id,
        };
        let mut guard = self.inner.lock().await;
        guard.insert(request_id.clone(), PendingEntry { meta, sender });
        (request_id, receiver)
    }

    /// 投递人工裁决；返回 `Unknown` 当请求不存在或已被裁决（幂等保护，不视为崩溃）。
    pub async fn resolve(
        &self,
        request_id: &str,
        decision: PolicyDecision,
    ) -> ApprovalResolveOutcome {
        let entry = {
            let mut guard = self.inner.lock().await;
            guard.remove(request_id)
        };
        match entry {
            Some(entry) => {
                // 接收端已 drop（调用方超时/取消）时 send 失败是无害竞态，忽略。
                let _ = entry.sender.send(decision);
                ApprovalResolveOutcome::Resolved
            }
            None => ApprovalResolveOutcome::Unknown,
        }
    }

    /// 当前所有待决请求的快照（按 request_id 排序保证列表确定性，便于前端与测试）。
    pub async fn list_pending(&self) -> Vec<PendingApproval> {
        let guard = self.inner.lock().await;
        let mut pending: Vec<PendingApproval> =
            guard.values().map(|entry| entry.meta.clone()).collect();
        pending.sort_by(|a, b| a.request_id.cmp(&b.request_id));
        pending
    }
}

impl Default for ApprovalRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// IPC 人工审批通道：把硬暂停调用经事件总线推给前端，并阻塞等待 `ApprovalRegistry` 回收裁决。
///
/// 失败关闭语义：通道异常（接收端关闭/无裁决）一律回 `Deny`，与
/// [`super::approval::DenyAllPrompter`] 的安全默认一致，避免"UI 缺失=放行"。
#[derive(Clone)]
pub struct IpcApprovalPrompter {
    registry: ApprovalRegistry,
    bus: Arc<EventBus>,
}

impl std::fmt::Debug for IpcApprovalPrompter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IpcApprovalPrompter")
            .finish_non_exhaustive()
    }
}

impl IpcApprovalPrompter {
    #[must_use]
    pub fn new(registry: ApprovalRegistry, bus: Arc<EventBus>) -> Self {
        Self { registry, bus }
    }
}

#[async_trait]
impl ApprovalPrompter for IpcApprovalPrompter {
    async fn adjudicate(
        &self,
        request: &ToolCallRequest,
        action: SensitiveAction,
        verdict: &PolicyVerdict,
    ) -> PolicyDecision {
        let target = request.audit_target();
        // 先登记拿接收端，再发布事件，保证前端收到事件时裁决命令一定能命中注册表。
        let (request_id, receiver) = self
            .registry
            .register(
                action.as_str(),
                target.clone(),
                request.server_id.clone(),
                request.tool.clone(),
                request.session_id.clone(),
            )
            .await;
        self.bus.publish(&DomainEvent::ApprovalRequest {
            request_id,
            action: action.as_str().to_string(),
            target,
        });

        // `verdict` 承载策略层理由码（Strict/Balanced 硬暂停），人工裁决是最终决定；
        // 通道关闭时失败关闭为 Deny。
        let _ = verdict;
        match receiver.await {
            Ok(decision) => decision,
            Err(_) => PolicyDecision::Deny,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::ApprovalMode;
    use crate::core::policy::{PolicyEngine, PolicyRequest};

    fn tool_request() -> ToolCallRequest {
        ToolCallRequest {
            server_id: "echo".into(),
            tool: "delete_file".into(),
            arguments: serde_json::Map::new(),
            session_id: Some("s1".into()),
            timeout_ms: None,
        }
    }

    fn strict_verdict(action: SensitiveAction, request: &ToolCallRequest) -> PolicyVerdict {
        PolicyEngine::new().evaluate(
            ApprovalMode::Strict,
            &PolicyRequest::new(action, request.audit_target()),
        )
    }

    #[tokio::test]
    async fn register_then_resolve_wakes_receiver_with_decision() {
        let registry = ApprovalRegistry::new();
        let (id, receiver) = registry
            .register(
                "delete",
                "mcp.echo.delete_file".into(),
                "echo".into(),
                "delete_file".into(),
                Some("s1".into()),
            )
            .await;
        assert_eq!(registry.list_pending().await.len(), 1);

        let outcome = registry.resolve(&id, PolicyDecision::Allow).await;
        assert_eq!(outcome, ApprovalResolveOutcome::Resolved);
        assert_eq!(receiver.await.unwrap(), PolicyDecision::Allow);
        // 裁决后条目移除。
        assert!(registry.list_pending().await.is_empty());
    }

    #[tokio::test]
    async fn resolve_unknown_request_returns_unknown_without_panic() {
        let registry = ApprovalRegistry::new();
        let outcome = registry.resolve("missing", PolicyDecision::Deny).await;
        assert_eq!(outcome, ApprovalResolveOutcome::Unknown);
    }

    #[tokio::test]
    async fn concurrent_registrations_get_unique_ids_and_sorted_snapshot() {
        let registry = ApprovalRegistry::new();
        let (id1, _r1) = registry
            .register("delete", "t1".into(), "srv1".into(), "tool1".into(), None)
            .await;
        let (id2, _r2) = registry
            .register("commit", "t2".into(), "srv2".into(), "tool2".into(), None)
            .await;
        assert_ne!(id1, id2, "request ids must be unique across calls");

        let ids: Vec<String> = registry
            .list_pending()
            .await
            .into_iter()
            .map(|p| p.request_id)
            .collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(ids, sorted, "snapshot is deterministically sorted");
        assert_eq!(ids.len(), 2);
    }

    #[tokio::test]
    async fn prompter_publishes_event_and_returns_human_decision() {
        let bus = Arc::new(EventBus::new());
        let registry = ApprovalRegistry::new();
        let seen = Arc::new(tokio::sync::Mutex::new(None::<DomainEvent>));
        let seen_inner = Arc::clone(&seen);
        bus.subscribe(move |event| {
            *seen_inner.try_lock().unwrap() = Some(event.clone());
        });
        let prompter = IpcApprovalPrompter::new(registry.clone(), Arc::clone(&bus));

        let request = tool_request();
        let action = SensitiveAction::Delete;
        let verdict = strict_verdict(action, &request);

        // 并发：prompter 登记并挂起，测试侧轮询待决项后裁决 Allow。
        let prompter_task =
            tokio::spawn(async move { prompter.adjudicate(&request, action, &verdict).await });
        let mut meta = None;
        for _ in 0..50 {
            if let Some(first) = registry.list_pending().await.into_iter().next() {
                meta = Some(first);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let meta = meta.expect("prompter registered a pending approval");
        assert_eq!(meta.action, "delete");
        assert_eq!(meta.target, "mcp.echo.delete_file");
        registry
            .resolve(&meta.request_id, PolicyDecision::Allow)
            .await;

        assert_eq!(prompter_task.await.unwrap(), PolicyDecision::Allow);
        let event = seen.lock().await.clone().expect("approval event published");
        assert!(matches!(event, DomainEvent::ApprovalRequest { .. }));
    }

    #[tokio::test]
    async fn prompter_fails_closed_when_pending_entry_is_replaced() {
        let registry = ApprovalRegistry::new();
        let prompter = IpcApprovalPrompter::new(registry.clone(), Arc::new(EventBus::new()));
        let request = tool_request();
        let action = SensitiveAction::Delete;
        let verdict = strict_verdict(action, &request);

        let task =
            tokio::spawn(async move { prompter.adjudicate(&request, action, &verdict).await });
        // 等 prompter 登记后，用一个新条目占用并丢弃旧 oneshot（模拟注册表被清空/替换）。
        let mut first_id = None;
        for _ in 0..50 {
            if let Some(first) = registry.list_pending().await.into_iter().next() {
                first_id = Some(first.request_id);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        // 直接从底层表移除该条目使 sender drop（无公开替换 API，用 resolve 一个不存在的
        // 方式无法 drop；这里通过再注册不影响旧键，故显式拿内部锁移除）。
        {
            let mut guard = registry.inner.lock().await;
            guard.remove(first_id.as_ref().unwrap());
        }
        assert_eq!(
            task.await.unwrap(),
            PolicyDecision::Deny,
            "closed channel fails closed"
        );
    }
}
