// SPDX-License-Identifier: MIT

//! Anthropic Messages API 线协议 DTO（E4S2）。
//!
//! 仅用于 adapter 边界的序列化/反序列化，与厂商无关的领域类型
//!（[`crate::providers::types`]）分离。Anthropic 与 OpenAI 的关键形状差异：
//! - 端点是 `POST /v1/messages`，鉴权用 `x-api-key` + `anthropic-version` 头，而非 Bearer。
//! - system 提示是请求体顶层字段，不放在 messages 里。
//! - `max_tokens` 必填；工具声明用 `input_schema`（OpenAI 叫 `parameters`）。
//! - 流式事件靠 `type` 区分（message_start/content_block_delta/message_delta/message_stop…）。
//!
//! 参考：<https://docs.anthropic.com/en/api/messages> 与
//! <https://docs.anthropic.com/en/api/messages-streaming>。

use serde::{Deserialize, Serialize};

/// `GET /models` 响应外层。
#[derive(Debug, Clone, Deserialize)]
pub struct ListModelsResponse {
    pub data: Vec<ModelEntry>,
}

/// `GET /models` 单条记录；Anthropic 直接返回 display_name。
#[derive(Debug, Clone, Deserialize)]
pub struct ModelEntry {
    pub id: String,
    #[serde(default, rename = "display_name")]
    pub display_name: Option<String>,
}

/// `POST /messages` 请求体。
#[derive(Debug, Clone, Serialize)]
pub struct MessagesRequest {
    pub model: String,
    /// Anthropic 必填；领域侧缺省时由 convert 层给默认值。
    pub max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    pub messages: Vec<WireMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    /// 流式开关；adapter 始终发 true。
    pub stream: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<WireTool>,
}

/// M0 只用字符串 content；工具结果（Role::Tool）在 convert 层降级为 user 文本消息。
#[derive(Debug, Clone, Serialize)]
pub struct WireMessage {
    /// Anthropic 只接受 "user" / "assistant"。
    pub role: String,
    pub content: String,
}

/// Anthropic 工具声明：input_schema 是一个 JSON Schema 对象。
#[derive(Debug, Clone, Serialize)]
pub struct WireTool {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub input_schema: serde_json::Value,
}

/// 流式 SSE 事件的内部标签枚举（按 JSON 的 `type` 字段分发）。
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type")]
pub enum StreamMessage {
    /// 流开始，携带消息级元数据与 input token 用量。
    #[serde(rename = "message_start")]
    MessageStart { message: MessageStartBody },
    /// 一个 content block 开始（text 或 tool_use）。
    #[serde(rename = "content_block_start")]
    ContentBlockStart {
        index: u32,
        content_block: ContentBlockStart,
    },
    /// content block 增量（text_delta / input_json_delta）。
    #[serde(rename = "content_block_delta")]
    ContentBlockDelta { index: u32, delta: ContentDelta },
    /// 一个 content block 结束。
    #[serde(rename = "content_block_stop")]
    ContentBlockStop { index: u32 },
    /// 消息级增量，携带 stop_reason 与 output token 用量。
    #[serde(rename = "message_delta")]
    MessageDelta {
        delta: MessageDeltaBody,
        #[serde(default)]
        usage: Option<DeltaUsage>,
    },
    /// 整条流结束。
    #[serde(rename = "message_stop")]
    MessageStop,
    /// 心跳，忽略。
    #[serde(rename = "ping")]
    Ping,
    /// 前向兼容：未识别事件不报错，解析器直接跳过。
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MessageStartBody {
    #[serde(default)]
    pub usage: Option<StartUsage>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct StartUsage {
    #[serde(default, rename = "input_tokens")]
    pub input_tokens: Option<u32>,
}

/// content_block_start 的 block 描述；text 与 tool_use 字段平铺，按 type 取用。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ContentBlockStart {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub text: Option<String>,
    /// tool_use block 的工具调用 id。
    #[serde(default)]
    pub id: Option<String>,
    /// tool_use block 的工具名。
    #[serde(default)]
    pub name: Option<String>,
}

/// content_block_delta 的增量体。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ContentDelta {
    #[serde(rename = "type")]
    pub kind: String,
    /// text_delta 的文本增量。
    #[serde(default)]
    pub text: Option<String>,
    /// input_json_delta 的工具参数 JSON 分片。
    #[serde(default, rename = "partial_json")]
    pub partial_json: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MessageDeltaBody {
    #[serde(default, rename = "stop_reason")]
    pub stop_reason: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DeltaUsage {
    #[serde(default, rename = "output_tokens")]
    pub output_tokens: Option<u32>,
}

/// Anthropic 错误响应（HTTP 4xx/5xx body）。
#[derive(Debug, Clone, Deserialize)]
pub struct ErrorResponse {
    pub error: ErrorBody,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ErrorBody {
    pub message: String,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
}
