// SPDX-License-Identifier: MIT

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

/// 审计查询过滤（E3S5）。`None` 字段不参与约束；全部为 `None` 时退化为全量（受 limit 约束）。
///
/// 动作匹配按前缀：库里 `action` 是自由字符串（如 `tool_call` / `tool_call.approval`），
/// 传 `Some("tool_call")` 可一次覆盖整个工具调用族，避免把传输层枚举漏进 core。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AuditFilter {
    /// 仅返回 ts ≥ since（Unix epoch 毫秒，含边界）。
    pub since_ms: Option<f64>,
    /// 仅返回 ts ≤ until（含边界）。
    pub until_ms: Option<f64>,
    /// action 前缀匹配（大小写敏感，与落库线值一致）。
    pub action: Option<String>,
    /// 精确匹配 session_id。
    pub session_id: Option<String>,
}

impl AuditFilter {
    fn is_empty(&self) -> bool {
        self.since_ms.is_none()
            && self.until_ms.is_none()
            && self.action.is_none()
            && self.session_id.is_none()
    }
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
        let records = self.db.with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, ts, action, target, decision, result, session_id, checkpoint_id \
                 FROM audit_events ORDER BY ts DESC, id DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map(rusqlite::params![limit], row_to_record)?;
            let collected = collect_rows(rows)?;
            Ok(collected)
        })?;
        Ok(records)
    }

    /// 按过滤条件查询审计记录（时间倒序、id 次序兜底），最多 `limit` 条。
    ///
    /// 动态拼 WHERE，参数经 `params_from_iter` 绑定（不做字符串插值，防注入）；
    /// action 用前缀匹配覆盖 `tool_call` / `tool_call.approval` 同族线值。
    pub fn query(&self, filter: &AuditFilter, limit: u32) -> AuditResult<Vec<AuditRecord>> {
        const BASE_COLS: &str =
            "id, ts, action, target, decision, result, session_id, checkpoint_id";
        let records = if filter.is_empty() {
            self.db.with_conn(|c| {
                let mut stmt = c.prepare(&format!(
                    "SELECT {BASE_COLS} FROM audit_events ORDER BY ts DESC, id DESC LIMIT ?1"
                ))?;
                let rows = stmt.query_map(rusqlite::params![limit], row_to_record)?;
                let collected = collect_rows(rows)?;
                Ok(collected)
            })?
        } else {
            let mut sql = format!("SELECT {BASE_COLS} FROM audit_events WHERE 1=1");
            if filter.since_ms.is_some() {
                sql.push_str(" AND ts >= ?");
            }
            if filter.until_ms.is_some() {
                sql.push_str(" AND ts <= ?");
            }
            if filter.action.is_some() {
                // 前缀匹配：'tool_call' 同时命中 'tool_call'、'tool_call.approval' 等。
                sql.push_str(" AND substr(action,1,?) = ?");
            }
            if filter.session_id.is_some() {
                sql.push_str(" AND session_id = ?");
            }
            sql.push_str(" ORDER BY ts DESC, id DESC LIMIT ?");

            let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
            if let Some(ts) = filter.since_ms {
                params.push(Box::new(ts));
            }
            if let Some(ts) = filter.until_ms {
                params.push(Box::new(ts));
            }
            if let Some(action) = &filter.action {
                params.push(Box::new(action.len() as i64));
                params.push(Box::new(action.clone()));
            }
            if let Some(session) = &filter.session_id {
                params.push(Box::new(session.clone()));
            }
            params.push(Box::new(limit));

            self.db.with_conn(|c| {
                let mut stmt = c.prepare(&sql)?;
                let rows =
                    stmt.query_map(rusqlite::params_from_iter(params.iter()), row_to_record)?;
                let collected = collect_rows(rows)?;
                Ok(collected)
            })?
        };
        Ok(records)
    }

    /// 把过滤后的审计记录导出为 JSONL（每行一条 [`AuditRecord`] 的 serde JSON），返回写入行数。
    ///
    /// 写文件由调用方（IPC 命令）决定路径；core 只保证格式与查询一致。创建/截断目标文件，
    /// 失败经 [`AuditError::Io`] 显式上抛，不静默吞掉（审计是安全底座）。
    pub fn export_jsonl(
        &self,
        filter: &AuditFilter,
        limit: u32,
        path: &std::path::Path,
    ) -> AuditResult<usize> {
        use std::io::BufWriter;
        use std::io::Write;

        let records = self.query(filter, limit)?;
        let file = std::fs::File::create(path)?;
        let mut writer = BufWriter::new(file);
        for record in &records {
            serde_json::to_writer(&mut writer, record)?;
            writer.write_all(b"\n")?;
        }
        writer.flush()?;
        Ok(records.len())
    }

    /// 一次任务（按会话归属）的完整动作链（M1S19 F10 补全）。
    ///
    /// 与 [`AuditStore::query`] 的关键区别是**因果正序**：只返回 `session_id` 精确匹配的记录，
    /// 按 `ts ASC, id ASC` 排列，使导出文件能从触发到收尾逐条还原一次任务。
    /// `action` 仍走可选前缀过滤（与 `query` 同族语义），传 `None` 取该会话全部动作；
    /// 审批人工裁决由 `decision`（allow/ask/deny）承载、执行结果由 `result` 承载，
    /// 本地单用户应用不另设审批人身份列。
    pub fn task_chain(
        &self,
        session_id: &str,
        action: Option<&str>,
        limit: u32,
    ) -> AuditResult<Vec<AuditRecord>> {
        const BASE_COLS: &str =
            "id, ts, action, target, decision, result, session_id, checkpoint_id";
        let records = match action {
            None => self.db.with_conn(|c| {
                let mut stmt = c.prepare(&format!(
                    "SELECT {BASE_COLS} FROM audit_events WHERE session_id = ?1 \
                     ORDER BY ts ASC, id ASC LIMIT ?2"
                ))?;
                let rows = stmt.query_map(rusqlite::params![session_id, limit], row_to_record)?;
                let collected = collect_rows(rows)?;
                Ok(collected)
            })?,
            Some(prefix) => self.db.with_conn(|c| {
                let mut stmt = c.prepare(&format!(
                    "SELECT {BASE_COLS} FROM audit_events WHERE session_id = ?1 \
                     AND substr(action,1,?2) = ?3 ORDER BY ts ASC, id ASC LIMIT ?4"
                ))?;
                let rows = stmt.query_map(
                    rusqlite::params![session_id, prefix.len() as i64, prefix, limit],
                    row_to_record,
                )?;
                let collected = collect_rows(rows)?;
                Ok(collected)
            })?,
        };
        Ok(records)
    }

    /// 把一次任务的动作链导出为 JSONL（每行一条正序 [`AuditRecord`]），返回写入行数。
    ///
    /// 与 [`AuditStore::export_jsonl`] 同格式（serde JSON + `\n`），但数据来自
    /// [`AuditStore::task_chain`] 的正序会话视图，保证可按行还原任务时序；
    /// 创建/截断目标文件，失败经 [`AuditError::Io`] 显式上抛，不静默吞掉。
    pub fn export_task_chain_jsonl(
        &self,
        session_id: &str,
        action: Option<&str>,
        limit: u32,
        path: &std::path::Path,
    ) -> AuditResult<usize> {
        use std::io::BufWriter;
        use std::io::Write;

        let records = self.task_chain(session_id, action, limit)?;
        let file = std::fs::File::create(path)?;
        let mut writer = BufWriter::new(file);
        for record in &records {
            serde_json::to_writer(&mut writer, record)?;
            writer.write_all(b"\n")?;
        }
        writer.flush()?;
        Ok(records.len())
    }
}

/// 行映射：决策三态字符串回解析，列序与 `BASE_COLS` 对齐。
fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<AuditRecord> {
    let decision_str: String = row.get(4)?;
    Ok(AuditRecord {
        id: row.get(0)?,
        ts: row.get(1)?,
        action: row.get(2)?,
        target: row.get(3)?,
        decision: parse_decision(&decision_str),
        result: row.get(5)?,
        session_id: row.get(6)?,
        checkpoint_id: row.get(7)?,
    })
}

fn collect_rows(
    rows: rusqlite::MappedRows<'_, impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<AuditRecord>>,
) -> rusqlite::Result<Vec<AuditRecord>> {
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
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

    /// 直接插表造数据，绕过统一时钟以便控制 ts 排序与时间窗过滤。
    fn seed_record(db: &Arc<Db>, id: &str, ts: f64, action: &str, session_id: Option<&str>) {
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO audit_events \
                 (id, ts, action, target, decision, result, session_id, checkpoint_id) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                rusqlite::params![
                    id,
                    ts,
                    action,
                    format!("mcp.{id}.echo"),
                    "ask",
                    "ok",
                    session_id,
                    Option::<String>::None,
                ],
            )?;
            Ok(())
        })
        .unwrap();
    }

    fn seeded_store() -> (Arc<Db>, AuditStore) {
        let db = in_memory_db();
        // 三条同族工具调用（不同后缀/时间/会话）+ 一条配置更新，时间故意乱序插入。
        seed_record(&db, "a3", 300.0, "tool_call.result", Some("s2"));
        seed_record(&db, "a1", 100.0, "tool_call", Some("s1"));
        seed_record(&db, "a4", 400.0, "config_update", None);
        seed_record(&db, "a2", 200.0, "tool_call.approval", Some("s1"));
        let store = AuditStore::new(Arc::clone(&db));
        (db, store)
    }

    #[test]
    fn query_without_filter_returns_all_descending_and_respects_limit() {
        let (_db, store) = seeded_store();
        let all = store.query(&AuditFilter::default(), 100).unwrap();
        assert_eq!(all.len(), 4);
        // 时间倒序：a4(400) a3(300) a2(200) a1(100)。
        assert_eq!(
            all.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["a4", "a3", "a2", "a1"]
        );

        let limited = store.query(&AuditFilter::default(), 2).unwrap();
        assert_eq!(limited.len(), 2);
        assert_eq!(limited[0].id, "a4");
    }

    #[test]
    fn query_filters_by_time_window() {
        let (_db, store) = seeded_store();
        let window = AuditFilter {
            since_ms: Some(150.0),
            until_ms: Some(300.0),
            ..AuditFilter::default()
        };
        let rows = store.query(&window, 100).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["a3", "a2"]
        );
    }

    #[test]
    fn query_action_prefix_matches_whole_family() {
        let (_db, store) = seeded_store();
        // 'tool_call' 前缀命中 tool_call / tool_call.approval / tool_call.result 三条，
        // 不命中 config_update。
        let rows = store
            .query(
                &AuditFilter {
                    action: Some("tool_call".into()),
                    ..AuditFilter::default()
                },
                100,
            )
            .unwrap();
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r.action.starts_with("tool_call")));
    }

    #[test]
    fn query_filters_by_session() {
        let (_db, store) = seeded_store();
        let rows = store
            .query(
                &AuditFilter {
                    session_id: Some("s1".into()),
                    ..AuditFilter::default()
                },
                100,
            )
            .unwrap();
        assert_eq!(
            rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["a2", "a1"]
        );
    }

    #[test]
    fn export_jsonl_writes_one_json_object_per_line_and_round_trips() {
        let (_db, store) = seeded_store();
        let dir = std::env::temp_dir().join(format!(
            "merak-audit-jsonl-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.jsonl");

        let count = store
            .export_jsonl(&AuditFilter::default(), 100, &path)
            .unwrap();
        assert_eq!(count, 4);

        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 4);
        // 每行都是合法 AuditRecord JSON，且首行是时间倒序的最新记录。
        let first: AuditRecord = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(first.id, "a4");
        for line in lines {
            let _record: AuditRecord = serde_json::from_str(line).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn export_jsonl_respects_filter_and_limit() {
        let (_db, store) = seeded_store();
        let dir = std::env::temp_dir().join(format!(
            "merak-audit-jsonl-filter-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit-filtered.jsonl");

        let count = store
            .export_jsonl(
                &AuditFilter {
                    session_id: Some("s1".into()),
                    ..AuditFilter::default()
                },
                100,
                &path,
            )
            .unwrap();
        assert_eq!(count, 2);
        let lines: Vec<String> = std::fs::read_to_string(&path)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        assert_eq!(lines.len(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 直接插表造任务链数据：可控制 ts/action/decision/result/checkpoint，验证正序与全字段还原。
    fn seed_chain_record(
        db: &Arc<Db>,
        id: &str,
        ts: f64,
        action: &str,
        decision: &str,
        result: &str,
        session_id: &str,
    ) {
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO audit_events \
                 (id, ts, action, target, decision, result, session_id, checkpoint_id) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                rusqlite::params![
                    id,
                    ts,
                    action,
                    format!("mcp.{id}.echo"),
                    decision,
                    result,
                    session_id,
                    Option::<String>::None,
                ],
            )?;
            Ok(())
        })
        .unwrap();
    }

    /// 构造一个含完整工具调用链（触发→审批→结果）的两会话数据集。
    fn chain_store() -> (Arc<Db>, AuditStore) {
        let db = in_memory_db();
        // s1：乱序插入，验证查询按 ts ASC 重排；覆盖 ask(pending)→allow(ok) 与 deny(denied) 两条链。
        seed_chain_record(&db, "c3", 300.0, "tool_call.result", "allow", "ok", "s1");
        seed_chain_record(&db, "c1", 100.0, "tool_call", "ask", "pending", "s1");
        seed_chain_record(
            &db,
            "c2",
            200.0,
            "tool_call.approval",
            "allow",
            "pending",
            "s1",
        );
        // s2：一条被人工拒绝的链，验证会话隔离与 deny 裁决。
        seed_chain_record(&db, "d1", 150.0, "tool_call", "ask", "pending", "s2");
        seed_chain_record(&db, "d2", 250.0, "tool_call.result", "deny", "denied", "s2");
        // 无会话的全局动作（如 config_update），不应进入任何任务链。
        seed_record(&db, "g1", 500.0, "config_update", None);
        let store = AuditStore::new(Arc::clone(&db));
        (db, store)
    }

    #[test]
    fn task_chain_returns_ascending_session_only_full_fields() {
        let (_db, store) = chain_store();
        let chain = store.task_chain("s1", None, 100).unwrap();
        // 正序（触发→审批→结果），且只含 s1（全局 g1 与 s2 均不混入）。
        assert_eq!(
            chain.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["c1", "c2", "c3"]
        );
        // 全字段可还原：审批人工裁决（decision）与执行结果（result）都在链上。
        let first = &chain[0];
        assert_eq!(first.decision, PolicyDecision::Ask);
        assert_eq!(first.result, "pending");
        assert_eq!(chain[2].decision, PolicyDecision::Allow);
        assert_eq!(chain[2].result, "ok");
        assert!(chain.iter().all(|r| r.session_id.as_deref() == Some("s1")));

        // 另一会话独立成链，deny 裁决完整保留。
        let s2 = store.task_chain("s2", None, 100).unwrap();
        assert_eq!(s2.len(), 2);
        assert_eq!(s2[1].decision, PolicyDecision::Deny);
        assert_eq!(s2[1].result, "denied");
    }

    #[test]
    fn task_chain_respects_action_prefix_and_limit() {
        let (_db, store) = chain_store();
        // tool_call 前缀命中同族三动作，不命中 config_update（且后者本就无会话）。
        let only_tool = store.task_chain("s1", Some("tool_call"), 100).unwrap();
        assert_eq!(only_tool.len(), 3);
        assert!(only_tool.iter().all(|r| r.action.starts_with("tool_call")));

        // limit 截断仍保持正序前缀。
        let limited = store.task_chain("s1", None, 2).unwrap();
        assert_eq!(
            limited.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["c1", "c2"]
        );

        // 未知会话返回空链而非错误。
        assert!(store.task_chain("nope", None, 100).unwrap().is_empty());
    }

    #[test]
    fn export_task_chain_jsonl_round_trips_in_causal_order() {
        let (_db, store) = chain_store();
        let dir = std::env::temp_dir().join(format!(
            "merak-audit-chain-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("task-s1.jsonl");

        let count = store
            .export_task_chain_jsonl("s1", None, 100, &path)
            .unwrap();
        assert_eq!(count, 3);

        let lines: Vec<String> = std::fs::read_to_string(&path)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        assert_eq!(lines.len(), 3);
        // 每行合法且严格因果正序：首行是触发动作，末行是结果。
        let parsed: Vec<AuditRecord> = lines
            .iter()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(parsed[0].id, "c1");
        assert_eq!(parsed[0].action, "tool_call");
        assert_eq!(parsed[2].id, "c3");
        assert_eq!(parsed[2].result, "ok");
        assert!(parsed.windows(2).all(|w| w[0].ts <= w[1].ts));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
