// SPDX-License-Identifier: MIT

//! Provider 抽象层（E4S1）。
//!
//! tauri-free 的模型接入接缝：[`provider::ChatProvider`] trait 定义流式对话能力，
//! [`sse`] 提供纯 SSE 帧解码，[`cancel`] 提供跨任务取消令牌，[`mock`] 给出无网络的
//! 内存实现用于单测与前端联调。E4S2 在此层之上新增 openai/anthropic/compatible adapter
//! 与各自的线协议 DTO，本层类型保持厂商无关、不 derive serde。

pub mod anthropic;
pub mod cancel;
pub mod error;
pub mod http_tls;
pub mod mock;
pub mod openai;
pub mod provider;
pub mod sse;
pub mod types;

pub use anthropic::{AnthropicChatProvider, AnthropicProviderConfig};
pub use cancel::CancellationToken;
pub use error::{ProviderError, ProviderResult};
pub use mock::MockProvider;
pub use openai::{OpenAiChatProvider, OpenAiProviderConfig};
pub use provider::{ChatProvider, StreamSink};
pub use sse::{SseDecoder, SseEvent};
pub use types::{
    ChatMessage, ChatRequest, FinishReason, ModelInfo, Role, StreamEvent, TokenUsage, ToolCall,
    ToolSpec,
};
