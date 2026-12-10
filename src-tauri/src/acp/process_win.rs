// SPDX-License-Identifier: MIT

//! Windows 上基于 tokio 子进程的 ACP 宿主（M2S2）。
//!
//! 职责边界：
//! - 本模块只做**进程托管与字节 I/O**：拉起 CLI、stdin 按行写、stdout 按行读，
//!   把每行交给平台无关的 [`AcpSession`] 状态机；不实现协议语义。
//! - 协议状态机（握手门禁、在途表、通知收集）在 `session.rs`，纯逻辑、可离线单测。
//!
//! 任务模型：一个写任务消费 mpsc 通道写入子进程 stdin；读任务用 `BufReader` 按行
//! 拉 stdout 并喂入共享状态机。子进程退出/管道关闭后，未完成请求得到
//! [`AcpRuntimeError::Disconnected`]，失败关闭，不做静默重连（重连策略属后续 Story）。

use std::collections::BTreeMap;
use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio::task::JoinHandle;

use super::approval::PermissionService;
use super::error::{AcpRuntimeError, AcpRuntimeResult};
use super::session::AcpSession;
use super::spec::AgentLaunchSpec;
use super::timeline::AcpTimelineBridge;
use crate::core::timeline::TimelineEmitter;
use agent_client_protocol::v1::schema::{
    ContentBlock, LoadSessionRequest, NewSessionRequest, PromptRequest,
};

/// 写通道容量：背压上限，防止上游无限缓冲。
const WRITE_CHANNEL_CAPACITY: usize = 64;

/// 供状态机在 async 外壳内使用的同步传输：把行转发到 mpsc 写通道。
struct ChannelTransport {
    writer: mpsc::Sender<String>,
    agent_id: String,
}

impl super::session::AcpTransport for ChannelTransport {
    fn write_line(&mut self, line: &str) -> AcpRuntimeResult<()> {
        self.writer
            .try_send(line.to_string())
            .map_err(|e| AcpRuntimeError::Disconnected {
                agent_id: self.agent_id.clone(),
                detail: format!("stdin writer closed: {e}"),
            })
    }
}

/// 一个运行中的 ACP agent 子进程及其协议状态机。
pub struct TokioAcpHost {
    agent_id: String,
    child: Child,
    session: Arc<Mutex<AcpSession<ChannelTransport>>>,
    write_tx: mpsc::Sender<String>,
    /// 显式停止写任务的信号。
    ///
    /// `write_tx` 同时被 [`ChannelTransport`]（存活在读任务的 Arc 状态机里）clone 一份，
    /// 因此仅 drop host 自己的 sender 无法让 mpsc 关闭；优雅退出必须经此信号通知写任务结束，
    /// 进而 drop `ChildStdin`，子进程 stdin 才会收到 EOF。
    writer_shutdown: Option<oneshot::Sender<()>>,
    /// 写任务句柄，关闭时 await 其退出，确保 stdin 已先于 `child.wait()` 关闭。
    writer_handle: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for TokioAcpHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokioAcpHost")
            .field("agent_id", &self.agent_id)
            .finish_non_exhaustive()
    }
}

impl TokioAcpHost {
    /// 按规格拉起子进程并装配读写任务与状态机。
    ///
    /// `permission` 提供 `session/request_permission` 的策略裁决、人工通道与审计闭环。
    /// 传 `None` 时反向权限请求失败关闭（默认拒绝），保证无安全装配时绝不静默放行——
    /// 生产装配（M2S6）始终注入真实 [`PermissionService`]。
    ///
    /// `timeline` 提供 `sessionUpdate` → timeline 节点的投影出口。传 `None` 时通知仍由
    /// 状态机收集但不投影（测试/无 timeline 装配）；生产装配注入共享 [`TimelineEmitter`]，
    /// 读任务在状态机锁外经 [`AcpTimelineBridge`] 消费，避免持锁做发射。
    ///
    /// # 错误
    /// 进程创建失败返回 [`AcpRuntimeError::Spawn`]；管道缺失按 IO 错误处理。
    pub async fn spawn(
        spec: &AgentLaunchSpec,
        permission: Option<Arc<PermissionService>>,
        timeline: Option<Arc<TimelineEmitter>>,
    ) -> AcpRuntimeResult<Self> {
        let mut command = Command::new(&spec.command);
        command.args(&spec.args);
        if let Some(cwd) = &spec.cwd {
            command.current_dir(cwd);
        }
        apply_env(&mut command, &spec.env);
        command.stdin(std::process::Stdio::piped());
        command.stdout(std::process::Stdio::piped());
        // stderr 不参与协议，丢弃避免管道缓冲写满阻塞子进程（对齐 mcp/stdio.rs）。
        command.stderr(std::process::Stdio::null());
        command.kill_on_drop(true);

        let mut child = command.spawn().map_err(|e| AcpRuntimeError::Spawn {
            agent_id: spec.agent_id.clone(),
            detail: format!("spawn {} failed: {e}", spec.command),
        })?;

        let stdin = child.stdin.take().ok_or_else(|| AcpRuntimeError::Io {
            agent_id: spec.agent_id.clone(),
            detail: "child stdin pipe unavailable".to_string(),
        })?;
        let stdout = child.stdout.take().ok_or_else(|| AcpRuntimeError::Io {
            agent_id: spec.agent_id.clone(),
            detail: "child stdout pipe unavailable".to_string(),
        })?;

        let (write_tx, write_rx) = mpsc::channel::<String>(WRITE_CHANNEL_CAPACITY);
        let (writer_shutdown, shutdown_rx) = oneshot::channel::<()>();
        let transport = ChannelTransport {
            writer: write_tx.clone(),
            agent_id: spec.agent_id.clone(),
        };
        let session = Arc::new(Mutex::new(AcpSession::new(
            spec.agent_id.clone(),
            transport,
        )));

        let writer_handle = spawn_writer(write_rx, stdin, shutdown_rx);
        // 桥接器有状态（upsert 句柄/分片聚合），在读任务整个生命周期内只构造一次并 move 进去；
        // None 时读任务只收集通知不投影，保持无 timeline 装配的测试路径。
        let bridge = timeline.map(AcpTimelineBridge::new);
        spawn_reader(stdout, Arc::clone(&session), permission, bridge);

        Ok(Self {
            agent_id: spec.agent_id.clone(),
            child,
            session,
            write_tx,
            writer_shutdown: Some(writer_shutdown),
            writer_handle: Some(writer_handle),
        })
    }

    /// 传输是否已断（子进程 stdout EOF/致命 IO 后由读任务置位）。
    ///
    /// 只暴露布尔健康状态，不泄漏携带私有 `ChannelTransport` 的状态机泛型；
    /// 上层 IPC 经下列类型擦除的驱动方法操作会话，不直接接触传输类型。
    #[must_use]
    pub async fn is_disconnected(&self) -> bool {
        self.session.lock().await.is_disconnected()
    }

    /// 等待 `initialize` 握手完成（状态机进入 [`HandshakeState::Ready`]）。
    ///
    /// [`Self::initialize`] 只负责发出请求，对端响应由后台读任务异步喂回状态机并置位
    /// `Ready`；调用方在建会话/发提示前必须经本方法确认握手收口，否则会撞
    /// [`AcpRuntimeError::NotInitialized`]。轮询期间若子进程退出/管道断开则失败关闭，
    /// 超过 `timeout` 仍未就绪返回超时错误，绝不无限等待。
    pub async fn wait_until_ready(&self, timeout: std::time::Duration) -> AcpRuntimeResult<()> {
        use super::session::HandshakeState;
        let step = std::time::Duration::from_millis(10);
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            {
                let guard = self.session.lock().await;
                if guard.handshake_state() == HandshakeState::Ready {
                    return Ok(());
                }
                if guard.is_disconnected() {
                    return Err(AcpRuntimeError::Disconnected {
                        agent_id: self.agent_id.clone(),
                        detail: "agent disconnected before initialize handshake completed"
                            .to_string(),
                    });
                }
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(AcpRuntimeError::Timeout {
                    agent_id: self.agent_id.clone(),
                    method: "initialize".to_string(),
                });
            }
            tokio::time::sleep(step).await;
        }
    }

    /// 等待 `session/new`（或 `session/load`）响应被读任务处理、状态机拿到会话 id。
    ///
    /// [`Self::new_session`] / [`Self::load_session`] 只发请求，会话 id 在对端响应经后台
    /// 读任务喂回后才写入状态机；调用方在 [`Self::prompt`] 前必须经本方法确认会话已建立，
    /// 否则 prompt 因无会话 id 返回协议错误。断连失败关闭，超时返回错误，绝不无限等待。
    pub async fn wait_for_session(&self, timeout: std::time::Duration) -> AcpRuntimeResult<()> {
        let step = std::time::Duration::from_millis(10);
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            {
                let guard = self.session.lock().await;
                if guard.session_id().is_some() {
                    return Ok(());
                }
                if guard.is_disconnected() {
                    return Err(AcpRuntimeError::Disconnected {
                        agent_id: self.agent_id.clone(),
                        detail: "agent disconnected before a session was established".to_string(),
                    });
                }
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(AcpRuntimeError::Timeout {
                    agent_id: self.agent_id.clone(),
                    method: "session/new".to_string(),
                });
            }
            tokio::time::sleep(step).await;
        }
    }

    /// 发送 `initialize` 握手请求，返回 JSON-RPC id。
    ///
    /// 仅在未握手状态可调；重复调用由状态机返回协议错误（失败关闭）。
    pub async fn initialize(&self) -> AcpRuntimeResult<i64> {
        self.session.lock().await.initialize()
    }

    /// 发送 `session/new` 建立会话，返回 JSON-RPC id。
    ///
    /// 必须先完成握手，否则状态机返回 [`AcpRuntimeError::NotInitialized`]。
    pub async fn new_session(&self, mcp_path: std::path::PathBuf) -> AcpRuntimeResult<i64> {
        self.session
            .lock()
            .await
            .new_session(NewSessionRequest::new(mcp_path))
    }

    /// 发送 `session/load` 恢复历史会话，返回 JSON-RPC id。
    pub async fn load_session(&self, request: LoadSessionRequest) -> AcpRuntimeResult<i64> {
        self.session.lock().await.load_session(request)
    }

    /// 在当前会话上发送 `session/prompt`，返回 JSON-RPC id。
    ///
    /// 要求已握手且已建立会话 id；对端的流式 `sessionUpdate` 由读任务投影 timeline，
    /// 响应本身经状态机在途表收口。
    pub async fn prompt(&self, blocks: Vec<ContentBlock>) -> AcpRuntimeResult<i64> {
        let session_id = {
            let guard = self.session.lock().await;
            guard
                .session_id()
                .cloned()
                .ok_or_else(|| AcpRuntimeError::Protocol {
                    agent_id: self.agent_id.clone(),
                    detail: "prompt requires an established session id".to_string(),
                })?
        };
        // SessionId 只实现 From<&str/String/Arc<str>>（无 From<&SessionId>），且 Into 按值
        // 转换需 owned；内部是 Arc<str>，clone 句柄（廉价）转出，避免借用活不过请求构造。
        self.session
            .lock()
            .await
            .prompt(PromptRequest::new(session_id.0, blocks))
    }

    /// 取走并清空已收集、尚未经桥接器投影之外的原始通知（诊断/测试用）。
    ///
    /// 生产路径的通知由读任务实时经 [`AcpTimelineBridge`] 投影；本方法保留对状态机
    /// 通知缓冲的显式排空能力，防止无 timeline 装配时缓冲无限增长。
    pub async fn drain_updates(
        &self,
    ) -> Vec<agent_client_protocol::v1::schema::SessionNotification> {
        self.session.lock().await.drain_updates()
    }

    /// 优雅关闭：停写任务并关闭子进程 stdin（令其读到 EOF 退出），再等待退出。
    ///
    /// 不能只 drop `write_tx`：它被 [`ChannelTransport`] clone 后存活在读任务的 Arc 状态机里，
    /// mpsc 不会因此关闭，写任务会永久阻塞在 `recv`，`ChildStdin` 不 drop，子进程永远收不到 EOF。
    /// 改为显式 oneshot 通知写任务结束（其退出时 drop stdin），再 join 确保 stdin 已关、
    /// 最后 `child.wait()` 才可能返回。
    ///
    /// # 错误
    /// 等待失败或子进程非零退出返回对应错误；`kill_on_drop(true)` 保证 drop 兜底回收。
    pub async fn shutdown(mut self) -> AcpRuntimeResult<()> {
        // 先关 host 侧 sender，再发停止信号：停止后即使状态机侧 clone 仍在，写任务也不再等待。
        drop(self.write_tx);
        if let Some(signal) = self.writer_shutdown.take() {
            // 接收端已不在（写任务提前结束）属幂等，忽略 Err。
            let _ = signal.send(());
        }
        if let Some(handle) = self.writer_handle.take() {
            // 等写任务退出，确认 ChildStdin 已 drop（子进程 stdin 收到 EOF）。
            let _ = handle.await;
        }
        let status = self.child.wait().await.map_err(|e| AcpRuntimeError::Io {
            agent_id: self.agent_id.clone(),
            detail: format!("waiting for child exit: {e}"),
        })?;
        if !status.success() {
            return Err(AcpRuntimeError::Disconnected {
                agent_id: self.agent_id.clone(),
                detail: format!("agent exited with status {status}"),
            });
        }
        Ok(())
    }
}

/// 用全量 env 替换子进程环境（显式而非继承，避免泄漏宿主多余变量；密钥由上层合并入 env）。
fn apply_env(command: &mut Command, env: &BTreeMap<String, String>) {
    command.env_clear();
    for (key, value) in env {
        command.env(key, value);
    }
}

/// 后台写任务：逐行写入子进程 stdin。
///
/// 两个终止路径（任一触发即退出，退出时 drop `stdin`，子进程读到 EOF）：
/// - 所有 mpsc sender 都关闭（`rx.recv()` 返 `None`）；
/// - 收到 `shutdown` oneshot 信号（优雅退出的主路径——因为 transport 侧仍持有一份 sender，
///   单靠通道关闭在 host 存活期间不会发生）。
///
/// 优雅关闭时 `shutdown` 优先：host 在协议收口后才调用，此时通道已无待发帧，丢弃未收项安全。
fn spawn_writer(
    mut rx: mpsc::Receiver<String>,
    mut stdin: ChildStdin,
    mut shutdown: oneshot::Receiver<()>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::select! {
                maybe_line = rx.recv() => {
                    match maybe_line {
                        Some(line) => {
                            if stdin.write_all(line.as_bytes()).await.is_err() {
                                break;
                            }
                            let _ = stdin.flush().await;
                        }
                        // 所有 sender 关闭：自然收口。
                        None => break,
                    }
                }
                // 显式停止信号：优雅关闭，drop stdin 令子进程收 EOF。
                _ = &mut shutdown => break,
            }
        }
        // stdin 在此 drop（若上面是 write 失败 break，关闭管道同样通知子进程）。
    })
}

/// 后台读任务：按行读 stdout，每行喂入共享状态机；读到 EOF/错误即终止并标记断连。
///
/// 反向权限请求（`session/request_permission`）由状态机入队，读任务在**状态机锁外**排空：
/// 人工裁决可能长时间 await，锁只覆盖极短的 drain/回写，绝不阻塞后续帧解析。无权限服务时
/// 这些请求失败关闭（默认拒绝响应），避免 agent 永久挂起或被静默放行。
///
/// `sessionUpdate` 通知同样在锁内只做 drain、锁外交给 [`AcpTimelineBridge`] 投影成 timeline
/// 节点；桥接器是有状态聚合体，整个读任务只持有一个实例（由 `spawn` 构造后 move 进来），
/// `None` 时通知仅留状态机缓冲、不投影。
fn spawn_reader(
    stdout: ChildStdout,
    session: Arc<Mutex<AcpSession<ChannelTransport>>>,
    permission: Option<Arc<PermissionService>>,
    mut bridge: Option<AcpTimelineBridge>,
) {
    tokio::spawn(async move {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line).await {
                Ok(0) => break, // EOF：子进程关闭 stdout。
                Ok(_) => {
                    let trimmed = line.trim_end_matches(['\r', '\n']);
                    if trimmed.is_empty() {
                        continue;
                    }
                    // 1. 极短锁内喂帧；反向权限请求与更新通知仅入队/收集，不做任何可能 await 的工作。
                    let (pending, updates) = {
                        let mut guard = session.lock().await;
                        // 协议解析错误不杀读循环：单行坏数据吞掉并继续，错误可由调用方观测。
                        let _ = guard.handle_line(trimmed);
                        let pending = guard.drain_permission_requests();
                        // 有桥接器时取走通知投影；无桥接器时留在状态机缓冲，由上层显式 drain。
                        let updates = if bridge.is_some() {
                            guard.drain_updates()
                        } else {
                            Vec::new()
                        };
                        (pending, updates)
                    };

                    // 2. 锁外逐条裁决并回写（service.handle 内部 await 人工通道）。
                    for item in pending {
                        let result = match &permission {
                            Some(service) => service.handle(&item.request).await,
                            // 无安全装配：失败关闭，回 cancelled 让 agent 中止而非挂起。
                            None => super::approval::denied_response_value(),
                        };
                        let mut guard = session.lock().await;
                        let _ = guard.send_permission_response(&item.id, result);
                    }

                    // 3. 锁外把本批通知投影成 timeline 节点（发射可能落库/发总线，不持状态机锁）。
                    if let Some(bridge) = bridge.as_mut() {
                        bridge.handle_batch(&updates);
                    }
                }
                Err(_) => break,
            }
        }
        // EOF/致命 IO：标记传输已断，使在途/新请求失败关闭，而非向死管道静默写入。
        session.lock().await.mark_disconnected();
    });
}
