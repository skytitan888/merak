// SPDX-License-Identifier: MIT

//! 审计模块错误类型（E5S3 最小集，E3S5 再扩展策略面）。

/// 审计写入/查询失败。
#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    /// 底层 SQLite 失败。
    #[error("audit storage error: {0}")]
    Storage(#[from] crate::core::storage::StorageError),
    /// 审计记录序列化失败。
    #[error("audit serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    /// JSONL 导出文件读写失败（E3S5 F10 底座）。
    #[error("audit export io error: {0}")]
    Io(#[from] std::io::Error),
}

/// 审计模块统一 Result 别名。
pub type AuditResult<T> = Result<T, AuditError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_error_codes_are_stable_strings() {
        let storage = AuditError::Storage(crate::core::storage::StorageError::Connection(
            "boom".into(),
        ));
        assert!(storage.to_string().starts_with("audit storage error:"));
        let serde = AuditError::Serde(serde_json::from_str::<String>("nope").unwrap_err());
        assert!(serde.to_string().starts_with("audit serialization error:"));
    }
}
