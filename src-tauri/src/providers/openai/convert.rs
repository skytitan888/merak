// SPDX-License-Identifier: MIT

//! 领域类型 ↔ OpenAI wire DTO 的纯函数转换，以及 SSE 分片到 [`StreamEvent`] 的映射。
//!
//! 本模块不做任何网络 IO，全部是确定性纯函数，单测可无 mock 完整覆盖。HTTP 薄层
//! （[`super::client`]）只负责收发字节，把解析委托到这里，保证线协议逻辑与传输解耦。

use crate::providers::error::{ProviderError, ProviderResult};
use crate::providers::types::{
    ChatMessage, ChatRequest, FinishReason, ModelInfo, Role, StreamEvent, TokenUsage, ToolCall,
    ToolSpec,
};

use super::wire::{
    ChatCompletionChunk, ChatCompletionRequest, ListModelsResponse, WireFunction, WireMessage,
    WireTool, WireToolCall,
};

/// 领域 [`Role`] → OpenAI 线值。
pub fn role_to_wire(role: Role) -> &'static str {
    match role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::Tool => "tool",
    }
}

/// 一条领域消息 → OpenAI wire 消息。空 tool_calls/无 tool_call_id 时省略对应字段。
pub fn message_to_wire(message: &ChatMessage) -> WireMessage {
    WireMessage {
        role: role_to_wire(message.role).to_string(),
        // OpenAI 对纯工具消息允许 content 为 null；领域侧统一用空串，这里空串也照发以简化。
        content: Some(message.content.clone()),
        tool_calls: if message.tool_calls.is_empty() {
            None
        } else {
            Some(message.tool_calls.iter().map(tool_call_to_wire).collect())
        },
        tool_call_id: message.tool_call_id.clone(),
    }
}

fn tool_call_to_wire(call: &ToolCall) -> WireToolCall {
    WireToolCall {
        index: None,
        id: call.id.clone(),
        kind: Some("function".to_string()),
        function: super::wire::WireToolCallFunction {
            name: call.name.clone(),
            arguments: call.arguments_json.clone(),
        },
    }
}

fn tool_spec_to_wire(spec: &ToolSpec) -> ProviderResult<WireTool> {
    // schema_json 必须是合法 JSON 对象；非法值在边界直接拒绝，不把坏 payload 发给服务端。
    let parameters: serde_json::Value = serde_json::from_str(&spec.schema_json).map_err(|e| {
        ProviderError::bad_request(format!("tool {} has invalid JSON schema: {e}", spec.name))
    })?;
    Ok(WireTool {
        kind: "function".to_string(),
        function: WireFunction {
            name: spec.name.clone(),
            description: spec.description.clone(),
            parameters,
        },
    })
}

/// 领域 [`ChatRequest`] → OpenAI 请求体（始终 stream=true）。
pub fn request_to_wire(request: &ChatRequest) -> ProviderResult<ChatCompletionRequest> {
    let tools = request
        .tools
        .iter()
        .map(tool_spec_to_wire)
        .collect::<ProviderResult<Vec<_>>>()?;
    Ok(ChatCompletionRequest {
        model: request.model.clone(),
        messages: request.messages.iter().map(message_to_wire).collect(),
        temperature: request.temperature,
        max_tokens: request.max_tokens,
        stream: true,
        tools,
    })
}

/// `GET /models` 响应 → 领域 [`ModelInfo`]（display_name 无来源，回落 None 由 UI 用 id）。
pub fn parse_models(response: &ListModelsResponse) -> Vec<ModelInfo> {
    response
        .data
        .iter()
        .map(|entry| ModelInfo {
            id: entry.id.clone(),
            display_name: None,
        })
        .collect()
}

/// OpenAI `finish_reason` 线值 → 领域枚举。
pub fn parse_finish_reason(value: &str) -> FinishReason {
    match value {
        "stop" => FinishReason::Stop,
        "length" => FinishReason::Length,
        "tool_calls" | "function_call" => FinishReason::ToolCalls,
        _ => FinishReason::Other,
    }
}

fn parse_usage(chunk: &ChatCompletionChunk) -> Option<TokenUsage> {
    chunk.usage.as_ref().map(|u| TokenUsage {
        prompt_tokens: u.prompt_tokens,
        completion_tokens: u.completion_tokens,
        total_tokens: u.total_tokens,
    })
}

/// 把一个已反序列化的流式 chunk 转成 0..n 个 [`StreamEvent`]。
///
/// 一个 chunk 可能同时携带文本增量、工具调用增量与 finish_reason，因此返回 Vec 而非单值。
/// 文本分片产出 [`StreamEvent::TextDelta`]；工具调用分片产出 [`StreamEvent::ToolCallDelta`]
/// （M0 不做跨片参数聚合，原样上抛由后续工具执行侧拼接）；末片的 finish_reason 产出
/// [`StreamEvent::Done`]，usage 一并带出。
pub fn chunk_to_events(chunk: &ChatCompletionChunk) -> Vec<StreamEvent> {
    let mut events = Vec::new();
    let mut finish_reason: Option<FinishReason> = None;

    for choice in &chunk.choices {
        if let Some(content) = &choice.delta.content {
            if !content.is_empty() {
                events.push(StreamEvent::TextDelta {
                    delta: content.clone(),
                });
            }
        }
        if let Some(tool_calls) = &choice.delta.tool_calls {
            for call in tool_calls {
                events.push(StreamEvent::ToolCallDelta {
                    call: ToolCall {
                        id: call.id.clone(),
                        name: call.function.name.clone(),
                        arguments_json: call.function.arguments.clone(),
                    },
                });
            }
        }
        if let Some(reason) = &choice.finish_reason {
            finish_reason = Some(parse_finish_reason(reason));
        }
    }

    if let Some(reason) = finish_reason {
        events.push(StreamEvent::Done {
            reason,
            usage: parse_usage(chunk),
        });
    }
    events
}

/// 解析一行 SSE `data:` 负载。
///
/// - `[DONE]` 哨兵返回 `Ok(None)`，表示流正常结束、无更多 chunk。
/// - 空串（理论上 SSE 解码已过滤）同样返回 `Ok(None)`。
/// - 合法 JSON 反序列化为 chunk 并包 `Some`。
/// - 坏 JSON 映射为 [`ProviderError::Unknown`]，附带原始负载前缀便于诊断。
pub fn parse_sse_data(data: &str) -> ProviderResult<Option<ChatCompletionChunk>> {
    let trimmed = data.trim();
    if trimmed.is_empty() || trimmed == "[DONE]" {
        return Ok(None);
    }
    serde_json::from_str::<ChatCompletionChunk>(trimmed)
        .map(Some)
        .map_err(|e| ProviderError::Unknown {
            message: format!(
                "failed to decode chat completion chunk ({e}): {}",
                trimmed.chars().take(200).collect::<String>()
            ),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::types::{ChatMessage, Role, ToolSpec};

    #[test]
    fn role_round_trip_wire_values() {
        assert_eq!(role_to_wire(Role::System), "system");
        assert_eq!(role_to_wire(Role::User), "user");
        assert_eq!(role_to_wire(Role::Assistant), "assistant");
        assert_eq!(role_to_wire(Role::Tool), "tool");
    }

    #[test]
    fn request_to_wire_sets_stream_and_omits_empty_tools() {
        let request = ChatRequest::new(
            "agnes-3.0-flash",
            vec![ChatMessage::text(Role::User, "hello")],
        );
        let wire = request_to_wire(&request).expect("wire");
        assert!(wire.stream);
        assert_eq!(wire.model, "agnes-3.0-flash");
        assert_eq!(wire.messages.len(), 1);
        assert_eq!(wire.messages[0].role, "user");
        assert!(wire.tools.is_empty());
        assert!(wire.temperature.is_none());
    }

    #[test]
    fn request_to_wire_rejects_invalid_tool_schema() {
        let mut request = ChatRequest::new("m", vec![ChatMessage::text(Role::User, "x")]);
        request.tools.push(ToolSpec {
            name: "bad".to_string(),
            description: None,
            schema_json: "{not-json".to_string(),
        });
        let err = request_to_wire(&request).expect_err("must reject bad schema");
        assert_eq!(err.code(), "provider.bad_request");
    }

    #[test]
    fn request_to_wire_includes_valid_tool() {
        let mut request = ChatRequest::new("m", vec![ChatMessage::text(Role::User, "x")]);
        request.tools.push(ToolSpec {
            name: "echo".to_string(),
            description: Some("echoes".to_string()),
            schema_json: r#"{"type":"object","properties":{}}"#.to_string(),
        });
        let wire = request_to_wire(&request).expect("wire");
        assert_eq!(wire.tools.len(), 1);
        assert_eq!(wire.tools[0].kind, "function");
        assert_eq!(wire.tools[0].function.name, "echo");
        assert_eq!(
            wire.tools[0].function.parameters["type"],
            serde_json::json!("object")
        );
    }

    #[test]
    fn parse_models_maps_entries_and_leaves_display_none() {
        let response: ListModelsResponse = serde_json::from_str(
            r#"{"object":"list","data":[{"id":"a"},{"id":"b","object":"model"}]}"#,
        )
        .unwrap();
        let models = parse_models(&response);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "a");
        assert!(models[0].display_name.is_none());
        assert_eq!(models[1].id, "b");
    }

    #[test]
    fn finish_reason_mapping_covers_known_and_unknown() {
        assert_eq!(parse_finish_reason("stop"), FinishReason::Stop);
        assert_eq!(parse_finish_reason("length"), FinishReason::Length);
        assert_eq!(parse_finish_reason("tool_calls"), FinishReason::ToolCalls);
        assert_eq!(
            parse_finish_reason("function_call"),
            FinishReason::ToolCalls
        );
        assert_eq!(parse_finish_reason("content_filter"), FinishReason::Other);
    }

    #[test]
    fn chunk_text_emits_delta_and_finish_emits_done_with_usage() {
        let chunk: ChatCompletionChunk = serde_json::from_str(
            r#"{
                "choices":[{"delta":{"content":"Hel"},"finish_reason":null}],
                "usage":null
            }"#,
        )
        .unwrap();
        let events = chunk_to_events(&chunk);
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0],
            StreamEvent::TextDelta { delta } if delta == "Hel"
        ));

        let last: ChatCompletionChunk = serde_json::from_str(
            r#"{
                "choices":[{"delta":{},"finish_reason":"stop"}],
                "usage":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}
            }"#,
        )
        .unwrap();
        let events = chunk_to_events(&last);
        assert_eq!(events.len(), 1);
        match &events[0] {
            StreamEvent::Done { reason, usage } => {
                assert_eq!(*reason, FinishReason::Stop);
                let usage = usage.expect("usage present");
                assert_eq!(usage.total_tokens, Some(13));
            }
            other => panic!("expected Done, got {other:?}"),
        }
    }

    #[test]
    fn chunk_tool_call_emits_tool_delta() {
        let chunk: ChatCompletionChunk = serde_json::from_str(
            r#"{
                "choices":[{"delta":{"tool_calls":[{"id":"call_1","type":"function",
                    "function":{"name":"echo","arguments":"{\"m\":"}}]},"finish_reason":null}]
            }"#,
        )
        .unwrap();
        let events = chunk_to_events(&chunk);
        assert_eq!(events.len(), 1);
        match &events[0] {
            StreamEvent::ToolCallDelta { call } => {
                assert_eq!(call.id, "call_1");
                assert_eq!(call.name, "echo");
                assert!(call.arguments_json.contains("m"));
            }
            other => panic!("expected ToolCallDelta, got {other:?}"),
        }
    }

    #[test]
    fn sse_done_sentinel_and_empty_return_none() {
        assert!(parse_sse_data("[DONE]").unwrap().is_none());
        assert!(parse_sse_data("   ").unwrap().is_none());
    }

    #[test]
    fn sse_bad_json_is_unknown_error_with_payload_excerpt() {
        let err = parse_sse_data("{broken").expect_err("bad json");
        assert_eq!(err.code(), "provider.unknown");
        assert!(err.to_string().contains("{broken"));
    }

    #[test]
    fn sse_valid_chunk_parses() {
        let parsed = parse_sse_data(r#"{"choices":[{"delta":{"content":"hi"}}]}"#)
            .unwrap()
            .expect("some chunk");
        assert_eq!(parsed.choices.len(), 1);
    }
}
