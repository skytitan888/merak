//! 配置层错误。与 storage 错误同策略：M0 手写 From/Display，不引 thiserror。

use std::fmt;

/// 配置读写/迁移错误。
#[derive(Debug)]
pub enum ConfigError {
    /// 文件 IO 失败（读写、建目录、rename）。
    Io(String),
    /// JSON 序列化/反序列化失败。
    Json(serde_json::Error),
    /// schema 版本缺失、过新或无对应迁移路径。
    Migration(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Io(msg) => write!(f, "config io error: {msg}"),
            ConfigError::Json(e) => write!(f, "config json error: {e}"),
            ConfigError::Migration(msg) => write!(f, "config migration error: {msg}"),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConfigError::Json(e) => Some(e),
            ConfigError::Io(_) | ConfigError::Migration(_) => None,
        }
    }
}

impl From<std::io::Error> for ConfigError {
    fn from(value: std::io::Error) -> Self {
        ConfigError::Io(value.to_string())
    }
}

impl From<serde_json::Error> for ConfigError {
    fn from(value: serde_json::Error) -> Self {
        ConfigError::Json(value)
    }
}

/// 配置层 `Result` 别名。
pub type ConfigResult<T> = Result<T, ConfigError>;
