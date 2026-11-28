# ADR-0059：跨平台 CI 泄漏守卫修复（Windows-only example 的 no-op main 与短名 temp 夹具）

- 状态：Accepted
- 日期：2026-11-28
- 关联：M1S24 / M1S20 / M1S21 / ADR-0028 / ADR-0041 / ADR-0042；CI 三 job（build 跨平台 cargo check、gnu-check、provider-smoke）

## 背景

M1S26 合并后远端 CI 连续 5 次 failure，而本地（Windows MSVC）全量门禁始终全绿。逐 run 定位到两个互相独立、本地 Windows 无法复现的跨平台/跨环境问题：

1. **非 Windows 平台 example 空 crate（E0601）**。`uia_spike.rs`、`uia_selftest.rs`、`computeruse_demo.rs` 三个 example 原本用 crate 级 `#![cfg(target_os = "windows")]` 实现 ADR-0028 的「非 Windows 置空」意图。但空 example crate 没有任何 `main`，macOS/Ubuntu 的 `cargo check --all-targets` 报 `error[E0601]: main function not found in crate`。`ipc/hotkey.rs` 等库代码本身的 `cfg` 分流是正确的（带 `not(windows)` 桩），不受影响。
2. **GitHub Actions Windows runner 的 8.3 短名 temp 路径**。`mcp::local_backend::tests::read_text_file_enforces_scope_and_size_cap` 在 runner 上 panic：`Local(NotGranted { path: "C:\\Users\\RUNNER~1\\AppData\\Local\\Temp\\..." })`。runner 的 `std::env::temp_dir()` 返回 8.3 短名（`RUNNER~1`），而 `is_physically_contained` 内的 `canonicalize` 解析出长名（`runneradmin`）；夹具用短名路径 grant、再用短名路径请求，物理护栏对拍时短/长形态不一致，按失败关闭拒绝。本地 dev 机 temp 路径本就是长名，故无法复现。同模块基于目录的用例在 runner 上通过，仅该文件用例触发，佐证是短名路径在文件级 canonicalize 形态上的差异，而非生产授权逻辑缺陷。

## 决策

1. **example 改为「双平台根 main + 平台模块」而非 crate 级置空**。三个 example 头部删除 crate 级 `#![cfg(...)]`，把 Windows 主体包进 `#[cfg(windows)] #[allow(unsafe_code)] mod platform { pub fn main() ... }`，文件末尾放一个始终存在的根 `fn main()`：Windows 分支转调 `platform::main()`（失败 `exit(1)`），非 Windows 分支仅 `println!` 一条跳过提示。内部 main 必须 `pub`，否则根 main 跨模块调用报 E0603。这样非 Windows 编译出的是带 no-op main 的合法可执行体，而非空 crate，`cargo check --all-targets` 在三平台一致通过；unsafe 开口仍被 `#[cfg(windows)]` 模块级 `allow(unsafe_code)` 精确约束，非 Windows 零 unsafe。
2. **短名问题只在测试夹具层修复，不动生产双闸门**。`local_backend.rs` 测试模块的 `temp_root()` 在 `create_dir_all` 后追加 `dir.canonicalize().unwrap_or(dir)`，让夹具根目录统一为真实长路径，授权 scope 与所有派生请求 target 始终同形，第二道物理护栏的短/长对拍不再失配。生产代码（`normalize_absolute` 刻意不 canonicalize、`is_physically_contained` 失败关闭）的安全语义完全不变；沙箱等 canonicalize 受限环境回退原始路径，不削弱既有测试可移植性。
3. **CI 跨平台 cargo check 是本地单平台开发的必要互补**。E0601 这类「目标平台条件编译导致的空 crate」与 runner 环境的短名路径，都只有跨平台/真实 runner 才能暴露；本地 Windows 全绿不能替代 mac/Ubuntu check 与 windows full-gate 两条腿。ADR-0004 确立的「默认 MSVC、gnu 按需 CI」之外，常规 build job 的 mac+ubuntu `cargo check` 泄漏守卫必须长期保留。
4. **不为此放宽任何失败关闭路径**。两个问题都按「让测试/夹具适配环境、让 example 在各平台都是合法 crate」处理，没有为了让 CI 变绿而放宽 `is_physically_contained` 的 canonicalize 失败拒绝、也没有给 Windows-only 代码加跨平台桩实现。

## 后果

- 三平台 `cargo check --all-targets` 一致通过；本地 `cargo test --lib` 275 passed、clippy `-D warnings` 净、`fmt --check` 净，无回归。
- example 从此在非 Windows 也产出可编译的占位二进制（运行仅打印跳过提示），体积影响仅限 dev profile 的 example target，不进发布 bundle。
- 短名/长名（8.3）路径差异是 Windows CI 与部分企业镜像的通用环境事实；后续新增涉及 `canonicalize` 物理护栏的文件级测试，夹具应统一先 canonicalize 根目录，或显式声明环境前提并按 `paths_guard` 范式 skip。
- 本次为跨 Story 工程债修复，无独立看板卡；不改变 M1S3/M1S5/M1S26 三张外部依赖卡保持 todo 的状态。
