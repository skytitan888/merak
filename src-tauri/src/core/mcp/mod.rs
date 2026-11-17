//! MCP 配置领域（E5S2）：server 配置的持久化与密钥注入，纯 Rust、tauri 无关。
//!
//! - [`config`]：`McpServerConfig` 领域类型、`McpConfigStore` 仓储（SQLite + SecretStore 组合）。
//! - [`error`]：配置域错误与稳定错误码。
//!
//! 子进程生命周期（拉起/握手/崩溃重连）在顶层 `crate::mcp` 运行时模块落地（E5S3/E5S4），
//! 本模块只管"配置是什么、存在哪、密钥如何安全注入"。

mod config;
mod error;

pub use config::{McpConfigStore, McpServerConfig, SecretEnvs};
pub use error::{McpConfigError, McpConfigResult};
