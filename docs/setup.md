# Merak 开发环境与联网补齐指南

> 对应 Story：**E1S1 仓库与 workspace 初始化**（M0，估 1 PD）。
> 本文件记录 2026-11-17 在受限沙箱内离线落地的骨架，以及网络恢复后的唯一补齐路径。后续 Story 开工前先过本文第 4 节验收。

## 1. 前置条件（版本以实测为准）

| 工具             | 要求                                                              | 本机实测（2026-11-17，已全部就绪）                         |
| ---------------- | ----------------------------------------------------------------- | ---------------------------------------------------------- |
| Node.js          | `>=22.12`（package.json engines 强制）                            | ✅ v26.13.0                                                |
| pnpm             | `>=10`（packageManager pin 12.14.0）                              | ✅ 12.14.0                                                 |
| git              | 任意现代版本                                                      | ✅ 2.56.0.windows.4                                        |
| Visual Studio    | 2022 Build Tools，含「使用 C++ 的桌面开发」（MSVC + Windows SDK） | ✅ 已检出                                                  |
| WebView2 Runtime | Windows 11 自带即可                                               | ✅ 157.0.4341.46                                           |
| Rust / rustup    | stable，默认 host `x86_64-pc-windows-msvc`                        | ✅ rustc/cargo 1.100.0（含 rustfmt 1.11 / clippy 0.1.100） |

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

**踩坑 3 — cargo 稳定复现「拒绝访问 (os error 5) / os error 299」（2026-11-17 修正：真凶是 360 主动防御，不是 Defender）**：本机装了 360 安全卫士，Defender 被其顶替（`Get-MpComputerStatus` 三项全 False，`Get-MpPreference` 报 0x800106ba）。360 的 `ZhuDongFangYu` 服务按**父进程链**拦截 rustc/cargo 刚生成并拉起的 build-script exe（勒索软件行为启发式），表现为 `could not execute process ...build_script_build (never executed): 拒绝访问 (os error 5)`，偶发 `仅完成部分的 ReadProcessMemory/WriteProcessMemory (os error 299)`。诊断证据链：

- 同一 exe 手动直接执行、或经 `cmd /c` 拉起均 exit 0（无 MOTW、ACL 正常、Defender 关闭），只有 cargo 父进程链被拦；
- `sc.exe query ZhuDongFangYu` 显示 `NOT_STOPPABLE`，非管理员 `sc stop` 报 OpenService FAILED 5；360 自我保护无法从命令行关闭；
- 旧依赖（E1S1 零 Tauri 阶段）的 build script 在 360 学习期已放行，新引入 wry 依赖树（tauri-utils/wry/muda/num-traits/tauri-runtime-wry 等）的 build script 全部被拦；`cargo build --jobs 1` 单线程同样失败，证明与并发无关。

**解决（必须用户在 360 GUI 手动操作，agent 无法代劳，按推荐顺序）**：

1. 打开 360 安全卫士 → 设置 → 信任与阻止（信任区）→ 添加目录，把 **`E:\merak002`（整个仓库，至少 `E:\merak002\target`）与 `C:\Users\<user>\.cargo`** 加入信任区/白名单；
2. 若有「开发者模式 / 编译免打扰」开关（部分版本在 设置 → 安全防护中心 → 开发者模式），一并开启；
3. 临时方案（不推荐长期）：在 360 防护中心临时关闭「主动防御」，构建完成后恢复——风险自负。

CI 不受影响（Linux runner 无 360）。此属机器环境配置，不入仓库；团队新成员 onboarding 文档需引用本节。

> **2026-11-17 20:16 已解除并复验通过**：用户在 360 界面关闭主动防御防护开关后（`ZhuDongFangYu` 进程仍在但不再拦截），`cargo build` 35s 全量通过、`cargo test` 0 失败、merak.exe 13.4MB 正常链接；`pnpm tauri info` 识别 tauri 2.12.6 / wry 0.57.2 / React+Vite / WebView2 157。长期方案仍是加信任区，关机重启后 360 防护可能自动恢复。

**踩坑 4 — Tauri `default-features = false` 导致 E0283 泛型推断失败**：关掉 default 会连 `wry` 运行时一起关掉，`tauri::Builder::default()` 的泛型 `R: Runtime` 没有具体实现锚点，报 `type annotations needed`（即使 closure 参数改成 `_app` 也一样）。必须显式启用 features，本项目固定为 `["wry", "compression", "common-controls-v6", "dynamic-acl", "image-ico", "image-png"]`；其中 `common-controls-v6` 与 ADR-0004 的 manifest 预案对齐。另注意 Tauri 2 的 `App` 无 `platform()` 方法，平台信息用 `std::env::consts::OS/ARCH`。tauri 2.12 已内置 `specta` feature，E3S1 做 IPC 类型生成 spike 时直接在 features 里加 `"specta"` 即可。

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

## 6. 质量门禁（E1S3，2026-11-17 落地，`pnpm lint` 实测全绿）

| 门禁                 | 配置文件                                                                                                                | 命令                                                                             |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| TypeScript strict    | `tsconfig.json`                                                                                                         | `pnpm typecheck`（tsc --noEmit）                                                 |
| ESLint 9 flat config | `eslint.config.js`（src/ 走 recommendedTypeChecked + stylisticTypeChecked + react-hooks；配置脚本走 Node 非类型感知块） | `pnpm exec eslint .`                                                             |
| Prettier             | `.prettierrc.json` / `.prettierignore`（printWidth 100，单引号，LF）                                                    | `pnpm exec prettier . --check`                                                   |
| rustfmt              | `rustfmt.toml`（max_width 100，仅 stable 项）                                                                           | `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`                      |
| Clippy               | `clippy.toml`（msrv 1.85，认知复杂度阈值 35）                                                                           | `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` |

- 一键全量：`pnpm lint`（= `lint:web && lint:rust`，CI 复用同一条命令）；一键格式化：`pnpm format`。
- Git 钩子（Husky 9，`core.hooksPath=.husky/_`，`prepare` 脚本自动安装）：`pre-commit` 跑 lint-staged（`.lintstagedrc.json`，TS 先 prettier 后 eslint --fix --max-warnings=0，Rust 跑 cargo fmt）；`commit-msg` 跑 commitlint（`commitlint.config.js`，Conventional Commits，type 白名单 11 项，规范全文见 `docs/commit-conventions.md`）。
- 实测教训：① 自动修复顺序必须是 **prettier --write 之后不再跑 eslint --fix**，否则 eslint 的 `consistent-type-definitions`（type→interface）改写会留下 prettier 未覆盖的格式差，CI 红；② `rustfmt.toml` 的 `imports_granularity`/`group_imports` 是 nightly-only，stable 上只告警，已移除；③ `missing-errors-doc` 是 clippy lint 不是 `clippy.toml` 字段，写进配置会直接 E0001 未知字段编译失败，M2 收紧时在源码用 `#![warn(clippy::missing_errors_doc)]`；④ ESLint 10 刚发布时 `@eslint/js@10` 与 eslint 9 peer 冲突，本项目锁 eslint 9 系（9.39.5 + @eslint/js 9.39.5 + typescript-eslint 8.73 + react-hooks 7.1.1），升级 ESLint 10 等插件生态跟进。

## 7. 下一 Story 衔接

- **E1S4**：GitHub Actions 复用 `pnpm lint` 单命令做 fmt/clippy/test/tsc/eslint 门禁，Windows runner 出构建 artifact，mac/ubuntu 先 `cargo check` 编译门禁；签名与 release 留占位（需先建 GitHub 远端仓库）。
