//! 审计模块错误类型（E5S3 最小集，E3S5 再扩展策略面）。

use std::fmt;

/// 审计写入/查询失败。
#[derive(Debug)]
pub enum AuditError {
    /// 底层 SQLite 失败。
    Storage(crate::core::storage::StorageError),
    /// 审计记录序列化失败。
    Serde(serde_json::Error),
}

/// 审计模块统一 Result 别名。
pub type AuditResult<T> = Result<T, AuditError>;

impl fmt::Display for AuditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AuditError::Storage(e) => write!(f, "audit storage error: {e}"),
            AuditError::Serde(e) => write!(f, "audit serialization error: {e}"),
        }
    }
}

impl std::error::Error for AuditError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AuditError::Storage(e) => Some(e),
            AuditError::Serde(e) => Some(e),
        }
    }
}

impl From<crate::core::storage::StorageError> for AuditError {
    fn from(value: crate::core::storage::StorageError) -> Self {
        AuditError::Storage(value)
    }
}

impl From<serde_json::Error> for AuditError {
    fn from(value: serde_json::Error) -> Self {
        AuditError::Serde(value)
    }
}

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
