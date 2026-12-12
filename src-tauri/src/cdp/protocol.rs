// SPDX-License-Identifier: MIT

//! CDP 线协议类型与成帧纯函数（M2S14，平台无关）。
//!
//! CDP 经 WebSocket 承载 JSON 文本帧（一帧一条 JSON，无换行分隔；与 stdio 的 ACP 行成帧不同）。
//! 三类信封：
//! - 命令（client→browser）：`{id, method, params?}`，id 为单调递增整数；
//! - 响应（browser→client）：`{id, result?}` 或 `{id, error:{code,message}}`，按 id 关联在途命令；
//! - 事件（browser→client）：`{method, params?}`，无 id，按 method 分发。
//!
//! 本文件只做 serde 数据建模与信封分类/构造，不碰 WebSocket/TCP，便于用录制样本离线单测。
//! 字段对齐 Chromium DevTools Protocol 的稳定面（/json/version、/json/list 与命令信封）。

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::error::{CdpError, CdpResult};

/// `/json/version` 发现响应（浏览器级元数据与浏览器级 WebSocket 地址）。
///
/// 仅建模 Merak 实际消费的字段；Chromium 可能追加字段，用 `deny_unknown_fields=false`（默认）前向兼容。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserVersion {
    /// 如 `Chrome/158.0.0.0` 或 `Edg/158.0.4370.61`。
    /// 真实 `/json/version` 线字段为大写 `Browser`（ADR-0065 实测）。
    #[serde(rename = "Browser")]
    pub browser: String,
    /// CDP 协议版本，实测为 `"1.3"`（字符串，非数字）；线字段 `Protocol-Version`。
    #[serde(rename = "Protocol-Version")]
    pub protocol_version: String,
    /// 用户代理字符串；线字段 `User-Agent`。
    #[serde(rename = "User-Agent", default)]
    pub user_agent: String,
    /// 浏览器级 WebSocket 调试地址（Target domain 会话）。
    #[serde(rename = "webSocketDebuggerUrl")]
    pub web_socket_debugger_url: String,
}

/// `/json/list` 中的一个 target（标签页/worker/扩展等）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetInfo {
    /// target 稳定 id（导航/重渲染期间标签页 id 不变，区别于易失的 DOM nodeId）。
    pub id: String,
    /// target 类型；Merak 只自动化 `"page"`。
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    /// 页面级 WebSocket 调试地址；非 page target 可能缺省。
    #[serde(rename = "webSocketDebuggerUrl", default)]
    pub web_socket_debugger_url: Option<String>,
}

impl TargetInfo {
    /// 是否为可自动化的页面标签页。
    #[must_use]
    pub fn is_page(&self) -> bool {
        self.kind == "page"
    }
}

/// 一条外发 CDP 命令（client→browser）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CdpCommand {
    pub id: u64,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

/// 入站帧分类结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IncomingMessage {
    /// 对某条命令的响应（携带原始 JSON 供上层强类型解析 result/error）。
    Response { id: u64, raw: Value },
    /// 浏览器主动推送的事件（无 id）。
    Event { method: String, params: Value },
}

/// 构造一条命令信封（params 缺省省略字段）。
#[must_use]
pub fn build_command(id: u64, method: &str, params: Option<Value>) -> CdpCommand {
    CdpCommand {
        id,
        method: method.to_string(),
        params,
    }
}

/// 序列化为 WebSocket 文本帧载荷（紧凑 JSON，无尾换行）。
///
/// # 错误
/// 命令结构理论上总可序列化；失败映射为 [`CdpError::Protocol`]（端口 0 表示尚未绑定端口，
/// 仅在纯函数构造期出现）。
pub fn encode_frame(command: &CdpCommand) -> CdpResult<String> {
    serde_json::to_string(command).map_err(|e| CdpError::Protocol {
        port: 0,
        detail: format!("failed to encode CDP command {}: {e}", command.method),
    })
}

/// 解析并分类一条入站文本帧。
///
/// - 有整数 `id` → 响应（无论 result/error，错误细分由上层命令关联处理）；
/// - 无 id 但有字符串 `method` → 事件；
/// - 两者皆非或 JSON 非法 → [`CdpError::Protocol`] 失败关闭，不静默丢帧。
pub fn classify_frame(port: u16, frame: &str) -> CdpResult<IncomingMessage> {
    let value: Value = serde_json::from_str(frame).map_err(|e| CdpError::Protocol {
        port,
        detail: format!("frame is not valid JSON: {e}"),
    })?;
    let object = value.as_object().ok_or_else(|| CdpError::Protocol {
        port,
        detail: "CDP frame root must be a JSON object".to_string(),
    })?;

    if let Some(id_value) = object.get("id") {
        let id = id_value.as_u64().ok_or_else(|| CdpError::Protocol {
            port,
            detail: "CDP response id must be an unsigned integer".to_string(),
        })?;
        return Ok(IncomingMessage::Response { id, raw: value });
    }

    if let Some(method_value) = object.get("method") {
        let method = method_value
            .as_str()
            .ok_or_else(|| CdpError::Protocol {
                port,
                detail: "CDP event method must be a string".to_string(),
            })?
            .to_string();
        let params = object.get("params").cloned().unwrap_or(Value::Null);
        return Ok(IncomingMessage::Event { method, params });
    }

    Err(CdpError::Protocol {
        port,
        detail: "CDP frame has neither an id (response) nor a method (event)".to_string(),
    })
}

/// 从响应信封取出 `result`，或把 CDP `error` 对象映射为 [`CdpError::RpcError`]。
///
/// `method` 用于错误上下文与稳定码关联；调用前该 id 已确认在在途表中。
pub fn extract_result(port: u16, method: &str, raw: &Value) -> CdpResult<Value> {
    if let Some(error) = raw.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown CDP error")
            .to_string();
        return Err(CdpError::RpcError {
            port,
            method: method.to_string(),
            detail: message,
        });
    }
    Ok(raw.get("result").cloned().unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn build_and_encode_command_omits_absent_params() {
        let cmd = build_command(7, "Target.setAutoAttach", None);
        let frame = encode_frame(&cmd).unwrap();
        let value: Value = serde_json::from_str(&frame).unwrap();
        assert_eq!(value["id"], json!(7));
        assert_eq!(value["method"], json!("Target.setAutoAttach"));
        assert!(
            value.get("params").is_none(),
            "absent params must be omitted"
        );
        assert!(
            !frame.contains('\n'),
            "WS frame is a single compact JSON document"
        );
    }

    #[test]
    fn encode_keeps_params_when_present() {
        let cmd = build_command(
            3,
            "Page.navigate",
            Some(json!({"url": "https://example.test"})),
        );
        let value: Value = serde_json::from_str(&encode_frame(&cmd).unwrap()).unwrap();
        assert_eq!(value["params"]["url"], json!("https://example.test"));
    }

    #[test]
    fn classifies_response_and_event_frames() {
        let response = classify_frame(9222, r#"{"id":4,"result":{"success":true}}"#).unwrap();
        assert_eq!(
            response,
            IncomingMessage::Response {
                id: 4,
                raw: json!({"id":4,"result":{"success":true}})
            }
        );

        let event = classify_frame(
            9222,
            r#"{"method":"Page.frameStoppedLoading","params":{"frameId":"f1"}}"#,
        )
        .unwrap();
        assert_eq!(
            event,
            IncomingMessage::Event {
                method: "Page.frameStoppedLoading".into(),
                params: json!({"frameId":"f1"})
            }
        );
    }

    #[test]
    fn event_without_params_defaults_to_null() {
        let event = classify_frame(9222, r#"{"method":"Inspector.detached"}"#).unwrap();
        match event {
            IncomingMessage::Event { params, .. } => assert_eq!(params, Value::Null),
            other => panic!("expected event, got {other:?}"),
        }
    }

    #[test]
    fn malformed_or_shapeless_frames_fail_closed() {
        let bad_json = classify_frame(9222, "not-json{");
        assert!(matches!(bad_json, Err(CdpError::Protocol { .. })));
        assert_eq!(bad_json.unwrap_err().code(), "cdp.protocol_error");

        let shapeless = classify_frame(9222, r#"{"foo":"bar"}"#);
        assert!(matches!(shapeless, Err(CdpError::Protocol { .. })));

        let non_object = classify_frame(9222, r#"[1,2,3]"#);
        assert!(matches!(non_object, Err(CdpError::Protocol { .. })));

        let non_int_id = classify_frame(9222, r#"{"id":"x","result":{}}"#);
        assert!(matches!(non_int_id, Err(CdpError::Protocol { .. })));
    }

    #[test]
    fn extract_result_unwraps_result_or_maps_cdp_error() {
        let ok = extract_result(
            9222,
            "DOM.querySelector",
            &json!({"id":1,"result":{"nodeId":8}}),
        )
        .unwrap();
        assert_eq!(ok["nodeId"], json!(8));

        let missing = extract_result(9222, "M.x", &json!({"id":2})).unwrap();
        assert_eq!(missing, Value::Null);

        let err = extract_result(
            9222,
            "Target.attachToTarget",
            &json!({"id":3,"error":{"code":-32000,"message":"No target with given id"}}),
        )
        .unwrap_err();
        assert_eq!(err.code(), "cdp.rpc_error");
        assert!(err.to_string().contains("No target with given id"));
    }

    #[test]
    fn discovery_dtos_parse_real_chromium_payloads() {
        let version: BrowserVersion = serde_json::from_str(
            r#"{
                "Browser":"Edg/158.0.4370.61",
                "Protocol-Version":"1.3",
                "User-Agent":"Mozilla/5.0 Edg/158",
                "V8-Version":"13.9",
                "WebKit-Version":"537.36",
                "webSocketDebuggerUrl":"ws://127.0.0.1:9222/devtools/browser/abc"
            }"#,
        )
        .unwrap();
        assert_eq!(version.browser, "Edg/158.0.4370.61");
        assert_eq!(version.protocol_version, "1.3");
        assert_eq!(
            version.web_socket_debugger_url,
            "ws://127.0.0.1:9222/devtools/browser/abc"
        );

        let targets: Vec<TargetInfo> = serde_json::from_str(
            r#"[
                {"id":"t1","type":"page","title":"Home","url":"http://127.0.0.1:9222/","webSocketDebuggerUrl":"ws://127.0.0.1:9222/devtools/page/t1"},
                {"id":"w1","type":"service_worker","title":"sw","url":"http://x/sw.js"},
                {"id":"t2","type":"page","title":"Two","url":"about:blank","webSocketDebuggerUrl":"ws://127.0.0.1:9222/devtools/page/t2"}
            ]"#,
        )
        .unwrap();
        assert_eq!(targets.len(), 3);
        let pages: Vec<&TargetInfo> = targets.iter().filter(|t| t.is_page()).collect();
        assert_eq!(pages.len(), 2);
        // 非 page target 缺省 ws 地址时安全为 None。
        assert!(targets[1].web_socket_debugger_url.is_none());
        assert_eq!(
            targets[0].web_socket_debugger_url.as_deref(),
            Some("ws://127.0.0.1:9222/devtools/page/t1")
        );
    }
}
