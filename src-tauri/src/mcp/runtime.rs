// SPDX-License-Identifier: MIT

//! MCP 工具调用运行时（E5S3）。
//!
//! 编排 LLM `tool_call` 的完整链路：
//! 1. **审批钩子**（M0 占位）：调用注入的 [`ApprovalGate`]，默认实现只产生 `ask` 审计但不拦截
//!    （真实策略拦截在 E3S7/F3 落地）。
//! 2. **审计**：每次调用前后落 `audit_events`（决策 + 结果），并投影到事件总线供前端可见。
//! 3. **后端调用**：经 [`ToolBackend`] 抽象执行，生产为 rmcp stdio，测试为内存后端。
//! 4. **超时与取消**：`tokio::select!` 同时竞争超时与取消令牌；取消是一等结局（不是错误）。
//!
//! 运行时本身不持有 rmcp 类型，也不直接 spawn 子进程，保证 core 风格的可单测性；
//! 单 server 失败只返回该调用的错误，不 panic、不拖垮运行时（故障隔离在 E5S4 补自动重连）。

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;

use super::backend::{RawToolOutput, ToolBackend};
use super::error::{McpRuntimeError, McpRuntimeResult};
use super::types::{McpConnectionStatus, McpToolInfo, ToolCallRequest, ToolCallResult};
use crate::core::audit::{AuditEntry, AuditStore, PolicyDecision};
use crate::core::eventbus::{DomainEvent, EventBus};

/// 默认工具调用超时（毫秒），请求未显式给超时用时使用。
pub const DEFAULT_TOOL_TIMEOUT_MS: u64 = 30_000;

/// 审批钩子：决定一次工具调用的策略决策。
///
/// M0 的实现（[`AskAndAllowGate`]）始终返回 [`PolicyDecision::Ask`] 但放行，
/// 仅用于把"本应人工确认"这一事实写进审计；M1 接真实策略引擎后可返回 `Deny` 真拦截。
#[async_trait]
pub trait ApprovalGate: Send + Sync {
    async fn decide(&self, request: &ToolCallRequest) -> PolicyDecision;
}

/// M0 占位审批门：记录 `ask` 但不拦截（拆解文档：M0 写审计 + ask UI 占位，不真拦截）。
#[derive(Debug, Default, Clone)]
pub struct AskAndAllowGate;

#[async_trait]
impl ApprovalGate for AskAndAllowGate {
    async fn decide(&self, _request: &ToolCallRequest) -> PolicyDecision {
        PolicyDecision::Ask
    }
}

/// 取消令牌：跨 await 共享的原子开关，与 provider 层的取消语义一致。
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    cancelled: Arc<std::sync::atomic::AtomicBool>,
}

impl CancelToken {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// MCP 运行时：组合工具后端、审计仓储、事件总线与审批门。
pub struct McpRuntime {
    backend: Arc<dyn ToolBackend>,
    audit: Arc<AuditStore>,
    bus: Arc<EventBus>,
    gate: Arc<dyn ApprovalGate>,
    /// 自增审计/请求 id 生成（M0 用进程内计数器，M1 可换 uuid）。
    next_id: std::sync::Mutex<u64>,
}

impl std::fmt::Debug for McpRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpRuntime").finish_non_exhaustive()
    }
}

impl McpRuntime {
    /// 组装运行时；审计仓储与总线由调用方（lib 启动面）以 Arc 注入。
    #[must_use]
    pub fn new(
        backend: Arc<dyn ToolBackend>,
        audit: Arc<AuditStore>,
        bus: Arc<EventBus>,
        gate: Arc<dyn ApprovalGate>,
    ) -> Self {
        Self {
            backend,
            audit,
            bus,
            gate,
            next_id: std::sync::Mutex::new(1),
        }
    }

    fn next_request_id(&self) -> String {
        let mut guard = self.next_id.lock().expect("request id mutex poisoned");
        let id = format!("mcp-call-{guard}");
        *guard += 1;
        id
    }

    /// 列出某 server 的工具；失败经 `mcp:status` 事件投影，不 panic。
    pub async fn list_tools(&self, server_id: &str) -> McpRuntimeResult<Vec<McpToolInfo>> {
        match self.backend.list_tools(server_id).await {
            Ok(tools) => {
                self.publish_status(server_id, McpConnectionStatus::Connected, None);
                Ok(tools)
            }
            Err(err) => {
                self.publish_status(
                    server_id,
                    McpConnectionStatus::Failed,
                    Some(err.to_string()),
                );
                Err(err)
            }
        }
    }

    /// 落一条 tool_call 审计（收敛 [`AuditEntry`] 构造，6 个调用点共用）。
    fn audit_tool_call(
        &self,
        record_id: String,
        target: &str,
        decision: PolicyDecision,
        result: &str,
        session_id: Option<String>,
    ) -> McpRuntimeResult<()> {
        self.audit
            .record(AuditEntry {
                id: record_id,
                action: "tool_call".to_string(),
                target: target.to_string(),
                decision,
                result: result.to_string(),
                session_id,
                checkpoint_id: None,
            })
            .map_err(McpRuntimeError::from)?;
        Ok(())
    }

    /// 执行完整工具调用链：审批 → 审计(ask) → 调用(超时/取消竞争) → 审计(结果) → 回灌。
    pub async fn invoke_tool(
        &self,
        request: &ToolCallRequest,
        cancel: &CancelToken,
    ) -> McpRuntimeResult<ToolCallResult> {
        let request_id = self.next_request_id();
        let target = request.audit_target();

        // 1. 审批钩子（M0：ask 但放行）。
        let decision = self.gate.decide(request).await;
        // 审批请求事件：驱动前端 ask UI 占位（M0 不阻塞）。
        self.bus.publish(&DomainEvent::ApprovalRequest {
            request_id: request_id.clone(),
            action: "tool_call".to_string(),
            target: target.clone(),
        });

        // 2. 审批态审计（ask/deny 记录，证明工具调用进入了人工确认语义）。
        self.audit_tool_call(
            format!("{request_id}-approval"),
            &target,
            decision,
            "pending",
            request.session_id.clone(),
        )?;

        // 2b. 人工拒绝（M1S14/F3）：硬暂停动作被 Deny 后工具绝不执行，落 denied 结果审计并上抛
        // 可解释错误。Ask/Allow 维持 M0「带审计放行」语义，不改动既有调用链（零回归）。
        if decision == PolicyDecision::Deny {
            self.audit_tool_call(
                format!("{request_id}-result"),
                &target,
                PolicyDecision::Deny,
                "denied",
                request.session_id.clone(),
            )?;
            return Err(McpRuntimeError::Denied {
                server_id: request.server_id.clone(),
                tool: request.tool.clone(),
                reason: "hard-gated action rejected by human approval".to_string(),
            });
        }

        // 调用前若已取消，直接收敛为取消结局。
        if cancel.is_cancelled() {
            self.audit_tool_call(
                format!("{request_id}-result"),
                &target,
                PolicyDecision::Allow,
                "cancelled",
                request.session_id.clone(),
            )?;
            return Err(McpRuntimeError::Cancelled {
                server_id: request.server_id.clone(),
                tool: request.tool.clone(),
            });
        }

        // 3. 超时 / 取消 / 真实调用三路竞争。
        let timeout_ms = request.timeout_ms.unwrap_or(DEFAULT_TOOL_TIMEOUT_MS);
        let outcome = tokio::select! {
            biased;
            _ = async {
                // 取消轮询：select 不直接接同步原子量，用短周期 sleep 观察。
                loop {
                    if cancel.is_cancelled() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            } => Outcome::Cancelled,
            _ = tokio::time::sleep(Duration::from_millis(timeout_ms)) => Outcome::TimedOut,
            result = self.backend.call_tool(
                &request.server_id,
                &request.tool,
                &request.arguments,
            ) => Outcome::Completed(result),
        };

        // 4. 按结局写结果审计并回灌。
        match outcome {
            Outcome::Completed(Ok(RawToolOutput {
                text,
                is_tool_error,
            })) => {
                let result_code = if is_tool_error { "tool_error" } else { "ok" };
                self.audit_tool_call(
                    format!("{request_id}-result"),
                    &target,
                    PolicyDecision::Allow,
                    result_code,
                    request.session_id.clone(),
                )?;
                // timeline 节点：让前端对话流能展示"调用了哪个工具"。
                self.publish_timeline(request, &request_id, &text, is_tool_error);
                Ok(ToolCallResult {
                    server_id: request.server_id.clone(),
                    tool: request.tool.clone(),
                    text,
                    is_tool_error,
                })
            }
            Outcome::Completed(Err(err)) => {
                self.audit_tool_call(
                    format!("{request_id}-result"),
                    &target,
                    PolicyDecision::Allow,
                    &format!("error:{}", err.code()),
                    request.session_id.clone(),
                )?;
                self.publish_status(
                    &request.server_id,
                    McpConnectionStatus::Failed,
                    Some(err.to_string()),
                );
                Err(err)
            }
            Outcome::TimedOut => {
                let err = McpRuntimeError::Timeout {
                    server_id: request.server_id.clone(),
                    tool: request.tool.clone(),
                };
                self.audit_tool_call(
                    format!("{request_id}-result"),
                    &target,
                    PolicyDecision::Allow,
                    &format!("error:{}", err.code()),
                    request.session_id.clone(),
                )?;
                Err(err)
            }
            Outcome::Cancelled => {
                self.audit_tool_call(
                    format!("{request_id}-result"),
                    &target,
                    PolicyDecision::Allow,
                    "cancelled",
                    request.session_id.clone(),
                )?;
                Err(McpRuntimeError::Cancelled {
                    server_id: request.server_id.clone(),
                    tool: request.tool.clone(),
                })
            }
        }
    }

    fn publish_status(&self, server_id: &str, status: McpConnectionStatus, detail: Option<String>) {
        self.bus.publish(&DomainEvent::McpStatus {
            server_id: server_id.to_string(),
            status: status.as_str().to_string(),
            detail,
        });
    }

    fn publish_timeline(
        &self,
        request: &ToolCallRequest,
        request_id: &str,
        text: &str,
        is_tool_error: bool,
    ) {
        // 节点载荷与前端 timeline 契约对齐（M0 仅最小字段），序列化失败不阻断主流程。
        let node = serde_json::json!({
            "requestId": request_id,
            "kind": "tool_call",
            "serverId": request.server_id,
            "tool": request.tool,
            "isError": is_tool_error,
            "preview": text.chars().take(200).collect::<String>(),
        });
        if let Ok(node_json) = serde_json::to_string(&node) {
            self.bus.publish(&DomainEvent::Timeline {
                session_id: request.session_id.clone().unwrap_or_default(),
                node_json,
            });
        }
    }
}

/// select 三路竞争的内部结局归类。
enum Outcome {
    Completed(McpRuntimeResult<RawToolOutput>),
    TimedOut,
    Cancelled,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::audit::AuditStore;
    use crate::core::storage::Db;
    use crate::mcp::backend::memory::MemoryToolBackend;

    /// 测试夹具：审计断言与运行时共享同一个内存 Db（Arc 共享，无泄漏）。
    struct Harness {
        db: Arc<Db>,
        bus: Arc<EventBus>,
        runtime: McpRuntime,
    }

    fn harness_with_tools(build: impl FnOnce(MemoryToolBackend) -> MemoryToolBackend) -> Harness {
        let db = Arc::new(Db::open_in_memory().expect("in-memory db"));
        let bus = Arc::new(EventBus::new());
        let audit = Arc::new(AuditStore::with_bus(Arc::clone(&db), Arc::clone(&bus)));
        let backend = build(MemoryToolBackend::new());
        let runtime = McpRuntime::new(
            Arc::new(backend),
            audit,
            Arc::clone(&bus),
            Arc::new(AskAndAllowGate),
        );
        Harness { db, bus, runtime }
    }

    /// 慢后端：固定睡眠后才返回，用于确定性触发超时分支。
    #[derive(Debug, Default)]
    struct SlowBackend;

    #[async_trait]
    impl ToolBackend for SlowBackend {
        async fn list_tools(&self, _server_id: &str) -> McpRuntimeResult<Vec<McpToolInfo>> {
            Ok(Vec::new())
        }

        async fn call_tool(
            &self,
            _server_id: &str,
            _tool: &str,
            _arguments: &serde_json::Map<String, serde_json::Value>,
        ) -> McpRuntimeResult<RawToolOutput> {
            tokio::time::sleep(Duration::from_millis(500)).await;
            Ok(RawToolOutput {
                text: "late".into(),
                is_tool_error: false,
            })
        }
    }

    fn sample_request(timeout_ms: Option<u64>) -> ToolCallRequest {
        ToolCallRequest {
            server_id: "echo".into(),
            tool: "echo".into(),
            arguments: serde_json::Map::new(),
            session_id: Some("s1".into()),
            timeout_ms,
        }
    }

    /// 可配置裁决的测试审批门：固定返回一个决策，记录被询问次数。
    // 不 derive Default：PolicyDecision 无 Default 实现，测试门一律经 new 显式构造。
    #[derive(Debug)]
    struct FixedDecisionGate {
        decision: PolicyDecision,
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl FixedDecisionGate {
        fn new(decision: PolicyDecision) -> Self {
            Self {
                decision,
                calls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            }
        }
    }

    #[async_trait::async_trait]
    impl ApprovalGate for FixedDecisionGate {
        async fn decide(&self, _request: &ToolCallRequest) -> PolicyDecision {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.decision
        }
    }

    /// 带调用计数的内存后端，用于断言 Deny 时后端零调用。
    #[derive(Debug, Default)]
    struct CountingMemoryBackend {
        inner: MemoryToolBackend,
        call_count: Arc<std::sync::atomic::AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl ToolBackend for CountingMemoryBackend {
        async fn list_tools(&self, server_id: &str) -> McpRuntimeResult<Vec<McpToolInfo>> {
            self.inner.list_tools(server_id).await
        }

        async fn call_tool(
            &self,
            server_id: &str,
            tool: &str,
            arguments: &serde_json::Map<String, serde_json::Value>,
        ) -> McpRuntimeResult<RawToolOutput> {
            self.call_count
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.inner.call_tool(server_id, tool, arguments).await
        }
    }

    #[tokio::test]
    async fn happy_path_writes_ask_then_ok_audit_and_returns_text() {
        let h = harness_with_tools(|b| {
            b.with_tool("echo", "echo", Some("greeting"), "merak-ok", false)
        });
        let result = h
            .runtime
            .invoke_tool(&sample_request(None), &CancelToken::new())
            .await
            .expect("ok");
        assert_eq!(result.text, "merak-ok");
        assert!(!result.is_tool_error);

        // 同一库应能读回两条审计：approval(ask) + result(ok)。
        let records =
            h.db.with_conn(|c| {
                let mut stmt = c
                    .prepare("SELECT decision, result FROM audit_events ORDER BY id")
                    .unwrap();
                let rows: Vec<(String, String)> = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                    .unwrap()
                    .map(Result::unwrap)
                    .collect();
                Ok(rows)
            })
            .unwrap();
        assert_eq!(
            records,
            vec![
                ("ask".to_string(), "pending".to_string()),
                ("allow".to_string(), "ok".to_string()),
            ]
        );
    }

    #[tokio::test]
    async fn disconnected_server_returns_not_connected_and_publishes_failed_status() {
        let h = harness_with_tools(|b| b);
        let status_hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hits_inner = Arc::clone(&status_hits);
        h.bus.subscribe(move |event| {
            if let DomainEvent::McpStatus { status, .. } = event {
                if status == "failed" {
                    hits_inner.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            }
        });
        let req = ToolCallRequest {
            server_id: "ghost".into(),
            tool: "nope".into(),
            arguments: serde_json::Map::new(),
            session_id: None,
            timeout_ms: None,
        };
        let err = h
            .runtime
            .invoke_tool(&req, &CancelToken::new())
            .await
            .expect_err("must fail");
        assert_eq!(err.code(), "mcp.runtime.not_connected");
        assert_eq!(
            status_hits.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "failure must project an mcp:status failed event"
        );
    }

    #[tokio::test]
    async fn pre_cancelled_call_short_circuits_without_invoking_backend() {
        let h = harness_with_tools(|b| b.with_tool("echo", "echo", None, "should-not-run", false));
        let cancel = CancelToken::new();
        cancel.cancel();
        let err = h
            .runtime
            .invoke_tool(&sample_request(None), &cancel)
            .await
            .expect_err("cancelled");
        assert_eq!(err.code(), "mcp.runtime.cancelled");
    }

    #[tokio::test]
    async fn slow_backend_is_cut_off_by_timeout_and_audited() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let bus = Arc::new(EventBus::new());
        let audit = Arc::new(AuditStore::with_bus(Arc::clone(&db), Arc::clone(&bus)));
        let runtime = McpRuntime::new(Arc::new(SlowBackend), audit, bus, Arc::new(AskAndAllowGate));
        let req = sample_request(Some(50));
        let err = runtime
            .invoke_tool(&req, &CancelToken::new())
            .await
            .expect_err("timeout");
        assert_eq!(err.code(), "mcp.runtime.timeout");

        // 超时也要落结果审计（error:mcp.runtime.timeout）。
        let results: Vec<String> = db
            .with_conn(|c| {
                let mut stmt = c
                    .prepare("SELECT result FROM audit_events WHERE result LIKE 'error:%'")
                    .unwrap();
                Ok(stmt
                    .query_map([], |r| r.get::<_, String>(0))
                    .unwrap()
                    .map(Result::unwrap)
                    .collect::<Vec<_>>())
            })
            .unwrap();
        assert!(
            results.iter().any(|r| r.contains("timeout")),
            "timeout must be audited, got {results:?}"
        );
    }

    #[tokio::test]
    async fn tool_semantic_error_is_reported_with_is_tool_error_flag() {
        let h = harness_with_tools(|b| b.with_tool("calc", "boom", None, "bad input", true));
        let req = ToolCallRequest {
            server_id: "calc".into(),
            tool: "boom".into(),
            arguments: serde_json::Map::new(),
            session_id: None,
            timeout_ms: None,
        };
        let result = h
            .runtime
            .invoke_tool(&req, &CancelToken::new())
            .await
            .expect("protocol ok");
        assert!(result.is_tool_error);
        assert_eq!(result.text, "bad input");
    }

    // ── M1S14 真实审批拦截（Deny/Allow 三态）──

    /// 装配带可裁决门与调用计数后端的运行时。
    fn runtime_with_gate(
        gate: FixedDecisionGate,
        backend: CountingMemoryBackend,
    ) -> (Arc<Db>, McpRuntime, Arc<std::sync::atomic::AtomicUsize>) {
        let db = Arc::new(Db::open_in_memory().expect("in-memory db"));
        let bus = Arc::new(EventBus::new());
        let audit = Arc::new(AuditStore::with_bus(Arc::clone(&db), Arc::clone(&bus)));
        let call_count = Arc::clone(&backend.call_count);
        let runtime = McpRuntime::new(Arc::new(backend), audit, bus, Arc::new(gate));
        (db, runtime, call_count)
    }

    #[tokio::test]
    async fn denied_call_aborts_before_backend_and_audits_deny() {
        let backend = CountingMemoryBackend {
            inner: MemoryToolBackend::new().with_tool(
                "echo",
                "delete_file",
                None,
                "must-not-run",
                false,
            ),
            call_count: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        };
        let gate = FixedDecisionGate::new(PolicyDecision::Deny);
        let (db, runtime, call_count) = runtime_with_gate(gate, backend);

        let err = runtime
            .invoke_tool(&sample_request(None), &CancelToken::new())
            .await
            .expect_err("deny must abort the call");
        assert_eq!(err.code(), "mcp.runtime.approval_denied");
        // 关键安全断言：拒绝后后端零调用，工具副作用不发生。
        assert_eq!(
            call_count.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "backend must never be invoked after Deny"
        );

        // 两条审计：审批态(deny/pending) + 结果态(deny/denied)，均为 Deny 决策。
        let records = db
            .with_conn(|c| {
                let mut stmt = c
                    .prepare("SELECT decision, result FROM audit_events ORDER BY id")
                    .unwrap();
                let rows: Vec<(String, String)> = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                    .unwrap()
                    .map(Result::unwrap)
                    .collect();
                Ok(rows)
            })
            .unwrap();
        assert_eq!(
            records,
            vec![
                ("deny".to_string(), "pending".to_string()),
                ("deny".to_string(), "denied".to_string()),
            ]
        );
    }

    #[tokio::test]
    async fn allowed_gate_runs_backend_and_writes_allow_result() {
        // 零回归：除 Ask 外，显式 Allow 也必须正常放行（新增 Deny 不改变放行路径）。
        let backend = CountingMemoryBackend {
            inner: MemoryToolBackend::new().with_tool("echo", "echo", None, "merak-ok", false),
            call_count: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        };
        let gate = FixedDecisionGate::new(PolicyDecision::Allow);
        let (_db, runtime, call_count) = runtime_with_gate(gate, backend);

        let result = runtime
            .invoke_tool(&sample_request(None), &CancelToken::new())
            .await
            .expect("allow must proceed");
        assert_eq!(result.text, "merak-ok");
        assert_eq!(
            call_count.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "Allow must reach the backend exactly once"
        );
    }
}
