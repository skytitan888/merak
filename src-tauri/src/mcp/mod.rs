// SPDX-License-Identifier: MIT

//! MCP（Model Context Protocol）client 子系统。
//!
//! 落地进度：
//! - E5S1：rmcp SDK 选型与协议 spike（见 `tests/mcp_rmcp_spike.rs` 与 ADR-0011）。
//! - E5S2：server 配置管理与密钥注入（`core::mcp`，ADR-0013）。
//! - E5S3：工具调用运行时——审批钩子（占位）→ 审计 → rmcp 调用 → 超时/取消 → 结果回灌，
//!   见 [`runtime::McpRuntime`]；生产 stdio 后端 [`stdio::StdioToolBackend`]，
//!   离线单测后端 [`backend::memory::MemoryToolBackend`]。
//! - E5S4：IPC 门面 [`hub::McpHub`] + 自动重连/故障隔离装饰器 [`reconnect::ReconnectingToolBackend`]
//!   （子进程崩溃后有限次重连，单 server 失败只投影 `mcp:status` 事件、不拖垮主进程），
//!   以及设置 UI 所需的 server 卡片/工具列表/连通状态命令面。
//!
//! 分层：本模块是应用服务层，组合 `core` 的存储/审计/事件能力与 rmcp 传输；
//! `core::mcp` 保持纯 Rust 无 tauri 依赖，本模块允许 async 与 rmcp 类型。

pub mod approval;
pub mod approval_registry;
pub mod backend;
pub mod error;
pub mod hub;
pub mod local_backend;
pub mod reconnect;
pub mod runtime;
pub mod stdio;
pub mod types;

pub use approval::{
    classify_sensitive_action, ApprovalPrompter, DenyAllPrompter, PolicyApprovalGate,
    ScriptedPrompter,
};
pub use approval_registry::{
    ApprovalRegistry, ApprovalResolveOutcome, IpcApprovalPrompter, PendingApproval,
};
pub use backend::{RawToolOutput, ToolBackend};
pub use error::{McpRuntimeError, McpRuntimeResult};
pub use hub::McpHub;
pub use local_backend::LocalToolBackend;
pub use reconnect::{
    ReconnectableBackend, ReconnectingToolBackend, BACKOFF_BASE, MAX_RECONNECT_ATTEMPTS,
};
pub use runtime::{
    ApprovalGate, AskAndAllowGate, CancelToken, McpRuntime, DEFAULT_TOOL_TIMEOUT_MS,
};
pub use stdio::StdioToolBackend;
pub use types::{McpConnectionStatus, McpToolInfo, ToolCallRequest, ToolCallResult};

// 编译期引用：确认 client 侧核心类型在选定 feature 集（client + transport-child-process）下可用。
#[allow(unused_imports)]
use rmcp::{transport::TokioChildProcess, ServiceExt};
