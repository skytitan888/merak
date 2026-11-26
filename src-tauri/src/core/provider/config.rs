// SPDX-License-Identifier: MIT

//! Provider 配置领域类型与 SQLite 仓储（E4S2）。
//!
//! 安全模型（与 `core::mcp::config` 同一纪律，见 ADR-0012）：
//! - 非敏感字段（display_name / kind / base_url / default_model）明文入库。
//! - API key 只登记固定键名 `api_key`，其值经 [`crate::core::vault::SecretStore`] 存平台凭据库，
//!   键约定 `provider.<id>.api_key`；数据库、配置文件、日志、Debug 输出中均不出现密钥值。
//! - 删除 provider 时级联清理其保险库密钥，避免孤儿密钥。
//! - 本地无鉴权后端（如 Ollama）允许不设 key：`has_secret` 由保险库是否存在该键决定。
//!
//! 本模块是 tauri-free 领域层：`ProviderKind` 是 core 自己的枚举，与 IPC 边界 DTO
//! （`ipc::types::ProviderKind`）在传输层互转，避免 core 被 specta/serde 线协议绑死。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::error::{ProviderConfigError, ProviderConfigResult};
use crate::core::storage::Db;
use crate::core::vault::SecretStore;

/// 厂商类型。线值落库为 snake_case，与表 CHECK 约束及 IPC DTO 对齐。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    /// OpenAI 官方端点。
    Openai,
    /// Anthropic 官方端点（Messages API）。
    Anthropic,
    /// 任意 OpenAI 兼容自定义 base URL（覆盖 OpenRouter、本地 Ollama、第三方网关）。
    OpenaiCompatible,
}

impl ProviderKind {
    /// 稳定线值（同时用于 SQLite `kind` 列）。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::Openai => "openai",
            ProviderKind::Anthropic => "anthropic",
            ProviderKind::OpenaiCompatible => "openai_compatible",
        }
    }
}

/// 从线值解析；未知值归 `Invalid` 而非静默兜底。实现标准 [`FromStr`] 以便 `str::parse` 与
/// 泛型约束复用，错误类型用本模块的 [`ProviderConfigError`] 而非标准库关联类型。
impl FromStr for ProviderKind {
    type Err = ProviderConfigError;

    fn from_str(raw: &str) -> ProviderConfigResult<Self> {
        match raw {
            "openai" => Ok(ProviderKind::Openai),
            "anthropic" => Ok(ProviderKind::Anthropic),
            "openai_compatible" => Ok(ProviderKind::OpenaiCompatible),
            other => Err(ProviderConfigError::Invalid(format!(
                "unknown provider kind: {other}"
            ))),
        }
    }
}

/// 一个模型 provider 的持久化配置（不含密钥值）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfig {
    /// 稳定唯一标识（小写字母/数字/点/下划线/连字符，仓储校验非空与唯一）。
    pub id: String,
    /// 界面展示名。
    pub display_name: String,
    /// 厂商类型。
    pub kind: ProviderKind,
    /// 自定义 base URL；官方厂商为 None 时由 adapter 用内置默认端点。
    pub base_url: Option<String>,
    /// 默认/最近选用模型 id；未选择为 None。
    pub default_model: Option<String>,
}

impl ProviderConfig {
    /// 不变量校验：id/display_name 非空、id 不含空白；compatible 必须给 base_url。
    pub fn validate(&self) -> ProviderConfigResult<()> {
        if self.id.trim().is_empty() {
            return Err(ProviderConfigError::Invalid(
                "provider id must not be empty".into(),
            ));
        }
        if self.id.chars().any(char::is_whitespace) {
            return Err(ProviderConfigError::Invalid(
                "provider id must not contain whitespace".into(),
            ));
        }
        if self.display_name.trim().is_empty() {
            return Err(ProviderConfigError::Invalid(
                "display_name must not be empty".into(),
            ));
        }
        if self.kind == ProviderKind::OpenaiCompatible {
            match &self.base_url {
                Some(url) if !url.trim().is_empty() => {}
                _ => {
                    return Err(ProviderConfigError::Invalid(
                        "openai_compatible provider requires a non-empty base_url".into(),
                    ));
                }
            }
        }
        if let Some(url) = &self.base_url {
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return Err(ProviderConfigError::Invalid(
                    "base_url must start with http:// or https://".into(),
                ));
            }
        }
        Ok(())
    }

    /// 保险库键约定：`provider.<id>.api_key`。
    #[must_use]
    pub fn vault_key(id: &str) -> String {
        format!("provider.{id}.api_key")
    }
}

/// Provider 配置仓储：组合 SQLite 持久化与保险库，对上层只暴露领域类型。
pub struct ProviderConfigStore<'a> {
    db: &'a Db,
    vault: &'a dyn SecretStore,
    now: Box<dyn Fn() -> f64 + Send + Sync>,
}

// 手写 Debug：引用与函数/trait object 无 Debug，且不能把仓储内部状态格式化出来。
impl fmt::Debug for ProviderConfigStore<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderConfigStore")
            .finish_non_exhaustive()
    }
}

impl<'a> ProviderConfigStore<'a> {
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

    /// 新增一个 provider 配置（不含密钥）；id 重复或校验失败返回错误，不写库。
    pub fn create(&self, config: &ProviderConfig) -> ProviderConfigResult<()> {
        config.validate()?;
        let ts = (self.now)();
        // M0 固定单密钥键名；值在 vault，库里只登记键名。在事务外序列化，
        // 避免 serde_json::Error 无法从 rusqlite 事务闭包的 StorageError 中 `?` 转换。
        let secret_keys_json = serde_json::to_string(&["api_key"])
            .map_err(|e| ProviderConfigError::Serde(e.to_string()))?;
        self.db.with_tx(|tx| {
            let exists: i64 = tx.query_row(
                "SELECT COUNT(*) FROM provider_configs WHERE id = ?1",
                rusqlite::params![config.id],
                |r| r.get(0),
            )?;
            if exists > 0 {
                return Err(crate::core::storage::StorageError::Connection(format!(
                    "duplicate provider id: {}",
                    config.id
                )));
            }
            tx.execute(
                "INSERT INTO provider_configs \
                 (id, display_name, kind, base_url, secret_keys_json, default_model, created_at, updated_at) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                rusqlite::params![
                    config.id,
                    config.display_name,
                    config.kind.as_str(),
                    config.base_url,
                    secret_keys_json,
                    config.default_model,
                    ts,
                    ts,
                ],
            )?;
            Ok(())
        })?;
        Ok(())
    }

    /// 全量替换一个已存在 provider 的非敏感配置；密钥单独走 [`Self::set_api_key`]。
    pub fn update(&self, config: &ProviderConfig) -> ProviderConfigResult<()> {
        config.validate()?;
        let ts = (self.now)();
        let affected = self.db.with_tx(|tx| {
            let n = tx.execute(
                "UPDATE provider_configs SET display_name=?2, kind=?3, base_url=?4, \
                 default_model=?5, updated_at=?6 WHERE id=?1",
                rusqlite::params![
                    config.id,
                    config.display_name,
                    config.kind.as_str(),
                    config.base_url,
                    config.default_model,
                    ts,
                ],
            )?;
            Ok(n)
        })?;
        if affected == 0 {
            return Err(ProviderConfigError::NotFound(config.id.clone()));
        }
        Ok(())
    }

    /// 写入/轮换 API key 到保险库（provider 必须已存在）。空字符串视为清除密钥。
    pub fn set_api_key(&self, id: &str, api_key: &str) -> ProviderConfigResult<()> {
        // 存在性校验，避免给孤儿 id 写密钥。
        if self.get(id).is_err() {
            return Err(ProviderConfigError::NotFound(id.to_string()));
        }
        let key = ProviderConfig::vault_key(id);
        if api_key.is_empty() {
            self.vault.delete_secret(&key)?;
        } else {
            self.vault.set_secret(&key, api_key)?;
        }
        Ok(())
    }

    /// 读取 API key 明文；仅供 adapter 装配与连通性自测在受控路径调用，绝不进 IPC 返回值。
    /// 键不存在（本地无鉴权后端）返回 None。
    pub fn get_api_key(&self, id: &str) -> ProviderConfigResult<Option<String>> {
        match self.vault.get_secret(&ProviderConfig::vault_key(id)) {
            Ok(value) => Ok(Some(value)),
            Err(crate::core::vault::VaultError::NotFound(_)) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// 该 provider 是否已在保险库存有 key（IPC 只回布尔态，不回明文）。
    pub fn has_secret(&self, id: &str) -> ProviderConfigResult<bool> {
        match self.vault.exists(&ProviderConfig::vault_key(id)) {
            Ok(flag) => Ok(flag),
            Err(e) => Err(e.into()),
        }
    }

    /// 删除 provider 并级联清理保险库密钥；不存在返回 NotFound。
    pub fn delete(&self, id: &str) -> ProviderConfigResult<()> {
        // 先确认存在，给出与 MCP 仓储一致的 NotFound 语义。
        let _config = self.get(id)?;
        let affected = self.db.with_tx(|tx| {
            Ok(tx.execute(
                "DELETE FROM provider_configs WHERE id = ?1",
                rusqlite::params![id],
            )?)
        })?;
        if affected == 0 {
            return Err(ProviderConfigError::NotFound(id.to_string()));
        }
        // 删除幂等：键已不在 vault 也不视为错误。
        self.vault.delete_secret(&ProviderConfig::vault_key(id))?;
        Ok(())
    }

    /// 读取单个 provider 配置（不含密钥值）。
    pub fn get(&self, id: &str) -> ProviderConfigResult<ProviderConfig> {
        let row = self.db.with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, display_name, kind, base_url, default_model \
                 FROM provider_configs WHERE id = ?1",
            )?;
            Ok(stmt.query_row(rusqlite::params![id], row_to_config))
        });
        match row {
            Ok(Ok(cfg)) => Ok(cfg),
            Ok(Err(rusqlite::Error::QueryReturnedNoRows)) => {
                Err(ProviderConfigError::NotFound(id.to_string()))
            }
            Ok(Err(e)) => Err(e.into()),
            Err(e) => Err(e.into()),
        }
    }

    /// 列出全部 provider，按 id 排序（不含密钥值）。
    pub fn list(&self) -> ProviderConfigResult<Vec<ProviderConfig>> {
        let rows = self.db.with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, display_name, kind, base_url, default_model \
                 FROM provider_configs ORDER BY id ASC",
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
}

/// 当前 Unix epoch 毫秒（f64，与 IPC/SQLite REAL 约定一致）。
fn now_epoch_ms() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// 行映射：把五列还原为领域配置。
fn row_to_config(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProviderConfig> {
    let id: String = row.get(0)?;
    let display_name: String = row.get(1)?;
    let kind_raw: String = row.get(2)?;
    let base_url: Option<String> = row.get(3)?;
    let default_model: Option<String> = row.get(4)?;
    let kind = ProviderKind::from_str(&kind_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(ProviderConfig {
        id,
        display_name,
        kind,
        base_url,
        default_model,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::vault::InMemorySecretStore;

    fn fixed_now() -> f64 {
        1_700_000_000_000.0
    }

    fn store_with() -> (Db, InMemorySecretStore) {
        (Db::open_in_memory().unwrap(), InMemorySecretStore::new())
    }

    fn sample_config() -> ProviderConfig {
        ProviderConfig {
            id: "agnes".into(),
            display_name: "Agnes Gateway".into(),
            kind: ProviderKind::OpenaiCompatible,
            base_url: Some("https://apihub.agnes-ai.com/v1".into()),
            default_model: Some("agnes-3.0-flash".into()),
        }
    }

    #[test]
    fn kind_roundtrips_stable_wire_values() {
        for kind in [
            ProviderKind::Openai,
            ProviderKind::Anthropic,
            ProviderKind::OpenaiCompatible,
        ] {
            let wire = kind.as_str();
            assert_eq!(ProviderKind::from_str(wire).unwrap(), kind);
        }
        assert!(ProviderKind::from_str("nope").is_err());
    }

    #[test]
    fn create_persists_config_and_api_key_goes_to_vault_not_db() {
        let (db, vault) = store_with();
        let store = ProviderConfigStore::with_clock(&db, &vault, fixed_now);
        store.create(&sample_config()).unwrap();
        store.set_api_key("agnes", "sk-secret-123").unwrap();

        let loaded = store.get("agnes").unwrap();
        assert_eq!(loaded, sample_config());
        assert!(store.has_secret("agnes").unwrap());
        assert_eq!(
            vault.get_secret("provider.agnes.api_key").unwrap(),
            "sk-secret-123"
        );
        // get_api_key 仅受控路径可读明文。
        assert_eq!(
            store.get_api_key("agnes").unwrap().as_deref(),
            Some("sk-secret-123")
        );

        // 数据库任何文本列都不含密钥值。
        let dump: String = db
            .with_conn(|c| {
                Ok(c.query_row(
                    "SELECT id || display_name || kind || COALESCE(base_url,'') || \
                     COALESCE(default_model,'') || secret_keys_json FROM provider_configs WHERE id='agnes'",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert!(dump.contains("api_key")); // 键名在
        assert!(!dump.contains("sk-secret-123")); // 值不在
    }

    #[test]
    fn create_rejects_duplicate_and_invalid_config() {
        let (db, vault) = store_with();
        let store = ProviderConfigStore::with_clock(&db, &vault, fixed_now);
        store.create(&sample_config()).unwrap();

        let dup = store.create(&sample_config());
        assert!(matches!(dup, Err(ProviderConfigError::Storage(_))));

        let mut bad = sample_config();
        bad.id = "has space".into();
        assert!(matches!(
            store.create(&bad),
            Err(ProviderConfigError::Invalid(_))
        ));

        // compatible 缺 base_url 非法。
        let mut no_url = sample_config();
        no_url.id = "local".into();
        no_url.base_url = None;
        assert!(matches!(
            store.create(&no_url),
            Err(ProviderConfigError::Invalid(_))
        ));

        // base_url 必须是 http(s)。
        let mut bad_url = sample_config();
        bad_url.id = "weird".into();
        bad_url.base_url = Some("ftp://x".into());
        assert!(matches!(
            store.create(&bad_url),
            Err(ProviderConfigError::Invalid(_))
        ));
    }

    #[test]
    fn local_provider_may_have_no_key_and_has_secret_reflects_it() {
        let (db, vault) = store_with();
        let store = ProviderConfigStore::with_clock(&db, &vault, fixed_now);
        let cfg = ProviderConfig {
            id: "ollama".into(),
            display_name: "Local Ollama".into(),
            kind: ProviderKind::OpenaiCompatible,
            base_url: Some("http://localhost:11434/v1".into()),
            default_model: None,
        };
        store.create(&cfg).unwrap();
        assert!(!store.has_secret("ollama").unwrap());
        assert_eq!(store.get_api_key("ollama").unwrap(), None);
        // 给本地后端也可以后补 key。
        store.set_api_key("ollama", "tok").unwrap();
        assert!(store.has_secret("ollama").unwrap());
    }

    #[test]
    fn set_api_key_on_missing_provider_is_not_found() {
        let (db, vault) = store_with();
        let store = ProviderConfigStore::with_clock(&db, &vault, fixed_now);
        assert!(matches!(
            store.set_api_key("ghost", "x"),
            Err(ProviderConfigError::NotFound(_))
        ));
    }

    #[test]
    fn empty_api_key_clears_the_vault_secret() {
        let (db, vault) = store_with();
        let store = ProviderConfigStore::with_clock(&db, &vault, fixed_now);
        store.create(&sample_config()).unwrap();
        store.set_api_key("agnes", "sk").unwrap();
        assert!(store.has_secret("agnes").unwrap());
        store.set_api_key("agnes", "").unwrap();
        assert!(!store.has_secret("agnes").unwrap());
        assert!(matches!(
            vault.get_secret("provider.agnes.api_key"),
            Err(crate::core::vault::VaultError::NotFound(_))
        ));
    }

    #[test]
    fn update_changes_non_secret_fields_and_delete_cascades_vault() {
        let (db, vault) = store_with();
        let store = ProviderConfigStore::with_clock(&db, &vault, fixed_now);
        store.create(&sample_config()).unwrap();
        store.set_api_key("agnes", "sk").unwrap();

        let updated = ProviderConfig {
            display_name: "Agnes Renamed".into(),
            default_model: Some("agnes-2.5-flash".into()),
            ..sample_config()
        };
        store.update(&updated).unwrap();
        assert_eq!(store.get("agnes").unwrap().display_name, "Agnes Renamed");
        // 更新非敏感配置不动密钥。
        assert!(store.has_secret("agnes").unwrap());

        store.delete("agnes").unwrap();
        assert!(matches!(
            store.get("agnes"),
            Err(ProviderConfigError::NotFound(_))
        ));
        assert!(matches!(
            vault.get_secret("provider.agnes.api_key"),
            Err(crate::core::vault::VaultError::NotFound(_))
        ));
        // 重复删除 NotFound。
        assert!(matches!(
            store.delete("agnes"),
            Err(ProviderConfigError::NotFound(_))
        ));
    }

    #[test]
    fn list_returns_all_sorted_by_id() {
        let (db, vault) = store_with();
        let store = ProviderConfigStore::with_clock(&db, &vault, fixed_now);
        for (id, url) in [
            ("zebra", "https://z.example/v1"),
            ("alpha", "https://a.example/v1"),
        ] {
            store
                .create(&ProviderConfig {
                    id: id.into(),
                    display_name: id.into(),
                    kind: ProviderKind::OpenaiCompatible,
                    base_url: Some(url.into()),
                    default_model: None,
                })
                .unwrap();
        }
        let ids: Vec<String> = store.list().unwrap().into_iter().map(|c| c.id).collect();
        assert_eq!(ids, vec!["alpha", "zebra"]);
    }
}
