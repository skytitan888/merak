// SPDX-License-Identifier: MIT

//! 并行编排器核心（M2S7，平台无关纯逻辑）。
//!
//! [`Orchestrator`] 把一批 [`RunRequest`] fan-out 成 N 个并发 tokio 任务，职责边界：
//! - **并发上限**：[`tokio::sync::Semaphore`]，许可数即可配的 `max_concurrency`，超出的
//!   run 在取得许可前保持 queued，不占执行资源；
//! - **失败隔离**：每个 run 在独立任务里执行，执行错误/超时/panic 都只落该 run 的
//!   [`RunOutcome`]，绝不向上传播或拖垮兄弟任务；
//! - **取消传播**：传入的 [`CancelGate`] 同时分发给所有 run 任务与其执行器，一次取消广播，
//!   运行中的 run 抢占退出、排队中的 run 直接落 cancelled；
//! - **无共享可变竞争**：任务间不共享可变状态，各自产出不可变 [`RunOutcome`]，最后按计划
//!   顺序 join 聚合，结果顺序不依赖调度时序。
//!
//! 编排器自身不做 I/O、不依赖 ACP/子进程，全部经 [`AgentExecutor`] 端口，因此三平台离线
//! 单测即可覆盖调度、隔离与取消语义。

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::Semaphore;

use super::error::{OrchestrError, OrchestrResult};
use super::executor::{AgentExecutor, CancelGate};
use super::types::{OrchestrReport, RunOutcome, RunOutput, RunRequest, RunStatus};

/// 并行编排器：持有并发上限配置，可被多次复用来跑不同的 fan-out 计划。
#[derive(Debug, Clone, Copy)]
pub struct Orchestrator {
    /// 同时运行的 run 上限（>=1）。
    max_concurrency: usize,
}

impl Orchestrator {
    /// 构造编排器；`max_concurrency` 为 0 在首次运行时按
    /// [`OrchestrError::InvalidConcurrency`] 失败关闭。
    #[must_use]
    pub fn new(max_concurrency: usize) -> Self {
        Self { max_concurrency }
    }

    /// 当前并发上限。
    #[must_use]
    pub fn max_concurrency(&self) -> usize {
        self.max_concurrency
    }

    /// fan-out 一批 run，不接受外部取消（仍受每个 run 自身 timeout 约束）。
    ///
    /// 内部建一个 [`CancelGate`]，其 [`super::executor::Canceller`] 在整个执行期内保活
    /// （命名绑定不会提前 drop），因此不会触发「发送端 drop」的取消语义。
    pub async fn run<E: AgentExecutor + 'static>(
        &self,
        executor: Arc<E>,
        requests: Vec<RunRequest>,
    ) -> OrchestrResult<OrchestrReport> {
        let (_canceller, gate) = CancelGate::pair();
        self.run_with_cancel(executor, requests, &gate).await
    }

    /// fan-out 一批 run，并把外部取消门接入每个 run。
    ///
    /// 取消是协作式的：执行器通过 [`CancelGate`] 观察信号；编排器保证取消后终态一致归并为
    /// [`RunStatus::Cancelled`]（已在取消信号到达前拿到成功/失败终态的 run 保留原终态）。
    pub async fn run_with_cancel<E: AgentExecutor + 'static>(
        &self,
        executor: Arc<E>,
        requests: Vec<RunRequest>,
        gate: &CancelGate,
    ) -> OrchestrResult<OrchestrReport> {
        self.validate(&requests)?;

        // 预留 run_id 顺序：任务 panic 导致 JoinError 时按索引回填，保证聚合仍可定位到具体 run。
        let run_ids: Vec<String> = requests.iter().map(|r| r.run_id.clone()).collect();
        let semaphore = Arc::new(Semaphore::new(self.max_concurrency));

        // 按计划顺序 spawn，句柄顺序即结果顺序；join 时逐个 await 聚合，避免结果乱序。
        let mut handles = Vec::with_capacity(requests.len());
        for request in requests {
            let semaphore = Arc::clone(&semaphore);
            let executor = Arc::clone(&executor);
            let gate = gate.clone();
            handles.push(tokio::spawn(async move {
                run_one(request, semaphore, executor, gate).await
            }));
        }

        let mut outcomes = Vec::with_capacity(handles.len());
        for (index, handle) in handles.into_iter().enumerate() {
            // join 错误（任务 panic/runtime 关闭）也隔离为该 run 的失败，不影响其它 run 收集。
            let outcome = match handle.await {
                Ok(outcome) => outcome,
                Err(join_error) => RunOutcome {
                    run_id: run_ids
                        .get(index)
                        .cloned()
                        .unwrap_or_else(|| format!("run-index-{index}")),
                    status: RunStatus::Failed,
                    output: Some(RunOutput::Err {
                        code: "orchestr.join_error".into(),
                        message: join_error.to_string(),
                    }),
                    elapsed: Duration::ZERO,
                },
            };
            outcomes.push(outcome);
        }
        Ok(OrchestrReport { outcomes })
    }

    /// 计划级校验：整批 fan-out 的合法性前提，任一不满足立即失败关闭、不 spawn 任何任务。
    fn validate(&self, requests: &[RunRequest]) -> OrchestrResult<()> {
        if requests.is_empty() {
            return Err(OrchestrError::EmptyPlan);
        }
        if self.max_concurrency == 0 {
            return Err(OrchestrError::InvalidConcurrency);
        }
        let mut seen = HashSet::with_capacity(requests.len());
        for request in requests {
            if !seen.insert(request.run_id.clone()) {
                return Err(OrchestrError::DuplicateRunId {
                    run_id: request.run_id.clone(),
                });
            }
            if request.timeout.is_zero() {
                return Err(OrchestrError::InvalidTimeout {
                    run_id: request.run_id.clone(),
                });
            }
        }
        Ok(())
    }
}

/// 单个 run 的任务体：取得许可 → 取消/超时/执行三选一 → 归并完整终态。
///
/// 每个 select 臂都直接产出完整 [`RunOutcome`]（含真实执行产出或合成的稳定码），
/// 不在臂外二次回采，避免结果被 select 移动后丢失。
async fn run_one<E: AgentExecutor>(
    request: RunRequest,
    semaphore: Arc<Semaphore>,
    executor: Arc<E>,
    gate: CancelGate,
) -> RunOutcome {
    // 先把 select 后还要 move 的字段取出，避免 execution 借用 request 期间再 move 其字段。
    let run_id = request.run_id.clone();
    let timeout = request.timeout;

    // 排队阶段已取消：未取得许可前直接落 cancelled，elapsed 记 0（从未运行）。
    if gate.is_cancelled() {
        return cancelled_outcome(&run_id, Duration::ZERO, "run cancelled while queued");
    }

    // acquire 自身是可取消等待：与取消门 select，避免取消后仍排队占槽。
    let permit = {
        let acquire = semaphore.acquire_owned();
        tokio::pin!(acquire);
        tokio::select! {
            biased;
            _ = gate.cancelled() => {
                return cancelled_outcome(&run_id, Duration::ZERO, "run cancelled while queued");
            }
            permit = &mut acquire => match permit {
                Ok(permit) => permit,
                // 信号量关闭（runtime 关停等极端情况）：按本 run 失败隔离。
                Err(_) => {
                    return RunOutcome {
                        run_id,
                        status: RunStatus::Failed,
                        output: Some(RunOutput::Err {
                            code: "orchestr.semaphore_closed".into(),
                            message: "concurrency semaphore closed before run started".into(),
                        }),
                        elapsed: Duration::ZERO,
                    }
                }
            },
        }
    };

    // 取得许可瞬间再次检查取消（等待期间可能已触发）。
    if gate.is_cancelled() {
        return cancelled_outcome(&run_id, Duration::ZERO, "run cancelled while queued");
    }

    let started = Instant::now();
    let execution = executor.execute(&request, &gate);
    tokio::pin!(execution);

    // biased：取消与执行/超时同时就绪时确定性地让取消优先。
    let outcome = tokio::select! {
        biased;
        _ = gate.cancelled() => {
            cancelled_outcome(&run_id, started.elapsed(), "run cancelled before completion")
        }
        _ = tokio::time::sleep(timeout) => RunOutcome {
            run_id: run_id.clone(),
            status: RunStatus::Failed,
            output: Some(RunOutput::Err {
                code: "orchestr.timeout".into(),
                message: format!("run exceeded {}ms timeout", timeout.as_millis()),
            }),
            elapsed: started.elapsed(),
        },
        result = &mut execution => {
            let elapsed = started.elapsed();
            let (status, output) = match result {
                Ok(ok @ RunOutput::Ok { .. }) => (RunStatus::Succeeded, Some(ok)),
                Ok(err @ RunOutput::Err { .. }) => (RunStatus::Failed, Some(err)),
                Err(executor_error) => (
                    RunStatus::Failed,
                    Some(RunOutput::Err {
                        code: executor_error.code,
                        message: executor_error.message,
                    }),
                ),
            };
            RunOutcome {
                run_id,
                status,
                output,
                elapsed,
            }
        }
    };
    drop(permit);
    outcome
}

/// 构造取消终态记录（统一稳定码与不含密钥的说明）。
fn cancelled_outcome(run_id: &str, elapsed: Duration, message: &str) -> RunOutcome {
    RunOutcome {
        run_id: run_id.to_string(),
        status: RunStatus::Cancelled,
        output: Some(RunOutput::Err {
            code: "orchestr.cancelled".into(),
            message: message.to_string(),
        }),
        elapsed,
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;

    use super::super::executor::mocks::{Script, ScriptedExecutor};
    use super::super::executor::ExecutorError;
    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(5);

    /// 构造一个 timeout 宽裕的 run 请求；mock 延迟由脚本单独控制，避免测试自身超时干扰。
    fn req(run_id: &str) -> RunRequest {
        RunRequest::new(
            run_id,
            "mock-agent",
            format!("prompt for {run_id}"),
            TIMEOUT,
        )
    }

    #[tokio::test]
    async fn three_runs_one_failure_is_isolated_and_aggregated() {
        // 卡面核心验收：N=3，一个 fail，其余完成且状态聚合正确、失败不外溢。
        let executor = Arc::new(ScriptedExecutor::new([
            (
                "r1",
                Script::Succeed {
                    delay: Duration::from_millis(10),
                    output: "one".into(),
                },
            ),
            (
                "r2",
                Script::Fail {
                    delay: Duration::from_millis(5),
                    code: "acp.timeout".into(),
                    message: "timed out".into(),
                },
            ),
            (
                "r3",
                Script::Succeed {
                    delay: Duration::from_millis(8),
                    output: "three".into(),
                },
            ),
        ]));

        let report = Orchestrator::new(3)
            .run(executor, vec![req("r1"), req("r2"), req("r3")])
            .await
            .expect("valid plan");

        assert_eq!(report.total(), 3);
        assert_eq!(report.succeeded_count(), 2);
        assert_eq!(report.failed_count(), 1);
        assert_eq!(report.cancelled_count(), 0);
        assert!(report.all_terminal());
        assert!(!report.all_succeeded());

        // 结果顺序严格对齐输入计划，不随完成先后（r2 最快失败）乱序。
        assert_eq!(report.outcomes[0].run_id, "r1");
        assert_eq!(report.outcomes[1].run_id, "r2");
        assert_eq!(report.outcomes[2].run_id, "r3");

        let failed = report.outcome_of("r2").expect("r2 present");
        assert!(failed.is_failed());
        assert_eq!(
            failed.output,
            Some(RunOutput::Err {
                code: "acp.timeout".into(),
                message: "timed out".into(),
            })
        );
        // 成功 run 的产出完整保留。
        assert_eq!(
            report.outcome_of("r1").and_then(|o| o.output.as_ref()),
            Some(&RunOutput::Ok {
                output: "one".into()
            })
        );
    }

    #[tokio::test]
    async fn concurrency_limit_is_configurable_and_enforced() {
        // 5 个 run、上限 2：实测峰值并发必须恰为 2，超出的 run 排队等许可。
        let scripts = (0..5).map(|i| {
            (
                format!("r{i}"),
                Script::Succeed {
                    delay: Duration::from_millis(30),
                    output: format!("out-{i}"),
                },
            )
        });
        let executor = Arc::new(ScriptedExecutor::new(scripts));
        let requests: Vec<RunRequest> = (0..5).map(|i| req(&format!("r{i}"))).collect();

        let report = Orchestrator::new(2)
            .run(Arc::clone(&executor), requests)
            .await
            .expect("valid plan");

        assert_eq!(report.succeeded_count(), 5);
        assert_eq!(executor.peak_concurrency(), 2);
    }

    #[tokio::test]
    async fn cancellation_propagates_to_running_and_queued_runs() {
        // 上限 1、三个挂起 run：取消后运行中的与排队中的 run 都归并为 cancelled。
        let executor = Arc::new(ScriptedExecutor::new([
            ("r1", Script::Hang),
            ("r2", Script::Hang),
            ("r3", Script::Hang),
        ]));
        let (canceller, gate) = CancelGate::pair();

        let handle = tokio::spawn(async move {
            Orchestrator::new(1)
                .run_with_cancel(executor, vec![req("r1"), req("r2"), req("r3")], &gate)
                .await
        });
        // 等首个 run 取得许可进入运行态。
        tokio::time::sleep(Duration::from_millis(30)).await;
        canceller.cancel();

        let report = handle.await.expect("join").expect("valid plan");
        assert_eq!(report.total(), 3);
        assert_eq!(report.cancelled_count(), 3);
        assert_eq!(report.succeeded_count(), 0);
        assert!(report.all_terminal());
        for outcome in &report.outcomes {
            assert_eq!(outcome.status, RunStatus::Cancelled);
            assert_eq!(
                outcome.output.as_ref().map(|o| match o {
                    RunOutput::Err { code, .. } => code.as_str(),
                    RunOutput::Ok { .. } => "unexpected-ok",
                }),
                Some("orchestr.cancelled")
            );
        }
    }

    #[tokio::test]
    async fn per_run_timeout_marks_only_that_run_failed() {
        // r1 超时窗口小于其 mock 延迟 → 仅 r1 失败（稳定码 orchestr.timeout），r2 正常成功。
        let slow = RunRequest::new("r1", "mock-agent", "slow", Duration::from_millis(15));
        let fast = RunRequest::new("r2", "mock-agent", "fast", Duration::from_secs(5));
        let executor = Arc::new(ScriptedExecutor::new([
            (
                "r1",
                Script::Succeed {
                    delay: Duration::from_millis(200),
                    output: "too slow".into(),
                },
            ),
            (
                "r2",
                Script::Succeed {
                    delay: Duration::from_millis(5),
                    output: "in time".into(),
                },
            ),
        ]));

        let report = Orchestrator::new(2)
            .run(executor, vec![slow, fast])
            .await
            .expect("valid plan");

        assert_eq!(report.failed_count(), 1);
        assert_eq!(report.succeeded_count(), 1);
        let timed_out = report.outcome_of("r1").expect("r1 present");
        assert!(timed_out.is_failed());
        assert_eq!(
            timed_out.output.as_ref().and_then(|o| match o {
                RunOutput::Err { code, .. } => Some(code.as_str()),
                RunOutput::Ok { .. } => None,
            }),
            Some("orchestr.timeout")
        );
    }

    #[tokio::test]
    async fn executor_error_is_caught_as_run_failure_not_batch_failure() {
        // 执行器返回 Err(ExecutorError)：落本 run 失败，错误码透传，整批仍是 Ok 报告。
        let failing = FailingExecutor;
        let executor = Arc::new(failing);
        let report = Orchestrator::new(2)
            .run(executor, vec![req("r1")])
            .await
            .expect("batch never fails for per-run errors");
        assert_eq!(report.failed_count(), 1);
        assert_eq!(
            report.outcomes[0].output.as_ref().and_then(|o| match o {
                RunOutput::Err { code, .. } => Some(code.as_str()),
                RunOutput::Ok { .. } => None,
            }),
            Some("acp.spawn_failed")
        );
    }

    #[tokio::test]
    async fn plan_validation_rejects_empty_zero_concurrency_duplicate_and_zero_timeout() {
        let executor = Arc::new(ScriptedExecutor::new([(
            "r1",
            Script::Succeed {
                delay: Duration::from_millis(1),
                output: "x".into(),
            },
        )]));

        let empty = Orchestrator::new(2)
            .run(Arc::clone(&executor), vec![])
            .await
            .unwrap_err();
        assert_eq!(empty.code(), "orchestr.empty_plan");

        let zero_conc = Orchestrator::new(0)
            .run(Arc::clone(&executor), vec![req("r1")])
            .await
            .unwrap_err();
        assert_eq!(zero_conc.code(), "orchestr.invalid_concurrency");

        let duplicate = Orchestrator::new(2)
            .run(Arc::clone(&executor), vec![req("dup"), req("dup")])
            .await
            .unwrap_err();
        assert_eq!(duplicate.code(), "orchestr.duplicate_run_id");

        let zero_timeout = RunRequest::new("r1", "mock-agent", "x", Duration::ZERO);
        let bad_timeout = Orchestrator::new(2)
            .run(executor, vec![zero_timeout])
            .await
            .unwrap_err();
        assert_eq!(bad_timeout.code(), "orchestr.invalid_timeout");
    }

    /// 恒返回 ExecutorError 的执行器，验证兜底错误也被隔离成单 run 失败。
    struct FailingExecutor;

    #[async_trait]
    impl AgentExecutor for FailingExecutor {
        async fn execute(
            &self,
            _request: &RunRequest,
            _cancel: &CancelGate,
        ) -> Result<RunOutput, ExecutorError> {
            Err(ExecutorError::new("acp.spawn_failed", "binary not found"))
        }
    }
}
