// SPDX-License-Identifier: MIT

//! MCP server 配置领域类型与 SQLite 仓储（E5S2）。
//!
//! 安全模型（见 ADR-0012）：
//! - 非敏感环境变量放 [`McpServerConfig::env`]，明文随配置入库（`env_json` 列）。
//! - 敏感环境变量只登记**变量名**于 [`McpServerConfig::secret_env_keys`]，其值经
//!   [`crate::core::vault::SecretStore`] 存平台凭据库，键约定
//!   `mcp.<server_id>.env.<var>`；数据库、配置文件、日志中均不出现该值。
//! - 删除 server 时级联清理其在保险库中的全部密钥，避免孤儿密钥。

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::error::{McpConfigError, McpConfigResult};
use crate::core::storage::Db;
use crate::core::vault::SecretStore;

/// 一个 stdio MCP server 的持久化配置（不含密钥值）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerConfig {
    /// 稳定唯一标识（小写字母/数字/连字符，仓储层校验非空与唯一）。
    pub id: String,
    /// 界面展示名。
    pub display_name: String,
    /// 可执行命令（如 `npx`、`uvx` 或绝对路径）。
    pub command: String,
    /// 命令参数，按顺序传递。
    pub args: Vec<String>,
    /// 非敏感环境变量（明文入库）。
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// 需要从保险库注入的环境变量名（只存键名，值在 vault）。
    #[serde(default)]
    pub secret_env_keys: Vec<String>,
}

impl McpServerConfig {
    /// 不变量校验：id/command/display_name 非空，id 不含空白，密钥键名不含 `=`。
    pub fn validate(&self) -> McpConfigResult<()> {
        if self.id.trim().is_empty() {
            return Err(McpConfigError::Invalid(
                "server id must not be empty".into(),
            ));
        }
        if self.id.chars().any(char::is_whitespace) {
            return Err(McpConfigError::Invalid(
                "server id must not contain whitespace".into(),
            ));
        }
        if self.command.trim().is_empty() {
            return Err(McpConfigError::Invalid("command must not be empty".into()));
        }
        if self.display_name.trim().is_empty() {
            return Err(McpConfigError::Invalid(
                "display_name must not be empty".into(),
            ));
        }
        for key in &self.secret_env_keys {
            if key.trim().is_empty() || key.contains('=') {
                return Err(McpConfigError::Invalid(format!(
                    "secret env key is invalid: {key:?}"
                )));
            }
        }
        Ok(())
    }

    /// 保险库键约定：`mcp.<server_id>.env.<var>`。
    #[must_use]
    pub fn vault_key(server_id: &str, var: &str) -> String {
        format!("mcp.{server_id}.env.{var}")
    }
}

/// 创建/更新 server 时附带的密钥环境变量值（仅在写路径出现，不持久化到 SQLite）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SecretEnvs {
    /// 变量名 → 明文值；仓储把每个值写入保险库，然后只把变量名存进配置。
    pub values: BTreeMap<String, String>,
}

/// MCP 配置仓储：组合 SQLite 持久化与保险库，对上层只暴露领域类型。
pub struct McpConfigStore<'a> {
    db: &'a Db,
    vault: &'a dyn SecretStore,
    now: Box<dyn Fn() -> f64 + Send + Sync>,
}

// 手写 Debug：引用与函数/trait object 无 Debug，且不能把仓储内部状态格式化出来。
impl fmt::Debug for McpConfigStore<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpConfigStore").finish_non_exhaustive()
    }
}

impl<'a> McpConfigStore<'a> {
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

    /// 新增一个 server；id 重复或校验失败返回错误，不写库。
    pub fn create(&self, config: &McpServerConfig, secrets: &SecretEnvs) -> McpConfigResult<()> {
        config.validate()?;
        // 先校验所有密钥键名与提交值一致（声明了键就必须给值，反之多余值拒绝）。
        self.check_secret_keys(config, secrets)?;

        // JSON 序列化在事务外完成：闭包只允许返回 StorageError，serde 错误不归存储层。
        let args_json = serde_json::to_string(&config.args)?;
        let env_json = serde_json::to_string(&config.env)?;
        let secret_keys_json = serde_json::to_string(&config.secret_env_keys)?;

        let ts = (self.now)();
        self.db.with_tx(|tx| {
            let exists: i64 = tx.query_row(
                "SELECT COUNT(*) FROM mcp_servers WHERE id = ?1",
                rusqlite::params![config.id],
                |r| r.get(0),
            )?;
            if exists > 0 {
                // 用唯一约束语义表达"重复"：插入会因 PRIMARY KEY 冲突失败，这里提前判定，
                // 但闭包只能抛 StorageError，故在事务外再做一次权威重复检查（见下）。
                return Err(crate::core::storage::StorageError::Connection(format!(
                    "duplicate mcp server id: {}",
                    config.id
                )));
            }
            tx.execute(
                "INSERT INTO mcp_servers \
                 (id, display_name, command, args_json, env_json, secret_env_keys_json, created_at, updated_at) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                rusqlite::params![
                    config.id,
                    config.display_name,
                    config.command,
                    args_json,
                    env_json,
                    secret_keys_json,
                    ts,
                    ts,
                ],
            )?;
            Ok(())
        }).map_err(|e| self.map_storage_duplicate(e, &config.id))?;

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
    ) -> McpConfigError {
        if let crate::core::storage::StorageError::Connection(msg) = &e {
            if msg.contains("duplicate mcp server id") {
                return McpConfigError::Invalid(format!("MCP server id already exists: {id}"));
            }
        }
        McpConfigError::from(e)
    }

    /// 全量替换一个已存在 server 的配置；密钥按新声明集合同步（新增写入、消失的删除）。
    pub fn update(&self, config: &McpServerConfig, secrets: &SecretEnvs) -> McpConfigResult<()> {
        config.validate()?;
        self.check_secret_keys(config, secrets)?;

        // 先取旧配置，用于回收被移除的密钥键；不存在直接 NotFound。
        let previous = self.get(&config.id)?;
        let args_json = serde_json::to_string(&config.args)?;
        let env_json = serde_json::to_string(&config.env)?;
        let secret_keys_json = serde_json::to_string(&config.secret_env_keys)?;

        let ts = (self.now)();
        let affected = self.db.with_tx(|tx| {
            let n = tx.execute(
                "UPDATE mcp_servers SET display_name=?2, command=?3, args_json=?4, env_json=?5, \
                 secret_env_keys_json=?6, updated_at=?7 WHERE id=?1",
                rusqlite::params![
                    config.id,
                    config.display_name,
                    config.command,
                    args_json,
                    env_json,
                    secret_keys_json,
                    ts,
                ],
            )?;
            Ok(n)
        })?;
        if affected == 0 {
            return Err(McpConfigError::NotFound(config.id.clone()));
        }

        // 删除旧集合中不再声明的键。
        for old_key in &previous.secret_env_keys {
            if !config.secret_env_keys.contains(old_key) {
                self.vault
                    .delete_secret(&McpServerConfig::vault_key(&config.id, old_key))?;
            }
        }
        // 写入本次提交的密钥值（覆盖同名）。
        self.write_secrets(&config.id, secrets)?;
        Ok(())
    }

    /// 删除 server 并级联清理其保险库密钥；不存在返回 NotFound。
    pub fn delete(&self, id: &str) -> McpConfigResult<()> {
        let config = self.get(id)?;
        let affected = self.db.with_tx(|tx| {
            Ok(tx.execute(
                "DELETE FROM mcp_servers WHERE id = ?1",
                rusqlite::params![id],
            )?)
        })?;
        if affected == 0 {
            return Err(McpConfigError::NotFound(id.to_string()));
        }
        for key in &config.secret_env_keys {
            // 删除幂等：键已不在 vault 也不视为错误。
            self.vault
                .delete_secret(&McpServerConfig::vault_key(id, key))?;
        }
        Ok(())
    }

    /// 读取单个 server 配置（不含密钥值）。
    pub fn get(&self, id: &str) -> McpConfigResult<McpServerConfig> {
        let row = self.db.with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, display_name, command, args_json, env_json, secret_env_keys_json \
                 FROM mcp_servers WHERE id = ?1",
            )?;
            Ok(stmt.query_row(rusqlite::params![id], row_to_config))
        });
        match row {
            Ok(Ok(cfg)) => Ok(cfg),
            // with_conn 成功但 query_row 无行：rusqlite 错误被包在 Ok 里。
            Ok(Err(rusqlite::Error::QueryReturnedNoRows)) => {
                Err(McpConfigError::NotFound(id.to_string()))
            }
            Ok(Err(e)) => Err(e.into()),
            Err(e) => Err(e.into()),
        }
    }

    /// 列出全部 server，按 id 排序（不含密钥值）。
    pub fn list(&self) -> McpConfigResult<Vec<McpServerConfig>> {
        let rows = self.db.with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, display_name, command, args_json, env_json, secret_env_keys_json \
                 FROM mcp_servers ORDER BY id ASC",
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
    pub fn resolved_env(&self, id: &str) -> McpConfigResult<BTreeMap<String, String>> {
        let config = self.get(id)?;
        let mut env = config.env.clone();
        for key in &config.secret_env_keys {
            let value = self
                .vault
                .get_secret(&McpServerConfig::vault_key(id, key))?;
            let _ = env.insert(key.clone(), value);
        }
        Ok(env)
    }

    /// 校验声明的密钥键集合与提交的值集合完全一致。
    fn check_secret_keys(
        &self,
        config: &McpServerConfig,
        secrets: &SecretEnvs,
    ) -> McpConfigResult<()> {
        for declared in &config.secret_env_keys {
            if !secrets.values.contains_key(declared) {
                return Err(McpConfigError::Invalid(format!(
                    "missing value for declared secret env: {declared}"
                )));
            }
        }
        for provided in secrets.values.keys() {
            if !config.secret_env_keys.contains(provided) {
                return Err(McpConfigError::Invalid(format!(
                    "secret value provided for undeclared env key: {provided}"
                )));
            }
        }
        Ok(())
    }

    /// 把提交的密钥值逐个写入保险库。
    fn write_secrets(&self, server_id: &str, secrets: &SecretEnvs) -> McpConfigResult<()> {
        for (var, value) in &secrets.values {
            self.vault
                .set_secret(&McpServerConfig::vault_key(server_id, var), value)?;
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

/// 行映射：把六列还原为领域配置。
fn row_to_config(row: &rusqlite::Row<'_>) -> rusqlite::Result<McpServerConfig> {
    let id: String = row.get(0)?;
    let display_name: String = row.get(1)?;
    let command: String = row.get(2)?;
    let args_json: String = row.get(3)?;
    let env_json: String = row.get(4)?;
    let secret_keys_json: String = row.get(5)?;
    let args: Vec<String> = serde_json::from_str(&args_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let env: BTreeMap<String, String> = serde_json::from_str(&env_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let secret_env_keys: Vec<String> = serde_json::from_str(&secret_keys_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(McpServerConfig {
        id,
        display_name,
        command,
        args,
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

    fn sample_config() -> McpServerConfig {
        McpServerConfig {
            id: "fetch".into(),
            display_name: "Fetch Server".into(),
            command: "uvx".into(),
            args: vec!["mcp-server-fetch".into()],
            env: BTreeMap::from([("HTTP_PROXY".to_string(), "http://proxy:7890".to_string())]),
            secret_env_keys: vec!["API_TOKEN".to_string()],
        }
    }

    fn store_with() -> (Db, InMemorySecretStore) {
        (Db::open_in_memory().unwrap(), InMemorySecretStore::new())
    }

    #[test]
    fn create_persists_config_and_secret_in_vault_not_db() {
        let (db, vault) = store_with();
        let store = McpConfigStore::with_clock(&db, &vault, fixed_now);
        let secrets = SecretEnvs {
            values: BTreeMap::from([("API_TOKEN".to_string(), "sk-secret-123".to_string())]),
        };
        store.create(&sample_config(), &secrets).unwrap();

        let loaded = store.get("fetch").unwrap();
        assert_eq!(loaded, sample_config());

        // 密钥进了保险库，且能解析进环境。
        assert_eq!(
            vault.get_secret("mcp.fetch.env.API_TOKEN").unwrap(),
            "sk-secret-123"
        );
        let env = store.resolved_env("fetch").unwrap();
        assert_eq!(env.get("API_TOKEN").unwrap(), "sk-secret-123");
        assert_eq!(env.get("HTTP_PROXY").unwrap(), "http://proxy:7890");

        // 数据库 JSON 列不含密钥值。
        let raw: String = db
            .with_conn(|c| {
                Ok(c.query_row(
                    "SELECT secret_env_keys_json FROM mcp_servers WHERE id='fetch'",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert!(raw.contains("API_TOKEN"));
        assert!(!raw.contains("sk-secret-123"));
    }

    #[test]
    fn create_rejects_duplicate_id_and_invalid_config() {
        let (db, vault) = store_with();
        let store = McpConfigStore::with_clock(&db, &vault, fixed_now);
        let secrets = SecretEnvs::default();
        let mut cfg = sample_config();
        cfg.secret_env_keys.clear();
        store.create(&cfg, &secrets).unwrap();

        let dup = store.create(&cfg, &secrets);
        assert!(matches!(dup, Err(McpConfigError::Invalid(_))));

        let mut bad = cfg.clone();
        bad.id = "has space".into();
        assert!(matches!(
            store.create(&bad, &secrets),
            Err(McpConfigError::Invalid(_))
        ));
        let mut empty_cmd = cfg.clone();
        empty_cmd.id = "other".into();
        empty_cmd.command = "  ".into();
        assert!(matches!(
            store.create(&empty_cmd, &secrets),
            Err(McpConfigError::Invalid(_))
        ));
    }

    #[test]
    fn secret_key_and_value_sets_must_match() {
        let (db, vault) = store_with();
        let store = McpConfigStore::with_clock(&db, &vault, fixed_now);
        // 声明了键但没给值。
        let missing = store.create(&sample_config(), &SecretEnvs::default());
        assert!(matches!(missing, Err(McpConfigError::Invalid(_))));
        // 给了未声明的键。
        let cfg = McpServerConfig {
            secret_env_keys: vec![],
            ..sample_config()
        };
        let extra = store.create(
            &cfg,
            &SecretEnvs {
                values: BTreeMap::from([("GHOST".to_string(), "x".to_string())]),
            },
        );
        assert!(matches!(extra, Err(McpConfigError::Invalid(_))));
        // 失败后不留库记录。
        assert!(matches!(
            store.get("fetch"),
            Err(McpConfigError::NotFound(_))
        ));
    }

    #[test]
    fn update_syncs_secret_set_add_and_remove() {
        let (db, vault) = store_with();
        let store = McpConfigStore::with_clock(&db, &vault, fixed_now);
        store
            .create(
                &sample_config(),
                &SecretEnvs {
                    values: BTreeMap::from([("API_TOKEN".to_string(), "v1".to_string())]),
                },
            )
            .unwrap();

        // 新配置：去掉 API_TOKEN，新增 NEW_KEY，改明文 env。
        let updated = McpServerConfig {
            env: BTreeMap::new(),
            secret_env_keys: vec!["NEW_KEY".to_string()],
            ..sample_config()
        };
        store
            .update(
                &updated,
                &SecretEnvs {
                    values: BTreeMap::from([("NEW_KEY".to_string(), "v2".to_string())]),
                },
            )
            .unwrap();

        // 旧密钥已级联删除，新密钥可读。
        assert!(matches!(
            vault.get_secret("mcp.fetch.env.API_TOKEN"),
            Err(crate::core::vault::VaultError::NotFound(_))
        ));
        assert_eq!(vault.get_secret("mcp.fetch.env.NEW_KEY").unwrap(), "v2");
        let env = store.resolved_env("fetch").unwrap();
        assert!(!env.contains_key("HTTP_PROXY"));
        assert_eq!(env.get("NEW_KEY").unwrap(), "v2");
    }

    #[test]
    fn delete_cascades_vault_secrets_and_get_missing_is_not_found() {
        let (db, vault) = store_with();
        let store = McpConfigStore::with_clock(&db, &vault, fixed_now);
        store
            .create(
                &sample_config(),
                &SecretEnvs {
                    values: BTreeMap::from([("API_TOKEN".to_string(), "v".to_string())]),
                },
            )
            .unwrap();

        store.delete("fetch").unwrap();
        assert!(matches!(
            store.get("fetch"),
            Err(McpConfigError::NotFound(_))
        ));
        assert!(matches!(
            vault.get_secret("mcp.fetch.env.API_TOKEN"),
            Err(crate::core::vault::VaultError::NotFound(_))
        ));
        // 重复删除幂等语义之外：第二次应 NotFound。
        assert!(matches!(
            store.delete("fetch"),
            Err(McpConfigError::NotFound(_))
        ));
    }

    #[test]
    fn missing_secret_at_resolve_is_an_error_not_empty_value() {
        let (db, vault) = store_with();
        let store = McpConfigStore::with_clock(&db, &vault, fixed_now);
        store
            .create(
                &sample_config(),
                &SecretEnvs {
                    values: BTreeMap::from([("API_TOKEN".to_string(), "v".to_string())]),
                },
            )
            .unwrap();
        // 模拟保险库密钥被外部清掉。
        vault.delete_secret("mcp.fetch.env.API_TOKEN").unwrap();
        assert!(matches!(
            store.resolved_env("fetch"),
            Err(McpConfigError::Vault(_))
        ));
    }

    #[test]
    fn list_returns_all_sorted_by_id() {
        let (db, vault) = store_with();
        let store = McpConfigStore::with_clock(&db, &vault, fixed_now);
        for id in ["zebra", "alpha", "mid"] {
            let cfg = McpServerConfig {
                id: id.into(),
                display_name: id.into(),
                command: "cmd".into(),
                args: vec![],
                env: BTreeMap::new(),
                secret_env_keys: vec![],
            };
            store.create(&cfg, &SecretEnvs::default()).unwrap();
        }
        let ids: Vec<String> = store.list().unwrap().into_iter().map(|c| c.id).collect();
        assert_eq!(ids, vec!["alpha", "mid", "zebra"]);
    }
}
