// SPDX-License-Identifier: MIT

//! ACP 会话状态机与传输端口（M2S2，平台无关）。
//!
//! 本文件不依赖 tokio/子进程：状态转换、在途请求表、握手门禁、通知收集都是纯逻辑，
//! 由 [`AcpTransport`] 端口抽象实际 I/O。Windows 进程实现与非 Windows 桩在平台子模块，
//! 因此三平台都能用录制的协议样本离线驱动状态机做单测（无需真实 CLI、无需网络）。
//!
//! 生命周期（对齐 ACP v1）：
//! 1. `initialize` 握手（协议版本 + 能力协商），未握手前 session/prompt 一律
//!    [`AcpRuntimeError::NotInitialized`] 失败关闭；
//! 2. `session/new` 或 `session/load` 建立/恢复会话，记录 [`SessionId`]；
//! 3. `session/prompt` 发提示，对端经 `sessionUpdate` 通知流式回推，状态机收集这些更新；
//! 4. 响应与通知通过同一个 stdio 通道到达，传输层按行喂给 [`AcpSession::handle_line`]。

use std::collections::HashMap;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema::{
    InitializeRequest, InitializeResponse, LoadSessionRequest, NewSessionRequest, PromptRequest,
    SessionId, SessionNotification,
};
use serde_json::Value;

use super::codec::{
    build_request, build_response, classify_line, encode_line, extract_result, WireMessage,
};
use super::error::{AcpRuntimeError, AcpRuntimeResult};

/// 方法名字面常量（SDK 内常量多为 `pub(crate)`，这里按 ACP v1 规范显式声明）。
pub mod method {
    /// 握手。
    pub const INITIALIZE: &str = "initialize";
    /// 新建会话。
    pub const SESSION_NEW: &str = "session/new";
    /// 恢复历史会话。
    pub const SESSION_LOAD: &str = "session/load";
    /// 在会话上发提示。
    pub const SESSION_PROMPT: &str = "session/prompt";
    /// agent → client 的流式更新通知。
    pub const SESSION_UPDATE: &str = "sessionUpdate";
    /// agent → client 的反向权限请求（M2S4）。
    pub const SESSION_REQUEST_PERMISSION: &str = "session/request_permission";
}

/// 一条待异步裁决的 agent 反向权限请求（sync 状态机只入队，不阻塞等人工）。
///
/// 平台读任务经 [`AcpSession::drain_permission_requests`] 取出后，在锁外完成人工裁决，
/// 再用 [`AcpSession::send_permission_response`] 回写 JSON-RPC 响应，避免持有状态机锁
/// 等待可能很长的人工操作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPermission {
    /// 对端请求的原始 JSON-RPC id（数字或字符串），响应时原样回显。
    pub id: Value,
    /// 解析后的 ACP 权限请求领域视图。
    pub request: super::approval::AcpPermissionRequest,
}

/// 传输端口：把一行已编码 JSON-RPC 消息写进 agent 的 stdin，并由实现负责读取 stdout
/// 后回调 [`AcpSession::handle_line`]。
///
/// 平台实现（tokio 子进程 / 测试内存通道）各自满足该 trait，状态机不关心字节如何流动。
pub trait AcpTransport {
    /// 写入一行（含尾换行）。
    fn write_line(&mut self, line: &str) -> AcpRuntimeResult<()>;
}

/// 一次在途请求的元数据，用于响应关联与超时判定。
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingRequest {
    method: String,
}

/// 握手阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HandshakeState {
    /// 尚未发送/完成 initialize。
    #[default]
    Uninitialized,
    /// initialize 已发送，等待响应。
    Initializing,
    /// 握手完成，可建会话与发提示。
    Ready,
}

/// 平台无关的 ACP 客户端会话状态机。
///
/// 泛型 `T` 是传输端口；请求 id 用单调递增的 i64（对齐 JSON-RPC 数字 id），
/// 在途表把 id 字符串键映射到方法名，响应回来后移除并强类型解析负载。
pub struct AcpSession<T: AcpTransport> {
    agent_id: String,
    transport: T,
    next_id: i64,
    handshake: HandshakeState,
    pending: HashMap<String, PendingRequest>,
    session_id: Option<SessionId>,
    /// 已收到的 sessionUpdate 通知（保持到达顺序），供调用方在 prompt 后读取。
    updates: Vec<SessionNotification>,
    /// agent 反向发来、待异步人工裁决的权限请求队列（M2S4）。
    permission_inbox: Vec<PendingPermission>,
    /// 最近一次按 id 解出的响应 result（测试与调用方取用），生产主要靠方法返回值。
    last_result: Option<Value>,
    /// 传输是否已断（子进程 EOF/管道关闭）。断连后拒绝新请求并让在途请求失败关闭。
    disconnected: bool,
}

impl<T: AcpTransport> std::fmt::Debug for AcpSession<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AcpSession")
            .field("agent_id", &self.agent_id)
            .field("handshake", &self.handshake)
            .field("pending", &self.pending)
            .field("session_id", &self.session_id)
            .field("updates", &self.updates.len())
            .finish_non_exhaustive()
    }
}

impl<T: AcpTransport> AcpSession<T> {
    /// 在给定传输上创建会话，初始为未握手状态。
    pub fn new(agent_id: impl Into<String>, transport: T) -> Self {
        Self {
            agent_id: agent_id.into(),
            transport,
            next_id: 1,
            handshake: HandshakeState::Uninitialized,
            pending: HashMap::new(),
            session_id: None,
            updates: Vec::new(),
            permission_inbox: Vec::new(),
            last_result: None,
            disconnected: false,
        }
    }

    /// 当前握手状态（诊断/测试用）。
    #[must_use]
    pub fn handshake_state(&self) -> HandshakeState {
        self.handshake
    }

    /// 传输是否已断（子进程退出/管道 EOF）。
    #[must_use]
    pub fn is_disconnected(&self) -> bool {
        self.disconnected
    }

    /// 标记传输已断：由平台读任务在 stdout EOF/致命 IO 时调用。
    ///
    /// 幂等；置位后任何新请求立即 [`AcpRuntimeError::Disconnected`] 失败关闭，
    /// 避免向已死管道写入。
    pub fn mark_disconnected(&mut self) {
        self.disconnected = true;
    }

    /// 当前绑定的会话 id（new/load 成功后有值）。
    #[must_use]
    pub fn session_id(&self) -> Option<&SessionId> {
        self.session_id.as_ref()
    }

    /// 已收集的 sessionUpdate 通知快照。
    #[must_use]
    pub fn updates(&self) -> &[SessionNotification] {
        &self.updates
    }

    /// 取走并清空已收集的通知（prompt 轮次结束后消费，避免无限增长）。
    pub fn drain_updates(&mut self) -> Vec<SessionNotification> {
        std::mem::take(&mut self.updates)
    }

    /// 分配下一个数字请求 id 并登记在途表，返回 (id, 键)。
    fn issue_request(&mut self, method: &str) -> (i64, String) {
        let id = self.next_id;
        self.next_id += 1;
        let key = id.to_string();
        self.pending.insert(
            key.clone(),
            PendingRequest {
                method: method.to_string(),
            },
        );
        (id, key)
    }

    /// 发送一个 JSON-RPC 请求：构造信封、成帧、写传输。
    fn send_request(&mut self, method: &str, params: Value) -> AcpRuntimeResult<i64> {
        if self.disconnected {
            return Err(AcpRuntimeError::Disconnected {
                agent_id: self.agent_id.clone(),
                detail: "transport is closed; cannot send new requests".to_string(),
            });
        }
        let (id, _key) = self.issue_request(method);
        let envelope = build_request(id, method, params);
        let line = encode_line(&self.agent_id, &envelope)?;
        self.transport.write_line(&line)?;
        Ok(id)
    }

    /// 要求已完成握手，否则失败关闭。
    fn require_ready(&self, method: &str) -> AcpRuntimeResult<()> {
        if self.handshake != HandshakeState::Ready {
            return Err(AcpRuntimeError::NotInitialized {
                agent_id: self.agent_id.clone(),
            });
        }
        // method 仅用于错误上下文可读性；未就绪错误统一码。
        let _ = method;
        Ok(())
    }

    /// 发送 initialize 握手请求。
    pub fn initialize(&mut self) -> AcpRuntimeResult<i64> {
        if self.handshake != HandshakeState::Uninitialized {
            return Err(AcpRuntimeError::Protocol {
                agent_id: self.agent_id.clone(),
                detail: "initialize called more than once".to_string(),
            });
        }
        let request = InitializeRequest::new(ProtocolVersion::V1);
        let params = serde_json::to_value(request).map_err(|e| AcpRuntimeError::Protocol {
            agent_id: self.agent_id.clone(),
            detail: format!("failed to serialize initialize params: {e}"),
        })?;
        let id = self.send_request(method::INITIALIZE, params)?;
        self.handshake = HandshakeState::Initializing;
        Ok(id)
    }

    /// 新建会话，返回发送的请求 id。
    pub fn new_session(&mut self, request: NewSessionRequest) -> AcpRuntimeResult<i64> {
        self.require_ready(method::SESSION_NEW)?;
        let params = serde_json::to_value(request).map_err(|e| AcpRuntimeError::Protocol {
            agent_id: self.agent_id.clone(),
            detail: format!("failed to serialize session/new params: {e}"),
        })?;
        self.send_request(method::SESSION_NEW, params)
    }

    /// 恢复历史会话，返回发送的请求 id。
    pub fn load_session(&mut self, request: LoadSessionRequest) -> AcpRuntimeResult<i64> {
        self.require_ready(method::SESSION_LOAD)?;
        let params = serde_json::to_value(request).map_err(|e| AcpRuntimeError::Protocol {
            agent_id: self.agent_id.clone(),
            detail: format!("failed to serialize session/load params: {e}"),
        })?;
        self.send_request(method::SESSION_LOAD, params)
    }

    /// 在当前会话上发提示，返回发送的请求 id。
    pub fn prompt(&mut self, request: PromptRequest) -> AcpRuntimeResult<i64> {
        self.require_ready(method::SESSION_PROMPT)?;
        if self.session_id.is_none() {
            return Err(AcpRuntimeError::Protocol {
                agent_id: self.agent_id.clone(),
                detail: "session/prompt requires an established session id".to_string(),
            });
        }
        let params = serde_json::to_value(request).map_err(|e| AcpRuntimeError::Protocol {
            agent_id: self.agent_id.clone(),
            detail: format!("failed to serialize session/prompt params: {e}"),
        })?;
        self.send_request(method::SESSION_PROMPT, params)
    }

    /// 处理传输层读到的一行 stdout：分类信封，更新状态机。
    ///
    /// - 响应：移出在途表；initialize 响应完成握手；session/new|load 响应记录会话 id；
    ///   result 存入 `last_result`。对未知 id 报 [`AcpRuntimeError::UnmatchedResponse`]。
    /// - 通知：`sessionUpdate` 强类型解析并收集；未知方法忽略（前向兼容，不断连）。
    pub fn handle_line(&mut self, line: &str) -> AcpRuntimeResult<()> {
        let message = classify_line(&self.agent_id, line)?;
        match message {
            WireMessage::Response { id, raw } => self.handle_response(id, raw),
            WireMessage::Notification { method, raw } => self.handle_notification(method, raw),
            WireMessage::IncomingRequest {
                id, method, raw, ..
            } => self.handle_incoming_request(id, method, raw),
        }
    }

    /// 处理 agent 反向发来的带 id 请求。
    ///
    /// 目前只识别 `session/request_permission`：强类型解析后入 `permission_inbox`，
    /// 由平台读任务在锁外异步裁决并回写，状态机本身不阻塞、不持锁等人工。
    /// 未知反向方法立即回 JSON-RPC method-not-found 错误，避免对端因等不到响应而永久挂起。
    fn handle_incoming_request(
        &mut self,
        id: Value,
        method: String,
        raw: Value,
    ) -> AcpRuntimeResult<()> {
        match method.as_str() {
            method::SESSION_REQUEST_PERMISSION => {
                let params = raw.get("params").cloned().unwrap_or(Value::Null);
                let request = super::approval::AcpPermissionRequest::from_params_value(
                    &self.agent_id,
                    &params,
                )?;
                self.permission_inbox
                    .push(PendingPermission { id, request });
                Ok(())
            }
            other => {
                let error = serde_json::json!({
                    "code": -32601,
                    "message": format!("method not found: {other}"),
                });
                self.write_response(id, Value::Null, Some(error))
            }
        }
    }

    /// 取走并清空待裁决的权限请求（平台读任务在锁外消费，保持到达顺序）。
    #[must_use]
    pub fn drain_permission_requests(&mut self) -> Vec<PendingPermission> {
        std::mem::take(&mut self.permission_inbox)
    }

    /// 把一条权限请求的裁决结果序列化为 ACP 响应并写回传输。
    ///
    /// `result` 由 `approval::permission_response_value` 生成；本方法只负责信封与成帧。
    pub fn send_permission_response(&mut self, id: &Value, result: Value) -> AcpRuntimeResult<()> {
        self.write_response(id.clone(), result, None)
    }

    /// 回写一个 JSON-RPC 响应信封：成功带 `result`，失败带 `error`（二者互斥）。
    fn write_response(
        &mut self,
        id: Value,
        result: Value,
        error: Option<Value>,
    ) -> AcpRuntimeResult<()> {
        if self.disconnected {
            return Err(AcpRuntimeError::Disconnected {
                agent_id: self.agent_id.clone(),
                detail: "transport is closed; cannot send response".to_string(),
            });
        }
        let envelope = match error {
            Some(error) => {
                let mut object = serde_json::Map::new();
                object.insert("jsonrpc".to_string(), Value::String("2.0".to_string()));
                object.insert("id".to_string(), id);
                object.insert("error".to_string(), error);
                Value::Object(object)
            }
            None => build_response(&id, result),
        };
        let line = encode_line(&self.agent_id, &envelope)?;
        self.transport.write_line(&line)
    }

    fn handle_response(&mut self, id: String, raw: Value) -> AcpRuntimeResult<()> {
        let pending =
            self.pending
                .remove(&id)
                .ok_or_else(|| AcpRuntimeError::UnmatchedResponse {
                    agent_id: self.agent_id.clone(),
                })?;

        let result = extract_result(&self.agent_id, &pending.method, &raw)?;

        match pending.method.as_str() {
            method::INITIALIZE => {
                let response: InitializeResponse =
                    serde_json::from_value(result).map_err(|e| AcpRuntimeError::Protocol {
                        agent_id: self.agent_id.clone(),
                        detail: format!("invalid initialize result: {e}"),
                    })?;
                // 对端回退到它支持的版本；Merak M2 只说 V1，不接受其它版本则失败关闭。
                if response.protocol_version != ProtocolVersion::V1 {
                    return Err(AcpRuntimeError::Protocol {
                        agent_id: self.agent_id.clone(),
                        detail: format!(
                            "unsupported negotiated protocol version: {:?}",
                            response.protocol_version
                        ),
                    });
                }
                self.handshake = HandshakeState::Ready;
                self.last_result = Some(serde_json::to_value(response).unwrap_or(Value::Null));
            }
            method::SESSION_NEW | method::SESSION_LOAD => {
                // 两响应都携带 sessionId 字段；用 Value 取，避免强绑定响应结构差异。
                if let Some(sid) = result.get("sessionId").and_then(Value::as_str) {
                    self.session_id = Some(SessionId::new(sid));
                }
                self.last_result = Some(result);
            }
            _ => {
                self.last_result = Some(result);
            }
        }
        Ok(())
    }

    fn handle_notification(&mut self, method: String, raw: Value) -> AcpRuntimeResult<()> {
        match method.as_str() {
            method::SESSION_UPDATE => {
                let params = raw.get("params").cloned().unwrap_or(Value::Null);
                let notification: SessionNotification =
                    serde_json::from_value(params).map_err(|e| AcpRuntimeError::Protocol {
                        agent_id: self.agent_id.clone(),
                        detail: format!("invalid sessionUpdate params: {e}"),
                    })?;
                self.updates.push(notification);
            }
            _ => {
                // 前向兼容：未知通知（模式变更等）忽略而不断连。反向请求（权限请求）带 id，
                // 走 handle_incoming_request，不会进入本分支。
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_client_protocol::v1::schema::ContentBlock;
    use serde_json::json;

    /// 内存传输：缓存写出的行，并可脚本化注入对端“读到”的行。
    #[derive(Default)]
    struct InMemoryTransport {
        written: Vec<String>,
    }

    impl AcpTransport for InMemoryTransport {
        fn write_line(&mut self, line: &str) -> AcpRuntimeResult<()> {
            self.written.push(line.to_string());
            Ok(())
        }
    }

    impl InMemoryTransport {
        fn last_written(&self) -> &str {
            self.written.last().expect("at least one written line")
        }
    }

    fn new_session() -> AcpSession<InMemoryTransport> {
        AcpSession::new("test-agent", InMemoryTransport::default())
    }

    #[test]
    fn starts_uninitialized_and_blocks_session_methods() {
        let mut session = new_session();
        assert_eq!(session.handshake_state(), HandshakeState::Uninitialized);
        let blocked = session.new_session(NewSessionRequest::new(std::path::PathBuf::from("/tmp")));
        assert!(matches!(
            blocked,
            Err(AcpRuntimeError::NotInitialized { .. })
        ));
        assert_eq!(blocked.unwrap_err().code(), "acp.not_initialized");
    }

    #[test]
    fn initialize_then_ready_response_completes_handshake() {
        let mut session = new_session();
        let id = session.initialize().unwrap();
        assert_eq!(id, 1);
        assert_eq!(session.handshake_state(), HandshakeState::Initializing);
        // 请求行符合 JSON-RPC 且方法正确。
        let written: Value =
            serde_json::from_str(session.transport.last_written().trim_end_matches('\n')).unwrap();
        assert_eq!(written["method"], json!(method::INITIALIZE));
        assert_eq!(written["params"]["protocolVersion"], json!(1));

        let response = format!(
            r#"{{"jsonrpc":"2.0","id":{id},"result":{{"protocolVersion":1,"agentCapabilities":{{}}}}}}"#
        );
        session.handle_line(&response).unwrap();
        assert_eq!(session.handshake_state(), HandshakeState::Ready);
    }

    #[test]
    fn double_initialize_is_protocol_error() {
        let mut session = new_session();
        session.initialize().unwrap();
        assert!(matches!(
            session.initialize(),
            Err(AcpRuntimeError::Protocol { .. })
        ));
    }

    #[test]
    fn rejects_non_v1_negotiated_version_fail_closed() {
        let mut session = new_session();
        let id = session.initialize().unwrap();
        // 对端回了一个 Merak 不支持的协议版本。
        let response = format!(
            r#"{{"jsonrpc":"2.0","id":{id},"result":{{"protocolVersion":99,"agentCapabilities":{{}}}}}}"#
        );
        let err = session.handle_line(&response).unwrap_err();
        assert_eq!(err.code(), "acp.protocol_error");
        // 握手不得被标记完成。
        assert_eq!(session.handshake_state(), HandshakeState::Initializing);
    }

    #[test]
    fn new_session_records_session_id_and_prompt_flows() {
        let mut session = new_session();
        session.initialize().unwrap();
        session
            .handle_line(
                r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}"#,
            )
            .unwrap();

        let new_id = session
            .new_session(NewSessionRequest::new(std::path::PathBuf::from("/tmp")))
            .unwrap();
        assert_eq!(new_id, 2);
        session
            .handle_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"sess-abc","meta":{}}}"#)
            .unwrap();
        assert_eq!(session.session_id().unwrap().0.as_ref(), "sess-abc");

        // prompt 用最小文本块构造（ContentBlock 支持 From<&str>），避免 non_exhaustive 字面量。
        let prompt = PromptRequest::new("sess-abc", vec![ContentBlock::from("hello")]);
        let prompt_id = session.prompt(prompt).unwrap();
        assert_eq!(prompt_id, 3);
        let written: Value =
            serde_json::from_str(session.transport.last_written().trim_end_matches('\n')).unwrap();
        assert_eq!(written["method"], json!(method::SESSION_PROMPT));
    }

    #[test]
    fn prompt_before_session_is_protocol_error() {
        let mut session = new_session();
        session.initialize().unwrap();
        session
            .handle_line(
                r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}"#,
            )
            .unwrap();
        let prompt = PromptRequest::new("x", vec![ContentBlock::from("hi")]);
        assert!(matches!(
            session.prompt(prompt),
            Err(AcpRuntimeError::Protocol { .. })
        ));
    }

    #[test]
    fn session_update_notifications_are_collected_in_order() {
        let mut session = new_session();
        session.initialize().unwrap();
        session
            .handle_line(
                r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}"#,
            )
            .unwrap();

        for (i, text) in ["hello", "world"].into_iter().enumerate() {
            let line = format!(
                r#"{{"jsonrpc":"2.0","method":"sessionUpdate","params":{{"sessionId":"s1","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"{text}"}}}}}}}}"#
            );
            session.handle_line(&line).unwrap();
            assert_eq!(session.updates().len(), i + 1);
        }
        let drained = session.drain_updates();
        assert_eq!(drained.len(), 2);
        assert!(session.updates().is_empty());
    }

    #[test]
    fn unknown_notification_is_ignored_but_unknown_response_errors() {
        let mut session = new_session();
        // 未知通知不断连。
        session
            .handle_line(r#"{"jsonrpc":"2.0","method":"some/future_notification","params":{}}"#)
            .unwrap();
        // 无在途请求的响应必须报错。
        let err = session
            .handle_line(r#"{"jsonrpc":"2.0","id":999,"result":{}}"#)
            .unwrap_err();
        assert_eq!(err.code(), "acp.unmatched_response");
    }

    #[test]
    fn rpc_error_response_maps_to_stable_code_and_removes_pending() {
        let mut session = new_session();
        let id = session.initialize().unwrap();
        let line =
            format!(r#"{{"jsonrpc":"2.0","id":{id},"error":{{"code":-32603,"message":"boom"}}}}"#);
        let err = session.handle_line(&line).unwrap_err();
        assert_eq!(err.code(), "acp.rpc_error");
        // 失败响应也已从在途表移除，且握手未完成。
        assert_eq!(session.handshake_state(), HandshakeState::Initializing);
    }

    // ---- M2S4：agent 反向权限请求的入队、回写与未知方法兜底 ----

    fn permission_request_line(id: u32, tool: &str) -> String {
        format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"session/request_permission","params":{{
                "sessionId":"sess-1",
                "toolCall":{{"toolCallId":"call-1","name":"{tool}","title":"approve"}},
                "options":[
                    {{"optionId":"allow-once","name":"Allow","kind":"allow_once"}},
                    {{"optionId":"reject-once","name":"Reject","kind":"reject_once"}}
                ]
            }}}}"#
        )
    }

    #[test]
    fn reverse_permission_request_is_queued_not_treated_as_response() {
        let mut session = new_session();
        // id=50 不在在途表：旧实现会报 unmatched_response；新实现按 id+method 识别为反向请求。
        session
            .handle_line(&permission_request_line(50, "delete_file"))
            .unwrap();
        let pending = session.drain_permission_requests();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, json!(50));
        assert_eq!(pending[0].request.tool_name.as_deref(), Some("delete_file"));
        assert_eq!(pending[0].request.session_id, "sess-1");
        // drain 后清空。
        assert!(session.drain_permission_requests().is_empty());
    }

    #[test]
    fn permission_response_is_written_with_matching_id_and_no_method() {
        let mut session = new_session();
        session
            .handle_line(&permission_request_line(7, "read_file"))
            .unwrap();
        let pending = session.drain_permission_requests();
        let result = super::super::approval::permission_response_value(
            &pending[0].request,
            crate::core::audit::PolicyDecision::Allow,
        );
        session
            .send_permission_response(&pending[0].id, result)
            .unwrap();
        let written: Value =
            serde_json::from_str(session.transport.last_written().trim_end_matches('\n')).unwrap();
        assert_eq!(written["jsonrpc"], json!("2.0"));
        assert_eq!(written["id"], json!(7));
        assert!(
            written.get("method").is_none(),
            "response must have no method"
        );
        // result = RequestPermissionResponse{ outcome: <internally tagged> }，故多一层。
        assert_eq!(written["result"]["outcome"]["outcome"], json!("selected"));
        assert_eq!(
            written["result"]["outcome"]["optionId"],
            json!("allow-once")
        );
    }

    #[test]
    fn unknown_incoming_method_gets_method_not_found_response_not_hang() {
        let mut session = new_session();
        session
            .handle_line(r#"{"jsonrpc":"2.0","id":9,"method":"session/future_thing","params":{}}"#)
            .unwrap();
        let written: Value =
            serde_json::from_str(session.transport.last_written().trim_end_matches('\n')).unwrap();
        assert_eq!(written["id"], json!(9));
        assert_eq!(written["error"]["code"], json!(-32601));
        // 未入权限队列。
        assert!(session.drain_permission_requests().is_empty());
    }

    #[test]
    fn malformed_permission_params_fail_closed_without_enqueuing() {
        let mut session = new_session();
        let bad = r#"{"jsonrpc":"2.0","id":3,"method":"session/request_permission","params":{}}"#;
        let err = session.handle_line(bad).unwrap_err();
        assert_eq!(err.code(), "acp.protocol_error");
        assert!(session.drain_permission_requests().is_empty());
    }
}
