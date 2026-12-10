// SPDX-License-Identifier: MIT

//! ACP `sessionUpdate` 通知 → Merak timeline 节点的桥接器（M2S5）。
//!
//! 职责：把 [`SessionNotification`] 流映射为 M1S8 已定型的四类强类型
//! [`TimelineNode`]（plan/tool/observation/artifact），经共享的 [`TimelineEmitter`]
//! 发射并由其收口处落库；不另造同义枚举、不新增事件频道，前端解析/渲染零改动。
//!
//! 分层（对齐 `approval.rs`）：本模块只做纯逻辑映射与有状态聚合，不做 I/O、不依赖
//! tauri/async，可用录制的协议样本离线穷举单测。实际的通知读取（`drain_updates`）与
//! 进程托管仍在平台读任务，本桥接器在锁外消费一批通知。
//!
//! 映射表（ACP `SessionUpdate` 22 变体 → timeline）：
//! - `ToolCall` / `ToolCallUpdate` → `tool` 节点，按 `toolCallId` upsert
//!   （running→done/error 复用同一 id/seq，排序位置不漂移）。
//! - `Plan` / `PlanUpdate` → `plan` 节点，按 plan id upsert（整表替换语义）。
//! - `PlanRemoved` → 丢弃（timeline 是追加式审计轨迹，不物理删节点；见 ADR-0067）。
//! - `AgentMessageChunk` → `observation` 节点，按 `messageId` 聚合流式分片。
//! - 其余变体（用户消息、思考分片、模式/配置/用量/通知/压缩/子会话等）→ `None`
//!   安全降级，不产出节点；未知/未来变体经通配分支同样丢弃，绝不因新通知类型崩溃。
//!
//! 前向兼容：`SessionUpdate` 带 `#[non_exhaustive]`，match 必须保留通配分支，
//! 这正是“未知通知类型丢弃不崩溃”契约的编译期保证。

use std::collections::HashMap;
use std::sync::Arc;

use agent_client_protocol::v1::schema::{
    ContentBlock, PlanEntryStatus, PlanUpdateContent, SessionNotification, SessionUpdate,
    TextContent, ToolCall, ToolCallId, ToolCallStatus, ToolCallUpdate,
};

use crate::core::timeline::{
    now_epoch_ms, TimelineEmitter, TimelineNode, TimelineNodeKind, TimelineNodeStatus,
};

/// 桥接器在 timeline `source` 字段统一打的 ACP 来源前缀，便于与 MCP（`mcp.*`）/mock 区分。
pub const ACP_SOURCE_PREFIX: &str = "acp";

/// observation 节点 detail 承载的文本上限（折叠区展示，超长截断避免单节点撑爆 node_json）。
const MAX_DETAIL_CHARS: usize = 500;

/// 一个已发射 timeline 节点的可复用元数据：upsert 时沿用同一 seq/startedAt，
/// 保证前端按 id 合并后排序位置不漂移（与 `TimelineEmitter::finish_tool` 同语义）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct NodeHandle {
    seq: u32,
    started_at: u64,
}

/// ACP 通知 → timeline 的有状态桥接器。
///
/// 持有共享 [`TimelineEmitter`]（其内部已有全局单调 seq 与可选持久化），并按稳定的
/// ACP 标识（toolCallId / planId / messageId）记住每个逻辑节点已分配的 seq/startedAt，
/// 使同一逻辑实体的多次更新走 upsert 而非新增。节点 seq 一律由 emitter 全局分配，
/// 本桥接器不另立计数器，避免与 MCP/computer-use 等生产者的 seq 空间冲突。
#[derive(Debug)]
pub struct AcpTimelineBridge {
    emitter: Arc<TimelineEmitter>,
    /// 逻辑节点键（带类型前缀防 id 跨域碰撞）→ 已分配的 seq/startedAt。
    handles: HashMap<String, NodeHandle>,
    /// 按 messageId 累积的 agent 文本分片，供 observation upsert 时重建完整 detail。
    message_text: HashMap<String, String>,
    /// 仅用于无 messageId 分片的唯一键序号，不参与 timeline 全局 seq。
    anon_counter: u32,
}

impl AcpTimelineBridge {
    /// 绑定一个 timeline 发射器。发射节点的 seq 由发射器全局分配，本桥接器只缓存
    /// 用于 upsert 的句柄；因此多个生产者（MCP/ACP/computer-use）共享同一 seq 空间。
    #[must_use]
    pub fn new(emitter: Arc<TimelineEmitter>) -> Self {
        Self {
            emitter,
            handles: HashMap::new(),
            message_text: HashMap::new(),
            anon_counter: 0,
        }
    }

    /// 消费一条 ACP 通知，按需发射零个或一个 timeline 节点。
    ///
    /// 返回 `true` 表示产生了节点（测试与上层计数用）；`false` 表示该通知被安全降级丢弃。
    /// 永不 panic：任何 `non_exhaustive` 未知变体都走通配分支返回 `false`。
    pub fn handle_notification(&mut self, notification: &SessionNotification) -> bool {
        let merak_session_id = notification.session_id.0.to_string();
        match &notification.update {
            SessionUpdate::ToolCall(call) => {
                self.emit_tool_call(&merak_session_id, call);
                true
            }
            SessionUpdate::ToolCallUpdate(update) => {
                self.emit_tool_update(&merak_session_id, update);
                true
            }
            SessionUpdate::Plan(plan) => {
                // 无独立 id 的整表计划：用会话内固定键，使后续 Plan 更新可 upsert。
                self.emit_plan(
                    &merak_session_id,
                    "default",
                    summarize_plan_entries(plan.entries.iter()),
                );
                true
            }
            SessionUpdate::PlanUpdate(plan_update) => {
                let (plan_key, summary) = describe_plan_update(plan_update);
                self.emit_plan(&merak_session_id, &plan_key, summary);
                true
            }
            SessionUpdate::PlanRemoved(_removed) => {
                // 追加式审计轨迹不物理删节点；前端仍展示历史计划。丢弃移除通知。
                false
            }
            SessionUpdate::AgentMessageChunk(chunk) => {
                self.emit_agent_message(&merak_session_id, chunk);
                // 非文本/空文本块在内部降级不产节点，但对调用方仍视为“已消费”。
                true
            }
            // 用户消息分片、思考分片、命令/模式/配置/会话信息/用量/通知/压缩/子会话等，
            // 均不属于本卡定义的四类过程节点，安全降级。
            SessionUpdate::UserMessageChunk(_)
            | SessionUpdate::AgentThoughtChunk(_)
            | SessionUpdate::AvailableCommandsUpdate(_)
            | SessionUpdate::CurrentModeUpdate(_)
            | SessionUpdate::ConfigOptionUpdate(_)
            | SessionUpdate::SessionInfoUpdate(_)
            | SessionUpdate::UsageUpdate(_)
            | SessionUpdate::Notice(_)
            | SessionUpdate::CompactionUpdate(_)
            | SessionUpdate::CompactionSummaryChunk(_)
            | SessionUpdate::SubagentUpdate(_)
            | SessionUpdate::SessionMessage(_)
            | SessionUpdate::SessionMessageChunk(_) => false,
            // non_exhaustive 前向兼容：未来 ACP 版本新增的通知类型一律丢弃，不崩溃。
            _ => false,
        }
    }

    /// 消费一批通知（保持到达顺序），返回实际发射的节点数。
    pub fn handle_batch(&mut self, notifications: &[SessionNotification]) -> usize {
        notifications
            .iter()
            .filter(|n| self.handle_notification(n))
            .count()
    }

    /// 发射/更新一个 tool 节点（`ToolCall` 首报）。
    fn emit_tool_call(&mut self, session_id: &str, call: &ToolCall) {
        let key = tool_key(&call.tool_call_id);
        let status = map_tool_status(call.status);
        let title = tool_title(call.title.as_str(), call.name.as_deref());
        let source = call
            .name
            .clone()
            .unwrap_or_else(|| ACP_SOURCE_PREFIX.to_string());
        let detail = call
            .raw_input
            .as_ref()
            .map(|v| truncate_detail(&v.to_string()));
        self.upsert_node(
            &key,
            session_id,
            TimelineNodeKind::Tool,
            status,
            title,
            source,
            detail,
        );
    }

    /// 发射/更新一个 tool 节点（`ToolCallUpdate` 增量）。
    ///
    /// 更新只带变化字段：标题/名称/状态/明细缺失时回退到可展示的占位，绝不因缺字段
    /// 产出空 title（前端 `parseTimelineNode` 对空 title 会判非法而丢弃）。
    fn emit_tool_update(&mut self, session_id: &str, update: &ToolCallUpdate) {
        let key = tool_key(&update.tool_call_id);
        let f = &update.fields;
        let status = f
            .status
            .map_or(TimelineNodeStatus::Running, map_tool_status);
        let title = f
            .title
            .clone()
            .or_else(|| f.name.clone())
            .unwrap_or_else(|| format!("tool {}", update.tool_call_id.0));
        let source = f
            .name
            .clone()
            .unwrap_or_else(|| ACP_SOURCE_PREFIX.to_string());
        let detail = f
            .raw_output
            .as_ref()
            .map(|v| truncate_detail(&v.to_string()))
            .or_else(|| {
                f.raw_input
                    .as_ref()
                    .map(|v| truncate_detail(&v.to_string()))
            });
        self.upsert_node(
            &key,
            session_id,
            TimelineNodeKind::Tool,
            status,
            title,
            source,
            detail,
        );
    }

    /// 发射/更新一个 plan 节点。
    fn emit_plan(&mut self, session_id: &str, plan_key: &str, summary: String) {
        let key = format!("plan:{plan_key}");
        let done = summary.is_empty();
        self.upsert_node(
            &key,
            session_id,
            TimelineNodeKind::Plan,
            // 计划节点本身无独立失败态：有内容即运行中轨迹，空清单视为完成。
            if done {
                TimelineNodeStatus::Done
            } else {
                TimelineNodeStatus::Running
            },
            "执行计划".to_string(),
            format!("{ACP_SOURCE_PREFIX}.plan"),
            Some(summary),
        );
    }

    /// 发射/更新一个 observation 节点，按 messageId 聚合流式 agent 消息分片。
    ///
    /// 无 messageId 的分片退化为每条独立节点（键带本地匿名序号），保证不丢内容。
    /// 非文本块（图片/音频/资源）与空文本安全降级，不产节点。
    fn emit_agent_message(
        &mut self,
        session_id: &str,
        chunk: &agent_client_protocol::v1::schema::ContentChunk,
    ) {
        let Some(text) = text_of_content_block(&chunk.content) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let (key, title) = match &chunk.message_id {
            Some(mid) => (format!("msg:{}", mid.0), "agent 消息".to_string()),
            None => {
                let idx = self.anon_counter;
                self.anon_counter += 1;
                (format!("msg:anon:{idx}"), "agent 消息分片".to_string())
            }
        };
        // observation 聚合：同 messageId 的分片累加到 detail，节点在流期间保持 running，
        // 消息边界（无更多分片）由后续 Story 的流收尾处理；本卡保证可重放与不丢片。
        let merged = match self.message_text.get(&key) {
            Some(prior) => format!("{prior}{text}"),
            None => text.to_string(),
        };
        self.message_text.insert(key.clone(), merged.clone());
        self.upsert_node(
            &key,
            session_id,
            TimelineNodeKind::Observation,
            TimelineNodeStatus::Running,
            title,
            ACP_SOURCE_PREFIX.to_string(),
            Some(truncate_detail(&merged)),
        );
    }

    /// 统一 upsert 收口：新逻辑实体由 emitter 分配全局 seq，已存在实体复用 seq/startedAt。
    #[allow(clippy::too_many_arguments)]
    fn upsert_node(
        &mut self,
        key: &str,
        session_id: &str,
        kind: TimelineNodeKind,
        status: TimelineNodeStatus,
        title: String,
        source: String,
        detail: Option<String>,
    ) {
        let node_id = format!("acp:{key}");
        match self.handles.get(key) {
            Some(handle) => {
                // 复用 seq/startedAt，仅刷新状态/耗时/明细，duration 用当前累计。
                let duration = now_epoch_ms().saturating_sub(handle.started_at);
                let node = TimelineNode::new(
                    node_id,
                    session_id,
                    kind,
                    status,
                    title,
                    handle.seq,
                    handle.started_at,
                    duration,
                    source,
                    detail,
                );
                self.emitter.emit(node);
            }
            None => {
                let started_at = now_epoch_ms();
                // 全局 seq 在 emitter 内部原子分配，跨生产者单调。
                let node = self.emitter.emit_node(
                    node_id.clone(),
                    session_id,
                    kind,
                    status,
                    title,
                    started_at,
                    0,
                    source,
                    detail,
                );
                self.handles.insert(
                    key.to_string(),
                    NodeHandle {
                        seq: node.seq,
                        started_at,
                    },
                );
            }
        }
    }
}

// ---- 纯函数辅助（无状态，可独立单测）----

/// 构造 tool 节点的逻辑键。
fn tool_key(id: &ToolCallId) -> String {
    format!("tool:{}", id.0)
}

/// tool 节点人可读标题：优先 ACP title，缺失时退回工具名，再退回通用占位。
fn tool_title(title: &str, name: Option<&str>) -> String {
    if !title.is_empty() {
        title.to_string()
    } else {
        name.map_or_else(|| "工具调用".to_string(), |n| format!("调用 {n} 工具"))
    }
}

/// ACP 工具状态 → timeline 三态。`Pending`/`InProgress` 归 running，`Completed` 归 done，
/// `Failed` 归 error；`#[non_exhaustive]` 未知状态保守归 running（不谎报终态）。
#[must_use]
fn map_tool_status(status: ToolCallStatus) -> TimelineNodeStatus {
    match status {
        ToolCallStatus::Pending | ToolCallStatus::InProgress => TimelineNodeStatus::Running,
        ToolCallStatus::Completed => TimelineNodeStatus::Done,
        ToolCallStatus::Failed => TimelineNodeStatus::Error,
        _ => TimelineNodeStatus::Running,
    }
}

/// 从 [`ContentBlock`] 提取纯文本；非文本块返回 None。
fn text_of_content_block(block: &ContentBlock) -> Option<&str> {
    match block {
        ContentBlock::Text(TextContent { text, .. }) => Some(text),
        _ => None,
    }
}

/// 截断 detail 到 [`MAX_DETAIL_CHARS`]，按字符边界（非字节）截断避免切断 UTF-8。
fn truncate_detail(raw: &str) -> String {
    let count = raw.chars().count();
    if count <= MAX_DETAIL_CHARS {
        raw.to_string()
    } else {
        let head: String = raw.chars().take(MAX_DETAIL_CHARS).collect();
        format!("{head}…")
    }
}

/// 把结构化 plan 条目压成多行人类可读摘要（序号 + 状态标记 + 内容）。
fn summarize_plan_entries<'a, I>(entries: I) -> String
where
    I: IntoIterator<Item = &'a agent_client_protocol::v1::schema::PlanEntry>,
{
    entries
        .into_iter()
        .enumerate()
        .map(|(i, entry)| {
            let mark = plan_status_mark(&entry.status);
            format!("{}. {mark}{}", i + 1, entry.content)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// plan 条目前缀状态标记。
fn plan_status_mark(status: &PlanEntryStatus) -> &'static str {
    match status {
        PlanEntryStatus::Pending => "[ ] ",
        PlanEntryStatus::InProgress => "[~] ",
        PlanEntryStatus::Completed => "[x] ",
        // non_exhaustive 前向兼容：未知状态按待办渲染，不崩溃。
        _ => "[ ] ",
    }
}

/// 拆解 `PlanUpdate`：返回 (plan 键, 摘要)。Items 取其 planId 与条目，Markdown 取 planId 与正文。
fn describe_plan_update(
    update: &agent_client_protocol::v1::schema::PlanUpdate,
) -> (String, String) {
    match &update.plan {
        PlanUpdateContent::Items(items) => (
            items.plan_id.0.to_string(),
            summarize_plan_entries(items.entries.iter()),
        ),
        PlanUpdateContent::Markdown(md) => (md.plan_id.0.to_string(), md.content.clone()),
        // non_exhaustive 前向兼容：未来 PlanUpdate 形态降级为无内容的 default 计划节点，不崩溃。
        _ => ("default".to_string(), String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::eventbus::{DomainEvent, EventBus};
    use agent_client_protocol::v1::schema::{
        ContentChunk, ImageContent, MessageId, Notice, NoticeSeverity, Plan, PlanEntry,
        PlanEntryPriority, PlanId, PlanItems, PlanMarkdown, PlanRemoved, PlanUpdate, SessionId,
        SessionNotification, SessionUpdate, TextContent, ToolCall, ToolCallId, ToolCallStatus,
        ToolCallUpdate, ToolCallUpdateFields,
    };
    use std::sync::Mutex;

    const SID: &str = "sess_test_1";

    /// 构造捕获总线上 Timeline 事件的桥接器，返回桥接器与事件收集句柄。
    fn bridge_with_capture() -> (AcpTimelineBridge, Arc<Mutex<Vec<DomainEvent>>>) {
        let bus = Arc::new(EventBus::new());
        let captured: Arc<Mutex<Vec<DomainEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let inner = Arc::clone(&captured);
        bus.subscribe(move |event| inner.lock().unwrap().push(event.clone()));
        let emitter = Arc::new(TimelineEmitter::new(bus));
        (AcpTimelineBridge::new(emitter), captured)
    }

    /// 从收集的事件里反序列化出全部 timeline 节点（保持发射顺序）。
    fn nodes(captured: &Arc<Mutex<Vec<DomainEvent>>>) -> Vec<TimelineNode> {
        captured
            .lock()
            .unwrap()
            .iter()
            .map(|event| match event {
                DomainEvent::Timeline {
                    node_json,
                    session_id,
                } => {
                    assert_eq!(session_id, SID);
                    serde_json::from_str(node_json).expect("node_json must parse")
                }
                other => panic!("unexpected event: {other:?}"),
            })
            .collect()
    }

    fn note(update: SessionUpdate) -> SessionNotification {
        SessionNotification::new(SessionId::new(SID), update)
    }

    fn tool_call(id: &str, status: ToolCallStatus) -> ToolCall {
        ToolCall::new(ToolCallId::new(id), format!("title {id}"))
            .name("read_file")
            .status(status)
    }

    #[test]
    fn tool_call_running_to_done_upserts_same_id_and_seq() {
        let (mut bridge, captured) = bridge_with_capture();
        bridge.handle_notification(&note(SessionUpdate::ToolCall(tool_call(
            "tc1",
            ToolCallStatus::InProgress,
        ))));
        bridge.handle_notification(&note(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
            ToolCallId::new("tc1"),
            ToolCallUpdateFields::new().status(ToolCallStatus::Completed),
        ))));

        let nodes = nodes(&captured);
        assert_eq!(nodes.len(), 2, "running + done 两个发射事件");
        // 同一逻辑节点：id/seq/startedAt 不变，仅状态与 duration 变。
        assert_eq!(nodes[0].id, "acp:tool:tc1");
        assert_eq!(nodes[1].id, "acp:tool:tc1");
        assert_eq!(nodes[0].seq, nodes[1].seq, "upsert 复用 seq，排序不漂移");
        assert_eq!(nodes[0].started_at, nodes[1].started_at);
        assert_eq!(nodes[0].kind, TimelineNodeKind::Tool);
        assert_eq!(nodes[0].status, TimelineNodeStatus::Running);
        assert_eq!(nodes[1].status, TimelineNodeStatus::Done);
        assert!(nodes[1].duration_ms >= nodes[0].duration_ms);
        assert_eq!(nodes[0].source, "read_file");
    }

    #[test]
    fn distinct_tool_calls_get_distinct_global_seqs() {
        let (mut bridge, captured) = bridge_with_capture();
        bridge.handle_notification(&note(SessionUpdate::ToolCall(tool_call(
            "a",
            ToolCallStatus::Pending,
        ))));
        bridge.handle_notification(&note(SessionUpdate::ToolCall(tool_call(
            "b",
            ToolCallStatus::Pending,
        ))));
        let nodes = nodes(&captured);
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].seq, 0);
        assert_eq!(nodes[1].seq, 1, "全局 seq 单调，由 emitter 分配");
        assert_ne!(nodes[0].id, nodes[1].id);
    }

    #[test]
    fn failed_tool_status_maps_to_error() {
        let (mut bridge, captured) = bridge_with_capture();
        bridge.handle_notification(&note(SessionUpdate::ToolCall(tool_call(
            "f",
            ToolCallStatus::Failed,
        ))));
        let nodes = nodes(&captured);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].status, TimelineNodeStatus::Error);
        assert_eq!(nodes[0].kind, TimelineNodeKind::Tool);
    }

    #[test]
    fn tool_update_without_title_falls_back_to_placeholder() {
        let (mut bridge, captured) = bridge_with_capture();
        // 直接发一个只带 status、无 title/name 的 update（逻辑上等价于先到更新）。
        bridge.handle_notification(&note(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
            ToolCallId::new("orphan"),
            ToolCallUpdateFields::new().status(ToolCallStatus::InProgress),
        ))));
        let nodes = nodes(&captured);
        assert_eq!(nodes.len(), 1);
        assert!(
            !nodes[0].title.is_empty(),
            "空 title 会被前端丢弃，必须有占位"
        );
        assert!(nodes[0].title.contains("orphan"));
        assert_eq!(nodes[0].source, ACP_SOURCE_PREFIX, "缺 name 退回 acp 前缀");
    }

    #[test]
    fn plan_and_plan_update_items_upsert_by_plan_id() {
        let (mut bridge, captured) = bridge_with_capture();
        let entry = |content: &str, status: PlanEntryStatus| {
            PlanEntry::new(content, PlanEntryPriority::Medium, status)
        };
        // 首报整表 Plan（固定 default 键）。
        bridge.handle_notification(&note(SessionUpdate::Plan(Plan::new(vec![entry(
            "任务一",
            PlanEntryStatus::InProgress,
        )]))));
        // 带 planId 的结构化更新。
        bridge.handle_notification(&note(SessionUpdate::PlanUpdate(PlanUpdate::new(
            PlanUpdateContent::Items(PlanItems::new(
                PlanId::new("p1"),
                vec![
                    entry("任务一", PlanEntryStatus::Completed),
                    entry("任务二", PlanEntryStatus::Pending),
                ],
            )),
        ))));

        let nodes = nodes(&captured);
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].kind, TimelineNodeKind::Plan);
        assert_eq!(nodes[0].id, "acp:plan:default");
        assert_eq!(nodes[1].id, "acp:plan:p1");
        let detail = nodes[1].detail.as_deref().expect("plan 带摘要");
        assert!(detail.contains("[x] 任务一"), "完成态标记: {detail}");
        assert!(detail.contains("[ ] 任务二"), "待办态标记: {detail}");
        assert!(detail.starts_with("1. "), "带序号: {detail}");
    }

    #[test]
    fn plan_update_markdown_carries_raw_content() {
        let (mut bridge, captured) = bridge_with_capture();
        bridge.handle_notification(&note(SessionUpdate::PlanUpdate(PlanUpdate::new(
            PlanUpdateContent::Markdown(PlanMarkdown::new(PlanId::new("md"), "# 标题\n- a")),
        ))));
        let nodes = nodes(&captured);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].id, "acp:plan:md");
        assert_eq!(nodes[0].detail.as_deref(), Some("# 标题\n- a"));
    }

    #[test]
    fn plan_removed_is_downgraded_to_no_node() {
        let (mut bridge, captured) = bridge_with_capture();
        let emitted = bridge.handle_notification(&note(SessionUpdate::PlanRemoved(
            PlanRemoved::new(PlanId::new("gone")),
        )));
        assert!(!emitted, "PlanRemoved 安全降级，不产节点");
        assert!(nodes(&captured).is_empty());
    }

    #[test]
    fn agent_message_chunks_aggregate_by_message_id() {
        let (mut bridge, captured) = bridge_with_capture();
        let chunk = |text: &str, mid: Option<&str>| {
            let mut c = ContentChunk::new(ContentBlock::Text(TextContent::new(text)));
            if let Some(id) = mid {
                c = c.message_id(MessageId::new(id));
            }
            SessionUpdate::AgentMessageChunk(c)
        };
        // 同一 messageId 三个分片 → 聚合到同一 observation 节点。
        assert!(bridge.handle_notification(&note(chunk("Hello", Some("m1")))));
        assert!(bridge.handle_notification(&note(chunk(", ", Some("m1")))));
        assert!(bridge.handle_notification(&note(chunk("world", Some("m1")))));

        let nodes = nodes(&captured);
        assert_eq!(nodes.len(), 3, "每片一次发射事件（upsert），但同一逻辑节点");
        assert!(nodes.iter().all(|n| n.id == "acp:msg:m1"));
        assert!(nodes
            .iter()
            .all(|n| n.kind == TimelineNodeKind::Observation));
        assert_eq!(nodes[0].seq, nodes[2].seq, "聚合复用 seq");
        assert_eq!(nodes[2].detail.as_deref(), Some("Hello, world"), "分片累积");
        assert_eq!(nodes[2].status, TimelineNodeStatus::Running);
    }

    #[test]
    fn anonymous_message_chunks_become_distinct_nodes() {
        let (mut bridge, captured) = bridge_with_capture();
        let anon = |text: &str| {
            SessionUpdate::AgentMessageChunk(ContentChunk::new(ContentBlock::Text(
                TextContent::new(text),
            )))
        };
        bridge.handle_notification(&note(anon("a")));
        bridge.handle_notification(&note(anon("b")));
        let nodes = nodes(&captured);
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].id, "acp:msg:anon:0");
        assert_eq!(
            nodes[1].id, "acp:msg:anon:1",
            "无 messageId 分片各自独立，不丢内容"
        );
        assert_ne!(nodes[0].seq, nodes[1].seq);
    }

    #[test]
    fn non_text_and_empty_agent_chunks_emit_no_node() {
        let (mut bridge, captured) = bridge_with_capture();
        // 非文本（图片）块：handle_notification 返回 true（已消费）但不产节点。
        let image = ContentChunk::new(ContentBlock::Image(ImageContent::new(
            "BASE64",
            "image/png",
        )));
        assert!(bridge.handle_notification(&note(SessionUpdate::AgentMessageChunk(image))));
        // 空文本块同样不产节点。
        let empty = ContentChunk::new(ContentBlock::Text(TextContent::new("")));
        assert!(bridge.handle_notification(&note(SessionUpdate::AgentMessageChunk(empty))));
        assert!(nodes(&captured).is_empty(), "非文本/空文本零节点");
    }

    #[test]
    fn unrelated_updates_and_batch_count_are_downgraded() {
        let (mut bridge, captured) = bridge_with_capture();
        let batch = vec![
            note(SessionUpdate::UserMessageChunk(ContentChunk::new(
                ContentBlock::Text(TextContent::new("用户输入")),
            ))),
            note(SessionUpdate::ToolCall(tool_call(
                "t",
                ToolCallStatus::Pending,
            ))),
            note(SessionUpdate::Notice(Notice::new(
                NoticeSeverity::Info,
                "hello",
            ))),
            note(SessionUpdate::PlanRemoved(PlanRemoved::new(PlanId::new(
                "x",
            )))),
        ];
        let emitted = bridge.handle_batch(&batch);
        assert_eq!(emitted, 1, "只有 ToolCall 产节点，其余降级");
        let nodes = nodes(&captured);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].kind, TimelineNodeKind::Tool);
    }

    #[test]
    fn replay_reproduces_identical_node_identities() {
        // 重放契约：同一通知序列喂给两个独立桥接器，产出的节点 id/seq/kind 完全一致，
        // 仅时间相关字段（startedAt/durationMs）允许不同——持久化重放不依赖运行时时钟。
        let sequence = vec![
            note(SessionUpdate::ToolCall(tool_call(
                "r1",
                ToolCallStatus::InProgress,
            ))),
            note(SessionUpdate::AgentMessageChunk(
                ContentChunk::new(ContentBlock::Text(TextContent::new("ok")))
                    .message_id(MessageId::new("rm")),
            )),
        ];
        let (mut b1, c1) = bridge_with_capture();
        let (mut b2, c2) = bridge_with_capture();
        b1.handle_batch(&sequence);
        b2.handle_batch(&sequence);

        let n1 = nodes(&c1);
        let n2 = nodes(&c2);
        assert_eq!(n1.len(), n2.len());
        for (a, b) in n1.iter().zip(n2.iter()) {
            assert_eq!(a.id, b.id);
            assert_eq!(a.seq, b.seq);
            assert_eq!(a.kind, b.kind);
            assert_eq!(a.status, b.status);
            assert_eq!(a.source, b.source);
        }
    }

    #[test]
    fn truncate_detail_respects_char_boundary() {
        let ascii = "a".repeat(MAX_DETAIL_CHARS + 50);
        assert_eq!(
            truncate_detail(&ascii).chars().count(),
            MAX_DETAIL_CHARS + 1
        );
        assert!(truncate_detail(&ascii).ends_with('…'));
        // 多字节中文按字符截断不 panic、不切坏 UTF-8。
        let cjk = "中".repeat(MAX_DETAIL_CHARS + 10);
        let out = truncate_detail(&cjk);
        assert_eq!(out.chars().count(), MAX_DETAIL_CHARS + 1);
        assert!(out.is_char_boundary(out.len() - "…".len()));
        // 短串原样返回。
        assert_eq!(truncate_detail("短"), "短");
    }

    #[test]
    fn status_mapping_exhaustive_known_variants() {
        assert_eq!(
            map_tool_status(ToolCallStatus::Pending),
            TimelineNodeStatus::Running
        );
        assert_eq!(
            map_tool_status(ToolCallStatus::InProgress),
            TimelineNodeStatus::Running
        );
        assert_eq!(
            map_tool_status(ToolCallStatus::Completed),
            TimelineNodeStatus::Done
        );
        assert_eq!(
            map_tool_status(ToolCallStatus::Failed),
            TimelineNodeStatus::Error
        );
    }
}
