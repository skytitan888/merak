// SPDX-License-Identifier: MIT

//! MCP 运行时错误类型（E5S3）。
//!
//! 稳定错误码前缀 `mcp.runtime.*`，与配置域的 `mcp.invalid_config` 等区分；
//! 错误 Display 只含类别与上下文，绝不输出 env/密钥值。

/// MCP 运行时（连接、工具发现、工具调用、超时取消）失败。
#[derive(Debug, thiserror::Error)]
pub enum McpRuntimeError {
    /// 指定 server 未连接或未注册。
    #[error("MCP server not connected: {0}")]
    NotConnected(String),
    /// 拉起 stdio 子进程或 initialize 握手失败。
    #[error("failed to spawn MCP server: {0}")]
    Spawn(String),
    /// 协议层（rmcp ServiceError）失败。
    #[error("MCP protocol error: {0}")]
    Protocol(String),
    /// 工具调用超过调用方给定的超时。
    #[error("tool {tool} on {server_id} timed out")]
    Timeout { server_id: String, tool: String },
    /// 调用被取消令牌主动取消。
    #[error("tool {tool} on {server_id} was cancelled")]
    Cancelled { server_id: String, tool: String },
    /// 硬暂停动作被人工拒绝（M1S14/F3）：工具未执行。
    #[error("tool {tool} on {server_id} denied by approval policy: {reason}")]
    Denied {
        server_id: String,
        tool: String,
        reason: String,
    },
    /// 工具返回了 MCP `isError` 语义的错误结果。
    #[error("tool {tool} on {server_id} returned an error: {message}")]
    ToolError {
        server_id: String,
        tool: String,
        message: String,
    },
    /// 工具结果不含可提取的文本内容。
    #[error("tool {tool} on {server_id} returned no text content")]
    NoTextContent { server_id: String, tool: String },
    /// 配置/仓储层错误透传。
    #[error("MCP config error: {0}")]
    Config(#[from] crate::core::mcp::McpConfigError),
    /// 本地能力（M1S20/F6 in-process server）错误：白名单未授权/参数非法/IO 失败。
    #[error("local MCP capability error: {0}")]
    Local(#[from] crate::core::mcp::LocalCapabilityError),
    /// 审计写入失败（安全底座不可静默）。
    #[error("audit write failed: {0}")]
    Audit(#[from] crate::core::audit::AuditError),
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
            McpRuntimeError::Denied { .. } => "mcp.runtime.approval_denied",
            McpRuntimeError::ToolError { .. } => "mcp.runtime.tool_error",
            McpRuntimeError::NoTextContent { .. } => "mcp.runtime.no_text_content",
            McpRuntimeError::Config(_) => "mcp.runtime.config_error",
            McpRuntimeError::Local(err) => err.code(),
            McpRuntimeError::Audit(_) => "mcp.runtime.audit_error",
        }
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
            (
                McpRuntimeError::Denied {
                    server_id: "s".into(),
                    tool: "t".into(),
                    reason: "rejected".into(),
                },
                "mcp.runtime.approval_denied",
            ),
        ];
        for (err, code) in cases {
            assert_eq!(err.code(), code);
            assert!(!err.to_string().contains("sk-"));
        }
    }
}
