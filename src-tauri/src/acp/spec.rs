// SPDX-License-Identifier: MIT

//! ACP agent 进程启动规格（M2S2）。
//!
//! 平台无关的纯数据：描述如何拉起一个外部 ACP CLI 子进程。刻意不与 MCP 的
//! `McpServerConfig`/仓储耦合——M2S2 只验证传输与状态机，持久化与配置 UI 是后续 Story。
//! 安全：`env` 由上层（配置仓储 + vault 解析）给出，本结构与进程宿主都不记录 env 值。

use std::collections::BTreeMap;
use std::path::PathBuf;

/// 拉起一个 ACP agent 所需的最小进程参数。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentLaunchSpec {
    /// 稳定 agent 标识，用于错误码/日志关联（不含密钥）。
    pub agent_id: String,
    /// 可执行命令（绝对路径或 PATH 内可执行名）。
    pub command: String,
    /// 顺序参数。
    pub args: Vec<String>,
    /// 子进程工作目录；None 表示继承当前进程。
    pub cwd: Option<PathBuf>,
    /// 完整环境变量（明文 env + vault 注入后的合并结果），由上层负责解析。
    pub env: BTreeMap<String, String>,
}

impl AgentLaunchSpec {
    /// 以 agent_id 与命令创建最小规格。
    #[must_use]
    pub fn new(agent_id: impl Into<String>, command: impl Into<String>) -> Self {
        Self {
            agent_id: agent_id.into(),
            command: command.into(),
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
        }
    }
}
