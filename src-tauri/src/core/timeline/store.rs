// SPDX-License-Identifier: MIT

//! timeline 节点的 SQLite 仓储（M1S9 / F2 持久化重放）。
//!
//! 职责：
//! - 把 [`TimelineNode`] 以 `node_json`（camelCase 真相源）upsert 进 schema v4 的
//!   `timeline_nodes` 表；同一 id 的 running→终态覆盖，与前端按 id 合并语义一致。
//! - 按会话重放历史节点（seq/id 全序），供刷新/重启后恢复时间线。
//!
//! 设计约束：
//! - core 层纯 Rust，不依赖 tauri/specta；DTO 互转在 IPC 层。
//! - 持有 `Arc<Db>` 而非借用，使仓储是 `'static + Send + Sync`，可作 managed state 共享。
//! - 不拆平节点全部字段：节点类型演进（plan/observation/artifact 生产者落地）时只改
//!   `TimelineNode` 序列化形态，无需再做表迁移。

use std::sync::Arc;

use crate::core::storage::{Db, StorageError, StorageResult};
use crate::core::timeline::{now_epoch_ms, TimelineNode};

/// timeline 节点仓储：持有共享 Db，对上层只暴露领域类型。
pub struct TimelineStore {
    db: Arc<Db>,
}

impl std::fmt::Debug for TimelineStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimelineStore").finish_non_exhaustive()
    }
}

impl TimelineStore {
    /// 绑定共享数据库。
    #[must_use]
    pub fn new(db: Arc<Db>) -> Self {
        Self { db }
    }

    /// upsert 一个节点（同 id 覆盖为最新终态/明细）。
    ///
    /// 外键约束保证 session 必须存在；会话被删时节点经 `ON DELETE CASCADE` 一并清理。
    pub fn upsert_node(&self, node: &TimelineNode) -> StorageResult<()> {
        let json = node.to_node_json();
        let now = now_epoch_ms() as f64;
        self.db.with_tx(|tx| {
            tx.execute(
                "INSERT INTO timeline_nodes (id, session_id, seq, node_json, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT(id) DO UPDATE SET \
                    session_id = excluded.session_id, \
                    seq = excluded.seq, \
                    node_json = excluded.node_json",
                rusqlite::params![node.id, node.session_id, i64::from(node.seq), json, now],
            )?;
            Ok(())
        })
    }

    /// 重放某会话的全部节点，按 seq 升序、同 seq 按 id 兜底排序（与前端全序一致）。
    pub fn list_session_nodes(&self, session_id: &str) -> StorageResult<Vec<TimelineNode>> {
        let rows = self.db.with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT node_json FROM timeline_nodes \
                 WHERE session_id = ?1 ORDER BY seq ASC, id ASC",
            )?;
            let jsons: Vec<String> = stmt
                .query_map(rusqlite::params![session_id], |row| row.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(jsons)
        })?;

        // 反序列化失败属存储损坏/契约漂移：不静默丢节点，整体上抛由调用方记录。
        let nodes = rows
            .iter()
            .map(|json| {
                serde_json::from_str::<TimelineNode>(json).map_err(|err| {
                    StorageError::Connection(format!("decode timeline node failed: {err}"))
                })
            })
            .collect::<StorageResult<Vec<_>>>()?;
        Ok(nodes)
    }

    /// 重放某会话节点的原始 `node_json` 字符串（seq/id 全序），供 IPC 直接透传给前端。
    ///
    /// 与 `timeline-event` 频道承载的 `nodeJson` 同构，前端用同一个零信任解析器处理，
    /// 保证"实时事件"与"历史重放"两条入口契约一致、不在 IPC 层重复定义 DTO。
    pub fn list_session_node_json(&self, session_id: &str) -> StorageResult<Vec<String>> {
        self.db.with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT node_json FROM timeline_nodes \
                 WHERE session_id = ?1 ORDER BY seq ASC, id ASC",
            )?;
            let rows = stmt.query_map(rusqlite::params![session_id], |row| row.get(0))?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })
    }

    /// 删除某会话的全部节点（会话级级联已覆盖，此方法供显式清理/测试用）。
    pub fn clear_session(&self, session_id: &str) -> StorageResult<()> {
        self.db.with_tx(|tx| {
            tx.execute(
                "DELETE FROM timeline_nodes WHERE session_id = ?1",
                rusqlite::params![session_id],
            )?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::session::{Role, SessionStore};
    use crate::core::timeline::{TimelineNodeKind, TimelineNodeStatus};

    fn seed_session(sessions: &SessionStore) -> String {
        sessions.create_session(None).unwrap().id
    }

    fn node(id: &str, session_id: &str, seq: u32, status: TimelineNodeStatus) -> TimelineNode {
        TimelineNode::new(
            id,
            session_id,
            TimelineNodeKind::Tool,
            status,
            format!("step {id}"),
            seq,
            1_000 + u64::from(seq),
            u64::from(seq) * 10,
            "fs",
            None,
        )
    }

    #[test]
    fn upsert_and_replay_preserves_order_and_final_state() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let sessions = SessionStore::new(Arc::clone(&db));
        let sid = seed_session(&sessions);
        let store = TimelineStore::new(Arc::clone(&db));

        // running 与终态同 id：upsert 后只保留终态，且不产生重复行。
        store
            .upsert_node(&node("n1", &sid, 0, TimelineNodeStatus::Running))
            .unwrap();
        store
            .upsert_node(&node("n1", &sid, 0, TimelineNodeStatus::Done))
            .unwrap();
        store
            .upsert_node(&node("n2", &sid, 1, TimelineNodeStatus::Done))
            .unwrap();

        let replayed = store.list_session_nodes(&sid).unwrap();
        assert_eq!(replayed.len(), 2, "same id must upsert, not duplicate");
        assert_eq!(replayed[0].seq, 0);
        assert_eq!(replayed[0].status, TimelineNodeStatus::Done);
        assert_eq!(replayed[1].seq, 1);
    }

    #[test]
    fn replay_returns_five_nodes_with_status_duration_and_source() {
        // 验收：≥5 步任务重放后顺序/状态/耗时/来源一致。
        let db = Arc::new(Db::open_in_memory().unwrap());
        let sessions = SessionStore::new(Arc::clone(&db));
        let sid = seed_session(&sessions);
        let store = TimelineStore::new(Arc::clone(&db));
        for seq in 0..5u32 {
            let status = if seq == 4 {
                TimelineNodeStatus::Error
            } else {
                TimelineNodeStatus::Done
            };
            store
                .upsert_node(&node(&format!("n{seq}"), &sid, seq, status))
                .unwrap();
        }

        let replayed = store.list_session_nodes(&sid).unwrap();
        assert_eq!(replayed.len(), 5);
        assert_eq!(replayed[4].status, TimelineNodeStatus::Error);
        assert_eq!(replayed[2].duration_ms, 20);
        assert_eq!(replayed[3].source, "fs");
        let seqs: Vec<u32> = replayed.iter().map(|n| n.seq).collect();
        assert_eq!(seqs, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn nodes_are_scoped_per_session() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let sessions = SessionStore::new(Arc::clone(&db));
        let a = seed_session(&sessions);
        let b = seed_session(&sessions);
        let store = TimelineStore::new(Arc::clone(&db));
        store
            .upsert_node(&node("a1", &a, 0, TimelineNodeStatus::Done))
            .unwrap();
        store
            .upsert_node(&node("b1", &b, 0, TimelineNodeStatus::Done))
            .unwrap();

        assert_eq!(store.list_session_nodes(&a).unwrap().len(), 1);
        assert_eq!(store.list_session_nodes(&b).unwrap().len(), 1);
        // 未插入消息的会话重放为空，不报错。
        let c = seed_session(&sessions);
        assert!(store.list_session_nodes(&c).unwrap().is_empty());
    }

    #[test]
    fn deleting_session_cascades_timeline_nodes() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let sessions = SessionStore::new(Arc::clone(&db));
        let sid = seed_session(&sessions);
        let store = TimelineStore::new(Arc::clone(&db));
        store
            .upsert_node(&node("n1", &sid, 0, TimelineNodeStatus::Done))
            .unwrap();
        assert_eq!(store.list_session_nodes(&sid).unwrap().len(), 1);

        sessions.delete_session(&sid).unwrap();
        // 级联删除后重放为空（外键 ON DELETE CASCADE）。
        assert!(store.list_session_nodes(&sid).unwrap().is_empty());
    }

    #[test]
    fn upsert_rejects_unknown_session_via_foreign_key() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let store = TimelineStore::new(db);
        let err = store
            .upsert_node(&node(
                "ghost",
                "no-such-session",
                0,
                TimelineNodeStatus::Done,
            ))
            .unwrap_err();
        assert!(
            matches!(err, StorageError::Sqlite(_)),
            "FK violation: {err:?}"
        );
    }

    #[test]
    fn appending_a_message_keeps_timeline_replay_intact() {
        // 回归保护：timeline 表与 messages 表共存，互不影响查询。
        let db = Arc::new(Db::open_in_memory().unwrap());
        let sessions = SessionStore::new(Arc::clone(&db));
        let sid = seed_session(&sessions);
        sessions
            .append_message(&sid, Role::User, "hello timeline")
            .unwrap();
        let store = TimelineStore::new(Arc::clone(&db));
        store
            .upsert_node(&node("n1", &sid, 0, TimelineNodeStatus::Done))
            .unwrap();

        assert_eq!(store.list_session_nodes(&sid).unwrap().len(), 1);
        assert_eq!(sessions.list_messages(&sid).unwrap().len(), 1);
    }
}
