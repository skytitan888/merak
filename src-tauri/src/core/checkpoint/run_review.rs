// SPDX-License-Identifier: MIT

//! 并行 run 的检查点、diff 审查与独立回滚（M2S11，多 agent 安全边界）。
//!
//! 与 M1S17 [`super::CheckpointStore`]（会话级，键 `session_id`，表 `checkpoints`）平行：
//! - 本仓储键是**并行编排的 run id**，持久化到独立表 `run_checkpoints`（schema v10），
//!   不挂 `sessions` 外键——run 不是聊天会话，生命周期独立（见 ADR-0073）。
//! - worktree 由 M2S8 [`super::RunWorktreeAllocator`] 以 linked working tree 预分配，
//!   路径统一为 `<run_root>/<run_id>`；本仓储只解析该路径做 git 操作，不负责建/删 worktree。
//! - 隔离保证：目录级隔离（每个 run 一棵 worktree）+ run id 白名单（复用
//!   [`super::validate_session_id`]）+ 查询双条件 `id AND run_id`（跨 run 取检查点恒 NotFound），
//!   因此回滚 run A 只动 A 的工作树，run B 的文件与检查点都不受影响。
//! - 字节一致沿用 `git ls-files -s` blob 清单对拍，失败安全：清单不等即报错，不谎报成功。
//! - 零新 Cargo 依赖：git 全走系统 CLI；core 层 tauri 无关，可在 `cargo test`（需 git）端到端测。

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use super::{
    now_epoch_ms, validate_session_id, CheckpointError, CheckpointPayload, CheckpointResult,
    ManifestEntry,
};
use crate::core::storage::Db;

/// run 检查点在 git 固定引用命名空间下的前缀（与会话检查点共用 `refs/merak/`，
/// 但 id 前缀 `rcp-` 区分，引用对象保持可达、防 gc 回收）。
const REF_PREFIX: &str = "refs/merak/";
/// 提交身份（仅 git 元数据，不读全局 config，保证最小环境可提交）。
const GIT_IDENTITY_EMAIL: &str = "merak@local";
const GIT_IDENTITY_NAME: &str = "Merak";

/// `run_checkpoints` 表一行的领域形态。
#[derive(Debug, Clone, PartialEq)]
pub struct RunCheckpointRecord {
    pub id: String,
    pub run_id: String,
    pub label: String,
    /// Unix epoch 毫秒（REAL 列，全仓 f64 时间戳约定）。
    pub created_at: f64,
    pub payload: CheckpointPayload,
}

/// run 回滚结果：带 run 归属与字节对拍确认。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRollbackOutcome {
    pub checkpoint_id: String,
    pub run_id: String,
    /// 对拍的跟踪文件条目数。
    pub tracked_files: usize,
    /// 恒 true 才返回 Ok；清单不一致直接走错误（失败安全）。
    pub byte_identical: bool,
}

/// run 检查点仓储：持数据库句柄、run worktree 托管根与一把进程内 git 串行锁。
pub struct RunCheckpointStore {
    db: Arc<Db>,
    /// 与 [`super::RunWorktreeAllocator`] 的 `run_root` 同一目录；workdir = run_root/<run_id>。
    run_root: PathBuf,
    /// 同进程串行化 git CLI，避免并发 run 的索引/引用竞争；跨 run 靠目录隔离。
    git_lock: Mutex<()>,
    /// 时钟可注入（测试固定值），生产默认系统时间。
    now: Box<dyn Fn() -> f64 + Send + Sync>,
    /// 检查点 id 单调序列（无 uuid 策略，同毫秒不撞）。
    id_seq: AtomicU64,
}

impl std::fmt::Debug for RunCheckpointStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunCheckpointStore")
            .field("run_root", &self.run_root)
            .finish_non_exhaustive()
    }
}

impl RunCheckpointStore {
    /// `run_root` 为各 run linked worktree 的托管父目录（由分配器创建，本仓储不建 worktree）。
    #[must_use]
    pub fn new(db: Arc<Db>, run_root: PathBuf) -> Self {
        Self {
            db,
            run_root,
            git_lock: Mutex::new(()),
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

    /// 校验 run id 并解析其 worktree 目录；校验失败在触盘前拒绝（防路径穿越）。
    fn run_workdir(&self, run_id: &str) -> CheckpointResult<PathBuf> {
        validate_session_id(run_id)?;
        Ok(self.run_root.join(run_id))
    }

    /// 校验 run worktree 已由分配器建好（linked worktree 的 `.git` 是文件而非目录，
    /// 故用 `exists` 而非 `is_dir`）；缺失则失败关闭，不擅自 `git init`（生命周期归分配器）。
    fn ensure_allocated(&self, workdir: &Path) -> CheckpointResult<()> {
        if workdir.join(".git").exists() {
            Ok(())
        } else {
            Err(CheckpointError::NotFound(format!(
                "run worktree not allocated at {}",
                workdir.display()
            )))
        }
    }

    /// 动作前创建 run 检查点：暂存全量 → 写 tree → 提交树 → 固定引用 → 存清单与表行。
    pub fn create_run_checkpoint(
        &self,
        run_id: &str,
        label: impl Into<String>,
    ) -> CheckpointResult<RunCheckpointRecord> {
        let label = label.into();
        if label.trim().is_empty() {
            return Err(CheckpointError::Invalid(
                "checkpoint label must not be empty".into(),
            ));
        }
        let workdir = self.run_workdir(run_id)?;
        self.ensure_allocated(&workdir)?;
        let _guard = self.git_lock.lock().expect("git lock poisoned");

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
                "INSERT INTO run_checkpoints (id, run_id, label, created_at, payload) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![checkpoint_id, run_id, label, created_at, payload_json],
            )?;
            Ok(())
        })?;

        Ok(RunCheckpointRecord {
            id: checkpoint_id,
            run_id: run_id.to_string(),
            label,
            created_at,
            payload,
        })
    }

    /// 生成某 run 检查点与其当前工作树的 unified diff（先暂存当前态再比较两棵树）。
    pub fn diff_run_checkpoint(
        &self,
        run_id: &str,
        checkpoint_id: &str,
    ) -> CheckpointResult<String> {
        let workdir = self.run_workdir(run_id)?;
        self.ensure_allocated(&workdir)?;
        let record = self.get_run_checkpoint(run_id, checkpoint_id)?;
        let _guard = self.git_lock.lock().expect("git lock poisoned");

        self.run_git(&workdir, &["add", "-A"])?;
        let current_tree = self.run_git_trimmed(&workdir, &["write-tree"])?;
        let output = self.run_git(&workdir, &["diff", &record.payload.commit, &current_tree])?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// 回滚指定 run 到其检查点并做字节对拍；只影响该 run 的 worktree，其他 run 不动。
    pub fn rollback_run(
        &self,
        run_id: &str,
        checkpoint_id: &str,
    ) -> CheckpointResult<RunRollbackOutcome> {
        let workdir = self.run_workdir(run_id)?;
        self.ensure_allocated(&workdir)?;
        let record = self.get_run_checkpoint(run_id, checkpoint_id)?;
        let _guard = self.git_lock.lock().expect("git lock poisoned");

        // 跟踪文件还原到快照树，再清掉快照后新增的未跟踪文件/目录。
        self.run_git(&workdir, &["reset", "--hard", &record.payload.commit])?;
        self.run_git(&workdir, &["clean", "-fd"])?;

        let current = self.read_manifest(&workdir)?;
        if current != record.payload.manifest {
            return Err(CheckpointError::Git(format!(
                "run rollback byte-identity check failed for run {run_id} checkpoint \
                 {checkpoint_id}: manifest mismatch after reset"
            )));
        }

        Ok(RunRollbackOutcome {
            checkpoint_id: checkpoint_id.to_string(),
            run_id: run_id.to_string(),
            tracked_files: current.len(),
            byte_identical: true,
        })
    }

    /// 读取单条 run 检查点（双条件校验归属，跨 run id 恒 NotFound，不串数据）。
    pub fn get_run_checkpoint(
        &self,
        run_id: &str,
        checkpoint_id: &str,
    ) -> CheckpointResult<RunCheckpointRecord> {
        validate_session_id(run_id)?;
        let storage_outcome = self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, run_id, label, created_at, payload FROM run_checkpoints \
                 WHERE id = ?1 AND run_id = ?2",
            )?;
            let mut rows = stmt.query(rusqlite::params![checkpoint_id, run_id])?;
            match rows.next()? {
                Some(row) => Ok(Some(row_to_run_record(row)?)),
                None => Ok(None),
            }
        })?;
        match storage_outcome {
            Some(record) => Ok(record),
            None => Err(CheckpointError::NotFound(format!(
                "run checkpoint {checkpoint_id} for run {run_id}"
            ))),
        }
    }

    /// 列出某 run 的全部检查点，按创建时间升序（最早在前）。
    pub fn list_run_checkpoints(&self, run_id: &str) -> CheckpointResult<Vec<RunCheckpointRecord>> {
        validate_session_id(run_id)?;
        let records = self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, run_id, label, created_at, payload FROM run_checkpoints \
                 WHERE run_id = ?1 ORDER BY created_at ASC, id ASC",
            )?;
            let rows = stmt.query_map(rusqlite::params![run_id], row_to_run_record)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        Ok(records)
    }

    /// 解析 `git ls-files -s` 输出为按路径排序的清单。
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

    /// 生成 run 检查点 id（`rcp-` 前缀区别于会话 `cp-`，时间戳+进程内序列，无 uuid）。
    fn next_id(&self) -> String {
        let seq = self.id_seq.fetch_add(1, Ordering::Relaxed);
        format!("rcp-{}-{}", now_epoch_ms() as u64, seq)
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

    /// 跑 git 并取 stdout 去空白（write-tree/commit-tree 等单值输出）。
    fn run_git_trimmed(&self, workdir: &Path, args: &[&str]) -> CheckpointResult<String> {
        let output = self.run_git(workdir, args)?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

/// 行映射（独立函数便于 `query_map` 复用），payload 解析失败归一存储错误。
fn row_to_run_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<RunCheckpointRecord> {
    let payload_json: String = row.get(4)?;
    let payload: CheckpointPayload = serde_json::from_str(&payload_json).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(err))
    })?;
    Ok(RunCheckpointRecord {
        id: row.get(0)?,
        run_id: row.get(1)?,
        label: row.get(2)?,
        created_at: row.get(3)?,
        payload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::storage::Db;

    /// 在 `root/<name>` 建一个强制字节一致配置的独立 git 仓，模拟已分配的 run worktree。
    fn make_run_worktree(root: &Path, name: &str) -> PathBuf {
        let workdir = root.join(name);
        std::fs::create_dir_all(&workdir).expect("mkdir run worktree");
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .arg("-C")
                .arg(&workdir)
                .args(args)
                .output()
                .expect("git spawn");
            assert!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        git(&["init", "-b", "main"]);
        git(&["config", "core.autocrlf", "false"]);
        git(&["config", "core.eol", "lf"]);
        workdir
    }

    fn read_file(workdir: &Path, rel: &str) -> String {
        std::fs::read_to_string(workdir.join(rel)).expect("read tracked file")
    }

    #[test]
    fn create_and_rollback_restores_bytes_and_removes_new_files() {
        let temp = tempfile::tempdir().expect("temp dir");
        let run_root = temp.path().join("runs");
        std::fs::create_dir_all(&run_root).unwrap();
        let db = Arc::new(Db::open_in_memory().expect("in-memory db"));
        let store = RunCheckpointStore::new(Arc::clone(&db), run_root.clone());
        let workdir = make_run_worktree(&run_root, "run-a");

        std::fs::write(workdir.join("a.txt"), "one\n").expect("write a");
        std::fs::create_dir_all(workdir.join("sub")).expect("mkdir sub");
        std::fs::write(workdir.join("sub/b.txt"), "bee\n").expect("write b");
        let cp = store
            .create_run_checkpoint("run-a", "before edit")
            .expect("checkpoint 1");
        assert!(cp.id.starts_with("rcp-"));
        assert_eq!(cp.run_id, "run-a");
        assert_eq!(cp.payload.manifest.len(), 2, "two tracked files");

        // 动作后：改 a、新增 c、删 b。
        std::fs::write(workdir.join("a.txt"), "two\n").expect("overwrite a");
        std::fs::write(workdir.join("c.txt"), "new\n").expect("write c");
        std::fs::remove_file(workdir.join("sub/b.txt")).expect("delete b");

        let outcome = store.rollback_run("run-a", &cp.id).expect("rollback");
        assert!(outcome.byte_identical);
        assert_eq!(outcome.run_id, "run-a");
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
        let run_root = temp.path().join("runs");
        std::fs::create_dir_all(&run_root).unwrap();
        let db = Arc::new(Db::open_in_memory().expect("db"));
        let store = RunCheckpointStore::new(db, run_root.clone());
        let workdir = make_run_worktree(&run_root, "run-d");

        std::fs::write(workdir.join("a.txt"), "one\n").expect("write a");
        let cp = store.create_run_checkpoint("run-d", "base").expect("cp");

        std::fs::write(workdir.join("a.txt"), "two\n").expect("change a");
        std::fs::write(workdir.join("new.txt"), "x\n").expect("add new");
        let diff = store.diff_run_checkpoint("run-d", &cp.id).expect("diff");
        assert!(
            diff.contains("diff --git a/a.txt b/a.txt"),
            "diff header: {diff}"
        );
        assert!(diff.contains("-one"), "removal hunk: {diff}");
        assert!(diff.contains("+two"), "addition hunk: {diff}");
        assert!(diff.contains("new.txt"), "new file in diff: {diff}");
    }

    #[test]
    fn parallel_runs_are_isolated_and_rollback_does_not_touch_other_run() {
        let temp = tempfile::tempdir().expect("temp dir");
        let run_root = temp.path().join("runs");
        std::fs::create_dir_all(&run_root).unwrap();
        let db = Arc::new(Db::open_in_memory().expect("db"));
        let store = RunCheckpointStore::new(Arc::clone(&db), run_root.clone());
        let w_a = make_run_worktree(&run_root, "run-a");
        let w_b = make_run_worktree(&run_root, "run-b");

        std::fs::write(w_a.join("shared.txt"), "A-base\n").expect("a base");
        std::fs::write(w_b.join("shared.txt"), "B-base\n").expect("b base");
        let cp_a = store.create_run_checkpoint("run-a", "a cp").expect("cp a");
        let cp_b = store.create_run_checkpoint("run-b", "b cp").expect("cp b");

        // 两个 run 各自改动。
        std::fs::write(w_a.join("shared.txt"), "A-mutated\n").expect("a mutate");
        std::fs::write(w_b.join("shared.txt"), "B-mutated\n").expect("b mutate");
        std::fs::write(w_a.join("only_a.txt"), "a\n").expect("a only");

        // 只回滚 run A。
        let outcome = store.rollback_run("run-a", &cp_a.id).expect("rollback a");
        assert!(outcome.byte_identical);

        // A 已还原，B 完全不受影响。
        assert_eq!(read_file(&w_a, "shared.txt"), "A-base\n");
        assert!(!w_a.join("only_a.txt").exists(), "A 的新增文件应被 clean");
        assert_eq!(
            read_file(&w_b, "shared.txt"),
            "B-mutated\n",
            "run B worktree 不得被 run A 的回滚触碰"
        );

        // 列表按 run 隔离。
        assert_eq!(
            store.list_run_checkpoints("run-a").expect("list a").len(),
            1
        );
        assert_eq!(
            store.list_run_checkpoints("run-b").expect("list b").len(),
            1
        );
        // 跨 run 取检查点恒 NotFound（双条件 id AND run_id）。
        assert!(matches!(
            store.get_run_checkpoint("run-b", &cp_a.id),
            Err(CheckpointError::NotFound(_))
        ));
        assert!(store.get_run_checkpoint("run-a", &cp_b.id).is_err());
        // B 的检查点仍可独立回滚。
        let outcome_b = store.rollback_run("run-b", &cp_b.id).expect("rollback b");
        assert!(outcome_b.byte_identical);
        assert_eq!(read_file(&w_b, "shared.txt"), "B-base\n");
    }

    #[test]
    fn rollback_unknown_checkpoint_is_not_found() {
        let temp = tempfile::tempdir().expect("temp dir");
        let run_root = temp.path().join("runs");
        std::fs::create_dir_all(&run_root).unwrap();
        let db = Arc::new(Db::open_in_memory().expect("db"));
        let store = RunCheckpointStore::new(db, run_root.clone());
        make_run_worktree(&run_root, "run-x");
        let err = store
            .rollback_run("run-x", "rcp-does-not-exist")
            .unwrap_err();
        assert!(matches!(err, CheckpointError::NotFound(_)));
        assert_eq!(err.code(), "checkpoint.not_found");
    }

    #[test]
    fn invalid_run_id_is_rejected_before_touching_fs() {
        let temp = tempfile::tempdir().expect("temp dir");
        let run_root = temp.path().join("runs");
        let db = Arc::new(Db::open_in_memory().expect("db"));
        let store = RunCheckpointStore::new(db, run_root);
        for bad in ["", "../escape", "a/b", "a\\b", "a b"] {
            assert!(
                matches!(
                    store.create_run_checkpoint(bad, "lbl"),
                    Err(CheckpointError::Invalid(_))
                ),
                "bad run id must be rejected: {bad:?}"
            );
        }
    }

    #[test]
    fn operation_on_unallocated_worktree_is_not_found() {
        let temp = tempfile::tempdir().expect("temp dir");
        let run_root = temp.path().join("runs");
        std::fs::create_dir_all(&run_root).unwrap();
        let db = Arc::new(Db::open_in_memory().expect("db"));
        let store = RunCheckpointStore::new(db, run_root);
        // run-ghost 通过白名单但磁盘无 worktree：失败关闭，不擅自 init。
        let err = store.create_run_checkpoint("run-ghost", "lbl").unwrap_err();
        assert!(matches!(err, CheckpointError::NotFound(_)));
    }

    #[test]
    fn empty_label_is_rejected() {
        let temp = tempfile::tempdir().expect("temp dir");
        let run_root = temp.path().join("runs");
        std::fs::create_dir_all(&run_root).unwrap();
        let db = Arc::new(Db::open_in_memory().expect("db"));
        let store = RunCheckpointStore::new(db, run_root.clone());
        make_run_worktree(&run_root, "run-l");
        assert!(matches!(
            store.create_run_checkpoint("run-l", "   "),
            Err(CheckpointError::Invalid(_))
        ));
    }

    #[test]
    fn checkpoints_persist_and_list_in_creation_order() {
        let temp = tempfile::tempdir().expect("temp dir");
        let run_root = temp.path().join("runs");
        std::fs::create_dir_all(&run_root).unwrap();
        let db = Arc::new(Db::open_in_memory().expect("db"));
        let clock = AtomicU64::new(0);
        let store = RunCheckpointStore::new(Arc::clone(&db), run_root.clone()).with_clock(
            Box::new(move || clock.fetch_add(10, Ordering::Relaxed).wrapping_add(10) as f64),
        );
        let workdir = make_run_worktree(&run_root, "run-p");

        std::fs::write(workdir.join("f.txt"), "v1").expect("v1");
        let first = store
            .create_run_checkpoint("run-p", "first")
            .expect("first");
        std::fs::write(workdir.join("f.txt"), "v2").expect("v2");
        let second = store
            .create_run_checkpoint("run-p", "second")
            .expect("second");

        let list = store.list_run_checkpoints("run-p").expect("list");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, first.id);
        assert_eq!(list[1].id, second.id);
        assert!(list[1].created_at > list[0].created_at);
        // 同库重开一个 store，行仍可读（持久化验证）。
        let reopened = RunCheckpointStore::new(db, run_root);
        assert_eq!(
            reopened
                .list_run_checkpoints("run-p")
                .expect("relist")
                .len(),
            2
        );
    }
}
