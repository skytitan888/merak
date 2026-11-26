// SPDX-License-Identifier: MIT

//! 会话域错误（E4S5）。
//!
//! 错误消息只携带 session id 等标识，不携带消息正文等用户内容；
//! 底层存储错误经 `Storage` 归一，不透传平台文本（与 `core::mcp::error` 同一纪律）。

/// 会话/消息操作失败。
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// 输入不合法（空 id/title、非法 role 等），附带可读原因。
    #[error("invalid session: {0}")]
    Invalid(String),
    /// 指定会话不存在。
    #[error("session not found: {0}")]
    NotFound(String),
    /// 持久化层失败（SQLite）。
    #[error("session storage failure: {0}")]
    Storage(String),
}

/// 会话域结果别名。
pub type SessionResult<T> = Result<T, SessionError>;

impl SessionError {
    /// 稳定错误码，供 IPC 层映射与前端分支判断（不随文案变化）。
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            SessionError::Invalid(_) => "session.invalid_config",
            SessionError::NotFound(_) => "session.not_found",
            SessionError::Storage(_) => "session.storage_error",
        }
    }
}

impl From<crate::core::storage::StorageError> for SessionError {
    fn from(e: crate::core::storage::StorageError) -> Self {
        SessionError::Storage(e.to_string())
    }
}

impl From<rusqlite::Error> for SessionError {
    fn from(e: rusqlite::Error) -> Self {
        SessionError::Storage(e.to_string())
    }
}
