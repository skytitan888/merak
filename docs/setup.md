# Merak 开发环境与联网补齐指南

> 对应 Story：**E1S1 仓库与 workspace 初始化**（M0，估 1 PD）。
> 本文件记录 2026-11-17 在受限沙箱内离线落地的骨架，以及网络恢复后的唯一补齐路径。后续 Story 开工前先过本文第 4 节验收。

## 1. 前置条件（版本以实测为准）

| 工具 | 要求 | 本机实测（2026-11-17） |
|---|---|---|
| Node.js | `>=22.12`（package.json engines 强制） | ✅ v26.13.0 |
| pnpm | `>=10`（packageManager pin 12.14.0） | ✅ 12.14.0 |
| git | 任意现代版本 | ✅ 2.56.0.windows.4 |
| Visual Studio | 2022 Build Tools，含「使用 C++ 的桌面开发」（MSVC + Windows SDK） | ✅ 已检出 |
| WebView2 Runtime | Windows 11 自带即可 | ✅ 157.0.4341.46 |
| **Rust / rustup** | stable，默认 host `x86_64-pc-windows-msvc` | ❌ **未安装（阻塞项 1）** |

## 2. 已离线落地的内容（无需联网部分）

- `git init -b main`，仓库根 `E:\merak002`
- 目录骨架：`src/`（React 功能区 7 个 feature 目录 + tokens + lib/ipc）、`src-tauri/`（core 六模块 + providers/mcp/ipc + tests）、`.toolchain/`、`docs/adr`、`docs/demos`、`research/`
- Rust 侧：根 workspace `Cargo.toml`（resolver 2、workspace package 元数据、workspace lints）、`src-tauri/Cargo.toml`（lib+bin 分离，E1S1 零外部依赖）、`lib.rs`/`main.rs` 冒烟骨架、`rust-toolchain.toml`（pin stable + rustfmt/clippy，不写死 target）
- 前端侧：`package.json`（engines + packageManager pin，React 19 / Vite 7 / TS 5.8 / Tauri 2 插件版本位）、`tsconfig.json`（strict 全开，含 noUncheckedIndexedAccess、exactOptionalPropertyTypes）、`vite.config.ts`（1420 固定端口）、`index.html`、`src/main.tsx`、`src/app/App.tsx`、`src/vite-env.d.ts`
- `.gitignore`（含密钥/保险库明文拦截，供 E3S4 负向测试兜底）、`.npmrc`（engine-strict）

## 3. 网络恢复后的补齐步骤（阻塞解除时按序执行）

### 3.1 安装 Rust（阻塞项 1）

首选官方 rustup（需在沙箱外或放行网络的终端执行）：

```powershell
# 下载 https://win.rustup.rs/x86_64 得到 rustup-init.exe 后：
.\rustup-init.exe -y --profile minimal
# rust-toolchain.toml 会在首次 cargo 调用时自动补装 rustfmt/clippy 与 stable 工具链
rustc --version   # 期望 stable-x86_64-pc-windows-msvc
cargo --version
```

> 不要安装 `x86_64-pc-windows-gnu` 作为默认 target。拆解文档 §2.2 记录的 0xC0000139（Common-Controls v6 SxS manifest 缺失）只在 gnu 测试 target 出现，gnu 分支预案在 E1S5 才落地。

### 3.2 拉取依赖（阻塞项 2）

```powershell
cd E:\merak002
pnpm install        # 前端依赖；.npmrc 已放开 strict-peer，engines 仍强制
cargo check         # E1S1 零外部依赖，应秒过；同时生成 Cargo.lock（需提交）
```

若处于公司代理环境，先配 `pnpm config set registry <内部源>` 与 `[source.crates-io]` 镜像，勿把源地址硬编码进仓库配置。

## 4. E1S1 验收命令（全绿才算 Story 完成）

```powershell
pnpm typecheck      # tsc --noEmit，strict 全量
cargo test          # 当前无测试，至少编译通过
cargo run -p merak  # 期望 stdout: Merak 0.1.0 skeleton OK
git status          # 确认 target/ node_modules/ dist/ 均被忽略
```

## 5. 已知工程坑（拆解文档 §2.2 摘要，E1S5 落地代码）

1. **windows-gnu 测试崩溃 0xC0000139 ENTRYPOINT_NOT_FOUND**：根因是 MinGW 测试二进制缺 Common-Controls v6 SxS manifest（comctl32 v5.82 无 GetWindowSubclass/TaskDialogIndirect），非 ABI/非 WebView2Loader 问题。MSVC 默认 target 不触发；gnu 预案走 `build.rs` 的 `embed_gnu_common_controls_manifest()` + `cargo:rustc-link-arg-tests`，lib harness 还需 env `MERAK_TEST_COMMON_CONTROLS_MANIFEST=1`（cargo 1.99 无 link-arg-benches）。
2. **tempfile 命中仓库 .git 误判**：测试 TMP/TEMP/TMPDIR 必须指向 junction（计划路径 `.toolchain/tmp-junction`，逻辑路径向上无 `.git`），CI 用固定 `TEST_TMPDIR`。

## 6. 下一 Story 衔接

- **E1S2**：引入 `tauri = "2"` 依赖与 `src-tauri/tauri.conf.json`（devUrl 1420、frontendDist ../dist），把 `main.rs` 换成 `merak::run()` 的 Tauri Builder，跑通 `pnpm tauri dev` 空窗口；自定义标题栏留 M1。
- **E1S3**：rustfmt/clippy（`-D warnings` 分级）、ESLint+Prettier、lint-staged pre-commit、commit 规范——本 Story 刻意不含这些配置，避免无网时无法验证 lint 规则。
