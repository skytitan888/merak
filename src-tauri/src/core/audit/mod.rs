//! 审计内核最小实现（E5S3 切片；完整策略面在 E3S5 扩展）。
//!
//! 职责：把工具调用等敏感动作落 `audit_events` 表，并可选地投影到事件总线供前端实时可见。
//! 设计约束：
//! - core 层纯 Rust，不依赖 tauri / specta；与 IPC 层 `ipc::types::AuditEvent` 的互转在传输层做。
//! - 决策（decision）三态与表 CHECK 约束对齐：`allow` / `ask` / `deny`，用字符串线值落库，
//!   避免在 core 引入传输枚举。
//! - 审计写入失败要显式返回错误，不静默吞掉（审计是安全底座，不是 best-effort 日志）。

mod error;

pub use error::{AuditError, AuditResult};

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::core::eventbus::{DomainEvent, EventBus};
use crate::core::storage::Db;

/// 策略决策三态，线值与 `audit_events.decision` 的 CHECK 约束一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyDecision {
    Allow,
    Ask,
    Deny,
}

impl PolicyDecision {
    /// 落库/事件用的稳定字符串。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            PolicyDecision::Allow => "allow",
            PolicyDecision::Ask => "ask",
            PolicyDecision::Deny => "deny",
        }
    }
}

/// 一条审计记录的领域形态（与 `audit_events` 表列一一对应）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditRecord {
    pub id: String,
    /// Unix epoch 毫秒（REAL 列，与全仓 f64 时间戳约定一致）。
    pub ts: f64,
    /// 动作分类，线值如 `tool_call`（与 IPC `AuditAction` 的 snake_case 对齐）。
    pub action: String,
    /// 作用对象（如 `mcp.<server>.<tool>`）。
    pub target: String,
    pub decision: PolicyDecision,
    /// 结果摘要（如 `ok` / `error:<code>`），不记录密钥值。
    pub result: String,
    pub session_id: Option<String>,
    pub checkpoint_id: Option<String>,
}

/// 落审计的业务入参（不含 `ts`——时间戳由仓储时钟统一填充）。
///
/// 收敛 [`AuditStore::record`] 的参数，避免函数参数超过 clippy 阈值；字段与
/// [`AuditRecord`] 除时间戳外一一对应。
#[derive(Debug, Clone, PartialEq)]
pub struct AuditEntry {
    pub id: String,
    /// 动作分类，线值如 `tool_call`（与 IPC `AuditAction` 的 snake_case 对齐）。
    pub action: String,
    /// 作用对象（如 `mcp.<server>.<tool>`）。
    pub target: String,
    pub decision: PolicyDecision,
    /// 结果摘要（如 `ok` / `error:<code>`），不记录密钥值。
    pub result: String,
    pub session_id: Option<String>,
    pub checkpoint_id: Option<String>,
}

/// 审计仓储：持有共享 Db，可选挂事件总线做实时投影。
///
/// 持有 `Arc<Db>` 而非借用，使仓储本身是 `'static + Send + Sync`，可放进 Tauri managed state
/// 并被 MCP 运行时等长生命周期服务共享。
pub struct AuditStore {
    db: Arc<Db>,
    bus: Option<Arc<EventBus>>,
    now: Box<dyn Fn() -> f64 + Send + Sync>,
}

impl std::fmt::Debug for AuditStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuditStore").finish_non_exhaustive()
    }
}

impl AuditStore {
    /// 绑定共享数据库；不挂总线（只落库、不实时投影）。
    #[must_use]
    pub fn new(db: Arc<Db>) -> Self {
        Self {
            db,
            bus: None,
            now: Box::new(now_epoch_ms),
        }
    }

    /// 绑定共享数据库与事件总线：每次写入同时发布 `DomainEvent::Audit`。
    #[must_use]
    pub fn with_bus(db: Arc<Db>, bus: Arc<EventBus>) -> Self {
        Self {
            db,
            bus: Some(bus),
            now: Box::new(now_epoch_ms),
        }
    }

    /// 注入固定时钟（测试用）。
    #[cfg(test)]
    #[must_use]
    pub fn with_clock(mut self, now: fn() -> f64) -> Self {
        self.now = Box::new(now);
        self
    }

    /// 落一条审计记录；`ts` 由仓储时钟填充，调用方只需给业务字段。
    pub fn record(&self, entry: AuditEntry) -> AuditResult<AuditRecord> {
        let record = AuditRecord {
            id: entry.id,
            ts: (self.now)(),
            action: entry.action,
            target: entry.target,
            decision: entry.decision,
            result: entry.result,
            session_id: entry.session_id,
            checkpoint_id: entry.checkpoint_id,
        };
        self.persist(&record)?;
        if let Some(bus) = &self.bus {
            // 投影载荷与 IPC AuditEvent 同形（serde JSON），桥接层反序列化后发前端。
            let event_json = serde_json::to_string(&record)?;
            bus.publish(&DomainEvent::Audit { event_json });
        }
        Ok(record)
    }

    fn persist(&self, record: &AuditRecord) -> AuditResult<()> {
        self.db.with_tx(|tx| {
            tx.execute(
                "INSERT INTO audit_events \
                 (id, ts, action, target, decision, result, session_id, checkpoint_id) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                rusqlite::params![
                    record.id,
                    record.ts,
                    record.action,
                    record.target,
                    record.decision.as_str(),
                    record.result,
                    record.session_id,
                    record.checkpoint_id,
                ],
            )?;
            Ok(())
        })?;
        Ok(())
    }

    /// 最近 N 条审计记录（按时间倒序），供设置页/调试视图读取。
    pub fn list_recent(&self, limit: u32) -> AuditResult<Vec<AuditRecord>> {
        let rows = self.db.with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, ts, action, target, decision, result, session_id, checkpoint_id \
                 FROM audit_events ORDER BY ts DESC, id DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map(rusqlite::params![limit], |row| {
                let decision_str: String = row.get(4)?;
                let decision = parse_decision(&decision_str);
                Ok(AuditRecord {
                    id: row.get(0)?,
                    ts: row.get(1)?,
                    action: row.get(2)?,
                    target: row.get(3)?,
                    decision,
                    result: row.get(5)?,
                    session_id: row.get(6)?,
                    checkpoint_id: row.get(7)?,
                })
            })?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })?;
        Ok(rows)
    }
}

/// 数据库三态字符串回解析；未知值保守归 `ask`（更安全的默认，需人工确认）。
fn parse_decision(raw: &str) -> PolicyDecision {
    match raw {
        "allow" => PolicyDecision::Allow,
        "deny" => PolicyDecision::Deny,
        _ => PolicyDecision::Ask,
    }
}

/// 当前 Unix epoch 毫秒（f64）。
fn now_epoch_ms() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::eventbus::EventBus;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn fixed_now() -> f64 {
        1_700_000_000_000.0
    }

    fn in_memory_db() -> Arc<Db> {
        Arc::new(Db::open_in_memory().unwrap())
    }

    #[test]
    fn record_persists_and_reads_back_with_snake_case_decision() {
        let db = in_memory_db();
        let store = AuditStore::new(Arc::clone(&db)).with_clock(fixed_now);
        store
            .record(AuditEntry {
                id: "a1".into(),
                action: "tool_call".into(),
                target: "mcp.echo.echo".into(),
                decision: PolicyDecision::Ask,
                result: "ok".into(),
                session_id: Some("s1".into()),
                checkpoint_id: None,
            })
            .unwrap();

        let rows = store.list_recent(10).unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.id, "a1");
        assert_eq!(row.ts, fixed_now());
        assert_eq!(row.action, "tool_call");
        assert_eq!(row.decision, PolicyDecision::Ask);
        assert_eq!(row.session_id.as_deref(), Some("s1"));

        // 直接查表确认落库线值是 snake_case，满足 CHECK 约束。
        let decision: String = db
            .with_conn(|c| {
                Ok(
                    c.query_row("SELECT decision FROM audit_events WHERE id='a1'", [], |r| {
                        r.get(0)
                    })?,
                )
            })
            .unwrap();
        assert_eq!(decision, "ask");
    }

    #[test]
    fn record_projects_audit_event_onto_bus() {
        let db = in_memory_db();
        let bus = Arc::new(EventBus::new());
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_inner = Arc::clone(&hits);
        bus.subscribe(move |event| {
            if let DomainEvent::Audit { event_json } = event {
                hits_inner.fetch_add(1, Ordering::SeqCst);
                let parsed: AuditRecord = serde_json::from_str(event_json).unwrap();
                assert_eq!(parsed.target, "mcp.echo.echo");
            }
        });

        let store = AuditStore::with_bus(db, Arc::clone(&bus));
        store
            .record(AuditEntry {
                id: "a2".into(),
                action: "tool_call".into(),
                target: "mcp.echo.echo".into(),
                decision: PolicyDecision::Allow,
                result: "ok".into(),
                session_id: None,
                checkpoint_id: None,
            })
            .unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn unknown_decision_string_defaults_to_ask() {
        assert_eq!(parse_decision("allow"), PolicyDecision::Allow);
        assert_eq!(parse_decision("deny"), PolicyDecision::Deny);
        assert_eq!(parse_decision("garbage"), PolicyDecision::Ask);
    }
}
