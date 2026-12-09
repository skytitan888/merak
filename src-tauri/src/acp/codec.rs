// SPDX-License-Identifier: MIT

//! ACP 换行成帧与 JSON-RPC 信封分类（M2S2，平台无关纯函数）。
//!
//! ACP over stdio 的线格式：每条 JSON-RPC 2.0 消息占一行，以 `\n` 分隔
//! （见 https://agentclientprotocol.com/protocol/v1/transport）。本模块只做
//! “一行字节 ↔ 一个分类后的信封”，不接触子进程，因此三平台都能纯逻辑单测。
//!
//! 设计取舍：信封层（jsonrpc/id/method/params/result/error）用 `serde_json::Value`
//! 宽松解析，方法**负载**才在状态机里按 SDK 的 `v1::schema` 强类型反序列化。
//! 原因：SDK 的 `SessionUpdate` 等枚举带大量 `non_exhaustive`/未来变体，若在信封层
//! 就强类型解码，对端新增通知会让整条连接失败；Value 分类保证未知方法可被忽略而不断连。

use serde_json::Value;

use super::error::{AcpRuntimeError, AcpRuntimeResult};

/// 一行 JSON-RPC 消息分类后的结果。
///
/// 仅承载信封判别与原始 `Value`，负载的强类型解析留给状态机按需进行。
///
/// 三分流依据 JSON-RPC 2.0 的结构不变量：**请求对象必带 `method`，响应对象只带
/// `result`/`error` 而绝无 `method`**。Merak 作为 client 既会收到对自己请求的响应，
/// 也会收到 agent 反向发来的带 id 请求（M2S4 的 `session/request_permission`），
/// 因此「有 id」不足以区分二者，必须再看是否携带 `method`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireMessage {
    /// 对 Merak 已发请求的响应：带 id、不带 method。`id` 已归一为在途表字符串键。
    Response { id: String, raw: Value },
    /// agent → client 的反向请求：同时带 id 与 method（如权限请求）。`id` 保留原始
    /// JSON 值（数字或字符串），以便在响应信封里原样回显；`id_key` 是其字符串形态。
    IncomingRequest {
        id: Value,
        id_key: String,
        method: String,
        raw: Value,
    },
    /// 无 id 的通知（含 method）。
    Notification { method: String, raw: Value },
}

/// 把一行已 trim 的 JSON 文本解析并分类为 JSON-RPC 信封。
///
/// # 错误
/// - 空行/非对象：[`AcpRuntimeError::Protocol`]。
/// - 响应缺合法 id、通知缺 method：[`AcpRuntimeError::Protocol`]。
pub fn classify_line(agent_id: &str, line: &str) -> AcpRuntimeResult<WireMessage> {
    let value: Value = serde_json::from_str(line).map_err(|e| AcpRuntimeError::Protocol {
        agent_id: agent_id.to_string(),
        detail: format!("line is not valid JSON: {e}"),
    })?;

    let object = value.as_object().ok_or_else(|| AcpRuntimeError::Protocol {
        agent_id: agent_id.to_string(),
        detail: "JSON-RPC message must be a JSON object".to_string(),
    })?;

    // 三分流（JSON-RPC 2.0 结构不变量：请求必带 method，响应只带 result/error）：
    // - 有 id 且有 method：agent 反向发来的请求（M2S4 起含 session/request_permission）；
    // - 有 id 无 method：对 Merak 已发请求的响应；
    // - 无 id 有 method：通知。三者之外（无 id 无 method）是协议错误。
    match object.get("id") {
        Some(id) => {
            let id_key = request_id_to_key(id)?;
            match object.get("method").and_then(Value::as_str) {
                Some(method) => Ok(WireMessage::IncomingRequest {
                    id: id.clone(),
                    id_key,
                    method: method.to_string(),
                    raw: value,
                }),
                None => Ok(WireMessage::Response {
                    id: id_key,
                    raw: value,
                }),
            }
        }
        None => {
            if let Some(method) = object.get("method").and_then(Value::as_str) {
                Ok(WireMessage::Notification {
                    method: method.to_string(),
                    raw: value,
                })
            } else {
                Err(AcpRuntimeError::Protocol {
                    agent_id: agent_id.to_string(),
                    detail: "message has neither a request id nor a method".to_string(),
                })
            }
        }
    }
}

/// 把 JSON-RPC 请求 id（数字或字符串）归一为在途请求表的字符串键。
///
/// `null` id 对 client 发出的请求无意义，判为协议错误。
fn request_id_to_key(id: &Value) -> AcpRuntimeResult<String> {
    match id {
        Value::Number(n) => Ok(n.to_string()),
        Value::String(s) => Ok(s.clone()),
        Value::Null => Err(AcpRuntimeError::Protocol {
            agent_id: String::new(),
            detail: "null request id is not valid for a client-initiated request".to_string(),
        }),
        other => Err(AcpRuntimeError::Protocol {
            agent_id: String::new(),
            detail: format!("unsupported request id type: {other}"),
        }),
    }
}

/// 构造一个带数字 id 的 JSON-RPC 请求对象（尚未加尾换行）。
///
/// `params` 由调用方用 SDK 类型序列化后传入；无参数时传 `Value::Null`，本函数省略 params 键。
#[must_use]
pub fn build_request(id: i64, method: &str, params: Value) -> Value {
    let mut object = serde_json::Map::new();
    object.insert("jsonrpc".to_string(), Value::String("2.0".to_string()));
    object.insert("id".to_string(), Value::from(id));
    object.insert("method".to_string(), Value::String(method.to_string()));
    if !params.is_null() {
        object.insert("params".to_string(), params);
    }
    Value::Object(object)
}

/// 构造对 agent 反向请求的 JSON-RPC **响应**对象（尚未加尾换行）。
///
/// 与 [`build_request`] 相对：响应只带 `id` + `result`，绝无 `method`（这也是
/// [`classify_line`] 区分请求与响应的结构依据）。`id` 原样回显对端发来的值（数字或字符串），
/// `result` 由调用方按对应方法的 SDK 响应类型序列化后传入。
#[must_use]
pub fn build_response(id: &Value, result: Value) -> Value {
    let mut object = serde_json::Map::new();
    object.insert("jsonrpc".to_string(), Value::String("2.0".to_string()));
    object.insert("id".to_string(), id.clone());
    object.insert("result".to_string(), result);
    Value::Object(object)
}

/// 把信封对象编码为“单行 + `\n`”的传输字节。
///
/// # 错误
/// 序列化失败（理论上不会，Value 总是可序列化）时返回 [`AcpRuntimeError::Protocol`]。
pub fn encode_line(agent_id: &str, message: &Value) -> AcpRuntimeResult<String> {
    let mut line = serde_json::to_string(message).map_err(|e| AcpRuntimeError::Protocol {
        agent_id: agent_id.to_string(),
        detail: format!("failed to encode JSON-RPC message: {e}"),
    })?;
    line.push('\n');
    Ok(line)
}

/// 从响应信封取 `result` 负载；若携带 `error` 则转为 [`AcpRuntimeError::RpcError`]。
pub fn extract_result(agent_id: &str, method: &str, raw: &Value) -> AcpRuntimeResult<Value> {
    let object = raw.as_object().ok_or_else(|| AcpRuntimeError::Protocol {
        agent_id: agent_id.to_string(),
        detail: "response is not a JSON object".to_string(),
    })?;
    if let Some(error) = object.get("error") {
        let detail = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown JSON-RPC error")
            .to_string();
        return Err(AcpRuntimeError::RpcError {
            agent_id: agent_id.to_string(),
            method: method.to_string(),
            detail,
        });
    }
    Ok(object.get("result").cloned().unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn classifies_response_by_numeric_and_string_id() {
        let numeric = r#"{"jsonrpc":"2.0","id":7,"result":{"ok":true}}"#;
        let WireMessage::Response { id, raw } = classify_line("a", numeric).unwrap() else {
            panic!("expected response");
        };
        assert_eq!(id, "7");
        assert_eq!(raw["result"]["ok"], json!(true));

        let string_id = r#"{"jsonrpc":"2.0","id":"req-1","result":null}"#;
        let WireMessage::Response { id, .. } = classify_line("a", string_id).unwrap() else {
            panic!("expected response");
        };
        assert_eq!(id, "req-1");
    }

    #[test]
    fn classifies_session_update_notification() {
        let line = r#"{"jsonrpc":"2.0","method":"sessionUpdate","params":{"sessionId":"s1"}}"#;
        let WireMessage::Notification { method, raw } = classify_line("a", line).unwrap() else {
            panic!("expected notification");
        };
        assert_eq!(method, "sessionUpdate");
        assert_eq!(raw["params"]["sessionId"], json!("s1"));
    }

    #[test]
    fn classifies_agent_reverse_request_with_id_and_method() {
        // agent 反向发来的权限请求：同时带 id 与 method，必须与 Merak 自己的响应分流。
        let line = r#"{"jsonrpc":"2.0","id":42,"method":"session/request_permission","params":{}}"#;
        match classify_line("a", line).unwrap() {
            WireMessage::IncomingRequest {
                id,
                id_key,
                method,
                raw,
            } => {
                assert_eq!(id, json!(42));
                assert_eq!(id_key, "42");
                assert_eq!(method, "session/request_permission");
                assert!(raw.get("method").is_some());
            }
            other => panic!("expected incoming request, got {other:?}"),
        }
    }

    #[test]
    fn response_with_id_but_no_method_is_not_an_incoming_request() {
        // 对 Merak 请求的响应：有 id 但绝无 method，仍归 Response 而非 IncomingRequest。
        let line = r#"{"jsonrpc":"2.0","id":7,"result":{"ok":true}}"#;
        match classify_line("a", line).unwrap() {
            WireMessage::Response { id, .. } => assert_eq!(id, "7"),
            other => panic!("expected response, got {other:?}"),
        }
    }

    #[test]
    fn incoming_request_preserves_string_id_and_builds_matching_response() {
        let line = r#"{"jsonrpc":"2.0","id":"perm-9","method":"session/request_permission"}"#;
        let WireMessage::IncomingRequest { id, .. } = classify_line("a", line).unwrap() else {
            panic!("expected incoming request");
        };
        let response = build_response(&id, json!({ "outcome": "cancelled" }));
        // 响应原样回显字符串 id、带 result、无 method。
        assert_eq!(response["id"], json!("perm-9"));
        assert_eq!(response["result"]["outcome"], json!("cancelled"));
        assert!(response.get("method").is_none());
        let encoded = encode_line("a", &response).unwrap();
        let parsed: Value =
            serde_json::from_str(encoded.trim_end_matches('\n')).expect("single-line json");
        assert_eq!(parsed["jsonrpc"], json!("2.0"));
    }

    #[test]
    fn rejects_invalid_json_and_bare_value() {
        assert!(matches!(
            classify_line("a", "not-json"),
            Err(AcpRuntimeError::Protocol { .. })
        ));
        assert!(matches!(
            classify_line("a", "[1,2,3]"),
            Err(AcpRuntimeError::Protocol { .. })
        ));
        assert!(matches!(
            classify_line("a", r#"{"jsonrpc":"2.0"}"#),
            Err(AcpRuntimeError::Protocol { .. })
        ));
        assert!(matches!(
            classify_line("a", r#"{"jsonrpc":"2.0","id":null}"#),
            Err(AcpRuntimeError::Protocol { .. })
        ));
    }

    #[test]
    fn request_omits_params_when_null_and_encodes_single_line() {
        let request = build_request(1, "session/list", Value::Null);
        let line = encode_line("a", &request).unwrap();
        // 恰好一个尾换行，载荷本身不含换行；无 params 时省略该键。
        assert!(line.ends_with('\n'));
        assert_eq!(line.matches('\n').count(), 1);
        assert!(!line.contains("params"));
        let parsed: Value = serde_json::from_str(line.trim_end_matches('\n')).unwrap();
        assert_eq!(parsed["jsonrpc"], json!("2.0"));
        assert_eq!(parsed["id"], json!(1));
        assert_eq!(parsed["method"], json!("session/list"));
    }

    #[test]
    fn request_keeps_params_object_when_present() {
        let params = json!({ "cwd": "/tmp" });
        let request = build_request(2, "session/new", params);
        let line = encode_line("a", &request).unwrap();
        let parsed: Value = serde_json::from_str(line.trim_end_matches('\n')).unwrap();
        assert_eq!(parsed["params"]["cwd"], json!("/tmp"));
    }

    #[test]
    fn extract_result_unwraps_ok_and_maps_rpc_error() {
        let ok = json!({"id":1,"result":{"protocolVersion":1}});
        assert_eq!(
            extract_result("a", "initialize", &ok).unwrap()["protocolVersion"],
            json!(1)
        );

        let missing_result = json!({"id":1});
        assert_eq!(
            extract_result("a", "initialize", &missing_result).unwrap(),
            Value::Null
        );

        let err = json!({"id":1,"error":{"code":-32603,"message":"boom"}});
        let mapped = extract_result("a", "initialize", &err).unwrap_err();
        assert_eq!(mapped.code(), "acp.rpc_error");
        assert!(mapped.to_string().contains("boom"));
    }
}
