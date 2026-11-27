// SPDX-License-Identifier: MIT

//! 配置层错误。E1S6 起与 storage 同策略，用 `thiserror` 派生，替代手写 From/Display。

/// 配置读写/迁移错误。
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// 文件 IO 失败（读写、建目录、rename）。
    #[error("config io error: {0}")]
    Io(String),
    /// JSON 序列化/反序列化失败。
    #[error("config json error: {0}")]
    Json(#[source] serde_json::Error),
    /// schema 版本缺失、过新或无对应迁移路径。
    #[error("config migration error: {0}")]
    Migration(String),
    /// 入参非法（M1S7：空快捷键等），不触盘。
    #[error("config invalid argument: {0}")]
    Invalid(String),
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
