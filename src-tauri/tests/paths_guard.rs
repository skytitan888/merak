//! E1S5 集成测试约定示例 + tempfile/`.git` 误判守卫的端到端验证。
//!
//! `tests/` 目录放跨模块、需要真实文件系统或子进程的集成测试；纯领域逻辑的单测仍与
//! 被测模块同文件（`#[cfg(test)] mod tests`，见 `core::paths`）。
//!
//! 背景（research/merak-m0-breakdown.md §2.2 第 2 条）：测试临时目录若落在仓库物理路径下，
//! 向上会命中仓库 `.git`，使「需要非 Git 环境」的用例被误判。正解是把临时根放到仓库外——
//! CI 用固定 `TEST_TMPDIR`，本机用 junction（逻辑路径向上无 `.git`）。本用例在**配置好的
//! 仓外临时根**下建目录并断言 `is_repo == false`；当环境前提不满足（未配置 junction/
//! TEST_TMPDIR，或本机安全软件拦截新编译测试 exe 写仓外目录，实测 os error 5）时显式
//! skip 并打印修复指引，而不是误红或给出假绿；CI 的固定 `TEST_TMPDIR` 会执行完整断言。

use merak::core::paths::{is_repo, test_temp_root};
use std::fs;

#[test]
fn temp_dir_under_configured_tmp_is_not_misclassified_as_repo() {
    let root = test_temp_root();

    // 前提 1 不满足：临时根本身处于某 Git 工作树内（开发机 TMP 被重定向进仓内路径）。
    if is_repo(&root) {
        eprintln!(
            "skip: temp root {root:?} is inside a git repo. \
             Set TEST_TMPDIR to an out-of-repo directory (CI does this automatically), \
             or run scripts/setup-temp-junction.ps1 per docs/setup.md §踩坑11."
        );
        return;
    }

    let scratch = root.join(format!(
        "merak-e1s5-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));

    // 前提 2 不满足：仓外目录存在但当前进程无权创建子目录（受限沙箱/安全软件拦截测试 exe）。
    if let Err(error) = fs::create_dir_all(&scratch) {
        eprintln!(
            "skip: cannot create scratch dir {scratch:?} under temp root ({error}); \
             grant write access to TEST_TMPDIR or run in CI where the fixed temp root is writable."
        );
        return;
    }

    // 仓外临时工作目录不应被判成仓库。
    assert!(
        !is_repo(&scratch),
        "scratch temp dir {scratch:?} must not be classified as a git repo"
    );

    // 反向对照：放入 `.git` 后必须立刻识别为仓库，证明守卫确实工作而非恒 false。
    fs::create_dir_all(scratch.join(".git")).expect("create marker .git");
    assert!(
        is_repo(&scratch),
        "a dir containing .git must be detected as repo"
    );

    fs::remove_dir_all(&scratch).ok();
}
