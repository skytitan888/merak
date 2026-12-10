// SPDX-License-Identifier: MIT

//! 并行编排器的领域类型（M2S7）。
//!
//! 这些类型平台无关、可序列化（M2S9 看板 IPC 会直接复用），且不绑定 ACP 传输：
//! 一个 [`RunRequest`] 描述「让某个执行体跑一段 prompt」，由注入的
//! [`super::executor::AgentExecutor`] 端口决定实际是 ACP CLI、CDP 还是测试 mock。
//!
//! 失败隔离原则：单个 run 的执行错误进入 [`RunOutcome::Failed`]，不上升为
//! [`super::error::OrchestrError`]；后者只表示整批 fan-out 无法成立的编排级错误。

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// 一个并行 run 的稳定标识（同一 fan-out 内唯一，白名单校验与 worktree 分配在 M2S8 接入）。
pub type RunId = String;

/// 执行体标识（对应 M2S3 注册的外部 agent id；mock 测试可用任意字符串）。
pub type AgentId = String;

/// 一个 run 的生命周期状态。
///
/// `Queued` 与 `Running` 是中间态（编排过程中可观测），`Succeeded`/`Failed`/`Cancelled`
/// 是互斥终态，实现 [`RunStatus::is_terminal`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    /// 已纳入计划，等待并发许可（尚未开始执行）。
    Queued,
    /// 已取得并发许可、执行体正在运行。
    Running,
    /// 执行体正常返回。
    Succeeded,
    /// 执行体返回错误（失败隔离：只标记本 run，不影响其它 run）。
    Failed,
    /// 在完成前收到取消信号，或整批被取消。
    Cancelled,
}

impl RunStatus {
    /// 是否为不可再转移的终态。
    #[must_use]
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            RunStatus::Succeeded | RunStatus::Failed | RunStatus::Cancelled
        )
    }
}

/// fan-out 计划中的一个 run 请求（纯数据，克隆廉价，可跨任务移动）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRequest {
    /// 本批唯一 run 标识。
    pub run_id: RunId,
    /// 目标执行体（外部 agent 注册表 id 或 mock 名）。
    pub agent_id: AgentId,
    /// 投递给执行体的 prompt 正文（编排器不解析、不落日志）。
    pub prompt: String,
    /// 该 run 的执行超时；超时按 [`RunOutcome::Failed`] 处理而非整批失败。
    #[serde(with = "duration_millis")]
    pub timeout: Duration,
}

impl RunRequest {
    /// 构造一个 run 请求。
    #[must_use]
    pub fn new(
        run_id: impl Into<RunId>,
        agent_id: impl Into<AgentId>,
        prompt: impl Into<String>,
        timeout: Duration,
    ) -> Self {
        Self {
            run_id: run_id.into(),
            agent_id: agent_id.into(),
            prompt: prompt.into(),
            timeout,
        }
    }
}

/// 执行体对单个 run 的返回：成功产出或失败原因（均为终态数据，不抛编排级错误）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunOutput {
    /// 执行体正常完成，`output` 为其文本产出（ACP sessionUpdate 聚合后的摘要，M2S5 接线）。
    Ok { output: String },
    /// 执行体报错，`code` 为稳定错误码（如 `acp.timeout` / `acp.disconnected`），
    /// `message` 为不含密钥的人类可读说明。
    Err { code: String, message: String },
}

/// 单个 run 的终态记录：标识 + 终态 + 产出 + 实测耗时。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOutcome {
    /// 对应 [`RunRequest::run_id`]。
    pub run_id: RunId,
    /// 终态（成功/失败/取消三选一）。
    pub status: RunStatus,
    /// 执行产出或错误；被取消的 run 可为 None。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<RunOutput>,
    /// 从取得并发许可到终态的实测耗时（排队等待不计入）。
    #[serde(with = "duration_millis")]
    pub elapsed: Duration,
}

impl RunOutcome {
    /// 是否成功终态。
    #[must_use]
    pub fn is_succeeded(&self) -> bool {
        self.status == RunStatus::Succeeded
    }

    /// 是否失败终态（不含取消）。
    #[must_use]
    pub fn is_failed(&self) -> bool {
        self.status == RunStatus::Failed
    }

    /// 是否被取消。
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.status == RunStatus::Cancelled
    }
}

/// 整批 fan-out 的聚合报告（M2S9 看板状态事件的数据底座）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrchestrReport {
    /// 每个 run 的终态，顺序与输入计划一致（便于前端按计划顺序渲染）。
    pub outcomes: Vec<RunOutcome>,
}

impl OrchestrReport {
    /// 计划中的 run 总数。
    #[must_use]
    pub fn total(&self) -> usize {
        self.outcomes.len()
    }

    /// 成功 run 数。
    #[must_use]
    pub fn succeeded_count(&self) -> usize {
        self.outcomes.iter().filter(|o| o.is_succeeded()).count()
    }

    /// 失败 run 数（失败隔离的直接观测口径）。
    #[must_use]
    pub fn failed_count(&self) -> usize {
        self.outcomes.iter().filter(|o| o.is_failed()).count()
    }

    /// 被取消 run 数。
    #[must_use]
    pub fn cancelled_count(&self) -> usize {
        self.outcomes.iter().filter(|o| o.is_cancelled()).count()
    }

    /// 是否全部 run 都到达终态（无残留 running/queued）。
    #[must_use]
    pub fn all_terminal(&self) -> bool {
        self.outcomes.iter().all(|o| o.status.is_terminal())
    }

    /// 是否全部成功（看板「整批完成」的判定）。
    #[must_use]
    pub fn all_succeeded(&self) -> bool {
        !self.outcomes.is_empty() && self.outcomes.iter().all(|o| o.is_succeeded())
    }

    /// 按 run id 取终态记录。
    #[must_use]
    pub fn outcome_of(&self, run_id: &str) -> Option<&RunOutcome> {
        self.outcomes.iter().find(|o| o.run_id == run_id)
    }
}

/// 最小 serde 适配：`Duration` 在本仓不引 humantime/serde-with 依赖，序列化为毫秒 u64，
/// 跨 Rust/前端稳定且足够看板展示；集中在此避免污染业务类型。
mod duration_millis {
    use std::time::Duration;

    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(
        duration: &Duration,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(duration.as_millis().try_into().unwrap_or(u64::MAX))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Duration, D::Error> {
        let millis = u64::deserialize(deserializer)?;
        Ok(Duration::from_millis(millis))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_status_terminal_classification() {
        assert!(!RunStatus::Queued.is_terminal());
        assert!(!RunStatus::Running.is_terminal());
        for terminal in [
            RunStatus::Succeeded,
            RunStatus::Failed,
            RunStatus::Cancelled,
        ] {
            assert!(terminal.is_terminal());
        }
    }

    #[test]
    fn report_counts_reflect_failure_isolation() {
        let report = OrchestrReport {
            outcomes: vec![
                RunOutcome {
                    run_id: "r1".into(),
                    status: RunStatus::Succeeded,
                    output: Some(RunOutput::Ok {
                        output: "done".into(),
                    }),
                    elapsed: Duration::from_millis(10),
                },
                RunOutcome {
                    run_id: "r2".into(),
                    status: RunStatus::Failed,
                    output: Some(RunOutput::Err {
                        code: "acp.timeout".into(),
                        message: "timed out".into(),
                    }),
                    elapsed: Duration::from_millis(5),
                },
                RunOutcome {
                    run_id: "r3".into(),
                    status: RunStatus::Succeeded,
                    output: Some(RunOutput::Ok {
                        output: "also done".into(),
                    }),
                    elapsed: Duration::from_millis(7),
                },
            ],
        };
        assert_eq!(report.total(), 3);
        assert_eq!(report.succeeded_count(), 2);
        assert_eq!(report.failed_count(), 1);
        assert_eq!(report.cancelled_count(), 0);
        assert!(report.all_terminal());
        assert!(!report.all_succeeded());
        assert!(report.outcome_of("r2").is_some_and(|o| o.is_failed()));
        assert!(report.outcome_of("missing").is_none());
    }

    #[test]
    fn duration_round_trips_as_millis() {
        let request = RunRequest::new("r1", "goose", "hi", Duration::from_millis(250));
        let json = serde_json::to_value(&request).expect("serialize");
        assert_eq!(json["timeout"], serde_json::json!(250));
        let back: RunRequest = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back.timeout, Duration::from_millis(250));
    }

    #[test]
    fn run_status_serde_uses_snake_case() {
        assert_eq!(
            serde_json::to_value(RunStatus::Succeeded).unwrap(),
            serde_json::json!("succeeded")
        );
        assert_eq!(
            serde_json::to_value(RunStatus::Cancelled).unwrap(),
            serde_json::json!("cancelled")
        );
    }
}
