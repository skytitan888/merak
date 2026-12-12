// SPDX-License-Identifier: MIT

//! Windows 上基于 tokio 子进程 + tokio-tungstenite 的 CDP 浏览器宿主（M2S14）。
//!
//! 职责边界（对齐 [`crate::acp::process_win`] 的分层纪律）：
//! - 本模块只做**进程托管与帧 I/O**：拉起/附加系统浏览器、经回环 WebSocket 收发 CDP 文本帧，
//!   把每帧交给平台无关的 [`CdpSession`] 状态机；不实现元素定位/动作语义（M2S15）。
//! - 协议状态机（在途表、事件队列、断连/重连门禁）在 [`crate::cdp::transport`]，纯逻辑可离线单测。
//!
//! 单 I/O 任务模型：一个后台任务同时 `select!` 出站 mpsc 通道与入站 WebSocket，避免读写双任务
//! 竞争同一个 `WebSocketStream`。浏览器退出/连接关闭后所有在途命令 oneshot 失败关闭，状态机置断连。
//!
//! 安全约束（ADR-0065）：只用独立 `--user-data-dir` 的受管实例，绝不 attach 用户默认 profile；
//! 回环 `ws://127.0.0.1` 无 TLS；`kill_on_drop` 仅作用于 Merak 自己拉起的进程，附加模式不杀用户进程。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::sink::SinkExt;
use futures_util::stream::StreamExt;
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio::task::JoinHandle;
use tokio_tungstenite::client_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::WebSocketStream;

use super::action::BrowserActionChannel;
use super::discovery::{fetch_browser_version, fetch_targets, page_targets};
use super::error::{CdpError, CdpResult};
use super::process::{BrowserLaunchSpec, DISCOVERY_BACKOFF_START_MS, DISCOVERY_TIMEOUT_MS};
use super::protocol::{
    classify_frame, extract_result, BrowserVersion, IncomingMessage, TargetInfo,
};
use super::transport::{CdpFrameTransport, CdpSession};

/// 出站帧通道容量：背压上限，防止上层无限缓冲。
const FRAME_CHANNEL_CAPACITY: usize = 128;
/// 单条命令默认等待响应上限。
const DEFAULT_COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
/// WebSocket 握手连接超时（回环本地，理应很快）。
const WS_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// 一条在途命令的响应出口：I/O 任务收到匹配 id 的响应时回填。
struct PendingCall {
    method: String,
    responder: oneshot::Sender<CdpResult<serde_json::Value>>,
}

/// 经 mpsc 转发到唯一 I/O 任务的写入通道（供 [`CdpSession`] 的 [`CdpFrameTransport`] 使用）。
#[derive(Clone)]
struct ChannelTransport {
    writer: mpsc::Sender<String>,
    port: u16,
}

impl CdpFrameTransport for ChannelTransport {
    fn write_frame(&mut self, frame: &str) -> CdpResult<()> {
        self.writer
            .try_send(frame.to_string())
            .map_err(|_| CdpError::Disconnected {
                port: self.port,
                detail: "WebSocket writer channel closed".to_string(),
            })
    }
}

/// 一个受管（或附加）的浏览器 CDP 连接。
pub struct CdpBrowserHost {
    port: u16,
    /// Merak 自己拉起的子进程；附加模式为 `None`，关闭时不得 kill。
    child: Option<Child>,
    session: Arc<Mutex<CdpSession<ChannelTransport>>>,
    /// 在途命令出口表，键为 CDP 命令 id。
    pending: Arc<Mutex<HashMap<u64, PendingCall>>>,
    /// 下一条命令 id（与状态机内部 id 同源递增，单独维护供 oneshot 关联）。
    next_id: Arc<Mutex<u64>>,
    /// 显式停止 I/O 任务的信号。
    io_shutdown: Option<oneshot::Sender<()>>,
    io_handle: Option<JoinHandle<()>>,
    /// 浏览器级 WebSocket 地址，重连时重新发现获取。
    ws_url: String,
}

impl std::fmt::Debug for CdpBrowserHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CdpBrowserHost")
            .field("port", &self.port)
            .field("owns_process", &self.child.is_some())
            .field("ws_url", &self.ws_url)
            .finish_non_exhaustive()
    }
}

impl CdpBrowserHost {
    /// 拉起一个受管浏览器实例并建立浏览器级 CDP 连接。
    ///
    /// 流程：spawn（独立 profile、`kill_on_drop`）→ 轮询 `/json/version` 等待端口就绪 →
    /// 取浏览器级 `webSocketDebuggerUrl` → 回环 WebSocket 握手 → 装配 I/O 任务与状态机。
    ///
    /// # 错误
    /// 进程创建失败为 [`CdpError::Launch`]；发现层在超时内不可达为 [`CdpError::Discovery`]；
    /// WebSocket 握手失败为 [`CdpError::Io`]。失败时由 `kill_on_drop` 回收已拉起的子进程。
    pub async fn launch(spec: &BrowserLaunchSpec) -> CdpResult<Self> {
        let mut command = Command::new(&spec.executable);
        command.args(spec.args());
        command.stdin(std::process::Stdio::null());
        command.stdout(std::process::Stdio::null());
        command.stderr(std::process::Stdio::null());
        command.kill_on_drop(true);
        let child = command.spawn().map_err(|e| CdpError::Launch {
            port: spec.port,
            detail: format!("spawn {} failed: {e}", spec.executable.display()),
        })?;

        // 端口就绪前进程可能因参数/安全约束立即退出；发现轮询内部兼顾失败关闭。
        // 进程所有权随连接移交，shutdown 时仅 Merak 自己拉起的实例会被等待/回收。
        Self::connect(spec.port, Some(child)).await
    }

    /// 附加到一个**已在运行**且开了回环调试端口的浏览器实例（不拥有其生命周期）。
    ///
    /// 用于复用外部已启动的受管实例；关闭连接时只断开 WebSocket，不终止该进程。
    ///
    /// # 错误
    /// 发现层不可达或 WebSocket 握手失败时返回对应错误，不替用户拉起进程。
    pub async fn attach(port: u16) -> CdpResult<Self> {
        Self::connect(port, None).await
    }

    /// 共用连接装配：发现 → WS → I/O 任务。`child` 仅 `launch` 路径在 spawn 后由调用方语义持有；
    /// 为统一附加/重连路径，进程所有权经 [`Self::adopt_child`] 注入（见 reconnect）。
    async fn connect(port: u16, child: Option<Child>) -> CdpResult<Self> {
        let version = wait_for_discovery(port).await?;
        let (frame_tx, frame_rx) = mpsc::channel::<String>(FRAME_CHANNEL_CAPACITY);
        let (io_shutdown, shutdown_rx) = oneshot::channel::<()>();
        let transport = ChannelTransport {
            writer: frame_tx,
            port,
        };
        let session = Arc::new(Mutex::new(CdpSession::new(port, transport)));
        let pending: Arc<Mutex<HashMap<u64, PendingCall>>> = Arc::new(Mutex::new(HashMap::new()));

        let ws = open_websocket(port, &version.web_socket_debugger_url).await?;
        session.lock().await.mark_connected();

        let io_handle = spawn_io_task(
            ws,
            frame_rx,
            shutdown_rx,
            Arc::clone(&session),
            Arc::clone(&pending),
        );

        Ok(Self {
            port,
            child,
            session,
            pending,
            next_id: Arc::new(Mutex::new(1)),
            io_shutdown: Some(io_shutdown),
            io_handle: Some(io_handle),
            ws_url: version.web_socket_debugger_url,
        })
    }

    /// 连接是否已断（I/O 任务观察到 WS 关闭/浏览器退出后置位）。
    #[must_use]
    pub async fn is_disconnected(&self) -> bool {
        self.session.lock().await.is_disconnected()
    }

    /// 发送一条 CDP 命令并等待匹配 id 的响应，返回 `result`（CDP error 映射为 [`CdpError::RpcError`]）。
    ///
    /// 命令 id 在锁内分配并登记 oneshot，帧经状态机写出；响应由 I/O 任务回填。断连态立即失败关闭，
    /// 超时返回 [`CdpError::Timeout`] 并撤销在途登记。
    pub async fn send_command(
        &self,
        method: &str,
        params: Option<serde_json::Value>,
    ) -> CdpResult<serde_json::Value> {
        self.send_command_with_timeout(method, params, DEFAULT_COMMAND_TIMEOUT)
            .await
    }

    /// 带显式超时的命令往返（见 [`send_command`](Self::send_command)）。
    pub async fn send_command_with_timeout(
        &self,
        method: &str,
        params: Option<serde_json::Value>,
        timeout: Duration,
    ) -> CdpResult<serde_json::Value> {
        let (id, responder) = {
            let mut id_guard = self.next_id.lock().await;
            let id = *id_guard;
            *id_guard += 1;
            let (tx, rx) = oneshot::channel();
            self.pending.lock().await.insert(
                id,
                PendingCall {
                    method: method.to_string(),
                    responder: tx,
                },
            );
            (id, rx)
        };

        // 经状态机写出（受连接门禁约束，断连时这里直接失败）。
        if let Err(err) = self.session.lock().await.send_command(method, params) {
            self.pending.lock().await.remove(&id);
            return Err(err);
        }

        match tokio::time::timeout(timeout, responder).await {
            Ok(Ok(result)) => result,
            Ok(Err(_closed)) => {
                // I/O 任务已关闭 oneshot（连接断开时统一失败关闭）。
                self.pending.lock().await.remove(&id);
                Err(CdpError::Disconnected {
                    port: self.port,
                    detail: format!("command {method} dropped: connection closed before response"),
                })
            }
            Err(_elapsed) => {
                self.pending.lock().await.remove(&id);
                Err(CdpError::Timeout {
                    port: self.port,
                    method: method.to_string(),
                })
            }
        }
    }

    /// 取走并清空已排队的浏览器事件（method, params），一轮动作结束后消费。
    pub async fn drain_events(&self) -> Vec<(String, serde_json::Value)> {
        self.session.lock().await.drain_events()
    }

    /// 列出当前页面 target（经 `/json/list` 发现层，不占用 WebSocket 命令 id）。
    ///
    /// # 错误
    /// 发现层不可达时返回 [`CdpError::Discovery`]。
    pub async fn list_page_targets(&self) -> CdpResult<Vec<TargetInfo>> {
        let targets = fetch_targets(self.port).await?;
        Ok(page_targets(targets))
    }

    /// 在同一浏览器进程上重建 WebSocket 连接（崩溃/断连恢复）。
    ///
    /// 重新发现浏览器级 WS 地址（旧地址 uuid 可能已失效），停掉旧 I/O 任务、失败关闭其在途命令，
    /// 再以新通道替换状态机传输并恢复连接门禁。命令 id 不复位，避免新旧响应混淆。
    ///
    /// # 错误
    /// 浏览器进程本身已退出（发现层持续不可达）时返回 [`CdpError::Discovery`]，不做无限重试。
    pub async fn reconnect(&mut self) -> CdpResult<()> {
        // 先确认发现层可达，拿到新的 WS 地址（进程若已退出这里失败关闭）。
        let version = wait_for_discovery(self.port).await?;

        // 停旧 I/O 任务并失败关闭旧在途命令。
        self.teardown_io().await;

        let (frame_tx, frame_rx) = mpsc::channel::<String>(FRAME_CHANNEL_CAPACITY);
        let (io_shutdown, shutdown_rx) = oneshot::channel::<()>();
        let transport = ChannelTransport {
            writer: frame_tx.clone(),
            port: self.port,
        };
        let ws = open_websocket(self.port, &version.web_socket_debugger_url).await?;

        {
            let mut guard = self.session.lock().await;
            guard.mark_disconnected();
            guard.replace_transport(transport);
            guard.mark_connected();
        }

        let io_handle = spawn_io_task(
            ws,
            frame_rx,
            shutdown_rx,
            Arc::clone(&self.session),
            Arc::clone(&self.pending),
        );

        self.io_shutdown = Some(io_shutdown);
        self.io_handle = Some(io_handle);
        self.ws_url = version.web_socket_debugger_url;
        Ok(())
    }

    /// 停掉并 join 当前 I/O 任务，把所有未决命令 oneshot 失败关闭。
    async fn teardown_io(&mut self) {
        if let Some(signal) = self.io_shutdown.take() {
            let _ = signal.send(());
        }
        if let Some(handle) = self.io_handle.take() {
            let _ = handle.await;
        }
        // 连接关闭：在途命令统一失败关闭，状态机置断连。
        self.pending.lock().await.clear();
        self.session.lock().await.mark_disconnected();
    }

    /// 关闭连接：停 I/O 任务；仅当 Merak 拥有该进程时才等待其退出，附加模式不断用户进程。
    ///
    /// # 错误
    /// 受管子进程等待失败返回 [`CdpError::Io`]；`kill_on_drop(true)` 保证 drop 兜底回收。
    pub async fn shutdown(mut self) -> CdpResult<()> {
        self.teardown_io().await;
        if let Some(mut child) = self.child.take() {
            // 浏览器经关闭流程终止可能非零退出；连接已正常收口，不据退出码报错。
            let _ = child.wait().await;
        }
        Ok(())
    }
}

/// 把真实 WebSocket 宿主适配为 M2S15 动作执行器的命令端口（M2S15）。
///
/// 动作执行器（[`super::action::BrowserActionExecutor`]）只依赖 [`BrowserActionChannel`] 抽象，
/// 这里把每条动作命令经既有的带超时往返（[`CdpBrowserHost::send_command`]）下发到浏览器，
/// 复用同一套在途表、断连门禁与稳定错误码，不另开 WebSocket 通道。
#[async_trait::async_trait]
impl BrowserActionChannel for CdpBrowserHost {
    async fn command(
        &self,
        method: &str,
        params: Option<serde_json::Value>,
    ) -> CdpResult<serde_json::Value> {
        self.send_command(method, params).await
    }
}

/// 轮询发现层直到 `/json/version` 可达或超时（指数退避，封顶 500ms）。
async fn wait_for_discovery(port: u16) -> CdpResult<BrowserVersion> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(DISCOVERY_TIMEOUT_MS);
    let mut backoff = Duration::from_millis(DISCOVERY_BACKOFF_START_MS);
    let cap = Duration::from_millis(500);
    let mut last_err: Option<CdpError> = None;
    loop {
        match fetch_browser_version(port).await {
            Ok(version) => return Ok(version),
            Err(err) => {
                if tokio::time::Instant::now() >= deadline {
                    return Err(last_err.unwrap_or(err));
                }
                last_err = Some(err);
                tokio::time::sleep(backoff).await;
                backoff = std::cmp::min(backoff * 2, cap);
            }
        }
    }
}

/// 在预连接的回环 TCP 流上做 WebSocket 握手（不启用 TLS，规避 url/idna 依赖链，见 ADR-0065）。
async fn open_websocket(port: u16, ws_url: &str) -> CdpResult<WebSocketStream<TcpStream>> {
    let address = format!("127.0.0.1:{port}");
    let tcp = tokio::time::timeout(WS_CONNECT_TIMEOUT, TcpStream::connect(&address))
        .await
        .map_err(|_| CdpError::Io {
            port,
            detail: "TCP connect to loopback debug port timed out".to_string(),
        })?
        .map_err(|e| CdpError::Io {
            port,
            detail: format!("TCP connect to {address} failed: {e}"),
        })?;
    let (ws, _response) = client_async(ws_url, tcp).await.map_err(|e| CdpError::Io {
        port,
        detail: format!("WebSocket handshake with {ws_url} failed: {e}"),
    })?;
    Ok(ws)
}

/// 唯一 I/O 任务：select 出站帧发送与入站帧接收，连接关闭即收口在途命令并标记断连。
fn spawn_io_task(
    ws: WebSocketStream<TcpStream>,
    mut frame_rx: mpsc::Receiver<String>,
    mut shutdown: oneshot::Receiver<()>,
    session: Arc<Mutex<CdpSession<ChannelTransport>>>,
    pending: Arc<Mutex<HashMap<u64, PendingCall>>>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut ws = ws;
        loop {
            tokio::select! {
                // 显式停止：优雅退出（shutdown/reconnect 主路径）。
                _ = &mut shutdown => break,
                // 出站帧：转发到 WebSocket。
                maybe_frame = frame_rx.recv() => {
                    match maybe_frame {
                        Some(frame) => {
                            if ws.send(WsMessage::Text(frame.into())).await.is_err() {
                                break;
                            }
                        }
                        // 所有 sender 关闭：自然收口。
                        None => break,
                    }
                }
                // 入站帧：分类后驱动状态机 / 回填在途命令。
                message = ws.next() => {
                    match message {
                        Some(Ok(WsMessage::Text(text))) => {
                            handle_incoming_frame(&text, &session, &pending).await;
                        }
                        Some(Ok(WsMessage::Binary(_))) => {
                            // CDP 仅用文本 JSON；收到二进制帧属协议异常，失败关闭连接。
                            // 先把 port 取成 Copy 的 u16：tracing 宏内联 .await 会让非 Send 的
                            // format_args 借用跨 await，破坏 tokio::spawn 的 Send 约束。
                            let port = session.lock().await.port();
                            tracing::warn!(port, "CDP received unexpected binary frame, closing");
                            break;
                        }
                        // Ping/Pong/Frame 由 tungstenite 自动处理；Close 走 None/Err 分支。
                        Some(Ok(_)) => {}
                        Some(Err(_)) | None => break, // 连接关闭/协议错误：退出并收口。
                    }
                }
            }
        }
        // 收口：标记断连并把所有在途命令 oneshot 失败关闭，避免调用方永久挂起。
        let port = session.lock().await.port();
        session.lock().await.mark_disconnected();
        let mut pending = pending.lock().await;
        for (_, call) in pending.drain() {
            let _ = call.responder.send(Err(CdpError::Disconnected {
                port,
                detail: format!("connection closed while awaiting {}", call.method),
            }));
        }
    })
}

/// 处理一条入站文本帧：事件入状态机队列；响应按 id 回填在途命令的 oneshot。
async fn handle_incoming_frame(
    frame: &str,
    session: &Arc<Mutex<CdpSession<ChannelTransport>>>,
    pending: &Arc<Mutex<HashMap<u64, PendingCall>>>,
) {
    let port = session.lock().await.port();
    let classified = match classify_frame(port, frame) {
        Ok(message) => message,
        // 单帧坏数据不杀连接：记录并忽略，后续帧继续处理（对齐 ACP 读任务纪律）。
        Err(err) => {
            tracing::warn!(%err, "CDP dropped unparseable frame");
            return;
        }
    };
    match classified {
        IncomingMessage::Event { .. } => {
            // 事件经状态机入队（handle_frame 对事件返回 Null 并保留 method/params）。
            let _ = session.lock().await.handle_frame(frame);
        }
        IncomingMessage::Response { id, raw } => {
            if let Some(call) = pending.lock().await.remove(&id) {
                let result = extract_result(port, &call.method, &raw);
                let _ = call.responder.send(result);
            } else {
                // 迟到/重连后的无主响应：交状态机判 unmatched（不静默吞，便于观测协议错乱）。
                let _ = session.lock().await.handle_frame(frame);
            }
        }
    }
}

/// 受管浏览器独立 profile 的目录约定（纳入应用数据区，可整体清理）。
#[must_use]
pub fn managed_profile_dir(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("browser-profile")
}
