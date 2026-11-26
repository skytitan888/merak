// SPDX-License-Identifier: MIT

//! 工具后端抽象（E5S3）。
//!
//! 把"向某个 MCP server 列工具/调工具"抽象成 trait，使 [`super::McpRuntime`] 的
//! 审批、审计、超时、取消编排逻辑不直接依赖 rmcp 具体类型，从而可以在无 stdio 子进程、
//! 无网络的情况下用内存后端做确定性单测；生产后端（rmcp stdio）在 `stdio` 子模块实现。

use async_trait::async_trait;

use super::error::McpRuntimeResult;
use super::types::McpToolInfo;

/// 一次工具调用的原始文本结果（后端负责把 content blocks 归并成文本）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawToolOutput {
    pub text: String,
    /// MCP 协议的 `isError` 语义（协议成功返回，但工具自身报错）。
    pub is_tool_error: bool,
}

/// 工具后端：运行时通过它与一个已连接的 MCP server 交互。
///
/// 实现必须 `Send + Sync`，因为运行时把它放进 managed state 跨线程共享。
#[async_trait]
pub trait ToolBackend: Send + Sync {
    /// 列出该后端当前可见的全部工具（已带 server_id 归一化）。
    async fn list_tools(&self, server_id: &str) -> McpRuntimeResult<Vec<McpToolInfo>>;

    /// 调用一个工具；`arguments` 为已校验的 JSON 对象。
    ///
    /// 实现负责把 rmcp 的 `CallToolResult` 归并成 [`RawToolOutput`]，
    /// 并把 `isError` 映射到 `is_tool_error`（协议层错误直接返回 `Err`）。
    async fn call_tool(
        &self,
        server_id: &str,
        tool: &str,
        arguments: &serde_json::Map<String, serde_json::Value>,
    ) -> McpRuntimeResult<RawToolOutput>;
}

pub mod memory {
    //! 确定性内存后端：仅供单测与离线联调，不拉起任何子进程。

    use std::collections::HashMap;
    use std::sync::Mutex;

    use async_trait::async_trait;

    use super::{McpRuntimeResult, RawToolOutput, ToolBackend};
    use crate::mcp::error::McpRuntimeError;
    use crate::mcp::types::McpToolInfo;

    /// 内存工具：入参 JSON 原样回显或返回固定文本，可标记为工具语义错误。
    #[derive(Debug, Clone)]
    struct MemoryTool {
        server_id: String,
        name: String,
        description: Option<String>,
        reply: String,
        is_error: bool,
    }

    /// 内存后端：按 `server_id -> 工具集` 注册，调用按名命中。
    #[derive(Debug, Default)]
    pub struct MemoryToolBackend {
        tools: Mutex<HashMap<String, Vec<MemoryTool>>>,
    }

    impl MemoryToolBackend {
        #[must_use]
        pub fn new() -> Self {
            Self::default()
        }

        /// 注册一个内存工具（链式）。
        pub fn with_tool(
            self,
            server_id: &str,
            name: &str,
            description: Option<&str>,
            reply: &str,
            is_error: bool,
        ) -> Self {
            self.tools
                .lock()
                .expect("memory backend poisoned")
                .entry(server_id.to_string())
                .or_default()
                .push(MemoryTool {
                    server_id: server_id.to_string(),
                    name: name.to_string(),
                    description: description.map(str::to_string),
                    reply: reply.to_string(),
                    is_error,
                });
            self
        }
    }

    #[async_trait]
    impl ToolBackend for MemoryToolBackend {
        async fn list_tools(&self, server_id: &str) -> McpRuntimeResult<Vec<McpToolInfo>> {
            let tools = self.tools.lock().expect("memory backend poisoned");
            let Some(registered) = tools.get(server_id) else {
                return Err(McpRuntimeError::NotConnected(server_id.to_string()));
            };
            Ok(registered
                .iter()
                .map(|t| McpToolInfo {
                    server_id: t.server_id.clone(),
                    name: t.name.clone(),
                    description: t.description.clone(),
                    input_schema_json: String::from("{}"),
                })
                .collect())
        }

        async fn call_tool(
            &self,
            server_id: &str,
            tool: &str,
            _arguments: &serde_json::Map<String, serde_json::Value>,
        ) -> McpRuntimeResult<RawToolOutput> {
            let tools = self.tools.lock().expect("memory backend poisoned");
            let Some(registered) = tools.get(server_id) else {
                return Err(McpRuntimeError::NotConnected(server_id.to_string()));
            };
            let Some(found) = registered.iter().find(|t| t.name == tool) else {
                return Err(McpRuntimeError::Protocol(format!(
                    "tool {tool} not found on server {server_id}"
                )));
            };
            Ok(RawToolOutput {
                text: found.reply.clone(),
                is_tool_error: found.is_error,
            })
        }
    }
}
