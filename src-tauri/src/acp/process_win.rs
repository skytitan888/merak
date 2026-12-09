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
use tokio::sync::{mpsc, Mutex};

use super::approval::PermissionService;
use super::error::{AcpRuntimeError, AcpRuntimeResult};
use super::session::AcpSession;
use super::spec::AgentLaunchSpec;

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
    /// # 错误
    /// 进程创建失败返回 [`AcpRuntimeError::Spawn`]；管道缺失按 IO 错误处理。
    pub async fn spawn(
        spec: &AgentLaunchSpec,
        permission: Option<Arc<PermissionService>>,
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
        let transport = ChannelTransport {
            writer: write_tx.clone(),
            agent_id: spec.agent_id.clone(),
        };
        let session = Arc::new(Mutex::new(AcpSession::new(
            spec.agent_id.clone(),
            transport,
        )));

        spawn_writer(write_rx, stdin);
        spawn_reader(stdout, Arc::clone(&session), permission);

        Ok(Self {
            agent_id: spec.agent_id.clone(),
            child,
            session,
            write_tx,
        })
    }

    /// 传输是否已断（子进程 stdout EOF/致命 IO 后由读任务置位）。
    ///
    /// 只暴露布尔健康状态，不泄漏携带私有 `ChannelTransport` 的状态机泛型；
    /// 上层 IPC 的完整驱动 API（握手/会话/prompt）在后续 Story 用类型擦除封装。
    #[must_use]
    pub async fn is_disconnected(&self) -> bool {
        self.session.lock().await.is_disconnected()
    }

    /// 优雅关闭：关闭写通道（子进程 stdin 收 EOF、写任务结束）并等待子进程退出。
    ///
    /// # 错误
    /// 等待失败或子进程非零退出返回对应错误；`kill_on_drop(true)` 保证 drop 兜底回收。
    pub async fn shutdown(mut self) -> AcpRuntimeResult<()> {
        // 显式 drop sender：关闭 mpsc 后 spawn_writer 循环结束，stdin 随 ChildStdin drop 关闭。
        drop(self.write_tx);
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

/// 后台写任务：逐行写入子进程 stdin，通道关闭即结束。
fn spawn_writer(mut rx: mpsc::Receiver<String>, mut stdin: ChildStdin) {
    tokio::spawn(async move {
        while let Some(line) = rx.recv().await {
            if stdin.write_all(line.as_bytes()).await.is_err() {
                break;
            }
            let _ = stdin.flush().await;
        }
    });
}

/// 后台读任务：按行读 stdout，每行喂入共享状态机；读到 EOF/错误即终止并标记断连。
///
/// 反向权限请求（`session/request_permission`）由状态机入队，读任务在**状态机锁外**排空：
/// 人工裁决可能长时间 await，锁只覆盖极短的 drain/回写，绝不阻塞后续帧解析。无权限服务时
/// 这些请求失败关闭（默认拒绝响应），避免 agent 永久挂起或被静默放行。
fn spawn_reader(
    stdout: ChildStdout,
    session: Arc<Mutex<AcpSession<ChannelTransport>>>,
    permission: Option<Arc<PermissionService>>,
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
                    // 1. 极短锁内喂帧；反向权限请求仅入队，不做任何可能 await 人工的工作。
                    let pending = {
                        let mut guard = session.lock().await;
                        // 协议解析错误不杀读循环：单行坏数据吞掉并继续，错误可由调用方观测。
                        let _ = guard.handle_line(trimmed);
                        guard.drain_permission_requests()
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
                }
                Err(_) => break,
            }
        }
        // EOF/致命 IO：标记传输已断，使在途/新请求失败关闭，而非向死管道静默写入。
        session.lock().await.mark_disconnected();
    });
}
