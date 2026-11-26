// SPDX-License-Identifier: MIT

//! 文件系统路径守卫（E1S5）。
//!
//! 只放与 Tauri/IPC 无关的纯路径判定，供测试基建与后续「工作区根定位」复用。
//! 当前唯一职责是 [`is_repo`]：判定一个路径是否处于某个 Git 工作树内——
//! 这条守卫的直接动因是 §2.2 工程教训：测试临时目录若落在仓库物理路径下，
//! `tempfile` 向上会命中仓库 `.git`，使「需要非 Git 环境」的用例被误判。
//! 配合 `.toolchain/tmp-junction`（逻辑路径向上无 `.git`）或 CI 的固定 `TEST_TMPDIR`
//! 即可让临时目录稳定返回 `false`。

use std::path::{Path, PathBuf};

/// Git 工作树根上的标志文件名/目录名。worktree 与普通仓库都以 `.git` 为锚。
const GIT_MARKER: &str = ".git";

///
/// 从 `start` 起逐级向上查找 `.git`，找到即视为处于 Git 工作树内。
///
/// 判定规则：
/// - `start` 本身或其任一祖先目录存在 `.git`（文件或目录，worktree 的 `.git` 是文件）→ `true`；
/// - 走到文件系统根仍未发现 → `false`；
/// - 路径无法规范化（如空路径）→ `false`，守卫宁可漏报也不 panic。
///
/// 不跟随符号链接/ junction 解析：按调用方给出的**逻辑路径**逐级探测，
/// 这正是 junction 方案能让同一物理目录在逻辑路径上「看不到 `.git`」的前提。
pub fn is_repo(start: &Path) -> bool {
    // canonicalize 会解析 junction/符号链接到物理路径，反而破坏 junction 隔离意图，
    // 因此这里只用 Path::parent 做纯词法向上，不触碰文件系统元数据以外的链接信息。
    let mut current: Option<&Path> = Some(start);
    while let Some(dir) = current {
        if dir.join(GIT_MARKER).exists() {
            return true;
        }
        current = dir.parent();
    }
    false
}

/// 解析测试临时根目录（CI 优先，本机回退系统 TEMP）。
///
/// - 设了 `TEST_TMPDIR` 且非空就用它（CI 固定值，保证不在仓库内）；
/// - 否则回退 `std::env::temp_dir()`，本机由 `.cargo/config.toml` 注入的 TMP 已重定向。
///
/// 返回的路径仅做词法拼接，不要求此刻存在——调用方建目录时才需要可写性。
pub fn test_temp_root() -> PathBuf {
    if let Ok(custom) = std::env::var("TEST_TMPDIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    std::env::temp_dir()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// 在临时目录里造一个最小「仓库」：根放 `.git` 目录，下层再放嵌套工作目录。
    fn make_fake_repo(root: &Path) {
        fs::create_dir_all(root.join(".git")).expect("create .git dir");
        fs::create_dir_all(root.join("work/nested")).expect("create nested work dir");
    }

    #[test]
    fn repo_root_and_nested_dirs_are_detected() {
        let temp = tempfile::tempdir().expect("temp dir");
        let repo = temp.path().join("fake-repo");
        make_fake_repo(&repo);

        assert!(is_repo(&repo));
        assert!(is_repo(&repo.join("work")));
        assert!(is_repo(&repo.join("work/nested")));
    }

    #[test]
    fn plain_temp_dir_without_git_marker_is_not_a_repo() {
        let temp = tempfile::tempdir().expect("temp dir");
        // 本机 TMP 可能被重定向进仓库（.toolchain/tmp-junction 折中方案），此时 tempdir 的
        // 根本身就在某 Git 工作树内，负向断言无意义——按集成测试同一判据诚实 skip，
        // CI（TEST_TMPDIR 在仓库外）与配好仓外 TMP 的本机仍会完整执行。
        if is_repo(temp.path()) {
            eprintln!(
                "skip: ambient TMP {:?} is inside a repo; set TEST_TMPDIR outside the repo",
                temp.path()
            );
            return;
        }
        let scratch = temp.path().join("scratch/leaf");
        fs::create_dir_all(&scratch).expect("create scratch");
        // 关键守卫：临时目录向上不应误判为仓库（junction/TEST_TMPDIR 方案的验收点）。
        assert!(!is_repo(&scratch));
        assert!(!is_repo(temp.path()));
    }

    #[test]
    fn git_worktree_style_dotgit_file_is_also_recognized() {
        let temp = tempfile::tempdir().expect("temp dir");
        let worktree = temp.path().join("linked-worktree");
        fs::create_dir_all(&worktree).expect("create worktree dir");
        // git linked worktree 的 .git 是一个指向主仓库 gitdir 的普通文件。
        fs::write(worktree.join(".git"), "gitdir: /repo/.git/worktrees/linked")
            .expect("write .git");
        assert!(is_repo(&worktree));
    }

    #[test]
    fn test_temp_root_prefers_test_tmpdir_env() {
        // SAFETY: 单测内串行读写进程环境变量；cargo 默认每测试文件独立进程，本模块内无并行 env 依赖。
        let previous = std::env::var("TEST_TMPDIR").ok();
        std::env::set_var("TEST_TMPDIR", "/custom/ci/tmp");
        assert_eq!(test_temp_root(), PathBuf::from("/custom/ci/tmp"));

        std::env::set_var("TEST_TMPDIR", "   ");
        // 空白值被视为未设置，回退系统 TEMP（不与自定义值相等即可证明回退发生）。
        assert_ne!(test_temp_root(), PathBuf::from("/custom/ci/tmp"));

        match previous {
            Some(value) => std::env::set_var("TEST_TMPDIR", value),
            None => std::env::remove_var("TEST_TMPDIR"),
        }
    }
}
