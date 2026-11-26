// SPDX-License-Identifier: MIT

//! 会话与消息的 SQLite 仓储（E4S5）。
//!
//! 职责（验收：新建/列表/重命名/删除/持久化，重启完整恢复）：
//! - 会话 CRUD 落在 schema v1 的 `sessions` 表；消息落在 `messages` 表，
//!   删除会话经 `ON DELETE CASCADE` 自动清理其全部消息（外键在连接层强制开启）。
//! - 列表支持标题 `LIKE` 本地搜索（M0 实现，100+ 会话的性能验证项挂 M1），
//!   返回带 `message_count` 的摘要，按最近活动（updated_at）倒序。
//! - 首条用户消息自动把默认标题替换为正文截断，免登录态下也能区分会话。
//!
//! 设计约束：
//! - core 层纯 Rust，不依赖 tauri / specta；与 IPC DTO 的互转在传输层做。
//! - 角色用 core 自有枚举，`as_str` 线值与 `messages.role` 的 CHECK 约束一致。
//! - 持有 `Arc<Db>` 而非借用，使仓储是 `'static + Send + Sync`，可放进 Tauri managed state
//!   并被对话运行时（`ipc::ChatRuntime`）共享。

use std::fmt;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::error::{SessionError, SessionResult};
use crate::core::storage::Db;

/// 新建会话的默认标题；首条用户消息落库时自动替换为正文截断。
pub const DEFAULT_SESSION_TITLE: &str = "New chat";

/// 自动标题截断长度（按字符数，避免超长标题撑爆侧栏）。
const AUTO_TITLE_MAX_CHARS: usize = 30;

/// 消息角色，线值与 `messages.role` 的 CHECK 约束完全一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    System,
    Tool,
}

impl Role {
    /// 落库/事件用的稳定字符串。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::System => "system",
            Role::Tool => "tool",
        }
    }
}

/// 数据库线值回解析；未知值归 `Invalid` 而非静默兜底（role 受 CHECK 约束，不应出现）。
/// 实现标准 [`FromStr`] 以便 `str::parse` 与泛型约束复用，错误类型用本模块的 [`SessionError`]。
impl FromStr for Role {
    type Err = SessionError;

    fn from_str(raw: &str) -> SessionResult<Self> {
        match raw {
            "user" => Ok(Role::User),
            "assistant" => Ok(Role::Assistant),
            "system" => Ok(Role::System),
            "tool" => Ok(Role::Tool),
            other => Err(SessionError::Invalid(format!(
                "unknown message role: {other}"
            ))),
        }
    }
}

/// 一条消息的领域形态（与 `messages` 表列一一对应）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MessageRecord {
    pub id: String,
    pub session_id: String,
    pub role: Role,
    pub content: String,
    /// Unix epoch 毫秒（REAL 列，与全仓 f64 时间戳约定一致）。
    pub created_at: f64,
}

/// 会话的领域形态（与 `sessions` 表列一一对应）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub title: String,
    pub created_at: f64,
    pub updated_at: f64,
}

/// 列表项：会话列 + 冗余消息计数（一条 SQL 聚合，避免 N+1）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    pub created_at: f64,
    pub updated_at: f64,
    pub message_count: u32,
    /// 归档标记（M1S23）：归档不删数据，默认列表只看未归档，显式范围可查归档/全部。
    pub archived: bool,
}

/// 列表的归档范围（M1S23）。默认 [`SessionArchiveScope::Active`]，归档视图与显式
/// "全部"由调用方（IPC 命令）选择，避免归档会话污染日常会话列表与 FTS 搜索。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionArchiveScope {
    /// 仅未归档（默认）。
    #[default]
    Active,
    /// 仅已归档。
    Archived,
    /// 不按归档状态过滤。
    All,
}

impl SessionArchiveScope {
    /// 转成 SQL 片段需要绑定的归档值：Active→0、Archived→1、All→不过滤。
    fn archived_filter(self) -> Option<i64> {
        match self {
            SessionArchiveScope::Active => Some(0),
            SessionArchiveScope::Archived => Some(1),
            SessionArchiveScope::All => None,
        }
    }
}

/// 消息分页结果（M1S23）。`messages` 始终按时间正序排列，便于前端直接渲染/前插。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MessagePage {
    pub messages: Vec<MessageRecord>,
    /// 该会话的消息总数（不受分页影响），前端据此判断是否还有更早的页。
    pub total: u32,
    pub limit: u32,
    /// 从最新消息起算的偏移（0=最新一页），与前端"加载更早"递增一致。
    pub offset: u32,
    /// 是否还存在更早的消息（total > offset + 当前页条数）。
    pub has_more: bool,
}

/// 会话仓储：持有共享 Db，对上层只暴露领域类型。
pub struct SessionStore {
    db: Arc<Db>,
    now: Box<dyn Fn() -> f64 + Send + Sync>,
    /// 进程内自增序列，与毫秒时间戳组合生成无第三方依赖的唯一 id。
    id_seq: AtomicU64,
}

// 手写 Debug：闭包与原子无有意义内部态，不把仓储状态格式化出来。
impl fmt::Debug for SessionStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionStore").finish_non_exhaustive()
    }
}

impl SessionStore {
    /// 绑定共享数据库；时间源默认 Unix epoch 毫秒，测试可注入固定时钟。
    #[must_use]
    pub fn new(db: Arc<Db>) -> Self {
        Self {
            db,
            now: Box::new(now_epoch_ms),
            id_seq: AtomicU64::new(0),
        }
    }

    /// 注入固定时间源（测试用）。
    #[cfg(test)]
    #[must_use]
    pub fn with_clock(mut self, now: fn() -> f64) -> Self {
        self.now = Box::new(now);
        self
    }

    /// 生成应用层唯一 id（不引 uuid crate）：前缀 + 毫秒时间戳 + 进程内自增序列。
    /// 同毫秒并发插入由序列区分；Db 互斥串行化写，碰撞不可能落库。
    fn new_id(&self, prefix: &str) -> String {
        let seq = self.id_seq.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}-{}-{seq}", (self.now)() as u64)
    }

    /// 新建会话，返回持久化后的记录（含仓储生成的 id 与时间戳）。
    pub fn create_session(&self, title: Option<&str>) -> SessionResult<SessionRecord> {
        let title = normalize_title(title);
        let id = self.new_id("merak-session");
        let ts = (self.now)();
        self.db.with_tx(|tx| {
            tx.execute(
                "INSERT INTO sessions (id, title, created_at, updated_at) VALUES (?1,?2,?3,?4)",
                rusqlite::params![id, title, ts, ts],
            )?;
            Ok(())
        })?;
        Ok(SessionRecord {
            id,
            title,
            created_at: ts,
            updated_at: ts,
        })
    }

    /// 重命名会话；空标题回退默认标题，不存在返回 NotFound。
    pub fn rename_session(&self, session_id: &str, title: Option<&str>) -> SessionResult<()> {
        let title = normalize_title(title);
        let ts = (self.now)();
        let affected = self.db.with_tx(|tx| {
            Ok(tx.execute(
                "UPDATE sessions SET title=?2, updated_at=?3 WHERE id=?1",
                rusqlite::params![session_id, title, ts],
            )?)
        })?;
        if affected == 0 {
            return Err(SessionError::NotFound(session_id.to_string()));
        }
        Ok(())
    }

    /// 删除会话；关联消息经外键级联删除，不存在返回 NotFound。
    pub fn delete_session(&self, session_id: &str) -> SessionResult<()> {
        let affected = self.db.with_tx(|tx| {
            Ok(tx.execute(
                "DELETE FROM sessions WHERE id=?1",
                rusqlite::params![session_id],
            )?)
        })?;
        if affected == 0 {
            return Err(SessionError::NotFound(session_id.to_string()));
        }
        Ok(())
    }

    /// 读取单个会话。
    pub fn get_session(&self, session_id: &str) -> SessionResult<SessionRecord> {
        let row = self.db.with_conn(|c| {
            Ok(c.query_row(
                "SELECT id, title, created_at, updated_at FROM sessions WHERE id=?1",
                rusqlite::params![session_id],
                row_to_session,
            )?)
        });
        match row {
            Ok(record) => Ok(record),
            Err(crate::core::storage::StorageError::Sqlite(
                rusqlite::Error::QueryReturnedNoRows,
            )) => Err(SessionError::NotFound(session_id.to_string())),
            Err(e) => Err(e.into()),
        }
    }

    /// 列出会话摘要（消息计数 + 最近活动倒序）。
    ///
    /// 搜索策略（M1S22，F9 性能）：trim 后字符数 ≥3 走 `sessions_fts` 的 FTS5 trigram
    /// 索引（含中文/英文子串，100+ 会话 P95 <1s）；1–2 字符的短查询 trigram 无法命中
    /// （需要至少 3 字符），回退原 `instr(lower(...))` 子串匹配，保证旧 LIKE 结果零回归；
    /// None/空白串列全部。FTS MATCH 用双引号短语转义，避免查询文本被当作 FTS 语法。
    ///
    /// 归档范围（M1S23）：默认 [`SessionArchiveScope::Active`] 只看未归档；搜索同样受范围
    /// 约束，保证归档会话不污染默认列表与 FTS 结果，显式 `Archived`/`All` 才能看到它们。
    pub fn list_sessions(
        &self,
        query: Option<&str>,
        scope: SessionArchiveScope,
    ) -> SessionResult<Vec<SessionSummary>> {
        let needle = query.map(str::trim).filter(|q| !q.is_empty());
        let rows = self.db.with_conn(|c| {
            let map_row = |row: &rusqlite::Row<'_>| {
                Ok(SessionSummary {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    created_at: row.get(2)?,
                    updated_at: row.get(3)?,
                    message_count: row.get::<_, i64>(4)? as u32,
                    archived: row.get::<_, i64>(5)? != 0,
                })
            };
            let mut out = Vec::new();
            // 归档过滤值：None 表示 All 不加条件。
            let archived = scope.archived_filter();
            let scope_clause = if archived.is_some() {
                " AND s.archived = ?"
            } else {
                ""
            };
            match needle {
                Some(q) if q.chars().count() >= 3 => {
                    // 双引号短语：内部双引号翻倍转义；trigram 分词器做大小写不敏感子串匹配。
                    let phrase = format!("\"{}\"", q.replace('"', "\"\""));
                    let sql = format!(
                        "SELECT s.id, s.title, s.created_at, s.updated_at, \
                         (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id) AS message_count, \
                         s.archived \
                         FROM sessions s \
                         JOIN sessions_fts f ON f.rowid = s.rowid \
                         WHERE sessions_fts MATCH ?1{scope_clause} \
                         ORDER BY s.updated_at DESC, s.id DESC"
                    );
                    let mut stmt = c.prepare(&sql)?;
                    let rows = match archived {
                        Some(v) => stmt.query_map(rusqlite::params![phrase, v], map_row)?,
                        None => stmt.query_map(rusqlite::params![phrase], map_row)?,
                    };
                    for r in rows {
                        out.push(r?);
                    }
                }
                Some(q) => {
                    let sql = format!(
                        "SELECT s.id, s.title, s.created_at, s.updated_at, \
                         (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id) AS message_count, \
                         s.archived \
                         FROM sessions s \
                         WHERE instr(lower(s.title), lower(?1)) > 0{scope_clause} \
                         ORDER BY s.updated_at DESC, s.id DESC"
                    );
                    let mut stmt = c.prepare(&sql)?;
                    let rows = match archived {
                        Some(v) => stmt.query_map(rusqlite::params![q, v], map_row)?,
                        None => stmt.query_map(rusqlite::params![q], map_row)?,
                    };
                    for r in rows {
                        out.push(r?);
                    }
                }
                None => {
                    let sql = format!(
                        "SELECT s.id, s.title, s.created_at, s.updated_at, \
                         (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id) AS message_count, \
                         s.archived \
                         FROM sessions s \
                         WHERE 1=1{scope_clause} \
                         ORDER BY s.updated_at DESC, s.id DESC"
                    );
                    let mut stmt = c.prepare(&sql)?;
                    let rows = match archived {
                        Some(v) => stmt.query_map(rusqlite::params![v], map_row)?,
                        None => stmt.query_map(rusqlite::params![], map_row)?,
                    };
                    for r in rows {
                        out.push(r?);
                    }
                }
            }
            Ok(out)
        })?;
        Ok(rows)
    }

    /// 归档会话：只打标记不删数据，默认列表随即排除它；不存在返回 NotFound。
    pub fn archive_session(&self, session_id: &str) -> SessionResult<()> {
        self.set_archived(session_id, true)
    }

    /// 从归档恢复会话（标记回未归档）；不存在返回 NotFound。
    pub fn restore_session(&self, session_id: &str) -> SessionResult<()> {
        self.set_archived(session_id, false)
    }

    fn set_archived(&self, session_id: &str, archived: bool) -> SessionResult<()> {
        let affected = self.db.with_tx(|tx| {
            Ok(tx.execute(
                "UPDATE sessions SET archived = ?2 WHERE id = ?1",
                rusqlite::params![session_id, i64::from(archived)],
            )?)
        })?;
        if affected == 0 {
            return Err(SessionError::NotFound(session_id.to_string()));
        }
        Ok(())
    }

    /// 追加一条消息并刷新会话的 updated_at；会话不存在返回 NotFound。
    ///
    /// 首条用户消息且会话标题仍是默认值时，自动用正文截断替换标题（同事务，重启可恢复）。
    pub fn append_message(
        &self,
        session_id: &str,
        role: Role,
        content: &str,
    ) -> SessionResult<MessageRecord> {
        if content.is_empty() {
            return Err(SessionError::Invalid(
                "message content must not be empty".into(),
            ));
        }
        // 先确认会话存在：缺失直接 NotFound，避免在事务里把缺会话误判成存储故障。
        self.get_session(session_id)?;
        let message_id = self.new_id("merak-msg");
        let now = (self.now)();
        let record = self.db.with_tx(|tx| {
            // 取当前标题/消息数决定是否自动定标题（会话存在性已在事务外校验，
            // 此处极小概率的并发删除会落到消息 INSERT 的外键约束，按存储故障上抛）。
            let (title, existing_count): (String, i64) = tx.query_row(
                "SELECT title, (SELECT COUNT(*) FROM messages WHERE session_id=?1) \
                 FROM sessions WHERE id=?1",
                rusqlite::params![session_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;

            tx.execute(
                "INSERT INTO messages (id, session_id, role, content, created_at) \
                 VALUES (?1,?2,?3,?4,?5)",
                rusqlite::params![message_id, session_id, role.as_str(), content, now],
            )?;

            // 首条用户消息自动定标题；其余情况只刷新 updated_at。
            if role == Role::User && existing_count == 0 && title == DEFAULT_SESSION_TITLE {
                let auto = auto_title(content);
                tx.execute(
                    "UPDATE sessions SET title=?2, updated_at=?3 WHERE id=?1",
                    rusqlite::params![session_id, auto, now],
                )?;
            } else {
                tx.execute(
                    "UPDATE sessions SET updated_at=?2 WHERE id=?1",
                    rusqlite::params![session_id, now],
                )?;
            }
            Ok(MessageRecord {
                id: message_id,
                session_id: session_id.to_string(),
                role,
                content: content.to_string(),
                created_at: now,
            })
        })?;
        Ok(record)
    }

    /// 读取某会话的全部消息，按时间正序（与渲染顺序一致）；会话不存在返回 NotFound。
    pub fn list_messages(&self, session_id: &str) -> SessionResult<Vec<MessageRecord>> {
        // 先确认会话存在，空会话与"会话不存在"据此区分。
        self.get_session(session_id)?;
        let rows = self.db.with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, session_id, role, content, created_at FROM messages \
                 WHERE session_id=?1 ORDER BY created_at ASC, rowid ASC",
            )?;
            let rows = stmt.query_map(rusqlite::params![session_id], map_message_row)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })?;
        Ok(rows)
    }

    /// 分页读取消息（M1S23），服务"滚动到顶加载更早"。
    ///
    /// `offset` 从**最新**消息起算（0=最新一页），先按时间倒序取 `LIMIT/OFFSET` 窗口，
    /// 再翻转为正序返回，使前端拿到的每页仍可直接按渲染顺序前插/拼接；`total` 是该会话
    /// 消息总数（不受分页影响），`has_more` 由 total 与窗口位置推导。`limit` 为 0 视为非法。
    pub fn list_messages_page(
        &self,
        session_id: &str,
        limit: u32,
        offset: u32,
    ) -> SessionResult<MessagePage> {
        if limit == 0 {
            return Err(SessionError::Invalid(
                "message page limit must be greater than 0".into(),
            ));
        }
        // 先确认会话存在：空会话返回空页（total=0），会话不存在才是 NotFound。
        self.get_session(session_id)?;
        let page = self.db.with_conn(|c| {
            let total: i64 = c.query_row(
                "SELECT COUNT(*) FROM messages WHERE session_id=?1",
                rusqlite::params![session_id],
                |r| r.get(0),
            )?;
            let mut stmt = c.prepare(
                "SELECT id, session_id, role, content, created_at FROM messages \
                 WHERE session_id=?1 ORDER BY created_at DESC, rowid DESC LIMIT ?2 OFFSET ?3",
            )?;
            let mut window: Vec<MessageRecord> = Vec::new();
            let rows = stmt.query_map(
                rusqlite::params![session_id, limit as i64, offset as i64],
                map_message_row,
            )?;
            for r in rows {
                window.push(r?);
            }
            // 倒序窗口翻转为正序，保持与 list_messages 一致的渲染顺序。
            window.reverse();
            let returned = window.len() as u32;
            let total = total as u32;
            Ok(MessagePage {
                messages: window,
                total,
                limit,
                offset,
                has_more: u64::from(offset) + u64::from(returned) < u64::from(total),
            })
        })?;
        Ok(page)
    }
}

/// 标题归一化：None/空白回退默认标题，去掉首尾空白。
fn normalize_title(title: Option<&str>) -> String {
    match title.map(str::trim) {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => DEFAULT_SESSION_TITLE.to_string(),
    }
}

/// 首条用户消息 → 自动标题：截断到固定字符数，省略号交给前端按容器处理，库里存纯文本。
fn auto_title(content: &str) -> String {
    let trimmed = content.trim();
    let mut chars = trimmed.chars();
    let head: String = chars.by_ref().take(AUTO_TITLE_MAX_CHARS).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// 行映射：会话四列还原为领域记录。
fn row_to_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRecord> {
    Ok(SessionRecord {
        id: row.get(0)?,
        title: row.get(1)?,
        created_at: row.get(2)?,
        updated_at: row.get(3)?,
    })
}

/// 行映射：messages 五列还原为领域记录（全量与分页查询共用，保证列序/角色解析单一来源）。
fn map_message_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageRecord> {
    let role_str: String = row.get(2)?;
    Ok(MessageRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        role: Role::from_str(&role_str).map_err(|_| {
            rusqlite::Error::FromSqlConversionFailure(
                2,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("bad role: {role_str}"),
                )),
            )
        })?,
        content: row.get(3)?,
        created_at: row.get(4)?,
    })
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

    fn fixed_now() -> f64 {
        1_700_000_000_000.0
    }

    fn store() -> SessionStore {
        SessionStore::new(Arc::new(Db::open_in_memory().unwrap())).with_clock(fixed_now)
    }

    #[test]
    fn create_session_uses_default_title_and_persists() {
        let s = store();
        let rec = s.create_session(None).unwrap();
        assert_eq!(rec.title, DEFAULT_SESSION_TITLE);
        assert_eq!(rec.created_at, fixed_now());
        assert_eq!(s.get_session(&rec.id).unwrap(), rec);
    }

    #[test]
    fn create_session_trims_custom_title_and_blank_falls_back() {
        let s = store();
        let rec = s.create_session(Some("  设计评审  ")).unwrap();
        assert_eq!(rec.title, "设计评审");
        let blank = s.create_session(Some("   ")).unwrap();
        assert_eq!(blank.title, DEFAULT_SESSION_TITLE);
    }

    #[test]
    fn rename_updates_title_and_missing_is_not_found() {
        let s = store();
        let rec = s.create_session(None).unwrap();
        s.rename_session(&rec.id, Some("改名")).unwrap();
        assert_eq!(s.get_session(&rec.id).unwrap().title, "改名");
        assert!(matches!(
            s.rename_session("ghost", Some("x")),
            Err(SessionError::NotFound(_))
        ));
    }

    #[test]
    fn delete_cascades_messages_and_repeat_delete_is_not_found() {
        let s = store();
        let rec = s.create_session(None).unwrap();
        s.append_message(&rec.id, Role::User, "hi").unwrap();
        s.delete_session(&rec.id).unwrap();
        assert!(matches!(
            s.get_session(&rec.id),
            Err(SessionError::NotFound(_))
        ));
        assert!(matches!(
            s.delete_session(&rec.id),
            Err(SessionError::NotFound(_))
        ));
    }

    #[test]
    fn first_user_message_sets_auto_title_later_messages_keep_it() {
        let s = store();
        let rec = s.create_session(None).unwrap();
        s.append_message(&rec.id, Role::User, "第一条消息标题")
            .unwrap();
        assert_eq!(s.get_session(&rec.id).unwrap().title, "第一条消息标题");

        // 第二条用户消息不再改标题。
        s.append_message(&rec.id, Role::User, "第二条").unwrap();
        assert_eq!(s.get_session(&rec.id).unwrap().title, "第一条消息标题");
    }

    #[test]
    fn auto_title_truncates_long_content() {
        let s = store();
        let rec = s.create_session(None).unwrap();
        let long = "abcdefghijklmnopqrstuvwxyz0123456789额外内容";
        s.append_message(&rec.id, Role::User, long).unwrap();
        let title = s.get_session(&rec.id).unwrap().title;
        assert!(title.ends_with('…'));
        assert_eq!(title.chars().count(), AUTO_TITLE_MAX_CHARS + 1);
    }

    #[test]
    fn append_message_requires_existing_session_and_non_empty_content() {
        let s = store();
        assert!(matches!(
            s.append_message("ghost", Role::User, "hi"),
            Err(SessionError::NotFound(_))
        ));
        let rec = s.create_session(None).unwrap();
        assert!(matches!(
            s.append_message(&rec.id, Role::User, ""),
            Err(SessionError::Invalid(_))
        ));
    }

    #[test]
    fn list_messages_returns_chronological_order_and_persists_roles() {
        let s = store();
        let rec = s.create_session(None).unwrap();
        s.append_message(&rec.id, Role::User, "q").unwrap();
        s.append_message(&rec.id, Role::Assistant, "a").unwrap();
        let msgs = s.list_messages(&rec.id).unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, Role::User);
        assert_eq!(msgs[0].content, "q");
        assert_eq!(msgs[1].role, Role::Assistant);
        // 重启等价：重新 open 同一内存库不现实，这里以读回应答覆盖持久化路径；
        // role 线值再经 list_sessions 计数与 Role::from_str 双向验证。
        assert_eq!(Role::from_str("tool").unwrap(), Role::Tool);
        assert!(matches!(
            Role::from_str("nope"),
            Err(SessionError::Invalid(_))
        ));
    }

    #[test]
    fn list_sessions_orders_by_recent_and_counts_messages_with_like_search() {
        let s = store();
        let older = s.create_session(Some("older")).unwrap();
        let newer = s.create_session(Some("newer session")).unwrap();
        s.append_message(&newer.id, Role::User, "hello").unwrap();
        s.append_message(&newer.id, Role::Assistant, "world")
            .unwrap();
        s.append_message(&older.id, Role::User, "only one").unwrap();

        let all = s.list_sessions(None, SessionArchiveScope::Active).unwrap();
        assert_eq!(all.len(), 2);
        // newer 有最近活动，排第一。
        assert_eq!(all[0].id, newer.id);
        assert_eq!(all[0].message_count, 2);
        assert_eq!(all[1].message_count, 1);

        // LIKE 搜索大小写不敏感、子串匹配。
        let found = s
            .list_sessions(Some("NEWER"), SessionArchiveScope::Active)
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, newer.id);
        assert!(s
            .list_sessions(Some("不存在的关键词"), SessionArchiveScope::Active)
            .unwrap()
            .is_empty());
        // 空白查询等同全量。
        assert_eq!(
            s.list_sessions(Some("   "), SessionArchiveScope::Active)
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn generated_ids_are_unique() {
        let s = store();
        let a = s.create_session(None).unwrap().id;
        let b = s.create_session(None).unwrap().id;
        assert_ne!(a, b);
        assert!(a.starts_with("merak-session-"));
    }

    #[test]
    fn fts_trigram_matches_chinese_and_english_substrings() {
        let s = store();
        let zh = s.create_session(Some("设计评审会议纪要")).unwrap();
        s.create_session(Some("另一个设计任务")).unwrap();
        let en = s.create_session(Some("newer session notes")).unwrap();

        // 中文 3 字 trigram 子串命中且大小写/分词边界无关。
        let hits: Vec<String> = s
            .list_sessions(Some("设计评"), SessionArchiveScope::Active)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(hits, vec![zh.id]);
        // 英文 trigram 大小写不敏感。
        let hits: Vec<String> = s
            .list_sessions(Some("SESSION"), SessionArchiveScope::Active)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(hits, vec![en.id]);
    }

    #[test]
    fn short_queries_fall_back_to_like_and_stay_substring_safe() {
        let s = store();
        let target = s.create_session(Some("设计评审")).unwrap();
        s.create_session(Some("完全无关的标题")).unwrap();

        // 2 字符与 1 字符：trigram 不命中，回退 instr+lower 子串匹配。
        let two = s
            .list_sessions(Some("设计"), SessionArchiveScope::Active)
            .unwrap();
        assert_eq!(two.len(), 1);
        assert_eq!(two[0].id, target.id);
        let one = s
            .list_sessions(Some("评"), SessionArchiveScope::Active)
            .unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].id, target.id);
        // 空白查询等同全量。
        assert_eq!(
            s.list_sessions(Some("   "), SessionArchiveScope::Active)
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn fts_index_stays_in_sync_on_rename_and_delete() {
        let s = store();
        let rec = s.create_session(Some("初始标题")).unwrap();
        // 重命名后旧标题不再命中，新标题经触发器同步进 FTS。
        s.rename_session(&rec.id, Some("改名后的评审")).unwrap();
        assert!(s
            .list_sessions(Some("初始标题"), SessionArchiveScope::Active)
            .unwrap()
            .is_empty());
        let hits = s
            .list_sessions(Some("改名后"), SessionArchiveScope::Active)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, rec.id);
        // 删除会话连带清理 FTS 行。
        s.delete_session(&rec.id).unwrap();
        assert!(s
            .list_sessions(Some("改名后"), SessionArchiveScope::Active)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn fts_search_scales_to_more_than_100_sessions_under_one_second() {
        use std::time::Instant;
        let s = store();
        for i in 0..120 {
            s.create_session(Some(&format!("项目{i}设计评审与交付纪要")))
                .unwrap();
        }
        // 3 字符走 FTS trigram；重复测量，每次都应远低于 1s（P95 预算）。
        for _ in 0..20 {
            let start = Instant::now();
            let hits = s
                .list_sessions(Some("设计评"), SessionArchiveScope::Active)
                .unwrap();
            let elapsed = start.elapsed();
            assert_eq!(hits.len(), 120);
            assert!(
                elapsed.as_millis() < 1000,
                "FTS search exceeded 1s budget: {elapsed:?}"
            );
        }
        // FTS 结果与旧 instr+lower 子串语义对拍（同一 3 字关键词，命中集合一致）。
        let fts: std::collections::HashSet<String> = s
            .list_sessions(Some("设计评"), SessionArchiveScope::Active)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        let like: std::collections::HashSet<String> =
            s.db.with_conn(|c| {
                let mut stmt =
                    c.prepare("SELECT id FROM sessions WHERE instr(lower(title), lower(?1)) > 0")?;
                let rows =
                    stmt.query_map(rusqlite::params!["设计评"], |r| r.get::<_, String>(0))?;
                Ok(rows
                    .map(Result::unwrap)
                    .collect::<std::collections::HashSet<_>>())
            })
            .unwrap();
        assert_eq!(fts, like, "FTS 与旧 LIKE 子串结果必须一致");
    }

    #[test]
    fn archived_sessions_hide_from_default_list_and_search() {
        let s = store();
        let active = s.create_session(Some("活跃会话设计")).unwrap();
        let archived = s.create_session(Some("归档会话设计")).unwrap();
        s.archive_session(&archived.id).unwrap();

        // 默认 Active 范围只看未归档。
        let visible: Vec<String> = s
            .list_sessions(None, SessionArchiveScope::Active)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(visible, vec![active.id]);
        // 摘要带上归档标记。
        assert!(!s.list_sessions(None, SessionArchiveScope::Active).unwrap()[0].archived);

        // 显式 Archived 范围只看归档，且 FTS 搜索同样受范围约束。
        let archived_hits = s
            .list_sessions(Some("设计"), SessionArchiveScope::Archived)
            .unwrap();
        assert_eq!(archived_hits.len(), 1);
        assert_eq!(archived_hits[0].id, archived.id);
        assert!(archived_hits[0].archived);

        // All 范围两者都返回；短查询（LIKE 回退）也尊重范围。
        assert_eq!(
            s.list_sessions(Some("设计"), SessionArchiveScope::All)
                .unwrap()
                .len(),
            2
        );
        assert!(s
            .list_sessions(Some("归档"), SessionArchiveScope::Active)
            .unwrap()
            .is_empty());

        // 恢复后重新出现在默认列表，数据未删。
        s.restore_session(&archived.id).unwrap();
        assert_eq!(
            s.list_sessions(None, SessionArchiveScope::Active)
                .unwrap()
                .len(),
            2
        );
        // 不存在的会话归档/恢复报 NotFound。
        assert!(matches!(
            s.archive_session("ghost"),
            Err(SessionError::NotFound(_))
        ));
    }

    #[test]
    fn message_pagination_returns_ascending_windows_with_total_and_has_more() {
        let s = store();
        let rec = s.create_session(None).unwrap();
        // 造 5 条消息，created_at 递增以固定排序（同毫秒用 rowid 兜底）。
        for i in 0..5 {
            s.append_message(&rec.id, Role::User, &format!("msg-{i}"))
                .unwrap();
        }

        // limit=0 非法。
        assert!(matches!(
            s.list_messages_page(&rec.id, 0, 0),
            Err(SessionError::Invalid(_))
        ));

        // 最新一页（offset 0，limit 2）：倒序取末两条再翻正，故为 msg-3,msg-4。
        let page0 = s.list_messages_page(&rec.id, 2, 0).unwrap();
        assert_eq!(page0.total, 5);
        assert_eq!(page0.limit, 2);
        assert_eq!(page0.offset, 0);
        assert!(page0.has_more);
        assert_eq!(page0.messages.len(), 2);
        assert_eq!(page0.messages[0].content, "msg-3");
        assert_eq!(page0.messages[1].content, "msg-4");

        // 更早一页（offset 2）：msg-1,msg-2，仍有更早。
        let page1 = s.list_messages_page(&rec.id, 2, 2).unwrap();
        assert!(page1.has_more);
        assert_eq!(page1.messages.len(), 2);
        assert_eq!(page1.messages[0].content, "msg-1");
        assert_eq!(page1.messages[1].content, "msg-2");

        // 最后一页（offset 4）：只剩 msg-0，has_more 转 false。
        let page2 = s.list_messages_page(&rec.id, 2, 4).unwrap();
        assert!(!page2.has_more);
        assert_eq!(page2.messages.len(), 1);
        assert_eq!(page2.messages[0].content, "msg-0");

        // 全量分页与 list_messages 内容一致（同正序）。
        let full = s.list_messages_page(&rec.id, 50, 0).unwrap();
        assert!(!full.has_more);
        assert_eq!(full.messages, s.list_messages(&rec.id).unwrap());

        // 不存在的会话分页报 NotFound；空会话返回空页而非错误。
        assert!(matches!(
            s.list_messages_page("ghost", 10, 0),
            Err(SessionError::NotFound(_))
        ));
        let empty = s.create_session(None).unwrap();
        let empty_page = s.list_messages_page(&empty.id, 10, 0).unwrap();
        assert_eq!(empty_page.total, 0);
        assert!(empty_page.messages.is_empty());
        assert!(!empty_page.has_more);
    }
}
