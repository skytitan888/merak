// SPDX-License-Identifier: MIT

//! 外部 ACP agent 注册表领域类型与 SQLite 仓储（M2S3）。
//!
//! 与 [`crate::core::mcp::config`] 同一安全纪律（见 ADR-0012/ADR-0063）：
//! - 非敏感环境变量放 [`ExternalAgentConfig::env`]，明文随配置入库（`env_json` 列）。
//! - 敏感环境变量只登记**变量名**于 [`ExternalAgentConfig::secret_env_keys`]，其值经
//!   [`crate::core::vault::SecretStore`] 存平台凭据库，键约定 `acp.<agent_id>.env.<var>`；
//!   数据库、配置文件、日志与 Debug 输出中均不出现该值。
//! - 删除 agent 时级联清理其在保险库中的全部密钥，避免孤儿密钥。
//!
//! 「运行时可替换」由 `active_agent` 单行表承载：同一壳可注册多个外部 agent（多实例），
//! 当前活动选择只存一个 agent id，切换即换启动目标，不影响其它注册项。
//!
//! 本模块是 tauri-free 领域层，只负责"配置是什么、存在哪、密钥如何安全注入、当前选谁"；
//! 到传输层 `acp::AgentLaunchSpec` 的映射在上层 `crate::acp` 完成，core 不反向依赖适配器。

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::error::{AgentRegistryError, AgentRegistryResult};
use crate::core::storage::Db;
use crate::core::vault::SecretStore;

/// 一个外部 ACP CLI agent 的持久化配置（不含密钥值）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalAgentConfig {
    /// 稳定唯一标识（不含空白，仓储层校验非空与唯一）。
    pub id: String,
    /// 界面展示名。
    pub display_name: String,
    /// 可执行命令（绝对路径或 PATH 内可执行名，如 goose/codex）。
    pub command: String,
    /// 命令参数，按顺序传递。
    #[serde(default)]
    pub args: Vec<String>,
    /// 子进程工作目录；None 表示继承当前进程。
    #[serde(default)]
    pub cwd: Option<PathBuf>,
    /// 非敏感环境变量（明文入库）。
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// 需要从保险库注入的环境变量名（只存键名，值在 vault）。
    #[serde(default)]
    pub secret_env_keys: Vec<String>,
}

impl ExternalAgentConfig {
    /// 不变量校验：id/command/display_name 非空，id 不含空白，密钥键名不含 `=`。
    pub fn validate(&self) -> AgentRegistryResult<()> {
        if self.id.trim().is_empty() {
            return Err(AgentRegistryError::Invalid(
                "agent id must not be empty".into(),
            ));
        }
        if self.id.chars().any(char::is_whitespace) {
            return Err(AgentRegistryError::Invalid(
                "agent id must not contain whitespace".into(),
            ));
        }
        if self.command.trim().is_empty() {
            return Err(AgentRegistryError::Invalid(
                "command must not be empty".into(),
            ));
        }
        if self.display_name.trim().is_empty() {
            return Err(AgentRegistryError::Invalid(
                "display_name must not be empty".into(),
            ));
        }
        for key in &self.secret_env_keys {
            if key.trim().is_empty() || key.contains('=') {
                return Err(AgentRegistryError::Invalid(format!(
                    "secret env key is invalid: {key:?}"
                )));
            }
        }
        Ok(())
    }

    /// 保险库键约定：`acp.<agent_id>.env.<var>`。
    #[must_use]
    pub fn vault_key(agent_id: &str, var: &str) -> String {
        format!("acp.{agent_id}.env.{var}")
    }
}

/// 创建/更新 agent 时附带的密钥环境变量值（仅在写路径出现，不持久化到 SQLite）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentSecretEnvs {
    /// 变量名 → 明文值；仓储把每个值写入保险库，然后只把变量名存进配置。
    pub values: BTreeMap<String, String>,
}

/// 外部 agent 注册仓储：组合 SQLite 持久化与保险库，对上层只暴露领域类型。
pub struct AgentRegistryStore<'a> {
    db: &'a Db,
    vault: &'a dyn SecretStore,
    now: Box<dyn Fn() -> f64 + Send + Sync>,
}

// 手写 Debug：引用与函数/trait object 无 Debug，且不能把仓储内部状态格式化出来。
impl fmt::Debug for AgentRegistryStore<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentRegistryStore").finish_non_exhaustive()
    }
}

/// `active_agent` 表固定单行主键。
const ACTIVE_ROW_ID: i64 = 1;

impl<'a> AgentRegistryStore<'a> {
    /// 绑定数据库与保险库；时间源默认 Unix epoch 毫秒，测试可注入固定时钟。
    pub fn new(db: &'a Db, vault: &'a dyn SecretStore) -> Self {
        Self {
            db,
            vault,
            now: Box::new(now_epoch_ms),
        }
    }

    /// 注入固定时间源（测试用）。
    #[cfg(test)]
    pub fn with_clock(db: &'a Db, vault: &'a dyn SecretStore, now: fn() -> f64) -> Self {
        Self {
            db,
            vault,
            now: Box::new(now),
        }
    }

    /// 新增一个外部 agent；id 重复或校验失败返回错误，不写库。
    pub fn create(
        &self,
        config: &ExternalAgentConfig,
        secrets: &AgentSecretEnvs,
    ) -> AgentRegistryResult<()> {
        config.validate()?;
        // 先校验所有密钥键名与提交值一致（声明了键就必须给值，反之多余值拒绝）。
        self.check_secret_keys(config, secrets)?;

        // JSON 序列化在事务外完成：闭包只允许返回 StorageError，serde 错误不归存储层。
        let args_json = serde_json::to_string(&config.args)?;
        let env_json = serde_json::to_string(&config.env)?;
        let secret_keys_json = serde_json::to_string(&config.secret_env_keys)?;
        // rusqlite 未为 PathBuf 实现 ToSql：cwd 以 Option<String> 过 SQL 边界。
        let cwd_text = config
            .cwd
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());

        let ts = (self.now)();
        self.db
            .with_tx(|tx| {
                let exists: i64 = tx.query_row(
                    "SELECT COUNT(*) FROM external_agents WHERE id = ?1",
                    rusqlite::params![config.id],
                    |r| r.get(0),
                )?;
                if exists > 0 {
                    return Err(crate::core::storage::StorageError::Connection(format!(
                        "duplicate external agent id: {}",
                        config.id
                    )));
                }
                tx.execute(
                    "INSERT INTO external_agents \
                     (id, display_name, command, args_json, cwd, env_json, secret_env_keys_json, created_at, updated_at) \
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                    rusqlite::params![
                        config.id,
                        config.display_name,
                        config.command,
                        args_json,
                        cwd_text,
                        env_json,
                        secret_keys_json,
                        ts,
                        ts,
                    ],
                )?;
                Ok(())
            })
            .map_err(|e| self.map_storage_duplicate(e, &config.id))?;

        // 事务提交后再写保险库；若写 vault 失败，回滚已入库的配置，保持两侧一致。
        if let Err(e) = self.write_secrets(&config.id, secrets) {
            let _ = self.delete(&config.id);
            return Err(e);
        }
        Ok(())
    }

    /// 把存储层"重复 id"错误归一为领域 Invalid，其余透传。
    fn map_storage_duplicate(
        &self,
        e: crate::core::storage::StorageError,
        id: &str,
    ) -> AgentRegistryError {
        if let crate::core::storage::StorageError::Connection(msg) = &e {
            if msg.contains("duplicate external agent id") {
                return AgentRegistryError::Invalid(format!(
                    "external agent id already exists: {id}"
                ));
            }
        }
        AgentRegistryError::from(e)
    }

    /// 全量替换一个已存在 agent 的配置；密钥按新声明集合同步（新增写入、消失的删除）。
    pub fn update(
        &self,
        config: &ExternalAgentConfig,
        secrets: &AgentSecretEnvs,
    ) -> AgentRegistryResult<()> {
        config.validate()?;
        self.check_secret_keys(config, secrets)?;

        // 先取旧配置，用于回收被移除的密钥键；不存在直接 NotFound。
        let previous = self.get(&config.id)?;
        let args_json = serde_json::to_string(&config.args)?;
        let env_json = serde_json::to_string(&config.env)?;
        let secret_keys_json = serde_json::to_string(&config.secret_env_keys)?;
        // rusqlite 未为 PathBuf 实现 ToSql：cwd 以 Option<String> 过 SQL 边界。
        let cwd_text = config
            .cwd
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());

        let ts = (self.now)();
        let affected = self.db.with_tx(|tx| {
            let n = tx.execute(
                "UPDATE external_agents SET display_name=?2, command=?3, args_json=?4, cwd=?5, \
                 env_json=?6, secret_env_keys_json=?7, updated_at=?8 WHERE id=?1",
                rusqlite::params![
                    config.id,
                    config.display_name,
                    config.command,
                    args_json,
                    cwd_text,
                    env_json,
                    secret_keys_json,
                    ts,
                ],
            )?;
            Ok(n)
        })?;
        if affected == 0 {
            return Err(AgentRegistryError::NotFound(config.id.clone()));
        }

        // 删除旧集合中不再声明的键。
        for old_key in &previous.secret_env_keys {
            if !config.secret_env_keys.contains(old_key) {
                self.vault
                    .delete_secret(&ExternalAgentConfig::vault_key(&config.id, old_key))?;
            }
        }
        // 写入本次提交的密钥值（覆盖同名）。
        self.write_secrets(&config.id, secrets)?;
        Ok(())
    }

    /// 删除 agent 并级联清理其保险库密钥；不存在返回 NotFound。
    ///
    /// 若被删的是当前活动 agent，`active_agent` 的外键 `ON DELETE SET NULL` 自动清空选择。
    pub fn delete(&self, id: &str) -> AgentRegistryResult<()> {
        let config = self.get(id)?;
        let affected = self.db.with_tx(|tx| {
            Ok(tx.execute(
                "DELETE FROM external_agents WHERE id = ?1",
                rusqlite::params![id],
            )?)
        })?;
        if affected == 0 {
            return Err(AgentRegistryError::NotFound(id.to_string()));
        }
        for key in &config.secret_env_keys {
            // 删除幂等：键已不在 vault 也不视为错误。
            self.vault
                .delete_secret(&ExternalAgentConfig::vault_key(id, key))?;
        }
        Ok(())
    }

    /// 读取单个 agent 配置（不含密钥值）。
    pub fn get(&self, id: &str) -> AgentRegistryResult<ExternalAgentConfig> {
        let row = self.db.with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, display_name, command, args_json, cwd, env_json, secret_env_keys_json \
                 FROM external_agents WHERE id = ?1",
            )?;
            Ok(stmt.query_row(rusqlite::params![id], row_to_config))
        });
        match row {
            Ok(Ok(cfg)) => Ok(cfg),
            // with_conn 成功但 query_row 无行：rusqlite 错误被包在 Ok 里。
            Ok(Err(rusqlite::Error::QueryReturnedNoRows)) => {
                Err(AgentRegistryError::NotFound(id.to_string()))
            }
            Ok(Err(e)) => Err(e.into()),
            Err(e) => Err(e.into()),
        }
    }

    /// 列出全部外部 agent，按 id 排序（不含密钥值）。
    pub fn list(&self) -> AgentRegistryResult<Vec<ExternalAgentConfig>> {
        let rows = self.db.with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, display_name, command, args_json, cwd, env_json, secret_env_keys_json \
                 FROM external_agents ORDER BY id ASC",
            )?;
            let rows = stmt.query_map([], row_to_config)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })?;
        Ok(rows)
    }

    /// 组装启动子进程所需的完整环境变量：明文 env + 从保险库解析的密钥 env。
    ///
    /// 任一登记的密钥在保险库缺失即报错（不静默以空值启动，避免鉴权类工具假成功）。
    pub fn resolved_env(&self, id: &str) -> AgentRegistryResult<BTreeMap<String, String>> {
        let config = self.get(id)?;
        let mut env = config.env.clone();
        for key in &config.secret_env_keys {
            let value = self
                .vault
                .get_secret(&ExternalAgentConfig::vault_key(id, key))?;
            let _ = env.insert(key.clone(), value);
        }
        Ok(env)
    }

    /// 把指定 agent 设为当前活动选择（运行时可替换）；agent 必须已注册。
    pub fn set_active(&self, id: &str) -> AgentRegistryResult<()> {
        // 先确认存在，避免把活动选择指向一个不存在的 agent。
        let _ = self.get(id)?;
        self.db.with_tx(|tx| {
            tx.execute(
                "INSERT INTO active_agent (id, agent_id) VALUES (?1, ?2) \
                 ON CONFLICT(id) DO UPDATE SET agent_id = excluded.agent_id",
                rusqlite::params![ACTIVE_ROW_ID, id],
            )?;
            Ok(())
        })?;
        Ok(())
    }

    /// 清空当前活动选择（不删除任何注册项）。
    pub fn clear_active(&self) -> AgentRegistryResult<()> {
        self.db.with_tx(|tx| {
            tx.execute(
                "UPDATE active_agent SET agent_id = NULL WHERE id = ?1",
                rusqlite::params![ACTIVE_ROW_ID],
            )?;
            Ok(())
        })?;
        Ok(())
    }

    /// 读取当前活动 agent id；未选择或选择已被清空时返回 None。
    pub fn active_id(&self) -> AgentRegistryResult<Option<String>> {
        let row = self.db.with_conn(|c| {
            Ok(c.query_row(
                "SELECT agent_id FROM active_agent WHERE id = ?1",
                rusqlite::params![ACTIVE_ROW_ID],
                |r| r.get::<_, Option<String>>(0),
            ))
        });
        match row {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(rusqlite::Error::QueryReturnedNoRows)) => Ok(None),
            Ok(Err(e)) => Err(e.into()),
            Err(e) => Err(e.into()),
        }
    }

    /// 校验声明的密钥键集合与提交的值集合完全一致。
    fn check_secret_keys(
        &self,
        config: &ExternalAgentConfig,
        secrets: &AgentSecretEnvs,
    ) -> AgentRegistryResult<()> {
        for declared in &config.secret_env_keys {
            if !secrets.values.contains_key(declared) {
                return Err(AgentRegistryError::Invalid(format!(
                    "missing value for declared secret env: {declared}"
                )));
            }
        }
        for provided in secrets.values.keys() {
            if !config.secret_env_keys.contains(provided) {
                return Err(AgentRegistryError::Invalid(format!(
                    "secret value provided for undeclared env key: {provided}"
                )));
            }
        }
        Ok(())
    }

    /// 把提交的密钥值逐个写入保险库。
    fn write_secrets(&self, agent_id: &str, secrets: &AgentSecretEnvs) -> AgentRegistryResult<()> {
        for (var, value) in &secrets.values {
            self.vault
                .set_secret(&ExternalAgentConfig::vault_key(agent_id, var), value)?;
        }
        Ok(())
    }
}

/// 当前 Unix epoch 毫秒（f64，与 IPC/SQLite REAL 约定一致）。
fn now_epoch_ms() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// 行映射：把七列还原为领域配置。
fn row_to_config(row: &rusqlite::Row<'_>) -> rusqlite::Result<ExternalAgentConfig> {
    let id: String = row.get(0)?;
    let display_name: String = row.get(1)?;
    let command: String = row.get(2)?;
    let args_json: String = row.get(3)?;
    // rusqlite 未为 PathBuf 实现 FromSql：cwd 以 Option<String> 过 SQL 边界再转 PathBuf。
    let cwd_text: Option<String> = row.get(4)?;
    let env_json: String = row.get(5)?;
    let secret_keys_json: String = row.get(6)?;
    let args: Vec<String> = serde_json::from_str(&args_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let env: BTreeMap<String, String> = serde_json::from_str(&env_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let secret_env_keys: Vec<String> = serde_json::from_str(&secret_keys_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(ExternalAgentConfig {
        id,
        display_name,
        command,
        args,
        cwd: cwd_text.map(PathBuf::from),
        env,
        secret_env_keys,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::vault::InMemorySecretStore;

    fn fixed_now() -> f64 {
        1_700_000_000_000.0
    }

    fn sample_config() -> ExternalAgentConfig {
        ExternalAgentConfig {
            id: "goose".into(),
            display_name: "Goose Agent".into(),
            command: "goose".into(),
            args: vec!["acp".into()],
            cwd: Some(PathBuf::from("C:/work/demo")),
            env: BTreeMap::from([("HTTP_PROXY".to_string(), "http://proxy:7890".to_string())]),
            secret_env_keys: vec!["GOOSE_API_KEY".to_string()],
        }
    }

    fn store_with() -> (Db, InMemorySecretStore) {
        (Db::open_in_memory().unwrap(), InMemorySecretStore::new())
    }

    #[test]
    fn create_persists_config_and_secret_in_vault_not_db() {
        let (db, vault) = store_with();
        let store = AgentRegistryStore::with_clock(&db, &vault, fixed_now);
        let secrets = AgentSecretEnvs {
            values: BTreeMap::from([("GOOSE_API_KEY".to_string(), "sk-secret-123".to_string())]),
        };
        store.create(&sample_config(), &secrets).unwrap();

        let loaded = store.get("goose").unwrap();
        assert_eq!(loaded, sample_config());
        assert_eq!(loaded.cwd, Some(PathBuf::from("C:/work/demo")));

        // 密钥进了保险库，且能解析进环境。
        assert_eq!(
            vault.get_secret("acp.goose.env.GOOSE_API_KEY").unwrap(),
            "sk-secret-123"
        );
        let env = store.resolved_env("goose").unwrap();
        assert_eq!(env.get("GOOSE_API_KEY").unwrap(), "sk-secret-123");
        assert_eq!(env.get("HTTP_PROXY").unwrap(), "http://proxy:7890");

        // 数据库 JSON 列不含密钥值。
        let raw: String = db
            .with_conn(|c| {
                Ok(c.query_row(
                    "SELECT secret_env_keys_json FROM external_agents WHERE id='goose'",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert!(raw.contains("GOOSE_API_KEY"));
        assert!(!raw.contains("sk-secret-123"));
    }

    #[test]
    fn create_rejects_duplicate_id_and_invalid_config() {
        let (db, vault) = store_with();
        let store = AgentRegistryStore::with_clock(&db, &vault, fixed_now);
        let secrets = AgentSecretEnvs::default();
        let mut cfg = sample_config();
        cfg.secret_env_keys.clear();
        store.create(&cfg, &secrets).unwrap();

        let dup = store.create(&cfg, &secrets);
        assert!(matches!(dup, Err(AgentRegistryError::Invalid(_))));

        let mut bad = cfg.clone();
        bad.id = "has space".into();
        assert!(matches!(
            store.create(&bad, &secrets),
            Err(AgentRegistryError::Invalid(_))
        ));
        let mut empty_cmd = cfg.clone();
        empty_cmd.id = "other".into();
        empty_cmd.command = "  ".into();
        assert!(matches!(
            store.create(&empty_cmd, &secrets),
            Err(AgentRegistryError::Invalid(_))
        ));
    }

    #[test]
    fn secret_key_and_value_sets_must_match() {
        let (db, vault) = store_with();
        let store = AgentRegistryStore::with_clock(&db, &vault, fixed_now);
        // 声明了键但没给值。
        let missing = store.create(&sample_config(), &AgentSecretEnvs::default());
        assert!(matches!(missing, Err(AgentRegistryError::Invalid(_))));
        // 给了未声明的键。
        let cfg = ExternalAgentConfig {
            secret_env_keys: vec![],
            ..sample_config()
        };
        let extra = store.create(
            &cfg,
            &AgentSecretEnvs {
                values: BTreeMap::from([("GHOST".to_string(), "x".to_string())]),
            },
        );
        assert!(matches!(extra, Err(AgentRegistryError::Invalid(_))));
        // 失败后不留库记录。
        assert!(matches!(
            store.get("goose"),
            Err(AgentRegistryError::NotFound(_))
        ));
    }

    #[test]
    fn update_syncs_secret_set_add_and_remove() {
        let (db, vault) = store_with();
        let store = AgentRegistryStore::with_clock(&db, &vault, fixed_now);
        store
            .create(
                &sample_config(),
                &AgentSecretEnvs {
                    values: BTreeMap::from([("GOOSE_API_KEY".to_string(), "v1".to_string())]),
                },
            )
            .unwrap();

        // 新配置：去掉 GOOSE_API_KEY，新增 NEW_KEY，清空明文 env。
        let updated = ExternalAgentConfig {
            env: BTreeMap::new(),
            secret_env_keys: vec!["NEW_KEY".to_string()],
            ..sample_config()
        };
        store
            .update(
                &updated,
                &AgentSecretEnvs {
                    values: BTreeMap::from([("NEW_KEY".to_string(), "v2".to_string())]),
                },
            )
            .unwrap();

        // 旧密钥已级联删除，新密钥可读。
        assert!(matches!(
            vault.get_secret("acp.goose.env.GOOSE_API_KEY"),
            Err(crate::core::vault::VaultError::NotFound(_))
        ));
        assert_eq!(vault.get_secret("acp.goose.env.NEW_KEY").unwrap(), "v2");
        let env = store.resolved_env("goose").unwrap();
        assert!(!env.contains_key("HTTP_PROXY"));
        assert_eq!(env.get("NEW_KEY").unwrap(), "v2");
    }

    #[test]
    fn delete_cascades_vault_secrets_and_clears_active_selection() {
        let (db, vault) = store_with();
        let store = AgentRegistryStore::with_clock(&db, &vault, fixed_now);
        store
            .create(
                &sample_config(),
                &AgentSecretEnvs {
                    values: BTreeMap::from([("GOOSE_API_KEY".to_string(), "v".to_string())]),
                },
            )
            .unwrap();
        store.set_active("goose").unwrap();
        assert_eq!(store.active_id().unwrap(), Some("goose".to_string()));

        store.delete("goose").unwrap();
        assert!(matches!(
            store.get("goose"),
            Err(AgentRegistryError::NotFound(_))
        ));
        assert!(matches!(
            vault.get_secret("acp.goose.env.GOOSE_API_KEY"),
            Err(crate::core::vault::VaultError::NotFound(_))
        ));
        // 外键 ON DELETE SET NULL：活动选择被自动清空。
        assert_eq!(store.active_id().unwrap(), None);
        // 第二次删除应 NotFound。
        assert!(matches!(
            store.delete("goose"),
            Err(AgentRegistryError::NotFound(_))
        ));
    }

    #[test]
    fn missing_secret_at_resolve_is_an_error_not_empty_value() {
        let (db, vault) = store_with();
        let store = AgentRegistryStore::with_clock(&db, &vault, fixed_now);
        store
            .create(
                &sample_config(),
                &AgentSecretEnvs {
                    values: BTreeMap::from([("GOOSE_API_KEY".to_string(), "v".to_string())]),
                },
            )
            .unwrap();
        // 模拟保险库密钥被外部清掉。
        vault.delete_secret("acp.goose.env.GOOSE_API_KEY").unwrap();
        assert!(matches!(
            store.resolved_env("goose"),
            Err(AgentRegistryError::Vault(_))
        ));
    }

    #[test]
    fn list_returns_all_sorted_by_id() {
        let (db, vault) = store_with();
        let store = AgentRegistryStore::with_clock(&db, &vault, fixed_now);
        for id in ["zebra-agent", "alpha-agent", "mid-agent"] {
            let cfg = ExternalAgentConfig {
                id: id.into(),
                display_name: id.into(),
                command: "cmd".into(),
                args: vec![],
                cwd: None,
                env: BTreeMap::new(),
                secret_env_keys: vec![],
            };
            store.create(&cfg, &AgentSecretEnvs::default()).unwrap();
        }
        let ids: Vec<String> = store.list().unwrap().into_iter().map(|c| c.id).collect();
        assert_eq!(ids, vec!["alpha-agent", "mid-agent", "zebra-agent"]);
    }

    #[test]
    fn multiple_instances_switch_active_at_runtime() {
        let (db, vault) = store_with();
        let store = AgentRegistryStore::with_clock(&db, &vault, fixed_now);
        let mk = |id: &str, command: &str| ExternalAgentConfig {
            id: id.into(),
            display_name: id.into(),
            command: command.into(),
            args: vec![],
            cwd: None,
            env: BTreeMap::new(),
            secret_env_keys: vec![],
        };
        // 多实例：两个不同外部 agent 共存。
        store
            .create(&mk("goose", "goose"), &AgentSecretEnvs::default())
            .unwrap();
        store
            .create(&mk("codex", "codex-acp"), &AgentSecretEnvs::default())
            .unwrap();
        assert_eq!(store.list().unwrap().len(), 2);

        // 初始无活动选择。
        assert_eq!(store.active_id().unwrap(), None);

        // 切换到 goose，再切换到 codex：同一壳运行时替换活动 agent。
        store.set_active("goose").unwrap();
        assert_eq!(store.active_id().unwrap(), Some("goose".to_string()));
        store.set_active("codex").unwrap();
        assert_eq!(store.active_id().unwrap(), Some("codex".to_string()));

        // 不能把活动选择指向未注册 agent。
        assert!(matches!(
            store.set_active("ghost"),
            Err(AgentRegistryError::NotFound(_))
        ));
        // 失败的 set_active 不改变既有选择。
        assert_eq!(store.active_id().unwrap(), Some("codex".to_string()));

        // 清空后回到 None，但注册项都还在。
        store.clear_active().unwrap();
        assert_eq!(store.active_id().unwrap(), None);
        assert_eq!(store.list().unwrap().len(), 2);
    }
}
