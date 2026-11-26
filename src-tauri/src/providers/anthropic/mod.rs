// SPDX-License-Identifier: MIT

//! Anthropic Messages API adapter（E4S2）。
//!
//! - [`client::AnthropicChatProvider`]：实现 [`crate::providers::ChatProvider`]，走官方
//!   Messages API（`x-api-key` + `anthropic-version`，顶层 system，input_schema 工具）。
//! - [`wire`]：Messages / Models 的线协议 DTO（仅边界可见）。
//! - [`convert`]：领域类型与 wire 的纯函数互转、有状态 SSE 事件解析（无网络，可完整单测）。

pub mod client;
pub mod convert;
pub mod wire;

pub use client::{AnthropicChatProvider, AnthropicProviderConfig};
