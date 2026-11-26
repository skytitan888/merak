// SPDX-License-Identifier: MIT

//! OpenAI Chat Completions 线协议 DTO（E4S2）。
//!
//! 仅用于 adapter 边界的序列化/反序列化，与厂商无关的领域类型
//!（[`crate::providers::types`]）分离：领域类型刻意不 derive serde，避免把线上 JSON
//! 形状泄漏进核心抽象。所有字段命名用 serde rename 对齐 OpenAI 的 snake_case。
//!
//! 参考：<https://platform.openai.com/docs/api-reference/chat>（OpenAI 兼容网关如
//! OpenRouter、本地 Ollama `/v1`、本项目接入的 agnes 网关共用同一形状）。

use serde::{Deserialize, Serialize};

/// `GET /models` 响应外层。
#[derive(Debug, Clone, Deserialize)]
pub struct ListModelsResponse {
    pub data: Vec<ModelEntry>,
}

/// `GET /models` 的单条模型记录。OpenAI 还返回 created/owned_by 等字段，这里只取需要的。
#[derive(Debug, Clone, Deserialize)]
pub struct ModelEntry {
    pub id: String,
    #[serde(default)]
    pub object: Option<String>,
}

/// `POST /chat/completions` 请求体。
#[derive(Debug, Clone, Serialize)]
pub struct ChatCompletionRequest {
    pub model: String,
    pub messages: Vec<WireMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    /// 流式开关；adapter 始终发 true（ChatProvider 契约就是流式）。
    pub stream: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<WireTool>,
}

/// 请求里的一条消息（system/user/assistant/tool）。
#[derive(Debug, Clone, Serialize)]
pub struct WireMessage {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<WireToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

/// 请求里声明的一个可调用工具（function 形状）。
#[derive(Debug, Clone, Serialize)]
pub struct WireTool {
    #[serde(rename = "type")]
    pub kind: String,
    pub function: WireFunction,
}

#[derive(Debug, Clone, Serialize)]
pub struct WireFunction {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// OpenAI 要求 parameters 是一个 JSON Schema 对象；领域侧已存为 JSON 字符串，这里透传原值。
    pub parameters: serde_json::Value,
}

/// assistant 消息里的工具调用（请求与流式分片共用）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireToolCall {
    #[serde(default)]
    pub index: Option<u32>,
    pub id: String,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    pub function: WireToolCallFunction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireToolCallFunction {
    pub name: String,
    #[serde(default)]
    pub arguments: String,
}

/// 流式 `chat.completion.chunk` 单个分片。
#[derive(Debug, Clone, Deserialize)]
pub struct ChatCompletionChunk {
    #[serde(default)]
    pub choices: Vec<ChunkChoice>,
    #[serde(default)]
    pub usage: Option<ChunkUsage>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChunkChoice {
    #[serde(default)]
    pub delta: ChunkDelta,
    #[serde(default)]
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChunkDelta {
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub tool_calls: Option<Vec<WireToolCall>>,
}

/// 仅在带 `stream_options.include_usage` 时末片返回的用量。
#[derive(Debug, Clone, Deserialize)]
pub struct ChunkUsage {
    #[serde(default)]
    pub prompt_tokens: Option<u32>,
    #[serde(default)]
    pub completion_tokens: Option<u32>,
    #[serde(default)]
    pub total_tokens: Option<u32>,
}

/// OpenAI 风格错误响应（HTTP 4xx/5xx  body）。
#[derive(Debug, Clone, Deserialize)]
pub struct ErrorResponse {
    pub error: ErrorBody,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ErrorBody {
    pub message: String,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
}
