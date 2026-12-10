// SPDX-License-Identifier: MIT

//! 执行器端口与取消门（M2S7）。
//!
//! [`AgentExecutor`] 把「跑一个 run」抽象成端口：生产侧由 ACP 适配器实现（M2S6 的
//! `TokioAcpHost` 桥接，后续 Story 接线），测试侧用脚本化 mock 驱动，使编排器纯逻辑
//! 可离线单测、与真实子进程/网络完全解耦。
//!
//! 取消传播不用 tokio-util 的 `CancellationToken`（本仓 tokio-util 只开 `io` feature，
//! 为零新依赖/零 feature 变更），改用 tokio 已有的 `watch::channel(bool)` 自建
//! [`CancelGate`]：一次 `cancel` 广播，所有 clone 持有者经 `is_cancelled` 或 `select!`
//! 立即观察到，语义等价且 `Send + Clone`。

use async_trait::async_trait;
use tokio::sync::watch;

use super::types::{RunOutput, RunRequest};

/// 执行器连「失败结果」都无法正常构造时的兜底错误（per-run，不上升为 fan-out 级
/// [`super::error::OrchestrError`]）。编排器把它与 `Ok(RunOutput::Err)` 一样按本 run
/// 失败聚合，绝不向其它 run 扩散。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutorError {
    /// 稳定错误码（执行器自定义，如 `acp.spawn_failed`）。
    pub code: String,
    /// 不含密钥的人类可读说明。
    pub message: String,
}

impl ExecutorError {
    /// 构造一个执行器兜底错误。
    #[must_use]
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

/// 取消门：一次取消，所有派生句柄可见。
///
/// 内部是 `watch<bool>`，`true` 表示已请求取消。句柄廉价 clone，可移动进任意 tokio 任务；
/// 所有派生句柄共享同一个信号，drop 全部接收端不影响仍持有的其它句柄。
#[derive(Clone)]
pub struct CancelGate {
    rx: watch::Receiver<bool>,
}

impl CancelGate {
    /// 创建一对（取消器，监听句柄）。调用方持有 [`Canceller`] 触发，把 [`CancelGate`]
    /// 的 clone 分发给各 run 任务。
    #[must_use]
    pub fn pair() -> (Canceller, CancelGate) {
        let (tx, rx) = watch::channel(false);
        (Canceller { tx }, CancelGate { rx })
    }

    /// 是否已请求取消（读取当前快照，不阻塞）。
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        *self.rx.borrow()
    }

    /// 挂起直到取消发生；若已取消则立即返回。供执行体在长任务里 `select!` 抢占。
    pub async fn cancelled(&self) {
        let mut rx = self.rx.clone();
        if *rx.borrow_and_update() {
            return;
        }
        // changed() 在已取消或发送端 drop 时返回；本设计发送端与编排器同生命周期，
        // 发送端 drop 也等价于「不再需要结果」，按取消处理。
        let _ = rx.changed().await;
    }
}

impl std::fmt::Debug for CancelGate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CancelGate")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

/// 取消器：与 [`CancelGate`] 配对，调用 [`Canceller::cancel`] 广播取消。
#[derive(Clone)]
pub struct Canceller {
    tx: watch::Sender<bool>,
}

impl Canceller {
    /// 广播取消（幂等：重复调用无副作用）。
    pub fn cancel(&self) {
        // send 仅在无接收端时报错；接收端全 drop 意味着无人需取消，忽略即可。
        let _ = self.tx.send(true);
    }

    /// 是否已被取消（诊断/测试用）。
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        *self.tx.borrow()
    }
}

impl std::fmt::Debug for Canceller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Canceller")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

/// 执行器端口：把一个 [`RunRequest`] 跑到产出 [`RunOutput`]。
///
/// 实现必须：
/// - 是 `Send + Sync`，以便同一个执行器被多个并发 run 任务共享（`&self`）；
/// - 尊重 `cancel`：在取消信号到达后尽快停止并返回（编排器据此落 `Cancelled` 终态）；
/// - 把执行失败收敛成 `Ok(RunOutput::Err { .. })` 而非 `Err`，让单 run 失败可被隔离聚合；
///   仅当连「失败结果」都无法构造时才返回 `Err([`ExecutorError`])`（编排器同样按该 run
///   失败处理，不扩散）。
#[async_trait]
pub trait AgentExecutor: Send + Sync {
    /// 执行单个 run。`cancel` 是本 run 专属的取消监听句柄（整批取消时与其它 run 同时触发）。
    async fn execute(
        &self,
        request: &RunRequest,
        cancel: &CancelGate,
    ) -> Result<RunOutput, ExecutorError>;
}

#[cfg(test)]
pub(crate) mod mocks {
    //! 测试用脚本化执行器：按 run_id 查表决定成功/失败/挂起，并用受控延迟制造真实并发交错。
    //! 仅编译进 test，不进生产产物。
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use async_trait::async_trait;
    use tokio::sync::Mutex;

    use super::*;

    /// 单个 mock run 的脚本。
    #[derive(Clone)]
    pub(crate) enum Script {
        /// 延迟后成功，产出给定文本。
        Succeed { delay: Duration, output: String },
        /// 延迟后失败，带稳定码与消息。
        Fail {
            delay: Duration,
            code: String,
            message: String,
        },
        /// 一直挂起直到取消（用于取消传播测试）。
        Hang,
    }

    /// 脚本化执行器：记录并发峰值，供编排器单测断言并发上限与隔离。
    pub(crate) struct ScriptedExecutor {
        scripts: Mutex<HashMap<String, Script>>,
        /// 当前正在执行的 run 数（观测并发上限）。
        in_flight: Arc<AtomicUsize>,
        /// 历史峰值并发。
        peak: Arc<AtomicUsize>,
    }

    impl ScriptedExecutor {
        pub(crate) fn new(scripts: impl IntoIterator<Item = (impl Into<String>, Script)>) -> Self {
            let map = scripts
                .into_iter()
                .map(|(id, script)| (id.into(), script))
                .collect();
            Self {
                scripts: Mutex::new(map),
                in_flight: Arc::new(AtomicUsize::new(0)),
                peak: Arc::new(AtomicUsize::new(0)),
            }
        }

        pub(crate) fn peak_concurrency(&self) -> usize {
            self.peak.load(Ordering::SeqCst)
        }

        async fn enter(&self) {
            let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            // 更新峰值（CAS 循环避免与并发 enter 竞争丢更新）。
            let mut peak = self.peak.load(Ordering::SeqCst);
            while now > peak {
                match self
                    .peak
                    .compare_exchange(peak, now, Ordering::SeqCst, Ordering::SeqCst)
                {
                    Ok(_) => break,
                    Err(actual) => peak = actual,
                }
            }
        }

        fn leave(&self) {
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
        }
    }

    #[async_trait]
    impl AgentExecutor for ScriptedExecutor {
        async fn execute(
            &self,
            request: &RunRequest,
            cancel: &CancelGate,
        ) -> Result<RunOutput, ExecutorError> {
            let script = {
                let guard = self.scripts.lock().await;
                guard.get(&request.run_id).cloned()
            };
            self.enter().await;
            let result = async {
                match script.unwrap_or(Script::Succeed {
                    delay: Duration::from_millis(1),
                    output: "default".into(),
                }) {
                    Script::Succeed { delay, output } => {
                        tokio::select! {
                            _ = tokio::time::sleep(delay) => RunOutput::Ok { output },
                            _ = cancel.cancelled() => RunOutput::Err {
                                code: "orchestr.cancelled".into(),
                                message: "run cancelled before completion".into(),
                            },
                        }
                    }
                    Script::Fail {
                        delay,
                        code,
                        message,
                    } => {
                        tokio::select! {
                            _ = tokio::time::sleep(delay) => RunOutput::Err { code, message },
                            _ = cancel.cancelled() => RunOutput::Err {
                                code: "orchestr.cancelled".into(),
                                message: "run cancelled before failure".into(),
                            },
                        }
                    }
                    Script::Hang => {
                        // 不设超时地等取消，验证取消信号能精确唤醒。
                        cancel.cancelled().await;
                        RunOutput::Err {
                            code: "orchestr.cancelled".into(),
                            message: "hanging run cancelled".into(),
                        }
                    }
                }
            }
            .await;
            self.leave();
            Ok(result)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn cancel_gate_broadcasts_to_all_clones_and_is_idempotent() {
        let (canceller, gate) = CancelGate::pair();
        let g1 = gate.clone();
        let g2 = gate.clone();
        assert!(!gate.is_cancelled());

        canceller.cancel();
        assert!(gate.is_cancelled());
        assert!(g1.is_cancelled());
        assert!(g2.is_cancelled());

        // 幂等：重复取消不 panic、状态不变。
        canceller.cancel();
        assert!(canceller.is_cancelled());

        // cancelled() 在已取消状态立即返回（不会挂起）。
        tokio::time::timeout(Duration::from_millis(50), gate.cancelled())
            .await
            .expect("cancelled() resolves immediately after cancel");
    }

    #[tokio::test]
    async fn cancel_gate_cancelled_awaits_until_signal() {
        let (canceller, gate) = CancelGate::pair();
        let waiter = tokio::spawn(async move {
            gate.cancelled().await;
            true
        });
        // 给协程机会挂起。
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!waiter.is_finished());
        canceller.cancel();
        let fired = tokio::time::timeout(Duration::from_millis(100), waiter)
            .await
            .expect("waiter finishes")
            .expect("join");
        assert!(fired);
    }
}
