// SPDX-License-Identifier: MIT

//! 检查点域错误（M1S17）。
//!
//! 与 `core::session::error` 同一纪律：底层存储/进程错误归一为稳定字符串，
//! 不透传平台文本；稳定错误码由 IPC 层映射为 `AppError`，前端只分支不解析文案。

/// worktree 检查点/回滚操作失败。
#[derive(Debug, thiserror::Error)]
pub enum CheckpointError {
    /// 输入不合法（空 session id / 路径、非 git 仓库等），附带可读原因。
    #[error("invalid checkpoint request: {0}")]
    Invalid(String),
    /// 指定检查点不存在。
    #[error("checkpoint not found: {0}")]
    NotFound(String),
    /// git 子进程执行失败（退出码非零或无法拉起），附带命令与 stderr 摘要。
    #[error("git operation failed: {0}")]
    Git(String),
    /// 通用目录快照/回滚失败（M1S18，非 git 场景的复制、对拍、半写清理等）。
    #[error("directory snapshot failed: {0}")]
    Snapshot(String),
    /// 持久化层失败（SQLite）。
    #[error("checkpoint storage failure: {0}")]
    Storage(String),
    /// 文件系统 IO 失败（worktree 目录创建/删除等）。
    #[error("checkpoint io failure: {0}")]
    Io(#[from] std::io::Error),
    /// 检查点 payload 序列化/反序列化失败。
    #[error("checkpoint serialization failure: {0}")]
    Serde(#[from] serde_json::Error),
}

/// 检查点域结果别名。
pub type CheckpointResult<T> = Result<T, CheckpointError>;

impl CheckpointError {
    /// 稳定错误码，供 IPC 层映射与前端分支判断（不随文案变化）。
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            CheckpointError::Invalid(_) => "checkpoint.invalid_request",
            CheckpointError::NotFound(_) => "checkpoint.not_found",
            CheckpointError::Git(_) => "checkpoint.git_failure",
            CheckpointError::Snapshot(_) => "checkpoint.snapshot_failure",
            CheckpointError::Storage(_) => "checkpoint.storage_error",
            CheckpointError::Io(_) => "checkpoint.io_error",
            CheckpointError::Serde(_) => "checkpoint.serde_error",
        }
    }
}

impl From<crate::core::storage::StorageError> for CheckpointError {
    fn from(err: crate::core::storage::StorageError) -> Self {
        CheckpointError::Storage(err.to_string())
    }
}

impl From<rusqlite::Error> for CheckpointError {
    fn from(err: rusqlite::Error) -> Self {
        CheckpointError::Storage(err.to_string())
    }
}
