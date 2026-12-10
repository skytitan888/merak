// SPDX-License-Identifier: MIT

//! 并行 run 的 per-agent git worktree 分配（M2S8，多 agent 看板隔离层）。
//!
//! 设计基线（详见 ADR-0070）：
//! - 与 M1S17 的会话检查点不同，这里的目标是**同一个 base 仓库**被多个并行 run 共享，
//!   每个 run 经 `git worktree add` 拿到一棵独立的 linked working tree，分支名与目录名
//!   统一为 `merak-run-<run_id>`，从而在文件系统层做到字节级互不串扰。
//! - 零新 Cargo 依赖：全部走系统 `git` CLI（与 [`super::CheckpointStore`] 同一纪律），
//!   不引入 git2；core 层 tauri 无关，可在普通 `cargo test`（需环境含 git）里端到端测。
//! - **git 是 worktree 存活的唯一事实源**：本分配器不建 SQLite 表、不做 schema 迁移。
//!   进程内只维护一个 [`HashSet`] 存活登记用于幂等/并发去重；进程重启后登记清空，
//!   靠 [`RunWorktreeAllocator::reclaim_orphans`] 对照 `git worktree list --porcelain` 对账，
//!   与 M1S7「孤儿磁盘回收留启动对账」同一纪律。
//! - 字节一致沿用 M1S17 决策：base 仓库初始化即强制 `core.autocrlf=false` +
//!   `core.eol=lf`，linked worktree 继承 common 配置，不受用户全局 git 配置
//!   （Windows 常为 autocrlf=true）影响。
//! - 路径安全：run id 复用 [`super::validate_session_id`] 的白名单（非空
//!   `[A-Za-z0-9_-]`），杜绝 `../` 穿越；run_root 一律建在 base 仓库之外的同级目录，
//!   避免 linked worktree 嵌套进被跟踪树。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use super::{now_epoch_ms, validate_session_id, CheckpointError, CheckpointResult};

/// run 分支与目录名的统一前缀（同时作为孤儿识别标记）。
const RUN_REF_PREFIX: &str = "merak-run-";

/// 一个并行 run 的 worktree 分配结果：分支、工作目录与创建时间。
#[derive(Debug, Clone, PartialEq)]
pub struct RunWorktree {
    /// 调用方传入的 run id（已过白名单）。
    pub run_id: String,
    /// 该 run 独占的分支名 `merak-run-<run_id>`。
    pub branch: String,
    /// linked worktree 的绝对工作目录。
    pub path: PathBuf,
    /// Unix epoch 毫秒（分配时刻，与全仓 f64 时间戳口径一致；list 对账路径下为 0.0）。
    pub created_at: f64,
}

/// 并行 run 的 worktree 分配器：持 base 仓库、run 工作树根与进程内串行锁/存活登记。
///
/// 不持有数据库句柄——worktree 是 OS/git 资源，存活以 git 为准，分配器重启后通过
/// [`RunWorktreeAllocator::reclaim_orphans`] 重建，无需持久化。
pub struct RunWorktreeAllocator {
    /// 被各 run 共享的主仓库（`git worktree add` 的基准，必须已是 git 仓库）。
    base_repo: PathBuf,
    /// 所有 run worktree 的托管父目录（位于 base 仓库之外）。
    run_root: PathBuf,
    /// 同进程串行化 git CLI，避免并发 `worktree add/remove` 踩踏同一 git 管理目录。
    git_lock: Mutex<()>,
    /// 进程内存活 run id 登记；进程重启即空，由 reclaim_orphans 对账。
    live: Mutex<HashSet<String>>,
}

impl std::fmt::Debug for RunWorktreeAllocator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunWorktreeAllocator")
            .field("base_repo", &self.base_repo)
            .field("run_root", &self.run_root)
            .finish_non_exhaustive()
    }
}

impl RunWorktreeAllocator {
    /// 构造分配器并确保 base 仓库可用：不存在则 `git init` 并强制字节一致配置，
    /// run_root 按需创建。base 已存在 `.git` 但不是有效仓库时失败关闭，不静默重建。
    pub fn new(base_repo: PathBuf, run_root: PathBuf) -> CheckpointResult<Self> {
        std::fs::create_dir_all(&base_repo)?;
        if !base_repo.join(".git").exists() {
            run_git(&base_repo, &["init", "-b", "main"])?;
            // 字节一致性的关键：强制关闭换行转换，linked worktree 继承 common 配置。
            run_git(&base_repo, &["config", "core.autocrlf", "false"])?;
            run_git(&base_repo, &["config", "core.eol", "lf"])?;
        } else if !is_git_repository(&base_repo) {
            return Err(CheckpointError::Git(format!(
                "base path contains .git but is not a valid repository: {}",
                base_repo.display()
            )));
        }
        // 防御：run_root 不得落在 base 仓库内部，否则 linked worktree 会嵌套进被跟踪树。
        if run_root.starts_with(&base_repo) {
            return Err(CheckpointError::Invalid(format!(
                "run_root must be outside the base repo: run_root={}, base_repo={}",
                run_root.display(),
                base_repo.display()
            )));
        }
        std::fs::create_dir_all(&run_root)?;
        Ok(Self {
            base_repo,
            run_root,
            git_lock: Mutex::new(()),
            live: Mutex::new(HashSet::new()),
        })
    }

    /// 为一个 run 分配独立 linked worktree，返回其工作目录与分支。
    ///
    /// 幂等：同一 run_id 重复分配返回既有 [`RunWorktree`]，不重复 `worktree add`；
    /// 若磁盘上已有该 worktree 但本进程登记缺失（重启后重认领），同步补登记。
    /// 并发安全由 [`RunWorktreeAllocator::git_lock`] 串行化保证。
    pub fn allocate(&self, run_id: &str) -> CheckpointResult<RunWorktree> {
        validate_session_id(run_id)?;
        let branch = format!("{RUN_REF_PREFIX}{run_id}");
        let path = self.run_root.join(run_id);
        let path_str = path.to_str().ok_or_else(|| {
            CheckpointError::Invalid(format!("non-utf8 worktree path: {}", path.display()))
        })?;

        let _guard = self.git_lock.lock().expect("git lock poisoned");
        let mut live = self.live.lock().expect("live lock poisoned");
        if live.contains(run_id) {
            // 本进程已分配：纯幂等返回。
            return Ok(RunWorktree {
                run_id: run_id.to_string(),
                branch,
                path,
                created_at: now_epoch_ms(),
            });
        }
        if path.join(".git").exists() {
            // 磁盘已存在但登记缺失（重启后重认领）：补登记后幂等返回，不重复 add。
            live.insert(run_id.to_string());
            return Ok(RunWorktree {
                run_id: run_id.to_string(),
                branch,
                path,
                created_at: now_epoch_ms(),
            });
        }

        // 单命令建 worktree + 专属分支：-B 在分支残留（崩溃重试）时重置到 base 当前 HEAD，
        // 不移动 base 的 HEAD（新分支只在新 worktree 检出）。
        run_git(
            &self.base_repo,
            &["worktree", "add", "-B", &branch, path_str],
        )?;

        live.insert(run_id.to_string());
        Ok(RunWorktree {
            run_id: run_id.to_string(),
            branch,
            path,
            created_at: now_epoch_ms(),
        })
    }

    /// 释放一个 run 的 worktree：强制移除工作目录、删除其专属分支、prune 管理元数据，
    /// 并清掉内存登记。释放不存在的 run 视为成功（幂等），不报错。
    pub fn release(&self, run_id: &str) -> CheckpointResult<()> {
        validate_session_id(run_id)?;
        let branch = format!("{RUN_REF_PREFIX}{run_id}");
        let path = self.run_root.join(run_id);
        let path_str = path.to_str().ok_or_else(|| {
            CheckpointError::Invalid(format!("non-utf8 worktree path: {}", path.display()))
        })?;

        let _guard = self.git_lock.lock().expect("git lock poisoned");
        if path.join(".git").exists() {
            // --force：run 可能留有未提交改动，回收以 run 为单位整体丢弃（回滚由检查点链负责）。
            run_git(
                &self.base_repo,
                &["worktree", "remove", "--force", path_str],
            )?;
        }
        // 分支删除失败（已不存在）不致命：-D 尽力清理，记录后交给 prune 兜底。
        if let Err(err) = run_git(&self.base_repo, &["branch", "-D", &branch]) {
            tracing::warn!(error = %err, run_id = %run_id, "run branch cleanup skipped");
        }
        run_git(&self.base_repo, &["worktree", "prune"])?;
        self.live.lock().expect("live lock poisoned").remove(run_id);
        Ok(())
    }

    /// 列出当前由 git 登记的全部 run worktree（`merak-run-` 前缀），按路径排序保证确定性。
    pub fn list_run_worktrees(&self) -> CheckpointResult<Vec<RunWorktree>> {
        let _guard = self.git_lock.lock().expect("git lock poisoned");
        let porcelain = run_git_trimmed(&self.base_repo, &["worktree", "list", "--porcelain"])?;
        Ok(parse_worktree_porcelain(&porcelain, &self.run_root))
    }

    /// 启动对账：回收磁盘上仍登记于 git、但本进程内存活表已不认识的 run worktree。
    ///
    /// 用于进程重启后清理上次崩溃残留。返回被回收的 run id 列表（已排序）。
    /// 当前存活登记内的 run 一律保留，绝不误删正在运行的 worktree。
    pub fn reclaim_orphans(&self) -> CheckpointResult<Vec<String>> {
        let on_disk = self.list_run_worktrees()?;
        // 克隆存活表后锁随即释放；release 内部会再取 git/live 锁，不跨调用持锁避免自死锁。
        let live = self.live.lock().expect("live lock poisoned").clone();
        let mut reclaimed = Vec::new();
        for wt in on_disk {
            if !live.contains(&wt.run_id) {
                self.release(&wt.run_id)?;
                reclaimed.push(wt.run_id);
            }
        }
        reclaimed.sort();
        Ok(reclaimed)
    }
}

/// `git rev-parse --is-inside-work-tree` 判定路径是否为有效 git 工作树。
fn is_git_repository(path: &Path) -> bool {
    run_git_trimmed(path, &["rev-parse", "--is-inside-work-tree"])
        .map(|v| v == "true")
        .unwrap_or(false)
}

/// 解析 `git worktree list --porcelain`，只保留位于 run_root 下、且分支名带 run 前缀的条目。
fn parse_worktree_porcelain(porcelain: &str, run_root: &Path) -> Vec<RunWorktree> {
    let mut out = Vec::new();
    for block in porcelain.split("\n\n") {
        let mut worktree_path: Option<PathBuf> = None;
        let mut branch: Option<String> = None;
        for line in block.lines() {
            if let Some(rest) = line.strip_prefix("worktree ") {
                worktree_path = Some(PathBuf::from(rest.trim()));
            } else if let Some(rest) = line.strip_prefix("branch ") {
                // branch 行形如 "branch refs/heads/merak-run-<id>"，取短名。
                branch = Some(
                    rest.trim()
                        .rsplit('/')
                        .next()
                        .unwrap_or_default()
                        .to_string(),
                );
            }
        }
        let (Some(path), Some(branch)) = (worktree_path, branch) else {
            // 主 worktree 或 detached 条目：无 branch 行或不在 run_root，跳过。
            continue;
        };
        // 只认领 run_root 之内、分支名符合 merak-run- 前缀的 worktree。
        if !path.starts_with(run_root) || !branch.starts_with(RUN_REF_PREFIX) {
            continue;
        }
        let run_id = branch[RUN_REF_PREFIX.len()..].to_string();
        out.push(RunWorktree {
            run_id,
            branch,
            path,
            created_at: 0.0,
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// 跑 git 子进程并返回完整输出；非零退出归一为 [`CheckpointError::Git`]（模块级自由函数）。
fn run_git(workdir: &Path, args: &[&str]) -> CheckpointResult<std::process::Output> {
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

/// 跑 git 并取 stdout 去空白（用于单值输出）。
fn run_git_trimmed(workdir: &Path, args: &[&str]) -> CheckpointResult<String> {
    let output = run_git(workdir, args)?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 在临时目录造一个带初始提交的 base 仓库（worktree add 需要至少一个 commit）。
    fn seeded_base(temp: &Path) -> PathBuf {
        let base = temp.join("base");
        std::fs::create_dir_all(&base).expect("mkdir base");
        run_git(&base, &["init", "-b", "main"]).expect("git init");
        run_git(&base, &["config", "user.email", "merak@local"]).expect("email");
        run_git(&base, &["config", "user.name", "Merak"]).expect("name");
        run_git(&base, &["config", "core.autocrlf", "false"]).expect("autocrlf");
        std::fs::write(base.join("README.md"), "# base\n").expect("seed file");
        run_git(&base, &["add", "-A"]).expect("add");
        run_git(&base, &["commit", "-m", "init"]).expect("commit");
        base
    }

    fn allocator_for(temp: &Path) -> RunWorktreeAllocator {
        let base = seeded_base(temp);
        let run_root = temp.join("runs");
        RunWorktreeAllocator::new(base, run_root).expect("allocator")
    }

    #[test]
    fn allocate_gives_each_run_isolated_worktree_and_branch() {
        let temp = tempfile::tempdir().expect("temp");
        let alloc = allocator_for(temp.path());

        let a = alloc.allocate("run_a").expect("allocate a");
        let b = alloc.allocate("run_b").expect("allocate b");

        // 目录与分支互不相同，且都在 run_root 下、带统一前缀。
        assert_ne!(a.path, b.path);
        assert_eq!(a.branch, "merak-run-run_a");
        assert_eq!(b.branch, "merak-run-run_b");
        assert!(a.path.join(".git").exists());
        assert!(b.path.join(".git").exists());

        // 字节级隔离：在 a 写文件，b 看不到。
        std::fs::write(a.path.join("only_a.txt"), "from-a").expect("write in a");
        assert!(a.path.join("only_a.txt").exists());
        assert!(
            !b.path.join("only_a.txt").exists(),
            "run b must not see run a's file"
        );

        // git 登记的 run worktree 恰好两个。
        let listed = alloc.list_run_worktrees().expect("list");
        assert_eq!(listed.len(), 2);
        let ids: Vec<&str> = listed.iter().map(|w| w.run_id.as_str()).collect();
        assert!(ids.contains(&"run_a"));
        assert!(ids.contains(&"run_b"));
    }

    #[test]
    fn allocate_is_idempotent_for_same_run_id() {
        let temp = tempfile::tempdir().expect("temp");
        let alloc = allocator_for(temp.path());

        let first = alloc.allocate("dup").expect("first");
        let second = alloc.allocate("dup").expect("second must be idempotent");
        assert_eq!(first.path, second.path);
        assert_eq!(first.branch, second.branch);
        assert_eq!(alloc.list_run_worktrees().expect("list").len(), 1);
    }

    #[test]
    fn invalid_run_id_is_rejected_without_touching_disk() {
        let temp = tempfile::tempdir().expect("temp");
        let alloc = allocator_for(temp.path());
        for bad in ["", "../escape", "a/b", "a b", "dot.name", "emoji😀"] {
            let err = alloc
                .allocate(bad)
                .expect_err(&format!("run id {bad:?} must be rejected"));
            assert!(matches!(err, CheckpointError::Invalid(_)), "for {bad}");
        }
        // 没有任何 worktree 被创建。
        assert!(alloc.list_run_worktrees().expect("list").is_empty());
    }

    #[test]
    fn release_removes_worktree_branch_and_is_idempotent() {
        let temp = tempfile::tempdir().expect("temp");
        let alloc = allocator_for(temp.path());
        let wt = alloc.allocate("ephemeral").expect("allocate");
        assert!(wt.path.exists());

        alloc.release("ephemeral").expect("release");
        assert!(!wt.path.exists(), "worktree dir must be removed");
        // 再释放一次不报错（幂等）。
        alloc
            .release("ephemeral")
            .expect("double release is a no-op");

        assert!(alloc.list_run_worktrees().expect("list").is_empty());
        // 专属分支也应已删除（子模块可直接读私有字段 base_repo）。
        let branches = run_git_trimmed(&alloc.base_repo, &["branch", "--list"]).unwrap_or_default();
        assert!(!branches.contains("merak-run-ephemeral"));
    }

    #[test]
    fn reclaim_orphans_keeps_live_and_reaps_unknown() {
        let temp = tempfile::tempdir().expect("temp");
        let base = seeded_base(temp.path());
        let run_root = temp.path().join("runs");
        // 第一个分配器实例：分配两个 run，随后 drop（模拟进程退出，内存登记丢失）。
        {
            let first = RunWorktreeAllocator::new(base.clone(), run_root.clone()).expect("a1");
            first.allocate("keep").expect("keep alloc");
            first.allocate("orphan").expect("orphan alloc");
        }
        // 新实例：内存登记为空，但 git 仍登记两个 worktree。
        let second = RunWorktreeAllocator::new(base.clone(), run_root.clone()).expect("a2");
        assert_eq!(second.list_run_worktrees().expect("list").len(), 2);

        // 重新认领 keep 为当前存活（磁盘已存在 → 补登记），orphan 不认识 → 对账只回收 orphan。
        second
            .allocate("keep")
            .expect("re-adopt keep (idempotent on disk)");
        let reaped = second.reclaim_orphans().expect("reclaim");
        assert_eq!(reaped, vec!["orphan".to_string()]);

        let remaining: Vec<String> = second
            .list_run_worktrees()
            .expect("list after reclaim")
            .into_iter()
            .map(|w| w.run_id)
            .collect();
        assert_eq!(remaining, vec!["keep".to_string()]);
    }

    #[test]
    fn run_root_inside_base_repo_is_rejected() {
        let temp = tempfile::tempdir().expect("temp");
        let base = seeded_base(temp.path());
        let nested = base.join("nested-runs");
        let err = RunWorktreeAllocator::new(base, nested).expect_err("nested run_root rejected");
        assert!(matches!(err, CheckpointError::Invalid(_)));
    }
}
