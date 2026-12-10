// SPDX-License-Identifier: MIT

//! timeline 步骤节点强类型与真实发射（M1S8 / F2）。
//!
//! M0（E4S6）只在前端用 mock 固定了节点形状，`timeline-event` 频道在 core 侧是占位。
//! 本模块把四类过程节点（规划/工具/观察/产物）× 三态（运行中/完成/失败）定型为 Rust
//! 强类型，序列化形态与前端 `src/features/timeline/types.ts` 的 `TimelineNode` 逐字段对齐
//! （camelCase），经既有 [`DomainEvent::Timeline`] 频道发射，前端解析/渲染路径零改动。
//!
//! 设计约束：
//! - core 不依赖 tauri / serde_json 之外的传输设施；只产出已序列化的 `node_json` 字符串，
//!   桥接层（`ipc::commands::emit_domain_event`）原样透传，不二次反序列化。
//! - seq 由 [`TimelineEmitter`] 内原子计数单调分配，前端按 seq/startedAt/id 全序排序。
//! - 时间用 Unix epoch 毫秒（u64，远低于 JS 安全整数上限），前端按 number 接收。

mod store;

pub use store::TimelineStore;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::core::eventbus::{DomainEvent, EventBus};

/// 步骤节点类别，对应产品信息架构里的四种过程节点。
///
/// 线值 snake_case，与前端 `TimelineNodeKind`（'plan' | 'tool' | 'observation' | 'artifact'）对齐。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineNodeKind {
    /// 规划/拆解步骤。
    Plan,
    /// 工具调用（M1S8 的真实发射点）。
    Tool,
    /// 对工具返回/外部状态的观察。
    Observation,
    /// 任务产物（文件、diff、摘要等）。
    Artifact,
}

/// 节点生命周期状态。线值对齐前端 `TimelineNodeStatus`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineNodeStatus {
    /// 运行中（同 id 的后续事件会 upsert 覆盖）。
    Running,
    /// 正常完成。
    Done,
    /// 失败终态。
    Error,
}

/// 一个 timeline 步骤节点。
///
/// `#[serde(rename_all = "camelCase")]` 让线值逐字段对齐前端契约：
/// `sessionId` / `startedAt` / `durationMs`，枚举仍各自 snake_case。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineNode {
    /// 节点唯一 id；同一 id 的 running→done/error 事件在前端按 upsert 合并。
    pub id: String,
    /// 归属会话，与事件外层 sessionId 双重核对，避免串会话。
    pub session_id: String,
    pub kind: TimelineNodeKind,
    pub status: TimelineNodeStatus,
    /// 一句话人类可读标题。
    pub title: String,
    /// 单调序号，由发射器分配；节点按 seq 升序排列。
    pub seq: u32,
    /// 开始时间（Unix epoch 毫秒）。
    pub started_at: u64,
    /// 已耗时毫秒；running 节点给 0，终态给最终耗时。
    pub duration_ms: u64,
    /// 来源标识（工具名/规划器名等），缺失由前端归一 'unknown'。
    pub source: String,
    /// 可选结构化明细，折叠区展示；None 不序列化该键。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl TimelineNode {
    /// 构造一个节点（seq 通常由 [`TimelineEmitter`] 分配，测试可显式传入）。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<String>,
        session_id: impl Into<String>,
        kind: TimelineNodeKind,
        status: TimelineNodeStatus,
        title: impl Into<String>,
        seq: u32,
        started_at: u64,
        duration_ms: u64,
        source: impl Into<String>,
        detail: Option<String>,
    ) -> Self {
        Self {
            id: id.into(),
            session_id: session_id.into(),
            kind,
            status,
            title: title.into(),
            seq,
            started_at,
            duration_ms,
            source: source.into(),
            detail,
        }
    }

    /// 序列化为前端 `nodeJson` 承载的字符串。失败是编程错误（本类型只含基础 JSON 类型）。
    pub fn to_node_json(&self) -> String {
        serde_json::to_string(self).expect("TimelineNode is always serializable")
    }
}

/// 当前 Unix epoch 毫秒；时钟集中点，便于调用方在一次工具调用前后取耗时。
pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// timeline 发射器：持有事件总线与单调 seq 计数，把节点经 `timeline:event` 频道发出。
///
/// 廉价 Clone（内部 Arc），可作为 managed state 或挂在 McpHub 这类长生命周期对象上。
/// 可选挂接 [`TimelineStore`]（M1S9）：每个节点在 `emit` 收口处同步落库，使实时事件与
/// 持久化重放走同一份序列化形态；落库失败只记日志、不阻断工具调用（与审计写失败同策略）。
#[derive(Clone)]
pub struct TimelineEmitter {
    bus: Arc<EventBus>,
    next_seq: Arc<AtomicU32>,
    store: Option<Arc<TimelineStore>>,
}

impl std::fmt::Debug for TimelineEmitter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimelineEmitter")
            .field("next_seq", &self.next_seq.load(Ordering::Relaxed))
            .field("persistent", &self.store.is_some())
            .finish()
    }
}

impl TimelineEmitter {
    /// 仅事件总线、不落库（测试与无持久化装配用，保持 M1S8 签名零回归）。
    pub fn new(bus: Arc<EventBus>) -> Self {
        Self {
            bus,
            next_seq: Arc::new(AtomicU32::new(0)),
            store: None,
        }
    }

    /// 挂接持久化仓储：之后每个发射的节点都会 upsert 进 `timeline_nodes` 表。
    #[must_use]
    pub fn with_store(mut self, store: Arc<TimelineStore>) -> Self {
        self.store = Some(store);
        self
    }

    /// 分配下一个单调 seq（从 0 开始，对齐前端 mock 的序号习惯）。
    fn next_seq(&self) -> u32 {
        self.next_seq.fetch_add(1, Ordering::Relaxed)
    }

    /// 发射任意已构造节点（调用方自行决定 seq 时用，主要供测试）。
    ///
    /// 这是所有发射（emit_tool/start_tool/finish_tool）的唯一收口：先持久化（若挂了
    /// TimelineStore），再发实时事件；落库失败只记日志、不阻断调用方的工具流程。
    pub fn emit(&self, node: TimelineNode) {
        if let Some(store) = &self.store {
            if let Err(err) = store.upsert_node(&node) {
                tracing::warn!(error = %err, node_id = %node.id, "timeline node persistence failed");
            }
        }
        self.bus.publish(&DomainEvent::Timeline {
            session_id: node.session_id.clone(),
            node_json: node.to_node_json(),
        });
    }

    /// 构造并发射任意类别节点，由发射器分配全局单调 seq，返回发出的节点。
    ///
    /// 供 ACP 桥接器（M2S5）这类需要 plan/observation/artifact 全类别、又要共享同一 seq
    /// 空间的生产者使用；`emit_tool` 是它在 Tool 类别上的历史特化。返回值让调用方缓存
    /// seq/startedAt 以便同 id 终态 upsert。
    #[allow(clippy::too_many_arguments)]
    pub fn emit_node(
        &self,
        id: impl Into<String>,
        session_id: impl Into<String>,
        kind: TimelineNodeKind,
        status: TimelineNodeStatus,
        title: impl Into<String>,
        started_at: u64,
        duration_ms: u64,
        source: impl Into<String>,
        detail: Option<String>,
    ) -> TimelineNode {
        let node = TimelineNode::new(
            id,
            session_id,
            kind,
            status,
            title,
            self.next_seq(),
            started_at,
            duration_ms,
            source,
            detail,
        );
        self.emit(node.clone());
        node
    }

    /// 构造并发射一个工具调用节点，返回发出的节点（便于调用方在终态复用时拿 seq/时间）。
    #[allow(clippy::too_many_arguments)]
    pub fn emit_tool(
        &self,
        id: impl Into<String>,
        session_id: impl Into<String>,
        status: TimelineNodeStatus,
        title: impl Into<String>,
        started_at: u64,
        duration_ms: u64,
        source: impl Into<String>,
        detail: Option<String>,
    ) -> TimelineNode {
        let node = TimelineNode::new(
            id,
            session_id,
            TimelineNodeKind::Tool,
            status,
            title,
            self.next_seq(),
            started_at,
            duration_ms,
            source,
            detail,
        );
        self.emit(node.clone());
        node
    }

    /// 发射一个 running 工具节点并返回它；终态用 [`TimelineEmitter::finish_tool`] 复用同一
    /// id/seq，保证前端按 id upsert 后排序位置不变（若终态再分配 seq 会错位）。
    pub fn start_tool(
        &self,
        id: impl Into<String>,
        session_id: impl Into<String>,
        title: impl Into<String>,
        started_at: u64,
        source: impl Into<String>,
        detail: Option<String>,
    ) -> TimelineNode {
        let node = TimelineNode::new(
            id,
            session_id,
            TimelineNodeKind::Tool,
            TimelineNodeStatus::Running,
            title,
            self.next_seq(),
            started_at,
            0,
            source,
            detail,
        );
        self.emit(node.clone());
        node
    }

    /// 以终态（done/error）补发同一节点：沿用 id/seq/startedAt，仅更新状态/耗时/明细。
    pub fn finish_tool(
        &self,
        mut node: TimelineNode,
        status: TimelineNodeStatus,
        duration_ms: u64,
        detail: Option<String>,
    ) {
        node.status = status;
        node.duration_ms = duration_ms;
        node.detail = detail;
        self.emit(node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn enum_wire_values_are_snake_case() {
        assert_eq!(
            serde_json::to_string(&TimelineNodeKind::Plan).unwrap(),
            "\"plan\""
        );
        assert_eq!(
            serde_json::to_string(&TimelineNodeKind::Tool).unwrap(),
            "\"tool\""
        );
        assert_eq!(
            serde_json::to_string(&TimelineNodeKind::Observation).unwrap(),
            "\"observation\""
        );
        assert_eq!(
            serde_json::to_string(&TimelineNodeKind::Artifact).unwrap(),
            "\"artifact\""
        );
        assert_eq!(
            serde_json::to_string(&TimelineNodeStatus::Running).unwrap(),
            "\"running\""
        );
        assert_eq!(
            serde_json::to_string(&TimelineNodeStatus::Done).unwrap(),
            "\"done\""
        );
        assert_eq!(
            serde_json::to_string(&TimelineNodeStatus::Error).unwrap(),
            "\"error\""
        );
    }

    #[test]
    fn node_serializes_camel_case_and_omits_absent_detail() {
        let node = TimelineNode::new(
            "n1",
            "s1",
            TimelineNodeKind::Tool,
            TimelineNodeStatus::Running,
            "调用 filesystem",
            0,
            1_700_000_000_000,
            0,
            "filesystem",
            None,
        );
        let json = node.to_node_json();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        // camelCase 字段对齐前端 TimelineNode 契约。
        assert_eq!(value["sessionId"], "s1");
        assert_eq!(value["startedAt"], 1_700_000_000_000u64);
        assert_eq!(value["durationMs"], 0);
        assert_eq!(value["kind"], "tool");
        assert_eq!(value["status"], "running");
        // detail 为 None 时键不存在（skip_serializing_if）。
        assert!(value.get("detail").is_none());

        let with_detail = TimelineNode::new(
            "n2",
            "s1",
            TimelineNodeKind::Observation,
            TimelineNodeStatus::Done,
            "观察",
            1,
            1,
            120,
            "unknown",
            Some("明细".to_string()),
        );
        let detail_json: serde_json::Value =
            serde_json::from_str(&with_detail.to_node_json()).unwrap();
        assert_eq!(detail_json["detail"], "明细");
    }

    #[test]
    fn emitter_assigns_monotonic_seq_and_publishes_timeline_event() {
        let bus = Arc::new(EventBus::new());
        let captured: Arc<Mutex<Vec<DomainEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let captured_inner = Arc::clone(&captured);
        bus.subscribe(move |event| captured_inner.lock().unwrap().push(event.clone()));

        let emitter = TimelineEmitter::new(Arc::clone(&bus));
        emitter.emit_tool(
            "t1",
            "s1",
            TimelineNodeStatus::Running,
            "工具 A",
            100,
            0,
            "fs",
            None,
        );
        emitter.emit_tool(
            "t2",
            "s1",
            TimelineNodeStatus::Done,
            "工具 B",
            100,
            50,
            "net",
            Some("ok".to_string()),
        );

        let events = captured.lock().unwrap();
        assert_eq!(events.len(), 2);
        let nodes: Vec<TimelineNode> = events
            .iter()
            .map(|event| match event {
                DomainEvent::Timeline {
                    session_id,
                    node_json,
                } => {
                    assert_eq!(session_id, "s1");
                    serde_json::from_str(node_json).unwrap()
                }
                other => panic!("unexpected event: {other:?}"),
            })
            .collect();
        assert_eq!(nodes[0].seq, 0);
        assert_eq!(nodes[1].seq, 1);
        assert_eq!(nodes[0].status, TimelineNodeStatus::Running);
        assert_eq!(nodes[1].status, TimelineNodeStatus::Done);
    }

    #[test]
    fn now_epoch_ms_is_non_negative_and_moves_forward() {
        let first = now_epoch_ms();
        let second = now_epoch_ms();
        assert!(second >= first);
    }
}
