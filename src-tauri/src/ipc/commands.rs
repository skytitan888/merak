//! IPC 命令与事件登记集（E3S1 代表性切片）。
//!
//! E3S1 只定型契约与调用链，不接真实存储/网络：命令体返回占位数据或 `NotImplemented`，
//! 后续 Story（E3S2 配置、E3S3 持久化、E4 provider、E5 MCP）把实现填进同一签名，
//! 已生成的 TS 绑定因此保持稳定。
//!
//! 命令必须双标注：`#[tauri::command]` 注册运行时调用，`#[specta::specta]` 暴露给类型生成。

use serde::{Deserialize, Serialize};
use tauri_specta::{collect_commands, collect_events, Builder, Event};

use super::types::{
    AppConfig, AppError, ApprovalMode, AuditEvent, ConnectionTestResult, McpServerView,
    ProviderInfo, SecretWrite, SessionSummary, ThemePreference,
};

/// E3S1 阶段未实现命令的统一错误码；实现落地后替换为领域错误。
const NOT_IMPLEMENTED: &str = "system.not_implemented";

fn placeholder_error(what: &str) -> AppError {
    AppError {
        code: NOT_IMPLEMENTED.to_string(),
        message: format!("{what} is contracted in E3S1 but implemented in a later story"),
    }
}

// ───────────────────────── config 域 ─────────────────────────

#[tauri::command]
#[specta::specta]
pub fn get_config() -> Result<AppConfig, AppError> {
    // E3S2 接配置存储；这里返回默认安全值验证类型管线。
    Ok(AppConfig {
        schema_version: 1,
        telemetry_enabled: false,
        approval_mode: ApprovalMode::Strict,
        active_provider_id: None,
        theme: ThemePreference::Dark,
    })
}

#[tauri::command]
#[specta::specta]
pub fn update_config(config: AppConfig) -> Result<AppConfig, AppError> {
    // 单写入口占位；E3S2 落迁移与审计触发。
    Ok(config)
}

// ───────────────────────── provider 域 ─────────────────────────

#[tauri::command]
#[specta::specta]
pub fn list_providers() -> Result<Vec<ProviderInfo>, AppError> {
    Ok(Vec::new())
}

#[tauri::command]
#[specta::specta]
pub async fn test_provider_connection(
    provider_id: String,
) -> Result<ConnectionTestResult, AppError> {
    // 异步命令签名验证：tauri-specta 对 async fn 的绑定生成。
    if provider_id.is_empty() {
        return Ok(ConnectionTestResult {
            ok: false,
            latency_ms: None,
            error: Some(AppError {
                code: "provider.invalid_id".to_string(),
                message: "provider_id must not be empty".to_string(),
            }),
        });
    }
    Err(placeholder_error("test_provider_connection"))
}

// ───────────────────────── chat 域 ─────────────────────────

#[tauri::command]
#[specta::specta]
pub fn list_sessions() -> Result<Vec<SessionSummary>, AppError> {
    Ok(Vec::new())
}

#[tauri::command]
#[specta::specta]
pub async fn send_message(session_id: String, content: String) -> Result<(), AppError> {
    // 异步、多入参（camelCase 转换由 tauri-specta 处理）；真实流式走事件总线 E3S6。
    if session_id.is_empty() || content.is_empty() {
        return Err(AppError {
            code: "chat.invalid_input".to_string(),
            message: "session_id and content are required".to_string(),
        });
    }
    Err(placeholder_error("send_message"))
}

#[tauri::command]
#[specta::specta]
pub fn cancel_stream(session_id: String) -> Result<(), AppError> {
    let _ = session_id;
    Ok(())
}

// ───────────────────────── mcp 域 ─────────────────────────

#[tauri::command]
#[specta::specta]
pub fn list_mcp_servers() -> Result<Vec<McpServerView>, AppError> {
    Ok(Vec::new())
}

// ───────────────────────── audit 域 ─────────────────────────

#[tauri::command]
#[specta::specta]
pub fn query_audit_events(limit: u32) -> Result<Vec<AuditEvent>, AppError> {
    // 基础类型入参（u32）验证；filter 结构体在 E3S5 定型。
    if limit > 1000 {
        return Err(AppError {
            code: "audit.limit_too_large".to_string(),
            message: "limit must not exceed 1000".to_string(),
        });
    }
    Ok(Vec::new())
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
            list_providers,
            test_provider_connection,
            list_sessions,
            send_message,
            cancel_stream,
            list_mcp_servers,
            query_audit_events,
            store_secret,
        ])
        .events(collect_events![StreamChunkEvent, AuditEventEvent])
}
