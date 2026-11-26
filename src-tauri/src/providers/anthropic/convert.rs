// SPDX-License-Identifier: MIT

//! 领域类型 ↔ Anthropic wire DTO 的纯函数转换，以及有状态的流式事件解析器。
//!
//! 与 OpenAI adapter 一样，本模块不做任何网络 IO。差异点：
//! - system 消息被抽离到请求体顶层 [`MessagesRequest::system`]，不进 messages 数组。
//! - 工具结果（[`Role::Tool`]）M0 降级为带 tool_use_id 标注的 user 文本消息，
//!   避免引入 Anthropic 的结构化 tool_result block（领域侧只有字符串 content）。
//! - 流式事件是有类型标签的 SSE（非 OpenAI 的裸 JSON chunk），且 tool_use 参数跨
//!   `input_json_delta` 分片到达，需要 [`StreamParser`] 持有当前 block 的聚合状态。

use crate::providers::error::{ProviderError, ProviderResult};
use crate::providers::types::{
    ChatRequest, FinishReason, ModelInfo, Role, StreamEvent, TokenUsage, ToolSpec,
};

use super::wire::{
    ContentBlockStart, ListModelsResponse, MessagesRequest, StreamMessage, WireMessage, WireTool,
};

/// 领域侧未提供 max_tokens 时的保守默认（Anthropic 必填）。
pub const DEFAULT_MAX_TOKENS: u32 = 4096;

/// `GET /models` 响应 → 领域 [`ModelInfo`]；Anthropic 原生带 display_name，直接透传。
pub fn parse_models(response: &ListModelsResponse) -> Vec<ModelInfo> {
    response
        .data
        .iter()
        .map(|entry| ModelInfo {
            id: entry.id.clone(),
            display_name: entry.display_name.clone(),
        })
        .collect()
}

/// 领域 [`ChatRequest`] → Anthropic Messages 请求体（始终 stream=true）。
///
/// - 所有 [`Role::System`] 消息的 content 用空行拼接为顶层 system。
/// - [`Role::Tool`] 消息降级为 user 文本，前缀标注其 tool_call_id 便于模型关联。
/// - assistant 消息在 M0 只保留文本 content（tool_calls 的回填不在本 Story 范围）。
pub fn request_to_wire(request: &ChatRequest) -> ProviderResult<MessagesRequest> {
    let system_parts: Vec<&str> = request
        .messages
        .iter()
        .filter(|m| m.role == Role::System)
        .map(|m| m.content.as_str())
        .filter(|s| !s.trim().is_empty())
        .collect();
    let system = if system_parts.is_empty() {
        None
    } else {
        Some(system_parts.join("\n\n"))
    };

    let mut messages: Vec<WireMessage> = Vec::new();
    for message in &request.messages {
        match message.role {
            Role::System => continue,
            Role::User | Role::Assistant => {
                messages.push(WireMessage {
                    role: if message.role == Role::User {
                        "user"
                    } else {
                        "assistant"
                    }
                    .to_string(),
                    content: message.content.clone(),
                });
            }
            Role::Tool => {
                // 领域侧无结构化 tool_result block，降级为 user 文本并保留关联 id。
                let id = message.tool_call_id.as_deref().unwrap_or("unknown");
                messages.push(WireMessage {
                    role: "user".to_string(),
                    content: format!("[tool result for {id}]\n{}", message.content),
                });
            }
        }
    }

    let tools = request
        .tools
        .iter()
        .map(tool_spec_to_wire)
        .collect::<ProviderResult<Vec<_>>>()?;

    Ok(MessagesRequest {
        model: request.model.clone(),
        max_tokens: request.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS),
        system,
        messages,
        temperature: request.temperature,
        stream: true,
        tools,
    })
}

fn tool_spec_to_wire(spec: &ToolSpec) -> ProviderResult<WireTool> {
    // input_schema 必须是合法 JSON；非法值在边界直接拒绝，不把坏 payload 发给服务端。
    let input_schema: serde_json::Value = serde_json::from_str(&spec.schema_json).map_err(|e| {
        ProviderError::bad_request(format!("tool {} has invalid JSON schema: {e}", spec.name))
    })?;
    Ok(WireTool {
        name: spec.name.clone(),
        description: spec.description.clone(),
        input_schema,
    })
}

/// Anthropic `stop_reason` 线值 → 领域 [`FinishReason`]。
pub fn parse_stop_reason(value: &str) -> FinishReason {
    match value {
        "end_turn" | "stop_sequence" => FinishReason::Stop,
        "max_tokens" => FinishReason::Length,
        "tool_use" => FinishReason::ToolCalls,
        _ => FinishReason::Other,
    }
}

/// 解析一行 SSE `data:` 负载为带标签的 [`StreamMessage`]。
///
/// Anthropic 不使用 OpenAI 的 `[DONE]` 哨兵（结束是显式 message_stop 事件），
/// 但为容错，空串与 `[DONE]` 一律返回 `Ok(None)` 跳过。坏 JSON 映射为
/// [`ProviderError::Unknown`] 并附原始负载前缀。
pub fn parse_sse_data(data: &str) -> ProviderResult<Option<StreamMessage>> {
    let trimmed = data.trim();
    if trimmed.is_empty() || trimmed == "[DONE]" {
        return Ok(None);
    }
    serde_json::from_str::<StreamMessage>(trimmed)
        .map(Some)
        .map_err(|e| ProviderError::Unknown {
            message: format!(
                "failed to decode anthropic stream event ({e}): {}",
                trimmed.chars().take(200).collect::<String>()
            ),
        })
}

/// 单个 tool_use block 的聚合状态：参数 JSON 分片到达，block 结束时才能产出完整调用。
#[derive(Debug, Clone, Default)]
struct ToolUseState {
    id: String,
    name: String,
    partial_json: String,
}

/// 有状态的 Anthropic 流解析器。
///
/// 逐事件喂入 [`StreamMessage`]，产出 0..n 个领域 [`StreamEvent`]。文本增量在
/// text_delta 到达时立即上抛；tool_use 的参数分片先累积，等 content_block_stop
/// 再合成一个 [`StreamEvent::ToolCallDelta`]；message_delta 给 stop_reason/output 用量，
/// 与 message_start 的 input 用量合并后在 [`StreamEvent::Done`] 里带出。
#[derive(Debug, Clone, Default)]
pub struct StreamParser {
    input_tokens: Option<u32>,
    output_tokens: Option<u32>,
    /// index → 当前/最近一个 tool_use block 的聚合状态。
    current_tool: Option<ToolUseState>,
}

impl StreamParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// 处理一个已反序列化的流事件，返回该事件产生的领域事件（可能为空）。
    pub fn handle(&mut self, message: &StreamMessage) -> Vec<StreamEvent> {
        match message {
            StreamMessage::MessageStart { message: body } => {
                self.input_tokens = body.usage.as_ref().and_then(|u| u.input_tokens);
                Vec::new()
            }
            StreamMessage::ContentBlockStart { content_block, .. } => {
                self.on_block_start(content_block)
            }
            StreamMessage::ContentBlockDelta { delta, .. } => self.on_block_delta(delta),
            StreamMessage::ContentBlockStop { .. } => self.on_block_stop(),
            StreamMessage::MessageDelta { delta, usage } => {
                if let Some(usage) = usage {
                    self.output_tokens = usage.output_tokens;
                }
                match &delta.stop_reason {
                    Some(reason) => vec![StreamEvent::Done {
                        reason: parse_stop_reason(reason),
                        usage: Some(self.current_usage()),
                    }],
                    None => Vec::new(),
                }
            }
            StreamMessage::MessageStop | StreamMessage::Ping | StreamMessage::Unknown => Vec::new(),
        }
    }

    fn on_block_start(&mut self, block: &ContentBlockStart) -> Vec<StreamEvent> {
        if block.kind == "tool_use" {
            self.current_tool = Some(ToolUseState {
                id: block.id.clone().unwrap_or_default(),
                name: block.name.clone().unwrap_or_default(),
                partial_json: String::new(),
            });
        }
        // text block 可能在 start 时就带初始文本。
        if block.kind == "text" {
            if let Some(text) = &block.text {
                if !text.is_empty() {
                    return vec![StreamEvent::TextDelta {
                        delta: text.clone(),
                    }];
                }
            }
        }
        Vec::new()
    }

    fn on_block_delta(&mut self, delta: &super::wire::ContentDelta) -> Vec<StreamEvent> {
        match delta.kind.as_str() {
            "text_delta" => {
                if let Some(text) = &delta.text {
                    if !text.is_empty() {
                        return vec![StreamEvent::TextDelta {
                            delta: text.clone(),
                        }];
                    }
                }
                Vec::new()
            }
            "input_json_delta" => {
                if let Some(partial) = &delta.partial_json {
                    if let Some(state) = self.current_tool.as_mut() {
                        state.partial_json.push_str(partial);
                    }
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn on_block_stop(&mut self) -> Vec<StreamEvent> {
        // tool_use block 结束：把累积的参数分片合成一个完整 ToolCall 上抛。
        if let Some(state) = self.current_tool.take() {
            let arguments_json = if state.partial_json.trim().is_empty() {
                "{}".to_string()
            } else {
                state.partial_json
            };
            return vec![StreamEvent::ToolCallDelta {
                call: crate::providers::types::ToolCall {
                    id: state.id,
                    name: state.name,
                    arguments_json,
                },
            }];
        }
        Vec::new()
    }

    fn current_usage(&self) -> TokenUsage {
        let prompt_tokens = self.input_tokens;
        let completion_tokens = self.output_tokens;
        let total_tokens = match (prompt_tokens, completion_tokens) {
            (Some(p), Some(c)) => Some(p + c),
            _ => None,
        };
        TokenUsage {
            prompt_tokens,
            completion_tokens,
            total_tokens,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::types::{ChatMessage, Role};

    #[test]
    fn system_message_hoisted_to_top_level_and_tool_downgraded_to_user() {
        let request = ChatRequest::new(
            "claude-3-5-sonnet-latest",
            vec![
                ChatMessage::text(Role::System, "be terse"),
                ChatMessage::text(Role::User, "hi"),
                ChatMessage {
                    role: Role::Tool,
                    content: "42".to_string(),
                    tool_calls: vec![],
                    tool_call_id: Some("toolu_1".to_string()),
                },
            ],
        );
        let wire = request_to_wire(&request).expect("wire");
        assert_eq!(wire.system.as_deref(), Some("be terse"));
        assert!(wire.stream);
        // Anthropic 必填 max_tokens：缺省回落默认值。
        assert_eq!(wire.max_tokens, DEFAULT_MAX_TOKENS);
        assert_eq!(wire.messages.len(), 2);
        assert_eq!(wire.messages[0].role, "user");
        assert_eq!(wire.messages[0].content, "hi");
        assert_eq!(wire.messages[1].role, "user");
        assert!(wire.messages[1].content.contains("toolu_1"));
        assert!(wire.messages[1].content.contains("42"));
    }

    #[test]
    fn request_rejects_invalid_tool_schema() {
        let mut request = ChatRequest::new("m", vec![ChatMessage::text(Role::User, "x")]);
        request.tools.push(ToolSpec {
            name: "bad".to_string(),
            description: None,
            schema_json: "{not-json".to_string(),
        });
        let err = request_to_wire(&request).expect_err("must reject");
        assert_eq!(err.code(), "provider.bad_request");
    }

    #[test]
    fn request_maps_tool_spec_to_input_schema() {
        let mut request = ChatRequest::new("m", vec![ChatMessage::text(Role::User, "x")]);
        request.tools.push(ToolSpec {
            name: "echo".to_string(),
            description: Some("echoes".to_string()),
            schema_json: r#"{"type":"object","properties":{}}"#.to_string(),
        });
        let wire = request_to_wire(&request).expect("wire");
        assert_eq!(wire.tools.len(), 1);
        assert_eq!(wire.tools[0].name, "echo");
        assert_eq!(
            wire.tools[0].input_schema["type"],
            serde_json::json!("object")
        );
    }

    #[test]
    fn parse_models_keeps_display_name() {
        let response: ListModelsResponse = serde_json::from_str(
            r#"{"data":[{"id":"claude-1","display_name":"Claude One"},{"id":"claude-2"}]}"#,
        )
        .unwrap();
        let models = parse_models(&response);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "claude-1");
        assert_eq!(models[0].display_name.as_deref(), Some("Claude One"));
        assert!(models[1].display_name.is_none());
    }

    #[test]
    fn stop_reason_mapping() {
        assert_eq!(parse_stop_reason("end_turn"), FinishReason::Stop);
        assert_eq!(parse_stop_reason("stop_sequence"), FinishReason::Stop);
        assert_eq!(parse_stop_reason("max_tokens"), FinishReason::Length);
        assert_eq!(parse_stop_reason("tool_use"), FinishReason::ToolCalls);
        assert_eq!(parse_stop_reason("weird"), FinishReason::Other);
    }

    #[test]
    fn parser_text_stream_emits_deltas_and_done_with_usage() {
        let mut parser = StreamParser::new();
        let start: StreamMessage = serde_json::from_str(
            r#"{"type":"message_start","message":{"usage":{"input_tokens":11}}}"#,
        )
        .unwrap();
        assert!(parser.handle(&start).is_empty());

        let text_delta: StreamMessage = serde_json::from_str(
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}"#,
        )
        .unwrap();
        let events = parser.handle(&text_delta);
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], StreamEvent::TextDelta { delta } if delta == "Hel"));

        let message_delta: StreamMessage = serde_json::from_str(
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":7}}"#,
        )
        .unwrap();
        let events = parser.handle(&message_delta);
        match &events[0] {
            StreamEvent::Done { reason, usage } => {
                assert_eq!(*reason, FinishReason::Stop);
                let usage = usage.expect("usage");
                assert_eq!(usage.prompt_tokens, Some(11));
                assert_eq!(usage.completion_tokens, Some(7));
                assert_eq!(usage.total_tokens, Some(18));
            }
            other => panic!("expected Done, got {other:?}"),
        }

        let stop: StreamMessage = serde_json::from_str(r#"{"type":"message_stop"}"#).unwrap();
        assert!(parser.handle(&stop).is_empty());
    }

    #[test]
    fn parser_aggregates_tool_use_partials_until_block_stop() {
        let mut parser = StreamParser::new();
        let block_start: StreamMessage = serde_json::from_str(
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_9","name":"echo"}}"#,
        )
        .unwrap();
        assert!(parser.handle(&block_start).is_empty());

        let part1: StreamMessage = serde_json::from_str(
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"m\":"}}"#,
        )
        .unwrap();
        let part2: StreamMessage = serde_json::from_str(
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":" 42}"}}"#,
        )
        .unwrap();
        assert!(parser.handle(&part1).is_empty());
        assert!(parser.handle(&part2).is_empty());

        let block_stop: StreamMessage =
            serde_json::from_str(r#"{"type":"content_block_stop","index":1}"#).unwrap();
        let events = parser.handle(&block_stop);
        assert_eq!(events.len(), 1);
        match &events[0] {
            StreamEvent::ToolCallDelta { call } => {
                assert_eq!(call.id, "toolu_9");
                assert_eq!(call.name, "echo");
                assert_eq!(call.arguments_json, r#"{"m": 42}"#);
            }
            other => panic!("expected ToolCallDelta, got {other:?}"),
        }
    }

    #[test]
    fn parser_ignores_ping_and_unknown_events() {
        let mut parser = StreamParser::new();
        let ping: StreamMessage = serde_json::from_str(r#"{"type":"ping"}"#).unwrap();
        assert!(parser.handle(&ping).is_empty());
        let unknown: StreamMessage =
            serde_json::from_str(r#"{"type":"some_future_event","foo":1}"#).unwrap();
        assert!(parser.handle(&unknown).is_empty());
    }

    #[test]
    fn sse_empty_and_done_are_none_bad_json_is_error() {
        assert!(parse_sse_data("").unwrap().is_none());
        assert!(parse_sse_data("[DONE]").unwrap().is_none());
        let err = parse_sse_data("{broken").expect_err("bad json");
        assert_eq!(err.code(), "provider.unknown");
    }
}
