//! MCP 配置域错误（E5S2）。
//!
//! 错误消息只携带 server id / 变量名等标识，绝不携带密钥值；
//! 底层存储/保险库错误经 `Storage`/`Vault` 归一，不透传平台文本。

use std::fmt;

/// MCP 配置操作失败。
#[derive(Debug)]
pub enum McpConfigError {
    /// 输入不合法（空 id/command、重复 id 等），附带可读原因。
    Invalid(String),
    /// 指定 server 不存在。
    NotFound(String),
    /// 持久化层失败（SQLite）。
    Storage(String),
    /// 保险库失败（密钥读写删）。
    Vault(String),
    /// 序列化/反序列化配置 JSON 失败（理论上不应发生，属内部不变量破坏）。
    Serde(String),
}

/// 配置域结果别名。
pub type McpConfigResult<T> = Result<T, McpConfigError>;

impl McpConfigError {
    /// 稳定错误码，供 IPC 层映射与前端分支判断（不随文案变化）。
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            McpConfigError::Invalid(_) => "mcp.invalid_config",
            McpConfigError::NotFound(_) => "mcp.not_found",
            McpConfigError::Storage(_) => "mcp.storage_error",
            McpConfigError::Vault(_) => "mcp.vault_error",
            McpConfigError::Serde(_) => "mcp.serde_error",
        }
    }
}

impl fmt::Display for McpConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            McpConfigError::Invalid(why) => write!(f, "invalid MCP config: {why}"),
            McpConfigError::NotFound(id) => write!(f, "MCP server not found: {id}"),
            McpConfigError::Storage(why) => write!(f, "MCP config storage failure: {why}"),
            McpConfigError::Vault(why) => write!(f, "secret vault failure: {why}"),
            McpConfigError::Serde(why) => write!(f, "MCP config (de)serialization failure: {why}"),
        }
    }
}

impl std::error::Error for McpConfigError {}

impl From<crate::core::storage::StorageError> for McpConfigError {
    fn from(e: crate::core::storage::StorageError) -> Self {
        McpConfigError::Storage(e.to_string())
    }
}

impl From<rusqlite::Error> for McpConfigError {
    fn from(e: rusqlite::Error) -> Self {
        McpConfigError::Storage(e.to_string())
    }
}

impl From<crate::core::vault::VaultError> for McpConfigError {
    fn from(e: crate::core::vault::VaultError) -> Self {
        McpConfigError::Vault(e.to_string())
    }
}

impl From<serde_json::Error> for McpConfigError {
    fn from(e: serde_json::Error) -> Self {
        McpConfigError::Serde(e.to_string())
    }
}
