// SPDX-License-Identifier: MIT

//! MCP 配置领域（E5S2）：server 配置的持久化与密钥注入，纯 Rust、tauri 无关。
//!
//! - [`config`]：`McpServerConfig` 领域类型、`McpConfigStore` 仓储（SQLite + SecretStore 组合）。
//! - [`error`]：配置域错误与稳定错误码。
//! - [`local_capability`]：本地 MCP server（F6/M1S20）的能力目录与白名单仓储。
//!
//! 子进程生命周期（拉起/握手/崩溃重连）在顶层 `crate::mcp` 运行时模块落地（E5S3/E5S4），
//! 本模块只管"配置是什么、存在哪、密钥如何安全注入"。

mod config;
mod error;
mod local_capability;

pub use config::{McpConfigStore, McpServerConfig, SecretEnvs};
pub use error::{McpConfigError, McpConfigResult};
pub use local_capability::{
    is_physically_contained, is_within, normalize_absolute, LocalCapabilityError,
    LocalCapabilityResult, LocalCapabilityStore, LocalGrant, LocalToolDescriptor, LOCAL_SERVER_ID,
    LOCAL_TOOL_CATALOG,
};
