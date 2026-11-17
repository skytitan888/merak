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

use crate::core::eventbus::DomainEvent;
use crate::ipc::ChatRuntime;
use crate::providers::error::ProviderError;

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
pub async fn send_message(
    session_id: String,
    content: String,
    runtime: State<'_, ChatRuntime>,
) -> Result<(), AppError> {
    // 入参先做面向前端的稳定错误（保留 E3S1 契约的 chat.invalid_input 线值）。
    if session_id.trim().is_empty() || content.trim().is_empty() {
        return Err(AppError {
            code: "chat.invalid_input".to_string(),
            message: "session_id and content are required".to_string(),
        });
    }
    // 流式结果只走事件总线（stream:chunk/done/error），命令本身立即返回。
    runtime
        .send_message(&session_id, &content)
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
        .events(collect_events![
            StreamChunkEvent,
            StreamDoneEvent,
            StreamErrorEvent,
            TimelineEvent,
            ApprovalRequestEvent,
            AuditEventEvent,
            McpStatusEvent,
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
            // audit 事件在 core 侧已是 AuditEvent JSON；解析回强类型再走强类型频道，
            // 失败不 panic（一条坏审计投影不应打断主流程），降级为日志。
            match serde_json::from_str::<AuditEvent>(event_json) {
                Ok(audit) => AuditEventEvent { event: audit }.emit(app),
                Err(err) => {
                    eprintln!("eventbus bridge: skip malformed audit event: {err}");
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
    };
    if let Err(err) = result {
        // 前端无监听者时 emit 也可能报错；总线不因此中断，记录待 E1S6 日志底座接管。
        eprintln!("eventbus bridge: emit failed: {err}");
    }
}
