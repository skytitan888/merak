// SPDX-License-Identifier: MIT

//! CDP（Chrome DevTools Protocol）运行时错误（M2S14）。
//!
//! 稳定错误码前缀 `cdp.*`，与 `acp.*`/`mcp.runtime.*` 平级区分；Display 只含类别与
//! 上下文（端口 / target id / 方法名），绝不输出启动参数里可能携带的环境值或用户路径敏感片段。
//!
//! 与 ACP 侧纪律一致（见 [`crate::acp::error`]）：传输/协议/超时/断连/进程各自独立成码，
//! 前端按码分支处理，不依赖 Display 文本做判断。失败一律关闭，不做隐式像素兜底（ADR-0065）。

/// CDP 运行时（进程托管、HTTP 发现、WebSocket 成帧、命令往返、重连）失败。
#[derive(Debug, thiserror::Error)]
pub enum CdpError {
    /// 拉起/附加系统浏览器失败（可执行文件缺失、端口占用、独立 profile 不可写等）。
    #[error("failed to launch or attach browser on port {port}: {detail}")]
    Launch { port: u16, detail: String },
    /// 浏览器进程在连接建立后退出，或 WebSocket 关闭/EOF。
    #[error("browser on port {port} disconnected: {detail}")]
    Disconnected { port: u16, detail: String },
    /// 一帧不是合法 JSON，或不符合 CDP/JSON-RPC 信封结构。
    #[error("CDP protocol error on port {port}: {detail}")]
    Protocol { port: u16, detail: String },
    /// CDP 命令响应携带 `error` 对象（对端显式报错）。
    #[error("CDP method {method} on port {port} returned error: {detail}")]
    RpcError {
        port: u16,
        method: String,
        detail: String,
    },
    /// 命令在调用方给定超时内未收到匹配 id 的响应。
    #[error("CDP method {method} on port {port} timed out")]
    Timeout { port: u16, method: String },
    /// 收到的响应 id 没有任何在途命令与之关联（协议错乱或迟到响应）。
    #[error("CDP port {port} sent response with unmatched command id")]
    UnmatchedResponse { port: u16 },
    /// HTTP 发现层（/json/version、/json/list）不可达或返回了非预期结构。
    #[error("CDP discovery on port {port} failed: {detail}")]
    Discovery { port: u16, detail: String },
    /// 请求的 target（标签页）不存在或已关闭。
    #[error("CDP target {target_id} on port {port} not found or closed")]
    TargetNotFound { port: u16, target_id: String },
    /// 当前平台不支持该能力（非 Windows 的进程托管桩，失败关闭）。
    #[error("CDP browser hosting is not supported on this platform")]
    NotSupported,
    /// IO 失败（TCP 连接、WebSocket 读写、进程管道等）。
    #[error("CDP IO error on port {port}: {detail}")]
    Io { port: u16, detail: String },
    /// 定位不到元素（AX 语义零命中或 DOM 兜底 querySelector 未命中）；失败关闭，绝不盲点。
    #[error("CDP element not found on port {port}: {detail}")]
    ElementNotFound { port: u16, detail: String },
    /// 选择器命中多个元素（歧义）；不替用户猜第一个，失败关闭交还决策。
    #[error("CDP selector matched {count} elements ambiguously on port {port}: {detail}")]
    AmbiguousMatch {
        port: u16,
        count: usize,
        detail: String,
    },
    /// 浏览器正处于人工接管（M2S16）：agent 动作必须暂停，绝不发出隐藏动作。
    #[error(
        "browser on port {port} is under manual human control; agent actions are paused: {detail}"
    )]
    TakeoverActive { port: u16, detail: String },
    /// 浏览器动作被策略/人工审批拒绝（M2S16）：失败关闭，动作绝不执行。
    #[error("browser action on port {port} denied by policy or human approval: {detail}")]
    ApprovalDenied { port: u16, detail: String },
}

/// 稳定错误码，供前端按码分支处理与展示。
impl CdpError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            CdpError::Launch { .. } => "cdp.launch_failed",
            CdpError::Disconnected { .. } => "cdp.disconnected",
            CdpError::Protocol { .. } => "cdp.protocol_error",
            CdpError::RpcError { .. } => "cdp.rpc_error",
            CdpError::Timeout { .. } => "cdp.timeout",
            CdpError::UnmatchedResponse { .. } => "cdp.unmatched_response",
            CdpError::Discovery { .. } => "cdp.discovery_failed",
            CdpError::TargetNotFound { .. } => "cdp.target_not_found",
            CdpError::NotSupported => "cdp.not_supported",
            CdpError::Io { .. } => "cdp.io_error",
            CdpError::ElementNotFound { .. } => "cdp.element_not_found",
            CdpError::AmbiguousMatch { .. } => "cdp.ambiguous_match",
            CdpError::TakeoverActive { .. } => "cdp.takeover_active",
            CdpError::ApprovalDenied { .. } => "cdp.approval_denied",
        }
    }

    /// 涉及的调试端口（无具体端口的平台错误返回 None），供日志/审计关联。
    #[must_use]
    pub fn port(&self) -> Option<u16> {
        match self {
            CdpError::Launch { port, .. }
            | CdpError::Disconnected { port, .. }
            | CdpError::Protocol { port, .. }
            | CdpError::RpcError { port, .. }
            | CdpError::Timeout { port, .. }
            | CdpError::UnmatchedResponse { port, .. }
            | CdpError::Discovery { port, .. }
            | CdpError::TargetNotFound { port, .. }
            | CdpError::ElementNotFound { port, .. }
            | CdpError::AmbiguousMatch { port, .. }
            | CdpError::TakeoverActive { port, .. }
            | CdpError::ApprovalDenied { port, .. }
            | CdpError::Io { port, .. } => Some(*port),
            CdpError::NotSupported => None,
        }
    }
}

/// 运行时统一 Result 别名。
pub type CdpResult<T> = Result<T, CdpError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_are_stable() {
        let cases: [(CdpError, &str); 14] = [
            (
                CdpError::Launch {
                    port: 9222,
                    detail: "spawn failed".into(),
                },
                "cdp.launch_failed",
            ),
            (
                CdpError::Disconnected {
                    port: 9222,
                    detail: "ws closed".into(),
                },
                "cdp.disconnected",
            ),
            (
                CdpError::Protocol {
                    port: 9222,
                    detail: "bad json".into(),
                },
                "cdp.protocol_error",
            ),
            (
                CdpError::RpcError {
                    port: 9222,
                    method: "Target.attachToTarget".into(),
                    detail: "no such target".into(),
                },
                "cdp.rpc_error",
            ),
            (
                CdpError::Timeout {
                    port: 9222,
                    method: "Page.navigate".into(),
                },
                "cdp.timeout",
            ),
            (
                CdpError::UnmatchedResponse { port: 9222 },
                "cdp.unmatched_response",
            ),
            (
                CdpError::Discovery {
                    port: 9222,
                    detail: "connection refused".into(),
                },
                "cdp.discovery_failed",
            ),
            (
                CdpError::TargetNotFound {
                    port: 9222,
                    target_id: "t-1".into(),
                },
                "cdp.target_not_found",
            ),
            (CdpError::NotSupported, "cdp.not_supported"),
            (
                CdpError::Io {
                    port: 9222,
                    detail: "broken pipe".into(),
                },
                "cdp.io_error",
            ),
            (
                CdpError::ElementNotFound {
                    port: 9222,
                    detail: "role=button, name=Save".into(),
                },
                "cdp.element_not_found",
            ),
            (
                CdpError::AmbiguousMatch {
                    port: 9222,
                    count: 3,
                    detail: "role=button".into(),
                },
                "cdp.ambiguous_match",
            ),
            (
                CdpError::TakeoverActive {
                    port: 9222,
                    detail: "manual control".into(),
                },
                "cdp.takeover_active",
            ),
            (
                CdpError::ApprovalDenied {
                    port: 9222,
                    detail: "human deny".into(),
                },
                "cdp.approval_denied",
            ),
        ];
        for (err, code) in cases {
            assert_eq!(err.code(), code);
        }
    }

    #[test]
    fn display_carries_port_and_not_supported_has_none() {
        let err = CdpError::RpcError {
            port: 9222,
            method: "DOM.querySelector".into(),
            detail: "node detached".into(),
        };
        assert_eq!(err.port(), Some(9222));
        assert!(err.to_string().contains("9222"));
        assert!(err.to_string().contains("DOM.querySelector"));
        assert!(CdpError::NotSupported.port().is_none());
    }
}
