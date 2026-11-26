// SPDX-License-Identifier: MIT

//! Provider 领域类型（E4S1）。
//!
//! 分层约定（与 core 一致）：这些是**领域层类型**，只服务 Rust 内部，不 derive serde/specta，
//! 也不依赖 tauri。E4S2 各 adapter 再定义自己的线协议 DTO（OpenAI/Anthropic JSON），
//! 在边界把本类型与 wire DTO 互转；IPC 层的 `ChatMessage`/`MessageRole` 是另一套边界 DTO，
//! 由命令层负责映射，避免本层被具体厂商 JSON 形状或前端契约绑死。

use crate::providers::error::ProviderResult;

/// 聊天角色。线值（`user`/`assistant`/...）由 E4S2 adapter 映射，领域层只用枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

/// 模型发起的一次工具调用（M0 只定型结构，E5S3 接真实 MCP 回填）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    /// 同一条 assistant 消息内区分多个并行工具调用的索引/id。
    pub id: String,
    /// 工具名（对应 MCP `server/tool` 或内置工具）。
    pub name: String,
    /// 模型给出的入参，JSON 字符串原样承载，解析在工具执行侧。
    pub arguments_json: String,
}

/// 一条可发给模型的上下文消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
    /// assistant 消息携带的工具调用；其他角色为空。
    pub tool_calls: Vec<ToolCall>,
    /// role=Tool 时对应的工具调用 id；其他角色为 None。
    pub tool_call_id: Option<String>,
}

impl ChatMessage {
    /// 便捷构造普通文本消息（最常用路径，tool_calls 留空）。
    pub fn text(role: Role, content: impl Into<String>) -> Self {
        Self {
            role,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }
}

/// 可暴露给模型的工具声明（schema_json 为 JSON Schema，MCP 工具直接透传其 inputSchema）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSpec {
    pub name: String,
    pub description: Option<String>,
    pub schema_json: String,
}

/// `list_models` 返回的模型描述。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    /// 线协议里的模型 id（如 `gpt-4o-mini`、`claude-3-5-sonnet-latest`）。
    pub id: String,
    /// 展示名，缺失时 UI 回落到 id。
    pub display_name: Option<String>,
}

/// 一次 chat completion 请求（厂商无关的归一化形态）。
#[derive(Debug, Clone, PartialEq)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    /// 采样温度；None 表示不发送该参数，沿用服务端默认。
    pub temperature: Option<f32>,
    /// 单次响应最大 token 数；None 用服务端默认。
    pub max_tokens: Option<u32>,
    /// 可选工具集；空 Vec 表示纯对话。
    pub tools: Vec<ToolSpec>,
}

impl ChatRequest {
    /// 最小请求构造器（无采样参数、无工具）。
    pub fn new(model: impl Into<String>, messages: Vec<ChatMessage>) -> Self {
        Self {
            model: model.into(),
            messages,
            temperature: None,
            max_tokens: None,
            tools: Vec::new(),
        }
    }

    /// adapter 入口统一校验：空消息或全空内容没有合法的 chat completion。
    pub fn validate(&self) -> ProviderResult<()> {
        if self.messages.is_empty() {
            return Err(crate::providers::error::ProviderError::bad_request(
                "messages must not be empty",
            ));
        }
        if self.messages.iter().all(|m| m.content.trim().is_empty()) {
            return Err(crate::providers::error::ProviderError::bad_request(
                "at least one message must have non-empty content",
            ));
        }
        Ok(())
    }
}

/// 流结束原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishReason {
    /// 模型自然结束（stop 序列）。
    Stop,
    /// 命中 max_tokens 截断。
    Length,
    /// 结束于工具调用。
    ToolCalls,
    /// 服务端未提供或无法归类。
    Other,
}

/// 结束帧的用量统计（部分 provider 不返回，字段均可选）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TokenUsage {
    pub prompt_tokens: Option<u32>,
    pub completion_tokens: Option<u32>,
    pub total_tokens: Option<u32>,
}

/// 一次流式 chat 的输出事件。adapter 逐帧产出，命令层把它桥接到事件总线。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// 增量文本 token。
    TextDelta { delta: String },
    /// 增量工具调用（参数可能分片到达，E4S2 负责聚合，M0 先定型）。
    ToolCallDelta { call: ToolCall },
    /// 流正常结束，携带结束原因与可选用量。
    Done {
        reason: FinishReason,
        usage: Option<TokenUsage>,
    },
}
