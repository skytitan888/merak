// SPDX-License-Identifier: MIT

//! 外部 ACP agent 注册领域（M2S3）：CLI agent 配置持久化、密钥注入与活动选择，纯 Rust、tauri 无关。
//!
//! - [`config`]：[`ExternalAgentConfig`] 领域类型、[`AgentRegistryStore`] 仓储（SQLite + SecretStore 组合），
//!   覆盖注册/更新/删除/列举/多实例/活动切换，与 `core::mcp::config` 同一安全纪律。
//! - [`error`]：注册表域错误与稳定错误码（前缀 `acp_config.`，区别传输层 `acp.`）。
//!
//! 安全边界：敏感环境变量值只存平台保险库（键 `acp.<id>.env.<var>`），SQLite/配置/日志/Debug
//! 均不含密钥明文。传输层进程拉起（`crate::acp::AgentLaunchSpec`）在上层装配，core 不反向依赖适配器。

mod config;
mod error;

pub use config::{AgentRegistryStore, AgentSecretEnvs, ExternalAgentConfig};
pub use error::{AgentRegistryError, AgentRegistryResult};
