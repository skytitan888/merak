# Merak 开发环境与联网补齐指南

> 对应 Story：**E1S1 仓库与 workspace 初始化**（M0，估 1 PD）。
> 本文件记录 2026-11-17 在受限沙箱内离线落地的骨架，以及网络恢复后的唯一补齐路径。后续 Story 开工前先过本文第 4 节验收。

## 1. 前置条件（版本以实测为准）

| 工具 | 要求 | 本机实测（2026-11-17，已全部就绪） |
|---|---|---|
| Node.js | `>=22.12`（package.json engines 强制） | ✅ v26.13.0 |
| pnpm | `>=10`（packageManager pin 12.14.0） | ✅ 12.14.0 |
| git | 任意现代版本 | ✅ 2.56.0.windows.4 |
| Visual Studio | 2022 Build Tools，含「使用 C++ 的桌面开发」（MSVC + Windows SDK） | ✅ 已检出 |
| WebView2 Runtime | Windows 11 自带即可 | ✅ 157.0.4341.46 |
| Rust / rustup | stable，默认 host `x86_64-pc-windows-msvc` | ✅ rustc/cargo 1.100.0（含 rustfmt 1.11 / clippy 0.1.100） |

## 2. 已离线落地的内容（无需联网部分）

- `git init -b main`，仓库根 `E:\merak002`
- 目录骨架：`src/`（React 功能区 7 个 feature 目录 + tokens + lib/ipc）、`src-tauri/`（core 六模块 + providers/mcp/ipc + tests）、`.toolchain/`、`docs/adr`、`docs/demos`、`research/`
- Rust 侧：根 workspace `Cargo.toml`（resolver 2、workspace package 元数据、workspace lints）、`src-tauri/Cargo.toml`（lib+bin 分离，E1S1 零外部依赖）、`lib.rs`/`main.rs` 冒烟骨架、`rust-toolchain.toml`（pin stable + rustfmt/clippy，不写死 target）
- 前端侧：`package.json`（engines + packageManager pin，React 19 / Vite 7 / TS 5.8 / Tauri 2 插件版本位）、`tsconfig.json`（strict 全开，含 noUncheckedIndexedAccess、exactOptionalPropertyTypes）、`vite.config.ts`（1420 固定端口）、`index.html`、`src/main.tsx`、`src/app/App.tsx`、`src/vite-env.d.ts`
- `.gitignore`（含密钥/保险库明文拦截，供 E3S4 负向测试兜底）、`.npmrc`（engine-strict）

## 3. 联网补齐步骤（2026-11-17 已在本机跑通，记录实测踩坑）

### 3.1 安装 Rust（已完成）

```powershell
# 下载 https://win.rustup.rs/x86_64 得到 rustup-init.exe 后：
.\rustup-init.exe -y --profile minimal --default-host x86_64-pc-windows-msvc --default-toolchain stable
# rust-toolchain.toml 在首次 cargo 调用时自动补装 rustfmt/clippy（实测补到 rustfmt 1.11 / clippy 0.1.100）
```

**踩坑 1 — 死代理导致 rustup tunnel error（10061 积极拒绝）**：宿主环境注入了进程变量 `HTTPS_PROXY/HTTP_PROXY=http://127.0.0.1:7890`（Clash 端口，但代理软件未运行，端口无监听）。PowerShell 的 IWR 走 WinINET（系统代理 ProxyEnable=0 → 直连）所以能下载，rustup/reqwest 读环境变量 → 撞死代理。解法是在执行安装与 cargo/pnpm 命令的同一进程内先清掉：

```powershell
foreach ($n in 'HTTPS_PROXY','HTTP_PROXY','https_proxy','http_proxy','ALL_PROXY','all_proxy') { Remove-Item "Env:$n" -ErrorAction SilentlyContinue }
```

新 pwsh 进程 PATH 不含 cargo，需先 `$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"`（重启终端可永久生效）。

> 不要安装 `x86_64-pc-windows-gnu` 作为默认 target。拆解文档 §2.2 记录的 0xC0000139（Common-Controls v6 SxS manifest 缺失）只在 gnu 测试 target 出现，gnu 分支预案在 E1S5 才落地。

### 3.2 拉取依赖（已完成）

```powershell
cd E:\merak002
pnpm install        # 72+ 包；store 落在 E:\.pnpm-store（跨盘硬链接限制，非错误）
cargo check         # E1S1 零外部依赖秒过；Cargo.lock 需提交
```

**踩坑 2 — pnpm 12 拦截 esbuild 构建脚本（ERR_PNPM_IGNORED_BUILDS）**：pnpm 12 默认禁止依赖的 postinstall。Vite 依赖 esbuild 的平台二进制，需审批。package.json 的 `"pnpm"` 字段在 pnpm 12 已**不再读取**，新位置是根目录 `pnpm-workspace.yaml`，且 approve-builds 会把键规范化为 `allowBuilds` 映射（不是文档里的 `onlyBuiltDependencies` 列表）：

```yaml
# pnpm-workspace.yaml（已入库）
allowBuilds:
  esbuild: true
```

等价命令 `pnpm approve-builds esbuild -y`。审批后干净重装 exit 0。另需 `@types/node`（实测 ^26.6.6）否则 vite.config.ts 的 `process.env` 报 TS2580。

**踩坑 3 — cargo 偶发「拒绝访问 (os error 5)」**：Windows Defender 实时扫描会短暂锁定刚生成的 target 下 exe，导致 build script/run 首次执行失败；文件本身无占用（独占打开测试通过）、无残留进程，数秒后重试即过。CI 不受影响（Linux runner）；本机若频繁复现，可把仓库目录加入 Defender 排除项（需管理员，属环境配置不入仓库）。

若处于公司代理环境，先配 `pnpm config set registry <内部源>` 与 `[source.crates-io]` 镜像，勿把源地址硬编码进仓库配置。

## 4. E1S1 验收命令（2026-11-17 本机实测全绿）

```powershell
pnpm install        # exit 0（allowBuilds 批准后）
pnpm typecheck      # tsc --noEmit，strict 全量，exit 0
pnpm build          # vite 生产构建，32 模块，dist 产出，exit 0
cargo check         # exit 0
cargo test          # lib/bin/doc-tests 三组 0 用例全 ok（骨架阶段）
cargo run -p merak  # stdout: Merak 0.1.0 skeleton OK，exit 0
git status          # target/ node_modules/ dist/ 均被忽略
```

E2S1 运行时验收（网络恢复后补做）：`pnpm dev` 访问 `#/style-guide`，验证深色默认、浅色切换、系统偏好跟随、reduced-motion 归零四项。

## 5. 已知工程坑（拆解文档 §2.2 摘要，E1S5 落地代码）

1. **windows-gnu 测试崩溃 0xC0000139 ENTRYPOINT_NOT_FOUND**：根因是 MinGW 测试二进制缺 Common-Controls v6 SxS manifest（comctl32 v5.82 无 GetWindowSubclass/TaskDialogIndirect），非 ABI/非 WebView2Loader 问题。MSVC 默认 target 不触发；gnu 预案走 `build.rs` 的 `embed_gnu_common_controls_manifest()` + `cargo:rustc-link-arg-tests`，lib harness 还需 env `MERAK_TEST_COMMON_CONTROLS_MANIFEST=1`（cargo 1.99 无 link-arg-benches）。
2. **tempfile 命中仓库 .git 误判**：测试 TMP/TEMP/TMPDIR 必须指向 junction（计划路径 `.toolchain/tmp-junction`，逻辑路径向上无 `.git`），CI 用固定 `TEST_TMPDIR`。

## 6. 下一 Story 衔接

- **E1S2**：引入 `tauri = "2"` 依赖与 `src-tauri/tauri.conf.json`（devUrl 1420、frontendDist ../dist），把 `main.rs` 换成 `merak::run()` 的 Tauri Builder，跑通 `pnpm tauri dev` 空窗口；自定义标题栏留 M1。
- **E1S3**：rustfmt/clippy（`-D warnings` 分级）、ESLint+Prettier、lint-staged pre-commit、commit 规范——本 Story 刻意不含这些配置，避免无网时无法验证 lint 规则。
