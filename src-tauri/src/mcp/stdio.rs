// SPDX-License-Identifier: MIT

//! 生产用 rmcp stdio 工具后端（E5S3）。
//!
//! 每个配置的 MCP server 拉起一个 stdio 子进程，经 `TokioChildProcess` 建立 rmcp 连接，
//! 持有可 clone 的 `Peer<RoleClient>` 放进连接表。单 server 连接/调用失败只影响该 server，
//! 不波及运行时与其他 server（故障隔离的连接侧；自动重连在 E5S4 落地）。
//!
//! 安全：子进程环境变量来自 `McpConfigStore::resolved_env`（明文 env + vault 密钥），
//! 本模块不记录任何 env 值，错误信息只含 server id / 工具名。

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use rmcp::model::{CallToolRequestParams, ClientConfig};
use rmcp::service::RunningService;
use rmcp::transport::TokioChildProcess;
use rmcp::{Peer, RoleClient, ServiceExt};
use tokio::process::Command;
use tokio::sync::RwLock;

use super::backend::{RawToolOutput, ToolBackend};
use super::error::{McpRuntimeError, McpRuntimeResult};
use super::types::McpToolInfo;
use crate::core::mcp::McpServerConfig;

/// 一个已连接 server 的会话。
///
/// 必须持有**完整的 `RunningService`** 而不仅是 clone 出来的 `Peer` + 取消句柄：
/// `RunningService` 的 `Drop`（内部 `DropGuard`）会在值被丢弃时取消后台 service 任务并关闭传输。
/// 早期实现只保存 `peer` 与 `cancellation_token()`、在 `connect` 返回时 drop 掉 `running`，
/// 导致握手成功后服务任务立刻被异步取消、后续 `tools/list` 全部 `Transport closed`
/// （E5S5 真实子进程集成测试首次暴露）。把 `running` 存进连接表即可为连接保活，
/// 断开时调用 [`RunningService::close`] 优雅终止服务并回收子进程。
type ClientPeer = Peer<RoleClient>;
type RunningClient = RunningService<RoleClient, ClientConfig>;

struct ClientSession {
    running: RunningClient,
}

impl ClientSession {
    /// 取可独立持有的请求句柄（Peer 可廉价 clone，生命周期由本会话的 running 保活）。
    fn peer(&self) -> ClientPeer {
        self.running.peer().clone()
    }
}

/// stdio 后端：server_id → 已连接会话的并发映射。
#[derive(Default)]
pub struct StdioToolBackend {
    sessions: RwLock<HashMap<String, ClientSession>>,
}

impl std::fmt::Debug for StdioToolBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StdioToolBackend").finish_non_exhaustive()
    }
}

impl StdioToolBackend {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 拉起并连接一个 server；幂等：已连接则直接复用。
    ///
    /// `env` 由配置仓储的 `resolved_env` 给出（含保险库注入的密钥）。
    pub async fn connect(
        &self,
        config: &McpServerConfig,
        env: &std::collections::BTreeMap<String, String>,
    ) -> McpRuntimeResult<()> {
        {
            let sessions = self.sessions.read().await;
            if sessions.contains_key(&config.id) {
                return Ok(());
            }
        }

        let mut command = Command::new(&config.command);
        command.args(&config.args);
        command.envs(env.iter().map(|(k, v)| (k.clone(), v.clone())));
        // 子进程 stdio 由 TokioChildProcess 接管为 piped。
        command.stdin(std::process::Stdio::piped());
        command.stdout(std::process::Stdio::piped());
        command.stderr(std::process::Stdio::null());

        let transport = TokioChildProcess::new(command).map_err(|e| {
            McpRuntimeError::Spawn(format!("server {} spawn failed: {e}", config.id))
        })?;

        // 空 ClientConfig 即可充当 ClientHandler（rmcp 为其实现了 ClientHandler）。
        // running 必须存进连接表保活（见 ClientSession 文档），不能在此函数末尾 drop。
        let mut running = ClientConfig::default()
            .serve(transport)
            .await
            .map_err(|e| {
                McpRuntimeError::Spawn(format!("server {} initialize failed: {e}", config.id))
            })?;

        let mut sessions = self.sessions.write().await;
        // 双检：并发 connect 时后到者关闭自己刚建的连接，复用先到者。
        if sessions.contains_key(&config.id) {
            drop(sessions);
            running.close().await.ok();
            return Ok(());
        }
        sessions.insert(config.id.clone(), ClientSession { running });
        Ok(())
    }

    /// 断开并移除一个 server（优雅关闭子进程）；未连接是 no-op。
    pub async fn disconnect(&self, server_id: &str) -> McpRuntimeResult<()> {
        let session = self.sessions.write().await.remove(server_id);
        if let Some(mut session) = session {
            // close 取消服务任务并等待 transport.close()/子进程回收完成；
            // 子进程异常退出等 join 错误不改变“会话已从连接表移除”的事实，忽略即可。
            session.running.close().await.ok();
        }
        Ok(())
    }

    /// 当前已连接 server 数（诊断/测试用）。
    pub async fn connected_count(&self) -> usize {
        self.sessions.read().await.len()
    }

    /// 某 server 是否已在连接表内（E5S4 状态查询用，不发起探测）。
    pub async fn is_connected(&self, server_id: &str) -> bool {
        self.sessions.read().await.contains_key(server_id)
    }

    async fn peer_for(&self, server_id: &str) -> McpRuntimeResult<ClientPeer> {
        let sessions = self.sessions.read().await;
        sessions
            .get(server_id)
            .map(ClientSession::peer)
            .ok_or_else(|| McpRuntimeError::NotConnected(server_id.to_string()))
    }
}

#[async_trait]
impl ToolBackend for StdioToolBackend {
    async fn list_tools(&self, server_id: &str) -> McpRuntimeResult<Vec<McpToolInfo>> {
        let peer = self.peer_for(server_id).await?;
        let tools = peer
            .list_all_tools()
            .await
            .map_err(|e| McpRuntimeError::Protocol(format!("list_tools on {server_id}: {e}")))?;
        Ok(tools
            .into_iter()
            .map(|tool| McpToolInfo {
                server_id: server_id.to_string(),
                name: tool.name.as_ref().to_string(),
                description: tool.description.map(|d| d.as_ref().to_string()),
                input_schema_json: serde_json::to_string(&*tool.input_schema)
                    .unwrap_or_else(|_| "{}".to_string()),
            })
            .collect())
    }

    async fn call_tool(
        &self,
        server_id: &str,
        tool: &str,
        arguments: &serde_json::Map<String, serde_json::Value>,
    ) -> McpRuntimeResult<RawToolOutput> {
        let peer = self.peer_for(server_id).await?;
        let params = CallToolRequestParams::new(tool.to_string()).with_arguments(arguments.clone());
        let result = peer
            .call_tool(params)
            .await
            .map_err(|e| McpRuntimeError::Protocol(format!("call {tool} on {server_id}: {e}")))?;

        // 归并所有 text content block；非文本块 M0 暂不回灌（M1 扩展多模态）。
        let text = result
            .content
            .iter()
            .filter_map(|block| block.as_text())
            .map(|text| text.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");

        if text.is_empty() {
            return Err(McpRuntimeError::NoTextContent {
                server_id: server_id.to_string(),
                tool: tool.to_string(),
            });
        }

        Ok(RawToolOutput {
            text,
            is_tool_error: result.is_error.unwrap_or(false),
        })
    }
}

/// 让 `Arc<StdioToolBackend>` 也能直接当 `ToolBackend` 用（运行时存 Arc<dyn ToolBackend>）。
#[async_trait]
impl ToolBackend for Arc<StdioToolBackend> {
    async fn list_tools(&self, server_id: &str) -> McpRuntimeResult<Vec<McpToolInfo>> {
        (**self).list_tools(server_id).await
    }

    async fn call_tool(
        &self,
        server_id: &str,
        tool: &str,
        arguments: &serde_json::Map<String, serde_json::Value>,
    ) -> McpRuntimeResult<RawToolOutput> {
        (**self).call_tool(server_id, tool, arguments).await
    }
}
