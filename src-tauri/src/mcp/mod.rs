//! MCP（Model Context Protocol）client 子系统。
//!
//! E5S1 仅完成 rmcp SDK 选型与协议 spike（见 `tests/mcp_rmcp_spike.rs` 与 ADR-0011），
//! 生产接线（stdio 子进程生命周期、server 配置、工具调用链、故障隔离）在后续 Story 落地：
//! - E5S2：server 配置管理（command/args/env，env 密钥从保险库注入）。
//! - E5S3：LLM tool_call → 审批钩子 → MCP call → 结果回灌的调用链。
//! - E5S4：设置 UI、子进程崩溃隔离与自动重连。
//!
//! 本模块当前只保留对 rmcp client API 的编译期引用，确保 normal 依赖被真实使用，
//! 避免「依赖已加但无代码引用」的悬空状态；具体类型在 E5S2 起填充。

// 编译期引用：确认 client 侧核心类型在选定 feature 集（client + transport-child-process）下可用。
// E5S2 会用 TokioChildProcess 拉起 stdio server，E5S3 用 ServiceExt::serve 建立连接。
#[allow(unused_imports)]
use rmcp::{transport::TokioChildProcess, ServiceExt};

/// 占位：E5S2 将在此定义一个 MCP server 句柄（子进程 + Peer<RoleClient> + 元数据）。
/// 现在仅固定模块存在与依赖可用，不产生运行时行为。
#[derive(Debug, Default)]
pub struct McpSubsystem;
