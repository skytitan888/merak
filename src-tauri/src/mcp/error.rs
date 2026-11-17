//! MCP 运行时错误类型（E5S3）。
//!
//! 稳定错误码前缀 `mcp.runtime.*`，与配置域的 `mcp.invalid_config` 等区分；
//! 错误 Display 只含类别与上下文，绝不输出 env/密钥值。

use std::fmt;

/// MCP 运行时（连接、工具发现、工具调用、超时取消）失败。
#[derive(Debug)]
pub enum McpRuntimeError {
    /// 指定 server 未连接或未注册。
    NotConnected(String),
    /// 拉起 stdio 子进程或 initialize 握手失败。
    Spawn(String),
    /// 协议层（rmcp ServiceError）失败。
    Protocol(String),
    /// 工具调用超过调用方给定的超时。
    Timeout { server_id: String, tool: String },
    /// 调用被取消令牌主动取消。
    Cancelled { server_id: String, tool: String },
    /// 工具返回了 MCP `isError` 语义的错误结果。
    ToolError {
        server_id: String,
        tool: String,
        message: String,
    },
    /// 工具结果不含可提取的文本内容。
    NoTextContent { server_id: String, tool: String },
    /// 配置/仓储层错误透传。
    Config(crate::core::mcp::McpConfigError),
    /// 审计写入失败（安全底座不可静默）。
    Audit(crate::core::audit::AuditError),
}

/// 稳定错误码，供前端按码分支处理与展示。
impl McpRuntimeError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            McpRuntimeError::NotConnected(_) => "mcp.runtime.not_connected",
            McpRuntimeError::Spawn(_) => "mcp.runtime.spawn_failed",
            McpRuntimeError::Protocol(_) => "mcp.runtime.protocol_error",
            McpRuntimeError::Timeout { .. } => "mcp.runtime.timeout",
            McpRuntimeError::Cancelled { .. } => "mcp.runtime.cancelled",
            McpRuntimeError::ToolError { .. } => "mcp.runtime.tool_error",
            McpRuntimeError::NoTextContent { .. } => "mcp.runtime.no_text_content",
            McpRuntimeError::Config(_) => "mcp.runtime.config_error",
            McpRuntimeError::Audit(_) => "mcp.runtime.audit_error",
        }
    }
}

impl fmt::Display for McpRuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            McpRuntimeError::NotConnected(id) => write!(f, "MCP server not connected: {id}"),
            McpRuntimeError::Spawn(msg) => write!(f, "failed to spawn MCP server: {msg}"),
            McpRuntimeError::Protocol(msg) => write!(f, "MCP protocol error: {msg}"),
            McpRuntimeError::Timeout { server_id, tool } => {
                write!(f, "tool {tool} on {server_id} timed out")
            }
            McpRuntimeError::Cancelled { server_id, tool } => {
                write!(f, "tool {tool} on {server_id} was cancelled")
            }
            McpRuntimeError::ToolError {
                server_id,
                tool,
                message,
            } => write!(f, "tool {tool} on {server_id} returned an error: {message}"),
            McpRuntimeError::NoTextContent { server_id, tool } => {
                write!(f, "tool {tool} on {server_id} returned no text content")
            }
            McpRuntimeError::Config(e) => write!(f, "MCP config error: {e}"),
            McpRuntimeError::Audit(e) => write!(f, "audit write failed: {e}"),
        }
    }
}

impl std::error::Error for McpRuntimeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            McpRuntimeError::Config(e) => Some(e),
            McpRuntimeError::Audit(e) => Some(e),
            _ => None,
        }
    }
}

impl From<crate::core::mcp::McpConfigError> for McpRuntimeError {
    fn from(value: crate::core::mcp::McpConfigError) -> Self {
        McpRuntimeError::Config(value)
    }
}

impl From<crate::core::audit::AuditError> for McpRuntimeError {
    fn from(value: crate::core::audit::AuditError) -> Self {
        McpRuntimeError::Audit(value)
    }
}

/// 运行时统一 Result 别名。
pub type McpRuntimeResult<T> = Result<T, McpRuntimeError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_are_stable_and_display_never_mentions_secrets() {
        let cases = [
            (
                McpRuntimeError::NotConnected("srv".into()),
                "mcp.runtime.not_connected",
            ),
            (
                McpRuntimeError::Spawn("boom".into()),
                "mcp.runtime.spawn_failed",
            ),
            (
                McpRuntimeError::Timeout {
                    server_id: "s".into(),
                    tool: "t".into(),
                },
                "mcp.runtime.timeout",
            ),
            (
                McpRuntimeError::Cancelled {
                    server_id: "s".into(),
                    tool: "t".into(),
                },
                "mcp.runtime.cancelled",
            ),
        ];
        for (err, code) in cases {
            assert_eq!(err.code(), code);
            assert!(!err.to_string().contains("sk-"));
        }
    }
}
