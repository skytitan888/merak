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

    /// 从注册表的持久化配置与已解析的完整环境变量装配启动规格（M2S3）。
    ///
    /// `resolved_env` 由 `AgentRegistryStore::resolved_env` 产出（明文 env + vault 注入合并结果），
    /// 本函数只做纯数据搬运，不接触保险库、不记录 env 值，保证 core 不反向依赖传输层。
    #[must_use]
    pub fn from_registered(
        config: &crate::core::acp::ExternalAgentConfig,
        resolved_env: BTreeMap<String, String>,
    ) -> Self {
        Self {
            agent_id: config.id.clone(),
            command: config.command.clone(),
            args: config.args.clone(),
            cwd: config.cwd.clone(),
            env: resolved_env,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn from_registered_copies_all_fields_and_resolved_env() {
        let config = crate::core::acp::ExternalAgentConfig {
            id: "goose".into(),
            display_name: "Goose".into(),
            command: "goose".into(),
            args: vec!["acp".into()],
            cwd: Some(PathBuf::from("C:/work")),
            env: BTreeMap::from([("PLAIN".to_string(), "1".to_string())]),
            secret_env_keys: vec!["TOKEN".to_string()],
        };
        let resolved = BTreeMap::from([
            ("PLAIN".to_string(), "1".to_string()),
            ("TOKEN".to_string(), "sk-secret".to_string()),
        ]);

        let spec = AgentLaunchSpec::from_registered(&config, resolved.clone());
        assert_eq!(spec.agent_id, "goose");
        assert_eq!(spec.command, "goose");
        assert_eq!(spec.args, vec!["acp".to_string()]);
        assert_eq!(spec.cwd, Some(PathBuf::from("C:/work")));
        assert_eq!(spec.env, resolved);
    }
}
