# ADR-0004：Rust 默认 MSVC 工具链，gnu 仅作受限预案

- 状态：Accepted（2026-11，依据本机历史排障结论，MEMORY.md critical 条目）
- 相关：`merak-m0-breakdown.md` §2.2、`docs/setup.md` §5、E1S5 测试底座

## 背景

在 windows-gnu target 跑 Tauri 栈测试时出现 `0xC0000139 ENTRYPOINT_NOT_FOUND`。排查确认根因不是 ABI 不兼容、不是 WebView2Loader.dll：MinGW 测试二进制缺 Common-Controls v6 SxS manifest，系统默认加载 comctl32.dll v5.82（仅 119 导出），缺 v6 才有的 `GetWindowSubclass`/`TaskDialogIndirect`，而 Tauri 栈静态导入这两个符号，加载期绑定即崩。MSVC 下 tauri-build 给 app target 注入 manifest，但测试/bench target 没有。

另有伴生坑：tempfile 在工作区内创建临时目录时向上命中仓库 `.git`，导致 non-git 测试误判 `is_repo=true`。

## 决策

1. 默认且唯一 CI target：`x86_64-pc-windows-msvc`（rust-toolchain.toml 不写死 targets，rustup host 默认即 MSVC）。
2. gnu target 不主动安装；需要时在 `src-tauri/build.rs` 实现 `embed_gnu_common_controls_manifest()`：`#[cfg(target_env = "gnu")]` 用 windres 把含 `Microsoft.Windows.Common-Controls` v6 依赖的 manifest 编成 .o，经 `cargo:rustc-link-arg-tests` 注入 tests/ target；MSVC/非 Windows 全 no-op。
3. lib harness（`cargo test --lib`）不被 link-arg-tests 覆盖，需 env `MERAK_TEST_COMMON_CONTROLS_MANIFEST=1` 触发 `cargo:rustc-link-arg`（cargo 1.99 无 `rustc-link-arg-benches`，bench 场景同此开关）。
4. 测试 TMP/TEMP/TMPDIR 统一指向 junction `.toolchain/tmp-junction`（逻辑路径向上无 `.git`，原生 gcc 可穿透写物理目录）；CI 用固定 `TEST_TMPDIR`。
5. 排障工具留在 `.toolchain/`：pe-inspect.mjs、cmp-webview.mjs、check-entrypoints.mjs（纯 Node 解析 PE 导入导出，免 spawn）。

## 后果

- 正面：主力路径避开整个 manifest 问题类；gnu 预案有开关、有文档、默认 no-op，不增加日常构建成本。
- 风险：预案代码在真正启用 gnu 前无法被 CI 验证，启用时必须先补一条 gnu 测试流水线（M1 候选）。
