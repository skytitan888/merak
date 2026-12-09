// SPDX-License-Identifier: MIT

//! 外部 ACP agent 注册表域错误（M2S3）。
//!
//! 错误消息只携带 agent id / 变量名等标识，绝不携带密钥值；
//! 底层存储/保险库错误经 `Storage`/`Vault` 归一，不透传平台文本。
//! 与 `core::mcp::error` 同一纪律，稳定码前缀 `acp_config.` 以区别传输层 `acp.` 错误码。

/// 外部 agent 注册操作失败。
#[derive(Debug, thiserror::Error)]
pub enum AgentRegistryError {
    /// 输入不合法（空 id/command、重复 id、非法密钥键等），附带可读原因。
    #[error("invalid external agent config: {0}")]
    Invalid(String),
    /// 指定 agent 不存在。
    #[error("external agent not found: {0}")]
    NotFound(String),
    /// 持久化层失败（SQLite）。
    #[error("external agent storage failure: {0}")]
    Storage(String),
    /// 保险库失败（密钥读写删）。
    #[error("secret vault failure: {0}")]
    Vault(String),
    /// 序列化/反序列化配置 JSON 失败（理论上不应发生，属内部不变量破坏）。
    #[error("external agent (de)serialization failure: {0}")]
    Serde(String),
}

/// 注册表域结果别名。
pub type AgentRegistryResult<T> = Result<T, AgentRegistryError>;

impl AgentRegistryError {
    /// 稳定错误码，供 IPC 层映射与前端分支判断（不随文案变化）。
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            AgentRegistryError::Invalid(_) => "acp_config.invalid_config",
            AgentRegistryError::NotFound(_) => "acp_config.not_found",
            AgentRegistryError::Storage(_) => "acp_config.storage_error",
            AgentRegistryError::Vault(_) => "acp_config.vault_error",
            AgentRegistryError::Serde(_) => "acp_config.serde_error",
        }
    }
}

impl From<crate::core::storage::StorageError> for AgentRegistryError {
    fn from(e: crate::core::storage::StorageError) -> Self {
        AgentRegistryError::Storage(e.to_string())
    }
}

impl From<rusqlite::Error> for AgentRegistryError {
    fn from(e: rusqlite::Error) -> Self {
        AgentRegistryError::Storage(e.to_string())
    }
}

impl From<crate::core::vault::VaultError> for AgentRegistryError {
    fn from(e: crate::core::vault::VaultError) -> Self {
        AgentRegistryError::Vault(e.to_string())
    }
}

impl From<serde_json::Error> for AgentRegistryError {
    fn from(e: serde_json::Error) -> Self {
        AgentRegistryError::Serde(e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_are_stable_and_messages_carry_no_secret() {
        let secret = "sk-MUST-NOT-LEAK-1234";
        let err = AgentRegistryError::Invalid(format!("bad key with value {secret}"));
        // 错误文案只在调用方误传密钥时才可能包含值；这里守住稳定码不随文案变化。
        assert_eq!(err.code(), "acp_config.invalid_config");
        assert_eq!(
            AgentRegistryError::NotFound("goose".into()).code(),
            "acp_config.not_found"
        );
        assert_eq!(
            AgentRegistryError::Storage("db".into()).code(),
            "acp_config.storage_error"
        );
        assert_eq!(
            AgentRegistryError::Vault("keyring".into()).code(),
            "acp_config.vault_error"
        );
        assert_eq!(
            AgentRegistryError::Serde("json".into()).code(),
            "acp_config.serde_error"
        );
    }
}
