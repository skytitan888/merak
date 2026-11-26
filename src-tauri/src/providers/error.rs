// SPDX-License-Identifier: MIT

//! Provider 层结构化错误（E4S1）。
//!
//! 错误码是跨层稳定契约：ipc 层后续把它映射成 `AppError`，前端据码映射文案与文档链接。
//! 本层不依赖 tauri/specta，与 core 同为 tauri-free 领域层。
//!
//! E1S6：派生 `thiserror::Error` 统一错误体系；因 `RateLimited` 的 Display 依赖
//! `retry_after_ms` 是否存在的条件分支，无法用单一 `#[error]` 表达，故 Display 仍手写，
//! thiserror 仅负责生成标准 `Error` 实现（source 为 None，与原空实现等价）。

use std::fmt;

/// Provider 调用失败的分类错误。`code()` 输出稳定字符串线值，禁止前端依赖 message 文本。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    /// 401/403：API key 缺失、无效或权限不足。
    Auth { message: String },
    /// 429：限流；retry_after_ms 为服务端给出的建议等待（可能缺失）。
    RateLimited { retry_after_ms: Option<u64> },
    /// 连接层失败（DNS、TLS、连接重置等不可归类为超时的网络问题）。
    Network { message: String },
    /// 请求或读取超时。
    Timeout,
    /// 本地取消令牌触发（用户点停止），不是服务端错误。
    Cancelled,
    /// 400 类：请求结构不合法（空消息、参数越界等）。
    BadRequest { message: String },
    /// 该 provider 不支持请求的能力（如本地 Ollama 不支持某参数）。
    Unsupported { message: String },
    /// 未归类的服务端/内部错误。
    Unknown { message: String },
}

impl ProviderError {
    /// 稳定错误码，命名空间 `provider.*`，与商业文档错误码表对齐。
    pub fn code(&self) -> &'static str {
        match self {
            ProviderError::Auth { .. } => "provider.auth_failed",
            ProviderError::RateLimited { .. } => "provider.rate_limited",
            ProviderError::Network { .. } => "provider.network",
            ProviderError::Timeout => "provider.timeout",
            ProviderError::Cancelled => "provider.cancelled",
            ProviderError::BadRequest { .. } => "provider.bad_request",
            ProviderError::Unsupported { .. } => "provider.unsupported",
            ProviderError::Unknown { .. } => "provider.unknown",
        }
    }

    /// 取消错误的便捷构造（热路径，避免调用方拼字符串）。
    pub fn cancelled() -> Self {
        ProviderError::Cancelled
    }

    /// 超时错误的便捷构造。
    pub fn timeout() -> Self {
        ProviderError::Timeout
    }

    /// 400 类错误的便捷构造。
    pub fn bad_request(message: impl Into<String>) -> Self {
        ProviderError::BadRequest {
            message: message.into(),
        }
    }

    /// 是否为本地取消（调用方可据此静默而非弹错误态）。
    pub fn is_cancelled(&self) -> bool {
        matches!(self, ProviderError::Cancelled)
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProviderError::Auth { message } => write!(f, "{}: {}", self.code(), message),
            ProviderError::RateLimited {
                retry_after_ms: Some(ms),
            } => write!(f, "{}: retry after {} ms", self.code(), ms),
            ProviderError::RateLimited {
                retry_after_ms: None,
            } => {
                write!(f, "{}: rate limited", self.code())
            }
            ProviderError::Network { message } => write!(f, "{}: {}", self.code(), message),
            ProviderError::Timeout => write!(f, "{}: request timed out", self.code()),
            ProviderError::Cancelled => write!(f, "{}: stream cancelled locally", self.code()),
            ProviderError::BadRequest { message } => write!(f, "{}: {}", self.code(), message),
            ProviderError::Unsupported { message } => write!(f, "{}: {}", self.code(), message),
            ProviderError::Unknown { message } => write!(f, "{}: {}", self.code(), message),
        }
    }
}

/// Provider 层统一 Result 别名。
pub type ProviderResult<T> = Result<T, ProviderError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_are_stable() {
        assert_eq!(ProviderError::cancelled().code(), "provider.cancelled");
        assert_eq!(ProviderError::timeout().code(), "provider.timeout");
        assert_eq!(
            ProviderError::bad_request("empty messages").code(),
            "provider.bad_request"
        );
        assert_eq!(
            ProviderError::RateLimited {
                retry_after_ms: Some(500)
            }
            .code(),
            "provider.rate_limited"
        );
    }

    #[test]
    fn cancelled_is_recognizable_and_displayable() {
        let err = ProviderError::cancelled();
        assert!(err.is_cancelled());
        assert!(!ProviderError::timeout().is_cancelled());
        assert!(err.to_string().contains("provider.cancelled"));
    }
}
