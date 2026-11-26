// SPDX-License-Identifier: MIT

//! Provider 配置领域（E4S2）：模型 provider 配置的持久化与密钥注入，纯 Rust、tauri 无关。
//!
//! - [`config`]：[`ProviderConfig`] 领域类型、[`ProviderKind`] 厂商枚举、
//!   [`ProviderConfigStore`] 仓储（SQLite + SecretStore 组合，API key 只入保险库）。
//! - [`error`]：配置域错误与稳定错误码。
//!
//! 实际 HTTP 流式调用在顶层 `crate::providers` 运行时模块落地（OpenAI/Anthropic adapter），
//! 本模块只管"provider 配置是什么、存在哪、密钥如何安全注入"。

mod config;
mod error;

pub use config::{ProviderConfig, ProviderConfigStore, ProviderKind};
pub use error::{ProviderConfigError, ProviderConfigResult};
