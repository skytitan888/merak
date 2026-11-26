// SPDX-License-Identifier: MIT

//! 持久化层错误。E1S6 起用 `thiserror` 派生 `Display`/`Error`/`From`，
//! 替代早期手写样板；稳定错误码仍由 IPC 层映射为 `AppError`（本层不依赖 tauri）。

/// SQLite 存储层统一错误。传输层在 `ipc` 侧把它映射为带稳定错误码的 `AppError`。
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// rusqlite 执行/查询失败（含约束冲突、类型不匹配等）。
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// 迁移失败（schema 版本异常、迁移 SQL 错误等）。
    #[error("migration error: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    /// 连接初始化失败（打开数据库文件、pragma 设置）。
    #[error("connection error: {0}")]
    Connection(String),
}

/// 存储层 `Result` 别名，统一错误类型。
pub type StorageResult<T> = Result<T, StorageError>;
