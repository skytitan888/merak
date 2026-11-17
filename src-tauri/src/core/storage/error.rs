//! 持久化层错误。M0 刻意不引 thiserror：错误种类少，手写 `From` 与 `Display`
//! 即可满足；待错误类型显著扩张（E1S6 统一错误码表）再评估引入。

use std::fmt;

/// SQLite 存储层统一错误。传输层在 `ipc` 侧把它映射为带稳定错误码的 `AppError`。
#[derive(Debug)]
pub enum StorageError {
    /// rusqlite 执行/查询失败（含约束冲突、类型不匹配等）。
    Sqlite(rusqlite::Error),
    /// 迁移失败（schema 版本异常、迁移 SQL 错误等）。
    Migration(rusqlite_migration::Error),
    /// 连接初始化失败（打开数据库文件、pragma 设置）。
    Connection(String),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StorageError::Sqlite(e) => write!(f, "sqlite error: {e}"),
            StorageError::Migration(e) => write!(f, "migration error: {e}"),
            StorageError::Connection(msg) => write!(f, "connection error: {msg}"),
        }
    }
}

impl std::error::Error for StorageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StorageError::Sqlite(e) => Some(e),
            StorageError::Migration(e) => Some(e),
            StorageError::Connection(_) => None,
        }
    }
}

impl From<rusqlite::Error> for StorageError {
    fn from(value: rusqlite::Error) -> Self {
        StorageError::Sqlite(value)
    }
}

impl From<rusqlite_migration::Error> for StorageError {
    fn from(value: rusqlite_migration::Error) -> Self {
        StorageError::Migration(value)
    }
}

/// 存储层 `Result` 别名，统一错误类型。
pub type StorageResult<T> = Result<T, StorageError>;
