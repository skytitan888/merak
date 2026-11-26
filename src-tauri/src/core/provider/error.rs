// SPDX-License-Identifier: MIT

//! Provider 配置域错误（E4S2）。
//!
//! 错误消息只携带 provider id 等标识，绝不携带密钥值；底层存储/保险库错误经
//! `Storage`/`Vault` 归一，不透传平台文本（与 `core::mcp::error` 同一纪律）。

/// Provider 配置操作失败。
#[derive(Debug, thiserror::Error)]
pub enum ProviderConfigError {
    /// 输入不合法（空 id、未知 kind、base URL 非法等），附带可读原因。
    #[error("invalid provider config: {0}")]
    Invalid(String),
    /// 指定 provider 不存在。
    #[error("provider not found: {0}")]
    NotFound(String),
    /// 持久化层失败（SQLite）。
    #[error("provider config storage failure: {0}")]
    Storage(String),
    /// 保险库失败（密钥读写删）。
    #[error("secret vault failure: {0}")]
    Vault(String),
    /// 序列化/反序列化配置 JSON 失败（理论上不应发生，属内部不变量破坏）。
    #[error("provider config (de)serialization failure: {0}")]
    Serde(String),
}

/// 配置域结果别名。
pub type ProviderConfigResult<T> = Result<T, ProviderConfigError>;

impl ProviderConfigError {
    /// 稳定错误码，供 IPC 层映射与前端分支判断（不随文案变化）。
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            ProviderConfigError::Invalid(_) => "provider.invalid_config",
            ProviderConfigError::NotFound(_) => "provider.not_found",
            ProviderConfigError::Storage(_) => "provider.storage_error",
            ProviderConfigError::Vault(_) => "provider.vault_error",
            ProviderConfigError::Serde(_) => "provider.serde_error",
        }
    }
}

impl From<crate::core::storage::StorageError> for ProviderConfigError {
    fn from(e: crate::core::storage::StorageError) -> Self {
        ProviderConfigError::Storage(e.to_string())
    }
}

impl From<rusqlite::Error> for ProviderConfigError {
    fn from(e: rusqlite::Error) -> Self {
        ProviderConfigError::Storage(e.to_string())
    }
}

impl From<crate::core::vault::VaultError> for ProviderConfigError {
    fn from(e: crate::core::vault::VaultError) -> Self {
        ProviderConfigError::Vault(e.to_string())
    }
}

impl From<serde_json::Error> for ProviderConfigError {
    fn from(e: serde_json::Error) -> Self {
        ProviderConfigError::Serde(e.to_string())
    }
}
