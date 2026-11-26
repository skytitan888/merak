// SPDX-License-Identifier: MIT

//! MCP 应用服务（E5S4）：IPC 层与 MCP 子系统之间的唯一门面。
//!
//! 职责：
//! - 组合配置仓储（`McpConfigStore`）、平台保险库、重连后端与事件总线，对 IPC 暴露
//!   "列 server / 增删改 / 连接 / 断开 / 列工具 / 查状态 / 调工具" 的高层操作。
//! - 连接与调用的故障隔离：单个 server 拉起/握手失败只产生该 server 的 `mcp:status=failed`
//!   事件与 `Err`，不阻断批量操作里的其他 server，也不 panic。
//! - 密钥只经 `resolved_env` 在连接瞬间解析并传给子进程，本结构不缓存密钥值。
//!
//! 生命周期：所有协作者以 `Arc` 持有，配置仓储是每次调用时临时构造的短借用
//! （`McpConfigStore::new(&self.db, ...)`），无需 'static  transmute；需要 'static 的
//! 异步重连闭包克隆 Arc 后在闭包内构造仓储。
//!
//! 本结构不做 tauri/specta 派生，DTO 转换在 `ipc` 层完成（保持 core/mcp 无传输依赖）。

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::core::audit::{AuditEntry, AuditStore, PolicyDecision};
use crate::core::eventbus::{DomainEvent, EventBus};
use crate::core::mcp::{McpConfigStore, McpServerConfig, SecretEnvs, LOCAL_SERVER_ID};
use crate::core::storage::Db;
use crate::core::timeline::{now_epoch_ms, TimelineEmitter, TimelineNodeStatus, TimelineStore};
use crate::core::vault::SecretStore;

use super::backend::{RawToolOutput, ToolBackend};
use super::error::{McpRuntimeError, McpRuntimeResult};
use super::local_backend::LocalToolBackend;
use super::reconnect::ReconnectingToolBackend;
use super::runtime::ApprovalGate;
use super::stdio::StdioToolBackend;
use super::types::{McpConnectionStatus, McpToolInfo, ToolCallRequest, ToolCallResult};

/// 重连闭包类型：每次调用重新解析配置与 env（含 vault 密钥）并发起连接。
type ConnectFn =
    dyn Fn() -> Pin<Box<dyn Future<Output = McpRuntimeResult<()>> + Send>> + Send + Sync;

/// MCP 应用门面。作为 Tauri managed state 共享（内部全 Arc/异步锁，`Send + Sync`）。
pub struct McpHub {
    db: Arc<Db>,
    vault: Arc<dyn SecretStore>,
    backend: Arc<ReconnectingToolBackend<StdioToolBackend>>,
    /// 本地 MCP 能力后端（M1S20/F6）：保留 server id [`LOCAL_SERVER_ID`] 分流，
    /// in-process 执行只读文件系统能力并经白名单闸门，不走 stdio 子进程。
    local: Arc<LocalToolBackend>,
    audit: Arc<AuditStore>,
    bus: Arc<EventBus>,
    /// 工具调用审计 id 计数器（审批/结果两条记录共享一个 request id 前缀）。
    next_call: AtomicU64,
    /// 真实审批门（M1S16）。None 时退回 M0「恒 ask 放行」占位语义，保既有测试零回归；
    /// 生产装配经 [`McpHub::with_approval_gate`] 注入 `PolicyApprovalGate` + IPC 人工通道。
    gate: Option<Arc<dyn ApprovalGate>>,
    /// timeline 步骤发射器（M1S8）：工具调用经 `timeline-event` 频道发 running→终态节点。
    timeline: TimelineEmitter,
}

impl std::fmt::Debug for McpHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpHub").finish_non_exhaustive()
    }
}

impl McpHub {
    /// 装配门面。调用方（应用入口）保证各 Arc 由 managed state 持有、覆盖整个进程生命周期。
    #[must_use]
    pub fn new(
        db: Arc<Db>,
        vault: Arc<dyn SecretStore>,
        bus: Arc<EventBus>,
        audit: Arc<AuditStore>,
    ) -> Self {
        let stdio = Arc::new(StdioToolBackend::new());
        let backend = ReconnectingToolBackend::new_stdio(stdio, Arc::clone(&bus));
        // M1S21：本地能力后端挂同一审计仓储，白名单拒绝在拦截点就地落 Deny 审计。
        let local = Arc::new(LocalToolBackend::new(Arc::clone(&db)).with_audit(Arc::clone(&audit)));
        let timeline = TimelineEmitter::new(Arc::clone(&bus));
        Self {
            db,
            vault,
            backend,
            local,
            audit,
            bus,
            next_call: AtomicU64::new(1),
            gate: None,
            timeline,
        }
    }

    /// 注入真实审批门（M1S16）。返回 self 便于装配链式调用；不注入时 `call_tool` 维持
    /// M0「恒 ask 放行」占位语义，保证既有测试与无策略装配零回归。
    #[must_use]
    pub fn with_approval_gate(mut self, gate: Arc<dyn ApprovalGate>) -> Self {
        self.gate = Some(gate);
        self
    }

    /// 注入 timeline 持久化存储（M1S9）。注入后发射器在每个节点收口处先落库再发事件，
    /// 失败只记录不阻断工具调用；不注入时仅发实时事件（`new()` 测试路径零回归）。
    #[must_use]
    pub fn with_timeline_store(mut self, store: Arc<TimelineStore>) -> Self {
        self.timeline = self.timeline.with_store(store);
        self
    }

    /// 临时配置仓储：借用本结构的 Arc，生命周期随本次方法调用，无 unsafe。
    fn config_store(&self) -> McpConfigStore<'_> {
        McpConfigStore::new(&self.db, self.vault.as_ref())
    }

    // ── 配置读写（透传仓储，密钥不落本结构） ──

    /// 列出全部已配置 server（不含密钥值），按 id 排序。
    pub fn list_configs(&self) -> McpRuntimeResult<Vec<McpServerConfig>> {
        Ok(self.config_store().list()?)
    }

    /// 新增 server 配置与可选密钥（密钥值只进保险库）。
    pub fn create_server(
        &self,
        config: &McpServerConfig,
        secrets: &SecretEnvs,
    ) -> McpRuntimeResult<()> {
        Ok(self.config_store().create(config, secrets)?)
    }

    /// 更新 server 配置（密钥集合差量同步在仓储内完成）。
    pub fn update_server(
        &self,
        config: &McpServerConfig,
        secrets: &SecretEnvs,
    ) -> McpRuntimeResult<()> {
        Ok(self.config_store().update(config, secrets)?)
    }

    /// 删除 server：先断开进程（失败不阻塞），再删配置与级联密钥。
    pub async fn delete_server(&self, server_id: &str) -> McpRuntimeResult<()> {
        if let Err(err) = self.backend.disconnect(server_id).await {
            // 进程可能本就未连接：投影状态但继续删除，避免配置侧残留。
            self.bus.publish(&DomainEvent::McpStatus {
                server_id: server_id.to_string(),
                status: McpConnectionStatus::Failed.as_str().to_string(),
                detail: Some(err.to_string()),
            });
        }
        Ok(self.config_store().delete(server_id)?)
    }

    // ── 连接生命周期 ──

    /// 构造某 server 的重连闭包：闭包内重新读配置、解析 vault env、再连接。
    ///
    /// 所有捕获都是 owned `Arc`/`String`，返回的 future 是 `'static + Send`，
    /// 可被重连层在调用失败后反复执行。
    fn connector(&self, server_id: String) -> Box<ConnectFn> {
        let db = Arc::clone(&self.db);
        let vault = Arc::clone(&self.vault);
        let backend = Arc::clone(&self.backend);
        Box::new(move || {
            let db = Arc::clone(&db);
            let vault = Arc::clone(&vault);
            let backend = Arc::clone(&backend);
            let id = server_id.clone();
            Box::pin(async move {
                let store = McpConfigStore::new(&db, vault.as_ref());
                let config = store.get(&id)?;
                let env = store.resolved_env(&id)?;
                backend.connect(&config, &env).await
            })
        })
    }

    /// 连接单个 server（解析 vault 密钥 → 拉起子进程 → initialize 握手）。
    pub async fn connect_server(&self, server_id: &str) -> McpRuntimeResult<()> {
        (self.connector(server_id.to_string()))().await
    }

    /// 断开单个 server（优雅终止子进程；未连接是 no-op）。
    pub async fn disconnect_server(&self, server_id: &str) -> McpRuntimeResult<()> {
        self.backend.disconnect(server_id).await
    }

    /// 应用启动预热：逐个连接所有已配置 server。
    ///
    /// 故障隔离：任一 server 失败只记录该 id 的 `mcp:status=failed` 事件并继续，
    /// 返回失败 id 列表，绝不因单个坏配置中断整体启动。
    pub async fn connect_all(&self) -> Vec<String> {
        let configs = match self.config_store().list() {
            Ok(c) => c,
            Err(err) => {
                self.bus.publish(&DomainEvent::McpStatus {
                    server_id: "*".to_string(),
                    status: McpConnectionStatus::Failed.as_str().to_string(),
                    detail: Some(err.to_string()),
                });
                return Vec::new();
            }
        };
        let mut failed = Vec::new();
        for config in configs {
            if let Err(err) = self.connect_server(&config.id).await {
                failed.push(config.id.clone());
                self.bus.publish(&DomainEvent::McpStatus {
                    server_id: config.id,
                    status: McpConnectionStatus::Failed.as_str().to_string(),
                    detail: Some(err.to_string()),
                });
            }
        }
        failed
    }

    /// 当前应用层连接状态快照（server_id → status）。
    pub async fn status_snapshot(&self) -> std::collections::HashMap<String, McpConnectionStatus> {
        self.backend.snapshot().await
    }

    // ── 工具发现与调用（走重连后端） ──

    /// 列出某 server 的工具；连接失效时重连层自动恢复（最多 MAX_RECONNECT_ATTEMPTS 次）。
    pub async fn list_tools(&self, server_id: &str) -> McpRuntimeResult<Vec<McpToolInfo>> {
        // 本地 MCP server（M1S20）：in-process 后端，不拉起 stdio 子进程、不重连。
        if server_id == LOCAL_SERVER_ID {
            return self.local.list_tools(server_id).await;
        }
        let connect = self.connector(server_id.to_string());
        let owned_id = server_id.to_string();
        self.backend
            .invoke_with_reconnect(
                server_id,
                move || connect(),
                move |backend| {
                    let backend = Arc::clone(&backend);
                    let sid = owned_id.clone();
                    Box::pin(async move { backend.list_tools(&sid).await })
                },
            )
            .await
    }

    /// 调用工具并写审计（M1S16：真实审批门 + 结果双记录，对齐 E5S3/M1S14）。
    ///
    /// 审批语义：
    /// - 注入了 `gate`（生产装配）：由 [`super::approval::PolicyApprovalGate`] 判定——非敏感动作
    ///   保守 `Ask` 放行；硬暂停动作经 IPC 人工通道回收 Allow/Ask/Deny。
    /// - 未注入 `gate`（既有测试/无策略装配）：退回 M0「恒 Ask 放行」占位，零回归。
    /// - `Deny`：工具绝不执行，落 denied 结果审计并上抛 `mcp.runtime.approval_denied`。
    pub async fn call_tool(
        &self,
        server_id: &str,
        tool: &str,
        arguments: serde_json::Map<String, serde_json::Value>,
        session_id: Option<String>,
    ) -> McpRuntimeResult<ToolCallResult> {
        let target = format!("mcp.{server_id}.{tool}");
        let request_id = format!("mcp-call-{}", self.next_call.fetch_add(1, Ordering::SeqCst));
        let request = ToolCallRequest {
            server_id: server_id.to_string(),
            tool: tool.to_string(),
            arguments: arguments.clone(),
            session_id: session_id.clone(),
            timeout_ms: None,
        };

        // 1. 审批决策。gate 存在走真实策略门（硬暂停会阻塞等前端裁决），否则 M0 恒 Ask 占位。
        let decision = match &self.gate {
            Some(gate) => gate.decide(&request).await,
            None => PolicyDecision::Ask,
        };

        // 2. 审批态审计（真实决策，不再写死 Ask）。
        self.record_audit(
            &format!("{request_id}-approval"),
            "tool_call.approval",
            &target,
            decision,
            "pending",
            session_id.clone(),
            Some(request_id.clone()),
        );

        // 2b. 人工拒绝：零后端调用，落 denied 结果审计并上抛可解释错误（对齐 runtime.rs 拦截点）。
        if decision == PolicyDecision::Deny {
            self.record_audit(
                &format!("{request_id}-result"),
                "tool_call.result",
                &target,
                PolicyDecision::Deny,
                "denied",
                session_id,
                Some(request_id),
            );
            return Err(McpRuntimeError::Denied {
                server_id: server_id.to_string(),
                tool: tool.to_string(),
                reason: "hard-gated action rejected by human approval".to_string(),
            });
        }

        // M1S8：工具调用真实 timeline 节点。仅在带会话上下文时发射（无 session 的内部调用
        // 没有可归属的时间线）；running 与终态复用同一 id/seq（start_tool 返回的节点持有
        // 发射器分配的真实 seq），前端按 id upsert，排序位置不漂移。
        let started_at = now_epoch_ms();
        let timeline_id = format!("{request_id}-tool");
        let timeline_title = format!("调用 {server_id} 工具 {tool}");
        let timeline_detail = if arguments.is_empty() {
            None
        } else {
            Some(serde_json::Value::Object(arguments.clone()).to_string())
        };
        let timeline_node = session_id.as_ref().map(|sid| {
            self.timeline.start_tool(
                timeline_id.clone(),
                sid.clone(),
                timeline_title.clone(),
                started_at,
                server_id.to_string(),
                timeline_detail.clone(),
            )
        });

        // 后端调用分流：本地 server（M1S20）走 in-process 白名单后端，其余走 stdio 重连层。
        // 审批/审计/timeline 对两类调用完全一致，仅这一步的执行后端不同（零旁路）。
        let outcome: McpRuntimeResult<RawToolOutput> = if server_id == LOCAL_SERVER_ID {
            self.local.call_tool(server_id, tool, &arguments).await
        } else {
            let connect = self.connector(server_id.to_string());
            let owned_id = server_id.to_string();
            let owned_tool = tool.to_string();
            self.backend
                .invoke_with_reconnect(
                    server_id,
                    move || connect(),
                    move |backend| {
                        let backend = Arc::clone(&backend);
                        let sid = owned_id.clone();
                        let tool = owned_tool.clone();
                        let arguments = arguments.clone();
                        Box::pin(async move { backend.call_tool(&sid, &tool, &arguments).await })
                    },
                )
                .await
        };

        let duration_ms = now_epoch_ms().saturating_sub(started_at);
        match outcome {
            Ok(raw) => {
                if let Some(node) = timeline_node {
                    // 工具协议层标记的 tool_error 也归为失败终态，否则时间线会与审计结果不一致。
                    let status = if raw.is_tool_error {
                        TimelineNodeStatus::Error
                    } else {
                        TimelineNodeStatus::Done
                    };
                    self.timeline
                        .finish_tool(node, status, duration_ms, Some(raw.text.clone()));
                }
                self.record_audit(
                    &format!("{request_id}-result"),
                    "tool_call.result",
                    &target,
                    decision,
                    if raw.is_tool_error {
                        "tool_error"
                    } else {
                        "ok"
                    },
                    session_id,
                    Some(request_id),
                );
                Ok(ToolCallResult {
                    server_id: server_id.to_string(),
                    tool: tool.to_string(),
                    text: raw.text,
                    is_tool_error: raw.is_tool_error,
                })
            }
            Err(err) => {
                if let Some(node) = timeline_node {
                    self.timeline.finish_tool(
                        node,
                        TimelineNodeStatus::Error,
                        duration_ms,
                        Some(format!("error:{}", err.code())),
                    );
                }
                self.record_audit(
                    &format!("{request_id}-result"),
                    "tool_call.result",
                    &target,
                    decision,
                    &format!("error:{}", err.code()),
                    session_id,
                    Some(request_id),
                );
                Err(err)
            }
        }
    }

    /// 落审计；审计失败不阻断工具调用，但经总线暴露（E1S6 日志底座会落盘）。
    ///
    /// 8 个入参与 [`AuditEntry`] 的 schema 字段一一对应、语义彼此独立，
    /// 不引入仅作包装的临时参数结构体（YAGNI），定向放宽 clippy 参数量限制。
    #[allow(clippy::too_many_arguments)]
    fn record_audit(
        &self,
        id: &str,
        action: &str,
        target: &str,
        decision: PolicyDecision,
        result: &str,
        session_id: Option<String>,
        checkpoint_id: Option<String>,
    ) {
        let entry = AuditEntry {
            id: id.to_string(),
            action: action.to_string(),
            target: target.to_string(),
            decision,
            result: result.to_string(),
            session_id,
            checkpoint_id,
        };
        if let Err(err) = self.audit.record(entry) {
            self.bus.publish(&DomainEvent::McpStatus {
                server_id: target.to_string(),
                status: McpConnectionStatus::Failed.as_str().to_string(),
                detail: Some(format!("audit write failed: {err}")),
            });
        }
    }
}

// 静默未使用的类型别名警告（ConnectFn 在 connector 返回值中使用，保留别名供文档化）。
#[allow(dead_code)]
fn _assert_connect_fn_shape(_f: &ConnectFn) {}

#[cfg(test)]
mod tests {
    use super::super::error::McpRuntimeError;
    use super::*;
    use crate::core::vault::InMemorySecretStore;
    use std::collections::BTreeMap;

    fn test_hub() -> McpHub {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let vault: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::new());
        let bus = Arc::new(EventBus::new());
        let audit = Arc::new(AuditStore::with_bus(Arc::clone(&db), Arc::clone(&bus)));
        McpHub::new(db, vault, bus, audit)
    }

    fn sample_config(id: &str) -> McpServerConfig {
        McpServerConfig {
            id: id.into(),
            display_name: "Fetch".into(),
            command: "uvx".into(),
            args: vec!["mcp-server-fetch".into()],
            env: BTreeMap::new(),
            secret_env_keys: vec![],
        }
    }

    #[test]
    fn create_and_list_configs_roundtrip_without_spawning() {
        // 构造与配置读写不应触碰子进程（连接是显式动作）。
        let hub = test_hub();
        hub.create_server(&sample_config("fetch"), &SecretEnvs::default())
            .unwrap();
        hub.create_server(&sample_config("alpha"), &SecretEnvs::default())
            .unwrap();

        let configs = hub.list_configs().unwrap();
        let ids: Vec<&str> = configs.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["alpha", "fetch"], "list stays id-sorted");
    }

    #[tokio::test]
    async fn delete_server_removes_config_even_when_not_connected() {
        let hub = test_hub();
        hub.create_server(&sample_config("fetch"), &SecretEnvs::default())
            .unwrap();

        // 未连接时删除：disconnect 是 no-op，配置仍应被删除且不报错。
        hub.delete_server("fetch").await.unwrap();
        let err = hub.list_configs().unwrap();
        assert!(err.is_empty());
    }

    #[tokio::test]
    async fn status_snapshot_starts_empty_and_records_connecting_states() {
        let hub = test_hub();
        assert!(hub.status_snapshot().await.is_empty());

        // 连接一个不存在的命令必然失败：验证故障被收敛为 Err + failed 状态，
        // 而不是 panic 或污染其他 server（故障隔离的最小证据）。
        let mut bad = sample_config("ghost");
        bad.command = "merak-definitely-missing-binary-xyz".into();
        hub.create_server(&bad, &SecretEnvs::default()).unwrap();
        let err = hub.connect_server("ghost").await;
        assert!(matches!(
            err,
            Err(McpRuntimeError::Spawn(_)) | Err(McpRuntimeError::Protocol(_))
        ));
        assert_eq!(
            hub.status_snapshot().await.get("ghost"),
            Some(&McpConnectionStatus::Failed)
        );
    }

    #[tokio::test]
    async fn connect_all_collects_every_failure_without_short_circuiting() {
        // E5S4 故障隔离（确定性、无外部二进制依赖）：批量预热里多个坏命令各自只让自己的
        // id 进失败列表并投影 Failed——循环不 panic、不短路，配置一条不丢。
        // "健康 server 不受坏 peer 影响"由 reconnect::tests::one_server_failure_is_isolated_from_another 覆盖。
        let hub = test_hub();
        let missing = |id: &str| {
            let mut cfg = sample_config(id);
            cfg.command = format!("merak-definitely-missing-binary-{id}");
            cfg
        };
        hub.create_server(&missing("alpha"), &SecretEnvs::default())
            .unwrap();
        hub.create_server(&missing("beta"), &SecretEnvs::default())
            .unwrap();

        let failed = hub.connect_all().await;
        // 配置按 id 排序迭代，失败列表保持同序，两个坏 id 都被收集（证明没有首错即返回）。
        assert_eq!(
            failed,
            vec!["alpha".to_string(), "beta".to_string()],
            "every failed id is reported, the loop does not short-circuit"
        );

        // 两条配置仍可列举；两个 server 状态都收敛为 Failed。
        let ids: Vec<String> = hub
            .list_configs()
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, vec!["alpha".to_string(), "beta".to_string()]);
        let snapshot = hub.status_snapshot().await;
        assert_eq!(snapshot.get("alpha"), Some(&McpConnectionStatus::Failed));
        assert_eq!(snapshot.get("beta"), Some(&McpConnectionStatus::Failed));
    }
}
