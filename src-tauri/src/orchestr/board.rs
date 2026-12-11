// SPDX-License-Identifier: MIT

//! 多 agent 看板聚合状态机（M2S9）。
//!
//! 职责：把一个 fan-out 计划里各 run 的生命周期事件（[`BoardLifecycleEvent`]）归约
//! （reduce）成一份可直接渲染的看板快照 [`BoardSnapshot`]，并在每次状态转移后产出
//! 带单调序号的投影，供前端做「快照 + 增量」对账与断连重放。
//!
//! 设计约束：
//! - **纯逻辑、tauri 无关、同步**：状态机只用 `std::sync`，普通 `cargo test` 即可离线
//!   覆盖转移/计数/重放，不依赖 tokio、ACP 子进程或真实前端。传输层在 `ipc` 模块。
//! - **事件溯源**：真相是有序事件流，[`BoardAggregator`] 是这些事件的折叠结果。
//!   重放同一批事件必然得到同一快照（[`BoardAggregator::replay`]），前端断连后凭
//!   `seq` 缺口或直接拉取最新快照即可对账，无需持久化中间状态。
//! - **不反向依赖 core 事件总线**：本模块属于顶层 `orchestr`，可以依赖 `core`，但
//!   [`DomainEvent`] 的桥接集中在 [`BoardRegistry`] 与 `ipc` 层；状态机本身不认识总线，
//!   保持可独立单测。
//! - **待审批是正交标记**：[`RunStatus`] 五态来自编排器（M2S7），「等待人工审批」不是
//!   第六态而是 [`BoardRun::waiting_approval`] 布尔——一个 running 的 run 可同时处于
//!   待审批，审批落定后清标记、状态不变，避免把审批流程塞进执行状态机。
//!
//! 失败隔离在此体现为：单个 run 落 `failed` 只影响该 run 的投影与 `failed` 计数，
//! 其它 run 照常聚合，整板快照始终可产出（部分失败也是有效看板状态）。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::core::eventbus::{DomainEvent, EventBus};

use super::types::RunStatus;

/// 看板聚合稳定错误码前缀 `board.*`，与 `orchestr.*` / `acp.*` 平级。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BoardError {
    /// 对一个尚未纳入计划（无 [`BoardLifecycleEvent::RunPlanned`] 前置）的 run 发事件。
    #[error("board event references unknown run {run_id} on board {board_id}")]
    UnknownRun { board_id: String, run_id: String },
    /// 状态转移不合法，典型是对已到终态的 run 再发生命周期事件（终态不可变）。
    #[error("illegal board transition for run {run_id}: {from:?} -> {to:?}")]
    InvalidTransition {
        run_id: String,
        from: RunStatus,
        to: RunStatus,
    },
    /// 同一 run_id 在同一板上被重复 `RunPlanned`（聚合键必须唯一）。
    #[error("run {run_id} already planned on board {board_id}")]
    DuplicateRun { board_id: String, run_id: String },
    /// 快照序列化失败（理论上不可达：投影只含基础类型；保留为 fail-closed 通道）。
    #[error("board snapshot serialization failed: {0}")]
    SnapshotSerialize(String),
}

impl BoardError {
    /// 稳定错误码，供前端按码分支，不依赖 Display 文本。
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            BoardError::UnknownRun { .. } => "board.unknown_run",
            BoardError::InvalidTransition { .. } => "board.invalid_transition",
            BoardError::DuplicateRun { .. } => "board.duplicate_run",
            BoardError::SnapshotSerialize(_) => "board.snapshot_serialize",
        }
    }
}

/// 看板统一 Result 别名。
pub type BoardResult<T> = Result<T, BoardError>;

/// 一个 run 在看板上的生命周期事件（事件溯源的输入词汇表）。
///
/// `snake_case` 序列化，前端可把同一形状的事件持久化后离线重放。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BoardLifecycleEvent {
    /// 纳入计划：run 进入 `queued`，必须是该 run 的首个事件。
    RunPlanned { run_id: String, agent_id: String },
    /// 取得并发许可、开始执行：`queued -> running`。
    RunStarted { run_id: String },
    /// 执行中请求人工审批：置 `waiting_approval=true`（不改执行状态）。
    ApprovalRequested { run_id: String },
    /// 人工裁决落定：清 `waiting_approval=false`（不改执行状态）。
    ApprovalResolved { run_id: String },
    /// 到达终态（succeeded/failed/cancelled 之一），终态后拒绝任何进一步转移。
    RunTerminal { run_id: String, status: RunStatus },
}

/// 单个 run 的看板投影（执行状态 + 正交审批标记 + 时间戳）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardRun {
    pub run_id: String,
    pub agent_id: String,
    pub status: RunStatus,
    /// 是否正等待人工审批（与 status 正交，可与 running 同时成立）。
    pub waiting_approval: bool,
    /// 首次纳入计划的时间（毫秒 epoch，由聚合器时钟生成）。
    pub created_at: f64,
    /// 最近一次事件归约后的时间（毫秒 epoch）。
    pub updated_at: f64,
}

/// 看板五态计数（待审批独立计数，因它与执行状态正交）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardCounts {
    pub queued: usize,
    pub running: usize,
    pub waiting_approval: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub cancelled: usize,
}

/// 一份完整看板快照：事件流折叠后的不可变投影，前端可整包替换本地状态。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardSnapshot {
    pub board_id: String,
    /// 单调递增投影序号：每成功归约一个事件 +1，从 0（空板）起；前端据此检测缺口/乱序。
    pub seq: u32,
    pub runs: Vec<BoardRun>,
    pub counts: BoardCounts,
    /// 板上 run 总数（= runs.len()，显式给出便于前端不重复计算）。
    pub total: usize,
    /// 是否所有 run 都已到互斥终态（空板为 false，避免把「未开始」误判为完成）。
    pub all_terminal: bool,
}

/// 可注入时钟：返回毫秒 epoch。生产用系统时钟，测试用固定/步进时钟保证确定性。
pub trait BoardClock: Send + Sync {
    fn now_ms(&self) -> f64;
}

/// 系统时钟（默认）。
struct SystemClock;

impl BoardClock for SystemClock {
    fn now_ms(&self) -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as f64)
            .unwrap_or(0.0)
    }
}

/// 单个看板的事件溯源聚合器：有序事件 -> 单调序号快照。
///
/// 非 `Clone`（内部可变状态），跨线程共享经 [`BoardRegistry`] 的 `Arc<Mutex<..>>`。
pub struct BoardAggregator {
    board_id: String,
    /// 按首次纳入顺序保存，保证快照 run 顺序稳定（不依赖 BTreeMap 迭代语义）。
    order: Vec<String>,
    runs: BTreeMap<String, BoardRun>,
    seq: u32,
    clock: Box<dyn BoardClock>,
}

impl std::fmt::Debug for BoardAggregator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoardAggregator")
            .field("board_id", &self.board_id)
            .field("seq", &self.seq)
            .field("run_count", &self.runs.len())
            .finish()
    }
}

impl BoardAggregator {
    /// 用系统时钟新建空聚合器。
    #[must_use]
    pub fn new(board_id: impl Into<String>) -> Self {
        Self::with_clock(board_id, Box::new(SystemClock))
    }

    /// 注入时钟构造（测试确定性时间戳）。
    #[must_use]
    pub fn with_clock(board_id: impl Into<String>, clock: Box<dyn BoardClock>) -> Self {
        Self {
            board_id: board_id.into(),
            order: Vec::new(),
            runs: BTreeMap::new(),
            seq: 0,
            clock,
        }
    }

    /// 当前投影序号。
    #[must_use]
    pub fn seq(&self) -> u32 {
        self.seq
    }

    /// 归约单个生命周期事件，校验转移合法性后推进状态并把 `seq += 1`。
    pub fn apply(&mut self, event: &BoardLifecycleEvent) -> BoardResult<()> {
        let now = self.clock.now_ms();
        match event {
            BoardLifecycleEvent::RunPlanned { run_id, agent_id } => {
                if self.runs.contains_key(run_id) {
                    return Err(BoardError::DuplicateRun {
                        board_id: self.board_id.clone(),
                        run_id: run_id.clone(),
                    });
                }
                self.order.push(run_id.clone());
                self.runs.insert(
                    run_id.clone(),
                    BoardRun {
                        run_id: run_id.clone(),
                        agent_id: agent_id.clone(),
                        status: RunStatus::Queued,
                        waiting_approval: false,
                        created_at: now,
                        updated_at: now,
                    },
                );
            }
            BoardLifecycleEvent::RunStarted { run_id } => {
                let run = self.require_run(run_id)?;
                Self::require_status(run_id, run.status, RunStatus::Queued, RunStatus::Running)?;
                run.status = RunStatus::Running;
                run.updated_at = now;
            }
            BoardLifecycleEvent::ApprovalRequested { run_id } => {
                let run = self.require_run(run_id)?;
                run.waiting_approval = true;
                run.updated_at = now;
            }
            BoardLifecycleEvent::ApprovalResolved { run_id } => {
                let run = self.require_run(run_id)?;
                run.waiting_approval = false;
                run.updated_at = now;
            }
            BoardLifecycleEvent::RunTerminal { run_id, status } => {
                if !status.is_terminal() {
                    // 编程错误：终态事件却带中间态，按非法转移拒绝，不污染状态机。
                    let current = self
                        .runs
                        .get(run_id)
                        .map_or(RunStatus::Queued, |r| r.status);
                    return Err(BoardError::InvalidTransition {
                        run_id: run_id.clone(),
                        from: current,
                        to: *status,
                    });
                }
                let run = self.require_run(run_id)?;
                if run.status.is_terminal() {
                    return Err(BoardError::InvalidTransition {
                        run_id: run_id.clone(),
                        from: run.status,
                        to: *status,
                    });
                }
                run.status = *status;
                run.updated_at = now;
            }
        }
        self.seq = self.seq.saturating_add(1);
        Ok(())
    }

    /// 有序重放一批事件（新建聚合器的等价路径）：任一事件非法即整体失败、不留半态。
    pub fn replay(
        board_id: impl Into<String>,
        events: &[BoardLifecycleEvent],
    ) -> BoardResult<BoardSnapshot> {
        let mut aggregator = Self::new(board_id);
        for event in events {
            aggregator.apply(event)?;
        }
        Ok(aggregator.snapshot())
    }

    /// 产出当前完整快照（重新遍历计算计数，单一真相、不缓存冗余）。
    #[must_use]
    pub fn snapshot(&self) -> BoardSnapshot {
        let mut counts = BoardCounts::default();
        let mut all_terminal = !self.runs.is_empty();
        let runs = self
            .order
            .iter()
            .filter_map(|id| self.runs.get(id))
            .map(|run| {
                match run.status {
                    RunStatus::Queued => counts.queued += 1,
                    RunStatus::Running => counts.running += 1,
                    RunStatus::Succeeded => counts.succeeded += 1,
                    RunStatus::Failed => counts.failed += 1,
                    RunStatus::Cancelled => counts.cancelled += 1,
                }
                if run.waiting_approval {
                    counts.waiting_approval += 1;
                }
                if !run.status.is_terminal() {
                    all_terminal = false;
                }
                run.clone()
            })
            .collect();
        BoardSnapshot {
            board_id: self.board_id.clone(),
            seq: self.seq,
            runs,
            total: self.runs.len(),
            counts,
            all_terminal,
        }
    }

    /// 取可变 run，未知 id fail-closed。
    fn require_run(&mut self, run_id: &str) -> BoardResult<&mut BoardRun> {
        let board_id = self.board_id.clone();
        self.runs.get_mut(run_id).ok_or(BoardError::UnknownRun {
            board_id,
            run_id: run_id.to_string(),
        })
    }

    /// 校验执行状态转移（仅 RunStarted 是严格的 queued->running）。
    fn require_status(
        run_id: &str,
        from: RunStatus,
        expected: RunStatus,
        to: RunStatus,
    ) -> BoardResult<()> {
        if from == expected {
            Ok(())
        } else {
            Err(BoardError::InvalidTransition {
                run_id: run_id.to_string(),
                from,
                to,
            })
        }
    }
}

/// 多看板注册表：托管每个 board 的聚合器，并在每次归约后经共享 [`EventBus`] 发
/// `board:status` 领域事件。作为 Tauri managed state 共享（`Send + Sync`）。
///
/// 桥接纪律：core 总线不认识 orchestr 类型，故发布的 [`DomainEvent::BoardStatus`] 只携带
/// 已序列化的快照 JSON 字符串（与 timeline/audit 同构），强类型 DTO 转换集中在 ipc 层。
#[derive(Clone)]
pub struct BoardRegistry {
    inner: Arc<Mutex<BTreeMap<String, BoardAggregator>>>,
    bus: Arc<EventBus>,
}

impl std::fmt::Debug for BoardRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let board_count = self
            .inner
            .lock()
            .map(|boards| boards.len())
            .unwrap_or_default();
        f.debug_struct("BoardRegistry")
            .field("board_count", &board_count)
            .finish()
    }
}

impl BoardRegistry {
    /// 绑定进程内事件总线构造。
    #[must_use]
    pub fn new(bus: Arc<EventBus>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(BTreeMap::new())),
            bus,
        }
    }

    /// 取某板当前快照；板不存在返回 `None`（前端据此区分「未开始」与「空板」）。
    #[must_use]
    pub fn snapshot(&self, board_id: &str) -> Option<BoardSnapshot> {
        self.inner
            .lock()
            .expect("board registry mutex poisoned")
            .get(board_id)
            .map(BoardAggregator::snapshot)
    }

    /// 列出当前所有板 id（按字典序），供诊断与「全局看板」入口枚举。
    #[must_use]
    pub fn list_board_ids(&self) -> Vec<String> {
        self.inner
            .lock()
            .expect("board registry mutex poisoned")
            .keys()
            .cloned()
            .collect()
    }

    /// 懒创建（首次事件）或取已有聚合器。
    fn get_or_create<'a>(
        boards: &'a mut BTreeMap<String, BoardAggregator>,
        board_id: &str,
    ) -> &'a mut BoardAggregator {
        if !boards.contains_key(board_id) {
            boards.insert(board_id.to_string(), BoardAggregator::new(board_id));
        }
        boards
            .get_mut(board_id)
            .expect("board just ensured present")
    }

    /// 归约事件并把最新快照以 `board:status` 发布到总线。
    ///
    /// 顺序：先 apply 推进状态机，再序列化新快照，最后 publish。序列化失败 fail-closed
    /// （投影只含基础类型，实践中不可达）；总线 `publish` 同步扇出且不返回错误，无监听者
    /// 时由桥接层降级为日志，不影响状态机本身。
    pub fn apply_and_publish(
        &self,
        board_id: &str,
        event: &BoardLifecycleEvent,
    ) -> BoardResult<BoardSnapshot> {
        let snapshot = {
            let mut boards = self.inner.lock().expect("board registry mutex poisoned");
            let aggregator = Self::get_or_create(&mut boards, board_id);
            aggregator.apply(event)?;
            aggregator.snapshot()
        };
        let snapshot_json = serde_json::to_string(&snapshot)
            .map_err(|err| BoardError::SnapshotSerialize(err.to_string()))?;
        self.bus.publish(&DomainEvent::BoardStatus {
            board_id: board_id.to_string(),
            snapshot_json,
        });
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// 步进时钟：每次取值 +1 毫秒，验证 created/updated 单调且可精确断言。
    struct StepClock(AtomicU64);

    impl StepClock {
        fn new() -> Self {
            Self(AtomicU64::new(1_000))
        }
    }

    impl BoardClock for StepClock {
        fn now_ms(&self) -> f64 {
            self.0.fetch_add(1, Ordering::SeqCst) as f64
        }
    }

    fn planned(run_id: &str, agent_id: &str) -> BoardLifecycleEvent {
        BoardLifecycleEvent::RunPlanned {
            run_id: run_id.into(),
            agent_id: agent_id.into(),
        }
    }

    #[test]
    fn planned_run_starts_queued_and_snapshot_counts_reflect_state() {
        let mut agg = BoardAggregator::with_clock("b1", Box::new(StepClock::new()));
        agg.apply(&planned("r1", "goose")).unwrap();
        agg.apply(&planned("r2", "codex")).unwrap();
        let snap = agg.snapshot();
        assert_eq!(snap.seq, 2);
        assert_eq!(snap.total, 2);
        assert_eq!(snap.counts.queued, 2);
        assert!(!snap.all_terminal);
        // 顺序按纳入计划，而非 BTree 字典序。
        assert_eq!(snap.runs[0].run_id, "r1");
        assert_eq!(snap.runs[1].run_id, "r2");
        // created/updated 由时钟生成且首事件二者相等。
        assert_eq!(snap.runs[0].created_at, 1000.0);
        assert_eq!(snap.runs[0].updated_at, 1000.0);
    }

    #[test]
    fn full_lifecycle_aggregates_counts_and_terminal_flag() {
        let mut agg = BoardAggregator::new("board");
        agg.apply(&planned("ok", "a")).unwrap();
        agg.apply(&planned("bad", "b")).unwrap();
        agg.apply(&planned("canceled", "c")).unwrap();
        agg.apply(&BoardLifecycleEvent::RunStarted {
            run_id: "ok".into(),
        })
        .unwrap();
        agg.apply(&BoardLifecycleEvent::RunStarted {
            run_id: "bad".into(),
        })
        .unwrap();
        // 待审批与 running 正交。
        agg.apply(&BoardLifecycleEvent::ApprovalRequested {
            run_id: "ok".into(),
        })
        .unwrap();
        let mid = agg.snapshot();
        assert_eq!(mid.counts.running, 2);
        assert_eq!(mid.counts.queued, 1);
        assert_eq!(mid.counts.waiting_approval, 1);
        assert!(mid
            .runs
            .iter()
            .find(|r| r.run_id == "ok")
            .is_some_and(|r| r.waiting_approval && r.status == RunStatus::Running));

        agg.apply(&BoardLifecycleEvent::ApprovalResolved {
            run_id: "ok".into(),
        })
        .unwrap();
        agg.apply(&BoardLifecycleEvent::RunTerminal {
            run_id: "ok".into(),
            status: RunStatus::Succeeded,
        })
        .unwrap();
        agg.apply(&BoardLifecycleEvent::RunTerminal {
            run_id: "bad".into(),
            status: RunStatus::Failed,
        })
        .unwrap();
        agg.apply(&BoardLifecycleEvent::RunTerminal {
            run_id: "canceled".into(),
            status: RunStatus::Cancelled,
        })
        .unwrap();

        let snap = agg.snapshot();
        // 10 次成功 apply（3 planned + 2 started + 2 审批 + 3 terminal），每次成功投影 seq+1。
        assert_eq!(snap.seq, 10);
        assert_eq!(snap.counts.succeeded, 1);
        assert_eq!(snap.counts.failed, 1);
        assert_eq!(snap.counts.cancelled, 1);
        assert_eq!(snap.counts.waiting_approval, 0);
        assert!(snap.all_terminal);
        // 审批落定不改执行状态。
        assert!(snap
            .runs
            .iter()
            .find(|r| r.run_id == "ok")
            .is_some_and(|r| !r.waiting_approval && r.status == RunStatus::Succeeded));
    }

    #[test]
    fn partial_failure_still_produces_valid_board_snapshot() {
        let mut agg = BoardAggregator::new("b");
        agg.apply(&planned("r1", "a")).unwrap();
        agg.apply(&planned("r2", "a")).unwrap();
        agg.apply(&BoardLifecycleEvent::RunTerminal {
            run_id: "r1".into(),
            status: RunStatus::Failed,
        })
        .unwrap();
        let snap = agg.snapshot();
        // r1 失败、r2 仍 queued：整板不是 all_terminal，但快照有效、失败隔离可见。
        assert_eq!(snap.counts.failed, 1);
        assert_eq!(snap.counts.queued, 1);
        assert!(!snap.all_terminal);
    }

    #[test]
    fn unknown_run_and_illegal_transitions_are_rejected() {
        let mut agg = BoardAggregator::new("b");
        // 未 planned 直接 started。
        let err = agg
            .apply(&BoardLifecycleEvent::RunStarted {
                run_id: "ghost".into(),
            })
            .unwrap_err();
        assert_eq!(err.code(), "board.unknown_run");

        agg.apply(&planned("r1", "a")).unwrap();
        // queued -> 直接 terminal 之外的 started 前提：重复 planned。
        let dup = agg.apply(&planned("r1", "a")).unwrap_err();
        assert_eq!(dup.code(), "board.duplicate_run");

        // 未 started 就发 running 转移（queued 只能经 RunStarted 转 running）。
        agg.apply(&BoardLifecycleEvent::RunTerminal {
            run_id: "r1".into(),
            status: RunStatus::Succeeded,
        })
        .unwrap();
        // 终态后再转移被拒。
        let after_terminal = agg
            .apply(&BoardLifecycleEvent::RunStarted {
                run_id: "r1".into(),
            })
            .unwrap_err();
        assert_eq!(after_terminal.code(), "board.invalid_transition");
        let second_terminal = agg
            .apply(&BoardLifecycleEvent::RunTerminal {
                run_id: "r1".into(),
                status: RunStatus::Failed,
            })
            .unwrap_err();
        assert_eq!(second_terminal.code(), "board.invalid_transition");
        // 被拒事件不推进 seq（只有成功归约才 +1：planned + terminal = 2）。
        assert_eq!(agg.seq(), 2);
    }

    #[test]
    fn terminal_event_with_non_terminal_status_is_rejected() {
        let mut agg = BoardAggregator::new("b");
        agg.apply(&planned("r1", "a")).unwrap();
        let err = agg
            .apply(&BoardLifecycleEvent::RunTerminal {
                run_id: "r1".into(),
                status: RunStatus::Running,
            })
            .unwrap_err();
        assert_eq!(err.code(), "board.invalid_transition");
    }

    #[test]
    fn replay_rebuilds_identical_snapshot_and_is_deterministic() {
        let events = vec![
            planned("r1", "goose"),
            planned("r2", "codex"),
            BoardLifecycleEvent::RunStarted {
                run_id: "r1".into(),
            },
            BoardLifecycleEvent::RunTerminal {
                run_id: "r1".into(),
                status: RunStatus::Succeeded,
            },
            BoardLifecycleEvent::RunTerminal {
                run_id: "r2".into(),
                status: RunStatus::Failed,
            },
        ];
        let snap1 = BoardAggregator::replay("board-x", &events).expect("replay");
        let snap2 = BoardAggregator::replay("board-x", &events).expect("replay again");
        assert_eq!(snap1, snap2);
        assert_eq!(snap1.seq, 5);
        assert_eq!(snap1.counts.succeeded, 1);
        assert_eq!(snap1.counts.failed, 1);
        assert!(snap1.all_terminal);
    }

    #[test]
    fn replay_failure_leaves_no_partial_board_state() {
        // 第三个事件非法（r2 未 planned）：replay 整体 Err，调用方拿不到半成快照。
        let events = vec![
            planned("r1", "a"),
            BoardLifecycleEvent::RunStarted {
                run_id: "r1".into(),
            },
            BoardLifecycleEvent::RunTerminal {
                run_id: "missing".into(),
                status: RunStatus::Succeeded,
            },
        ];
        let err = BoardAggregator::replay("b", &events).unwrap_err();
        assert_eq!(err.code(), "board.unknown_run");
    }

    #[test]
    fn registry_isolates_boards_and_publishes_snapshot_json() {
        let bus = Arc::new(EventBus::new());
        let captured = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let captured_inner = Arc::clone(&captured);
        let _sub = bus.subscribe(move |event| {
            if let DomainEvent::BoardStatus {
                board_id,
                snapshot_json,
            } = event
            {
                captured_inner
                    .lock()
                    .unwrap()
                    .push((board_id.clone(), snapshot_json.clone()));
            }
        });

        let registry = BoardRegistry::new(bus);
        registry
            .apply_and_publish("board-1", &planned("r1", "goose"))
            .unwrap();
        registry
            .apply_and_publish("board-2", &planned("z1", "codex"))
            .unwrap();
        registry
            .apply_and_publish(
                "board-1",
                &BoardLifecycleEvent::RunTerminal {
                    run_id: "r1".into(),
                    status: RunStatus::Succeeded,
                },
            )
            .unwrap();

        // 两板隔离，各自快照只含自己的 run。
        let b1 = registry.snapshot("board-1").expect("board-1");
        let b2 = registry.snapshot("board-2").expect("board-2");
        assert_eq!(b1.total, 1);
        assert_eq!(b1.seq, 2);
        assert!(b1.all_terminal);
        assert_eq!(b2.total, 1);
        assert_eq!(b2.seq, 1);
        assert!(!b2.all_terminal);
        assert_eq!(registry.list_board_ids(), vec!["board-1", "board-2"]);
        assert!(registry.snapshot("nope").is_none());

        // 总线收到 3 次 board:status，载荷 JSON 可反序列化回快照且板 id 正确。
        let events = captured.lock().unwrap();
        assert_eq!(events.len(), 3);
        for (board_id, json) in events.iter() {
            let parsed: BoardSnapshot = serde_json::from_str(json).expect("valid snapshot json");
            assert_eq!(&parsed.board_id, board_id);
        }
    }

    #[test]
    fn error_codes_are_stable() {
        assert_eq!(
            BoardError::UnknownRun {
                board_id: "b".into(),
                run_id: "r".into()
            }
            .code(),
            "board.unknown_run"
        );
        assert_eq!(
            BoardError::DuplicateRun {
                board_id: "b".into(),
                run_id: "r".into()
            }
            .code(),
            "board.duplicate_run"
        );
        assert_eq!(
            BoardError::InvalidTransition {
                run_id: "r".into(),
                from: RunStatus::Queued,
                to: RunStatus::Succeeded
            }
            .code(),
            "board.invalid_transition"
        );
        assert_eq!(
            BoardError::SnapshotSerialize("x".into()).code(),
            "board.snapshot_serialize"
        );
    }
}
