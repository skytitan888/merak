// SPDX-License-Identifier: MIT

//! 并行编排层（M2S7）：一个 goal fan-out N 个 agent run。
//!
//! 平台无关纯逻辑，不绑定 ACP 传输——经 [`executor::AgentExecutor`] 端口抽象「跑一个 run」，
//! 生产侧后续由 ACP/CDP 适配器实现，测试侧用脚本化 mock 离线驱动。模块划分：
//! - [`error`]：fan-out 级错误（计划非法/配置错误），稳定码前缀 `orchestr.*`；
//! - [`types`]：run 请求、五态状态机、单 run 终态与聚合报告（M2S9 看板 IPC 直接复用）；
//! - [`executor`]：执行器端口、[`executor::CancelGate`] 取消门与测试 mock；
//! - [`orchestrator`]：[`orchestrator::Orchestrator`] 调度核心（信号量上限、失败隔离、取消传播）。
//!
//! 失败隔离是本层的核心约定：单 run 的执行失败落 [`types::RunOutcome`] 而非整体 `Err`，
//! 一个 run 失败不拖垮兄弟 run。

pub mod board;
pub mod error;
pub mod executor;
pub mod orchestrator;
pub mod types;

pub use board::{
    BoardAggregator, BoardClock, BoardCounts, BoardError, BoardLifecycleEvent, BoardRegistry,
    BoardResult, BoardRun, BoardSnapshot,
};
pub use error::{OrchestrError, OrchestrResult};
pub use executor::{AgentExecutor, CancelGate, Canceller, ExecutorError};
pub use orchestrator::Orchestrator;
pub use types::{AgentId, OrchestrReport, RunId, RunOutcome, RunOutput, RunRequest, RunStatus};
