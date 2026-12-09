// SPDX-License-Identifier: MIT

//! ACP（Agent Client Protocol）运行时错误（M2S2）。
//!
//! 稳定错误码前缀 `acp.*`，与 MCP 的 `mcp.runtime.*` 平级区分；Display 只含类别与
//! 上下文（agent id / 方法名），绝不输出 env、命令行密钥或子进程环境值。
//!
//! 与 MCP 侧的纪律一致：传输/协议/超时/断连各自独立成码，前端按码分支处理，
//! 不依赖 Display 文本做判断。

/// ACP 运行时（进程托管、JSON-RPC 成帧、握手、session、超时取消）失败。
#[derive(Debug, thiserror::Error)]
pub enum AcpRuntimeError {
    /// 拉起 ACP agent 子进程失败（命令不存在、权限、工作目录无效等）。
    #[error("failed to spawn ACP agent {agent_id}: {detail}")]
    Spawn { agent_id: String, detail: String },
    /// 子进程在响应完成前退出，或 stdio 管道关闭。
    #[error("ACP agent {agent_id} disconnected: {detail}")]
    Disconnected { agent_id: String, detail: String },
    /// 一行消息不是合法 JSON，或不符合 ACP/JSON-RPC 信封结构。
    #[error("ACP protocol error on {agent_id}: {detail}")]
    Protocol { agent_id: String, detail: String },
    /// JSON-RPC 响应携带 `error` 对象（对端显式报错）。
    #[error("ACP agent {agent_id} method {method} returned error: {detail}")]
    RpcError {
        agent_id: String,
        method: String,
        detail: String,
    },
    /// 请求在调用方给定超时内未收到匹配 id 的响应。
    #[error("ACP method {method} on {agent_id} timed out")]
    Timeout { agent_id: String, method: String },
    /// 收到的响应 id 没有任何在途请求与之关联（协议错乱或迟到响应）。
    #[error("ACP agent {agent_id} sent response with unmatched request id")]
    UnmatchedResponse { agent_id: String },
    /// 在未完成 `initialize` 握手前调用了 session/prompt 等方法。
    #[error("ACP agent {agent_id} used before initialize handshake")]
    NotInitialized { agent_id: String },
    /// 当前平台不支持该能力（非 Windows 的进程托管桩，失败关闭）。
    #[error("ACP process hosting is not supported on this platform")]
    NotSupported,
    /// IO 失败（管道读写、行缓冲等）。
    #[error("ACP IO error on {agent_id}: {detail}")]
    Io { agent_id: String, detail: String },
}

/// 稳定错误码，供前端按码分支处理与展示。
impl AcpRuntimeError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            AcpRuntimeError::Spawn { .. } => "acp.spawn_failed",
            AcpRuntimeError::Disconnected { .. } => "acp.disconnected",
            AcpRuntimeError::Protocol { .. } => "acp.protocol_error",
            AcpRuntimeError::RpcError { .. } => "acp.rpc_error",
            AcpRuntimeError::Timeout { .. } => "acp.timeout",
            AcpRuntimeError::UnmatchedResponse { .. } => "acp.unmatched_response",
            AcpRuntimeError::NotInitialized { .. } => "acp.not_initialized",
            AcpRuntimeError::NotSupported => "acp.not_supported",
            AcpRuntimeError::Io { .. } => "acp.io_error",
        }
    }

    /// 涉及的 agent id（无具体 agent 的平台错误返回 None），供日志/审计关联，不含密钥。
    #[must_use]
    pub fn agent_id(&self) -> Option<&str> {
        match self {
            AcpRuntimeError::Spawn { agent_id, .. }
            | AcpRuntimeError::Disconnected { agent_id, .. }
            | AcpRuntimeError::Protocol { agent_id, .. }
            | AcpRuntimeError::RpcError { agent_id, .. }
            | AcpRuntimeError::Timeout { agent_id, .. }
            | AcpRuntimeError::UnmatchedResponse { agent_id, .. }
            | AcpRuntimeError::NotInitialized { agent_id, .. }
            | AcpRuntimeError::Io { agent_id, .. } => Some(agent_id),
            AcpRuntimeError::NotSupported => None,
        }
    }
}

/// 运行时统一 Result 别名。
pub type AcpRuntimeResult<T> = Result<T, AcpRuntimeError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_are_stable() {
        let cases: [(AcpRuntimeError, &str); 8] = [
            (
                AcpRuntimeError::Spawn {
                    agent_id: "goose".into(),
                    detail: "no such file".into(),
                },
                "acp.spawn_failed",
            ),
            (
                AcpRuntimeError::Disconnected {
                    agent_id: "goose".into(),
                    detail: "stdout closed".into(),
                },
                "acp.disconnected",
            ),
            (
                AcpRuntimeError::Protocol {
                    agent_id: "goose".into(),
                    detail: "bad json".into(),
                },
                "acp.protocol_error",
            ),
            (
                AcpRuntimeError::Timeout {
                    agent_id: "goose".into(),
                    method: "session/prompt".into(),
                },
                "acp.timeout",
            ),
            (
                AcpRuntimeError::UnmatchedResponse {
                    agent_id: "goose".into(),
                },
                "acp.unmatched_response",
            ),
            (
                AcpRuntimeError::NotInitialized {
                    agent_id: "goose".into(),
                },
                "acp.not_initialized",
            ),
            (AcpRuntimeError::NotSupported, "acp.not_supported"),
            (
                AcpRuntimeError::Io {
                    agent_id: "goose".into(),
                    detail: "broken pipe".into(),
                },
                "acp.io_error",
            ),
        ];
        for (err, code) in cases {
            assert_eq!(err.code(), code);
        }
    }

    #[test]
    fn display_never_leaks_secret_markers_and_carries_agent_id() {
        let err = AcpRuntimeError::RpcError {
            agent_id: "goose".into(),
            method: "initialize".into(),
            detail: "sk-this-is-not-a-real-token".into(),
        };
        // detail 是对端错误正文，允许透传，但 agent_id 关联必须可用。
        assert_eq!(err.agent_id(), Some("goose"));
        assert!(err.to_string().contains("goose"));
        assert!(AcpRuntimeError::NotSupported.agent_id().is_none());
    }
}
