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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireMessage {
    /// 带 id 的请求/响应信封，保留原始对象供进一步取字段。
    Response { id: String, raw: Value },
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

    // 通知：有 method 且无 id。请求响应：有 id。ACP 中 Merak 是 client，
    // 对端 agent 不会向我们发带 id 的请求（权限请求等是通知/反向方法，M2 后续 Story 处理）。
    if let Some(id) = object.get("id") {
        let id_text = request_id_to_key(id)?;
        Ok(WireMessage::Response {
            id: id_text,
            raw: value,
        })
    } else if let Some(method) = object.get("method").and_then(Value::as_str) {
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
