// SPDX-License-Identifier: MIT

//! OpenAI 兼容 adapter（E4S2）。
//!
//! - [`client::OpenAiChatProvider`]：实现 [`crate::providers::ChatProvider`]，承载官方 OpenAI
//!   与任意 OpenAI 兼容网关（OpenRouter、Ollama `/v1`、自定义网关），差异只在 base URL/鉴权。
//! - [`wire`]：Chat Completions / Models 的线协议 DTO（仅边界可见）。
//! - [`convert`]：领域类型与 wire 的纯函数互转、SSE 分片解析（无网络，可完整单测）。

pub mod client;
pub mod convert;
pub mod wire;

pub use client::{OpenAiChatProvider, OpenAiProviderConfig};
