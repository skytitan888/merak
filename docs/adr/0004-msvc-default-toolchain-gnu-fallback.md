# ADR-0004：Rust 默认 MSVC 工具链，gnu 仅作受限预案

- 状态：Accepted（2026-11，依据本机历史排障结论，MEMORY.md critical 条目）；2026-11-17 E3S1 修订第 3 条（manifest 注入机制实测后重写）
- 相关：`merak-m0-breakdown.md` §2.2、`docs/setup.md` §5、E1S5 测试底座、`src-tauri/build.rs`

## 背景

在 windows-gnu target 跑 Tauri 栈测试时出现 `0xC0000139 ENTRYPOINT_NOT_FOUND`。排查确认根因不是 ABI 不兼容、不是 WebView2Loader.dll：MinGW 测试二进制缺 Common-Controls v6 SxS manifest，系统默认加载 comctl32.dll v5.82（仅 119 导出），缺 v6 才有的 `GetWindowSubclass`/`TaskDialogIndirect`，而 Tauri 栈静态导入这两个符号，加载期绑定即崩。MSVC 下 tauri-build 给 app target 注入 manifest，但测试/bench target 没有。

另有伴生坑：tempfile 在工作区内创建临时目录时向上命中仓库 `.git`，导致 non-git 测试误判 `is_repo=true`。

### E3S1 实测补遗（2026-11-17，MSVC 上同样命中）

在 MSVC 下 `cargo test --lib` 也复现了 0xC0000139——因为 tauri-build 经 tauri-winres 的 `compile()` 只发 `cargo:rustc-link-arg-bins`，资源只进 bin target，lib 单元测试 harness 拿不到。读 tauri-build 2.7.5 / tauri-winres 0.3.7 / embed-resource 3.0.12 源码确认：

- tauri-build 默认模板 `windows-app-manifest.xml` 本身就含 Common-Controls v6 依赖（无其他 DPI/UAC 声明）；
- 自行再嵌一份会与它在 bin target 上撞 RT_MANIFEST ID 1，link 报 CVT1100 重复资源 + LNK1123；
- `tauri-winres::compile_for_everything()` 的文档场景明写"应用 manifest 也必须出现在 test binaries，例如被测代码依赖 Common Controls v6"，底层 `embed_resource::compile_for_everything()` 发全局 `cargo:rustc-link-arg`，覆盖 bin/集成测试/bench/cdylib/lib 单测 harness。

## 决策

1. 默认且唯一 CI target：`x86_64-pc-windows-msvc`（rust-toolchain.toml 不写死 targets，rustup host 默认即 MSVC）。
2. gnu target 不主动安装；启用时复用同一套 embed-resource 机制（见第 3 条），windres 路径由 embed-resource 内部按 target 选择，不另写 `embed_gnu_common_controls_manifest()`。
3. **【2026-11-17 修订，取代原 env 门控方案】** manifest 改为单一来源、覆盖所有 target，落在 `src-tauri/build.rs`：
   - tauri-build 用 `WindowsAttributes::new_without_app_manifest()` 关闭它那份只进 bin 的 manifest（图标/版本资源仍由 tauri-build 生成）；
   - build.rs 在 OUT_DIR 写 `common-controls-v6.manifest`（与 tauri-build 默认模板等价的 v6 dependency）+ 引用它的 `.rc`（`1 24 "..."`，RT_MANIFEST 字面值 24）；
   - 调 `embed_resource::compile_for_everything(rc, NONE).manifest_required().unwrap()`，一份资源进所有可链接 target；
   - 非 Windows 在 `CARGO_CFG_TARGET_OS` 判断处提前返回（embed-resource 本身在非 Windows 也是 no-op）；
   - 不再需要 `MERAK_TEST_COMMON_CONTROLS_MANIFEST` env、不再手写 rc.exe 定位（embed-resource 经注册表/vswhom 自动定位并配 INCLUDE）。`embed-resource = "3"` 列为显式 build-dependency。
4. 测试 TMP/TEMP/TMPDIR 统一指向 junction `.toolchain/tmp-junction`（逻辑路径向上无 `.git`，原生 gcc 可穿透写物理目录）；CI 用固定 `TEST_TMPDIR`。
5. 排障工具留在 `.toolchain/`：pe-inspect.mjs、cmp-webview.mjs、check-entrypoints.mjs（纯 Node 解析 PE 导入导出，免 spawn）。

## 后果

- 正面：主力路径避开整个 manifest 问题类；lib 单测 harness 开箱即带 v6 manifest，无需任何 env；bin/test/bench 只有一份 RT_MANIFEST，无重复资源冲突；rc.exe/INCLUDE 细节全部收敛进 embed-resource。
- 风险：预案（gnu）在真正启用前无法被 CI 验证，启用时必须先补一条 gnu 测试流水线（M1 候选）。
- 历史注记：早期方案（手写 `locate_rc_exe()`、`.manifest` 直传 linker 报 LNK1107、env 门控 `rustc-link-arg`）已在 E3S1 废弃，教训是 link.exe 不接受裸 `.manifest`（只认 COFF/.res）、且 `rustc-link-arg-tests` 不覆盖 lib 单测 harness。
