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
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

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
}

impl Default for AppConfig {
    /// 默认安全值：遥测关、Strict 审批、最小权限（无激活 provider）、主题跟随系统。
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            telemetry_enabled: false,
            approval_mode: ApprovalMode::Strict,
            active_provider_id: None,
            theme: ThemePreference::System,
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

        value = Self::migrate(value, version)?;
        let config: AppConfig = serde_json::from_value(value)?;
        Ok(config)
    }

    /// 版本迁移入口。M0 只有 v1，无历史版本可升；保留 match 让后续版本有明确挂载点。
    fn migrate(mut value: serde_json::Value, from: u32) -> ConfigResult<serde_json::Value> {
        // 未来扩展示例：
        // let mut version = from;
        // while version < CURRENT_SCHEMA_VERSION {
        //     match version {
        //         1 => { /* v1 -> v2 字段变换 */ version = 2; }
        //         other => return Err(ConfigError::Migration(format!("no migration from v{other}"))),
        //     }
        // }
        match from {
            CURRENT_SCHEMA_VERSION => {}
            other => {
                return Err(ConfigError::Migration(format!(
                    "unknown config schema version v{other}"
                )))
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

    /// 当前绑定的文件路径（测试/日志用）。
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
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
        assert!(raw.contains("\"schemaVersion\": 1"), "raw: {raw}");
        assert!(raw.contains("\"telemetryEnabled\": false"));
        assert!(raw.contains("\"approvalMode\": \"strict\""));
        assert!(raw.contains("\"theme\": \"dark\""));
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
}
