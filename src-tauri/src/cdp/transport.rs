// SPDX-License-Identifier: MIT

//! CDP 会话状态机与帧传输端口（M2S14，平台无关）。
//!
//! 本文件不依赖 WebSocket/TCP：命令 id 分配、在途命令表、事件队列、断连/重连门禁都是纯逻辑，
//! 由 [`CdpFrameTransport`] 端口抽象实际帧 I/O。Windows 的 tokio-tungstenite 实现与非 Windows 桩
//! 在平台子模块，因此三平台都能用录制帧样本离线驱动状态机（无需真实浏览器、无需网络）。
//!
//! 与 ACP 的行成帧会话（[`crate::acp::session`]）同构，差异仅在：
//! - CDP 一帧一条 JSON 文本（无换行），经 [`crate::cdp::protocol`] 分类；
//! - 无握手状态机（CDP 连接建立即可发命令），改为连接/断连/重连三态门禁；
//! - 事件是无 id 的浏览器推送，按到达顺序入队供上层 drain。

use std::collections::HashMap;

use serde_json::Value;

use super::error::{CdpError, CdpResult};
use super::protocol::{
    build_command, classify_frame, encode_frame, extract_result, IncomingMessage,
};

/// 帧传输端口：写一条已编码 JSON 文本帧，具体 WebSocket 收发由实现负责。
///
/// 平台实现（tokio-tungstenite / 测试内存通道）各自满足该 trait，状态机不关心字节如何流动。
/// 读路径不由 trait 暴露：平台读任务收到帧后回调 [`CdpSession::handle_frame`]，与 ACP 读任务一致。
pub trait CdpFrameTransport {
    /// 写入一条完整 JSON 文本帧（不含换行）。
    fn write_frame(&mut self, frame: &str) -> CdpResult<()>;
}

/// 一次在途命令的元数据，用于响应关联与超时判定。
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingCommand {
    method: String,
}

/// 连接生命周期状态（重连门禁的依据）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectionState {
    /// 尚未建立 WebSocket，或重连后尚未重新可用。
    #[default]
    Disconnected,
    /// WebSocket 已建立，可收发命令。
    Connected,
}

/// 平台无关的 CDP 客户端会话状态机。
///
/// 泛型 `T` 是帧传输端口；命令 id 用单调递增的 `u64`（对齐 CDP 整数 id），在途表把 id
/// 映射到方法名，响应回来后移除并交还原始 `result`。
pub struct CdpSession<T: CdpFrameTransport> {
    port: u16,
    transport: T,
    next_id: u64,
    state: ConnectionState,
    pending: HashMap<u64, PendingCommand>,
    /// 已收到、按到达顺序排列的浏览器事件（method + params），上层 drain 消费。
    events: Vec<(String, Value)>,
}

impl<T: CdpFrameTransport> std::fmt::Debug for CdpSession<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CdpSession")
            .field("port", &self.port)
            .field("state", &self.state)
            .field("pending", &self.pending)
            .field("events", &self.events.len())
            .finish_non_exhaustive()
    }
}

impl<T: CdpFrameTransport> CdpSession<T> {
    /// 在给定传输上创建会话，初始为断连态（需 [`CdpSession::mark_connected`] 后才能发命令）。
    pub fn new(port: u16, transport: T) -> Self {
        Self {
            port,
            transport,
            next_id: 1,
            state: ConnectionState::Disconnected,
            pending: HashMap::new(),
            events: Vec::new(),
        }
    }

    /// 当前连接状态（诊断/测试用）。
    #[must_use]
    pub fn connection_state(&self) -> ConnectionState {
        self.state
    }

    /// 绑定的回环调试端口（日志/错误关联用）。
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// 传输是否已断（WebSocket 关闭/浏览器退出）。
    #[must_use]
    pub fn is_disconnected(&self) -> bool {
        self.state == ConnectionState::Disconnected
    }

    /// 标记 WebSocket 已建立（重连成功后也走这里）。
    ///
    /// 重连后在途表已由 [`CdpSession::mark_disconnected`] 清空，命令 id 继续单调递增不复位，
    /// 避免新旧连接的响应 id 混淆。
    pub fn mark_connected(&mut self) {
        self.state = ConnectionState::Connected;
    }

    /// 标记传输已断：由平台读任务在 WebSocket EOF/致命 IO/浏览器退出时调用。
    ///
    /// 幂等；置位后拒绝新命令，并让所有在途命令失败关闭（上层可据此决定重连或上报）。
    pub fn mark_disconnected(&mut self) {
        self.state = ConnectionState::Disconnected;
        self.pending.clear();
    }

    /// 当前在途命令数（重连/背压诊断用）。
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// 替换底层帧传输（重连后换入新 WebSocket 对应的写入通道）。
    ///
    /// 仅换 I/O 端口，不动连接门禁、事件队列与命令 id 序列；调用方负责先
    /// [`mark_disconnected`](Self::mark_disconnected) 再 [`mark_connected`](Self::mark_connected)。
    /// 泛型参数不变（始终是同一种具体传输），故重连不改变状态机类型。
    pub fn replace_transport(&mut self, transport: T) {
        self.transport = transport;
    }

    /// 取走并清空已收集的事件（一轮动作结束后消费，避免无限增长）。
    pub fn drain_events(&mut self) -> Vec<(String, Value)> {
        std::mem::take(&mut self.events)
    }

    /// 发送一条 CDP 命令，返回分配的命令 id。
    ///
    /// 断连态立即 [`CdpError::Disconnected`] 失败关闭，不向已死连接写入。
    pub fn send_command(&mut self, method: &str, params: Option<Value>) -> CdpResult<u64> {
        if self.state != ConnectionState::Connected {
            return Err(CdpError::Disconnected {
                port: self.port,
                detail: "transport is closed; cannot send CDP commands".to_string(),
            });
        }
        let id = self.next_id;
        self.next_id += 1;
        let command = build_command(id, method, params);
        let frame = encode_frame(&command)?;
        self.transport.write_frame(&frame)?;
        self.pending.insert(
            id,
            PendingCommand {
                method: method.to_string(),
            },
        );
        Ok(id)
    }

    /// 处理平台读任务收到的一条完整文本帧：分类信封并更新状态机。
    ///
    /// - 响应：移出在途表并解出 `result`（CDP error 映射为 [`CdpError::RpcError`]）；未知 id 报
    ///   [`CdpError::UnmatchedResponse`]。
    /// - 事件：入队等待 drain；事件本身不引发错误（高频事件背压由上层 drain 节奏控制）。
    pub fn handle_frame(&mut self, frame: &str) -> CdpResult<Value> {
        match classify_frame(self.port, frame)? {
            IncomingMessage::Response { id, raw } => self.handle_response(id, raw),
            IncomingMessage::Event { method, params } => {
                self.events.push((method, params));
                Ok(Value::Null)
            }
        }
    }

    fn handle_response(&mut self, id: u64, raw: Value) -> CdpResult<Value> {
        let pending = self
            .pending
            .remove(&id)
            .ok_or(CdpError::UnmatchedResponse { port: self.port })?;
        extract_result(self.port, &pending.method, &raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 内存帧传输：缓存写出的帧，并可脚本化驱动状态机。
    #[derive(Default)]
    struct InMemoryFrameTransport {
        written: Vec<String>,
        /// 置 true 后模拟写入失败（下行 IO 故障）。
        fail_writes: bool,
    }

    impl CdpFrameTransport for InMemoryFrameTransport {
        fn write_frame(&mut self, frame: &str) -> CdpResult<()> {
            if self.fail_writes {
                return Err(CdpError::Io {
                    port: 9222,
                    detail: "simulated write failure".into(),
                });
            }
            self.written.push(frame.to_string());
            Ok(())
        }
    }

    impl InMemoryFrameTransport {
        fn last_written(&self) -> &str {
            self.written.last().expect("at least one written frame")
        }
    }

    fn new_session() -> CdpSession<InMemoryFrameTransport> {
        let mut session = CdpSession::new(9222, InMemoryFrameTransport::default());
        session.mark_connected();
        session
    }

    #[test]
    fn starts_disconnected_and_blocks_commands_until_connected() {
        let mut session = CdpSession::new(9222, InMemoryFrameTransport::default());
        assert_eq!(session.connection_state(), ConnectionState::Disconnected);
        let blocked = session.send_command("Target.getTargets", None);
        assert!(matches!(blocked, Err(CdpError::Disconnected { .. })));
        assert_eq!(blocked.unwrap_err().code(), "cdp.disconnected");

        session.mark_connected();
        assert!(session.send_command("Target.getTargets", None).is_ok());
    }

    #[test]
    fn assigns_monotonic_ids_and_writes_frames() {
        let mut session = new_session();
        let id1 = session.send_command("Page.enable", None).unwrap();
        let id2 = session
            .send_command("Page.navigate", Some(json!({"url": "https://x.test"})))
            .unwrap();
        assert_eq!((id1, id2), (1, 2));
        assert_eq!(session.pending_count(), 2);

        let written: Value = serde_json::from_str(session.transport.last_written()).unwrap();
        assert_eq!(written["id"], json!(2));
        assert_eq!(written["method"], json!("Page.navigate"));
        assert_eq!(written["params"]["url"], json!("https://x.test"));
    }

    #[test]
    fn response_resolves_pending_and_unwraps_result() {
        let mut session = new_session();
        let id = session
            .send_command("DOM.querySelector", Some(json!({"selector": "#ok"})))
            .unwrap();
        let result = session
            .handle_frame(&format!(r#"{{"id":{id},"result":{{"nodeId":8}}}}"#))
            .unwrap();
        assert_eq!(result["nodeId"], json!(8));
        assert_eq!(session.pending_count(), 0);
    }

    #[test]
    fn cdp_error_response_maps_to_rpc_error_and_removes_pending() {
        let mut session = new_session();
        let id = session
            .send_command("Target.attachToTarget", Some(json!({"targetId": "gone"})))
            .unwrap();
        let err = session
            .handle_frame(&format!(
                r#"{{"id":{id},"error":{{"code":-32000,"message":"No target with given id"}}}}"#
            ))
            .unwrap_err();
        assert_eq!(err.code(), "cdp.rpc_error");
        assert_eq!(
            session.pending_count(),
            0,
            "failed command is still removed from pending"
        );
    }

    #[test]
    fn unmatched_response_is_an_error() {
        let mut session = new_session();
        let err = session
            .handle_frame(r#"{"id":999,"result":{}}"#)
            .unwrap_err();
        assert_eq!(err.code(), "cdp.unmatched_response");
    }

    #[test]
    fn events_are_queued_in_order_and_drained() {
        let mut session = new_session();
        session
            .handle_frame(r#"{"method":"Page.frameStartedLoading","params":{"frameId":"f1"}}"#)
            .unwrap();
        session
            .handle_frame(r#"{"method":"Page.frameStoppedLoading","params":{"frameId":"f1"}}"#)
            .unwrap();
        // 无 params 事件安全入队。
        session
            .handle_frame(r#"{"method":"Inspector.detached"}"#)
            .unwrap();

        let events = session.drain_events();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].0, "Page.frameStartedLoading");
        assert_eq!(events[1].1["frameId"], json!("f1"));
        assert_eq!(events[2].0, "Inspector.detached");
        assert_eq!(events[2].1, Value::Null);
        assert!(session.drain_events().is_empty());
    }

    #[test]
    fn disconnect_clears_pending_and_blocks_new_commands() {
        let mut session = new_session();
        session.send_command("Runtime.evaluate", None).unwrap();
        assert_eq!(session.pending_count(), 1);

        session.mark_disconnected();
        assert!(session.is_disconnected());
        assert_eq!(
            session.pending_count(),
            0,
            "in-flight commands fail closed on disconnect"
        );
        let blocked = session.send_command("Page.enable", None);
        assert_eq!(blocked.unwrap_err().code(), "cdp.disconnected");
    }

    #[test]
    fn reconnect_resumes_without_id_collision() {
        let mut session = new_session();
        let before = session.send_command("Page.enable", None).unwrap();
        assert_eq!(before, 1);
        session.mark_disconnected();

        // 重连：状态恢复 Connected，在途表为空，但 id 不复位。
        session.mark_connected();
        assert_eq!(session.connection_state(), ConnectionState::Connected);
        assert_eq!(session.pending_count(), 0);
        let after = session.send_command("Page.enable", None).unwrap();
        assert_eq!(
            after, 2,
            "ids keep increasing across reconnects to avoid response ambiguity"
        );
        // 旧连接迟到的 id=1 响应现在无在途匹配，安全判为 unmatched 而非误关联。
        let stale = session.handle_frame(r#"{"id":1,"result":{}}"#).unwrap_err();
        assert_eq!(stale.code(), "cdp.unmatched_response");
    }

    #[test]
    fn malformed_frame_fails_closed_without_panicking() {
        let mut session = new_session();
        let err = session.handle_frame("not-a-frame").unwrap_err();
        assert_eq!(err.code(), "cdp.protocol_error");
    }

    #[test]
    fn replace_transport_swaps_io_without_touching_state() {
        let mut session = new_session();
        session.send_command("Page.enable", None).unwrap();
        let first = InMemoryFrameTransport::default();
        session.replace_transport(first);
        // 替换传输后连接门禁与 id 序列保持，新命令经新传输写出。
        session.mark_disconnected();
        session.mark_connected();
        let id = session
            .send_command("Runtime.runIfWaitingForDebugger", None)
            .unwrap();
        assert_eq!(id, 2);
        assert_eq!(session.transport.written.len(), 1);
        assert!(session
            .transport
            .last_written()
            .contains("Runtime.runIfWaitingForDebugger"));
    }

    #[test]
    fn transport_write_failure_surfaces_as_io_error() {
        let mut session = CdpSession::new(
            9222,
            InMemoryFrameTransport {
                written: Vec::new(),
                fail_writes: true,
            },
        );
        session.mark_connected();
        let err = session.send_command("Page.enable", None).unwrap_err();
        assert_eq!(err.code(), "cdp.io_error");
    }
}
