// SPDX-License-Identifier: MIT

//! 应用配置持久化（E3S2）。
//!
//! 职责：
//! - 配置以 JSON 落盘（应用数据目录下的单个文件，路径由 Tauri 命令层解析后传入，core 不碰路径 API）；
//! - 带 `schemaVersion` 版本号与迁移入口（M0 仅 v1，迁移函数按版本 match 扩展）；
//! - **默认安全值**：遥测关、Strict 审批、无激活 provider、主题跟随系统；
//! - 所有写操作只经 [`ConfigStore::update`] 单写入口（读-改-原子落盘），禁止外部直接写文件。
//!
//! 分层：本模块的类型是纯领域模型，只 derive serde，不知道 IPC/specta/Tauri；
//! 边界 DTO（`crate::ipc::types`）与本类型的互转在 ipc 层完成。
//! JSON 键用 camelCase、枚举值用 snake_case，与 IPC 线协议保持同形，降低映射成本。

mod error;

pub use error::{ConfigError, ConfigResult};

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 当前配置 schema 版本。新增破坏性字段时 +1 并在 [`ConfigStore::migrate`] 补分支。
///
/// 历史：v1（E3S2 初版五字段）→ v2（M1S15 新增 `trusted_tools` 始终允许授权列表）
/// → v3（M1S31 新增 `data_egress_enabled`/`model_training_enabled` 两个隐私开关，默认关）
/// → v4（M1S7 新增可自定义全局快捷键 `hotkey`，默认 Ctrl+Shift+M）
/// → v5（M1S6 新增界面语言 `language`，默认英文 en，zh-CN 预留）。
/// 注意这是 AppConfig **JSON 文件**的 schema 版本，与 SQLite 的 `user_version`（当前 11）
/// 是两套独立版本号——本模块不碰数据库迁移。
pub const CURRENT_SCHEMA_VERSION: u32 = 5;

/// 默认全局快捷键（M1S7）：与 `ipc::system::DEFAULT_HOTKEY` 同值，在 core 内独立定义避免
/// core 反向依赖 ipc；解析/校验在 ipc 层的 HotkeySpec 完成，这里只存线格式字符串。
pub const DEFAULT_HOTKEY: &str = "Ctrl+Shift+M";

/// 默认界面语言（M1S6，海外先行英文优先）：BCP-47 风格线格式，当前支持 `en` 与 `zh-CN`。
pub const DEFAULT_LANGUAGE: &str = "en";

/// 当前支持的界面语言白名单（M1S6）。写入时按此 fail-closed 校验，未知语言拒绝落盘，
/// 避免前端拿到无法解析的 locale 后静默回落；新增语言须同时补前端字典与本常量。
pub const SUPPORTED_LANGUAGES: &[&str] = &["en", "zh-CN"];

/// 判断一个语言线格式是否在白名单内（区分大小写，BCP-47 规范本身区分 region 子标签）。
#[must_use]
pub fn is_supported_language(language: &str) -> bool {
    SUPPORTED_LANGUAGES.contains(&language)
}

/// 审批档位（与 `ipc::types::ApprovalMode` 同形，值域一致）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalMode {
    /// 每个有副作用动作都询问（默认安全值）。
    Strict,
    /// 低风险自动、高风险仍硬暂停。
    Balanced,
}

/// 主题偏好。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    Dark,
    Light,
    System,
}

/// 一条「始终允许」授权（M1S15）：用户对某个 MCP 工具显式放行，Balanced/Strict 下命中即
/// 自动 Allow，不再弹审批。硬暂停四动作仍由 [`crate::core::policy`] 在求值层强制 Ask，
/// 授权只对**非硬暂停**工具实际生效（即使被记入也不会绕过硬规则，见 PolicyApprovalGate）。
///
/// 以 `server_id` + `tool` 组合作为稳定键（与审计 target `mcp.{server}.{tool}` 同源），
/// 不存敏感参数；`granted_at` 是 Unix epoch 毫秒，供 UI 排序与审计追溯。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedToolGrant {
    /// MCP server id。
    pub server_id: String,
    /// 工具名（不含 server 前缀）。
    pub tool: String,
    /// 授权时间，Unix epoch 毫秒。
    pub granted_at: f64,
}

impl TrustedToolGrant {
    /// 授权的稳定键，供集合判重用。
    #[must_use]
    pub fn key(server_id: &str, tool: &str) -> String {
        format!("{server_id}\u{1f}{tool}")
    }

    /// 本条授权的键。
    #[must_use]
    pub fn grant_key(&self) -> String {
        Self::key(&self.server_id, &self.tool)
    }
}

/// 应用配置根对象（领域模型）。字段顺序即 JSON 字段顺序。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    /// 配置 schema 版本，迁移机制据此判断。
    pub schema_version: u32,
    /// 遥测总开关，默认 false（默认安全值）。
    pub telemetry_enabled: bool,
    /// 审批档位，默认 Strict。
    pub approval_mode: ApprovalMode,
    /// 当前选中的 provider id，未配置为 None。
    pub active_provider_id: Option<String>,
    /// 全局主题，默认跟随系统。
    pub theme: ThemePreference,
    /// 「始终允许」工具授权列表（M1S15，schema v2 新增）；默认空=最小权限。
    #[serde(default)]
    pub trusted_tools: Vec<TrustedToolGrant>,
    /// 允许数据出境（M1S31，schema v3 新增）：默认 false=本地优先，任何跨境/出站同步关闭。
    #[serde(default)]
    pub data_egress_enabled: bool,
    /// 允许将本地数据用于模型训练/改进（M1S31，schema v3 新增）：默认 false=默认不进训练。
    #[serde(default)]
    pub model_training_enabled: bool,
    /// 全局快捷键线格式（M1S7，schema v4 新增），默认 Ctrl+Shift+M；非法值由 ipc 层回退默认。
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    /// 界面语言 BCP-47 线格式（M1S6，schema v5 新增），默认 en（英文优先），zh-CN 预留；
    /// 仅影响前端文案，技术标识符（provider id、API key、审计 action 码）不翻译。
    #[serde(default = "default_language")]
    pub language: String,
}

/// serde `default` 需要函数路径而非 const，提供默认快捷键。
fn default_hotkey() -> String {
    DEFAULT_HOTKEY.to_string()
}

/// serde `default` 需要函数路径而非 const，提供默认界面语言。
fn default_language() -> String {
    DEFAULT_LANGUAGE.to_string()
}

impl Default for AppConfig {
    /// 默认安全值：遥测关、Strict 审批、最小权限（无激活 provider、无工具授权）、主题跟随系统。
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            telemetry_enabled: false,
            approval_mode: ApprovalMode::Strict,
            active_provider_id: None,
            theme: ThemePreference::System,
            trusted_tools: Vec::new(),
            data_egress_enabled: false,
            model_training_enabled: false,
            hotkey: DEFAULT_HOTKEY.to_string(),
            language: DEFAULT_LANGUAGE.to_string(),
        }
    }
}

/// 配置存储句柄，绑定一个 JSON 文件路径；可作为 Tauri State 共享（无可变内部状态，Send + Sync）。
#[derive(Debug)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    /// 绑定配置文件路径（不立即读盘、不创建文件）。
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// 读取配置；文件不存在时返回默认值（不写盘，首次 [`Self::update`] 才创建文件）。
    pub fn load(&self) -> ConfigResult<AppConfig> {
        if !self.path.exists() {
            return Ok(AppConfig::default());
        }
        let raw = fs::read_to_string(&self.path)?;
        // 先反序列化为带版本号的中间形态，便于按版本迁移。
        let mut value: serde_json::Value = serde_json::from_str(&raw)?;
        let version = value
            .get("schemaVersion")
            .and_then(serde_json::Value::as_u64)
            .ok_or(ConfigError::Migration("missing schemaVersion".into()))?
            as u32;

        if version > CURRENT_SCHEMA_VERSION {
            return Err(ConfigError::Migration(format!(
                "config schemaVersion {version} is newer than supported {CURRENT_SCHEMA_VERSION}"
            )));
        }

        // 迁移前自动备份旧文件（仅当确有版本落差时），备份与配置同目录、带原版本号后缀。
        // 备份失败不阻断迁移（只读兜底），但用 tracing 留痕，避免半迁移后无法回滚。
        if version < CURRENT_SCHEMA_VERSION {
            self.backup_before_migration(version);
        }

        value = Self::migrate(value, version)?;
        let config: AppConfig = serde_json::from_value(value)?;
        Ok(config)
    }

    /// 迁移前把当前配置文件复制为 `config.v{version}.bak.json`；已存在同名备份则保留最早一份。
    fn backup_before_migration(&self, version: u32) {
        let Some(dir) = self.path.parent() else {
            return;
        };
        let backup = dir.join(format!("config.v{version}.bak.json"));
        if backup.exists() {
            return;
        }
        if let Err(err) = fs::copy(&self.path, &backup) {
            tracing::warn!(
                path = %backup.display(),
                error = %err,
                "config pre-migration backup failed; continuing with migration"
            );
        }
    }

    /// 版本迁移入口。v1→v2（M1S15）补 `trustedTools: []`；v2→v3（M1S31）补两个隐私开关，
    /// 均显式落安全默认值 false（本地优先、不进训练）；`#[serde(default)]` 已能容忍缺字段，
    /// 这里仍显式落字段并抬版本号，保证落盘后的 JSON 形态与当前 schema 完全对齐。
    fn migrate(mut value: serde_json::Value, from: u32) -> ConfigResult<serde_json::Value> {
        let mut version = from;
        while version < CURRENT_SCHEMA_VERSION {
            match version {
                1 => {
                    if let Some(obj) = value.as_object_mut() {
                        obj.entry("trustedTools").or_insert(serde_json::json!([]));
                    }
                    version = 2;
                }
                2 => {
                    if let Some(obj) = value.as_object_mut() {
                        obj.entry("dataEgressEnabled")
                            .or_insert(serde_json::json!(false));
                        obj.entry("modelTrainingEnabled")
                            .or_insert(serde_json::json!(false));
                    }
                    version = 3;
                }
                3 => {
                    // M1S7：补自定义快捷键，落默认线格式（与 ipc DEFAULT_HOTKEY 同值）。
                    if let Some(obj) = value.as_object_mut() {
                        obj.entry("hotkey")
                            .or_insert(serde_json::json!(DEFAULT_HOTKEY));
                    }
                    version = 4;
                }
                4 => {
                    // M1S6：补界面语言，落默认英文（海外先行），zh-CN 由用户显式切换。
                    if let Some(obj) = value.as_object_mut() {
                        obj.entry("language")
                            .or_insert(serde_json::json!(DEFAULT_LANGUAGE));
                    }
                    version = 5;
                }
                other => {
                    return Err(ConfigError::Migration(format!(
                        "no config migration from v{other}"
                    )))
                }
            }
        }
        // 确保版本号始终对齐当前 schema（迁移后兜底）。
        if let Some(obj) = value.as_object_mut() {
            obj.insert(
                "schemaVersion".to_string(),
                serde_json::Value::from(CURRENT_SCHEMA_VERSION),
            );
        }
        Ok(value)
    }

    /// 单写入口：读出现配置 → 闭包就地修改 → 原子落盘，返回更新后的完整配置。
    /// 闭包返回 Err 时不落盘、原样透传错误。
    pub fn update<R>(&self, f: impl FnOnce(&mut AppConfig) -> ConfigResult<R>) -> ConfigResult<R> {
        let mut config = self.load()?;
        let result = f(&mut config)?;
        self.save(&config)?;
        Ok(result)
    }

    /// 原子写盘：先写同目录临时文件再 rename 替换，避免半写文件损坏配置。
    fn save(&self, config: &AppConfig) -> ConfigResult<()> {
        let json = serde_json::to_string_pretty(config)?;
        let dir = self
            .path
            .parent()
            .ok_or_else(|| ConfigError::Io("config path has no parent directory".into()))?;
        fs::create_dir_all(dir)?;
        let tmp = dir.join(".merak-config.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    /// 追加一条「始终允许」授权；已存在同键授权时幂等保留原记录（不刷新时间）。
    /// 返回更新后的完整配置。单写入口保证读-改-原子落盘。
    pub fn grant_trusted_tool(
        &self,
        server_id: &str,
        tool: &str,
        granted_at: f64,
    ) -> ConfigResult<AppConfig> {
        self.update(|config| {
            let key = TrustedToolGrant::key(server_id, tool);
            let already = config
                .trusted_tools
                .iter()
                .any(|grant| grant.grant_key() == key);
            if !already {
                config.trusted_tools.push(TrustedToolGrant {
                    server_id: server_id.to_string(),
                    tool: tool.to_string(),
                    granted_at,
                });
            }
            Ok(())
        })?;
        self.load()
    }

    /// 移除一条「始终允许」授权；不存在时静默成功（幂等），返回更新后的完整配置。
    pub fn revoke_trusted_tool(&self, server_id: &str, tool: &str) -> ConfigResult<AppConfig> {
        self.update(|config| {
            let key = TrustedToolGrant::key(server_id, tool);
            config
                .trusted_tools
                .retain(|grant| grant.grant_key() != key);
            Ok(())
        })?;
        self.load()
    }

    /// 当前绑定的文件路径（测试/日志用）。
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 更新两个隐私开关（M1S31）。任一开关被显式打开都属于可审计的合规事件，调用方
    /// （IPC 层）负责在写成功后落 `config_update` 审计；本方法只保证读-改-原子落盘。
    /// 返回更新后的完整配置。
    pub fn set_privacy_toggles(
        &self,
        data_egress_enabled: bool,
        model_training_enabled: bool,
    ) -> ConfigResult<AppConfig> {
        self.update(|config| {
            config.data_egress_enabled = data_egress_enabled;
            config.model_training_enabled = model_training_enabled;
            Ok(())
        })?;
        self.load()
    }

    /// 更新自定义全局快捷键线格式（M1S7）。仅负责读-改-原子落盘；快捷键语法校验在
    /// IPC 层经 `HotkeySpec::parse` 完成（core 不反向依赖 ipc），调用方须先校验再写入。
    /// 返回更新后的完整配置。
    pub fn set_hotkey(&self, hotkey: &str) -> ConfigResult<AppConfig> {
        let trimmed = hotkey.trim();
        if trimmed.is_empty() {
            return Err(ConfigError::Invalid("hotkey must not be empty".into()));
        }
        self.update(|config| {
            config.hotkey = trimmed.to_string();
            Ok(())
        })?;
        self.load()
    }

    /// 更新界面语言（M1S6）。仅负责读-改-原子落盘；语言白名单在 core 内 fail-closed 校验，
    /// 空白或不在 [`SUPPORTED_LANGUAGES`] 内的线格式直接拒绝，不产生无法解析的 locale。
    /// 返回更新后的完整配置。
    pub fn set_language(&self, language: &str) -> ConfigResult<AppConfig> {
        let trimmed = language.trim();
        if !is_supported_language(trimmed) {
            return Err(ConfigError::Invalid(format!(
                "unsupported language '{trimmed}'; expected one of {SUPPORTED_LANGUAGES:?}"
            )));
        }
        self.update(|config| {
            config.language = trimmed.to_string();
            Ok(())
        })?;
        self.load()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store() -> (ConfigStore, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.json"));
        (store, dir)
    }

    #[test]
    fn defaults_are_safe() {
        let cfg = AppConfig::default();
        assert!(!cfg.telemetry_enabled, "telemetry must default off");
        assert_eq!(cfg.approval_mode, ApprovalMode::Strict);
        assert_eq!(cfg.active_provider_id, None);
        assert_eq!(cfg.theme, ThemePreference::System);
        assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
        // M1S31：隐私开关默认全关（本地优先、默认不进训练）。
        assert!(!cfg.data_egress_enabled);
        assert!(!cfg.model_training_enabled);
        // M1S6：默认英文界面（海外先行），语言落在白名单内。
        assert_eq!(cfg.language, DEFAULT_LANGUAGE);
        assert!(is_supported_language(&cfg.language));
    }

    #[test]
    fn missing_file_yields_defaults_without_creating_it() {
        let (store, dir) = temp_store();
        let cfg = store.load().unwrap();
        assert_eq!(cfg, AppConfig::default());
        assert!(
            !dir.path().join("config.json").exists(),
            "load must not create the file"
        );
    }

    #[test]
    fn update_is_single_write_entry_and_persists() {
        let (store, _dir) = temp_store();
        store
            .update(|cfg| {
                cfg.telemetry_enabled = true;
                cfg.approval_mode = ApprovalMode::Balanced;
                cfg.active_provider_id = Some("p1".into());
                Ok(())
            })
            .unwrap();

        // 重新加载（模拟重启）应读到持久化后的值。
        let reloaded = store.load().unwrap();
        assert!(reloaded.telemetry_enabled);
        assert_eq!(reloaded.approval_mode, ApprovalMode::Balanced);
        assert_eq!(reloaded.active_provider_id.as_deref(), Some("p1"));
    }

    #[test]
    fn failed_update_does_not_persist() {
        let (store, _dir) = temp_store();
        let outcome: ConfigResult<()> = store.update(|cfg| {
            cfg.telemetry_enabled = true;
            Err(ConfigError::Io("intentional".into()))
        });
        assert!(outcome.is_err());
        // 失败后文件不应存在（从未成功落盘）。
        assert_eq!(store.load().unwrap(), AppConfig::default());
    }

    #[test]
    fn json_uses_camel_case_and_snake_case_enums() {
        let (store, dir) = temp_store();
        store
            .update(|cfg| {
                cfg.theme = ThemePreference::Dark;
                Ok(())
            })
            .unwrap();
        let raw = fs::read_to_string(dir.path().join("config.json")).unwrap();
        assert!(raw.contains("\"schemaVersion\": 5"), "raw: {raw}");
        assert!(raw.contains("\"telemetryEnabled\": false"));
        assert!(raw.contains("\"approvalMode\": \"strict\""));
        assert!(raw.contains("\"theme\": \"dark\""));
        assert!(raw.contains("\"trustedTools\": []"));
        assert!(raw.contains("\"dataEgressEnabled\": false"));
        assert!(raw.contains("\"modelTrainingEnabled\": false"));
        assert!(raw.contains("\"hotkey\": \"Ctrl+Shift+M\""));
        assert!(raw.contains("\"language\": \"en\""));
    }

    #[test]
    fn future_schema_version_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(
            &path,
            r#"{"schemaVersion": 99, "telemetryEnabled": false,
                "approvalMode": "strict", "activeProviderId": null, "theme": "system"}"#,
        )
        .unwrap();
        let store = ConfigStore::new(path);
        let err = store.load().unwrap_err();
        assert!(matches!(err, ConfigError::Migration(_)));
    }

    #[test]
    fn v1_config_migrates_to_v2_with_empty_trusted_tools_and_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        // 真实的 v1 形态：无 trustedTools 字段、schemaVersion=1。
        fs::write(
            &path,
            r#"{"schemaVersion": 1, "telemetryEnabled": true,
                "approvalMode": "balanced", "activeProviderId": "p1", "theme": "light"}"#,
        )
        .unwrap();

        let store = ConfigStore::new(&path);
        let config = store.load().unwrap();

        // 迁移后版本抬升、旧字段保留、新字段补空。
        assert_eq!(config.schema_version, 5);
        assert!(config.telemetry_enabled);
        assert_eq!(config.approval_mode, ApprovalMode::Balanced);
        assert_eq!(config.active_provider_id.as_deref(), Some("p1"));
        assert_eq!(config.theme, ThemePreference::Light);
        assert!(config.trusted_tools.is_empty());
        // v1 一路迁移到 v4：隐私开关落安全默认值 false。
        assert!(!config.data_egress_enabled);
        assert!(!config.model_training_enabled);
        // v4 快捷键落默认线格式。
        assert_eq!(config.hotkey, DEFAULT_HOTKEY);

        // 迁移前自动备份，备份保留 v1 原文。
        let backup = dir.path().join("config.v1.bak.json");
        assert!(backup.exists(), "pre-migration backup must be created");
        let backup_raw = fs::read_to_string(&backup).unwrap();
        assert!(backup_raw.contains("\"schemaVersion\": 1"));

        // 第二次 load 不再重复备份（同名已存在则保留最早一份），且稳定读到 v4。
        let again = store.load().unwrap();
        assert_eq!(again.schema_version, 5);
        assert_eq!(again, config);
    }

    #[test]
    fn v2_config_migrates_to_v3_with_safe_privacy_defaults_and_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        // 真实的 v2 形态：含 trustedTools、无两个隐私字段、schemaVersion=2。
        fs::write(
            &path,
            r#"{"schemaVersion": 2, "telemetryEnabled": false,
                "approvalMode": "strict", "activeProviderId": null, "theme": "system",
                "trustedTools": []}"#,
        )
        .unwrap();

        let store = ConfigStore::new(&path);
        let config = store.load().unwrap();

        assert_eq!(config.schema_version, 5);
        assert!(!config.data_egress_enabled);
        assert!(!config.model_training_enabled);
        // 既有 v2 字段不丢。
        assert!(config.trusted_tools.is_empty());
        assert_eq!(config.approval_mode, ApprovalMode::Strict);
        // 跨 v3→v4 补默认快捷键。
        assert_eq!(config.hotkey, DEFAULT_HOTKEY);

        let backup = dir.path().join("config.v2.bak.json");
        assert!(backup.exists(), "v2 pre-migration backup must be created");
        assert!(fs::read_to_string(&backup)
            .unwrap()
            .contains("\"schemaVersion\": 2"));
    }

    #[test]
    fn v3_config_migrates_to_v4_with_default_hotkey_and_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        // 真实的 v3 形态：含两个隐私开关、无 hotkey、schemaVersion=3。
        fs::write(
            &path,
            r#"{"schemaVersion": 3, "telemetryEnabled": false,
                "approvalMode": "strict", "activeProviderId": null, "theme": "system",
                "trustedTools": [], "dataEgressEnabled": false,
                "modelTrainingEnabled": false}"#,
        )
        .unwrap();

        let store = ConfigStore::new(&path);
        let config = store.load().unwrap();

        assert_eq!(config.schema_version, 5);
        assert_eq!(config.hotkey, DEFAULT_HOTKEY);
        // 既有 v3 字段原样保留。
        assert!(!config.data_egress_enabled && !config.model_training_enabled);

        let backup = dir.path().join("config.v3.bak.json");
        assert!(backup.exists(), "v3 pre-migration backup must be created");
        assert!(fs::read_to_string(&backup)
            .unwrap()
            .contains("\"schemaVersion\": 3"));
    }

    #[test]
    fn hotkey_persists_through_restart_and_falls_back_to_default_when_absent() {
        let (store, _dir) = temp_store();
        // 默认配置带默认快捷键。
        assert_eq!(store.load().unwrap().hotkey, DEFAULT_HOTKEY);

        let updated = store.set_hotkey("Ctrl+Alt+P").unwrap();
        assert_eq!(updated.hotkey, "Ctrl+Alt+P");
        let reloaded = store.load().unwrap();
        assert_eq!(reloaded.hotkey, "Ctrl+Alt+P");
        assert_eq!(reloaded.schema_version, CURRENT_SCHEMA_VERSION);
    }

    #[test]
    fn privacy_toggles_persist_through_restart_and_are_independent() {
        let (store, _dir) = temp_store();
        let updated = store.set_privacy_toggles(true, false).unwrap();
        assert!(updated.data_egress_enabled);
        assert!(!updated.model_training_enabled);

        let reloaded = store.load().unwrap();
        assert!(reloaded.data_egress_enabled);
        assert!(!reloaded.model_training_enabled);
        assert_eq!(reloaded.schema_version, CURRENT_SCHEMA_VERSION);

        let both = store.set_privacy_toggles(true, true).unwrap();
        assert!(both.data_egress_enabled && both.model_training_enabled);

        // 可重新关回安全默认。
        let closed = store.set_privacy_toggles(false, false).unwrap();
        assert!(!closed.data_egress_enabled && !closed.model_training_enabled);
    }

    #[test]
    fn grant_and_revoke_trusted_tool_persist_and_are_idempotent() {
        let (store, _dir) = temp_store();

        // 首次授权落盘，模拟重启后能读回。
        let updated = store
            .grant_trusted_tool("echo", "read_file", 1_700_000_000_000.0)
            .unwrap();
        assert_eq!(updated.trusted_tools.len(), 1);
        assert_eq!(updated.trusted_tools[0].server_id, "echo");
        assert_eq!(updated.trusted_tools[0].tool, "read_file");

        let reloaded = store.load().unwrap();
        assert_eq!(reloaded.trusted_tools.len(), 1);
        assert_eq!(reloaded.schema_version, CURRENT_SCHEMA_VERSION);

        // 重复授权幂等：不新增、不刷新时间。
        let again = store
            .grant_trusted_tool("echo", "read_file", 1_800_000_000_000.0)
            .unwrap();
        assert_eq!(again.trusted_tools.len(), 1);
        assert_eq!(again.trusted_tools[0].granted_at, 1_700_000_000_000.0);

        // 第二个工具独立授权。
        let two = store
            .grant_trusted_tool("echo", "list_dir", 1_700_000_000_001.0)
            .unwrap();
        assert_eq!(two.trusted_tools.len(), 2);

        // 撤销只移除目标，幂等（再撤一次不报错）。
        let after_revoke = store.revoke_trusted_tool("echo", "read_file").unwrap();
        assert_eq!(after_revoke.trusted_tools.len(), 1);
        assert_eq!(after_revoke.trusted_tools[0].tool, "list_dir");
        let idempotent = store.revoke_trusted_tool("echo", "read_file").unwrap();
        assert_eq!(idempotent.trusted_tools.len(), 1);
    }

    #[test]
    fn trusted_tool_grant_key_uses_unit_separator_to_avoid_collision() {
        // 键用 \u{1f} 分隔，避免 server/tool 名拼接撞键。
        assert_eq!(TrustedToolGrant::key("a", "b"), "a\u{1f}b");
        let grant = TrustedToolGrant {
            server_id: "s".into(),
            tool: "t".into(),
            granted_at: 1.0,
        };
        assert_eq!(grant.grant_key(), "s\u{1f}t");
    }

    #[test]
    fn v4_config_migrates_to_v5_with_default_language_and_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        // 真实的 v4 形态：含 hotkey、无 language，schemaVersion=4。
        fs::write(
            &path,
            r#"{"schemaVersion": 4, "telemetryEnabled": false,
                "approvalMode": "strict", "activeProviderId": null, "theme": "system",
                "trustedTools": [], "dataEgressEnabled": false,
                "modelTrainingEnabled": false, "hotkey": "Ctrl+Shift+M"}"#,
        )
        .unwrap();

        let store = ConfigStore::new(&path);
        let config = store.load().unwrap();

        assert_eq!(config.schema_version, 5);
        assert_eq!(config.language, DEFAULT_LANGUAGE);
        // 既有 v4 字段原样保留。
        assert_eq!(config.hotkey, DEFAULT_HOTKEY);
        assert!(!config.data_egress_enabled && !config.model_training_enabled);

        let backup = dir.path().join("config.v4.bak.json");
        assert!(backup.exists(), "v4 pre-migration backup must be created");
        assert!(fs::read_to_string(&backup)
            .unwrap()
            .contains("\"schemaVersion\": 4"));
    }

    #[test]
    fn language_persists_through_restart_and_rejects_unknown_or_blank() {
        let (store, _dir) = temp_store();
        // 默认英文。
        assert_eq!(store.load().unwrap().language, DEFAULT_LANGUAGE);

        // 切换到中文并持久化，重启后读回。
        let updated = store.set_language("zh-CN").unwrap();
        assert_eq!(updated.language, "zh-CN");
        let reloaded = store.load().unwrap();
        assert_eq!(reloaded.language, "zh-CN");
        assert_eq!(reloaded.schema_version, CURRENT_SCHEMA_VERSION);

        // 切回英文。
        let back = store.set_language("en").unwrap();
        assert_eq!(back.language, "en");

        // 白名单外语言 fail-closed，不落盘。
        let unknown = store.set_language("fr-FR");
        assert!(matches!(unknown, Err(ConfigError::Invalid(_))));
        let blank = store.set_language("   ");
        assert!(matches!(blank, Err(ConfigError::Invalid(_))));
        // 拒绝写入后仍保持上一次有效值。
        assert_eq!(store.load().unwrap().language, "en");

        // 白名单判定常量行为。
        assert!(is_supported_language("en"));
        assert!(is_supported_language("zh-CN"));
        assert!(!is_supported_language("zh"));
    }
}
