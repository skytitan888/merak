// SPDX-License-Identifier: MIT

//! 跨 IPC 边界的共享 DTO（E3S1 代表性定型集）。
//!
//! 设计约束：
//! - 每个边界类型同时 derive `serde`（运行时序列化）与 `specta::Type`（TS 生成），二者不可缺一。
//! - ID 在 M0 一律用 `String`（uuid crate 留待 E3S3 持久化层按需要引入，避免 spike 扩面）。
//! - 时间戳用毫秒级 `f64`（Unix epoch ms 的 JSON number），前端 `new Date(ms)` 还原。
//!   不用 i64：specta 默认禁止导出 64 位整数（JS Number 仅 53 位精度，见 bigint-forbidden）；
//!   epoch ms 在 2873 年前都远低于 2^53，f64 毫秒精度无损。不用 BigInt 以保持 JS 互操作惯例。
//! - 枚举默认走 serde 外部标签，TS 生成为可辨识联合；需要稳定线协议时再显式 `#[serde(tag = ...)]`。
//! - 命名约定（单一来源，serde 与 specta 同时生效）：结构体字段 `#[serde(rename_all = "camelCase")]`
//!   出 JSON/TS 即 JS 惯例 camelCase；枚举变体保留 `rename_all = "snake_case"`，线值如 `"config_update"`。
//!   命令/事件访问器由 tauri-specta 默认转 camelCase（get_config → getConfig），无需额外配置。

use serde::{Deserialize, Serialize};
use specta::Type;

// ───────────────────────── config 域 ─────────────────────────

/// 审批档位（商业文档安全模型两档 + 未来扩展位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalMode {
    /// 每个有副作用动作都询问（默认安全值）。
    Strict,
    /// 低风险自动、高风险仍硬暂停。
    Balanced,
}

/// 应用配置根对象（E3S2 落 schema 版本与迁移，此处先定型字段）。
/// 「始终允许」工具授权（M1S15），与领域 `TrustedToolGrant` 同形、camelCase 线值。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrustedToolGrant {
    /// MCP server id。
    pub server_id: String,
    /// 工具名（不含 server 前缀）。
    pub tool: String,
    /// 授权时间，Unix epoch 毫秒。
    pub granted_at: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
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
    /// 全局主题（外观设置，E2 已支持 dark/light/system）。
    pub theme: ThemePreference,
    /// 「始终允许」工具授权列表（M1S15，schema v2 新增）；默认空=最小权限。
    #[serde(default)]
    pub trusted_tools: Vec<TrustedToolGrant>,
    /// 允许数据出境（M1S31，schema v3 新增）：默认 false=本地优先，跨境/出站同步关闭。
    #[serde(default)]
    pub data_egress_enabled: bool,
    /// 允许本地数据用于模型训练/改进（M1S31，schema v3 新增）：默认 false=默认不进训练。
    #[serde(default)]
    pub model_training_enabled: bool,
    /// 全局快捷键线格式（M1S7，schema v4 新增），默认 Ctrl+Shift+M。
    #[serde(default = "default_hotkey_dto")]
    pub hotkey: String,
    /// 界面语言 BCP-47 线格式（M1S6，schema v5 新增），默认 en，zh-CN 预留。
    #[serde(default = "default_language_dto")]
    pub language: String,
}

/// DTO 默认快捷键（serde default 需函数路径），与 core `DEFAULT_HOTKEY` 同值。
fn default_hotkey_dto() -> String {
    "Ctrl+Shift+M".to_string()
}

/// DTO 默认界面语言（serde default 需函数路径），与 core `DEFAULT_LANGUAGE` 同值。
fn default_language_dto() -> String {
    "en".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    Dark,
    Light,
    System,
}

/// 隐私开关写请求（M1S31）：只承载两个合规开关，禁止前端整体替换 AppConfig 伪造版本号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyToggleInput {
    /// 允许数据出境（默认安全值 false）。
    pub data_egress_enabled: bool,
    /// 允许本地数据用于模型训练/改进（默认安全值 false）。
    pub model_training_enabled: bool,
}

/// 快捷键写请求（M1S7）：只承载快捷键线格式，禁止前端整体替换 AppConfig 伪造版本号。
/// 语法合法性由命令层经 HotkeySpec::parse 校验。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyInput {
    /// 快捷键线格式，如 "Ctrl+Shift+M"。
    pub hotkey: String,
}

/// 界面语言写请求（M1S6）：只承载语言线格式，禁止前端整体替换 AppConfig 伪造版本号。
/// 白名单校验由 core `is_supported_language` 在落盘前 fail-closed 完成。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LanguageInput {
    /// BCP-47 语言线格式，当前仅 "en" / "zh-CN"。
    pub language: String,
}

// ───────────────────────── provider 域 ─────────────────────────

/// 模型提供商类型。OpenAI 兼容自定义 base URL 同时覆盖 OpenRouter 与本地 Ollama（OQ-6）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Openai,
    Anthropic,
    OpenaiCompatible,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub id: String,
    pub kind: ProviderKind,
    pub display_name: String,
    /// 自定义 base URL；官方厂商为 None 走默认端点。
    pub base_url: Option<String>,
    /// 已保存的默认模型 id（非敏感，回显供编辑表单回填；未设置为 None）。
    #[specta(optional)]
    pub default_model: Option<String>,
    /// API key 是否已经在保险库存存（绝不回传明文，只回布尔态）。
    pub has_secret: bool,
}

/// 连通性自测结果（test_provider_connection 返回值）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub latency_ms: Option<u32>,
    /// 失败时的可诊断错误码（E1S6 统一错误码表），成功为 None。
    pub error: Option<AppError>,
}

/// provider 写路径入参（创建/更新非敏感配置）。
///
/// 读模型 [`ProviderInfo`] 不含密钥；`api_key` 只在创建或轮换时携带，明文只进保险库、
/// 绝不回读。更新时省略（None）表示不动现有密钥，传空串表示清除。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInput {
    pub id: String,
    pub display_name: String,
    pub kind: ProviderKind,
    /// 自定义 base URL；官方厂商（openai/anthropic）为 None 走内置默认端点，
    /// openai_compatible 必填（仓储 validate 强校验）。
    #[specta(optional)]
    pub base_url: Option<String>,
    /// 默认模型 id，供对话运行时选模型；M0 可空。
    #[specta(optional)]
    pub default_model: Option<String>,
    /// API key 明文（只进 vault）；创建时随带，更新时 None=不变、空串=清除。
    #[specta(optional)]
    pub api_key: Option<String>,
}

/// provider 暴露的模型（list_provider_models 返回项），对应领域 ModelInfo 的边界投影。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModel {
    pub id: String,
    pub display_name: Option<String>,
}

// ───────────────────────── chat 域 ─────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    User,
    Assistant,
    System,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub session_id: String,
    pub role: MessageRole,
    pub content: String,
    /// 创建时间（Unix epoch ms，f64 承载以规避 specta bigint-forbidden）。
    pub created_at: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    /// Unix epoch ms（f64，见模块头说明）。
    pub created_at: f64,
    /// Unix epoch ms（f64，见模块头说明）。
    pub updated_at: f64,
    pub message_count: u32,
    /// 归档标记（M1S23）：默认列表只看未归档，显式范围可查归档/全部。
    pub archived: bool,
}

/// 列表的归档范围（M1S23），线值与领域枚举一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SessionArchiveScopeDto {
    /// 仅未归档（默认）。
    #[default]
    Active,
    /// 仅已归档。
    Archived,
    /// 不按归档状态过滤。
    All,
}

/// 消息分页结果（M1S23），messages 始终按时间正序，服务前端"滚动到顶加载更早"。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MessagePage {
    pub messages: Vec<ChatMessage>,
    /// 该会话消息总数（不受分页影响）。
    pub total: u32,
    pub limit: u32,
    /// 从最新消息起算的偏移（0=最新一页）。
    pub offset: u32,
    /// 是否还有更早的消息。
    pub has_more: bool,
}

/// 消息分页入参（M1S23），offset 从最新消息起算。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MessagePageInput {
    pub limit: u32,
    pub offset: u32,
}

// ───────────────────────── mcp 域 ─────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum McpServerStatus {
    /// 已配置未连接。
    Configured,
    /// 正在拉起子进程 / initialize 握手（含自动重连窗口）。
    Connecting,
    /// initialize 握手成功。
    Connected,
    /// 子进程崩溃或握手失败（故障隔离，不拖垮主进程）。
    Failed,
    /// 已配置且曾连接后被主动断开 / 重连预算耗尽回到空闲。
    Disconnected,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
    pub id: String,
    pub display_name: String,
    /// stdio transport 启动命令。
    pub command: String,
    pub args: Vec<String>,
    /// 需要注入的密钥环境变量名；值运行时从保险库取，绝不存明文。
    pub secret_env_keys: Vec<String>,
}

/// 写路径（创建/更新）入参：读模型 `McpServerConfig` 不含明文 env，
/// 这里额外携带非敏感 env 与"变量名→明文值"的密钥表（值只进保险库，不回读）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct McpServerInput {
    pub id: String,
    pub display_name: String,
    pub command: String,
    pub args: Vec<String>,
    /// 非敏感环境变量（明文随配置入库）。
    #[specta(optional)]
    pub env: Option<std::collections::BTreeMap<String, String>>,
    pub secret_env_keys: Vec<String>,
    /// 密钥变量名 → 明文值；键集必须与 `secret_env_keys` 完全一致（仓储强校验）。
    #[specta(optional)]
    pub secret_env_values: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct McpTool {
    pub server_id: String,
    pub name: String,
    pub description: Option<String>,
    /// JSON Schema 字符串（MCP 协议原样承载，前端按需解析）。
    pub input_schema: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct McpServerView {
    #[serde(flatten)]
    pub config: McpServerConfig,
    pub status: McpServerStatus,
    pub tool_count: u32,
}

/// 实时连通状态快照的一项（server_id → 状态线值），供设置页轮询/事件兜底。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct McpStatusItem {
    pub server_id: String,
    pub status: McpServerStatus,
}

/// 工具调用结果（透传 MCP 文本块与错误标记；审计在 core 侧落库）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct McpToolCallResult {
    pub server_id: String,
    pub tool: String,
    pub text: String,
    pub is_tool_error: bool,
}

/// 本地 MCP 白名单授权的读模型（M1S20，对应 core `LocalGrant` 一行）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalGrantView {
    pub tool: String,
    /// 词法归一后的绝对目录 scope。
    pub scope: String,
    pub created_at: f64,
}

/// 本地 MCP 白名单写路径入参（授权/撤销共用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalGrantInput {
    pub tool: String,
    pub scope: String,
}

/// 待人工裁决的审批请求快照（M1S16，对应 mcp 层 `PendingApproval`）。
///
/// 由 `list_pending_approvals` 命令返回，前端弹窗（M1S11）据此渲染并经
/// `submit_approval_decision` 回传三态裁决。字段 camelCase，action 为硬暂停动作线值。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PendingApproval {
    pub request_id: String,
    pub action: String,
    pub target: String,
    pub session_id: Option<String>,
    /// 触发审批的 MCP server 标识（M1S15，供"始终允许"精确授权，不从 target 反解）。
    pub server_id: String,
    /// 触发审批的工具名（M1S15，与 server_id 共同组成可信工具坐标）。
    pub tool: String,
}

// ───────────────────────── audit 域 ─────────────────────────

/// 审计动作分类（四动作硬规则在此枚举里固定，任何档位不可关，E3S7 接策略引擎）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AuditAction {
    ConfigUpdate,
    ProviderConnect,
    MessageSend,
    ToolCall,
    /// 硬暂停动作族。
    Payment,
    SendMessage,
    Delete,
    Commit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PolicyDecision {
    Allow,
    Ask,
    Deny,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AuditEvent {
    pub id: String,
    /// Unix epoch ms（f64，见模块头说明）。
    pub ts: f64,
    pub action: AuditAction,
    pub target: String,
    pub decision: PolicyDecision,
    pub result: String,
    pub session_id: Option<String>,
    pub checkpoint_id: Option<String>,
}

/// 审计查询过滤（E3S5）。所有字段可选；`None` 不参与约束，全 `None` 退化为全量（受 limit 约束）。
///
/// `action` 走 core 前缀匹配：传 `"tool_call"` 可一次覆盖 `tool_call` /
/// `tool_call.approval` / `tool_call.result` 整个工具调用族。时间为 Unix epoch ms（含边界）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AuditQueryFilter {
    pub since_ms: Option<f64>,
    pub until_ms: Option<f64>,
    pub action: Option<String>,
    pub session_id: Option<String>,
}

/// JSONL 导出结果（E3S5 F10 底座）：返回落盘路径与实际写入行数，供前端展示与复核。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AuditExportResult {
    pub path: String,
    pub count: u32,
}

// ───────────────────────── checkpoint 域（M1S17 F4） ─────────────────────────

/// 检查点列表项（不含 payload 明细，供侧栏/历史展示）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointSummary {
    pub id: String,
    pub session_id: String,
    pub label: String,
    /// Unix epoch ms（f64，全仓时间戳约定）。
    pub created_at: f64,
}

/// 检查点详情：在列表项基础上回传快照提交 sha（diff/回滚的锚点）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointDetail {
    pub id: String,
    pub session_id: String,
    pub label: String,
    pub created_at: f64,
    pub commit: String,
}

/// 回滚结果：带回滚后字节对拍确认（`byte_identical` 恒为 true 才返回 Ok）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RollbackResult {
    pub checkpoint_id: String,
    pub tracked_files: u32,
    pub byte_identical: bool,
}

// ───────────────────────── 通用目录快照域（M1S18 F4 通用） ─────────────────────────

/// 通用目录快照列表项（非 git 场景；含源目录与文件数，供历史展示与回滚锚定）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DirectorySnapshotSummary {
    pub id: String,
    pub session_id: String,
    pub label: String,
    /// 被快照的用户目录绝对路径。
    pub source_dir: String,
    /// 快照内常规文件数。
    pub file_count: u32,
    /// Unix epoch ms（f64，全仓时间戳约定）。
    pub created_at: f64,
}

/// 通用目录快照回滚结果：还原文件数 + 字节对拍确认（恒 true 才 Ok）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryRollbackResult {
    pub snapshot_id: String,
    pub files_restored: u32,
    pub byte_identical: bool,
}

// ───────────────────────── run 检查点域（M2S11 多 agent 审查/回滚） ─────────────────────────

/// 并行 run 检查点列表项（不含 payload 明细，供看板按 run 分组展示）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunCheckpointSummary {
    pub id: String,
    pub run_id: String,
    pub label: String,
    /// Unix epoch ms（f64，全仓时间戳约定）。
    pub created_at: f64,
}

/// run 检查点详情：额外回传快照提交 sha（diff/回滚的锚点）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunCheckpointDetail {
    pub id: String,
    pub run_id: String,
    pub label: String,
    pub created_at: f64,
    pub commit: String,
}

/// run 回滚结果：带 run 归属与字节对拍确认（`byte_identical` 恒 true 才返回 Ok）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunRollbackResult {
    pub checkpoint_id: String,
    pub run_id: String,
    pub tracked_files: u32,
    pub byte_identical: bool,
}

// ───────────────────────── vault 域 ─────────────────────────

/// 保险库写入入参（值只进不出现在日志；get_secret 仅在受控命令内调用）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SecretWrite {
    pub key: String,
    pub value: String,
}

// ───────────────────────── board 域（M2S9 多 agent 看板） ─────────────────────────

/// 看板单 run 的执行状态（领域 `orchestr::types::RunStatus` 的 IPC 投影，snake_case 线值）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum BoardRunStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl From<crate::orchestr::RunStatus> for BoardRunStatus {
    fn from(value: crate::orchestr::RunStatus) -> Self {
        match value {
            crate::orchestr::RunStatus::Queued => BoardRunStatus::Queued,
            crate::orchestr::RunStatus::Running => BoardRunStatus::Running,
            crate::orchestr::RunStatus::Succeeded => BoardRunStatus::Succeeded,
            crate::orchestr::RunStatus::Failed => BoardRunStatus::Failed,
            crate::orchestr::RunStatus::Cancelled => BoardRunStatus::Cancelled,
        }
    }
}

/// 看板单 run 投影（执行状态 + 正交审批标记 + 时间戳）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BoardRun {
    pub run_id: String,
    pub agent_id: String,
    pub status: BoardRunStatus,
    pub waiting_approval: bool,
    pub created_at: f64,
    pub updated_at: f64,
}

/// 看板五态计数（待审批独立，因与执行状态正交）。
///
/// 计数在 IPC 边界用 `u32` 而非 `usize`：specta 禁止导出 bigint 风格类型（JS Number 仅
/// 53 位精度），领域层仍用 `usize`，转换函数以 `as u32` 收窄（看板规模远低于 u32 上限）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BoardCounts {
    pub queued: u32,
    pub running: u32,
    pub waiting_approval: u32,
    pub succeeded: u32,
    pub failed: u32,
    pub cancelled: u32,
}

/// 完整看板快照 DTO（事件流折叠投影，前端可整包替换本地状态）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BoardSnapshot {
    pub board_id: String,
    /// 单调递增投影序号，前端据此检测缺口/乱序并做重放对账。
    pub seq: u32,
    pub runs: Vec<BoardRun>,
    pub counts: BoardCounts,
    pub total: u32,
    pub all_terminal: bool,
}

/// 领域看板快照 → IPC DTO（逐字段映射，传输类型不进 core/orchestr）。
#[must_use]
pub fn board_snapshot_to_dto(snapshot: crate::orchestr::BoardSnapshot) -> BoardSnapshot {
    BoardSnapshot {
        board_id: snapshot.board_id,
        seq: snapshot.seq,
        runs: snapshot
            .runs
            .into_iter()
            .map(|run| BoardRun {
                run_id: run.run_id,
                agent_id: run.agent_id,
                status: run.status.into(),
                waiting_approval: run.waiting_approval,
                created_at: run.created_at,
                updated_at: run.updated_at,
            })
            .collect(),
        counts: BoardCounts {
            queued: snapshot.counts.queued as u32,
            running: snapshot.counts.running as u32,
            waiting_approval: snapshot.counts.waiting_approval as u32,
            succeeded: snapshot.counts.succeeded as u32,
            failed: snapshot.counts.failed as u32,
            cancelled: snapshot.counts.cancelled as u32,
        },
        total: snapshot.total as u32,
        all_terminal: snapshot.all_terminal,
    }
}

// ───────────────────────── 统一错误 ─────────────────────────

/// 跨 IPC 边界的结构化错误。命令返回 `Result<T, AppError>`，
/// tauri-specta 默认 Throw 模式下前端 Promise reject 此对象。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    /// 稳定错误码（如 `provider.auth_failed`），前端据此映射文案与文档链接。
    pub code: String,
    /// 英文技术细节，不直接面向终端用户；用户文案走 i18n 查表。
    pub message: String,
}
