// SPDX-License-Identifier: MIT

//! 并行编排器错误（M2S7）。
//!
//! 稳定错误码前缀 `orchestr.*`，与 `acp.*` / `mcp.*` 平级。区分两类失败：
//! - 编排器自身的配置/调用错误（本枚举）：使整个 fan-out 无法成立，立即返回；
//! - 单个 run 的执行失败：不是本枚举，落在 [`super::types::RunOutcome`] 里按 run 聚合，
//!   保证一个 run 失败不会拖垮其它 run（失败隔离是本卡的核心验收）。
//!
//! Display 只含类别与上下文，绝不输出 prompt 正文之外的敏感信息（prompt 由调用方保管，
//! 编排器不写日志、不进错误消息）。

/// 并行编排器在 fan-out 建立或调度阶段的失败（非单个 run 的执行失败）。
#[derive(Debug, thiserror::Error)]
pub enum OrchestrError {
    /// fan-out 请求里没有任何 run（空 goal 无意义）。
    #[error("orchestration requires at least one run")]
    EmptyPlan,
    /// 并发上限配置为 0（无法取得任何许可，会死锁）。
    #[error("max_concurrency must be at least 1, got 0")]
    InvalidConcurrency,
    /// run id 在同一批请求里重复（聚合键必须唯一，否则状态互相覆盖）。
    #[error("duplicate run id in plan: {run_id}")]
    DuplicateRunId { run_id: String },
    /// 单 run 超时配置为 0（语义应为「立即超时」，易被误用，显式拒绝）。
    #[error("per-run timeout must be greater than zero for run {run_id}")]
    InvalidTimeout { run_id: String },
}

impl OrchestrError {
    /// 稳定错误码，供前端按码分支，不依赖 Display 文本。
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            OrchestrError::EmptyPlan => "orchestr.empty_plan",
            OrchestrError::InvalidConcurrency => "orchestr.invalid_concurrency",
            OrchestrError::DuplicateRunId { .. } => "orchestr.duplicate_run_id",
            OrchestrError::InvalidTimeout { .. } => "orchestr.invalid_timeout",
        }
    }
}

/// 编排器统一 Result 别名。
pub type OrchestrResult<T> = Result<T, OrchestrError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_are_stable() {
        let cases: [(OrchestrError, &str); 4] = [
            (OrchestrError::EmptyPlan, "orchestr.empty_plan"),
            (
                OrchestrError::InvalidConcurrency,
                "orchestr.invalid_concurrency",
            ),
            (
                OrchestrError::DuplicateRunId {
                    run_id: "r1".into(),
                },
                "orchestr.duplicate_run_id",
            ),
            (
                OrchestrError::InvalidTimeout {
                    run_id: "r1".into(),
                },
                "orchestr.invalid_timeout",
            ),
        ];
        for (err, code) in cases {
            assert_eq!(err.code(), code);
        }
    }

    #[test]
    fn duplicate_run_id_display_carries_context_without_prompt() {
        let err = OrchestrError::DuplicateRunId {
            run_id: "run-7".into(),
        };
        assert!(err.to_string().contains("run-7"));
        assert_eq!(err.code(), "orchestr.duplicate_run_id");
    }
}
