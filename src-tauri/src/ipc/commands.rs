// SPDX-License-Identifier: MIT

//! IPC 命令与事件登记集（E3S1 代表性切片）。
//!
//! E3S1 只定型契约与调用链，不接真实存储/网络：命令体返回占位数据或 `NotImplemented`，
//! 后续 Story（E3S2 配置、E3S3 持久化、E4 provider、E5 MCP）把实现填进同一签名，
//! 已生成的 TS 绑定因此保持稳定。
//!
//! 命令必须双标注：`#[tauri::command]` 注册运行时调用，`#[specta::specta]` 暴露给类型生成。

use serde::{Deserialize, Serialize};
use tauri::State;
use tauri_specta::{collect_commands, collect_events, Builder, Event};

use crate::core::audit::{
    AuditEntry, AuditFilter as DomainAuditFilter, AuditRecord as DomainAuditRecord, AuditStore,
    PolicyDecision as DomainDecision,
};
use crate::core::checkpoint::{
    CheckpointError, CheckpointRecord as DomainCheckpointRecord, CheckpointStore,
    DirectorySnapshotRecord as DomainDirectorySnapshotRecord, DirectorySnapshotStore,
    RunCheckpointRecord as DomainRunCheckpointRecord, RunCheckpointStore,
};
use crate::core::config::{
    AppConfig as DomainAppConfig, ApprovalMode as DomainApprovalMode, ConfigError, ConfigStore,
    ThemePreference as DomainTheme, TrustedToolGrant as DomainTrustedToolGrant,
    CURRENT_SCHEMA_VERSION,
};
use crate::core::eventbus::DomainEvent;
use crate::core::mcp::{
    LocalCapabilityError, LocalCapabilityStore, LocalGrant as DomainLocalGrant,
    McpServerConfig as DomainMcpServerConfig, SecretEnvs,
};
use crate::core::provider::{
    ProviderConfig as DomainProviderConfig, ProviderConfigError, ProviderKind as DomainProviderKind,
};
use crate::core::session::{
    MessagePage as DomainMessagePage, MessageRecord as DomainMessage, Role as DomainMessageRole,
    SessionArchiveScope as DomainArchiveScope, SessionError, SessionStore,
    SessionSummary as DomainSessionSummary,
};
use std::sync::Arc;

use crate::core::storage::{Db, StorageError};
use crate::core::timeline::TimelineStore;
use crate::ipc::hotkey::HotkeyManager;
use crate::ipc::provider_registry::ProviderRegistry;
use crate::ipc::ChatRuntime;
use crate::mcp::{
    ApprovalRegistry, ApprovalResolveOutcome, McpConnectionStatus, McpHub,
    PendingApproval as DomainPendingApproval,
};
use crate::orchestr::BoardRegistry as DomainBoardRegistry;
use crate::providers::error::ProviderError;

use super::types::{
    board_snapshot_to_dto, AppConfig, AppError, ApprovalMode, AuditAction, AuditEvent,
    AuditExportResult, AuditQueryFilter, BoardSnapshot as BoardSnapshotDto, ChatMessage,
    CheckpointDetail, CheckpointSummary, ConnectionTestResult, DirectoryRollbackResult,
    DirectorySnapshotSummary, HotkeyInput, LanguageInput, LocalGrantInput, LocalGrantView,
    McpServerConfig, McpServerInput, McpServerStatus, McpServerView, McpStatusItem, McpTool,
    McpToolCallResult, MessagePage, MessagePageInput, MessageRole, PendingApproval, PolicyDecision,
    PrivacyToggleInput, ProviderInfo, ProviderInput, ProviderKind, ProviderModel, RollbackResult,
    RunCheckpointDetail, RunCheckpointSummary, RunRollbackResult, SecretWrite,
    SessionArchiveScopeDto, SessionSummary, ThemePreference, TrustedToolGrant,
};

/// E3S1 阶段未实现命令的统一错误码；实现落地后替换为领域错误。
const NOT_IMPLEMENTED: &str = "system.not_implemented";

/// IPC 层审计 id 的时间戳（Unix epoch 毫秒）；与 core 审计仓储时钟同源口径，仅用于生成
/// `AuditEntry.id`，记录本身的 `ts` 仍由 [`AuditStore`] 时钟统一填充。
fn now_audit_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn placeholder_error(what: &str) -> AppError {
    AppError {
        code: NOT_IMPLEMENTED.to_string(),
        message: format!("{what} is contracted in E3S1 but implemented in a later story"),
    }
}

// ───────────────────────── config 域 ─────────────────────────

/// 配置层错误 → IPC 边界错误；稳定码 `config.*`，前端据码映射，不依赖 message 文本。
fn config_to_app_error(err: ConfigError) -> AppError {
    let code = match &err {
        ConfigError::Io(_) => "config.io_error",
        ConfigError::Json(_) => "config.serde_error",
        ConfigError::Migration(_) => "config.migration_error",
        ConfigError::Invalid(_) => "config.invalid_argument",
    };
    AppError {
        code: code.to_string(),
        message: err.to_string(),
    }
}

/// 领域 AppConfig → IPC DTO（字段同名，枚举线值一致，显式构造防漂移）。
fn domain_config_to_dto(config: DomainAppConfig) -> AppConfig {
    AppConfig {
        schema_version: config.schema_version,
        telemetry_enabled: config.telemetry_enabled,
        approval_mode: match config.approval_mode {
            DomainApprovalMode::Strict => ApprovalMode::Strict,
            DomainApprovalMode::Balanced => ApprovalMode::Balanced,
        },
        active_provider_id: config.active_provider_id,
        theme: match config.theme {
            DomainTheme::Dark => ThemePreference::Dark,
            DomainTheme::Light => ThemePreference::Light,
            DomainTheme::System => ThemePreference::System,
        },
        trusted_tools: config
            .trusted_tools
            .into_iter()
            .map(domain_grant_to_dto)
            .collect(),
        data_egress_enabled: config.data_egress_enabled,
        model_training_enabled: config.model_training_enabled,
        hotkey: config.hotkey,
        language: config.language,
    }
}

/// 领域授权记录 → IPC 授权 DTO（字段同名直转）。
fn domain_grant_to_dto(grant: DomainTrustedToolGrant) -> TrustedToolGrant {
    TrustedToolGrant {
        server_id: grant.server_id,
        tool: grant.tool,
        granted_at: grant.granted_at,
    }
}

/// IPC DTO → 领域 AppConfig；schema 版本以当前受支持版本为准（拒绝被前端伪造的版本号）。
fn dto_config_to_domain(config: AppConfig) -> DomainAppConfig {
    DomainAppConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        telemetry_enabled: config.telemetry_enabled,
        approval_mode: match config.approval_mode {
            ApprovalMode::Strict => DomainApprovalMode::Strict,
            ApprovalMode::Balanced => DomainApprovalMode::Balanced,
        },
        active_provider_id: config.active_provider_id,
        theme: match config.theme {
            ThemePreference::Dark => DomainTheme::Dark,
            ThemePreference::Light => DomainTheme::Light,
            ThemePreference::System => DomainTheme::System,
        },
        trusted_tools: config
            .trusted_tools
            .into_iter()
            .map(dto_grant_to_domain)
            .collect(),
        data_egress_enabled: config.data_egress_enabled,
        model_training_enabled: config.model_training_enabled,
        hotkey: config.hotkey,
        language: config.language,
    }
}

/// IPC 授权 DTO → 领域授权记录（字段同名直转）。
fn dto_grant_to_domain(grant: TrustedToolGrant) -> DomainTrustedToolGrant {
    DomainTrustedToolGrant {
        server_id: grant.server_id,
        tool: grant.tool,
        granted_at: grant.granted_at,
    }
}

#[tauri::command]
#[specta::specta]
pub fn get_config(store: State<'_, ConfigStore>) -> Result<AppConfig, AppError> {
    // 文件不存在时领域层返回默认安全值（不写盘），首次 update 才创建文件。
    let config = store.load().map_err(config_to_app_error)?;
    Ok(domain_config_to_dto(config))
}

#[tauri::command]
#[specta::specta]
pub fn update_config(
    config: AppConfig,
    store: State<'_, ConfigStore>,
) -> Result<AppConfig, AppError> {
    // 单写入口：读-改-原子落盘；这里整体替换为前端给定的安全字段。
    let domain = dto_config_to_domain(config);
    store
        .update(|current| {
            *current = domain.clone();
            Ok(())
        })
        .map_err(config_to_app_error)?;
    Ok(domain_config_to_dto(domain))
}

/// 更新两个隐私合规开关（M1S31）：数据出境 / 用于训练，默认全关。
///
/// 走领域 `set_privacy_toggles` 单写入口；每次写都落一条 `config_update` 审计（decision 按
/// 是否任一开关打开取 Ask/Allow，result 记录两开关终态，不记录敏感数据）。审计失败不回滚配置，
/// 与 `McpHub::record_audit` 同策略（审计是旁路可观测性，不能让合规设置本身不可写）。
#[tauri::command]
#[specta::specta]
pub fn update_privacy_toggles(
    input: PrivacyToggleInput,
    store: State<'_, ConfigStore>,
    audit: State<'_, AuditStore>,
) -> Result<AppConfig, AppError> {
    let before = store.load().map_err(config_to_app_error)?;
    let updated = store
        .set_privacy_toggles(input.data_egress_enabled, input.model_training_enabled)
        .map_err(config_to_app_error)?;

    // 仅当值真实变化时落审计，避免无意义重复记录。
    let changed = before.data_egress_enabled != updated.data_egress_enabled
        || before.model_training_enabled != updated.model_training_enabled;
    if changed {
        let decision = if updated.data_egress_enabled || updated.model_training_enabled {
            DomainDecision::Ask
        } else {
            DomainDecision::Allow
        };
        let entry = AuditEntry {
            id: format!("privacy-{}", now_audit_ms()),
            action: "config_update".to_string(),
            target: "privacy.data_egress_and_model_training".to_string(),
            decision,
            result: format!(
                "dataEgress={},modelTraining={}",
                updated.data_egress_enabled, updated.model_training_enabled
            ),
            session_id: None,
            checkpoint_id: None,
        };
        if let Err(err) = audit.record(entry) {
            tracing::warn!(error = %err, "privacy toggle audit failed; config write kept");
        }
    }
    Ok(domain_config_to_dto(updated))
}

/// 更新全局快捷键（M1S7）：先经 HotkeyManager 解析校验并运行期换绑（反注册旧句柄+注册新句柄），
/// 通过才持久化到 AppConfig（JSON schema v4），并落一条 `config_update` 审计。非法语法在换绑前被拒，
/// 旧快捷键与旧配置都保持不变；审计失败不回滚配置（同隐私开关的旁路策略）。
#[tauri::command]
#[specta::specta]
pub fn set_hotkey(
    input: HotkeyInput,
    store: State<'_, ConfigStore>,
    manager: State<'_, HotkeyManager>,
    audit: State<'_, AuditStore>,
) -> Result<AppConfig, AppError> {
    let normalized = manager.apply(&input.hotkey).map_err(|err| AppError {
        code: "config.invalid_argument".to_string(),
        message: err.to_string(),
    })?;

    let updated = store.set_hotkey(&normalized).map_err(config_to_app_error)?;

    let entry = AuditEntry {
        id: format!("hotkey-{}", now_audit_ms()),
        action: "config_update".to_string(),
        target: "hotkey".to_string(),
        decision: DomainDecision::Allow,
        result: format!("hotkey={normalized}"),
        session_id: None,
        checkpoint_id: None,
    };
    if let Err(err) = audit.record(entry) {
        tracing::warn!(error = %err, "hotkey audit failed; config write kept");
    }
    Ok(domain_config_to_dto(updated))
}

/// 更新界面语言（M1S6）：core `set_language` 按白名单 fail-closed 校验后原子落盘
/// （AppConfig JSON schema v5），并落一条 `config_update` 审计；审计失败不回滚配置（旁路策略）。
#[tauri::command]
#[specta::specta]
pub fn set_language(
    input: LanguageInput,
    store: State<'_, ConfigStore>,
    audit: State<'_, AuditStore>,
) -> Result<AppConfig, AppError> {
    let updated = store
        .set_language(&input.language)
        .map_err(config_to_app_error)?;

    let entry = AuditEntry {
        id: format!("language-{}", now_audit_ms()),
        action: "config_update".to_string(),
        target: "language".to_string(),
        decision: DomainDecision::Allow,
        result: format!("language={}", input.language.trim()),
        session_id: None,
        checkpoint_id: None,
    };
    if let Err(err) = audit.record(entry) {
        tracing::warn!(error = %err, "language audit failed; config write kept");
    }
    Ok(domain_config_to_dto(updated))
}

/// 设置/清除当前激活的对话 provider。
///
/// `provider_id` 为 None 或空串 → 清除激活，对话回落内置 mock；非空时必须能在运行时
/// 注册表解析到已装配 adapter，否则返回 `provider.not_found`，拒绝写入悬空 id。
#[tauri::command]
#[specta::specta]
pub fn set_active_provider(
    provider_id: Option<String>,
    store: State<'_, ConfigStore>,
    registry: State<'_, ProviderRegistry>,
) -> Result<AppConfig, AppError> {
    let normalized = provider_id
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty());

    if let Some(id) = &normalized {
        // 存在性校验走配置仓储（注册表只持有装配成功的 adapter，未配置/装配失败在此显式暴露）。
        if registry.get_config(id).is_err() {
            return Err(AppError {
                code: "provider.not_found".to_string(),
                message: format!("no configured provider with id '{id}'"),
            });
        }
    }

    store
        .update(|config| {
            config.active_provider_id = normalized.clone();
            Ok(())
        })
        .map_err(config_to_app_error)?;

    // 回读完整配置返回，保证前端拿到的是落盘后的权威视图（其余字段不被本命令改动）。
    let config = store.load().map_err(config_to_app_error)?;
    Ok(domain_config_to_dto(config))
}

/// 当前 Unix epoch 毫秒（与各 core 仓储私有时钟同构，specta 边界禁用 bigint 故用 f64）。
fn now_epoch_ms() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// 追加一条「始终允许」工具授权（M1S15）。幂等：重复授权保留原记录与时间。
#[tauri::command]
#[specta::specta]
pub fn grant_trusted_tool(
    server_id: String,
    tool: String,
    store: State<'_, ConfigStore>,
) -> Result<AppConfig, AppError> {
    let server_id = server_id.trim();
    let tool = tool.trim();
    if server_id.is_empty() || tool.is_empty() {
        return Err(AppError {
            code: "config.invalid_grant".to_string(),
            message: "trusted tool requires non-empty server id and tool name".to_string(),
        });
    }
    store
        .grant_trusted_tool(server_id, tool, now_epoch_ms())
        .map_err(config_to_app_error)?;
    let config = store.load().map_err(config_to_app_error)?;
    Ok(domain_config_to_dto(config))
}

/// 移除一条「始终允许」工具授权（M1S15）。幂等：不存在也返回当前配置。
#[tauri::command]
#[specta::specta]
pub fn revoke_trusted_tool(
    server_id: String,
    tool: String,
    store: State<'_, ConfigStore>,
) -> Result<AppConfig, AppError> {
    let server_id = server_id.trim();
    let tool = tool.trim();
    if server_id.is_empty() || tool.is_empty() {
        return Err(AppError {
            code: "config.invalid_grant".to_string(),
            message: "trusted tool requires non-empty server id and tool name".to_string(),
        });
    }
    store
        .revoke_trusted_tool(server_id, tool)
        .map_err(config_to_app_error)?;
    let config = store.load().map_err(config_to_app_error)?;
    Ok(domain_config_to_dto(config))
}

// ───────────────────────── provider 域 ─────────────────────────

/// provider 配置仓储错误 → IPC 边界错误；稳定码沿用 `provider.*_error`，前端按码映射文案。
fn provider_config_to_app_error(err: ProviderConfigError) -> AppError {
    AppError {
        code: err.code().to_string(),
        message: err.to_string(),
    }
}

/// 边界枚举 → 领域枚举（两枚举线值一致，显式 match 保证新增变体时编译期暴露）。
fn input_kind_to_domain(kind: ProviderKind) -> DomainProviderKind {
    match kind {
        ProviderKind::Openai => DomainProviderKind::Openai,
        ProviderKind::Anthropic => DomainProviderKind::Anthropic,
        ProviderKind::OpenaiCompatible => DomainProviderKind::OpenaiCompatible,
    }
}

/// 领域枚举 → 边界枚举。
fn domain_kind_to_input(kind: DomainProviderKind) -> ProviderKind {
    match kind {
        DomainProviderKind::Openai => ProviderKind::Openai,
        DomainProviderKind::Anthropic => ProviderKind::Anthropic,
        DomainProviderKind::OpenaiCompatible => ProviderKind::OpenaiCompatible,
    }
}

/// 写路径 DTO → 领域配置（不含密钥，密钥由命令单独走 vault）。
fn provider_input_to_domain(input: ProviderInput) -> DomainProviderConfig {
    DomainProviderConfig {
        id: input.id,
        display_name: input.display_name,
        kind: input_kind_to_domain(input.kind),
        base_url: input.base_url,
        default_model: input.default_model,
    }
}

/// 列出全部 provider：配置（不含密钥）+ vault 是否已有 key 的布尔态。
#[tauri::command]
#[specta::specta]
pub fn list_providers(
    registry: State<'_, ProviderRegistry>,
) -> Result<Vec<ProviderInfo>, AppError> {
    let configs = registry
        .list_configs()
        .map_err(provider_config_to_app_error)?;
    let mut views = Vec::with_capacity(configs.len());
    for config in configs {
        let has_secret = registry
            .has_secret(&config.id)
            .map_err(provider_config_to_app_error)?;
        views.push(ProviderInfo {
            id: config.id,
            kind: domain_kind_to_input(config.kind),
            display_name: config.display_name,
            base_url: config.base_url,
            default_model: config.default_model,
            has_secret,
        });
    }
    Ok(views)
}

/// 新建 provider 配置；若带 api_key 则写入保险库，随后重建运行时注册表。
#[tauri::command]
#[specta::specta]
pub fn create_provider(
    input: ProviderInput,
    registry: State<'_, ProviderRegistry>,
) -> Result<(), AppError> {
    let api_key = input.api_key.clone();
    let config = provider_input_to_domain(input);
    registry
        .create_config(&config)
        .map_err(provider_config_to_app_error)?;
    if let Some(key) = api_key {
        if !key.is_empty() {
            registry
                .set_api_key(&config.id, &key)
                .map_err(provider_config_to_app_error)?;
        }
    }
    Ok(())
}

/// 更新 provider 非敏感配置；`api_key` 为 None 时不动密钥，空串清除，非空串轮换。
#[tauri::command]
#[specta::specta]
pub fn update_provider(
    input: ProviderInput,
    registry: State<'_, ProviderRegistry>,
) -> Result<(), AppError> {
    let api_key = input.api_key.clone();
    let config = provider_input_to_domain(input);
    registry
        .update_config(&config)
        .map_err(provider_config_to_app_error)?;
    if let Some(key) = api_key {
        // 显式携带即同步密钥（空串在仓储内转 delete_secret）。
        registry
            .set_api_key(&config.id, &key)
            .map_err(provider_config_to_app_error)?;
    }
    Ok(())
}

/// 删除 provider 并级联清密钥，随后重建注册表。
///
/// 若删除的正是当前激活 provider，同步清空 `active_provider_id`，让对话回落内置 mock，
/// 避免留下悬空激活 id（ActiveProviderBackend 对悬空 id 会显式报错，这里主动消因）。
#[tauri::command]
#[specta::specta]
pub fn delete_provider(
    provider_id: String,
    registry: State<'_, ProviderRegistry>,
    config_store: State<'_, ConfigStore>,
) -> Result<(), AppError> {
    registry
        .delete_config(&provider_id)
        .map_err(provider_config_to_app_error)?;

    let active = config_store
        .load()
        .map_err(config_to_app_error)?
        .active_provider_id;
    if active.as_deref() == Some(provider_id.as_str()) {
        config_store
            .update(|config| {
                config.active_provider_id = None;
                Ok(())
            })
            .map_err(config_to_app_error)?;
    }
    Ok(())
}

/// 列出某 provider 可用模型（真实 HTTP GET /models）。
#[tauri::command]
#[specta::specta]
pub async fn list_provider_models(
    provider_id: String,
    registry: State<'_, ProviderRegistry>,
) -> Result<Vec<ProviderModel>, AppError> {
    let provider = registry.get(&provider_id).ok_or_else(|| AppError {
        code: "provider.not_found".to_string(),
        message: format!("no configured provider with id '{provider_id}'"),
    })?;
    let models = provider
        .list_models()
        .await
        .map_err(provider_to_app_error)?;
    Ok(models
        .into_iter()
        .map(|m| ProviderModel {
            id: m.id,
            display_name: m.display_name,
        })
        .collect())
}

/// 连通性自测：对已装配 provider 发一次 list_models 作为 1-token 级 ping，
/// 测量往返延迟；失败回稳定错误码，前端据码给文档链接。
#[tauri::command]
#[specta::specta]
pub async fn test_provider_connection(
    provider_id: String,
    registry: State<'_, ProviderRegistry>,
) -> Result<ConnectionTestResult, AppError> {
    if provider_id.trim().is_empty() {
        return Ok(ConnectionTestResult {
            ok: false,
            latency_ms: None,
            error: Some(AppError {
                code: "provider.invalid_id".to_string(),
                message: "provider_id must not be empty".to_string(),
            }),
        });
    }
    let provider = match registry.get(&provider_id) {
        Some(p) => p,
        None => {
            return Ok(ConnectionTestResult {
                ok: false,
                latency_ms: None,
                error: Some(AppError {
                    code: "provider.not_found".to_string(),
                    message: format!("no configured provider with id '{provider_id}'"),
                }),
            })
        }
    };

    let started = std::time::Instant::now();
    match provider.list_models().await {
        Ok(models) => Ok(ConnectionTestResult {
            ok: true,
            latency_ms: Some(started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32),
            // 模型数为 0 不视为失败（部分网关 /models 为空但可对话），仅记录可在 UI 提示。
            error: if models.is_empty() {
                Some(AppError {
                    code: "provider.empty_model_list".to_string(),
                    message: "connection succeeded but the endpoint returned no models".to_string(),
                })
            } else {
                None
            },
        }),
        Err(err) => Ok(ConnectionTestResult {
            ok: false,
            latency_ms: Some(started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32),
            error: Some(provider_to_app_error(err)),
        }),
    }
}

// ───────────────────────── chat 域 ─────────────────────────

/// 会话仓储错误 → IPC 边界错误；稳定码沿用 `session.*`，前端按码映射文案。
fn session_to_app_error(err: SessionError) -> AppError {
    AppError {
        code: err.code().to_string(),
        message: err.to_string(),
    }
}

/// 存储层错误 → IPC 边界错误；稳定码 `storage.*`，前端据码映射，不依赖 message 文本。
fn storage_to_app_error(err: StorageError) -> AppError {
    let code = match &err {
        StorageError::Sqlite(_) => "storage.sqlite_error",
        StorageError::Connection(_) => "storage.connection_error",
        StorageError::Migration(_) => "storage.migration_error",
    };
    AppError {
        code: code.to_string(),
        message: err.to_string(),
    }
}

/// 领域会话摘要 → IPC DTO（字段同名，显式构造避免类型漂移）。
fn domain_session_summary_to_dto(summary: DomainSessionSummary) -> SessionSummary {
    SessionSummary {
        id: summary.id,
        title: summary.title,
        created_at: summary.created_at,
        updated_at: summary.updated_at,
        message_count: summary.message_count,
        archived: summary.archived,
    }
}

/// IPC 归档范围 → 领域归档范围（线值一致，match 保证新增变体编译期暴露）。
fn domain_archive_scope(scope: SessionArchiveScopeDto) -> DomainArchiveScope {
    match scope {
        SessionArchiveScopeDto::Active => DomainArchiveScope::Active,
        SessionArchiveScopeDto::Archived => DomainArchiveScope::Archived,
        SessionArchiveScopeDto::All => DomainArchiveScope::All,
    }
}

/// 领域消息分页 → IPC 分页（消息逐条转 DTO，正序不变）。
fn domain_message_page_to_dto(page: DomainMessagePage) -> MessagePage {
    MessagePage {
        messages: page
            .messages
            .into_iter()
            .map(domain_message_to_dto)
            .collect(),
        total: page.total,
        limit: page.limit,
        offset: page.offset,
        has_more: page.has_more,
    }
}

/// 领域消息角色 → IPC 角色枚举（线值一致，match 保证新增变体编译期暴露）。
fn domain_role_to_dto(role: DomainMessageRole) -> MessageRole {
    match role {
        DomainMessageRole::User => MessageRole::User,
        DomainMessageRole::Assistant => MessageRole::Assistant,
        DomainMessageRole::System => MessageRole::System,
        DomainMessageRole::Tool => MessageRole::Tool,
    }
}

/// 领域消息 → IPC DTO。
fn domain_message_to_dto(msg: DomainMessage) -> ChatMessage {
    ChatMessage {
        id: msg.id,
        session_id: msg.session_id,
        role: domain_role_to_dto(msg.role),
        content: msg.content,
        created_at: msg.created_at,
    }
}

#[tauri::command]
#[specta::specta]
pub fn create_session(
    title: Option<String>,
    store: State<'_, SessionStore>,
) -> Result<SessionSummary, AppError> {
    let record = store
        .create_session(title.as_deref())
        .map_err(session_to_app_error)?;
    // 新建会话消息数恒为 0、未归档，摘要在领域记录上补齐。
    Ok(SessionSummary {
        id: record.id,
        title: record.title,
        created_at: record.created_at,
        updated_at: record.updated_at,
        message_count: 0,
        archived: false,
    })
}

#[tauri::command]
#[specta::specta]
pub fn list_sessions(
    query: Option<String>,
    scope: Option<SessionArchiveScopeDto>,
    store: State<'_, SessionStore>,
) -> Result<Vec<SessionSummary>, AppError> {
    // 缺省按 Active 范围返回，归档会话不污染默认列表与搜索（M1S23）。
    let scope = domain_archive_scope(scope.unwrap_or_default());
    let rows = store
        .list_sessions(query.as_deref(), scope)
        .map_err(session_to_app_error)?;
    Ok(rows
        .into_iter()
        .map(domain_session_summary_to_dto)
        .collect())
}

#[tauri::command]
#[specta::specta]
pub fn archive_session(session_id: String, store: State<'_, SessionStore>) -> Result<(), AppError> {
    store
        .archive_session(&session_id)
        .map_err(session_to_app_error)
}

#[tauri::command]
#[specta::specta]
pub fn restore_session(session_id: String, store: State<'_, SessionStore>) -> Result<(), AppError> {
    store
        .restore_session(&session_id)
        .map_err(session_to_app_error)
}

#[tauri::command]
#[specta::specta]
pub fn rename_session(
    session_id: String,
    title: String,
    store: State<'_, SessionStore>,
) -> Result<(), AppError> {
    store
        .rename_session(&session_id, Some(&title))
        .map_err(session_to_app_error)
}

#[tauri::command]
#[specta::specta]
pub fn delete_session(session_id: String, store: State<'_, SessionStore>) -> Result<(), AppError> {
    store
        .delete_session(&session_id)
        .map_err(session_to_app_error)
}

#[tauri::command]
#[specta::specta]
pub fn get_session_messages(
    session_id: String,
    store: State<'_, SessionStore>,
) -> Result<Vec<ChatMessage>, AppError> {
    let rows = store
        .list_messages(&session_id)
        .map_err(session_to_app_error)?;
    Ok(rows.into_iter().map(domain_message_to_dto).collect())
}

/// 分页拉取消息（M1S23）：offset 从最新消息起算，返回正序窗口，供前端滚动到顶加载更早。
#[tauri::command]
#[specta::specta]
pub fn get_session_messages_page(
    session_id: String,
    page: MessagePageInput,
    store: State<'_, SessionStore>,
) -> Result<MessagePage, AppError> {
    let result = store
        .list_messages_page(&session_id, page.limit, page.offset)
        .map_err(session_to_app_error)?;
    Ok(domain_message_page_to_dto(result))
}

#[tauri::command]
#[specta::specta]
pub fn list_timeline_nodes(
    session_id: String,
    store: State<'_, TimelineStore>,
) -> Result<Vec<String>, AppError> {
    // 返回原始 node_json 字符串数组，与 timeline-event 频道的 nodeJson 同构；
    // 前端用同一个零信任 parseTimelineNode 解析，IPC 层不重复定义 DTO。
    store
        .list_session_node_json(&session_id)
        .map_err(storage_to_app_error)
}

// ───────────────────────── checkpoint 域（M1S17 F4） ─────────────────────────

/// 检查点域错误 → IPC 边界错误；稳定码沿用 `checkpoint.*`，前端按码映射文案。
fn checkpoint_to_app_error(err: CheckpointError) -> AppError {
    AppError {
        code: err.code().to_string(),
        message: err.to_string(),
    }
}

/// 领域检查点 → 列表 DTO（不含 payload 明细）。
fn domain_checkpoint_to_summary(record: DomainCheckpointRecord) -> CheckpointSummary {
    CheckpointSummary {
        id: record.id,
        session_id: record.session_id,
        label: record.label,
        created_at: record.created_at,
    }
}

/// 领域检查点 → 详情 DTO（额外回传快照提交 sha）。
fn domain_checkpoint_to_detail(record: DomainCheckpointRecord) -> CheckpointDetail {
    CheckpointDetail {
        id: record.id,
        session_id: record.session_id,
        label: record.label,
        created_at: record.created_at,
        commit: record.payload.commit,
    }
}

/// 动作前创建检查点；返回含快照 commit 的详情，供前端发起 diff/回滚。
#[tauri::command]
#[specta::specta]
pub fn create_checkpoint(
    session_id: String,
    label: String,
    store: State<'_, CheckpointStore>,
) -> Result<CheckpointDetail, AppError> {
    let record = store
        .create_checkpoint(&session_id, label)
        .map_err(checkpoint_to_app_error)?;
    Ok(domain_checkpoint_to_detail(record))
}

/// 列出会话的全部检查点（创建时间升序）。
#[tauri::command]
#[specta::specta]
pub fn list_checkpoints(
    session_id: String,
    store: State<'_, CheckpointStore>,
) -> Result<Vec<CheckpointSummary>, AppError> {
    let rows = store
        .list_checkpoints(&session_id)
        .map_err(checkpoint_to_app_error)?;
    Ok(rows.into_iter().map(domain_checkpoint_to_summary).collect())
}

/// 生成某检查点与当前工作树的 unified diff 文本（空串表示无差异）。
#[tauri::command]
#[specta::specta]
pub fn diff_checkpoint(
    session_id: String,
    checkpoint_id: String,
    store: State<'_, CheckpointStore>,
) -> Result<String, AppError> {
    store
        .diff_checkpoint(&session_id, &checkpoint_id)
        .map_err(checkpoint_to_app_error)
}

/// 回滚到指定检查点；core 层已做 blob 清单字节对拍，不一致即错误而非假成功。
#[tauri::command]
#[specta::specta]
pub fn rollback_checkpoint(
    session_id: String,
    checkpoint_id: String,
    store: State<'_, CheckpointStore>,
) -> Result<RollbackResult, AppError> {
    let outcome = store
        .rollback(&session_id, &checkpoint_id)
        .map_err(checkpoint_to_app_error)?;
    Ok(RollbackResult {
        checkpoint_id: outcome.checkpoint_id,
        tracked_files: outcome.tracked_files as u32,
        byte_identical: outcome.byte_identical,
    })
}

// ───────────────────────── 通用目录快照域（M1S18 F4 通用） ─────────────────────────

/// 领域目录快照 → 列表 DTO（路径转字符串、文件数收窄为 u32 合 bigint 纪律）。
fn domain_directory_snapshot_to_summary(
    record: DomainDirectorySnapshotRecord,
) -> DirectorySnapshotSummary {
    DirectorySnapshotSummary {
        id: record.id,
        session_id: record.session_id,
        label: record.label,
        source_dir: record.source_dir.to_string_lossy().into_owned(),
        file_count: record.file_count as u32,
        created_at: record.created_at,
    }
}

/// 对非 git 目录做快照（staging 原子发布，失败安全无半写）；返回快照列表项。
#[tauri::command]
#[specta::specta]
pub fn create_directory_snapshot(
    session_id: String,
    source_dir: String,
    label: String,
    store: State<'_, DirectorySnapshotStore>,
) -> Result<DirectorySnapshotSummary, AppError> {
    let record = store
        .create_snapshot(&session_id, std::path::Path::new(&source_dir), label)
        .map_err(checkpoint_to_app_error)?;
    Ok(domain_directory_snapshot_to_summary(record))
}

/// 列出会话的全部通用目录快照（创建时间升序）。
#[tauri::command]
#[specta::specta]
pub fn list_directory_snapshots(
    session_id: String,
    store: State<'_, DirectorySnapshotStore>,
) -> Result<Vec<DirectorySnapshotSummary>, AppError> {
    let rows = store
        .list_snapshots(&session_id)
        .map_err(checkpoint_to_app_error)?;
    Ok(rows
        .into_iter()
        .map(domain_directory_snapshot_to_summary)
        .collect())
}

/// 回滚通用目录快照；core 层已逐文件字节对拍，不一致即错误而非假成功。
#[tauri::command]
#[specta::specta]
pub fn rollback_directory_snapshot(
    session_id: String,
    snapshot_id: String,
    store: State<'_, DirectorySnapshotStore>,
) -> Result<DirectoryRollbackResult, AppError> {
    let outcome = store
        .rollback(&session_id, &snapshot_id)
        .map_err(checkpoint_to_app_error)?;
    Ok(DirectoryRollbackResult {
        snapshot_id: outcome.snapshot_id,
        files_restored: outcome.files_restored as u32,
        byte_identical: outcome.byte_identical,
    })
}

// ───────────────────────── run 检查点域（M2S11 多 agent 审查/回滚） ─────────────────────────

/// 领域 run 检查点 → 列表 DTO（不含 payload 明细）。
fn domain_run_checkpoint_to_summary(record: DomainRunCheckpointRecord) -> RunCheckpointSummary {
    RunCheckpointSummary {
        id: record.id,
        run_id: record.run_id,
        label: record.label,
        created_at: record.created_at,
    }
}

/// 领域 run 检查点 → 详情 DTO（额外回传快照提交 sha）。
fn domain_run_checkpoint_to_detail(record: DomainRunCheckpointRecord) -> RunCheckpointDetail {
    RunCheckpointDetail {
        id: record.id,
        run_id: record.run_id,
        label: record.label,
        created_at: record.created_at,
        commit: record.payload.commit,
    }
}

/// 旁路记录一条 run 检查点审计；审计失败只告警，不回滚已成功的检查点动作
/// （与隐私开关/热键命令同一旁路策略：可观测性不能让主操作不可用）。
fn record_run_checkpoint_audit(
    audit: &State<'_, AuditStore>,
    action: &str,
    run_id: &str,
    checkpoint_id: Option<&str>,
    result: &str,
) {
    let entry = AuditEntry {
        id: format!("{action}-{}", now_audit_ms()),
        action: action.to_string(),
        target: format!("run:{run_id}"),
        decision: DomainDecision::Allow,
        result: result.to_string(),
        // run 不是聊天会话：session_id 留空，run 归属由 target 承载。
        session_id: None,
        checkpoint_id: checkpoint_id.map(str::to_string),
    };
    if let Err(err) = audit.record(entry) {
        tracing::warn!(error = %err, action, run_id, "run checkpoint audit failed; action kept");
    }
}

/// 动作前为某 run 创建检查点；返回含快照 commit 的详情，供前端发起 diff/回滚。
#[tauri::command]
#[specta::specta]
pub fn create_run_checkpoint(
    run_id: String,
    label: String,
    store: State<'_, RunCheckpointStore>,
    audit: State<'_, AuditStore>,
) -> Result<RunCheckpointDetail, AppError> {
    let record = store
        .create_run_checkpoint(&run_id, label)
        .map_err(checkpoint_to_app_error)?;
    record_run_checkpoint_audit(
        &audit,
        "run_checkpoint.create",
        &run_id,
        Some(&record.id),
        "ok",
    );
    Ok(domain_run_checkpoint_to_detail(record))
}

/// 列出某 run 的全部检查点（创建时间升序）。
#[tauri::command]
#[specta::specta]
pub fn list_run_checkpoints(
    run_id: String,
    store: State<'_, RunCheckpointStore>,
) -> Result<Vec<RunCheckpointSummary>, AppError> {
    let rows = store
        .list_run_checkpoints(&run_id)
        .map_err(checkpoint_to_app_error)?;
    Ok(rows
        .into_iter()
        .map(domain_run_checkpoint_to_summary)
        .collect())
}

/// 生成某 run 检查点与其当前工作树的 unified diff 文本（空串表示无差异）。
#[tauri::command]
#[specta::specta]
pub fn diff_run_checkpoint(
    run_id: String,
    checkpoint_id: String,
    store: State<'_, RunCheckpointStore>,
    audit: State<'_, AuditStore>,
) -> Result<String, AppError> {
    let diff = store
        .diff_run_checkpoint(&run_id, &checkpoint_id)
        .map_err(checkpoint_to_app_error)?;
    record_run_checkpoint_audit(
        &audit,
        "run_checkpoint.diff",
        &run_id,
        Some(&checkpoint_id),
        "ok",
    );
    Ok(diff)
}

/// 回滚指定 run 到其检查点；core 已做 blob 清单字节对拍，只影响该 run worktree，其他 run 不动。
#[tauri::command]
#[specta::specta]
pub fn rollback_run_checkpoint(
    run_id: String,
    checkpoint_id: String,
    store: State<'_, RunCheckpointStore>,
    audit: State<'_, AuditStore>,
) -> Result<RunRollbackResult, AppError> {
    let outcome = store
        .rollback_run(&run_id, &checkpoint_id)
        .map_err(checkpoint_to_app_error)?;
    record_run_checkpoint_audit(
        &audit,
        "run_checkpoint.rollback",
        &run_id,
        Some(&checkpoint_id),
        "ok",
    );
    Ok(RunRollbackResult {
        checkpoint_id: outcome.checkpoint_id,
        run_id: outcome.run_id,
        tracked_files: outcome.tracked_files as u32,
        byte_identical: outcome.byte_identical,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn send_message(
    session_id: String,
    content: String,
    runtime: State<'_, ChatRuntime>,
    store: State<'_, SessionStore>,
) -> Result<(), AppError> {
    // 入参先做面向前端的稳定错误（保留 E3S1 契约的 chat.invalid_input 线值）。
    if session_id.trim().is_empty() || content.trim().is_empty() {
        return Err(AppError {
            code: "chat.invalid_input".to_string(),
            message: "session_id and content are required".to_string(),
        });
    }
    // 用户消息先落库（会话不存在/内容为空经 session.* 稳定码上抛），再启动流式回复。
    store
        .append_message(&session_id, DomainMessageRole::User, &content)
        .map_err(session_to_app_error)?;
    // 流式结果只走事件总线（stream:chunk/done/error），命令本身立即返回。
    runtime
        .send_message(&session_id, &content)
        .await
        .map_err(provider_to_app_error)
}

#[tauri::command]
#[specta::specta]
pub fn cancel_stream(session_id: String, runtime: State<'_, ChatRuntime>) -> Result<(), AppError> {
    // 幂等：无活跃流时也返回 Ok，前端重复点停止不报错。
    runtime.cancel_stream(&session_id);
    Ok(())
}

/// provider 领域错误 → IPC 边界错误。错误码沿用 `provider.*` 稳定线值，
/// 前端据码映射文案，不依赖 message 文本（ADR-0008）。
fn provider_to_app_error(err: ProviderError) -> AppError {
    AppError {
        code: err.code().to_string(),
        message: err.to_string(),
    }
}

// ───────────────────────── mcp 域 ─────────────────────────

/// mcp 运行时错误 → IPC 边界错误；稳定码沿用 `mcp.runtime.*`，前端按码映射文案。
fn mcp_to_app_error(err: crate::mcp::McpRuntimeError) -> AppError {
    AppError {
        code: err.code().to_string(),
        message: err.to_string(),
    }
}

/// 连接状态枚举（运行时四态）→ 设置页状态枚举（含配置态）。
fn map_connection_status(status: McpConnectionStatus) -> McpServerStatus {
    match status {
        McpConnectionStatus::Connecting => McpServerStatus::Connecting,
        McpConnectionStatus::Connected => McpServerStatus::Connected,
        McpConnectionStatus::Failed => McpServerStatus::Failed,
        McpConnectionStatus::Disconnected => McpServerStatus::Disconnected,
    }
}

/// 写路径 DTO → 领域配置 + 密钥值；非敏感 env 缺省为空表，密钥值缺省为空表
/// （仅当 `secret_env_keys` 也为空时才合法，否则仓储的键集一致性校验会报错）。
fn input_to_domain(input: McpServerInput) -> (DomainMcpServerConfig, SecretEnvs) {
    let config = DomainMcpServerConfig {
        id: input.id,
        display_name: input.display_name,
        command: input.command,
        args: input.args,
        env: input.env.unwrap_or_default(),
        secret_env_keys: input.secret_env_keys,
    };
    let secrets = SecretEnvs {
        values: input.secret_env_values.unwrap_or_default(),
    };
    (config, secrets)
}

/// 列出 server 卡片：配置（不含密钥）+ 实时连通状态 + 已连接 server 的工具数。
#[tauri::command]
#[specta::specta]
pub async fn list_mcp_servers(hub: State<'_, McpHub>) -> Result<Vec<McpServerView>, AppError> {
    let configs = hub.list_configs().map_err(mcp_to_app_error)?;
    let snapshot = hub.status_snapshot().await;

    let mut views = Vec::with_capacity(configs.len());
    for config in configs {
        let status = snapshot
            .get(&config.id)
            .copied()
            .map(map_connection_status)
            .unwrap_or(McpServerStatus::Configured);
        // 工具数只对已连接 server 探测；未连接/失败安全回 0，单 server 探测失败不拖垮整列。
        let tool_count = if status == McpServerStatus::Connected {
            match hub.list_tools(&config.id).await {
                Ok(tools) => tools.len() as u32,
                Err(_) => 0,
            }
        } else {
            0
        };
        views.push(McpServerView {
            config: McpServerConfig {
                id: config.id,
                display_name: config.display_name,
                command: config.command,
                args: config.args,
                secret_env_keys: config.secret_env_keys,
            },
            status,
            tool_count,
        });
    }
    Ok(views)
}

/// 新增 server 配置（密钥值只进保险库）。
#[tauri::command]
#[specta::specta]
pub fn create_mcp_server(input: McpServerInput, hub: State<'_, McpHub>) -> Result<(), AppError> {
    let (config, secrets) = input_to_domain(input);
    hub.create_server(&config, &secrets)
        .map_err(mcp_to_app_error)
}

/// 更新 server 配置（密钥集合差量同步在仓储内完成）。
#[tauri::command]
#[specta::specta]
pub fn update_mcp_server(input: McpServerInput, hub: State<'_, McpHub>) -> Result<(), AppError> {
    let (config, secrets) = input_to_domain(input);
    hub.update_server(&config, &secrets)
        .map_err(mcp_to_app_error)
}

/// 删除 server：先断开子进程（失败不阻塞），再级联删配置与密钥。
#[tauri::command]
#[specta::specta]
pub async fn delete_mcp_server(server_id: String, hub: State<'_, McpHub>) -> Result<(), AppError> {
    hub.delete_server(&server_id)
        .await
        .map_err(mcp_to_app_error)
}

/// 连接单个 server（解析密钥 → 拉起子进程 → initialize 握手）。
#[tauri::command]
#[specta::specta]
pub async fn connect_mcp_server(server_id: String, hub: State<'_, McpHub>) -> Result<(), AppError> {
    hub.connect_server(&server_id)
        .await
        .map_err(mcp_to_app_error)
}

/// 断开单个 server（优雅终止子进程；未连接是 no-op）。
#[tauri::command]
#[specta::specta]
pub async fn disconnect_mcp_server(
    server_id: String,
    hub: State<'_, McpHub>,
) -> Result<(), AppError> {
    hub.disconnect_server(&server_id)
        .await
        .map_err(mcp_to_app_error)
}

/// 应用启动预热：逐个连接全部已配置 server，返回失败 id 列表（故障隔离，永不整体报错）。
#[tauri::command]
#[specta::specta]
pub async fn connect_all_mcp_servers(hub: State<'_, McpHub>) -> Result<Vec<String>, AppError> {
    Ok(hub.connect_all().await)
}

/// 实时连通状态快照（事件之外的轮询兜底）。
#[tauri::command]
#[specta::specta]
pub async fn mcp_status_snapshot(hub: State<'_, McpHub>) -> Result<Vec<McpStatusItem>, AppError> {
    let snapshot = hub.status_snapshot().await;
    Ok(snapshot
        .into_iter()
        .map(|(server_id, status)| McpStatusItem {
            server_id,
            status: map_connection_status(status),
        })
        .collect())
}

/// 列出某 server 暴露的工具（连接失效时重连层自动恢复）。
#[tauri::command]
#[specta::specta]
pub async fn list_mcp_tools(
    server_id: String,
    hub: State<'_, McpHub>,
) -> Result<Vec<McpTool>, AppError> {
    let tools = hub.list_tools(&server_id).await.map_err(mcp_to_app_error)?;
    Ok(tools
        .into_iter()
        .map(|info| McpTool {
            server_id: info.server_id,
            name: info.name,
            description: info.description,
            input_schema: info.input_schema_json,
        })
        .collect())
}

/// 调用工具（core 侧落审批 + 结果双审计；返回文本与 MCP 错误标记）。
///
/// `arguments_json` 是 JSON object 字符串：specta 禁止直接导出 `serde_json::Value`
/// （内含 i64，BigInt 精度风险），故边界用字符串承载、在此解析为 object。
#[tauri::command]
#[specta::specta]
pub async fn call_mcp_tool(
    server_id: String,
    tool: String,
    arguments_json: String,
    session_id: Option<String>,
    hub: State<'_, McpHub>,
) -> Result<McpToolCallResult, AppError> {
    let parsed: serde_json::Value =
        serde_json::from_str(&arguments_json).map_err(|err| AppError {
            code: "mcp.runtime.bad_arguments".to_string(),
            message: format!("arguments must be valid JSON: {err}"),
        })?;
    let arguments = match parsed {
        serde_json::Value::Object(map) => map,
        _ => {
            return Err(AppError {
                code: "mcp.runtime.bad_arguments".to_string(),
                message: "arguments must be a JSON object".to_string(),
            })
        }
    };
    let result = hub
        .call_tool(&server_id, &tool, arguments, session_id)
        .await
        .map_err(mcp_to_app_error)?;
    Ok(McpToolCallResult {
        server_id: result.server_id,
        tool: result.tool,
        text: result.text,
        is_tool_error: result.is_tool_error,
    })
}

// ───────────────────────── 本地 MCP 白名单域（M1S20/F6） ─────────────────────────

/// 本地能力域错误 → IPC 边界错误；稳定码沿用 `mcp.local.*`，前端按码映射文案。
fn local_capability_to_app_error(err: LocalCapabilityError) -> AppError {
    AppError {
        code: err.code().to_string(),
        message: err.to_string(),
    }
}

/// 本地授权记录 → IPC 读模型（字段同名，仅类型转换）。
fn domain_local_grant_to_view(grant: DomainLocalGrant) -> LocalGrantView {
    LocalGrantView {
        tool: grant.tool,
        scope: grant.scope,
        created_at: grant.created_at,
    }
}

/// 列出本地 MCP 白名单全部授权（按工具、scope 排序）。
#[tauri::command]
#[specta::specta]
pub fn list_local_grants(db: State<'_, Arc<Db>>) -> Result<Vec<LocalGrantView>, AppError> {
    let store = LocalCapabilityStore::new(db.as_ref());
    let grants = store.list_grants().map_err(local_capability_to_app_error)?;
    Ok(grants.into_iter().map(domain_local_grant_to_view).collect())
}

/// 授权一个 `(tool, scope)`：未知工具/非法路径被拒，重复授权幂等刷新时间戳。
#[tauri::command]
#[specta::specta]
pub fn grant_local_capability(
    input: LocalGrantInput,
    db: State<'_, Arc<Db>>,
) -> Result<LocalGrantView, AppError> {
    let store = LocalCapabilityStore::new(db.as_ref());
    store
        .grant(&input.tool, &input.scope)
        .map_err(local_capability_to_app_error)?;
    // 回读归一后的 scope（前端拿到的是词法归一形态，不回显未处理入参）。
    let grants = store.list_grants().map_err(local_capability_to_app_error)?;
    grants
        .into_iter()
        .find(|g| g.tool == input.tool.trim())
        .map(domain_local_grant_to_view)
        .ok_or_else(|| AppError {
            code: "mcp.local.storage_error".to_string(),
            message: "grant not visible after insert".to_string(),
        })
}

/// 撤销一个 `(tool, scope)` 授权；不存在返回 `mcp.not_found`（复用配置域 NotFound 码）。
#[tauri::command]
#[specta::specta]
pub fn revoke_local_capability(
    input: LocalGrantInput,
    db: State<'_, Arc<Db>>,
) -> Result<(), AppError> {
    let store = LocalCapabilityStore::new(db.as_ref());
    store
        .revoke(&input.tool, &input.scope)
        .map_err(|err| AppError {
            code: err.code().to_string(),
            message: err.to_string(),
        })?;
    Ok(())
}

// ───────────────────────── 审批域（M1S16：待决列表 + 人工裁决） ─────────────────────────

/// mcp 待决审批快照 → IPC DTO（字段同名，仅类型转换）。
fn domain_pending_to_dto(pending: DomainPendingApproval) -> PendingApproval {
    PendingApproval {
        request_id: pending.request_id,
        action: pending.action,
        target: pending.target,
        session_id: pending.session_id,
        server_id: pending.server_id,
        tool: pending.tool,
    }
}

/// 列出当前所有待人工裁决的审批请求（前端弹窗轮询/事件驱动拉取）。
#[tauri::command]
#[specta::specta]
pub async fn list_pending_approvals(
    registry: State<'_, ApprovalRegistry>,
) -> Result<Vec<PendingApproval>, AppError> {
    let pending = registry.list_pending().await;
    Ok(pending.into_iter().map(domain_pending_to_dto).collect())
}

/// 提交人工裁决（Allow/Ask/Deny）。请求不存在或已处理时返回稳定错误码，不视为崩溃。
#[tauri::command]
#[specta::specta]
pub async fn submit_approval_decision(
    request_id: String,
    decision: PolicyDecision,
    registry: State<'_, ApprovalRegistry>,
) -> Result<(), AppError> {
    let domain_decision = match decision {
        PolicyDecision::Allow => DomainDecision::Allow,
        PolicyDecision::Ask => DomainDecision::Ask,
        PolicyDecision::Deny => DomainDecision::Deny,
    };
    match registry.resolve(&request_id, domain_decision).await {
        ApprovalResolveOutcome::Resolved => Ok(()),
        ApprovalResolveOutcome::Unknown => Err(AppError {
            code: "approval.unknown_request".to_string(),
            message: format!("approval request '{request_id}' is missing or already resolved"),
        }),
    }
}

// ───────────────────────── audit 域 ─────────────────────────

/// 审计域错误 → IPC 边界错误。审计错误无细分稳定码方法，按变体归并为 `audit.*` 码。
fn audit_to_app_error(err: crate::core::audit::AuditError) -> AppError {
    let code = match &err {
        crate::core::audit::AuditError::Storage(_) => "audit.storage_error",
        crate::core::audit::AuditError::Serde(_) => "audit.serde_error",
        crate::core::audit::AuditError::Io(_) => "audit.export_io_error",
    };
    AppError {
        code: code.to_string(),
        message: err.to_string(),
    }
}

/// core 策略决策 → IPC 决策枚举（线值一致，match 保证新增变体编译期暴露）。
fn domain_decision_to_dto(decision: DomainDecision) -> PolicyDecision {
    match decision {
        DomainDecision::Allow => PolicyDecision::Allow,
        DomainDecision::Ask => PolicyDecision::Ask,
        DomainDecision::Deny => PolicyDecision::Deny,
    }
}

/// core 自由字符串 action → IPC 动作枚举。
///
/// core 的 `action` 是自由字符串，存在 `tool_call.approval` / `tool_call.result` 这类带后缀的
/// 同族线值，而 IPC 枚举只有 8 个分类。规则：先按 `tool_call` 前缀归并到 `ToolCall`，
/// 其余精确匹配枚举线值；无法识别的保守归 `MessageSend`（不丢事件，且 `target`/`result` 保留细节）。
fn domain_action_to_dto(action: &str) -> AuditAction {
    if action.starts_with("tool_call") {
        return AuditAction::ToolCall;
    }
    match action {
        "config_update" => AuditAction::ConfigUpdate,
        "provider_connect" => AuditAction::ProviderConnect,
        "message_send" | "send_message" => AuditAction::MessageSend,
        "tool_call" => AuditAction::ToolCall,
        "payment" => AuditAction::Payment,
        "delete" => AuditAction::Delete,
        "commit" => AuditAction::Commit,
        _ => AuditAction::MessageSend,
    }
}

/// core 审计记录 → IPC DTO（snake_case 字段经 DTO 的 camelCase 重命名出 JSON）。
fn domain_audit_record_to_dto(record: DomainAuditRecord) -> AuditEvent {
    AuditEvent {
        id: record.id,
        ts: record.ts,
        action: domain_action_to_dto(&record.action),
        target: record.target,
        decision: domain_decision_to_dto(record.decision),
        result: record.result,
        session_id: record.session_id,
        checkpoint_id: record.checkpoint_id,
    }
}

/// IPC 过滤 DTO → core 过滤领域结构（空白字符串归一为 None）。
fn audit_filter_to_domain(filter: Option<AuditQueryFilter>) -> DomainAuditFilter {
    let Some(filter) = filter else {
        return DomainAuditFilter::default();
    };
    let normalize = |value: Option<String>| value.filter(|v| !v.trim().is_empty());
    DomainAuditFilter {
        since_ms: filter.since_ms,
        until_ms: filter.until_ms,
        action: normalize(filter.action),
        session_id: normalize(filter.session_id),
    }
}

#[tauri::command]
#[specta::specta]
pub fn query_audit_events(
    audit: State<'_, AuditStore>,
    filter: Option<AuditQueryFilter>,
    limit: u32,
) -> Result<Vec<AuditEvent>, AppError> {
    // 基础类型入参（u32）验证；上限保护防止一次性拉全表。
    if limit > 1000 {
        return Err(AppError {
            code: "audit.limit_too_large".to_string(),
            message: "limit must not exceed 1000".to_string(),
        });
    }
    let records = audit
        .query(&audit_filter_to_domain(filter), limit)
        .map_err(audit_to_app_error)?;
    Ok(records
        .into_iter()
        .map(domain_audit_record_to_dto)
        .collect())
}

#[tauri::command]
#[specta::specta]
pub fn export_audit_jsonl(
    audit: State<'_, AuditStore>,
    filter: Option<AuditQueryFilter>,
    limit: u32,
    path: String,
) -> Result<AuditExportResult, AppError> {
    if limit > 1000 {
        return Err(AppError {
            code: "audit.limit_too_large".to_string(),
            message: "limit must not exceed 1000".to_string(),
        });
    }
    if path.trim().is_empty() {
        return Err(AppError {
            code: "audit.invalid_export_path".to_string(),
            message: "export path must not be empty".to_string(),
        });
    }
    let count = audit
        .export_jsonl(
            &audit_filter_to_domain(filter),
            limit,
            std::path::Path::new(&path),
        )
        .map_err(audit_to_app_error)?;
    Ok(AuditExportResult {
        path,
        count: count as u32,
    })
}

/// 查询一次任务（按会话归属）的完整动作链（M1S19 F10 补全）。
///
/// 与 [`query_audit_events`] 的倒序过滤不同，本命令固定按 `ts ASC, id ASC` 因果正序返回，
/// 且只含 `session_id` 精确匹配的记录；`action` 为可选前缀（空白归一为 None 取全部动作）。
/// 审批人工裁决经 `decision`（allow/ask/deny）、执行结果经 `result` 字段在链上完整表达。
#[tauri::command]
#[specta::specta]
pub fn query_task_audit_chain(
    audit: State<'_, AuditStore>,
    session_id: String,
    action: Option<String>,
    limit: u32,
) -> Result<Vec<AuditEvent>, AppError> {
    if session_id.trim().is_empty() {
        return Err(AppError {
            code: "audit.invalid_session".to_string(),
            message: "session_id must not be empty".to_string(),
        });
    }
    if limit > 1000 {
        return Err(AppError {
            code: "audit.limit_too_large".to_string(),
            message: "limit must not exceed 1000".to_string(),
        });
    }
    let action = action.filter(|v| !v.trim().is_empty());
    let records = audit
        .task_chain(&session_id, action.as_deref(), limit)
        .map_err(audit_to_app_error)?;
    Ok(records
        .into_iter()
        .map(domain_audit_record_to_dto)
        .collect())
}

/// 把一次任务的动作链导出为 JSONL（正序，每行一条 [`AuditEvent`]），复用通用导出 DTO。
#[tauri::command]
#[specta::specta]
pub fn export_task_audit_jsonl(
    audit: State<'_, AuditStore>,
    session_id: String,
    action: Option<String>,
    limit: u32,
    path: String,
) -> Result<AuditExportResult, AppError> {
    if session_id.trim().is_empty() {
        return Err(AppError {
            code: "audit.invalid_session".to_string(),
            message: "session_id must not be empty".to_string(),
        });
    }
    if limit > 1000 {
        return Err(AppError {
            code: "audit.limit_too_large".to_string(),
            message: "limit must not exceed 1000".to_string(),
        });
    }
    if path.trim().is_empty() {
        return Err(AppError {
            code: "audit.invalid_export_path".to_string(),
            message: "export path must not be empty".to_string(),
        });
    }
    let action = action.filter(|v| !v.trim().is_empty());
    let count = audit
        .export_task_chain_jsonl(
            &session_id,
            action.as_deref(),
            limit,
            std::path::Path::new(&path),
        )
        .map_err(audit_to_app_error)?;
    Ok(AuditExportResult {
        path,
        count: count as u32,
    })
}

// ───────────────────────── vault 域 ─────────────────────────

#[tauri::command]
#[specta::specta]
pub async fn store_secret(secret: SecretWrite) -> Result<(), AppError> {
    // E3S4 接 Windows Credential Manager；spike 只验签名。
    let _ = secret;
    Err(placeholder_error("store_secret"))
}

// ───────────────────────── 事件（Rust → 前端，§4.2 命名空间） ─────────────────────────

/// 流式 token 块。事件名经 tauri-specta 转 camelCase（streamChunk），
/// 但监听频道字符串保持后端定义的语义，前端用生成的 `events` 访问器不手写频道名。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct StreamChunkEvent {
    pub session_id: String,
    /// 增量文本（delta），前端追加渲染。
    pub delta: String,
    /// 序号，用于断流重连续传。u32 足够（约 42 亿），且规避 specta bigint-forbidden。
    pub seq: u32,
}

/// 审计实时投影事件（audit:event 频道）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct AuditEventEvent {
    pub event: AuditEvent,
}

/// `stream:done`：一次流正常结束。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct StreamDoneEvent {
    pub session_id: String,
}

/// `stream:error`：流异常终止（可诊断错误码 + 英文技术消息）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct StreamErrorEvent {
    pub session_id: String,
    pub code: String,
    pub message: String,
}

/// `timeline:event`：步骤节点。M0 承载已序列化节点（mock 驱动），真实节点类型 M1 定型。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEvent {
    pub session_id: String,
    /// 已序列化的步骤节点 JSON（规划/工具/观察/产物），前端按需解析。
    pub node_json: String,
}

/// `approval:request`：审批请求（M0 仅占位频道，M1 接 F3 真实拦截与四动作硬规则）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRequestEvent {
    pub request_id: String,
    /// 动作标识（付款/发信/删除/提交等），E3S7 起对齐权限引擎枚举。
    pub action: String,
    pub target: String,
}

/// `mcp:status`：MCP server 上下线/崩溃/重连（故障隔离的实时投影）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct McpStatusEvent {
    pub server_id: String,
    /// 线值对齐 McpServerStatus（configured/connected/failed）或重连中的扩展态。
    pub status: String,
    pub detail: Option<String>,
}

/// `board:status`：多 agent 看板快照事件（M2S9）。
///
/// core 总线以 JSON 字符串发布（不反向依赖 orchestr），桥接层反序列化为领域快照再转
/// 强类型 DTO；一条坏投影不打断主流程，降级为日志（同 audit 桥的失败关闭纪律）。
/// `seq` 单调递增，前端据此检测事件缺口/乱序并在重连后用快照命令对账。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct BoardStatusEvent {
    pub snapshot: BoardSnapshotDto,
}

// ───────────────────────── system 域（E2S7：tray 驻留 / 全局快捷键） ─────────────────────────

/// 唤起并聚焦主窗口。前端在快捷键提示、tray 相关 UI 中可显式调用；
/// 实际托盘点击由 Rust 侧 `ipc::system::show_main_window` 直接处理，不经 IPC。
#[tauri::command]
#[specta::specta]
pub fn show_main_window(app: tauri::AppHandle) -> Result<(), AppError> {
    crate::ipc::system::show_main_window(&app);
    Ok(())
}

/// 返回当前生效的全局快捷键（M1S7 起读 HotkeyManager 运行态，可被 set_hotkey 换绑）。
///
/// M0 时期只回默认线值 `Ctrl+Shift+M`；M1S7 接入 HotkeyManager 后返回运行期实际生效的
/// 规范化线格式（FFI 注册失败时仍返回配置值），供前端设置页回显。
#[tauri::command]
#[specta::specta]
pub fn register_hotkey(manager: State<'_, HotkeyManager>) -> Result<String, AppError> {
    Ok(manager.current_wire())
}

/// 读取某看板的最新聚合快照（M2S9）。
///
/// 事件之外的轮询/重连对账兜底：前端正常经 `board:status` 事件增量更新，断连后用本命令
/// 按 boardId 拉权威快照、以 `seq` 校准本地状态。板尚未创建（无任何生命周期事件）时返回
/// 稳定错误码 `board.not_found`，由前端区分「未开始」与「空板」。
#[tauri::command]
#[specta::specta]
pub fn get_board_snapshot(
    board_id: String,
    registry: State<'_, DomainBoardRegistry>,
) -> Result<BoardSnapshotDto, AppError> {
    registry
        .snapshot(&board_id)
        .map(board_snapshot_to_dto)
        .ok_or_else(|| AppError {
            code: "board.not_found".to_string(),
            message: format!("no board registered for board_id {board_id}"),
        })
}

/// 在命令定义模块内完成登记。
///
/// `#[tauri::command]` / `#[specta::specta]` 生成的是 `macro_rules!` 宏，
/// 只有定义所在模块的文本作用域可见；`collect_commands!` / `collect_events!`
/// 必须在这里展开，跨模块 `use` 函数名也无法看到这些内部宏。
pub fn register(builder: Builder<tauri::Wry>) -> Builder<tauri::Wry> {
    builder
        .commands(collect_commands![
            get_config,
            update_config,
            update_privacy_toggles,
            set_hotkey,
            set_language,
            set_active_provider,
            grant_trusted_tool,
            revoke_trusted_tool,
            list_providers,
            create_provider,
            update_provider,
            delete_provider,
            list_provider_models,
            test_provider_connection,
            create_session,
            list_sessions,
            archive_session,
            restore_session,
            rename_session,
            delete_session,
            get_session_messages,
            get_session_messages_page,
            list_timeline_nodes,
            create_checkpoint,
            list_checkpoints,
            diff_checkpoint,
            rollback_checkpoint,
            create_directory_snapshot,
            list_directory_snapshots,
            rollback_directory_snapshot,
            create_run_checkpoint,
            list_run_checkpoints,
            diff_run_checkpoint,
            rollback_run_checkpoint,
            send_message,
            cancel_stream,
            list_mcp_servers,
            create_mcp_server,
            update_mcp_server,
            delete_mcp_server,
            connect_mcp_server,
            disconnect_mcp_server,
            connect_all_mcp_servers,
            mcp_status_snapshot,
            list_mcp_tools,
            call_mcp_tool,
            list_local_grants,
            grant_local_capability,
            revoke_local_capability,
            list_pending_approvals,
            submit_approval_decision,
            query_audit_events,
            export_audit_jsonl,
            query_task_audit_chain,
            export_task_audit_jsonl,
            store_secret,
            show_main_window,
            register_hotkey,
            get_board_snapshot,
        ])
        .events(collect_events![
            StreamChunkEvent,
            StreamDoneEvent,
            StreamErrorEvent,
            TimelineEvent,
            ApprovalRequestEvent,
            AuditEventEvent,
            McpStatusEvent,
            BoardStatusEvent,
        ])
}

/// 把 core 层 [`DomainEvent`] 桥接成对应的 tauri-specta 事件并发射到前端。
///
/// 这是 core 总线与传输层的唯一接缝：core 不认识 tauri，所有 `emit` 集中在这里。
/// `timeline`/`audit` 两个携带 JSON 的变体在 core 侧已序列化为字符串，此处原样透传，
/// 避免在桥接层二次反序列化。
pub fn emit_domain_event(app: &tauri::AppHandle, event: &DomainEvent) {
    let result = match event {
        DomainEvent::StreamChunk {
            session_id,
            delta,
            seq,
        } => StreamChunkEvent {
            session_id: session_id.clone(),
            delta: delta.clone(),
            seq: *seq,
        }
        .emit(app),
        DomainEvent::StreamDone { session_id } => StreamDoneEvent {
            session_id: session_id.clone(),
        }
        .emit(app),
        DomainEvent::StreamError {
            session_id,
            code,
            message,
        } => StreamErrorEvent {
            session_id: session_id.clone(),
            code: code.clone(),
            message: message.clone(),
        }
        .emit(app),
        DomainEvent::Timeline {
            session_id,
            node_json,
        } => TimelineEvent {
            session_id: session_id.clone(),
            node_json: node_json.clone(),
        }
        .emit(app),
        DomainEvent::ApprovalRequest {
            request_id,
            action,
            target,
        } => ApprovalRequestEvent {
            request_id: request_id.clone(),
            action: action.clone(),
            target: target.clone(),
        }
        .emit(app),
        DomainEvent::Audit { event_json } => {
            // core 投影的是 snake_case 的领域 AuditRecord（action 为自由字符串），与 IPC 的
            // camelCase + AuditAction 枚举形态不同：先反序列化为领域类型，再走唯一转换函数进
            // 强类型频道。失败不 panic（一条坏审计投影不应打断主流程），降级为日志。
            match serde_json::from_str::<DomainAuditRecord>(event_json) {
                Ok(record) => AuditEventEvent {
                    event: domain_audit_record_to_dto(record),
                }
                .emit(app),
                Err(err) => {
                    tracing::warn!(error = %err, "eventbus bridge: skip malformed audit event");
                    return;
                }
            }
        }
        DomainEvent::McpStatus {
            server_id,
            status,
            detail,
        } => McpStatusEvent {
            server_id: server_id.clone(),
            status: status.clone(),
            detail: detail.clone(),
        }
        .emit(app),
        DomainEvent::BoardStatus {
            board_id: _,
            snapshot_json,
        } => {
            // core 总线只携带 JSON 字符串（不反向依赖 orchestr，避模块环）。这里反序列化回
            // 领域快照再走唯一转换函数进强类型频道。坏投影只降级日志，不打断主流程（同 Audit 臂）。
            match serde_json::from_str::<crate::orchestr::BoardSnapshot>(snapshot_json) {
                Ok(snapshot) => BoardStatusEvent {
                    snapshot: board_snapshot_to_dto(snapshot),
                }
                .emit(app),
                Err(err) => {
                    tracing::warn!(error = %err, "eventbus bridge: skip malformed board event");
                    return;
                }
            }
        }
    };
    if let Err(err) = result {
        // 前端无监听者时 emit 也可能报错；总线不因此中断，E1S6 起经 tracing 记录。
        tracing::warn!(error = %err, "eventbus bridge: emit failed");
    }
}
