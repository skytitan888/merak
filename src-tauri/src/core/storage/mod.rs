// SPDX-License-Identifier: MIT

//! SQLite 连接单例与迁移入口（E3S3）。
//!
//! - [`Db`] 内部用 `Mutex<Connection>` 串行化访问，可作为 Tauri `State<Db>` 共享（Send + Sync）。
//! - 打开即设安全/性能 pragma 并跑到最新 schema；调用方拿到的 [`Db`] 一定是已迁移状态。
//! - 事务统一走 [`Db::with_tx`]，闭包返回 `Err` 自动回滚、`Ok` 提交，杜绝裸 `BEGIN/COMMIT` 泄漏。
//! - 测试用 [`Db::open_in_memory`]，不触碰文件系统、不需 Tauri 运行时。

mod error;
mod migrations;

pub use error::{StorageError, StorageResult};
pub use migrations::migrations;

use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;

/// 应用级数据库句柄（单连接 + 互斥串行）。
#[derive(Debug)]
pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    /// 打开（或创建）文件数据库，应用 pragma 并执行所有待处理迁移。
    pub fn open(path: impl AsRef<Path>) -> StorageResult<Self> {
        let mut conn = Connection::open(path)?;
        Self::apply_pragmas(&mut conn)?;
        migrations().to_latest(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// 内存数据库，仅供测试与临时场景；关闭即丢数据。
    #[cfg(test)]
    pub fn open_in_memory() -> StorageResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        Self::apply_pragmas(&mut conn)?;
        migrations().to_latest(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// 连接级 pragma：外键强制、忙等待、WAL（文件库）、同步级别。
    fn apply_pragmas(conn: &mut Connection) -> StorageResult<()> {
        // 外键默认关闭，必须每连接显式打开（ON DELETE CASCADE/SET NULL 才生效）。
        conn.pragma_update(None, "foreign_keys", true)
            .map_err(|e| StorageError::Connection(format!("set foreign_keys: {e}")))?;
        // 并发写最多等 5s 而不是立刻 SQLITE_BUSY。
        conn.pragma_update(None, "busy_timeout", 5000)
            .map_err(|e| StorageError::Connection(format!("set busy_timeout: {e}")))?;
        // WAL 仅对文件库有意义；内存库设置会报错，忽略其结果。
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(|e| StorageError::Connection(format!("set synchronous: {e}")))?;
        Ok(())
    }

    /// 只读/单次访问连接。需要多语句原子性时用 [`Db::with_tx`]。
    pub fn with_conn<R>(
        &self,
        f: impl FnOnce(&Connection) -> StorageResult<R>,
    ) -> StorageResult<R> {
        let guard = self.conn.lock().expect("Db mutex poisoned");
        f(&guard)
    }

    /// 在一个事务内执行；闭包返回 `Err` 自动回滚，`Ok` 提交并透传结果。
    pub fn with_tx<R>(
        &self,
        f: impl FnOnce(&rusqlite::Transaction<'_>) -> StorageResult<R>,
    ) -> StorageResult<R> {
        let mut guard = self.conn.lock().expect("Db mutex poisoned");
        let tx = guard.transaction()?;
        match f(&tx) {
            Ok(value) => {
                tx.commit()?;
                Ok(value)
            }
            Err(err) => {
                // rollback 失败只记录，原始业务错误优先返回。
                if let Err(rb) = tx.rollback() {
                    tracing::warn!(error = %rb, "transaction rollback failed");
                }
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_in_memory_runs_migrations_and_enables_fk() {
        let db = Db::open_in_memory().expect("open in-memory db");
        db.with_conn(|c| {
            let fk: i64 = c.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
            assert_eq!(fk, 1, "foreign_keys must be ON");
            // schema 随迁移演进：v1 四表，v2 增 mcp_servers，v3 增 provider_configs，
            // v4 增 timeline_nodes，v5 增 directory_snapshots，v6 增 local_mcp_grants，
            // v7 增 sessions_fts（FTS5 trigram），v8 增 sessions.archived，
            // v9 增 external_agents/active_agent，v10 增 run_checkpoints，
            // v11 增 rag_documents/rag_chunks，当前最新为 11。
            let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            assert_eq!(v, 11, "schema must migrate to the latest version");
            Ok(())
        })
        .expect("pragma checks");
    }

    #[test]
    fn transaction_rolls_back_on_error() {
        let db = Db::open_in_memory().unwrap();
        // 先插入一条会话。
        db.with_tx(|tx| {
            tx.execute(
                "INSERT INTO sessions (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params!("s1", "t", 1.0_f64, 1.0_f64),
            )?;
            Ok(())
        })
        .unwrap();

        // 事务内先插后报错，应整体回滚（不会留下第二条）。
        let outcome: StorageResult<()> = db.with_tx(|tx| {
            tx.execute(
                "INSERT INTO sessions (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params!("s2", "t", 2.0_f64, 2.0_f64),
            )?;
            Err(StorageError::Connection("intentional failure".into()))
        });
        assert!(outcome.is_err());

        let count: i64 = db
            .with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(count, 1, "failed transaction must roll back its insert");
    }

    #[test]
    fn foreign_key_cascade_deletes_messages() {
        let db = Db::open_in_memory().unwrap();
        db.with_tx(|tx| {
            tx.execute(
                "INSERT INTO sessions (id, title, created_at, updated_at) VALUES (?1,?2,?3,?4)",
                rusqlite::params!("s1", "t", 1.0_f64, 1.0_f64),
            )?;
            tx.execute(
                "INSERT INTO messages (id, session_id, role, content, created_at) \
                 VALUES (?1,?2,?3,?4,?5)",
                rusqlite::params!("m1", "s1", "user", "hi", 1.0_f64),
            )?;
            Ok(())
        })
        .unwrap();

        db.with_conn(|c| {
            c.execute(
                "DELETE FROM sessions WHERE id = ?1",
                rusqlite::params!("s1"),
            )?;
            let n: i64 = c.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))?;
            assert_eq!(n, 0, "ON DELETE CASCADE should remove child messages");
            Ok(())
        })
        .unwrap();
    }
}
