// SPDX-License-Identifier: MIT

//! worktree 检查点与回滚（M1S17，F4 编码场景）。
//!
//! 设计基线（详见 ADR-0037）：
//! - 每个会话独占一个托管 git 工作目录 `<workspace_root>/<session_id>`，
//!   目录级隔离天然保证「并发会话互不串 worktree」；session id 经白名单校验防路径穿越。
//! - 检查点 = 一棵写入的 git tree + 一个固定引用 `refs/merak/<checkpoint_id>`，
//!   不依赖分支/HEAD（detached 提交也能 `reset --hard`），固定引用保证对象不被 `git gc` 回收。
//! - 字节一致以 `git ls-files -s` 的 blob 清单对拍：回滚后重算清单与快照清单逐行相等才算成功。
//! - 零新 Cargo 依赖：git 操作全部走系统 `git` CLI（与 MCP stdio 走子进程同一纪律），
//!   core 层保持 tauri 无关，可在普通 `cargo test`（需环境含 git）里端到端测。
//!
//! 边界：本模块只覆盖**被 git 跟踪的文件**；`.gitignore` 命中的忽略文件不进快照，
//! 非 git 目录的通用快照/卷影回滚由 M1S18 承担。

mod error;
mod fs_snapshot;
mod run_review;
mod run_worktree;

pub use error::{CheckpointError, CheckpointResult};
pub use fs_snapshot::{DirectorySnapshotRecord, DirectorySnapshotStore};
pub use run_review::{RunCheckpointRecord, RunCheckpointStore, RunRollbackOutcome};
pub use run_worktree::{RunWorktree, RunWorktreeAllocator};

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::core::storage::Db;

/// 检查点在 git 引用命名空间下的固定前缀（对象保持可达，防 gc 回收）。
const REF_PREFIX: &str = "refs/merak/";
/// 提交身份（仅用于 git 元数据，不读全局 git config，保证最小环境可提交）。
const GIT_IDENTITY_EMAIL: &str = "merak@local";
const GIT_IDENTITY_NAME: &str = "Merak";

/// `git ls-files -s` 单行解析后的跟踪文件清单条目（mode + blob + 相对路径）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// 八进制文件模式（如 100644 / 100755），线值保留 git 原始字符串。
    pub mode: String,
    /// blob 对象 sha（字节一致性的对拍凭据）。
    pub blob: String,
    /// 相对 worktree 根的路径（正斜杠）。
    pub path: String,
}

/// 检查点持久化在 `checkpoints.payload` 里的可重建状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointPayload {
    /// 快照对应的提交 sha（其 tree 即快照时刻的索引）。
    pub commit: String,
    /// 快照时刻的跟踪文件 blob 清单（回滚对拍基线，已按路径排序）。
    pub manifest: Vec<ManifestEntry>,
}

/// `checkpoints` 表一行的领域形态。
#[derive(Debug, Clone, PartialEq)]
pub struct CheckpointRecord {
    pub id: String,
    pub session_id: String,
    pub label: String,
    /// Unix epoch 毫秒（REAL 列，全仓 f64 时间戳约定）。
    pub created_at: f64,
    pub payload: CheckpointPayload,
}

/// 回滚结果：带回滚后对拍确认信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackOutcome {
    pub checkpoint_id: String,
    /// 对拍的跟踪文件条目数。
    pub tracked_files: usize,
    /// 恒为 true 才返回 Ok；清单不一致直接走错误（失败安全，不谎称成功）。
    pub byte_identical: bool,
}

/// 检查点仓储：持数据库句柄、托管 worktree 根，与一把进程内 git 串行锁。
pub struct CheckpointStore {
    db: Arc<Db>,
    workspace_root: PathBuf,
    /// 同进程内串行化 git CLI 调用；跨会话靠目录隔离，同会话靠这把锁避免 git 索引竞争。
    git_lock: Mutex<()>,
    /// 时钟可注入（测试用固定值），生产默认系统时间。
    now: Box<dyn Fn() -> f64 + Send + Sync>,
    /// 检查点 id 单调序列（与 SessionStore 同一无 uuid 策略）。
    id_seq: std::sync::atomic::AtomicU64,
}

impl std::fmt::Debug for CheckpointStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckpointStore")
            .field("workspace_root", &self.workspace_root)
            .finish_non_exhaustive()
    }
}

impl CheckpointStore {
    /// `workspace_root` 为托管各会话 worktree 的父目录（不存在会按需创建）。
    #[must_use]
    pub fn new(db: Arc<Db>, workspace_root: PathBuf) -> Self {
        Self {
            db,
            workspace_root,
            git_lock: Mutex::new(()),
            now: Box::new(now_epoch_ms),
            id_seq: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// 测试用：注入固定时钟。
    #[cfg(test)]
    fn with_clock(mut self, now: Box<dyn Fn() -> f64 + Send + Sync>) -> Self {
        self.now = now;
        self
    }

    /// 校验 session id 仅含安全字符，杜绝 `../` 等路径穿越，并返回其 worktree 目录。
    fn session_workdir(&self, session_id: &str) -> CheckpointResult<PathBuf> {
        validate_session_id(session_id)?;
        Ok(self.workspace_root.join(session_id))
    }

    /// 确保会话 worktree 存在且是一个 git 仓库（幂等）。
    fn ensure_worktree(&self, session_id: &str) -> CheckpointResult<PathBuf> {
        let workdir = self.session_workdir(session_id)?;
        std::fs::create_dir_all(&workdir)?;
        if !workdir.join(".git").exists() {
            // 初始分支固定名，避免依赖全局 init.defaultBranch。
            self.run_git(&workdir, &["init", "-b", "main"])?;
            // 字节一致性的关键：托管 worktree 强制关闭 autocrlf/eol 转换，
            // 使工作树文件字节与入库 blob 完全一致，不受用户全局 git 配置（Win 常为 true）影响。
            self.run_git(&workdir, &["config", "core.autocrlf", "false"])?;
            self.run_git(&workdir, &["config", "core.eol", "lf"])?;
        }
        Ok(workdir)
    }

    /// 在动作前创建检查点：暂存全量 → 写 tree → 提交树 → 固定引用 → 存清单与表行。
    pub fn create_checkpoint(
        &self,
        session_id: &str,
        label: impl Into<String>,
    ) -> CheckpointResult<CheckpointRecord> {
        let label = label.into();
        if label.trim().is_empty() {
            return Err(CheckpointError::Invalid(
                "checkpoint label must not be empty".into(),
            ));
        }
        let workdir = self.ensure_worktree(session_id)?;
        let _guard = self.git_lock.lock().expect("git lock poisoned");

        // 全量暂存（含新增/修改/删除），让索引反映当前完整工作树。
        self.run_git(&workdir, &["add", "-A"])?;
        let tree = self.run_git_trimmed(&workdir, &["write-tree"])?;
        let checkpoint_id = self.next_id();
        let commit = self.run_git_trimmed(
            &workdir,
            &[
                "-c",
                &format!("user.email={GIT_IDENTITY_EMAIL}"),
                "-c",
                &format!("user.name={GIT_IDENTITY_NAME}"),
                "commit-tree",
                &tree,
                "-m",
                &label,
            ],
        )?;
        // 固定引用，保证 detached 提交对象可达、不被 gc 回收。
        let ref_name = format!("{REF_PREFIX}{checkpoint_id}");
        self.run_git(&workdir, &["update-ref", &ref_name, &commit])?;

        let manifest = self.read_manifest(&workdir)?;
        let payload = CheckpointPayload {
            commit: commit.clone(),
            manifest,
        };
        let created_at = (self.now)();
        let payload_json = serde_json::to_string(&payload)?;

        self.db.with_tx(|tx| {
            tx.execute(
                "INSERT INTO checkpoints (id, session_id, label, created_at, payload) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![checkpoint_id, session_id, label, created_at, payload_json],
            )?;
            Ok(())
        })?;

        Ok(CheckpointRecord {
            id: checkpoint_id,
            session_id: session_id.to_string(),
            label,
            created_at,
            payload,
        })
    }

    /// 生成某检查点与当前工作树的 unified diff（先暂存当前态再比较两棵树）。
    pub fn diff_checkpoint(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> CheckpointResult<String> {
        let workdir = self.ensure_worktree(session_id)?;
        let record = self.get_checkpoint(session_id, checkpoint_id)?;
        let _guard = self.git_lock.lock().expect("git lock poisoned");

        self.run_git(&workdir, &["add", "-A"])?;
        let current_tree = self.run_git_trimmed(&workdir, &["write-tree"])?;
        let output = self.run_git(&workdir, &["diff", &record.payload.commit, &current_tree])?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// 回滚到指定检查点并做字节对拍；清单不一致即错误（失败安全）。
    pub fn rollback(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> CheckpointResult<RollbackOutcome> {
        let workdir = self.ensure_worktree(session_id)?;
        let record = self.get_checkpoint(session_id, checkpoint_id)?;
        let _guard = self.git_lock.lock().expect("git lock poisoned");

        // 跟踪文件还原到快照树，再清掉快照之后新增的未跟踪文件/目录（保留 .gitignore 命中项）。
        self.run_git(&workdir, &["reset", "--hard", &record.payload.commit])?;
        self.run_git(&workdir, &["clean", "-fd"])?;

        let current = self.read_manifest(&workdir)?;
        if current != record.payload.manifest {
            return Err(CheckpointError::Git(format!(
                "rollback byte-identity check failed for checkpoint {checkpoint_id}: \
                 manifest mismatch after reset"
            )));
        }

        Ok(RollbackOutcome {
            checkpoint_id: checkpoint_id.to_string(),
            tracked_files: current.len(),
            byte_identical: true,
        })
    }

    /// 读取单条检查点（校验归属会话，跨会话 id 不串）。
    pub fn get_checkpoint(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> CheckpointResult<CheckpointRecord> {
        let storage_outcome = self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, session_id, label, created_at, payload FROM checkpoints \
                 WHERE id = ?1 AND session_id = ?2",
            )?;
            let mut rows = stmt.query(rusqlite::params![checkpoint_id, session_id])?;
            match rows.next()? {
                Some(row) => Ok(Some(row_to_record(row)?)),
                None => Ok(None),
            }
        })?;
        match storage_outcome {
            Some(record) => Ok(record),
            None => Err(CheckpointError::NotFound(format!(
                "checkpoint {checkpoint_id}"
            ))),
        }
    }

    /// 列出会话的全部检查点，按创建时间升序（最早在前）。
    pub fn list_checkpoints(&self, session_id: &str) -> CheckpointResult<Vec<CheckpointRecord>> {
        let records = self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, session_id, label, created_at, payload FROM checkpoints \
                 WHERE session_id = ?1 ORDER BY created_at ASC, id ASC",
            )?;
            let rows = stmt.query_map(rusqlite::params![session_id], row_to_record)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        Ok(records)
    }

    /// 解析 `git ls-files -s` 输出为排序后的清单。
    fn read_manifest(&self, workdir: &Path) -> CheckpointResult<Vec<ManifestEntry>> {
        let output = self.run_git(workdir, &["ls-files", "-s"])?;
        let text = String::from_utf8_lossy(&output.stdout);
        let mut entries = Vec::new();
        for line in text.lines() {
            if line.is_empty() {
                continue;
            }
            // 形如：100644 <blob> 0\t<path>
            let (meta, path) = line
                .split_once('\t')
                .ok_or_else(|| CheckpointError::Git(format!("malformed ls-files line: {line}")))?;
            let parts: Vec<&str> = meta.split_whitespace().collect();
            if parts.len() != 3 {
                return Err(CheckpointError::Git(format!(
                    "malformed ls-files meta: {line}"
                )));
            }
            entries.push(ManifestEntry {
                mode: parts[0].to_string(),
                blob: parts[1].to_string(),
                path: path.to_string(),
            });
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(entries)
    }

    /// 生成检查点 id（时间戳 + 进程内自增序列，无 uuid 依赖，同毫秒不撞）。
    fn next_id(&self) -> String {
        let seq = self
            .id_seq
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        format!("cp-{}-{}", now_epoch_ms() as u64, seq)
    }

    /// 跑 git 子进程并返回完整输出；非零退出归一为 [`CheckpointError::Git`]。
    fn run_git(&self, workdir: &Path, args: &[&str]) -> CheckpointResult<std::process::Output> {
        let output = Command::new("git")
            .arg("-C")
            .arg(workdir)
            .args(args)
            .output()
            .map_err(|err| CheckpointError::Git(format!("spawn git failed: {err}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CheckpointError::Git(format!(
                "git {} exited {}: {}",
                args.first().copied().unwrap_or("?"),
                output.status.code().map_or("?".into(), |c| c.to_string()),
                stderr.trim()
            )));
        }
        Ok(output)
    }

    /// 跑 git 并取 stdout 去空白（用于 write-tree/commit-tree 等单值输出）。
    fn run_git_trimmed(&self, workdir: &Path, args: &[&str]) -> CheckpointResult<String> {
        let output = self.run_git(workdir, args)?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

/// 行映射（独立函数便于 `query_map` 复用），payload 解析失败归一存储错误。
fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<CheckpointRecord> {
    let payload_json: String = row.get(4)?;
    let payload: CheckpointPayload = serde_json::from_str(&payload_json).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(err))
    })?;
    Ok(CheckpointRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        label: row.get(2)?,
        created_at: row.get(3)?,
        payload,
    })
}

/// 系统时钟 → Unix epoch 毫秒（与 timeline/audit 同一实现口径）。
pub(crate) fn now_epoch_ms() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| f64::from(d.as_millis() as u32))
        .unwrap_or(0.0)
}

/// 校验 session id 仅含安全字符（ASCII 字母数字/`_`/`-`，非空），git 与目录快照两条链共用。
pub(crate) fn validate_session_id(session_id: &str) -> CheckpointResult<()> {
    if session_id.is_empty()
        || !session_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(CheckpointError::Invalid(format!(
            "session id must be non-empty [A-Za-z0-9_-], got: {session_id}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::session::{SessionArchiveScope, SessionStore};
    use crate::core::storage::Db;

    /// 造内存库 + 一个真实 session 行（checkpoints.session_id 有外键）。
    fn seeded_db() -> Arc<Db> {
        let db = Arc::new(Db::open_in_memory().expect("in-memory db"));
        let sessions = SessionStore::new(Arc::clone(&db));
        sessions.create_session(None).expect("seed session");
        db
    }

    fn seed_session_id(db: &Arc<Db>) -> String {
        SessionStore::new(Arc::clone(db))
            .list_sessions(None, SessionArchiveScope::Active)
            .expect("list sessions")[0]
            .id
            .clone()
    }

    fn read_file(workdir: &Path, rel: &str) -> String {
        std::fs::read_to_string(workdir.join(rel)).expect("read tracked file")
    }

    #[test]
    fn create_and_rollback_restores_bytes_and_removes_new_files() {
        let temp = tempfile::tempdir().expect("temp dir");
        let db = seeded_db();
        let sid = seed_session_id(&db);
        let store = CheckpointStore::new(Arc::clone(&db), temp.path().to_path_buf());
        let workdir = store.ensure_worktree(&sid).expect("worktree");

        std::fs::write(workdir.join("a.txt"), "one\n").expect("write a");
        std::fs::create_dir_all(workdir.join("sub")).expect("mkdir sub");
        std::fs::write(workdir.join("sub/b.txt"), "bee\n").expect("write b");
        let cp = store
            .create_checkpoint(&sid, "before edit")
            .expect("checkpoint 1");
        assert_eq!(cp.payload.manifest.len(), 2, "two tracked files");

        // 动作后：改 a、新增 c、删 b。
        std::fs::write(workdir.join("a.txt"), "two\n").expect("overwrite a");
        std::fs::write(workdir.join("c.txt"), "new\n").expect("write c");
        std::fs::remove_file(workdir.join("sub/b.txt")).expect("delete b");

        let outcome = store.rollback(&sid, &cp.id).expect("rollback");
        assert!(outcome.byte_identical);
        assert_eq!(outcome.tracked_files, 2);
        assert_eq!(read_file(&workdir, "a.txt"), "one\n");
        assert_eq!(read_file(&workdir, "sub/b.txt"), "bee\n");
        assert!(
            !workdir.join("c.txt").exists(),
            "untracked file created after checkpoint must be cleaned"
        );
    }

    #[test]
    fn diff_reports_modification_addition_and_deletion() {
        let temp = tempfile::tempdir().expect("temp dir");
        let db = seeded_db();
        let sid = seed_session_id(&db);
        let store = CheckpointStore::new(Arc::clone(&db), temp.path().to_path_buf());
        let workdir = store.ensure_worktree(&sid).expect("worktree");

        std::fs::write(workdir.join("a.txt"), "one\n").expect("write a");
        let cp = store.create_checkpoint(&sid, "base").expect("cp");

        std::fs::write(workdir.join("a.txt"), "two\n").expect("change a");
        std::fs::write(workdir.join("new.txt"), "x\n").expect("add new");
        let diff = store.diff_checkpoint(&sid, &cp.id).expect("diff");
        assert!(
            diff.contains("diff --git a/a.txt b/a.txt"),
            "diff header: {diff}"
        );
        assert!(diff.contains("-one"), "removal hunk: {diff}");
        assert!(diff.contains("+two"), "addition hunk: {diff}");
        assert!(diff.contains("new.txt"), "new file in diff: {diff}");
    }

    #[test]
    fn concurrent_sessions_use_isolated_worktrees_and_checkpoints() {
        let temp = tempfile::tempdir().expect("temp dir");
        let db = Arc::new(Db::open_in_memory().expect("db"));
        let sessions = SessionStore::new(Arc::clone(&db));
        let s1 = sessions.create_session(None).expect("s1").id;
        let s2 = sessions.create_session(None).expect("s2").id;
        let store = CheckpointStore::new(Arc::clone(&db), temp.path().to_path_buf());

        let w1 = store.ensure_worktree(&s1).expect("w1");
        let w2 = store.ensure_worktree(&s2).expect("w2");
        assert_ne!(w1, w2);
        std::fs::write(w1.join("only1.txt"), "1\n").expect("write w1");
        std::fs::write(w2.join("only2.txt"), "2\n").expect("write w2");

        let cp1 = store.create_checkpoint(&s1, "s1 cp").expect("cp1");
        let cp2 = store.create_checkpoint(&s2, "s2 cp").expect("cp2");

        assert_eq!(store.list_checkpoints(&s1).expect("list s1").len(), 1);
        assert_eq!(store.list_checkpoints(&s2).expect("list s2").len(), 1);
        // 跨会话取检查点必须 NotFound，不串数据。
        assert!(matches!(
            store.get_checkpoint(&s2, &cp1.id),
            Err(CheckpointError::NotFound(_))
        ));
        assert!(store.get_checkpoint(&s1, &cp2.id).is_err());
        assert!(!w1.join("only2.txt").exists());
        assert!(!w2.join("only1.txt").exists());
    }

    #[test]
    fn rollback_unknown_checkpoint_is_not_found() {
        let temp = tempfile::tempdir().expect("temp dir");
        let db = seeded_db();
        let sid = seed_session_id(&db);
        let store = CheckpointStore::new(db, temp.path().to_path_buf());
        let err = store.rollback(&sid, "cp-does-not-exist").unwrap_err();
        assert!(matches!(err, CheckpointError::NotFound(_)));
        assert_eq!(err.code(), "checkpoint.not_found");
    }

    #[test]
    fn invalid_session_id_is_rejected_before_touching_fs() {
        let temp = tempfile::tempdir().expect("temp dir");
        let db = seeded_db();
        let store = CheckpointStore::new(db, temp.path().to_path_buf());
        for bad in ["", "../escape", "a/b", "a\\b", "a b"] {
            assert!(matches!(
                store.ensure_worktree(bad),
                Err(CheckpointError::Invalid(_))
            ));
        }
    }

    #[test]
    fn checkpoints_persist_and_list_in_creation_order() {
        let temp = tempfile::tempdir().expect("temp dir");
        let db = seeded_db();
        let sid = seed_session_id(&db);
        let clock = std::sync::atomic::AtomicU64::new(0);
        let store = CheckpointStore::new(Arc::clone(&db), temp.path().to_path_buf()).with_clock(
            Box::new(move || {
                clock
                    .fetch_add(10, std::sync::atomic::Ordering::Relaxed)
                    .wrapping_add(10) as f64
            }),
        );
        let workdir = store.ensure_worktree(&sid).expect("worktree");

        std::fs::write(workdir.join("f.txt"), "v1").expect("v1");
        let first = store.create_checkpoint(&sid, "first").expect("first");
        std::fs::write(workdir.join("f.txt"), "v2").expect("v2");
        let second = store.create_checkpoint(&sid, "second").expect("second");

        let list = store.list_checkpoints(&sid).expect("list");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, first.id);
        assert_eq!(list[1].id, second.id);
        assert!(list[1].created_at > list[0].created_at);
        // 重新打开一个同库 store，行仍可读（持久化验证）。
        let reopened = CheckpointStore::new(Arc::clone(&db), temp.path().to_path_buf());
        assert_eq!(reopened.list_checkpoints(&sid).expect("relist").len(), 2);
    }
}
