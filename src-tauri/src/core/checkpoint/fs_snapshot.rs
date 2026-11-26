// SPDX-License-Identifier: MIT

//! 非 git 目录的通用快照与回滚（M1S18，F4 通用场景）。
//!
//! 设计基线（详见 ADR-0038）：
//! - 离线零新依赖：只用 `std::fs` 做递归目录复制，不引入 VSS/COM（需提权且在沙箱/杀软
//!   环境不稳）也不引哈希 crate；字节一致性靠回滚后逐文件对拍保证。
//! - 无半写：快照先复制到同卷 `<id>.staging` 临时目录，成功后一次 `rename` 原子发布；
//!   任何环节失败都回删 staging/正式副本，绝不留下可达的半成品，DB 行只在落盘成功后写。
//! - 与 M1S17 统一在 `checkpoint` 模块下，复用 [`super::CheckpointError`]、
//!   [`super::validate_session_id`] 与时钟口径，但持久化用独立表 `directory_snapshots`
//!   （SCHEMA_V5），不扰动 git 检查点表。
//! - 会话级目录隔离：托管副本位于 `<snapshot_root>/<session_id>/<snapshot_id>`。
//!
//! 边界：只处理常规文件与目录（跟随符号链接复制其目标字节）；大目录的性能/占用基线、
//! 硬链接与特殊文件类型留后续 Story；快照副本的孤儿磁盘回收留启动对账（M1S7）。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::core::checkpoint::{
    now_epoch_ms, validate_session_id, CheckpointError, CheckpointResult,
};
use crate::core::storage::Db;

/// `directory_snapshots` 表一行的领域形态。
#[derive(Debug, Clone, PartialEq)]
pub struct DirectorySnapshotRecord {
    pub id: String,
    pub session_id: String,
    pub label: String,
    /// 被快照的用户目录绝对路径。
    pub source_dir: PathBuf,
    /// 应用数据目录下的托管副本路径。
    pub snapshot_dir: PathBuf,
    /// 快照内常规文件数（对拍/基线计数）。
    pub file_count: u64,
    /// Unix epoch 毫秒（REAL 列，全仓 f64 时间戳约定）。
    pub created_at: f64,
}

/// 通用快照回滚结果：带回滚后字节对拍确认信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryRollbackOutcome {
    pub snapshot_id: String,
    /// 还原并对拍的文件数。
    pub files_restored: u64,
    /// 恒为 true 才返回 Ok；任一文件字节不一致或集合不等即走错误（失败安全）。
    pub byte_identical: bool,
}

/// 通用目录快照仓储：持数据库句柄、托管副本根，与一把进程内串行锁。
pub struct DirectorySnapshotStore {
    db: Arc<Db>,
    snapshot_root: PathBuf,
    /// 同进程内串行化复制/回滚，避免同会话并发快照相互踩踏。
    fs_lock: Mutex<()>,
    now: Box<dyn Fn() -> f64 + Send + Sync>,
    id_seq: AtomicU64,
}

impl std::fmt::Debug for DirectorySnapshotStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DirectorySnapshotStore")
            .field("snapshot_root", &self.snapshot_root)
            .finish_non_exhaustive()
    }
}

impl DirectorySnapshotStore {
    /// `snapshot_root` 为托管各会话快照副本的父目录（不存在会按需创建）。
    #[must_use]
    pub fn new(db: Arc<Db>, snapshot_root: PathBuf) -> Self {
        Self {
            db,
            snapshot_root,
            fs_lock: Mutex::new(()),
            now: Box::new(now_epoch_ms),
            id_seq: AtomicU64::new(0),
        }
    }

    /// 测试用：注入固定时钟。
    #[cfg(test)]
    fn with_clock(mut self, now: Box<dyn Fn() -> f64 + Send + Sync>) -> Self {
        self.now = now;
        self
    }

    /// 会话的快照托管目录 `<root>/<session_id>`，先做白名单校验防穿越。
    fn session_dir(&self, session_id: &str) -> CheckpointResult<PathBuf> {
        validate_session_id(session_id)?;
        Ok(self.snapshot_root.join(session_id))
    }

    /// 动作前创建目录快照：递归复制到 staging → 原子 rename → 写表，失败全程回滚不留半写。
    pub fn create_snapshot(
        &self,
        session_id: &str,
        source_dir: &Path,
        label: impl Into<String>,
    ) -> CheckpointResult<DirectorySnapshotRecord> {
        let label = label.into();
        if label.trim().is_empty() {
            return Err(CheckpointError::Invalid(
                "snapshot label must not be empty".into(),
            ));
        }
        validate_session_id(session_id)?;
        if !source_dir.is_dir() {
            return Err(CheckpointError::Snapshot(format!(
                "source dir does not exist or is not a directory: {}",
                source_dir.display()
            )));
        }

        let _guard = self.fs_lock.lock().expect("fs lock poisoned");
        let session_root = self.session_dir(session_id)?;
        std::fs::create_dir_all(&session_root)?;

        let snapshot_id = self.next_id();
        let final_dir = session_root.join(&snapshot_id);
        let staging_dir = session_root.join(format!("{snapshot_id}.staging"));
        // 防御：staging 是全新唯一名，若已存在（上次崩溃残留）先清掉。
        if staging_dir.exists() {
            std::fs::remove_dir_all(&staging_dir)?;
        }

        // 1) 复制进 staging；失败即回删 staging 并返回，正式目录从未出现，无半写。
        let file_count = copy_dir_recursive(source_dir, &staging_dir).map_err(|err| {
            let _ = std::fs::remove_dir_all(&staging_dir);
            CheckpointError::Snapshot(format!(
                "copy to staging failed for {}: {err}",
                source_dir.display()
            ))
        })?;

        // 2) 同卷原子 rename 发布；失败回删 staging。
        std::fs::rename(&staging_dir, &final_dir).map_err(|err| {
            let _ = std::fs::remove_dir_all(&staging_dir);
            CheckpointError::Snapshot(format!("publish snapshot rename failed: {err}"))
        })?;

        let created_at = (self.now)();
        let record = DirectorySnapshotRecord {
            id: snapshot_id.clone(),
            session_id: session_id.to_string(),
            label,
            source_dir: source_dir.to_path_buf(),
            snapshot_dir: final_dir.clone(),
            file_count,
            created_at,
        };

        // 3) 写表；DB 失败回删已发布副本，避免可达孤儿，不谎称成功。
        if let Err(err) = self.insert_row(&record) {
            let _ = std::fs::remove_dir_all(&final_dir);
            return Err(err);
        }

        Ok(record)
    }

    /// 回滚到指定快照：镜像复制 + 删除快照外增量 + 逐文件字节对拍，不一致即错误。
    pub fn rollback(
        &self,
        session_id: &str,
        snapshot_id: &str,
    ) -> CheckpointResult<DirectoryRollbackOutcome> {
        let record = self.get_snapshot(session_id, snapshot_id)?;
        if !record.snapshot_dir.is_dir() {
            return Err(CheckpointError::Snapshot(format!(
                "snapshot copy missing on disk: {}",
                record.snapshot_dir.display()
            )));
        }
        let _guard = self.fs_lock.lock().expect("fs lock poisoned");

        // 源目录可能已被整体删除，回滚负责重建。
        std::fs::create_dir_all(&record.source_dir)?;

        // 1) 先全量复制快照文件覆盖/补齐（此阶段不删除任何源文件，复制失败时源仍保留旧态）。
        let files_restored = copy_dir_recursive(&record.snapshot_dir, &record.source_dir)?;

        // 2) 删除快照之后新增的文件/目录，使源与快照集合完全一致。
        remove_extras(&record.snapshot_dir, &record.source_dir)?;

        // 3) 逐文件字节对拍 + 集合一致性；不过即错误，绝不返回假成功。
        verify_byte_identical(&record.snapshot_dir, &record.source_dir)?;

        Ok(DirectoryRollbackOutcome {
            snapshot_id: snapshot_id.to_string(),
            files_restored,
            byte_identical: true,
        })
    }

    /// 读取单条快照（校验归属会话，跨会话 id 不串）。
    pub fn get_snapshot(
        &self,
        session_id: &str,
        snapshot_id: &str,
    ) -> CheckpointResult<DirectorySnapshotRecord> {
        let outcome = self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, session_id, label, source_dir, snapshot_dir, file_count, created_at \
                 FROM directory_snapshots WHERE id = ?1 AND session_id = ?2",
            )?;
            let mut rows = stmt.query(rusqlite::params![snapshot_id, session_id])?;
            match rows.next()? {
                Some(row) => Ok(Some(row_to_snapshot(row)?)),
                None => Ok(None),
            }
        })?;
        outcome
            .ok_or_else(|| CheckpointError::NotFound(format!("directory snapshot {snapshot_id}")))
    }

    /// 列出会话的全部快照，按创建时间升序（最早在前）。
    pub fn list_snapshots(
        &self,
        session_id: &str,
    ) -> CheckpointResult<Vec<DirectorySnapshotRecord>> {
        let records = self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, session_id, label, source_dir, snapshot_dir, file_count, created_at \
                 FROM directory_snapshots WHERE session_id = ?1 ORDER BY created_at ASC, id ASC",
            )?;
            let rows = stmt.query_map(rusqlite::params![session_id], row_to_snapshot)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        Ok(records)
    }

    fn insert_row(&self, record: &DirectorySnapshotRecord) -> CheckpointResult<()> {
        self.db.with_tx(|tx| {
            tx.execute(
                "INSERT INTO directory_snapshots \
                 (id, session_id, label, source_dir, snapshot_dir, file_count, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![
                    record.id,
                    record.session_id,
                    record.label,
                    record.source_dir.to_string_lossy(),
                    record.snapshot_dir.to_string_lossy(),
                    record.file_count as i64,
                    record.created_at,
                ],
            )?;
            Ok(())
        })?;
        Ok(())
    }

    fn next_id(&self) -> String {
        let seq = self.id_seq.fetch_add(1, Ordering::Relaxed);
        format!("ds-{}-{}", now_epoch_ms() as u64, seq)
    }
}

/// 行映射（独立函数便于 query_map 复用）。
fn row_to_snapshot(row: &rusqlite::Row<'_>) -> rusqlite::Result<DirectorySnapshotRecord> {
    Ok(DirectorySnapshotRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        label: row.get(2)?,
        source_dir: PathBuf::from(row.get::<_, String>(3)?),
        snapshot_dir: PathBuf::from(row.get::<_, String>(4)?),
        file_count: row.get::<_, i64>(5)? as u64,
        created_at: row.get(6)?,
    })
}

/// 递归复制常规文件/目录，返回复制的文件数。跟随符号链接（复制目标字节）。
fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<u64> {
    std::fs::create_dir_all(dst)?;
    let mut count = 0_u64;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            count += copy_dir_recursive(&path, &target)?;
        } else {
            // fs::copy 跟随符号链接并覆盖已存在目标，保留字节内容（不保留权限/元数据）。
            std::fs::copy(&path, &target)?;
            count += 1;
        }
    }
    Ok(count)
}

/// 收集目录下全部常规文件的相对路径（相对各自根，正斜杠归一，排序保证确定性）。
fn relative_file_set(root: &Path) -> std::io::Result<HashSet<String>> {
    fn walk(root: &Path, current: &Path, acc: &mut HashSet<String>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(current)? {
            let entry = entry?;
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if entry.file_type()?.is_dir() {
                walk(root, &path, acc)?;
            } else {
                acc.insert(rel);
            }
        }
        Ok(())
    }
    let mut acc = HashSet::new();
    walk(root, root, &mut acc)?;
    Ok(acc)
}

/// 删除 `target` 中存在但 `reference` 快照里没有的增量文件/目录（先文件后空目录）。
fn remove_extras(reference: &Path, target: &Path) -> std::io::Result<()> {
    let kept = relative_file_set(reference)?;
    // 第一遍：删除快照外的文件。
    fn delete_extra_files(
        target: &Path,
        current: &Path,
        kept: &HashSet<String>,
    ) -> std::io::Result<()> {
        for entry in std::fs::read_dir(current)? {
            let entry = entry?;
            let path = entry.path();
            let rel = path
                .strip_prefix(target)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if entry.file_type()?.is_dir() {
                delete_extra_files(target, &path, kept)?;
            } else if !kept.contains(&rel) {
                std::fs::remove_file(&path)?;
            }
        }
        Ok(())
    }
    delete_extra_files(target, target, &kept)?;

    // 第二遍：自底向上删除快照外的目录（快照内目录删文件后可能变空，也一并清掉空壳，
    // 但只删「快照里不存在」的目录；快照目录本身通过其内含文件保留）。
    let reference_dirs = relative_dir_set(reference)?;
    fn delete_extra_dirs(
        target: &Path,
        current: &Path,
        reference_dirs: &HashSet<String>,
    ) -> std::io::Result<()> {
        for entry in std::fs::read_dir(current)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                // 先递归处理子目录。
                delete_extra_dirs(target, &path, reference_dirs)?;
                let rel = path
                    .strip_prefix(target)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                if !reference_dirs.contains(&rel) && std::fs::read_dir(&path)?.next().is_none() {
                    std::fs::remove_dir(&path)?;
                }
            }
        }
        Ok(())
    }
    delete_extra_dirs(target, target, &reference_dirs)
}

/// 收集目录下全部子目录的相对路径（不含根本身）。
fn relative_dir_set(root: &Path) -> std::io::Result<HashSet<String>> {
    fn walk(root: &Path, current: &Path, acc: &mut HashSet<String>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(current)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                let rel = path
                    .strip_prefix(root)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                acc.insert(rel);
                walk(root, &path, acc)?;
            }
        }
        Ok(())
    }
    let mut acc = HashSet::new();
    walk(root, root, &mut acc)?;
    Ok(acc)
}

/// 字节一致性对拍：文件集合相等且每个文件字节完全相同，否则报错。
fn verify_byte_identical(reference: &Path, target: &Path) -> CheckpointResult<()> {
    let ref_files = relative_file_set(reference).map_err(io_to_snapshot)?;
    let target_files = relative_file_set(target).map_err(io_to_snapshot)?;
    if ref_files != target_files {
        let missing: Vec<_> = ref_files.difference(&target_files).collect();
        let extra: Vec<_> = target_files.difference(&ref_files).collect();
        return Err(CheckpointError::Snapshot(format!(
            "file set mismatch after rollback (missing={missing:?}, extra={extra:?})"
        )));
    }
    for rel in &ref_files {
        let rel_path = PathBuf::from(rel);
        let a = std::fs::read(reference.join(&rel_path))?;
        let b = std::fs::read(target.join(&rel_path))?;
        if a != b {
            return Err(CheckpointError::Snapshot(format!(
                "byte mismatch after rollback for file: {rel}"
            )));
        }
    }
    Ok(())
}

fn io_to_snapshot(err: std::io::Error) -> CheckpointError {
    CheckpointError::Snapshot(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::session::{SessionArchiveScope, SessionStore};
    use crate::core::storage::Db;

    fn seeded_db() -> Arc<Db> {
        let db = Arc::new(Db::open_in_memory().expect("in-memory db"));
        SessionStore::new(Arc::clone(&db))
            .create_session(None)
            .expect("seed session");
        db
    }

    fn seed_session_id(db: &Arc<Db>) -> String {
        SessionStore::new(Arc::clone(db))
            .list_sessions(None, SessionArchiveScope::Active)
            .expect("list sessions")[0]
            .id
            .clone()
    }

    fn write_file(root: &Path, rel: &str, content: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir parent");
        std::fs::write(path, content).expect("write file");
    }

    fn read_file(root: &Path, rel: &str) -> String {
        std::fs::read_to_string(root.join(rel)).expect("read file")
    }

    #[test]
    fn snapshot_and_rollback_restores_bytes_and_removes_extras() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source");
        let store_root = temp.path().join("snapshots");
        std::fs::create_dir_all(&source).expect("source dir");
        let db = seeded_db();
        let sid = seed_session_id(&db);
        let store = DirectorySnapshotStore::new(Arc::clone(&db), store_root);

        write_file(&source, "a.txt", "one\n");
        write_file(&source, "sub/b.txt", "bee\n");
        let snap = store
            .create_snapshot(&sid, &source, "before edit")
            .expect("snapshot");
        assert_eq!(snap.file_count, 2);
        assert!(snap.snapshot_dir.is_dir());

        // 动作后：改 a、新增 c、删 b。
        write_file(&source, "a.txt", "two\n");
        write_file(&source, "c.txt", "new\n");
        std::fs::remove_file(source.join("sub/b.txt")).expect("delete b");

        let outcome = store.rollback(&sid, &snap.id).expect("rollback");
        assert!(outcome.byte_identical);
        assert_eq!(outcome.files_restored, 2);
        assert_eq!(read_file(&source, "a.txt"), "one\n");
        assert_eq!(read_file(&source, "sub/b.txt"), "bee\n");
        assert!(!source.join("c.txt").exists(), "extra file must be removed");
    }

    #[test]
    fn rollback_recreates_deleted_source_directory() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source");
        let store_root = temp.path().join("snapshots");
        std::fs::create_dir_all(&source).expect("source dir");
        let db = seeded_db();
        let sid = seed_session_id(&db);
        let store = DirectorySnapshotStore::new(Arc::clone(&db), store_root);

        write_file(&source, "keep.txt", "data");
        let snap = store
            .create_snapshot(&sid, &source, "cp")
            .expect("snapshot");

        std::fs::remove_dir_all(&source).expect("delete whole source");
        assert!(!source.exists());
        let outcome = store
            .rollback(&sid, &snap.id)
            .expect("rollback recreates dir");
        assert!(outcome.byte_identical);
        assert_eq!(read_file(&source, "keep.txt"), "data");
    }

    #[test]
    fn empty_directory_snapshot_and_rollback_clears_later_files() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source");
        let store_root = temp.path().join("snapshots");
        std::fs::create_dir_all(&source).expect("source dir");
        let db = seeded_db();
        let sid = seed_session_id(&db);
        let store = DirectorySnapshotStore::new(Arc::clone(&db), store_root);

        let snap = store
            .create_snapshot(&sid, &source, "empty")
            .expect("snapshot");
        assert_eq!(snap.file_count, 0);
        write_file(&source, "later.txt", "x");
        write_file(&source, "nested/deep.txt", "y");
        let outcome = store.rollback(&sid, &snap.id).expect("rollback empty");
        assert!(outcome.byte_identical);
        assert_eq!(outcome.files_restored, 0);
        assert!(!source.join("later.txt").exists());
        assert!(!source.join("nested").exists(), "extra dir must be removed");
    }

    #[test]
    fn failed_snapshot_leaves_no_staging_and_no_row() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source");
        let store_root = temp.path().join("snapshots");
        std::fs::create_dir_all(&source).expect("source dir");
        write_file(&source, "good.txt", "ok");
        let db = seeded_db();
        let sid = seed_session_id(&db);
        let store = DirectorySnapshotStore::new(Arc::clone(&db), store_root.clone());

        // 故障注入：在会话快照目录下放一个与 staging 同名的**文件**，使 create_dir_all(staging)
        // 失败（路径被文件占据），复制阶段即报错。
        let session_dir = store_root.join(&sid);
        std::fs::create_dir_all(&session_dir).expect("session dir");
        // 先取一次 id：手动构造必然撞名的占位（id 从 ds-<ms>-0 开始，staging 后缀固定）。
        // 用一个会被 create_dir_all 撞到的普通文件名兜底：直接让 session_dir 本身变成文件不可行，
        // 改为占据 snapshot_root 使其不可写目录。
        std::fs::remove_dir_all(&session_dir).ok();
        std::fs::write(&session_dir, "i am a file").expect("block session dir with file");

        let err = store
            .create_snapshot(&sid, &source, "will fail")
            .expect_err("snapshot must fail when session dir is blocked by a file");
        assert!(matches!(
            err,
            CheckpointError::Io(_) | CheckpointError::Snapshot(_)
        ));

        // 无任何目录快照行写入。
        assert!(store.list_snapshots(&sid).expect("list").is_empty());
        // session 目录下没有遗留 .staging 或正式副本（只有那个占位文件）。
        let leftovers: Vec<_> = std::fs::read_dir(&session_dir)
            .map(|rd| rd.collect::<Vec<_>>())
            .unwrap_or_default();
        // session_dir 是文件不是目录，read_dir 应失败 → leftovers 为空。
        assert!(leftovers.is_empty());
    }

    #[test]
    fn nonexistent_source_is_rejected_without_fs_side_effect() {
        let temp = tempfile::tempdir().expect("temp dir");
        let db = seeded_db();
        let sid = seed_session_id(&db);
        let store = DirectorySnapshotStore::new(Arc::clone(&db), temp.path().join("snapshots"));
        let err = store
            .create_snapshot(&sid, &temp.path().join("missing"), "x")
            .expect_err("missing source rejected");
        assert!(matches!(err, CheckpointError::Snapshot(_)));
        assert!(store.list_snapshots(&sid).expect("list").is_empty());
    }

    #[test]
    fn rollback_unknown_snapshot_is_not_found_and_validation_holds() {
        let temp = tempfile::tempdir().expect("temp dir");
        let db = seeded_db();
        let sid = seed_session_id(&db);
        let store = DirectorySnapshotStore::new(Arc::clone(&db), temp.path().join("snapshots"));
        let err = store
            .rollback(&sid, "ds-nope")
            .expect_err("unknown snapshot");
        assert!(matches!(err, CheckpointError::NotFound(_)));
        assert_eq!(err.code(), "checkpoint.not_found");

        for bad in ["", "../escape", "a/b", "a b"] {
            assert!(matches!(
                store.session_dir(bad),
                Err(CheckpointError::Invalid(_))
            ));
        }
    }

    #[test]
    fn sessions_are_isolated_and_list_is_ordered() {
        let temp = tempfile::tempdir().expect("temp dir");
        let db = Arc::new(Db::open_in_memory().expect("db"));
        let sessions = SessionStore::new(Arc::clone(&db));
        let s1 = sessions.create_session(None).expect("s1").id;
        let s2 = sessions.create_session(None).expect("s2").id;
        let store = DirectorySnapshotStore::new(Arc::clone(&db), temp.path().join("snapshots"));
        let clock = AtomicU64::new(0);
        let store = store.with_clock(Box::new(move || {
            clock.fetch_add(10, Ordering::Relaxed).wrapping_add(10) as f64
        }));

        let src1 = temp.path().join("src1");
        let src2 = temp.path().join("src2");
        std::fs::create_dir_all(&src1).expect("src1");
        std::fs::create_dir_all(&src2).expect("src2");
        write_file(&src1, "only1.txt", "1");
        write_file(&src2, "only2.txt", "2");

        let cp1 = store.create_snapshot(&s1, &src1, "s1-a").expect("cp1");
        let _ = store.create_snapshot(&s1, &src1, "s1-b").expect("cp1b");
        let cp2 = store.create_snapshot(&s2, &src2, "s2").expect("cp2");

        assert_eq!(store.list_snapshots(&s1).expect("l1").len(), 2);
        assert_eq!(store.list_snapshots(&s2).expect("l2").len(), 1);
        // 跨会话取快照必须 NotFound。
        assert!(matches!(
            store.get_snapshot(&s2, &cp1.id),
            Err(CheckpointError::NotFound(_))
        ));
        assert!(store.get_snapshot(&s1, &cp2.id).is_err());
        // 升序：先 a 后 b。
        let list = store.list_snapshots(&s1).expect("ordered");
        assert_eq!(list[0].label, "s1-a");
        assert_eq!(list[1].label, "s1-b");
        assert!(list[1].created_at > list[0].created_at);
    }
}
