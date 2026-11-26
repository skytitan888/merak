// SPDX-License-Identifier: MIT

//! MCP 运行时领域类型（E5S3）。
//!
//! 与 IPC DTO 分离：本模块类型不 derive specta/tauri，仅描述运行时内部数据流；
//! 传输层（ipc）在接线 Story 负责与前端 DTO 互转。

use serde::{Deserialize, Serialize};

/// 一个已连接 server 上的工具描述（由 rmcp `Tool` 归一化而来）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpToolInfo {
    /// 所属 server 的配置 id。
    pub server_id: String,
    /// 工具名（server 内唯一）。
    pub name: String,
    /// 可选人类可读描述。
    pub description: Option<String>,
    /// JSON Schema 字符串（rmcp 给的是 `Arc<Map>`，这里序列化成字符串传递/落审计）。
    pub input_schema_json: String,
}

/// 一次工具调用请求（LLM tool_call 的归一化形态）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallRequest {
    pub server_id: String,
    pub tool: String,
    /// 参数对象；无参工具为空 JSON object `{}`。
    pub arguments: serde_json::Map<String, serde_json::Value>,
    /// 关联会话 id（落审计，可空）。
    pub session_id: Option<String>,
    /// 超时上限（毫秒）；None 用运行时默认值。
    pub timeout_ms: Option<u64>,
}

impl ToolCallRequest {
    /// 审计 target 统一命名：`mcp.<server>.<tool>`。
    #[must_use]
    pub fn audit_target(&self) -> String {
        format!("mcp.{}.{}", self.server_id, self.tool)
    }
}

/// 一次工具调用的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallResult {
    pub server_id: String,
    pub tool: String,
    /// 提取出的文本内容（拼接所有 text content block）。
    pub text: String,
    /// server 是否以 MCP `isError=true` 返回（协议成功但工具语义失败）。
    pub is_tool_error: bool,
}

/// server 连接状态（投影到 `mcp:status` 事件与设置 UI）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpConnectionStatus {
    Connecting,
    Connected,
    Failed,
    Disconnected,
}

impl McpConnectionStatus {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            McpConnectionStatus::Connecting => "connecting",
            McpConnectionStatus::Connected => "connected",
            McpConnectionStatus::Failed => "failed",
            McpConnectionStatus::Disconnected => "disconnected",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_target_uses_dotted_convention() {
        let req = ToolCallRequest {
            server_id: "echo".into(),
            tool: "add".into(),
            arguments: serde_json::Map::new(),
            session_id: Some("s1".into()),
            timeout_ms: None,
        };
        assert_eq!(req.audit_target(), "mcp.echo.add");
    }

    #[test]
    fn connection_status_wire_values_are_snake_case() {
        assert_eq!(McpConnectionStatus::Connected.as_str(), "connected");
        let json = serde_json::to_string(&McpConnectionStatus::Failed).unwrap();
        assert_eq!(json, "\"failed\"");
    }
}
