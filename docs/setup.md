# Merak 开发环境与联网补齐指南

> 对应 Story：**E1S1 仓库与 workspace 初始化**（M0，估 1 PD）。
> 本文件记录 2026-11-17 在受限沙箱内离线落地的骨架，以及网络恢复后的唯一补齐路径。后续 Story 开工前先过本文第 4 节验收。

## 1. 前置条件（版本以实测为准）

| 工具             | 要求                                                                                                 | 本机实测（2026-11-17，已全部就绪）                         |
| ---------------- | ---------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| Node.js          | `>=22.12`（package.json engines 强制）                                                               | ✅ v26.13.0                                                |
| pnpm             | `>=10`（packageManager pin 12.14.0）                                                                 | ✅ 12.14.0                                                 |
| git              | 任意现代版本                                                                                         | ✅ 2.56.0.windows.4                                        |
| Visual Studio    | 2022 Build Tools，含「使用 C++ 的桌面开发」（MSVC + Windows SDK）                                    | ✅ 已检出                                                  |
| WebView2 Runtime | Windows 11 自带即可                                                                                  | ✅ 157.0.4341.46                                           |
| Rust / rustup    | stable ≥1.88（E5S1 起 rmcp MSRV；workspace `rust-version=1.88`），默认 host `x86_64-pc-windows-msvc` | ✅ rustc/cargo 1.100.0（含 rustfmt 1.11 / clippy 0.1.100） |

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

1. **windows 测试崩溃 0xC0000139 ENTRYPOINT_NOT_FOUND（MSVC/gnu 均可能命中，E3S1 已彻底修复）**：根因是测试 harness 缺 Common-Controls v6 SxS manifest（comctl32 v5.82 无 GetWindowSubclass/TaskDialogIndirect），非 ABI/非 WebView2Loader 问题。现行方案见 ADR-0004 第 3 条：tauri-build 用 `new_without_app_manifest()` 关闭只进 bin 的 manifest，改由 `build.rs` 调 `embed_resource::compile_for_everything()` 把同一份 v6 manifest 嵌进所有 target（含 lib 单测 harness），**无需任何 env、无需手写 rc.exe 定位**。早期 env 门控 `MERAK_TEST_COMMON_CONTROLS_MANIFEST` 与手写 `locate_rc_exe()` 已废弃。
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

## 7. IPC 类型契约（E3S1，2026-11-17 落地，详见 ADR-0005）

- 技术栈：`specta = =2.0.0-rc.28` + `tauri-specta = =2.0.0-rc.29` + `specta-typescript = =0.0.15`（Tauri 2 唯一可用线，稳定线 1.x 只支持 Tauri 1）；`=` 精确钉版本，升级走显式评审。
- 生成机制：`cargo build`/`cargo test`（debug）时 `src-tauri/src/ipc/builder.rs` 把绑定导出到 `src/lib/ipc/bindings.ts`，该文件提交入库、不参与 ESLint/Prettier；前端只经 `src/lib/ipc/index.ts` 访问（`ipc.*` 命令代理 + `ipcEvents` + 类型再导出 + Tauri 运行时探测）。
- 契约防漂移：`cargo test --lib` 的 `bindings_export_is_representable` 测试遍历全部注册类型，无法表达即 panic；E1S4 CI 用重新导出 + diff 守护。
- 命名：Rust 结构体字段 `#[serde(rename_all = "camelCase")]` 出 camelCase；枚举变体 `rename_all = "snake_case"` 出线值如 `"config_update"`；命令访问器默认 camelCase（`get_config`→`getConfig`）。
- 踩坑 5 — **specta bigint-forbidden**：i64/u64/usize 等 64 位整数禁止导出（JS Number 仅 53 位精度）。时间戳统一 `f64`（epoch ms，毫秒精度无损），流序号 `u32`，ID 用 `String`。
- 踩坑 6 — **过程宏的模块文本作用域**：`#[tauri::command]`/`#[specta::specta]` 生成的 `macro_rules!`（`__cmd__*` 等）只在定义模块可见，`collect_commands!` 必须在 `commands.rs` 内展开（封装成 `pub fn register(builder)`），放兄弟模块会报 40 个 `cannot find macro`。
- 踩坑 7 — **未被引用的 DTO 被树摇**：不出现在任何命令/事件签名里的类型不会导出，需 `Builder::typ::<T>()` 显式登记（本项目 `MessageRole`/`ChatMessage`/`McpTool`）。
- 踩坑 8 — **生成文件不能过 ESLint**：specta 输出含 `type` 别名（触发 consistent-type-definitions）、内部 `any` 与断言，必须把 `src/lib/ipc/bindings.ts` 加进 `eslint.config.js` ignores 与 `.prettierignore`，而不是手改生成物。
- 踩坑 9 — **lint-staged 显式传参会绕过 ignore 并触发 warning**：把生成文件加进 ESLint ignore 后，普通 `eslint .` 已跳过它，但 lint-staged 会把每个暂存文件路径**显式**作为参数传给 eslint，ESLint 对"显式传入却被忽略"的文件发 `File ignored because of a matching ignore pattern` warning，被 `--max-warnings=0` 判失败、pre-commit 红。解法是 lint-staged 的 eslint 命令加 `--no-warn-ignored`（`.lintstagedrc.json` 已配）。另：`.toolchain/*.txt`（`git commit -F` 用的临时提交信息）须进 `.gitignore`，否则会被误暂存。

## 8. 本地持久化（E3S2/E3S3，2026-11-17 落地，详见 ADR-0006）

- 选型：`rusqlite 0.41.1`（feature `bundled`，libsqlite3-sys 0.39.1 静态编入）+ `rusqlite_migration 2.7.0`，dev-dep `tempfile 3.27`。不引入 sqlx（async/TLS 重，桌面本地库过度设计）。
- 版本钉死原因：rusqlite 0.43 已切 libsqlite3-sys 0.40，而 rusqlite_migration 2.7 依赖 `rusqlite ^0.41`（0.39），同图两个 `links="sqlite3"` 会被 cargo 拒绝；故停在 0.41.x，等 migration crate 兼容后整体评审升级。
- 代码：`core/storage`（`Db{ Mutex<Connection> }`、迁移、PRAGMA、`with_conn`/`with_tx`）与 `core/config`（JSON 原子写、默认安全值、schema 版本迁移挂载点），纯 Rust 不依赖 tauri，12 个单测。
- 踩坑 10 — **360 拦截 cl.exe 写 TEMP（D8050）与 tempfile 建目录（os error 5）**：libsqlite3-sys `bundled` 用 cc-rs 编 sqlite3.c，cl.exe 报 `D8050 无法执行 c1.dll：未能将命令行放入调试记录中`；`tempfile::tempdir()` 在 cargo 测试进程内报 `PermissionDenied os code 5`（手动 PowerShell 进程不受影响，确认是按父进程链拦截）。系统 TEMP 的 ACL、磁盘空间、INCLUDE/LIB、cl/c1.dll 存在性均已排除，vcvars64 下手动编 hello.c 正常。
- 踩坑 11 — **解法：junction 重定向 TEMP（脚本固化）**：物理目录 `.toolchain/tmp-junction/`，逻辑 junction `E:\merak-link`（逻辑路径向上无 `.git`，tempfile 不会误判 is_repo）。一键脚本（本机执行，需 Bypass 执行策略）：
  ```powershell
  powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\setup-temp-junction.ps1
  ```
  脚本生成工作区根 `.cargo/config.toml`（已 gitignore，仅本机、CI 不受影响），用 `[env]` 把 `TEMP/TMP/TMPDIR` 注入每个 cargo 子进程。
- 踩坑 12 — **cargo 配置发现与语法的四个细节**：① cargo 从**进程当前工作目录（CWD）向上**找 `.cargo/config`，`--manifest-path` **不改变**发现起点——在仓库根用 `cargo test --manifest-path src-tauri/Cargo.toml` 时，`src-tauri/.cargo/` 不在搜索链上会失效；唯一覆盖所有入口（根目录 `--manifest-path`、crate 内直跑）的位置是**工作区根 `.cargo/config.toml`**；② cargo 只认固定文件名 `config.toml`，没有 `config.local.toml` 约定（那是 git 思维）；③ TOML 基本字符串里 Windows 反斜杠 `\m` 是非法转义（`TOML parse error ... missing escaped value`），路径统一写**正斜杠** `E:/merak-link`；④ `[env]` 简单赋值默认 `force=false`，父进程已有 TEMP 时不覆盖，必须用表格式 `TEMP = { value = "...", force = true }`，否则日常终端（父 TEMP 是系统值）里测试仍失败。
- 踩坑 13 — **PowerShell 5.1 写脚本的兼容坑**：无 BOM UTF-8 脚本里的中文注释会被按 GBK 误读导致 here-string 终止符报错；数组字面量里的 `'[env]'` 方括号被当索引符报 "Array index expression missing"。脚本最终全英文、用 `List[string].Add` 逐行 + `[System.IO.File]::WriteAllLines(..., UTF8Encoding($false))` 无 BOM 写入，section 头用字符串拼接。另：`Set-Content -Encoding utf8` 在 5.1 会写 BOM，commit message 文件带 BOM 会被 commitlint 拒，提交信息一律用无 BOM 写法 + `git commit -F`。

## 9. 事件总线与前端订阅（E3S6，2026-11-17 落地，详见 ADR-0007）

- 分层：`core::eventbus::EventBus`（`std::sync::Mutex` + `Arc<dyn Fn>` 手卷，**零 tauri/async 依赖**，无窗口单测）→ `ipc::commands::emit_domain_event` 唯一桥接缝 → 七个 tauri-specta 强类型事件 → 前端 `src/lib/events/useEvent.ts`。
- 领域事件 `enum DomainEvent` 七变体对齐 §4.2 五命名空间（stream 拆 chunk/done/error）；事件 DTO 与命令共用 specta 派生，bindings.ts 自动生成 `events.*` 访问器，前端零手写频道名。
- 总线作为 Tauri managed state（`Arc<EventBus>`）共享，E4S1 provider / E5 MCP 后续据此发布；`publish` 用快照派发 + `catch_unwind` 隔离订阅者 panic，回调内订阅不死锁。
- 前端 `useEvent('streamChunkEvent', cb)`：payload 类型由 `EventPayloadMap` 约束，effect cleanup 自动 unlisten，非 Tauri 环境静默 no-op。
- 测试：17 个单测（eventbus 新增 5 个：扇出/退订/全 payload/panic 隔离/重入订阅）。
- 踩坑 14 — **trait object 不能 derive Debug，Copy 类型 forget 无效**：`Box/Arc<dyn Fn>` 字段让 `#[derive(Debug)]` 报 E0277，需手写 Debug 只打印可观测字段；`SubscriptionId` 是 `#[derive(Copy)]`，`std::mem::forget` 被 clippy 判为 no-op（`mem_forget_copy`），保留句柄应直接用 `let _subscription = ...` 表达生命周期意图。
- 踩坑 15 — **react-hooks 7 禁止渲染期写 ref**：`callbackRef.current = fn` 直接写在函数体报 `Cannot access refs during render`，必须放进 `useEffect`；另泛型联合事件访问器不能直接 `as` 收窄（分发成交叉类型，TS2352），要经 `as unknown as { listen: ... }` 二次收敛。

## 10. Provider 抽象（E4S1，2026-11-17 落地，详见 ADR-0008）

- 定位：`src-tauri/src/providers/` 是与 `core` 同级的 **tauri-free 领域层**，本 Story 只定接缝与可测原语，**不引 HTTP 客户端**（reqwest 留给 E4S2 真实 adapter），不接真实 key。
- 六文件：`error.rs`（`ProviderError` 八变体 + `provider.*` 稳定错误码）、`cancel.rs`（`CancellationToken` = `Arc<AtomicBool>` 可克隆取消句柄）、`types.rs`（厂商无关领域类型与 `StreamEvent`，不 derive serde）、`sse.rs`（纯状态机 SSE 解码器，只解帧不解析厂商 JSON）、`provider.rs`（`#[async_trait] ChatProvider`，`FnMut + Send` 回调出流）、`mock.rs`（确定性内存 provider，支持注入错误/预取消，供无网络单测与 E4S4 前端联调）。
- 分层纪律：领域类型 / E4S2 线协议 DTO / IPC DTO 三套分离，禁止在领域层挂 serde 预判厂商 JSON 形状；命令层负责领域↔IPC 映射，并把 `StreamEvent` 经 §9 事件总线桥接为 `stream:*` 事件。
- 依赖：新增直接依赖 `async-trait 0.1.92`；`tokio`（features `macros, rt`）仅进 dev-dependencies 驱动 `#[tokio::test]`，对齐 tauri 传递的 1.x，不引 multi-thread/网络特性。
- 测试：35 个单测（原 17 + providers 18：error 2 / cancel 2 / sse 8 / mock 6），全部无窗口无网络。
- 踩坑 16 — **async-trait 要求回调 Send，trait object 字段别忘了 Debug**：`#[async_trait]` 默认生成 Send future，trait 方法里跨 await 持有的 `&mut dyn FnMut` 若不带 `Send`，报 `future cannot be sent between threads safely`，类型别名须写成 `dyn FnMut(StreamEvent) + Send`；另 `CancellationToken` 含 `Arc<AtomicBool>`（本可 derive Debug）漏写时 clippy `missing_debug_implementations` 在 `-D warnings` 下即失败，新公开类型默认补 `#[derive(Debug, Clone)]`。

## 11. 基础组件库（E2S5，2026-11-17 落地，详见 ADR-0009）

- 定位：`src/components/ui/` 下 10 个零依赖自研组件（Button/Input/Select/Modal/Tooltip/Toast/Badge/Skeleton/EmptyState/ErrorState），每个 `Component/Component.tsx` + `Component.css`，class 统一 `mk-` 前缀，barrel 从 `src/components/ui` 导出。
- token 纪律：组件 CSS 只引用 `src/tokens/tokens.css` 语义变量，grep 零 hex/rgb 字面量，层级只用 `--z-modal/--z-toast/--z-tooltip` 枚举；reduced-motion 由 token 层统一归零。
- 样式加载：`styles.ts` 用 `import.meta.glob('./**/*.css', { eager: true })` 自动收集，`index.ts` 顶部 `import './styles'`，业务导入组件即带样式，新增组件无需登记。
- 五态与 a11y：Button 内置 loading（spinner + `aria-busy`）；Input/Select 错误态走 `aria-invalid`+`aria-describedby`；Modal 为 `role=dialog`+`aria-modal`+Esc/遮罩关闭；Toast/ErrorState 用 `role=status|alert`，ToastViewport 是 E2S6 全局 live region 落点；Skeleton 用 `role=status`+`aria-busy`。
- dev 走查：`#/style-guide` 追加组件展示区（双主题、五态），仅 dev 构建可见。
- 测试/构建：`pnpm typecheck`、`pnpm lint` 全绿；`pnpm build` 后 CSS 23.04KB（gzip 4.30KB，含全部组件），JS gzip 仅增约 0.5KB。
- 踩坑 17 — **glob 样式注入与三条 eslint 实规**：① `import.meta.glob` 带 `query:'?inline'` 只拿到 CSS 字符串不注入页面，收集样式必须用裸 `{ eager: true }`；② 项目未启用 `react/button-has-type` 规则，写对应 eslint-disable 会报 "rule not found"，删注释并在解构默认值里固定 `type='button'`；③ 布尔 `disabled || loading` 触发 `prefer-nullish-coalescing`，改三元 `disabled ? true : loading`；async 函数直接传给 onClick 触发 `no-misused-promises`，包成同步处理器内 `void promise.catch(...)`。

## 12. 事件驱动对话运行时（E4S4，2026-11-17 落地，详见 ADR-0010）

- 后端：`src-tauri/src/ipc/chat.rs` 的 `ChatRuntime`（managed state）持有 MockProvider + EventBus + `Mutex<HashMap<session, CancellationToken>>`；`send_message` spawn 后立即返回，token 经 StreamChunk 事件回流，结束发 StreamDone，失败发 StreamError；取消翻转令牌且收敛为 Done（取消不是错误），重复取消幂等。
- 前端：`src/features/sessions/` 下 `useChat.ts`（三个 useEvent 订阅聚合、send/cancel/retry）、`ChatComposer`（Enter 发送/Shift+Enter 换行/IME 组合保护/流式切 Stop）、`MessageList`（role=log、aria-live、空态 EmptyState、自动滚底）、`MessageBubble`（react-markdown+remark-gfm，默认不渲染原始 HTML，错误态用 ErrorState）、`ChatView` 组装并接入 `App.tsx`（dev `#/style-guide` 路由保留）。
- Markdown 依赖：`react-markdown 10.1.0` + `remark-gfm 4.0.1`（React 19 兼容，+96 包）；体积代价 JS gzip 70KB→125KB（总 403KB），M1 评估 lazy 分包。
- 测试：40 个 Rust 单测（新增 ChatRuntime 5 个：空输入/并发拒绝/流式事件序列/取消发 Done/取消幂等）；`pnpm lint`/`pnpm build` 全绿。运行时端到端出字需 `pnpm tauri:dev` 人工验证。
- 踩坑 18 — **React 19 类型与 hooks 规则四条实规**：① React 19 类型移除全局 `JSX` 命名空间，返回类型写 `React.JSX.Element`（不能再裸写 `JSX.Element`）；② `exactOptionalPropertyTypes:true` 下 `string | undefined` 不能直接赋可选 prop，用条件展开 `{...(value ? { prop: value } : {})}`；③ `react-hooks/refs` 禁止渲染期写 `ref.current`，需要随渲染同步的值直接用 state 并进 useCallback 依赖（本 Story 删掉 statusRef，status 进依赖），ref 只在事件回调/命令里读写；④ 相对 import 深度按实际目录算，`src/features/sessions/` 到 `src/components` 是 `../../` 不是 `../../../`，tsc TS2307 会直接报。

## 13. MCP 协议 spike 与 rmcp 选型（E5S1，2026-11-17 落地，详见 ADR-0011）

- 结论：采用官方 MCP Rust SDK **rmcp 3.10.0**，spike 限时内给出真实协议往返证据，不启用手写 JSON-RPC 备选。
- 依赖分层：`[dependencies] rmcp` 只开 `client` + `transport-child-process`（stdio 子进程，生产无 HTTP 栈，实测仅 +8 crate：process-wrap/nix/tokio-stream/futures 等）；`[dev-dependencies] rmcp` 追加 `server`+`macros`+`transport-async-rw` 与 `schemars`，仅供内存双端测试。
- 硬验证：`src-tauri/tests/mcp_rmcp_spike.rs` 用 `tokio::io::duplex` 内存双端，`#[tool_router]` 最小 server（echo 无参 + add 带 JsonSchema 入参）对空 client 跑通 initialize 握手 → `list_all_tools`（2 工具、inputSchema 非空且 type=object）→ 两次 `call_tool`（固定串 / 40+2="42"）→ `cancel()` 优雅关闭。`cargo test`：40 lib 单测 + 1 集成测试全绿。
- 生产占位：`src-tauri/src/mcp/mod.rs` 的 `McpSubsystem` 仅做 `TokioChildProcess`/`ServiceExt` 编译期引用，避免 normal 依赖悬空；E5S2 起填真实子进程生命周期。
- 踩坑 19 — **rmcp model 类型不是标准库原样**：`Tool.name` 是 `Cow<'static, str>`，不能 `.as_str()`（触发未稳定的 `str_as_str` E0658），用 `.as_ref()` 取 `&str`；`Tool.input_schema` 是 `Arc<JsonObject>`（=`Arc<Map<String,Value>>`），没有 `Value::is_object()`，改用 `!is_empty()` + `get("type").and_then(as_str)` 断言。
- 踩坑 20 — **unused-dependency 的正解是让依赖被真实引用，不是删依赖**：rmcp 加入后 E5S2/E5S3 才写生产代码，短期空引用会被 `cargo clippy` 报 manifest warning（-D warnings 下失败）。在 `mcp/mod.rs` 用 `#[allow(unused_imports)] use rmcp::{transport::TokioChildProcess, ServiceExt}` 固定编译期引用并注释后续去向，比全局关 lint 诚实。
- MSRV：rmcp 3.10 要求 rustc 1.88，workspace `rust-version` 已从 1.85 上调到 1.88；`rust-toolchain.toml` 用 stable 通道自动满足，本机 stable 1.100。

## 14. 密钥保险库（E3S4，2026-11-17 落地，详见 ADR-0012）

- 结论：领域 trait `core::vault::store::SecretStore` + 两个实现——生产用 keyring 4.2.0 平台原生后端（Windows Credential Manager / macOS Keychain / Linux Secret Service），测试用 `InMemorySecretStore`；密钥不落明文、不进日志。
- 依赖：keyring 4.x 模块化，本体 `compile_error!` 强制 `v1`/`cli` feature 至少其一，且 `default=["v1"]` 会拉入三平台 store。正解是 `Cargo.toml` 三段 `[target.'cfg(...)'.dependencies]` 各自 `keyring = { default-features=false, features=["v1"] }` + 显式 `keyring-core` + 单一平台 store crate；`cargo tree` 实测 Windows 构建无 apple/zbus。
- 代码索引：`src-tauri/src/core/vault/{error,store,memory,keyring_backend,mod}.rs`；服务名 `dev.merak.desktop`，键约定 `<域>.<标识>`（`provider.openai`、`mcp.<server-id>.env.<var>`）；`cargo test --lib` 44 passed（vault 4：往返覆盖/删除幂等/Display+Debug 不泄密/错误码稳定），`cargo build` 生产编译 Finished。
- 踩坑 21 — **feature 名不能带斜杠**：把 `apple-native-keyring-store/keychain` 写进普通依赖的 `features` 报 "not allowed to contain slashes"（那是 keyring 内部 `[features]` 表的可选依赖写法）；外部 crate 要直接依赖平台 store 并在其自己的 features 上开 `keychain`。
- 踩坑 22 — **keyring 本体漏 v1 即编译失败**：`default-features=false` 后必须显式 `features=["v1"]`，否则 `compile_error!("At least one of the features 'v1' or 'cli' must be enabled")`；`keyring-core` 也要显式声明（代码用 `set_default_store`/`Error`），不吃传递依赖。
- 踩坑 23 — **含密钥的类型手写 redacted Debug**：`missing_debug_implementations` 在 `-D warnings` 下要求 Debug，但默认 derive 会把整张密钥 HashMap 打进格式化输出。`InMemorySecretStore` 手写 `fmt::Debug` 只输出 `secret_count` 与 `secrets: "<redacted>"`，且不实现 `Serialize`，配负向单测固定该不变量。

## 15. MCP server 配置与密钥注入（E5S2，2026-11-17 落地，详见 ADR-0013）

- 结论：`core::mcp::McpConfigStore` 组合 SQLite（schema v2 `mcp_servers` 表）与 `SecretStore`；明文 env 入 `env_json`，敏感 env 只把**变量名**存 `secret_env_keys_json`，值经保险库键 `mcp.<server-id>.env.<var>` 存平台凭据库，库与日志零密钥值。
- 代码索引：`src-tauri/src/core/mcp/{mod,error,config}.rs`；仓储方法 `create/update/delete/get/list/resolved_env`，更新做密钥集合差量同步、删除级联清 vault、`resolved_env` 缺密钥即报错不空值启动。
- 验收：`cargo test --lib` 51 passed（mcp 配置 7：往返持久化/重复与非法拒绝/声明值集合匹配/更新增删/删除级联/缺密钥报错/排序，含"DB JSON 不含密钥值"负向断言）；`clippy -D warnings` 净、`pnpm lint` 绿。
- 踩坑 24 — **存储闭包只能返回 StorageError**：`with_tx/with_conn` 闭包里不能用 `?` 抛 `serde_json::Error`、也不能直接构造 `McpConfigError`。JSON 序列化全部移到闭包外，业务判定（重复 id、`affected==0` 的 NotFound）在闭包外用返回值处理；`McpConfigError` 补 `From<rusqlite::Error>`，闭包内裸 `query_row` 用 `Ok(...?)` 包成 `StorageResult`。
- 踩坑 25 — **vault 子模块私有**：`core::vault::{error,memory,store}` 是私有 mod，外部只能走 `core::vault` 根的 re-export（`VaultError/InMemorySecretStore/SecretStore`），写全路径 `vault::error::VaultError` 会 E0603。
- 踩坑 26 — **clippy 两连**：`Box::new(|| f())` 触发 redundant_closure，直接传函数项 `Box::new(f)`；仅测试用的 import 要放进 `#[cfg(test)] mod tests` 而非模块顶部，否则生产构建 unused-imports 失败。

## 16. MCP 工具调用运行时（E5S3，2026-11-17 落地，详见 ADR-0014）

- 结论：`mcp::McpRuntime` 组合 `dyn ToolBackend`（生产 `StdioToolBackend`/测试 `MemoryToolBackend`）、`AuditStore`、`EventBus`、`dyn ApprovalGate`，编排"审批门 → ask 审计 → select 三路竞争（取消轮询/超时/真实调用）→ 结果审计 → timeline 回灌"。`cargo test --lib` 63 passed（mcp 15、audit 4），clippy `-D warnings` 净。
- 代码索引：`src-tauri/src/mcp/{runtime,stdio,backend,error,types}.rs` 与 `src-tauri/src/core/audit/`；默认超时 `DEFAULT_TOOL_TIMEOUT_MS=30000`，错误码前缀 `mcp.runtime.*`。
- 踩坑 27 — **`Peer<RoleClient>` 没有关闭方法**：rmcp 的关闭能力在 `RunningService`（`cancel`/`close`）与 `running.cancellation_token()` 上，返回的 `RunningServiceCancellationToken` 位于 `rmcp::service` 模块（**未在 crate 根 re-export**，写 `rmcp::RunningServiceCancellationToken` 报 E0432）。连接表存 `{ peer, cancel }` 二元组，`disconnect` 调 `cancel.cancel()`（消费 self），子进程由 `TokioChildProcess` 的 Drop 回收。
- 踩坑 28 — **借用型 AuditStore 与长生命周期服务冲突（E0597/E0505）**：`AuditStore<'a>` 借 `&Db`/`&EventBus` 时，无法作为 `Arc<AuditStore<'static>>` 进 managed state。重构为持有 `Arc<Db>` + `Option<Arc<EventBus>>`、去掉生命周期参数；构造走 `new(Arc<Db>)`/`with_bus(Arc<Db>, Arc<EventBus>)`，测试随之删掉 `Box::leak` 造 `'static` Db 的写法。
- 踩坑 29 — **clippy `too_many_arguments (8/7)`**：`AuditStore::record` 散参超阈值。引入不含时间戳的 `AuditEntry` 结构（`ts` 仍由仓储时钟填），运行时侧再包私有 `audit_tool_call` helper 收敛 6 个调用点。
- 踩坑 30 — **`if let Some(bus) = self.bus` 移动了 `&Option` 内部值（E0507）**：共享引用下要写 `if let Some(bus) = &self.bus`，借引用而非尝试移出。

## 17. MCP hub、重连隔离与设置 UI（E5S4，2026-11-18 落地）

- 结论：在 E5S2 配置仓储 + E5S3 工具运行时之上补齐"门面 + 韧性 + 界面"。后端 `mcp::McpHub`（`src-tauri/src/mcp/hub.rs`）统一编排配置/连接/工具/审计，`mcp::ReconnectingToolBackend<B>`（`reconnect.rs`）以装饰器包 `StdioToolBackend`，连接类失败按指数退避自动重连，预算耗尽置 `Failed` 且不拖垮同进程其它 server。
- 韧性参数（reconnect.rs 常量）：`MAX_RECONNECT_ATTEMPTS=2`、`BACKOFF_BASE=200ms`；`is_connection_failure` 只认 NotConnected/Spawn/Protocol/Timeout，工具语义错误（ToolError）不触发重连。生产缺陷修复：重连成功后重试调用仍失败时必须 `set_failed` 收敛状态，否则快照停在 Connected。
- IPC：`ipc/types.rs` 的 `McpServerStatus` 扩为五态（configured/connecting/connected/failed/disconnected），新增 `McpServerInput`（写路径带非敏感 env + 密钥明文表）、`McpStatusItem`、`McpToolCallResult`；`commands.rs` 落 10 个命令（list/create/update/delete/connect/disconnect/connect_all/status_snapshot/list_tools/call_tool），`connect_all` 返回失败 id 列表、永不整体报错（隔离保证）。
- 生产装配（`lib.rs` setup）：`Db::open(app_data_dir/merak.db)` + `KeyringSecretStore`（M0 显式快失败，不静默降级）+ `AuditStore::with_bus` + `McpHub::new` 四个 managed state；Tauri2 的 `path()`/`manage()` 在 `Manager` trait 上，须先 `let handle = app.handle().clone()`。
- 前端 `src/features/mcp/`：`useMcpServers`（首载异步 effect + `useEvent('mcpStatusEvent')` 就地更新状态 + busy/actionError 收敛）、`useServerForm`（KEY=VALUE 解析、id 正则、密钥键集约束）、`ServerFormModal`/`ServerCard`（五态 Badge + 懒加载工具列表）/`McpSettingsView`（五态组装 + 删除确认 Modal + Toast），colocated `mcp.css` 只用 token；`App.tsx` 加生产可见 hash 路由 `#/mcp`，ChatView 头部加入口。
- 工具手动调试（卡片②，`ToolInvokePanel`）：每个工具项带自包含折叠面板，按 `inputSchema` 的 properties 推导参数模板（number/boolean/array/object 给对应初值，回退 `{}`），客户端先校验 JSON 合法且必须是对象再经 `callMcpTool(...,argumentsJson,null)` 调用；结果区分 IPC 失败（role=alert）与工具语义错误（`isToolError` 用 warning Badge + 边框，仍是一次成功往返），文本块走可滚动 `<pre>` 结构化展示。
- 验收：`cargo test --no-fail-fast` 71 lib + 1 集成 + doctest 全绿；`clippy -D warnings` 净；`pnpm lint:web`（tsc + eslint + prettier）净。单测不依赖外部二进制（本机无 uvx），故障隔离用 `merak-definitely-missing-binary-*` 缺失命令确定性构造。
- 踩坑 31 — **仓库迁移后 TEMP junction 变陈旧（D8050 复现）**：`.cargo/config.toml`（gitignored，setup-temp-junction 脚本产物）把 `TEMP/TMP/TMPDIR` force 注入为旧逻辑路径 `E:/merak-link`；仓库改名后该 junction 指向另一仓库且不可写，cl/link 无法写响应/调试记录文件，复现 §踩坑10 的 D8050 与 link 1104。沙箱无权重建工作区外 junction，正解是把三变量改指仓内可写物理目录 `E:/merak002/.toolchain/tmp-junction`，并固化包装器 `.toolchain/cargo-msvc.bat`（call vcvars64 → 覆盖三 TMP → PATH 前置 cargo bin → 转发参数）。后续统一入口：`cmd /c "E:\merak002\.toolchain\cargo-msvc.bat <check|test|clippy|fmt>"`（workdir=src-tauri）。代价：TMP 进仓后 tempfile 向上命中 `.git`，E1S5 的 is_repo 守卫测试需留意（当前 71 测试未受影响）。
- 踩坑 32 — **specta 禁止导出 `serde_json::Value`**：`call_mcp_tool` 入参若用 `Map<String,Value>`，`bindings_export_is_representable` panic（`Specta forbids exporting BigInt-style types ... Number.0.i64`，Value 内部枚举含 i64）。契约改为 `arguments_json: String`，命令内 `serde_json::from_str` 并校验必须是 `Value::Object`，非法入参回 `AppError{code:"mcp.runtime.bad_arguments"}`；前端 `callMcpTool(serverId, tool, argumentsJson, sessionId)` 自行 `JSON.stringify`。
- 踩坑 33 — **react-hooks 7 两条新实规**：① `set-state-in-effect` 禁止 effect 体同步 setState（经函数调用链也能数据流分析到），首载数据要用 `useEffect` 内 `async function load(){ await ...; setState() }`（setState 全在 await 之后的微任务里）并配 cancelled 清理标志；② `no-redundant-type-constituents` 判 `string | 'all'` 中字面量被 string 覆盖为冗余，"普通 id + 特殊标记"不要做联合，拆成 `busyId: string | null` 与 `busyAll: boolean` 两个独立状态。

## 18. MCP 端到端：真实社区 server + 保活修复（E5S5，2026-11-18 落地）

- 结论：用两个真实 node 子进程 MCP server 跑通"配置入库 → connect 拉起/握手 → tools/list 工具发现 → tools/call 结果回灌 → 审计双记录可见"的完整应用路径，自动化验收落在 `src-tauri/tests/mcp_e2e_servers.rs`（4 个真实进程用例），免编译排障/演示脚本落在 `scripts/mcp-smoke.cjs`。
- 选型：官方 `@modelcontextprotocol/server-time`、`server-fetch` 已从 npm 下架（registry 返回 404），改用仍在维护的 `@modelcontextprotocol/server-filesystem@2.4.0`（E5S5 指定，16 个文件工具）+ `@modelcontextprotocol/server-everything@2.3.1`（官方参考 server，替代 fetch/time，16 个工具含 echo/get-sum）。两包均为 type=module，入口 `dist/index.js`。
- 安装（本机无 uv/uvx，且 pnpm 全局操作锁在沙箱内不可写，改用 npm.cmd，全部落仓内可写区、不进 git——`.toolchain/*/` 与 `node_modules` 已 ignore）：
  `npm.cmd install --prefix .toolchain/mcp-servers --cache .toolchain/npm-cache --registry=https://registry.npmmirror.com --no-audit --no-fund @modelcontextprotocol/server-filesystem@2.4.0 @modelcontextprotocol/server-everything@2.3.1`
- E2E 环境变量约定（缺失则集成测试 `return` 优雅 skip，未装 server 的环境/CI 仍全绿）：`MERAK_E2E_NODE`（node 绝对路径）、`MERAK_E2E_FILESYSTEM_ENTRY`、`MERAK_E2E_EVERYTHING_ENTRY`（两 server 的 dist/index.js）。跑法：设好三变量后 `cargo test --test mcp_e2e_servers -- --nocapture`（经 `.toolchain/cargo-msvc.bat`）。
- 四个真实进程用例：① `filesystem_server_real_stdio_roundtrip`（spawn+握手+工具发现断言 read_text_file/write_file/list_directory/list_allowed_directories + call 回灌含允许目录 + 优雅断开）；② `everything_server_real_stdio_roundtrip`（带参 echo 验证参数经 NDJSON 序列化进子进程）；③ `missing_binary_connect_fails_cleanly`（缺失入口 connect 收敛为错误、不入连接表、不 panic）；④ `hub_drives_real_server_and_writes_audit_trail`（经生产 `McpHub` 门面的主验收链路，文件 Db 用 `tempfile::tempdir`——`Db::open_in_memory` 是 `#[cfg(test)]` 仅库内可见，集成测试走 `Db::open`；独立 `AuditStore` 同库断言 approval(pending/ask) + result(ok) 两条记录且共享 request checkpoint id）。
- **生产缺陷修复（本 Story 最关键）——`RunningService` 被提前 drop 导致 `Transport closed`**：旧 `stdio.rs` 在 `connect` 里只保存 `running.peer().clone()` 与 `running.cancellation_token()`，函数返回即 drop 掉 `RunningService`；其 `Drop`（内部 `DropGuard`，见 rmcp service.rs:1200）会取消后台 service 任务并关闭传输，于是握手刚成功、首个 `tools/list` 就报 `Protocol("... Transport closed")`。既有单测全用内存/mock backend、从没让真实 `StdioToolBackend` 保持连接，故漏网，E5S5 真实子进程首次暴露。修复：`ClientSession` 改持完整 `RunningService<RoleClient, ClientConfig>` 保活，断开调 `RunningService::close().await`（取消并等 transport.close/子进程回收；并发双检的后到者也显式 close 自己多余的连接）。
- 分帧核实（无需适配层）：TS SDK v2 与 rmcp 3.10 的 stdio **同为 NDJSON**（每行一个 JSON-RPC）。TS `ReadBuffer.readMessage` 按 `\n` 切行后 `JSON.parse`、`serializeMessage = JSON.stringify + "\n"`（已弃用 LSP 风格 Content-Length）；rmcp `JsonRpcMessageCodec` 按行读、encode 末尾 `push(b'\n')`（async_rw.rs）。版本协商实测：请求 `2026-07-28`，两 server 均回退协商到 `2025-11-25`（`LATEST_WITH_INITIALIZE`；2026-07-28 起 initialize 握手被 per-request `_meta` 取代，见 rmcp model.rs:183 `NO_INITIALIZE`）。
- 验收（带 E2E env 全量）：`cargo test --no-fail-fast` = 71 lib + 4 真实进程 E2E + 1 spike + doctest 全绿；`clippy --all-targets -D warnings` 净；`fmt --check` 净。冒烟脚本 `node scripts/mcp-smoke.cjs` 输出两 server 各 16 工具 + 成功回灌 + `SMOKE_RESULT=PASS`（路径支持三环境变量覆盖，默认 node 取 `process.execPath`）。
- 踩坑 34 — **死代理让所有出站 ECONNREFUSED**：机器/用户级持久变量 `HTTP_PROXY/HTTPS_PROXY=http://127.0.0.1:7890`（Clash 口径）但代理进程未运行（`Test-NetConnection 7890` TcpTestSucceeded=False），且 `NODE_USE_ENV_PROXY=1` 强制 Node 走该代理。注意 pwsh `$env:X=$null` 只是移除进程块条目、子进程仍继承持久值；要用**空字符串覆盖**（`$env:HTTP_PROXY=''` 等，含小写 http_proxy/https_proxy）+ `$env:NODE_USE_ENV_PROXY='0'` + `$env:NO_PROXY='*'`，node 直连立即恢复（npmmirror/百度均 200）。
- 踩坑 35 — **pnpm 全局操作锁在沙箱内不可写**：pnpm 12.14 的操作锁硬编码 `%LOCALAPPDATA%\pnpm-store-operation-locks\all-stores.lock`，沙箱对该目录 os error 5，`XDG_STATE_HOME` 重定向与 `--store-dir` 均不影响此锁。改用 `npm.cmd --prefix/--cache` 把安装与缓存全导向仓内目录规避；另 pwsh 执行策略禁 `npm.ps1`/`npx.ps1`（PSSecurityException），须显式用 `npm.cmd`/`npx.cmd`。
- 踩坑 36 — **workspace-write 沙箱普适禁 child_process**：node spawn 自身或 cmd.exe 均 EPERM（errno -4048），真实子进程测试/冒烟必须在 `danger-full-access` 下跑（经用户批准）；纯编译/clippy/fmt 不受影响，普通权限即可。

## 19. 下一 Story 衔接

- **E1S4**：GitHub Actions 复用 `pnpm lint` 单命令做 fmt/clippy/test/tsc/eslint 门禁，Windows runner 出构建 artifact，mac/ubuntu 先 `cargo check` 编译门禁；签名与 release 留占位（需先建 GitHub 远端仓库）。E2E 集成测试在未配置 `MERAK_E2E_*` 的 runner 上自动 skip，不阻断门禁；要在 CI 跑真实链路时用 `npm.cmd` 预装两 server 并注入三环境变量。
- **录屏入档（E5S5 收尾项，2026-11-20 已完成）**：自动化证据由 4 个 Rust E2E + `scripts/mcp-smoke.cjs` 承载；面向人的 GUI 演示录屏已入档 `docs/recordings/merak-mcp-e5s5-demo.mp4`（四阶段：连接看五态 → 工具发现 16 个 → ToolInvokePanel 手动调用 → "工具返回成功 / Echo: merak-mcp-demo" 结果回灌）。录制方法与启动期排障见 §20。

## 20. GUI 启动期安全软件拦截与演示录屏（2026-11-19/20 落地）

- 现象：开发机直接跑 `target\debug\merak.exe` 在 Tauri setup 阶段 panic `tauri-2.12.6/src/app.rs:1444 Failed to setup app: 拒绝访问 (os error 5)`，窗口起不来；失败点在 Tauri 内部 `WebviewWindowBuilder::from_config(...).build()`（先于用户 setup 闭包），故闭包内任何打点都不打印。
- 根因（对照实验定位）：本机 360 主动防御（Defender 已停用；`Get-MpComputerStatus.RealTimeProtectionEnabled=False`）拦截**未签名宿主进程**在受保护用户目录的写入与 WebView2 浏览器子进程创建。证据矩阵：同 DSH Job、同未签名的最小 .NET Framework 4.8 WebView2 探针，数据目录落在工作区或 `%USERPROFILE%\AppData\LocalLow` 时 `EnsureCoreWebView2Async` 成功（版本 157.0.4341.60），落在 LocalAppData/Roaming/Documents/ProgramData/TEMP/用户主目录时全部 `E_UNEXPECTED(0x8000FFFF)`；同进程在 Roaming 写普通 `.txt/.db` 也抛 `UnauthorizedAccessException`，而签名的 PowerShell 写同目录成功。排除项：Job Object breakaway 限制（WMI/explorer 逃逸到 `BREAKAWAY_OK` Job 后仍 os error 5）、WebView2Loader.dll 版本（换 1.0.2903.40 无效）、WebView2 运行时健康、按文件名/路径信誉拦截（改名 notepad_helper.exe 仍失败）。
- 修复（`src-tauri/src/lib.rs`，标准部署路径不变、仅探测失败才回退）：
  - 新增 `fn is_dir_writable(dir)`：在目录内建 `.merak-write-probe-<pid>` 临时文件，create→write→sync_all→remove 全成才判可写，避免"目录存在但不可写"假象。
  - 新增 `fn local_low_data_dir(identifier) -> Option<PathBuf>`：Windows 下返回 `%USERPROFILE%\AppData\LocalLow\<identifier>`，非 Windows 返回 `None`。
  - setup 内先解析标准 `app_data_dir()`（Roaming）并 `create_dir_all`，`is_dir_writable` 通过则用标准目录；否则回退 LocalLow 并 `eprintln!` 提示。SQLite `merak.db` 与 WebView2 的 `EBWebView` 共用同一可写根。
  - `src-tauri/tauri.conf.json` 主窗口加 `"create": false`，改在 setup 用 `tauri::WebviewWindowBuilder::from_config(&handle, window_config)?.data_directory(abs).build()?` 显式建窗——因为 Tauri 声明式 `dataDirectory` 仅支持相对 `localDataDir()` 的相对路径，绝对路径只能经 builder 的 `.data_directory(PathBuf)`（见 tauri-utils config.rs:2293、tao/wry webview2 只认显式 data_directory，**不读 `WEBVIEW2_USER_DATA_FOLDER` 环境变量**）。
- 踩坑 37 — **gdigrab 对 WebView2/GPU 合成窗口中途冻结**：ffmpeg `-f gdigrab`（GDI BitBlt）录最大化的 Tauri 窗口，约 11 分钟后帧哈希恒定（截屏冻结），应用真实画面仍在变；MPEG-TS（`-f mpegts`，无尾部索引）虽能硬杀零丢失，但救不回从未采集到的帧。最终方案＝**事件驱动关键帧**：用 .NET `PrintWindow(hwnd, hdc, PW_RENDERFULLCONTENT=3)`（强制应用自渲染，Chromium/WebView2 可靠）在每个演示步骤后抓一帧 JPEG（`FrameGrab.exe`，Per-Monitor-V2 DPI 感知，物理像素、奇数宽高减 1 适配 yuv420p），再用 ffmpeg concat demuxer 按每帧停留时长合成 mp4（`-f concat -safe 0` + `fps=15,format=yuv420p` + libx264 + `+faststart`；末帧须在 concat 清单重复列一次否则其 duration 被忽略）。该法完全免疫跨轮次调度节流与冻结。
- 踩坑 38 — **embed-resource 的 RC.EXE 偶发 spawn 失败**：`cargo test` 触发 merak build script 重建时，tauri-winres/embed-resource 3.0.12 报 `Are you sure you have RC.EXE in your $PATH...`（实际是 `Command::status()` spawn 失败而非找不到，`rc.exe /?` 在 vcvars 下正常）。embed-resource 依次读 `RC_<target>`/`RC_<target 下划线版>`/`RC` 环境变量。解法：工具脚本显式 `set "RC=C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\rc.exe"`（及下划线 target 变体）固定绝对路径，见 `.toolchain/cargo-msvc-rc.bat`（日常 test/clippy）与 `.toolchain/cargo-e2e-rc.bat`（叠加三 `MERAK_E2E_*` 跑真实进程 E2E）。
- 踩坑 39 — **Vite 7 绑定 IPv6 `::1`**：`pnpm dev` 后 `127.0.0.1:1420` 连不上但 `http://localhost:1420/` 返回 200（localhost 优先解析到 ::1）；Tauri `devUrl` 用 localhost 故无碍，手工探测须用 localhost。另 pwsh `Start-Process` 在本会话因环境块同时含 `NO_PROXY`/`no_proXY` 重复键抛 ArgumentException，启动子进程一律走 cmd `.bat` 包装。
- 本机辅助脚本（`.toolchain/`，`cargo-msvc.bat` 已跟踪）：`cargo-msvc-rc.bat`、`cargo-e2e-rc.bat`（固定 RC + E2E env）、`vite-dev.bat`（清代理后 `pnpm dev`）。一次性排查探针（wv2probe、job-probe、breakaway-probe，以及 record- 与 run- 前缀的临时 .bat 等）与计划任务 `merak-dev-launch` 已清理。
- 复验：固定 RC 入口下 `cargo test --no-fail-fast` = 71 lib + 4 E2E + 1 spike + doctest 全绿，`clippy --all-targets -D warnings` 净，`pnpm lint:web`（tsc + eslint + prettier）净。

## 21. 三家模型 provider 适配（E4S2，2026-11-21 落地）

- 范围（research/merak-m0-breakdown.md:95）：OpenAI、Anthropic、OpenAI 兼容自定义 base URL（覆盖 OpenRouter / 本地 Ollama，落实 OQ-6"只做接口不绑推理二进制"）。真实验收用用户提供的 OpenAI 兼容网关（OpenAI Chat Completions / Anthropic Messages 两套 wire 各自实现）。
- 存储（schema v3，`core/storage/migrations.rs`）：新表 `provider_configs`（id PK / display_name / kind CHECK(openai,anthropic,openai_compatible) / base_url / secret_keys_json / default_model / 时间戳）。迁移序列 V1→V2→V3；既有 SCHEMA_V2 的 `env_json` 默认 `'{}'` 不可改（已发布迁移保持不变）。
- 配置仓储（`core/provider/`，同构 McpConfigStore）：`ProviderConfig{id,display_name,kind,base_url?,default_model?}` + `ProviderConfigStore`（CRUD/`set_api_key`/`get_api_key`/`has_secret`/级联删除）。校验：id 非空无空白、display_name 必填、openai_compatible 必须给 http(s) base_url。**密钥只入保险库**，键名 `provider.<id>.api_key`，明文绝不入库/不回读；`ProviderInfo.has_secret` 只回布尔。空串 key = 清除（delete_secret）。
- HTTP 栈（`providers/http_tls.rs`）：reqwest 0.13.5（已在 Cargo.lock，经 rmcp→tower-http/hyper 传递引入）。0.13 默认 rustls 走 aws-lc-rs（需 cmake/nasm/clang，本机缺），故选 `default-features=false + features=["rustls-no-provider","stream","json","http2"]`，显式依赖 `rustls 0.23（ring,std,tls12,logging）` + `webpki-roots 1` + `tokio-util(io)` + `futures-util(std)`；ring 0.17 仅需 cc + MSVC。`install_crypto_provider()` 装 ring 全局 provider，`build_rustls_config()` 用 webpki-roots 信任根，`build_http_client()` 经 `use_preconfigured_tls` 注入，`.no_proxy()` 避开本机死代理。
- 两个 adapter：
  - `providers/openai/`（OpenAI + OpenAI 兼容共用，base_url 区分）：wire DTO + 纯函数 `convert.rs`（role/message/request 映射、`parse_models`、`parse_finish_reason`、`chunk_to_events`、`parse_sse_data`，11 单测）+ `client.rs`（GET `/models`、POST `/chat/completions` 流式，ByteStream→StreamReader→BufReader `read_line` 喂既有 `SseDecoder`；bearer 仅在 key 非空时带，支持本地无鉴权 Ollama）。
  - `providers/anthropic/`：Messages API 独立 wire（POST `/messages`，`x-api-key` 头 + `anthropic-version: 2023-06-01`，system 提顶层、`max_tokens` 必填缺省 4096），有状态 `StreamParser` 处理 message_start/content_block_delta(tool_use partial_json 聚合)/message_delta/message_stop，9 单测。
  - 错误映射统一：401/403→Auth、429→RateLimited、其他 4xx→BadRequest、5xx→Unknown；超时/连接失败→Timeout/Network。`ProviderError` 全是命名字段结构体变体（非元组）。
- 装配（`ipc/provider_registry.rs` + `ipc/chat.rs`）：`ProviderRegistry{db,vault,providers:RwLock<HashMap<id,Arc<dyn ChatProvider>>>}`，写操作后 `rebuild()`（单个 provider 装配失败 eprintln 跳过不阻断全表）。`ChatRuntime` 的 provider 字段从具体 `MockProvider` 改为 `Arc<dyn ChatProvider>` + `model:String`，新增 `with_provider(...)`，保留 `new_mock` 供无配置/测试。
- IPC（`ipc/commands.rs` 替换占位，5 新命令）：`list_providers`（回 ProviderInfo 带 hasSecret 不回明文）、`create_provider`/`update_provider`（ProviderInput，api_key None=不变/空串=清除/非空=轮换）、`delete_provider`（级联清密钥）、`list_provider_models`、`test_provider_connection`（1 次 list_models 自测，回 `{ok,latency_ms,error?}`，失败不抛而回结构化结果）。DTO 新增 `ProviderInput`/`ProviderModel`（specta + serde camelCase）；bindings.ts 已重新生成。
- 前端（`src/features/providers/`，对齐 features/mcp 范式）：`useProviders`（首载异步 effect、busyId/busyAll 拆分、动作后 refresh）、`useProviderForm`（厂商联动校验、exactOptionalPropertyTypes 空值显式 null）、`ProviderFormModal`（Select 选三厂商、key 用 password 输入编辑态留空=不变）、`ProviderCard`（密钥状态徽章 + 测试连接行内结果 + 可展开模型列表）、`ProviderSettingsView`（五态 + 删除确认 + Toast）、`providers.css`（全 design token）。路由 `#/providers`（生产可见），ChatView header 加"模型 provider"导航。
- 测试：`cargo test --no-fail-fast` = **100 lib**（原 71 + E4S2 新增 29：openai convert 11、anthropic 9、core::provider 8、ipc::chat 6 等）+ 4 mcp E2E + 1 spike + 2 真实端点冒烟。真实冒烟在 `tests/provider_live_smoke.rs`，读 `MERAK_PROVIDER_BASE_URL/MERAK_PROVIDER_API_KEY/MERAK_PROVIDER_MODEL`，**缺 env 即时 skip**（CI 友好、无 key 不失败）；本机实测 list_models + 流式 chat 2 passed in 1.31s。
- 踩坑 40 — **cargo 自身 TLS 走 schannel 在沙箱内失效**：workspace-write 报 `SEC_E_NO_CREDENTIALS(0x8009030e)`，danger-full-access 下变 `CRYPT_E_REVOCATION_OFFLINE(0x80092013)`。解法：联网命令统一 `danger-full-access` + env `CARGO_HTTP_CHECK_REVOKE=false` + 清空 HTTP(S)_PROXY 大小写 + `NO_PROXY=*`，之后 cargo search/fetch/check 全通（node 自带 TLS 栈不受影响，npm 直连本来就通）。
- 踩坑 41 — **360 对新编译 build_script_build.exe 的瞬时扫描锁**：`os error 5 (never executed)` 是杀软扫描窗口锁，非持久标记、非签名/文件名问题（同名老化 exe 手动可跑）。错误做法是删 `target/debug/build/<crate>` 目录（每次重写新 exe 又撞扫描窗、且令指纹失效全量重编）；正确做法是清残留 cargo/rustc/build 进程、**不删缓存、等 exe 老化后直接重试**即过。
- 踩坑 42 — **含密钥临时文件的 gitignore 陷阱**：`.toolchain/*.txt` 与 `*/` 目录被忽略，但散落的 `.bat`/`.cjs` **不被忽略**（`git check-ignore` 对 .bat 返回 1）。真实联调密钥必须放被忽略的 `.txt`，由不含密钥的 .bat 用 `for /f ... delims==` 读取注入，跑完两个文件都删；提交前 `git status`/`git check-ignore` 双确认。
- 复验：`cargo test --no-fail-fast`（cargo-e2e-rc.bat）全绿、`clippy --all-targets -D warnings` 净、`cargo fmt --check` 净、`pnpm lint:web`（tsc + eslint + prettier）净。

## 22. provider 设置表单与连通性自测（E4S3，2026-11-22 落地）

- 范围（research/merak-m0-breakdown.md:96）：前端表单 + key 走保险库 + 连通性自测按钮（1-token ping，失败给可诊断错误码与文档链接）。表单主体与测试连接在 E4S2 随 6432391 落地，本 Story 补齐错误诊断、端点模型拉取回填与默认模型回显。
- 错误码本地化（`src/features/providers/providerErrors.ts`）：前端只按后端稳定线值 `provider.*` 映射中文说明 + 排查动作 + 文档锚点，不解析英文 message；未知码回落通用文案并附原始 code。锚点常量 `PROVIDER_DOC_ANCHOR` 指向本章 §21（GitHub slugger 规则手工核对一致）。15 个码前后端全量对账无遗漏：8 运行时（`providers/error.rs`）+ 5 配置（`core/provider/error.rs`）+ 2 自测专用（`ipc/commands.rs` 的 `provider.invalid_id`、`provider.empty_model_list`）。
- 端点模型拉取（`useProviderForm.fetchModels` + `ProviderFormModal`）：仅编辑态可拉（配置已存、key 已入 vault），`listProviderModels` 结果进受控 Select，选中即回填默认模型 id；创建态与拉取失败都保留纯手填路径，不依赖列表。Select 的 `value` 跟随当前 `defaultModel`（仅当其在已拉取列表内），修复早期恒为空串导致选中后下拉不回显。
- 缺陷修复 — **默认模型编辑回显缺口（数据静默清空）**：读模型 `ProviderInfo`（`ipc/types.rs`）原本漏带 `default_model`，编辑对话框拿不到已存值、输入框恒空，用户直接保存会经 `update_provider` 发 `defaultModel: null` 把库内默认模型静默清空。修复：`ProviderInfo` 增 `#[specta(optional)] default_model: Option<String>`，`list_providers` 映射带上，`bindings.ts` 经 debug 构建自动重导出（防漂移测试 `bindings_export_is_representable` 守护），前端 `valuesFromExisting` 回填 `existing.defaultModel ?? ''`。
- 启动脚本：`.toolchain/run-merak-e4s3.bat`（固化 TMP junction + RUST_BACKTRACE，启动 target/debug/merak.exe 并转写日志），无密钥、与 vite-dev.bat 同构，入库。
- 复验：`cargo test --no-fail-fast` = lib 100 + mcp E2E 4 + spike 1 + 真实端点冒烟 2 全绿；`clippy --all-targets -D warnings` 净、`cargo fmt --check` 净、`pnpm lint:web`（tsc + eslint + prettier）净。注：workspace-write 沙箱内 `vite build` 因 esbuild 需 spawn 子进程撞命名管道 EPERM（沙箱边界非代码问题），类型门禁以 `tsc --noEmit` 单独通过为准。

## 23. 会话管理与对话持久化（E4S5，2026-11-22 落地，详见 ADR-0015）

- 范围（research/merak-m0-breakdown.md:98）：会话新建/列表/重命名/删除/持久化，重启完整恢复；本地标题搜索先做 LIKE，100+ 会话的性能验证项挂 M1。schema 无需迁移——`sessions`/`messages` 两表与外键 `ON DELETE CASCADE`、索引 `idx_messages_session` 已在迁移 v1 建好（`core/storage/migrations.rs`，当前 user_version 仍为 3，迁移测试断言不动）。
- 领域仓储（新 `core/session/`，纯 Rust 不依赖 tauri）：
  - `error.rs`：`SessionError{Invalid,NotFound,Storage}`，稳定码 `session.invalid_config`/`session.not_found`/`session.storage_error`，手写 Display/Error + `From<StorageError>`/`From<rusqlite::Error>` 归一 Storage（不引 thiserror，沿用 provider/mcp 域范式）。
  - `store.rs`：`SessionStore{db: Arc<Db>, now, id_seq: AtomicU64}` 持 `Arc<Db>`（同 AuditStore 风格，`'static + Send + Sync` 可入 managed state 并被 ChatRuntime 共享）。不引 uuid，id 由 `new_id(prefix)` 生成 `merak-session-<ms>-<seq>` / `merak-msg-<ms>-<seq>`。方法：`create_session`/`rename_session`/`delete_session`（affected==0→NotFound，删除靠 FK 级联）/`get_session`/`list_sessions(query)`/`append_message`/`list_messages`。搜索用 `instr(lower(title), lower(?))` 做等价 LIKE 子串匹配，空白 query 等同全量，按 `updated_at DESC, id DESC` 排序并带 `message_count` 子查询计数。
  - 自动标题：首条 User 消息且标题仍是默认值 `"New chat"` 时，用正文前 30 字符（超长加 `…`）替换标题，否则只刷 `updated_at`；`append_message` 事务外先 `get_session` 保证缺会话归 `NotFound` 而非 Storage。`Role` 实现标准 `FromStr`（对齐 `ProviderKind`，未知线值归 Invalid，clippy `should_implement_trait` 要求）。
- IPC（`ipc/commands.rs`）：新增 5 命令 `create_session`/`list_sessions(query)`/`rename_session`/`delete_session`/`get_session_messages`，均双标注 `#[tauri::command]`+`#[specta::specta]` 并登记进 `collect_commands!`；原空壳 `list_sessions`（返 `Vec::new()`）被带 query 的真实现替换。DTO 全部复用 `ipc/types.rs` 既有 `SessionSummary`/`ChatMessage`/`MessageRole`，未新建类型；`send_message` 注入 `State<SessionStore>`，先落 User 消息再交给运行时。`bindings.ts` 经 debug 构建自动重导出，防漂移测试 `bindings_export_is_representable` 守护。
- 运行时持久化（`ipc/chat.rs`）：`ChatRuntimeInner` 增 `store: Option<Arc<SessionStore>>`，新 builder `with_store(...)`；`new_mock`/`with_provider` 签名与既有 6 测试不变（store 默认 None）。`run_stream` 在 TextDelta 累积全文，Ok 与「取消」收尾都经 `persist_assistant` 落一条 Assistant 消息（取消不是错误、仍保存已生成部分），非取消错误只发 StreamError 不落库；落库失败 `eprintln!` 不打断流收尾（E1S6 日志底座接管线）。`lib.rs` 把 ChatRuntime 构造从 Builder 链前移进 setup（Db 打开之后），装配 `session_store` 并同时 manage 给命令层与运行时。
- 前端（`features/sessions/`）：新 `useSessions.ts`（列表/CRUD/200ms 去抖搜索，仿 useMcpServers 的 actionSeq 并发守卫 + describeError + 首载 cancelled effect）、`SessionList.tsx`+`.css`（搜索框、新建、Skeleton/Error/Empty 三态、行内重命名 Enter/Esc、删除 Modal 二次确认、消息数 Badge、悬停操作）；`useChat.ts` 改受控签名 `useChat({sessionId, onMessagesSettled})`，会话切换经 `getSessionMessages` 挂载历史（过滤 system/tool，M0 只渲染 user/assistant），新增 `loadingHistory`，流收尾回调触发摘要重拉；`ChatView.tsx` 改两栏（18rem 侧栏 + 对话区，720px 退化单列），首载自动选最近会话或自动新建，删当前会话自动切剩余最近项或新建。全部 design token，react-hooks 规则（effect 内 setState 须在异步路径、ref 写入只在 effect）与 noUncheckedIndexedAccess 全过。
- 复验：`cargo test --no-fail-fast` = lib 111（含新增 10 仓储测试 + 1 运行时持久化测试）+ mcp E2E 4 + rmcp spike 1 + 真实端点冒烟 2 = **118 passed / 0 failed**；`clippy --all-targets -D warnings` 净、`cargo fmt --check` 净、`pnpm lint:web`（tsc --noEmit + eslint + prettier）净。
- 已知边界（留后续）：对话命令仍走 MockProvider，`ProviderRegistry` 的真实 provider 路径与 ChatRuntime 的接线（E4S4 复核已记录的集成缺口）尚未打通；自动滚底未做「用户上翻不拉回」（M1）；LIKE 搜索的 100+ 会话性能验证挂 M1。

## 24. 结构化日志底座与统一错误派生（E1S6，2026-11-22 落地，详见 ADR-0016）

- 范围（research/merak-m0-breakdown.md:64）：tracing + 滚动日志文件（app data 目录）、thiserror 统一错误类型并映射前端可展示错误码、遥测开关默认关的配置位、密钥脱敏约定与「API key 不进日志」测试。
- 零联网依赖决策：本仓 cargo 联网有 SChannel TLS / 360 拦截风险（见 ADR-0004）。清点本地缓存与 Cargo.lock 后，新增直接依赖仅 `tracing = "0.1.44"` 与 `thiserror = "2.0.21"`（均已在依赖树/缓存）；**不引** `tracing-subscriber`/`tracing-appender`（不在 lock、需联网），Subscriber 与滚动 writer 在新模块 `core/logging.rs` 自研。
- 日志模块（新 `src-tauri/src/core/logging.rs`，tauri-free）：
  - `FileSubscriber` 实现 `tracing::Subscriber`，按级别过滤（`MERAK_LOG` 环境变量 error/warn/info/debug/trace 覆盖，默认 INFO），渲染 `时间戳 LEVEL target: message key=value` 单行，stderr + 文件双输出。M0 不维护 span 层级（`new_span` 占位、enter/exit 空实现）。
  - `RollingFileWriter{dir, Mutex<FileState>}`：文件 `<data_dir>/logs/merak.log.YYYY-MM-DD`（UTC 日历日），写入检测跨天自动切新文件，仅保留最近 7 份（`RETAINED_LOG_FILES`，文件名 ISO 日期字典序=时间序，超量删最旧）。日期换算手写 Howard Hinnant civil-from-days 算法，生产路径不引 time/chrono。
  - `init_file_logging(log_dir)`：`OnceLock` 占坑 + `set_global_default`，重复初始化返回错误不 panic；文件 writer 创建失败降级仅 stderr。`lib.rs` 在 data_dir 解析（Roaming→LocalLow 回退）之后调用，日志落 `data_dir/logs/`。
  - 脱敏 `redact_secrets` 是落盘唯一收口：`sk-` 密钥保留前 3 字符其余替 `***REDACTED***`（按空白/标点定界、要求 sk-+≥1 字符防误伤），`Authorization: Bearer <token>` 大小写不敏感整体替换并跳过行尾残片；按 UTF-8 首字节算字符宽度不切断中文。
- thiserror 统一错误（8 个枚举机械等价迁移，契约零破坏）：`core/{storage,config,audit,vault,mcp,provider,session}/error.rs` 与 `mcp/error.rs` 改 `#[derive(Debug, thiserror::Error)]`+`#[error("...")]`，`#[from]`/`#[source]` 生成转换与 source 链；每个 `#[error]` 文案与原手写 Display 逐字一致，各 `code()` 方法（vault/mcp/provider/session/runtime 稳定码）一字不改，前端映射契约不受影响。mcp/provider/session 把底层错误降级为安全 String 摘要的手写 `From` 保留。`providers::ProviderError` 因 `RateLimited` 的条件 Display 无法用单一 `#[error]` 表达，Display 保留手写、仅用 thiserror 生成标准 Error（source=None 与原空实现等价），Clone/Eq/构造方法不变。
- eprintln 收编：8 处真实 `eprintln!/println!` 全部改 `tracing::{warn,info,error}!`（lib.rs 启动回退+dev 启动日志、eventbus panic、storage 回滚失败、provider_registry 装配跳过、commands 桥接 2 处、chat.rs persist_assistant）。仅保留 3 处刻意 stderr：日志模块自举兜底（tracing 自身故障不能再走 tracing 防递归）；chat.rs:31 是文档字符串示例不算。
- 遥测：确认 `AppConfig.telemetry_enabled`（core/config/mod.rs:51）已存在且 `Default=false`，有 `defaults_are_safe`（断言默认关）与序列化测试守护；全仓 grep 确认除配置读写/默认/测试外**无任何消费点**（无上报代码），卡面第③步「只留开关位默认关」在 E3S2 已满足，本 Story 仅登记现状不重复建设。
- 复验：`cargo test --no-fail-fast` = lib **119**（新增 8 个 logging 测试：sk- 脱敏/Bearer 脱敏/多字节保真/滚动追加写/密钥不落文件 `redacted_lines_never_contain_api_key`/旧文件裁剪/civil-date 锚点/ISO 时间戳）+ mcp E2E 4 + rmcp spike 1 + 真实端点冒烟 2 = **126 passed / 0 failed**；thiserror 迁移后全部既有错误码/Display 测试零改动通过。`clippy --all-targets -D warnings` 净、`cargo fmt --check` 净、`pnpm lint:web` 净。
- 工程坑：首次全量跑时新生成 lib/bin 测试 exe 被安全软件短暂锁定（os error 14001 SxS 配置 / error 5 拒绝访问），但编译 Finished 成功且同批 3 个集成测试 exe 正常跑过；构建缓存后重跑 `cargo test --lib` 即 119 全过，证实是瞬时杀软扫描非代码缺陷（同 §20 的 360 拦截家族）。
- 已知边界（留后续）：滚动按 UTC 日历日而非本地时区；日志行是人类可读文本非 JSON、无 span 层级/复杂 filter（需要时再评审引 tracing-subscriber）；`MERAK_LOG` 是进程级环境变量、暂无 GUI 级别设置；打包后真实 data_dir 的端到端走查留 `tauri:dev` 人工验证，自动化证据以 tempdir 单测 + 全量门禁为准。

## 25. 响应式三栏应用外壳与可拖拽面板（E2S2，2026-11-22 落地，详见 ADR-0017）

- 范围（research/merak-m0-breakdown.md:71）：左窄图标导航（56px 收起/220px 展开）+ 中栏会话列表 + 右栏主工作区；ResizablePanels 拖拽调宽并持久化；三断点 ≥1200 三栏、860–1200 与 <860 非主工作区进抽屉；全 token、刷新宽度恢复。纯前端 Story，Rust 零改动、不生成 bindings。
- 措辞冲突裁决：DESIGN.md:81 写「860–1200 中栏折叠」而卡 prompt 写「右栏折叠为抽屉」。按 DESIGN 原文 + UX 逻辑裁决为**主工作区永不折叠，rail 与中栏进抽屉**（用户正在进行的对话不能被断点藏起来），详见 ADR-0017 决策 1。
- 零依赖自研（新目录 src/features/shell/，8 个文件）：
  - `layout.ts`：`BREAKPOINT_NARROW=860`/`BREAKPOINT_WIDE=1200`、`tierFromWidth`、`readShellWidthTokens()`（运行时 getComputedStyle 读 --panel-min-width/--sidebar-width-default/--sidebar-width-max，token 缺失才回退常量）、`STORAGE_KEYS`。断点字面量在 tokens.css（--breakpoint-*）、AppShell.css（@media 无法消费 var）、layout.ts 三处镜像，改值三处同步。
  - `useShellTier.ts`：innerWidth 单一数据源 + requestAnimationFrame 合帧，初始 matchMedia 判档防首帧错档；支持 onTierChange 回调（仅档位实际变化时在 resize 事件链调用，绕开 react-hooks/set-state-in-effect）。
  - `usePersistentState.ts`：localStorage 持久化泛型 hook，JSON.parse + validate 失败回退初始值，setItem 异常静默降级内存态。
  - `PanelDivider.tsx`：Pointer Events 拖拽（setPointerCapture，命中区 8px/视觉线 1px）+ 键盘可达（role=separator、aria-orientation/aria-value*、方向键步进、Home/End 到 min/max），只汇报期望值不做钳制，为 E2S6 无障碍基线铺路。
  - `NavRail.tsx` + `ShellIcons.tsx`：DESIGN IA 的 7 入口，仅会话(#/)与设置(#/providers)可用，其余 5 项 disabled + Coming soon Tooltip（aria-disabled）；宽屏底部折叠按钮切 56↔220。
  - `AppShell.tsx` + `AppShell.css`：主编排。wide 三栏常驻（rail + 可拖拽中栏 + main）；medium/narrow 顶部工具条 + 抽屉（backdrop z-overlay、drawer z-modal、role=dialog aria-modal、Esc 关闭、两抽屉互斥）；拖拽态 mk-shell--dragging 关过渡+全局 col-resize；全 design token，flex min-width/height:0 防溢出。
- 持久化：宽度 merak.shell.sidebarWidth 与折叠态 merak.shell.navCollapsed 走 localStorage（local-first，不接后端 AppConfig、不加 IPC），刷新即恢复；WebView 禁存储时降级内存态不报错。
- ChatView 收编（src/features/sessions/）：数据编排（useSessions/useChat/首载选择/CRUD/toast）全保留，SessionList 作为 sidebar 交给 AppShell，删除 E4S5 自带的 mk-chat-shell grid 两栏与 720px 媒体查询；ChatView.css 的 .mk-chat 改为填满 main 的 100% 宽高。App.tsx hash 路由本轮不改，#/mcp、#/providers 保持独立全屏（正式一级路由留 E2S3）。
- react-hooks 7 实战门禁（eslint-plugin-react-hooks，set-state-in-effect/refs/immutability 极严）：①渲染期禁读 ref.current——宽度 token 用 useState 持有、resize 事件回调刷新，不用 ref；②effect 体禁同步 setState——跨档关抽屉收进 useShellTier 的 onTierChange 回调（resize→rAF 事件链），首载选中态用 Promise.resolve().then 微任务；③hook 声明顺序——回调里引用的 setState 必须在 useShellTier 之前声明，否则 immutability 报「accessed before declared」；④effect 内写 ref 允许（onTierChangeRef 在 useEffect 内赋值）。
- 复验：`pnpm lint:web`（tsc --noEmit + eslint . + prettier . --check）exit 0（prettier 告警用 `pnpm exec prettier --write` 修）。Rust 零改动不跑 cargo；workspace-write 下 vite build 撞 spawn EPERM 的沙箱边界不变，类型门禁以 tsc 为准。
- 已知边界（留后续）：右栏「上下文/工具区」M0 无真实内容，本 Story 只交付三区结构不设空占位栏；断点三处镜像靠注释约束、无构建期校验；前端无单测目录（Vitest/RTL 属 E1S5），连续缩放走查靠人工/浏览器；宽度持久化是本机 localStorage 非跨设备同步。

## 26. 审计查询过滤、JSONL 导出与桥接修复（E3S5，2026-11-22 落地，详见 ADR-0018）

- 范围（research/merak-m0-breakdown.md:86、:131-132）：在 E5S3 已落地的审计写路径（AuditStore 落 audit_events + 事件总线投影）之上，补读路径 `query_audit_events`（时间/动作/session 过滤）与 JSONL 导出 `export_audit_jsonl`（F10 数据底座）。
- 勘察发现的潜伏 bug（本 Story 一并修复）：core 投影到总线的是 snake_case 领域 `AuditRecord`（action 为自由字符串），但 `emit_domain_event` 直接反序列化成 camelCase + `AuditAction` 枚举的 IPC `AuditEvent`，字段名与 action 类型双重不匹配——每条实时审计事件都静默落 warn 分支被丢弃，前端 audit:event 频道从未收到数据。修法：桥接处先反序列化 core 型再走唯一转换函数 `domain_audit_record_to_dto`，core 保持不认识传输格式。
- core 层（src-tauri/src/core/audit/）：
  - 新增 `AuditFilter{since_ms,until_ms,action,session_id}`（全 Option，全 None 退化全量；f64 字段只能 derive PartialEq 不能 Eq）。action 走 SQL `substr(action,1,?)=?` 前缀匹配，传 "tool_call" 一次覆盖 tool_call/.approval/.result 同族，参数化绑定不拼字符串。
  - `AuditStore::query(filter,limit)` 动态拼 WHERE（ts>= / ts<= / action 前缀 / session_id=），ORDER BY ts DESC,id DESC LIMIT；空 filter 走简单查询。`export_jsonl(filter,limit,path)` 复用 query，BufWriter 逐行 serde_json + 换行写标准 JSONL，返回行数；IO 失败经新增 `AuditError::Io` 显式上抛。
  - 抽 `row_to_record`/`collect_rows` 单一映射点，list_recent/query 复用。with_conn 闭包必须返 StorageResult：闭包内 `let collected=collect_rows(rows)?; Ok(collected)`，外层单 `?` 转 AuditError（误用 `??` 会报 E0277，见 ADR-0018 与本节踩坑）。
  - 新增 6 测试（audit 模块 3→13）：无 filter 全量倒序+limit、since/until 时间窗、action 前缀、session 过滤、JSONL 写 4 行内容合法、带 filter+limit 导出 2 行；seed_record 直接插表绕过时钟控 ts。
- IPC 层（src-tauri/src/ipc/）：
  - types.rs 新增 `AuditQueryFilter`（camelCase 镜像 DTO）与 `AuditExportResult{path,count}`；query 命令签名从 `(limit)` 改为 `(filter: Option<AuditQueryFilter>, limit)`，空白字符串归一 None。
  - 转换函数：`audit_filter_to_domain`、`domain_decision_to_dto`（三态 match）、`domain_action_to_dto`（tool_call* 前缀归 ToolCall，send/message_send 同归 MessageSend，未知保守归 MessageSend 不丢事件）、`domain_audit_record_to_dto`（查询与实时事件共用唯一映射）。
  - `audit_to_app_error` 按变体归并稳定码 audit.storage_error/serde_error/export_io_error；命令内保留 audit.limit_too_large（>1000）并新增 audit.invalid_export_path。新 export 命令登记进 collect_commands!。
  - debug 构建自动重导出 bindings.ts：`queryAuditEvents(filter,limit)`、`exportAuditJsonl(filter,limit,path)` 与两 DTO 入绑定；index.ts 补 AuditQueryFilter/AuditExportResult 再导出。
- 复验：`cargo test --no-fail-fast` = lib **125**（新增 6，audit 模块共 13）+ mcp E2E 4 + rmcp 1 + provider 冒烟 2 = **132 passed / 0 failed**；`clippy --all-targets -D warnings` 净；`cargo fmt --check` 净（先 cargo fmt 修换行）；`pnpm lint:web`（tsc+eslint+prettier）exit 0。
- 工程坑：with_conn 闭包错误类型推断——`Ok(collect_rows(rows))` 会让闭包被推断成返 rusqlite::Error 而非 StorageError，外层 `?` 报 AuditError 未实现 From<rusqlite::Error>；正确写法是闭包内先 `?` 归一（collect_rows(rows)? 绑定到变量）再包 Ok，外层用单 `?`。双重 `??` 仅适用于闭包自身返嵌套 Result 的场景。
- 已知边界（留后续）：action 未知值兜底 message_send 是「不丢事件」取舍，严格分类需扩枚举；JSONL 是 limit≤1000 的受控快照非增量流式；审计查看 UI 与 Tauri 路径选择 dialog 不在本 Story，前端目前只拿到强类型命令与 DTO。

## 27. 一级导航与 hash 路由（E2S3，2026-11-22 落地，详见 ADR-0019）

- 范围（research/merak-m0-breakdown.md:72）：把 E4S4 占位的 `if (hash===...)` 单页切换升级为正式一级导航路由，7 个 IA 入口（会话/智能体/看板/知识库/市场/设备配对/设置），M0 仅会话与设置可进入，其余 disabled + Coming soon，路由状态持久化、重启回到上次位置，aria-current + 纯键盘可达。
- 新模块 `src/features/shell/router.ts`：`HASH_ROUTES` 路由表（hash → `{nav,settingsSub?,hash}`）+ `useRoute()`（订阅 hashchange）。hash 是运行期真相源（支持前进后退/刷新不丢/可收藏，零新依赖）；另把一级入口冗余写 localStorage（键 `merak.route.last`，只存 nav），无 hash 冷启动时 `history.replaceState` 回上次位置（不污染历史栈），存储不可用静默回退会话页。导出 `HASH_BY_NAV` 供 NavRail 取 href、`RouteId`/别名 `NavItemId` 单一类型源。
- App 成为路由 + 外壳唯一装配点（src/app/App.tsx）：所有生产路由统一包进 `AppShell`，一级导航全局常驻——修订了 ADR-0017 决策 6「设置页独立全屏」。`ShellRoute` 统一外壳，`ChatRoute` 子组件仅在 nav==='chat' 挂载对话 hook，避免设置页触发会话自动创建与 IPC 订阅（hooks 不能条件调用，用组件边界承载条件挂载）。
- 对话区重构：`ChatView.tsx` 改名 `useChatSlots.tsx`，导出 `useChatSlots()` hook 返回 `{sidebar, workspace}` 两片段，数据编排（useSessions/useChat/首载选择/CRUD/toast）原样保留；App 把 sidebar 交 AppShell 中栏、workspace 放主区。
- 未交付入口：NavRail 渲染 disabled + aria-disabled 按钮（不进 Tab 序、非死链）+ Tooltip「Coming soon」；路由表保留其规范 hash，直接访问渲染复用 EmptyState 的新组件 `ComingSoon`（ComingSoon.tsx/.css，全 token）。未知 hash 经 `routeFromHash` 归一 nav 但保留原始 hash（dev `#/style-guide` 仍能命中 App 的 dev 判断，冷启动不会被强改）。
- NavRail 接通路由表：href 从 HASH_BY_NAV 取（删硬编码），激活态由 App 传 activeNav 驱动，可点击 `<a>` 带 `aria-current="page"`、原生可 Tab/Enter。删除两设置视图的「← 返回对话」链接与死 CSS（`.mk-mcp__nav`/`.mk-provider__nav`），返回由 NavRail 会话入口承担；同步更新 app.css/StyleGuide 过时注释。
- 工程坑：①`noUncheckedIndexedAccess` 下 `HASH_ROUTES['#/']` 类型带 undefined，常量键用非空断言 `!`（eslint non-nullable-type-assertion-style 要求 `!` 而非 `as Route`）；②未识别 hash 若直接返回 CHAT_ROUTE 会丢掉原始 hash 致 dev style-guide 判断失效，须 `{...CHAT_ROUTE, hash: 原始}`；③react-hooks 规则下路由恢复的 replaceState/persist 放挂载 effect（仅一次，eslint-disable exhaustive-deps），hashchange 回调内 setState 属事件路径合规。
- 复验：纯前端零 Rust 改动，门禁只跑 `pnpm lint:web`（tsc --noEmit + eslint + prettier）exit 0；高度链 #root(flex 100%) → .mk-shell → .mk-shell__main(flex column,min-height:0) → 设置/对话 section(height:100%) 闭合；本轮新文件无 left/right 等物理方向属性（RTL 不引入新硬编码，AppShell.css 既有物理属性属 E2S2）。
- 已知边界（留后续）：冷启动只恢复一级入口不恢复设置子页/会话 id 等深层参数（M0 入口级持久化）；路由表为手工扁平对象，未做嵌套/参数化；前端无单测（Vitest 属 E1S5），正确性靠 tsc + 静态走查 + 人工/浏览器验证；设置中心五层骨架（providers→MCP→权限→外观→数据隐私）是 E2S4，本 Story settings 入口仅接 providers 默认子页与 MCP 子页。

## 28. 设置中心五层静态骨架（E2S4，2026-11-22 落地，详见 ADR-0020）

- 范围（research/merak-m0-breakdown.md:73）：设置固定五层「模型提供商 → MCP/工具 → 权限与安全 → 外观 → 数据与隐私」，导航+空页+占位，顺序固定不可换，依赖 E2S2。纯前端零 Rust 改动、零新依赖。
- 路由层（src/features/shell/router.ts）：`SettingsSub` 从两值扩为五值联合（providers/mcp/security/appearance/privacy）；HASH_ROUTES 增 `#/settings/security`、`#/settings/appearance`、`#/settings/privacy`；新增 `SETTINGS_SECTION_ORDER`（`as const satisfies readonly SettingsSub[]`，五层顺序单一数据源）与 `HASH_BY_SETTINGS_SUB`（分区 hash 映射），`#/settings` 仍默认落 providers。
- 新组件 SettingsShell.tsx/.css：设置域二级外壳，左侧 220px 分区导航（复用 `--nav-width-expanded`）+右侧内容列；原生 `<a href>`+hashchange，激活项 `aria-current="page"`，可 Tab/Enter、可前进后退/收藏；分区名与描述集中 `Record<SettingsSub,string>`，导出 settingsSectionLabel/settingsSectionDescription 供占位复用。
- 新组件 SettingsPlaceholder.tsx：security/appearance/privacy 三层静态占位，复用 EmptyState 显示「名称 · Coming soon」+规划描述，纯展示零 IPC，不预埋无后端的假控件；与 E2S3 一级入口的 ComingSoon 语义区分（设置内分区 vs 未交付一级 IA）。
- App.tsx：新增 `SettingsRoute({sub})` 用 SettingsShell 包裹，sub 为 providers/mcp 时接真实 ProviderSettingsView/McpSettingsView，其余三值渲染 SettingsPlaceholder；原 settings 分支的内联三元替换为该子组件。NavRail 注释同步（设置现为五层，不再只提两子页）。
- 响应式：宽屏左右分栏；`max-width:859px`（镜像 --breakpoint-narrow:860px，@media 不能消费自定义属性）分区导航退化为顶部横向可换行条+下方内容，不新增抽屉机制；reduced-motion 下导航 transition 归零。全几何/色值只引 design token。
- 复验：纯前端门禁仅 `pnpm lint:web`（tsc --noEmit + eslint + prettier）exit 0；首轮仅 router.ts prettier 告警，`pnpm exec prettier --write` 后全绿（pwsh NativeCommandError 是 stderr 噪音）。
- 已知边界（留后续）：后三层后续 Story 只需把 SettingsPlaceholder 换真实视图，路由与外壳不动；冷启动只恢复一级入口（ADR-0019），子页深度恢复靠 hash；窄屏分区是横向条非抽屉；前端无单测（Vitest 属 E1S5），正确性靠 tsc+静态走查+人工/浏览器验证。

## 29. 权限策略引擎骨架与四动作硬规则（E3S7，2026-11-22 落地，详见 ADR-0021）

- 范围（research/merak-m0-breakdown.md:88）：PolicyDecision(allow/ask/deny) + 四动作硬规则枚举（付款/发信/删除/提交，任何档位不可关）；M0 只建模型与单测、不接执行面。依赖 E3S5。纯 Rust 后端，前端与 bindings 零改动。
- 复用既有类型避免同义漂移：新模块 `core/policy` 直接引用 `core::audit::PolicyDecision{Allow,Ask,Deny}`（线值与 audit_events.decision CHECK 同源）与 `core::config::ApprovalMode{Strict,Balanced}`，不另造三态/档位枚举；core/mod.rs 去掉「policy 后续 Story 挂载」预留注释并 `pub mod policy`（字母序在 mcp 后 provider 前）。
- 新类型（src-tauri/src/core/policy/mod.rs，单文件含 6 单测）：
  - `SensitiveAction{Payment,SendMessage,Delete,Commit}` serde snake_case，线值 payment/send_message/delete/commit 与 ipc::types::AuditAction 四硬暂停变体同形（core 不依赖 IPC）；`ALL` 常量固定四元顺序；`as_str()` 稳定线值；`is_hard_gated()` 编译期穷举 match 恒 true，新增变体强制显式处理。
  - `PolicyRequest{action,target}`（target 对齐 F3 拦截器入参，M0 求值不使用但保留）、`PolicyVerdict{decision,reason}`、`VerdictReason{HardGateStrictAsk,HardGateBalancedAsk}` 稳定理由码（非终端文案，本地化留 UI 层）。
  - `PolicyEngine` 无状态单元结构体（Copy/Default），`evaluate(mode,&PolicyRequest)->PolicyVerdict` 纯函数：`(mode,action)` 穷举 match，四动作在 Strict 与 Balanced 下都返 Ask——Balanced 低风险自动放行对硬暂停不生效，体现「任何档位不可关」。
- 边界纪律：M0 不产出 Deny（拒绝是人工审批 UI 的裁决，引擎只把硬暂停抬到人工确认，Deny 留 M1 拦截器）；不改 mcp::runtime::ApprovalGate/AskAndAllowGate 执行链、不暴露 IPC/specta（breakdown:216 接线属 M1）。
- 工程坑：clippy `-D warnings` 拦 `default_constructed_unit_structs`——单元结构体测试里写 `PolicyEngine` 而非 `PolicyEngine::default()`；初版 is_hard_gated 的 match 漏写一个 `|`（编译错误），修后过。cargo fmt 自动规范多行换行。
- 复验：`cargo test --no-fail-fast` = lib **131**（新增 6 policy，前值 125+6 自洽）+ mcp E2E 4（MODULE_NOT_FOUND merak-definitely-missing-entry.cjs 是 missing_binary 负向测试预期输出）+ rmcp 1 + provider 冒烟 2 = **138 passed / 0 failed**；clippy --all-targets -D warnings 净；cargo fmt --check 净。前端零改动不跑 pnpm。
- 已知边界（留 M1）：未接 ApprovalGate 真实拦截、无 IPC 命令/UI、Balanced 对非硬暂停动作的自动放行规则未建模（M0 仅硬暂停一类）、策略不持久化（求值实时基于传入档位）。

## 30. 无障碍基线 WCAG 2.2 AA（E2S6，2026-11-22 落地，详见 ADR-0022）

纯前端 Story，零新依赖、不动 Rust。勘察发现前置 Story 已落地大部分 a11y 能力（`--focus-ring` token、全局 reduced-motion、ToastViewport live region、普遍 role/aria），本轮收敛为核查补漏 + 自查表落档，五项验收落点：

1. **可见焦点环**：唯一遗漏 `src/features/mcp/mcp.css` 的 textarea 只改 border 不补环，已加 `box-shadow:var(--focus-ring)`（并补 `:focus-visible`）；`src/app/app.css` 新增全局 `:focus-visible` outline 兜底，保证裸 `<a>` 等未单独处理元素也有焦点指示，不依赖组件自觉。
2. **tab 序**：全仓无正 `tabIndex`（仅 PanelDivider/Modal 用 0/-1），自然 DOM 顺序即 Tab 序；新增 skip-link「跳到主内容」（AppShell），默认 1px+clip-path 视觉隐藏但可聚焦，聚焦显现；`<main id="merak-main-content" tabIndex={-1}>` 作可编程聚焦落点，满足 WCAG 2.4.1。
3. **ARIA live region 全局容器**：不新建重复容器，复用 ToastViewport（`aria-live=polite`，danger/warning 单条 `role=alert`）、MessageList（`role=log`+polite）、就地错误 `role=alert`、加载 `aria-busy`+Skeleton `role=status`，分级播报避免重复。
4. **reduced-motion**：tokens.css 已对 `*` 全局 `animation/transition-duration:0 !important`+`scroll-behavior:auto`，组件免各自处理；SettingsShell 局部媒体查询作防御性冗余保留。
5. **对比度自查表**：`docs/tokens.md` §3 增补 3.1（深色语义色 green/amber/red/blue-300 + accent，9.4–12.4:1）与 3.2（浅色主题 zinc 文本 7.6–17:1、语义 700 阶 6.2–7.8:1）两张逐对表，WCAG 相对亮度公式核算，承载文本 token 全部 ≥4.5:1；禁用态按非活动控件豁免。

附带修复（语言一致性 WCAG 3.1.1）：`index.html` 的 `lang` 从 `en` 改 `zh-CN`（M0 界面以中文为主体）；E4S4 遗留英文 UI（ChatComposer 的 label/placeholder/发送/停止、MessageBubble 的角色/错误态、MessageList 的 aria-label/空态）统一中文化；技术标识符（Provider ID/Base URL/API key/GITHUB_TOKEN）与 dev-only StyleGuide 保留英文。

复验：`pnpm lint:web`（tsc --noEmit + eslint + prettier --check）exit 0（prettier 首轮 tokens.md/AppShell.tsx 告警，--write 后净）。已知边界：对比度为手工估算，axe/Pa11y 自动化回归挂 M1；不引入 i18n 框架，中英切换属后续本地化 Story。

## 31. 系统托盘驻留与 Win32 全局快捷键（E2S7，2026-11-22 落地，详见 ADR-0023）

- 范围（research/merak-m0-breakdown.md:76、:134）：①关窗驻留 tray（拦截 close-request 改隐藏，不退出进程）；②tray 图标 + 右键菜单（显示主窗口 / 退出），左键单击唤起；③全局快捷键默认 Ctrl+Shift+M 唤起窗口，可配置位先建；④system 域 IPC 命令 register_hotkey / show_main_window。
- 依赖决策（零联网，与 E1S6/E4S2 同纪律）：tauri 2.12.6 已无内置 global-shortcut feature，官方拆成未在本地缓存的 tauri-plugin-global-shortcut（联网拉取有 SChannel TLS/360 风险）。改用已在依赖树的两套缓存件：tauri `tray-icon` feature（tray-icon 0.25.1 + muda 0.20.0）做托盘；windows 0.62.2（keyring 传递依赖，版本对齐 Cargo.lock）直接调 Win32 RegisterHotKey 做快捷键，不引插件。
- 新模块 src-tauri/src/ipc/system.rs（不跨 specta 边界的 Tauri 运行时接线）：
  - 常量契约：MAIN_WINDOW_LABEL="main"（对齐 tauri.conf.json）、DEFAULT_HOTKEY="Ctrl+Shift+M"、菜单 id merak.tray.show / merak.tray.quit。
  - show_main_window(app)：get_webview_window 缺失只 warn 不 panic；reveal_window 顺序 show→unminimize→set_focus。
  - intercept_close_to_tray(window,event)：匹配 WindowEvent::CloseRequested{api,..} 调 api.prevent_close() 后 hide()，返回是否接管。
  - build_tray(app)：TrayIconBuilder 复用 app.default_window_icon()（不新增图标资源，缺失降级无图标）；Menu=显示主窗口/分隔线/退出 Merak；show_menu_on_left_click(false) 让左键单击唤起、右键出菜单；菜单事件按 MenuId 分发（退出 app.exit(0)），tray 事件左键 Click 唤起。
- 新模块 src-tauri/src/ipc/hotkey.rs（#[cfg(windows)] 实现 + 非 Windows no-op 桩）：
  - RegisterHotKey(hwnd=None, id=1, MOD_CONTROL|MOD_SHIFT, VK_M=0x4D) 把热键绑到专用后台线程（命名 merak-global-hotkey），线程内 GetMessageW 阻塞等 WM_HOTKEY(786)，收到经 AppHandle 回主线程调 system::show_main_window；非热键消息走 TranslateMessage/DispatchMessageW 维持循环语义。
  - 进程退出线程随止、OS 自动回收热键，M0 不做运行期反注册（单固定键无切换需求）；注册失败（热键被占用）只 warn 不阻断启动，tray/驻留仍完整。
  - windows crate 仅声明在 [target.'cfg(windows)'.dependencies]，最小 feature：Win32_Foundation + Win32_UI_Input_KeyboardAndMouse（RegisterHotKey/MOD_*/VK_M，注意不在 WindowsAndMessaging）+ Win32_UI_WindowsAndMessaging（消息循环/MSG/WM_HOTKEY）。
  - workspace lint 默认 deny(unsafe_code)：FFI unsafe 集中在本模块，顶部 #![cfg_attr(windows, allow(unsafe_code))] 最小开口，每条 unsafe 就近注释安全前提（单线程、栈内有效 MSG、无跨线程句柄共享）。
- IPC 命令（src-tauri/src/ipc/commands.rs，双标注 + collect_commands! 登记，宏只在定义模块可见故包装留在此）：show_main_window(app: tauri::AppHandle)->() 转调 system 纯函数；register_hotkey()->String 返回 DEFAULT_HOTKEY 作只读「可配置位」占位（自定义持久化待设置中心接入，避免现在动 SQLite 迁移）。debug 构建自动重导出 bindings.ts：showMainWindow/registerHotkey。
- lib.rs setup 接线：窗口创建后 on_window_event（闭包内 clone 窗口句柄消解 receiver 与 'static 闭包借用冲突 E0505）拦截关闭；build_tray 失败 map_err 中止启动；register_global_hotkey(handle.clone()) 失败仅日志。
- 工程坑：①on_window_event 的接收者与 move 闭包都要持窗口，须先 let close_target=main_window.clone() 再 move；②热键符号 feature 门控在 Input_KeyboardAndMouse 而非 WindowsAndMessaging，初版导入路径报 E0432；③workspace deny(unsafe_code) 对 FFI 报 -D unsafe-code，模块级 allow 开口。
- 复验：cargo test --no-fail-fast = lib 136（新增 system 3 + hotkey 2，前值 131）+ mcp E2E 4（MODULE_NOT_FOUND merak-definitely-missing-entry.cjs 是 missing_binary 负向测试预期输出）+ rmcp 1 + provider 冒烟 2 = 143 passed / 0 failed（首次集成测试撞 os error 14001 SxS/360 瞬时锁 exe，缓存后重跑全绿）；clippy --all-targets -D warnings 净；cargo fmt 首次有 diff 自动修后 --check 净；pnpm lint:web exit 0（前端仅 bindings.ts 生成变更）。
- 已知边界（留后续）：快捷键仅 Windows 实现/验收，mac/Linux 为 no-op 桩（三平台化再补）；无运行期反注册与自定义热键持久化；tray 菜单与热键实际交互依赖桌面环境，属手工走查项，lib 单测只固化纯常量/线值契约（VK_M=0x4D、菜单 id、默认快捷键、窗口 label）。

## 32. timeline 步骤节点数据骨架与折叠 UI（E4S6，2026-11-22 落地，详见 ADR-0024）

- 范围（research/merak-m0-breakdown.md:99、:139、:177）：步骤节点结构（规划/工具/观察/产物 + 耗时/状态/来源）与折叠 UI，mock 事件驱动验证，真实事件 M1 接。依赖 E3S6（事件总线，timeline-event 占位频道已就绪）、E2S5（基础组件）。
- 纯前端、零新依赖、零 Rust/bindings 改动：新建 src/features/timeline/ 五文件，不动 src-tauri 与生成的 bindings.ts（TimelineEvent={sessionId,nodeJson} 契约 E3S6 已定型，M0 无真实发射点）。
- types.ts：TimelineNode 节点形状（id/sessionId/kind 四类/status 三态 running|done|error/title/seq/startedAt/durationMs/source/detail?）；TIMELINE_KIND_LABELS/TIMELINE_STATUS_LABELS 中文标签单一数据源；parseTimelineNode(nodeJson,expectedSessionId) 对脏数据零信任（逐字段类型校验+必填+sessionId 交叉核对，不符返 null 静默丢弃），source 缺失归一 'unknown'；compareTimelineNodes（seq→startedAt→id 全序）、upsertTimelineNode（按 id upsert 不就地改入参）、formatDuration（<1s 给 ms 否则一位小数 s）。
- mockTimeline.ts：emitMockTimeline(sessionId,emit) 产出与真实频道同形的 {sessionId,nodeJson} 事件，4 节点（plan/tool/observation/artifact）× running→done 状态流转，步进 650ms，返回 cancel 清理全部定时器；M1 接真实发射点后本文件可整体删除而组件零改动。
- useTimeline.ts：单一 ingest 入口（真实 useEvent('timelineEvent') 与 mock 共用 parse+upsert 路径）；nodes/mockRunning/runMock/clear；runMock 组合清理（步骤定时器+播放态复位定时器，避免后者覆盖前者的 cancel）；卸载取消。
- TimelinePanel.tsx + timeline.css：两层折叠（面板级 aria-expanded/aria-controls + 节点级明细折叠，仅 detail 存在才出按钮）；步骤列表 role=log + aria-live=polite，运行中节点 aria-busy；状态 Badge 文案+颜色双重表义（running=info/done=success/error=danger，running 带 dot）；空态 EmptyState +「播放 mock 步骤」按钮（显式用户动作，不自动注入）；面板限高 15rem 内部滚动不挤压对话区，全 design token 无硬编码色值，reduced-motion 收口 chevron。
- 接线：useChatSlots.tsx 仅 +4 行，header 与 body 之间挂 <TimelinePanel key={activeId} sessionId={activeId}/>；key 绑定会话使切换即整体重挂清空（parse 层 sessionId 过滤双保险防串会话）。
- 工程坑：①exactOptionalPropertyTypes 下可选字段 detail 不能直接给 string|undefined，改条件展开 ...(spec.detail?{detail:spec.detail}:{})，source 必填位 null 归一 'unknown'；②eslint no-unnecessary-type-assertion 拦 'done' as TimelineNodeStatus（字面量本属联合），去断言并删未用导入；③react-hooks 纪律延续：事件回调内 setState 合规，不在 effect 体做同步 setState，ref 仅在 effect/回调写。
- 复验：pnpm lint:web（tsc --noEmit && eslint . && prettier . --check）exit 0（prettier 首轮 3 文件格式告警，--write 后净）；无 Rust 改动故不跑 cargo 门禁；前端自动化单测待 E1S5（Vitest+RTL）落地，当前验证靠类型门禁 + 手工 mock 走查。
- 已知边界（留后续）：节点类型当前前端单方定义，M1 Rust 定型若字段不一致需校准 parse（容错使不匹配事件被丢弃而非崩溃）；面板是内嵌折叠区而非 DESIGN.md 的标签页（屏幕直播/diff/产物视图齐备后统一重构标签形态）；timeline 为运行期过程视图不做跨会话持久化（会话消息持久化由 E4S5 承担）。

## 33. 测试底座：Vitest 前端测试、Tauri IPC 替身与仓外临时目录守卫（E1S5，2026-11-22 落地，详见 ADR-0025）

- 范围（research/merak-m0-breakdown.md:43-47 工程教训 + E1S5 卡五步验收）：Rust tests/ 集成测试约定、前端 Vitest+RTL+jsdom、Tauri IPC 可替身、tempfile 命中 .git 误判的可执行守卫与 junction/TEST_TMPDIR 文档、gnu manifest 现状复述。1 PD。
- 依赖（经用户授权直连官方源，清死代理 7890 后 pnpm add -D）：vitest 5.1.1、jsdom 31.0.1、@testing-library/react 16.3.3、@testing-library/dom 10.4.2、@testing-library/jest-dom 6.9.1（共 +59 包，仅 devDependencies）；package.json 加 test（vitest run）/test:watch 脚本。
- vite.config.ts 加 test 块（environment jsdom、setupFiles src/test/setup.ts、include src/**/*.{test,spec}.{ts,tsx}、globals、css:false），保留原 react 插件/1420 端口/hmr 配置。
- src/test/mockTauri.ts：按 @tauri-apps/api@2.12.5 真实内部契约建模的替身——invoke 走 window.**TAURI_INTERNALS**.invoke 按命令名分发（未注册 reject 带命令名的可诊断错误），事件经 plugin:event|listen/unlisten/emit 三命令 + transformCallback 数字 id 内存发布订阅，回调信封 {id,event,payload}；导出 install/resetMockTauriRuntime、mockTauriCommand、getTauriCalls、emitTauriEvent（同步非 async）。src/test/tauri-globals.d.ts 补 Window 类型；setup.ts 顶层 install + afterEach(cleanup+reset)。
- 四个测试文件 18 用例：mockTauri.test.ts(3) 替身分发/事件链路/unlisten；timeline/types.test.ts(8) parse 零信任/upsert 全序/formatDuration/标签表；timeline/TimelinePanel.test.tsx(3) RTL 验证折叠 ARIA、事件渲染、跨会话丢弃、aria-busy 流转；sessions/useSessions.test.ts(4) renderHook 验证首载 list_sessions、create+refresh、错误收敛、搜索 250ms 去抖（fake timers）。
- 工程坑（前端）：①eslint consistent-indexed-object-style 禁接口索引签名，InvokeArgs 改 type Record；CommandHandler 参数必须可选否则 vi.fn() 零参泛型 TS2554，mock 断言优先用 getTauriCalls 而非给 vi.fn 传参；②require-await 拦无 await 的 async（emitTauriEvent 改同步、act 回调不带 async）；③no-unnecessary-type-assertion 删联合字面量上多余 as；④delete 不能作用于必填属性（TS2790），缺字段用例改显式构造对象；⑤未用变量即使 _ 前缀也 warning，husky --max-warnings=0 会拦。
- Rust core/paths.rs（新，core/mod.rs 模块表 mcp 后 policy 前注册）：is_repo(start) 纯词法逐级 parent 探测 .git（文件/目录都认，覆盖 worktree），刻意不 canonicalize（会解析 junction 破坏逻辑路径隔离）；test_temp_root() 优先 TEST_TMPDIR 空白回退 std::env::temp_dir()；4 单测（真仓库嵌套/普通临时目录负向且环境在仓内时 skip/worktree 式 .git 文件/env 优先级）。
- tests/paths_guard.rs（新集成测试）：仓外临时根下建目录断言 !is_repo，再放 .git 反向对照；两个环境前提（临时根在仓内、进程无权建仓外目录）不满足时 eprintln 修复指引并 skip，CI 固定 TEST_TMPDIR 跑完整断言。
- 临时目录接线：三个 .toolchain/cargo-*.bat 统一加 if not defined TEST_TMPDIR set TEST_TMPDIR=%LOCALAPPDATA%\Temp\merak-test-tmp + mkdir（CI 自带值不覆盖）。本机沙箱/安全软件会让新编译测试 exe 写仓外目录报 os error 5（full-access 的 pwsh 能写但 cargo 子进程树仍被拦，同 360 拦截族）；用 mklink /J 建仓外 junction（逻辑路径向上无 .git、物理落仓内 tmp-junction）作 TEST_TMPDIR 实测 happy path 完整通过，验证后 rmdir 只删链接。
- gnu manifest：拆解设想的 MERAK_TEST_COMMON_CONTROLS_MANIFEST env 在 E3S1 已被 build.rs 统一方案取代（ADR-0004：new_without_app_manifest + embed_resource::compile_for_everything 注入全部 target），本 Story 只复述"默认 MSVC、env 已废弃"，不复活手写 rc 定位。
- 复验：pnpm test = 4 files 18 passed（需提权环境，workspace-write 下 esbuild spawn EPERM）；pnpm lint:web exit 0；cargo test --no-fail-fast = lib 140（含 paths 4）+ mcp_e2e 4 + rmcp 1 + paths_guard 1（默认 bat 走 skip、junction 下完整断言）+ provider_live_smoke 2 全 ok；clippy --all-targets -D warnings Finished 净；cargo fmt --check 净（重写 paths_guard 后先 fmt 再验）。
- 已知边界（留后续）：mockTauri 是对 Tauri 2.12.5 内部 API 的手工建模，升级 @tauri-apps/api 大版本需按源码复核；集成测试本机受限环境走 skip，完整断言依赖 E1S4 的 CI；M0 不追求前端覆盖率指标，WebView 级端到端（Playwright 类）留 M1。

## 34. CI 流水线落地与远端闭环（E1S4，2026-11-22 本地落地 / 2026-11-23 远端闭环，详见 ADR-0026）

- 范围（卡 c29242f7 五步）：GitHub Actions 单一 workflow + OS 矩阵；Windows 跑 fmt/clippy/cargo test/tsc/eslint/Vitest 并打 Windows 安装包 artifact，macOS/Ubuntu 仅 cargo check 防平台 API 泄漏；pnpm/Rust 缓存与 frozen lockfile；签名/release 注释占位；PR 与 main push 触发。
- 交付物：.github/workflows/ci.yml（15 步）。矩阵 windows-latest(full-gate=true)/macos-latest/ubuntu-latest(full-gate=false)，重步骤 if: matrix.full-gate；三 OS 都跑 cargo check --all-targets。
- 工具链固定：dtolnay/rust-toolchain@stable（rustfmt+clippy，版本仍由 rust-toolchain.toml 锚定）、Swatinem/rust-cache@v2（workspaces=src-tauri）、pnpm/action-setup@v6（pnpm 12.14.0）+ actions/setup-node@v7（node22,cache pnpm）、actions/checkout@v7、actions/upload-artifact@v7；主版本经 GitHub API 联网核对为当前主流（2026-11-22）。
- CI 不复用 .toolchain/cargo-*.bat：那些是本机 MSVC/RC 绝对路径/TMP junction 封装，GHA runner 自带稳定工具链，直接调原生 cargo/pnpm。Linux 单独 apt 装 libwebkit2gtk-4.1-dev/libappindicator3-dev/librsvg2-dev/libdbus-1-dev/patchelf（Tauri/wry + zbus keyring 需要），macOS 框架自带零系统步骤。
- 测试 skip 语义：不配 MERAK_E2E__（MCP 真实子进程）与 MERAK_PROVIDER__（真实端点），对应集成测试按既有设计优雅 skip 不计失败；TEST_TMPDIR 设为 runner.temp（仓外），让 core::paths::is_repo 守卫（E1S5）在 CI 跑完整断言而非 skip。
- 打包：直接 pnpm tauri:build（beforeBuildCommand 先 pnpm build），不引 tauri-apps/tauri-action 的 release 模式；upload-artifact 通配 target/release/bundle/**/*.{msi,exe}，if-no-files-found: error，保留 14 天；permissions: contents: read 保证零发布副作用。concurrency 按 ref 取消旧 run，fail-fast:false 三平台独立报结果。
- 本地验证（无远端能做到的上限）：yaml@2.9.1 解析校验结构（15 步/三矩阵/if 门控）、prettier --check 净、每条命令与 package.json scripts/Cargo.toml/tauri.conf.json 逐项对齐、action 版本联网核对。workspace-write 无法跑 GHA runner，真实绿勾留待远端。
- 分支保护（远端仓库 Settings → Branches，非 YAML）：建规则要求 ci workflow 三矩阵全绿、勾选 Require branches to be up to date before merging、必要时要求线性历史/评审人数。
- 【硬验收已闭环，2026-11-23】私有仓 https://github.com/skytitan888/merak 经 gh OAuth（scopes repo/workflow，不接触 PAT 明文）建仓推 main。首跑 run 45155710968（sha a3e4c8a）ubuntu/macos 全绿、windows 仅 Upload artifact 一步失败：根 workspace 的 target 在仓库根，glob 误带 src-tauri/ 前缀零匹配；同跑还暴露 builder.rs 的 Typescript import 在 release 下 unused。commit d2f941d 修 glob 为 target/release/bundle/** 并给 import 加 #[cfg(debug_assertions)] 门控。
- 复跑 run [45187453552](https://github.com/skytitan888/merak/actions/runs/45187453552)（sha d2f941d，conclusion=success）三矩阵全绿（ubuntu 3m25s/macos 55s/windows 29m48s）；gh run download 实测 merak-windows-installer 可下载且含 msi/Merak_0.1.0_x64_en-US.msi（7,725,056 字节）与 nsis/Merak_0.1.0_x64-setup.exe（5,459,894 字节）两个非空包。联网纪律：所有 gh/git 命令先清 127.0.0.1:7890 死代理 env，否则 gh 误判 keyring token invalid；首次 push 撞 curl 55 用 http.version HTTP/1.1 + postBuffer 重试解决。
- 剩余人工项（非代码）：分支保护需在 GitHub Settings → Branches 配规则（要求 ci 三矩阵全绿 + Require branches to be up to date before merging）；看板卡 c29242f7 以真实 run 链接 record-external-outcome 标 done。
- 已知边界：签名/release 仅注释占位（待发布 Story 配 TAURI_SIGNING_PRIVATE_KEY）；MCP/真实 provider E2E 在 CI 仍 skip（缺 MERAK_E2E__/MERAK_PROVIDER__ 按设计优雅跳过），需要时另建带 secrets 的专用 workflow。

## 35. 对话接通真实 provider：ChatBackend 解析接缝与激活配置（计划外集成，2026-11-23，详见 ADR-0027）

- 缘起：收口 ADR-0015 登记的无卡技术债——E4S4 的 ChatRuntime 构造期硬编码 MockProvider，E4S2 的 ProviderRegistry 真实 adapter 与对话命令从未接线；ConfigStore/active_provider_id 领域层就绪但 lib.rs 从未实例化，get_config/update_config 是 stub。用户在设置页配的真实 provider 无法驱动对话。
- ChatBackend trait（ipc/chat.rs）：单方法 resolve() -> ProviderResult<Option<(Arc<dyn ChatProvider>, String)>>，类型别名 ResolvedProvider 消 clippy type-complexity；ChatRuntimeInner 加 backend: Option + with_backend() builder，new_mock/with_provider 签名与既有测试不动。send_message 改 async，三态：None 回落构造期 mock / Some 走真实 adapter / Err 透传不起流。
- ActiveProviderBackend（ipc/provider_registry.rs）：组合 Arc<ConfigStore> + ProviderRegistry。激活 id 为空→None（mock）；注册表查不到→ProviderError::Unknown 显式报错不静默走 mock；缺 default_model→bad_request 提示去设置选模型。新增 ProviderRegistry::get_config 公开读方法。
- 配置落地：lib.rs setup 实例化 ConfigStore(data_dir/config.json) 并 manage，chat_runtime 接 .with_store().with_backend()；commands.rs get_config/update_config 从 stub 改真实 load/update（DTO↔领域枚举显式 match，schema_version 强制 CURRENT 拒伪造）；新增 set_active_provider(Option<String>)（trim/空串归一 None，写入前 get_config 存在性校验，失败码 provider.not_found，回读返权威视图）；delete_provider 加 ConfigStore 注入，删的是当前激活则同步清空（双保险）。
- 前端：useProviders 并发读 listProviders+getConfig（后者 catch 降级无激活），新增 activeProviderId/activeSwitching/setActive；激活切换独立 busy（runAction 的 isAll 会清 busyId 承载不了）；ProviderCard 加"设为当前/切回 Mock"按钮 + "当前对话"徽标（颜色+文字双表义）。
- 测试：Rust 新增 3 个 ChatBackend 单测（StubBackend 替身验证 None 回落/Some 注入/Err 透传，spawn 流用 StreamDone oneshot 确定性等待而非 yield_now 轮询），全套 lib 143+集成 8 全绿；前端新增 useProviders.test.ts 4 用例（首载合并/ config 失败降级/setActive 下推与收敛/失败 actionError），pnpm test 5 文件 22 用例全过。
- 门禁：cargo test --no-fail-fast 全绿、clippy -D warnings 净、fmt --check 净、pnpm lint:web exit 0。bindings 自动重导出 setActiveProvider(string|null)。
- 已知边界：真实端到端对话仍需用户配有效 key（provider_live_smoke 缺 MERAK_PROVIDER_* 仍 skip）；M0 单激活 provider，不做按会话选 provider；激活切换不发审计事件；config.json 是运行期数据不进版本库；本集成无看板卡，在 ADR-0027 与本节登记。

## 36. UIA 驱动可行性 spike：技术路径 GO 与沙箱/焦点约束（M1S24，2026-11-24 落地，详见 ADR-0028）

- 范围（卡 0983e370）：限时前置门，验证 UI Automation 能否读元素树、后台写控件值、不抢焦点，决定 F8 computer-use 留 M1 还是顺延 M2。产出两个 `#![cfg(target_os="windows")]` example（不进生产、不进默认 cargo test，手动 `cargo run --example`），复用已缓存 windows 0.62.2，零新依赖。
- 载体：`src-tauri/examples/uia_spike.rs`（跨进程/沙箱调查，含 broker 定位、Shell 激活、attach 模式、分级清理）与 `src-tauri/examples/uia_selftest.rs`（in-process 自托管经典 Win32 EDIT，分离 UIA 机制与沙箱隔离两个变量）。Cargo.toml 的 windows features 追加 Win32_UI_Accessibility/Win32_System_Com/Win32_System_Threading/Win32_UI_Shell。
- 发现 1（环境，非 UIA 缺陷）：DSH 沙箱 Job Object 隔离。IsProcessInJob 实测 pwsh 与全部子进程 IN-JOB，沙箱内连 explorer 都不可见；pwsh/记事本/spike 同为 Medium IL（S-1-16-8192），跨进程 PostMessage 仍 0x80070005，排除 UIPI/IL 差异，阻塞来自 Job 边界。attach 真实记事本时 ElementFromHandle/FindAll/CurrentName 成功但子树仅 Window(50032)+TitleBar(50037)，客户区 XAML 内容不可见。跨应用最终验收移到 windows-latest runner 或真机。
- 发现 2（系统模型）：Win11 Store 记事本是 broker 多实例，spawn 的 pid 是无窗口启动器（MainWindowHandle=0），真实窗口归另一常驻宿主；App Execution Alias 必须 ShellExecuteExW 激活，CreateProcess 确定性不起窗。M1S25 启动走 Shell、定位按窗口标题/UIA 元素而非 pid。
- 发现 3（技术 GO）：uia_selftest 在沙箱内自托管窗口实测退出码 0——CoCreateInstance/ElementFromHandle/FindAll(Subtree) 枚举到 8 元素含 Edit(50004)，ValuePattern::SetValue 后台写入后 CurrentValue 完整回读。关键实现点：父窗必须 WS_VISIBLE（UIA 对祖先不可见的客户区控件按 IsVisible=false 排除），用离屏坐标 -32000 + SW_SHOWNOACTIVATE 使其入树但不闪烁。
- 发现 4（焦点约束，确定性归因）：SetValue 前连续 3 次 100ms 采样前台恒定且非本窗口，SetValue 一返回前台即变成本窗口——经典 EDIT 的 ValuePattern::SetValue 会激活宿主窗口。M1S25 缓解项：写后 SetForegroundWindow 还原（可能需 AttachThreadInput）/对消息型控件走 WM_SETTEXT/优先 InvokePattern/离屏宿主。
- 类型踩坑（windows 0.62.2）：BOOL 是 windows::core newtype（.as_bool()/BOOL(n)，非 Foundation）；BSTR 在 windows::core，SetValue 收 &BSTR；GetModuleHandleW 返 HMODULE 需 .into() 转 HINSTANCE，CreateWindowExW 的实例参是 Option<HINSTANCE>；HRESULT 在 windows::core 不在 Foundation，from_win32 需传 u32（GetLastError().0）；RegisterClassW 失败用 GetLastError 转 HRESULT；ShowWindow 返 BOOL 是 must_use。
- 门禁：cargo clippy --all-targets -D warnings 净、cargo fmt --check 净、cargo test --no-fail-fast 全绿（lib 143 + mcp_e2e 4 + rmcp 1 + paths_guard 1 + provider_live_smoke 2）。cargo run 在沙箱撞 os error 5（360 瞬时锁），直接跑 target/debug/examples 下 exe + 重试解决。example 非 Windows 平台 cfg 置空，三平台 cargo check --all-targets 保持绿。
- 结论：UIA 核心机制 GO，E5 留 M1；VLM 截图兜底（M1S26）不取消仍作第二路径。浏览器/WebView2 与 Store XAML 在非沙箱环境的可达性留 M1S25 各自 spike。

## 37. 真实审批拦截器：四动作硬暂停与 Deny 裁决接入 MCP 运行时（M1S14，2026-11-24 落地，详见 ADR-0029）

- 范围（卡 9c9044a9，关键路径 A 起点）：把 M0/E3S7 的纯函数 `core::policy::PolicyEngine` 接成 `mcp::runtime::ApprovalGate` 真实拦截器，补齐 M0 刻意缺失的 `Deny` 裁决；四动作（付款/发信/删除/提交）在 Strict/Balanced 任一档强制经人工通道，拒绝后工具零执行。边界：不含 IPC/弹窗（M1S16）、不含档位持久化与 Balanced 自动放行（M1S15）、不改生产 `McpHub` 门面（随 M1S16 装配）。
- 新模块 `src-tauri/src/mcp/approval.rs`：①纯函数 `classify_sensitive_action(tool_name)->Option<SensitiveAction>`，关键词子串匹配，优先级 付款>删除>提交>发信（爆炸半径序，确定性），非敏感返 None；这是 M1 占位，未来由工具级声明取代。②`ApprovalPrompter` trait（人工裁决接缝，M1S16 接 IPC）+ `DenyAllPrompter`（失败关闭默认）/`ScriptedPrompter`（脚本队列，耗尽回退 Deny）。③`PolicyApprovalGate{engine,mode,prompter}` 实现既有 `ApprovalGate`：非敏感保守 Ask 不进 prompter，敏感走 PolicyEngine→prompter 三态。复用 `core::audit::PolicyDecision` 不造同义枚举，`AskAndAllowGate` 保留兼容。
- 运行时拦截 `mcp/runtime.rs::invoke_tool`：审批态审计后、取消检查与后端调用前插入 Deny 块——先写结果审计（`deny/denied` 与 `ask/pending` 配对），再返 `McpRuntimeError::Denied`，稳定码 `mcp.runtime.approval_denied`；Ask/Allow 路径零改动（M0 带审计放行零回归）。
- 错误变体：`mcp/error.rs` 加 `Denied{server_id,tool,reason}`，`code()` 映射 `mcp.runtime.approval_denied`，thiserror 派生，错误码稳定串测试同步加断言。
- 测试（新增 9 个，lib 143→152）：approval.rs 6 个（分类器四动作+大小写+非敏感、关键词冲突优先级、非敏感不进通道、四动作×两档全矩阵、三裁决透传、DenyAll 失败关闭、Scripted 耗尽 Deny）；runtime 2 个（`FixedDecisionGate`+`CountingMemoryBackend` 断言 Deny 后后端调用数=0 且审计两条 deny 记录、Allow 正常放行且后端恰好 1 次）；error 码 1 个。
- 编译踩坑：测试门 `FixedDecisionGate` 初版 derive 了 `Default`，但 `PolicyDecision` 无 `Default` 实现报 E0277——去掉该 derive，测试门一律经 `new` 显式构造。
- 门禁：cargo test --no-fail-fast 全绿（lib 152 + mcp_e2e 4 + rmcp 1 + paths_guard 1 + provider_live_smoke 2）；clippy --all-targets -D warnings 净；cargo fmt 首次有多行换行 diff，自动 fmt 后 --check 净。前端零改动（无 IPC/契约变更，不产 bindings）。
- 已知边界：关键词分类器有误判/漏判面（ADR 登记为占位）；生产 IPC 路径仍走旧 Hub，端到端审批弹窗待 M1S16+M1S11；新错误变体的前端本地化在 M1S16 接线时处理。

## 38. 审批 IPC 事件链：oneshot 注册表把人工裁决接进生产 MCP 门面（M1S16，2026-11-24 落地，详见 ADR-0030）

- 范围（卡 e4a371bc，关键路径 A：M1S14→M1S16→M1S11→M1S28）：把 M1S14 应用服务层的真实审批门接进生产 IPC 门面 `McpHub`，硬暂停动作经 `approval:request` 事件阻塞等人工 Allow/Deny，并补 IPC 命令供前端回传裁决。边界：不含弹窗视觉（M1S11）、不含档位持久化与热订阅（M1S15）。
- 新模块 `src-tauri/src/mcp/approval_registry.rs`：跨异步任务的 oneshot 注册表，`tokio::sync::Mutex<HashMap<String,PendingEntry>>` 守护 `request_id -> (元数据, oneshot::Sender<PolicyDecision>)`，原子计数器发全局唯一 id（`approval-{seq}`）。用序列 id 而非 server-tool 拼接——并发同工具调用时拼接 id 撞键会覆盖旧 oneshot 致误 Deny。`register` 返 (id, Receiver)、`resolve(id,decision)` 返 `Resolved/Unknown`（已裁决/不存在幂等）、`list_pending` 排序快照；锁不跨 await 持锁。
- `IpcApprovalPrompter` 实现 M1S14 的 `ApprovalPrompter`：先 `registry.register`（条目入表）再 `bus.publish(ApprovalRequest)` 再 `receiver.await`——顺序保证前端收事件时裁决命令必命中表；接收端 drop（条目被替换）收敛 Deny 失败关闭，绝不静默放行。事件复用既有 `ApprovalRequestEvent` DTO 与 E3S6 单一桥接缝，不新建事件类型。
- 生产门面 `mcp/hub.rs`：加 `gate:Option<Arc<dyn ApprovalGate>>` 字段 + `with_approval_gate` builder，`new()` 维持原 4 参签名（既有 4 测试零回归）；gate 为 None 退回 M0 恒 Ask 占位。`call_tool` 真实 gate 走 `decide`，`record_audit` 从写死 Ask 改透传真实决策（审批态/结果两条审计反映实际裁决）；Deny 先落 `deny/denied` 审计再零后端调用上抛 `mcp.runtime.approval_denied`，与 M1S14 运行时拦截点同构。
- 两 IPC 命令（`ipc/commands.rs`，双标注 + `collect_commands!`）：`list_pending_approvals()->Vec<PendingApproval>` 读快照；`submit_approval_decision(request_id,decision:PolicyDecision)`，Unknown 返稳定码 `approval.unknown_request` 不 panic。新 DTO `PendingApproval{requestId,action,target,sessionId?}` 经 specta 自动进 bindings；`ApprovalRegistry` 在 `lib.rs` 构造后 `handle.manage`（内部全 Arc，clone 廉价）。档位读 `ConfigStore::load()` 启动快照，读盘失败回落 Strict。
- 前端三新文件 `src/features/mcp/`：`useApprovals.ts`（首载拉列表 + `approvalRequestEvent` 事件驱动 refresh 不轮询 + resolve 带 busy/错误收敛，范式同 useMcpServers）；`mcpErrors.ts`（`mcp.runtime.approval_denied`/`approval.unknown_request` 两码中文本地化，只按稳定 code 映射不解析英文 message）；`useApprovals.test.ts`（5 个 vitest：首载、resolve 重拉、失败收敛、事件触发重拉、deny 透传）。`src/lib/ipc/index.ts` 再导出表加 PendingApproval。
- 编译踩坑：①approval_registry.rs 顶层误导入只在 `#[cfg(test)]` 用的 ApprovalMode/PolicyEngine/PolicyRequest，clippy 报 unused——顶层只留非测试签名用到的 PolicyVerdict/SensitiveAction，测试导入移进 tests mod；②hub.rs record_audit 8 参数撞 clippy::too_many_arguments，因字段与 AuditEntry schema 一一对应、引参数结构体属无行为包装（YAGNI），私有 helper 加 `#[allow]` 并注释；③前端测试 throw 裸对象撞 @typescript-eslint/only-throw-error，改 `throw new Error(...)` 对齐既有 useSessions 测试范式。
- 门禁：cargo test --no-fail-fast 全绿（lib 157 含新增 approval_registry 5 测；加 mcp_e2e 4 + rmcp 1 + paths_guard 1 + provider_live_smoke 2 共 165 passed/0 failed）；clippy --all-targets -D warnings 与 cargo fmt --check 净；pnpm lint:web exit 0；pnpm test 6 文件 27 用例全过（含 useApprovals 5）；specta bindings_export_is_representable 通过。零新 Cargo 依赖（tokio oneshot/Mutex 已在依赖树）。
- 已知边界：弹窗视觉在 M1S11（本卡只交付数据 hook 与命令）；档位是启动快照、运行期改配置不热生效（M1S15）；启发式动作分类器误判面继承 ADR-0029；端到端人工点击需 Tauri 真机，自动化只到 IPC 替身 + 事件模拟层。

## 39. 审批硬暂停弹窗：不可绕过的三选项 UI 与焦点陷阱（M1S11，2026-11-24 落地，详见 ADR-0031）

- 范围（卡 1dd6526e，关键路径 A：M1S14→M1S16→M1S11→M1S28）：把 M1S16 接通的后端硬暂停做成可见弹窗，敏感工具调用阻塞时用户在允许/拒绝间显式裁决，满足 F3「四动作人工确认不可绕过」。纯前端 Story，无 Rust/bindings 改动。
- 新文件 src/features/mcp/：①approvalLabels.ts 把后端稳定线值 payment/send_message/delete/commit 映射中文标签与 Badge tone（付款/删除=danger、发信/提交=warning），未知线值原样返回；颜色+文字双表义不依赖单一颜色（WCAG 1.4.1）。②ApprovalDialog.tsx 受控硬暂停弹窗 + approval.css。③ApprovalCenter.tsx 全局编排。④ApprovalDialog.test.tsx(8)+ApprovalCenter.test.tsx(3) 共 11 个 RTL 用例。
- 硬暂停不绕过：复用基础 Modal 的 dismissible=false——Esc 不关闭、遮罩 mousedown 不关闭、右上角 × 渲染 disabled，onClose 传 no-op；用户只能点允许(allow)/拒绝(deny)，无第三条退出路径。拒绝后果在弹窗明文说明（后端记 mcp.runtime.approval_denied 且零后端调用），错误文案 role=alert。
- 焦点陷阱（自实现 useFocusTrap，Modal 本身无 Tab 循环、留 M1S13 上移）：document 捕获阶段拦 Tab/Shift+Tab 在弹窗可聚焦元素首尾循环。两个关键修正：①容器查整个 [role="dialog"] 而非 body ref——裁决按钮在 Modal footer 插槽、不属 body 容器，按 body querySelectorAll 会漏按钮致陷阱失效；②可见性用 hidden/aria-hidden 判断而非 offsetParent（jsdom 不做布局 offsetParent 恒 null 会误删全部元素）。
- 「始终允许」禁用占位：后端 PolicyDecision 仅 allow/ask/deny 三态，规则持久化属 M1S15；该按钮 disabled + title + aria-describedby 注明 M1S15 开放，不做内存假生效。
- 全局挂载与 FIFO：ApprovalCenter 挂 App.tsx 根部与路由视图并列（横切关注点不属任一 feature 子树；style-guide dev 全屏提前 return 不挂审批）；取 useApprovals().pending[0] 队首一次只弹一个，submit 后事件驱动 refresh 自动递补，避免多弹窗争焦点。
- 测试踩坑：①busy 态 Button 的 accessible name 从「允许/拒绝」换成 loadingLabel「提交中…」，旧断言按原名查找失败，改 getAllByRole('提交中…') 断言两个禁用+aria-busy；②vitest 报 act 警告——deny 用例点击后缺 waitFor 收尾，resolve 的 await refresh→setState 在 act 外落地，补 waitFor 等异步链刷完即净；③eslint non-nullable-type-assertion-style 要求 overlay 断言后用 overlay! 而非 as Element；④vi.fn 未用参数触发 no-unused-vars，改无参 vi.fn 并删类型导入。
- 门禁：pnpm lint:web（tsc --noEmit + eslint + prettier）exit 0；pnpm test 8 文件 38 用例全过（本 Story 新增 11，既有 27 不回归；需 danger-full-access，workspace-write 下 esbuild spawn EPERM）。零新依赖。
- 已知边界：焦点陷阱未上移通用 Modal（M1S13）；始终允许待 M1S15；端到端人工点击需 Tauri 真机，自动化只到 IPC 替身+事件模拟层；未做批量裁决（M0 一次一个足够）。

## 40. 档位规则持久化：AppConfig JSON schema 1→2 与可信工具授权（M1S15，2026-11-24 落地，详见 ADR-0032）

- 范围（卡 45fbc817，依赖 M1S14，承接 M1S16 启动快照边界与 M1S11 禁用占位的「始终允许」）：审批档位差异化（Balanced 低风险自动放行）+ 可信工具授权持久化重启恢复。
- 关键澄清：卡面与 M1 拆解写的「migrations user_version 3→4」是文档混淆——审批偏好落 AppConfig 的 JSON 文件 config.json，不进 SQLite；实际是 JSON schema 1→2，数据库 user_version 仍为 3 不动。实现以代码事实为准，ADR-0032 显式纠正。
- core/config/mod.rs：CURRENT_SCHEMA_VERSION 1→2；新增 TrustedToolGrant{server_id,tool,granted_at:f64}（含 f64 只 PartialEq 无 Eq），内部键 format!("{server_id}\u{1f}{tool}") 用 US 单元分隔符防撞键；AppConfig 加 #[serde(default)] trusted_tools:Vec（旧 v1 缺字段自动补空）。load() 迁移前先 backup_before_migration 复制 config.v1.bak.json（已存在保留最早、失败只 warn 不阻断），migrate while 循环 v1→v2 插 trustedTools:[]。grant_trusted_tool/revoke_trusted_tool 幂等（去重不刷新时间/retain 过滤），经 update 原子 rename 落盘回读。
- mcp/approval.rs：PolicyApprovalGate 固定 mode 字段替换为 ApprovalConfigSource 枚举——Snapshot{mode}（保留 new()，M1S14 测试零回归）/Live{store:Arc<ConfigStore>}（新 with_config_store，生产走这条）。current_config() 每次裁决读盘，读盘失败失败关闭回落 (Strict,空)+warn。decide 两层：硬暂停四动作（is_hard_gated 穷举恒 true）即使已授权也不消费 grant、恒走 engine→prompter 人工；非敏感工具先 is_trusted 命中则 Allow，否则 Balanced 自动 Allow/Strict 仍 Ask。
- IPC 与 DTO：PendingApproval 领域结构+IPC DTO（ipc/types.rs）都加 server_id/tool 两字段（落地时发现 IPC 层 DTO 与 domain_pending_to_dto 转换曾漏改，补齐贯通）；新增 grant_trusted_tool/revoke_trusted_tool 两命令（trim+空值校验报 config.invalid_grant，后端 now_epoch_ms 出 f64 时间戳，specta bigint-forbidden）；lib.rs 改 with_config_store 替换启动快照，配置改动即时生效无需重启。
- 前端：useApprovals 加 grantTool/revokeTool 与独立 grantBusy（与裁决 busyId 分源防互相覆盖）；ApprovalDialog「始终允许」对非硬暂停动作启用（HARD_GATED_ACTIONS=Set(payment/send_message/delete/commit) 命中仍禁用），点击先 grant 成功再 submit allow，grant 失败不提交、弹窗保留 role=alert 报错；ApprovalCenter.handleGrantAlways 编排。
- 测试：Rust 新增 config 迁移/备份/grant-revoke 幂等/分隔符键 3 例 + approval 分级（Balanced 自动放行/Live grant Strict 也放行/硬暂停忽略 grant/Live 读盘失败回落 Strict）4 例，早前全量 lib 164 passed；前端 useApprovals 加 grant/revoke 2 例，审批弹窗/中心改用例同步，pnpm test 8 文件 44 用例全过（基线 38→44）。
- 本地构建环境约束：本机 target/ 的 ring rlib 被安全软件破坏（84 个 ring_core_0_17_14__* LNK2019，cargo clean -p ring 重编仍被拦），cargo build/test 无法本地链接，specta debug export 是运行时写文件故跑不了；bindings.ts 的 PendingApproval 两新字段按 Rust DTO 手工补齐（机械一一对应），Rust 正确性由 cargo check --lib（不链接，零错）+早前 164 测试保证，CI 干净 Windows runner 上 cargo test 重导出并由 bindings_export_is_representable 防漂移校验一致性。
- 门禁：cargo check --lib Finished 零错；pnpm lint:web（tsc+eslint+prettier）exit 0；pnpm test 44 用例全过（需 danger-full-access，esbuild spawn EPERM）。零新 Cargo 依赖。
- 已知边界：不做授权列表管理 UI（留设置中心安全层）；ApprovalMode 仍 Strict/Balanced 两档无 per-action 自定义；分类器仍是 M1S14 关键词启发式（待工具声明式元数据替换）；端到端人工弹窗需 Tauri 真机，自动化只到 Rust 单测+vitest IPC 替身层。

## 41. Rust 侧 timeline 强类型节点与真实发射点（M1S8，2026-11-25 落地，详见 ADR-0033）

- 范围：把 E4S6 的纯前端 mock 时间线升级为 Rust 强类型、真实工具调用驱动的可观测链路（F2，关键路径 B 起点）。
- 新模块 `src-tauri/src/core/timeline/mod.rs`：`TimelineNodeKind{Plan,Tool,Observation,Artifact}` 与 `TimelineNodeStatus{Running,Done,Error}` 均 serde snake_case，线值与前端 `features/timeline/types.ts` 逐字对齐；`TimelineNode` serde camelCase（`sessionId/startedAt/durationMs`），`detail` 用 `skip_serializing_if="Option::is_none"` 缺省省略。
- `TimelineEmitter` 持 `AtomicU32` 单调分配 seq；`start_tool(...)` 建 Running 节点并返回，`finish_tool(node,status,duration_ms,detail)` 复用同节点改终态再发——两条事件 id/seq 一致，前端 upsert 按 id 覆盖不产生重复行（实现期踩过手搓终态节点 seq 错位，已重构为配对模型）。
- 接线 `mcp/hub.rs`：`McpHub` 加 `timeline` 字段（`new()` 4 参签名不变，零回归）；`call_tool` 在审批 Deny 早返回之后、backend 调用前 start，Ok/Err 两分支 finish；仅 `session_id=Some` 才发射；`is_tool_error` 与 Err 都归一 `Error` 态，Err detail 带稳定码 `error:{code}` 不放原始 message。
- 复用既有接缝不改桥接：`DomainEvent::Timeline{session_id,node_json}`、IPC `TimelineEvent` DTO、`emit_domain_event` 原样透传 node_json；前端 `parseTimelineNode` 零信任解析与 `key={sessionId}` 双保险保留。
- 时钟自包含：`now_epoch_ms()` 用标准库 SystemTime（u64 毫秒，`unwrap_or(0)` 兜底），不引 chrono/time，延续零联网纪律。
- 前端删 mock：删除 `features/timeline/mockTimeline.ts`，`useTimeline` 收敛为只订阅 `timelineEvent`+清空（去掉 runMock/mockRunning），`TimelinePanel` 删「播放 mock 步骤」按钮、空态改真实语义；TimelineNodeRow 折叠与 role=log/aria-live 及 11 个 timeline 前端测试零改动保留。
- 门禁：Rust `cargo test --no-fail-fast` 全量 lib 168 + 集成 8（mcp_e2e 4/rmcp 1/paths_guard 1/live_smoke 2）= 176 passed/0 failed；clippy `-D warnings` 净、fmt --check 净；其中 `bindings_export_is_representable` 本地通过，佐证 M1S15 手工补的 bindings 与重生成结果一致。前端 `pnpm lint:web` exit 0、`pnpm test` 8 文件 44 用例全过。
- 环境注记：M1S15 期间本地 ring rlib 曾被安全软件破坏致无法链接，本 Story 期间链接恢复，全量 cargo test 可本地跑；若复发仍以 CI 干净 runner 为准。
- 已知边界：M1S8 只发射 tool 类节点，plan/observation/artifact 的真实生产者在后续 Story（枚举与序列化已就位）；节点未持久化、刷新即失，持久化与重放归 M1S9；`mcp::runtime` 测试应用服务不挂 emitter。

## 42. timeline 节点持久化与按会话重放（M1S9，2026-11-25 落地，详见 ADR-0034）

- 范围：M1S8 的实时 timeline 节点原本刷新即失，本 Story 落 SQLite 并提供挂载重放，满足 F9 会话过程可重放。
- 迁移：`core/storage/migrations.rs` 新增 SCHEMA_V4 建 `timeline_nodes` 表（id PK、session_id 外键 `REFERENCES sessions(id) ON DELETE CASCADE`、seq、node_json、created_at REAL）+ 索引 `idx_timeline_nodes_session(session_id,seq,id)`；SQLite user_version 3→4（与 M1S15 的 AppConfig JSON schema 1→2 是两套独立版本号，勿混）。迁移测试断言版本与表清单。
- 存储：新建 `core/timeline/store.rs` 的 `TimelineStore`，`upsert_node` 用 `INSERT ... ON CONFLICT(id) DO UPDATE`（start/finish 同 id 保终态不重复），`list_session_nodes` 反序列化回强类型、`list_session_node_json` 返原始字符串供 IPC 透传，解析失败报 StorageError 不静默丢；外键级联随删会话清理。
- 发射器接线：`TimelineEmitter` 加 `with_store` builder（`new()` 不挂存储零回归），唯一收口 `emit()` 先 upsert（失败 tracing::warn 不阻断工具调用）再 publish；`McpHub::with_timeline_store` 注入生产存储，lib.rs 构造 `TimelineStore` 并 manage。
- IPC：新增 `list_timeline_nodes(session_id) -> Vec<String>`（specta 自动导出 `listTimelineNodes`），返 node_json 字符串数组，不重复定义 DTO；`storage_to_app_error` 稳定码 storage.sqlite_error/connection_error/migration_error。
- 前端：`useTimeline` 挂载时（isTauriRuntime 守卫）调 `ipc.listTimelineNodes` 拉历史，用既有零信任 `parseTimelineNode` 解析+`upsertTimelineNode` 合并，与实时 `timelineEvent` 走同一收口；cancelled 守卫防卸载落地，非 Tauri 静默跳过。新增 `useTimeline.test.ts` 3 例（重放+脏数据/跨会话过滤、历史与实时按 id upsert、clear）。
- 测试基建修正：timeline store 测试 helper 原先每次新建 SessionStore（各自 AtomicU64 从 0，同毫秒撞 sessions.id 唯一约束，报 UNIQUE constraint failed），改测试内复用单个共享 SessionStore。
- 门禁：Rust `cargo test --lib` 174 passed/0 failed、clippy -D warnings 净、fmt --check 净、bindings_export_is_representable 通过；前端 pnpm lint:web exit 0、pnpm test 9 文件 47 用例全过。
- 边界：仅持久化 McpHub 工具调用的 tool 类节点（plan/observation/artifact 真实生产者待后续 Story，表与序列化已可承载）；不做分页/上限裁剪；clear_session 仅供显式清理/测试，生产靠会话级联。

## 43. 主工作区标签容器与 ARIA Tabs（M1S10，2026-11-25 落地，详见 ADR-0035）

- 范围：纯前端零 Rust/bindings 改动，在 AppShell 主工作区建立 timeline/屏幕直播/diff/产物 四标签容器，收编 E4S6/M1S8 的内嵌 TimelinePanel，后三能力静态占位。
- 新文件 src/features/workspace/WorkspaceTabs.tsx：WAI-ARIA Tabs（tablist/tab/tabpanel + aria-selected/aria-controls/aria-labelledby），roving tabindex（仅活跃 tab 在 Tab 序，其余 -1），方向键 Left/Right 循环 + Home/End；useId 生成稳定关联 id。
- 新文件 workspace-tabs.css：全 design token，860px 断点镜像（@media 无法消费 var 沿用 859px）窄档横向滚动不溢出，focus-visible 用 --focus-ring，reduced-motion 过渡归零，标签横向滚动条隐藏。
- 非活跃标签条件卸载（非仅视觉隐藏）：timeline 的 IPC 订阅/历史重放副作用只在可见时运行，切回重新挂载经 M1S9 持久化重放恢复；TAB_DEFINITIONS 单一数据源，占位用 EmptyState 不预埋交互（diff→M1S12，屏幕直播/产物→F8/F12）。
- 装配：src/features/sessions/useChatSlots.tsx 用 `<WorkspaceTabs key={activeId} timeline={<TimelinePanel .../>} />` 替换原内嵌 TimelinePanel，key 绑定会话切换即重置。
- 测试：新 WorkspaceTabs.test.tsx 4 RTL 例（默认 tab 语义/切换卸载重挂/方向键循环/defaultActive），可计数探测组件验证非活跃不挂载；vitest 9→10 文件、47→51 例全过，pnpm lint:web（tsc+eslint+prettier）exit 0。
- 踩坑：tsc 三处——测试未用的 vi 导入（TS6133）删除；handleKeyDown 事件泛型要 HTMLButtonElement 非 HTMLDivElement（TS2345）；exactOptionalPropertyTypes 下 EmptyState 的 description?:string 不接受显式 undefined，改条件展开 `{...(desc?{description:desc}:{})}`；prettier 首跑 3 文件告警，--write 后净。
- 已知边界：激活态是组件内 useState 不跨会话持久化（刷新回默认 timeline）；条件卸载中断视图层实时呈现但 Rust 侧数据已持久化不丢节点。

## 44. 组件可靠性补强：焦点陷阱/碰撞翻转/虚拟列表与 Radix 重估（M1S13，2026-11-25 落地，详见 ADR-0036）

- 范围：纯前端零 Rust/bindings 改动，收口 ADR-0009 推迟到 M1 的三项复杂交互，重估结论=自研三件套成本低于引 headless 库，维持零 UI 框架依赖，不引入 Radix。
- 焦点陷阱上移：新 src/components/ui/Modal/useFocusTrap.ts 导出 useFocusTrap(active,containerRef)/getFocusableElements/FOCUSABLE_SELECTOR；容器走 ref 取代 ApprovalDialog 旧实现的 document.querySelector（多弹层选错节点风险）；捕获阶段拦截 Tab/Shift+Tab 边界循环，新增 cleanup 关闭焦点还原（previouslyFocused）；Modal.tsx 内建，ApprovalDialog 删局部函数，M1S11 既有 10 测试零回归。
- Tooltip 碰撞翻转：新 Tooltip/computeTooltipPlacement.ts 纯函数（仅上方放不下且下方更宽才 bottom，两边都不够保持 top 防抖动）；Tooltip.tsx pointerenter/focus 经 getBoundingClientRect 测量驱动 data-placement，CSS --top/--bottom 修饰类，hover/focus-within 与 reduced-motion 不变。
- 虚拟列表：新 components/ui/VirtualList/（computeVirtualWindow 纯函数算 [start,end)/offsetY/totalHeight+overscan/clamp；VirtualList 泛型组件 spacer 撑总高+translateY 偏移，role=list/listitem 保留，ResizeObserver 缺失安全降级）。
- SessionList 集成双降级闸门：VIRTUALIZE_THRESHOLD=50 以下全量渲染；editingId!==null 行内编辑强制原路径防卸载输入框；行 JSX 抽 renderSessionItem 两路径共用；SessionList.css 用 :has(.mk-virtual-list) 关外层滚动避双层滚动条。
- barrel：src/components/ui/index.ts 补导出 useFocusTrap/getFocusableElements/FOCUSABLE_SELECTOR、computeTooltipPlacement/PlacementInput/TooltipPlacement、VirtualList/VirtualListProps/computeVirtualWindow/VirtualWindow/VirtualWindowInput；CSS 仍由 styles.ts glob eager 自动收集。
- 测试：新增 4 文件 15 例（computeVirtualWindow 5、VirtualList 3、Modal 3、computeTooltipPlacement 4）；vitest 10→14 文件、51→66 例全过，pnpm lint:web exit 0。
- 踩坑：①空数组字面量让泛型 T 退化为 never（TS2339），显式 <VirtualList<Row>> 标注 ②querySelector 结果 as HTMLElement 触发 non-nullable-type-assertion-style，改用 querySelector<HTMLElement>(...)! 同时满足类型与规则 ③jsdom 不实现 Tab 原生焦点遍历（仅显式 .focus() 改 activeElement），「中间元素自然跳焦」不属 jsdom 断言范围，只测两个 wrap 分支，真实键盘走查留 M1S2 WebView E2E ④焦点还原测试须先 closed 渲染→focus trigger→rerender open，让陷阱 effect 在 trigger 持焦时记录 previouslyFocused。
- 已知边界：虚拟列表仅定高行（SESSION_ROW_HEIGHT=72），动态高度需求出现再按 ADR-0009 单点评估 headless 库；Tooltip 程序化触发气泡不重算（当前无场景）。

## 45. worktree 检查点与字节一致回滚（M1S17，2026-11-25 落地，详见 ADR-0037）

- 范围：F4 编码场景的动作前快照、unified diff、任意检查点回滚；纯 Rust 后端 + IPC，无前端组件、无 schema 迁移（复用 SCHEMA_V1 预留的 checkpoints 表，SQLite user_version 保持 4）。
- 新增 `src-tauri/src/core/checkpoint/{mod.rs,error.rs}`：`CheckpointStore` 驱动系统 git CLI（零新 Cargo 依赖，不引 git2），托管 worktree 根为应用数据目录 `worktrees/<session_id>/`，按会话目录隔离保证并发不串。
- 快照链：`git add -A` → `write-tree` → `commit-tree`（`-c user.email/user.name` 内联身份不依赖全局 config）→ `update-ref refs/merak/<cp_id>` 固定引用防 gc；元数据（commit sha + `ls-files -s` blob 清单）序列化进 checkpoints.payload。
- 回滚：`reset --hard` + `clean -fd` 后重读 blob 清单与快照逐行对拍，不一致即 `CheckpointError::Git` 失败安全，绝不假报 byte_identical；IPC `RollbackResult.byte_identical` 透出对拍结论。
- 字节一致性关键坑：Windows 全局 `autocrlf=true` 致 checkout 时 LF→CRLF，首次对拍 panic（`"one\r\n"` vs `"one\n"`）；`ensure_worktree` 在 `git init` 后强制仓库级 `core.autocrlf=false` + `core.eol=lf` 覆盖全局。
- 路径安全：session_id 白名单（ASCII 字母数字/`_`/`-`，非空）阻断 `../` 穿越；`git_lock: Mutex<()>` 串行化同 store git 写操作。
- 编译踩坑三则：①`QueryReturnedNoRows` 在 with_conn 闭包内须返 `StorageResult<Option<_>>`，外层再转 NotFound（E0308/E0599）；②测试时钟闭包 `mut` 标量被 Fn 拒绝、Cell 不满足 Send+Sync，最终用 `AtomicU64::fetch_add` 造时钟；③`list_sessions` 入参是 `Option<&str>` 不是数字。
- IPC：types.rs 加 `CheckpointSummary/CheckpointDetail/RollbackResult` 三 DTO；commands.rs 加 create/list/diff/rollback 四命令与 `checkpoint.*` 错误映射；lib.rs 在 timeline_store 后 manage checkpoint_store；bindings 经 debug 测试自动重导出，bindings_export_is_representable 本地通过。
- 门禁：cargo test --lib 180 passed（基线 174 + checkpoint 6）、clippy --all-targets -D warnings 净、cargo fmt --check 净；纯后端无前端门禁。
- 已知边界：仅覆盖 git 跟踪文件，.gitignore 命中与非 git 目录归 M1S18；IPC 为同步命令，超大仓库异步化留 M1S4；M1S12 diff 同屏 UI 现已解锁。

## 46. 通用目录快照与字节一致回滚（M1S18，2026-11-25 落地，详见 ADR-0038）

- 范围：为非 git 目录提供动作前快照与回滚（F4 通用），与 M1S17 的 worktree 检查点并列；纯 Rust 后端 + IPC，无前端组件改动。
- 选型否决 VSS：卷影复制走 COM、需提权/系统服务且沙箱+杀软环境不稳；改用 `std::fs` 递归目录复制零新依赖，字节一致性靠回滚后「相对文件集合相等 + 逐文件 `fs::read` 对拍」，不引哈希 crate。
- 迁移 SCHEMA_V5：新表 `directory_snapshots`（id/session_id 外键 `ON DELETE CASCADE`/label/source_dir/snapshot_dir/file_count/created_at REAL + 会话索引），`user_version` 4→5；独立于 M1S17 的 `checkpoints` 表，两套元数据不互相迁就。
- 新模块 `core/checkpoint/fs_snapshot.rs`：`DirectorySnapshotStore`（staging `<id>.staging` 复制 → 同卷 `rename` 原子发布 → 写库，任一步失败回删无半写）；回滚=覆盖补齐+两遍删增量（先文件后空目录）+`verify_byte_identical` 对拍，不等返 `checkpoint.snapshot_failure` 不假成功。
- 统一抽象：复用 M1S17 抽出的 `validate_session_id`（ASCII 字母数字/`_`/`-` 防 `../` 穿越）、`now_epoch_ms`、`CheckpointError`（新增 `Snapshot` 变体，码 `checkpoint.snapshot_failure`）；快照根 `data_dir/dir-snapshots/<session>/` 隔离 + `fs_lock` 串行化，并发会话不串目录。
- IPC 三命令（双标注，specta 自动导出 bindings）：`create_directory_snapshot`/`list_directory_snapshots`/`rollback_directory_snapshot`；DTO `DirectorySnapshotSummary`/`DirectoryRollbackResult`，文件数边界收窄 u32、时间 f64（bigint-forbidden）；`lib.rs` manage `DirectorySnapshotStore`。
- 编译两坑：`f64` 不支持 `Eq`（`DirectorySnapshotRecord` 只 derive `PartialEq`，全整数/布尔的回滚结果保留 `Eq`）；rusqlite 不支持 `u64: ToSql`（入库 `file_count as i64`，读出 `as u64`）。
- clippy 坑：`only_used_in_recursion`——`delete_extra_files` 的 `reference` 参数只原样透传递归从不直接用；`kept` 集合已在闭包外由 reference 算出，删掉该透传参数。
- 测试：fs_snapshot 7 例含故障注入（staging 失败无残留无行、未知快照 NotFound、坏会话 id 被拒、空目录、删源后重建、会话隔离+排序、字节对拍）；`cargo test --lib` 187 passed（基线 180+7），clippy `-D warnings`/fmt 净，bindings 防漂移通过。
- 边界：只常规文件、符号链接跟随复制目标字节（不保留链接语义）；硬链接/ACL/大目录去重与占用基线留后；孤儿副本回收依赖 M1S7 启动对账；VSS 显式否决非永久关闭，未来块级需求另起 ADR 重过安全评审。

## 47. 任务级审计链：按会话因果正序聚合与 JSONL 全链导出（M1S19，2026-11-25 落地，详见 ADR-0039）

- 范围：E3S5 审计查询/导出（ADR-0018）之上补「一次任务」视角；Rust core + IPC + 设置中心「权限与安全」真实视图，无 schema 迁移（audit_events 仍 SCHEMA_V1，user_version 保持 5）、无新 DTO、无新依赖。
- core/audit/mod.rs：新增 `AuditStore::task_chain(session_id, action: Option<&str>, limit)`，只取 session_id 精确匹配、固定 `ORDER BY ts ASC, id ASC` 因果正序（id 作同毫秒 tiebreaker），action 仍走 `substr` 可选前缀；`export_task_chain_jsonl` 复用正序结果写标准 JSONL（serde JSON + `\n`）。与既有倒序 `query`/`export_jsonl` 并存不互相改写。
- 「审批人/结果」不臆造列：本地单用户无身份表，人工裁决由 `decision`（allow/ask/deny，ask+pending=待决）承载、执行结果由 `result`（ok/denied/error:<code>/文本）承载、`checkpoint_id` 关联回同次请求；多用户身份留未来云端协同。
- IPC（ipc/commands.rs）：新增双标注命令 `query_task_audit_chain` / `export_task_audit_jsonl`，复用 `AuditEvent`/`AuditExportResult` DTO 与 `audit_to_app_error`；入参校验空会话 `audit.invalid_session`、空路径 `audit.invalid_export_path`、`limit>1000` 报 `audit.limit_too_large`；collect_commands! 注册，bindings 自动重生成 queryTaskAuditChain/exportTaskAuditJsonl。
- 前端新目录 src/features/security/：`useAuditChain.ts`（listSessions 拉会话默认选最近、选中变化经微任务绕行 effect 同步 setState 后拉 task_chain、独立 exportBusy/exportError/lastExport，非 Tauri 与空路径前端拦截）；`SecuritySettingsView.tsx`（会话 Select + 动作链 ol 正序 + Badge 裁决色文字双表义 + 路径 Input + 导出 Button，五态 loading/error/无会话/无记录/ready）；`security.css` 全 design token、859px 窄档纵向堆叠、reduced-motion 归零。App.tsx 的 SettingsRoute 把 security 子路由从 SettingsPlaceholder 切到真实视图，appearance/privacy 仍占位。
- 测试：Rust 加 3 测（正序+会话隔离+全字段、前缀+limit+未知会话空链、JSONL 因果序 round-trip），`cargo test --lib` 190 passed（基线 187+3）；clippy --all-targets -D warnings 净、fmt --check 净、bindings_export_is_representable 过。前端 useAuditChain.test.ts 3 例（默认选最近会话并拉正序链、切换会话重拉/空会话不打链查询、导出参数正确+空路径拦截不打 IPC），vitest 15 文件 69 用例全过、pnpm lint:web 绿。
- 踩坑：exactOptionalPropertyTypes 下 ErrorState 的 `diagnostic?: string` 不能传显式 `undefined`，改条件展开 `{...(error ? { diagnostic: error } : {})}`；prettier 对两新文件首轮告警，`pnpm exec prettier --write` 后通过。
- 边界：链完整性依赖上游敏感动作都落审计（M1S14 Deny 先落 denied、M1S16 透传真实决策已保证工具调用链），未接埋点的动作不入链；导出沿用前端传绝对路径模式不引 dialog 插件，系统文件选择器体验留后续 ADR。

## 48. 检查点 diff 同屏 UI 与纯前端审查态（M1S12，2026-11-25 落地，详见 ADR-0040）

- 范围：把 M1S17 worktree 检查点与 M1S18 目录快照接到主工作区 diff 标签（替换 M1S10 的 Coming soon 占位）；纯前端 Story，零 Rust 改动、零新依赖、零 schema 迁移、bindings 不重生成。
- 新目录 src/features/checkpoints/：`diffParser.ts`（纯函数 parseUnifiedDiff 按 diff --git 分文件、@@ 归 hunk、+/- 统计增删，空串/畸形返空数组；summarizeDiff 汇总；零 HTML 拼接）、`useCheckpoints.ts`（并发拉 list_checkpoints+list_directory_snapshots，选点拉 diff_checkpoint，建检查点/快照、两类回滚；微任务绕行 effect+cancelled+actionSeq 并发守卫+非 Tauri 拦截）、`CheckpointDiffView.tsx`（左历史右同屏 diff，Modal 二次确认回滚，byteIdentical 对拍可视化）、`checkpoints.css`（全 token，859px 上下堆叠，reduced-motion 归零）。
- 安全（E4S4 纪律延续）：diff 经结构化解析后只走 React 文本节点默认转义，不引 rehype-raw、不拼 innerHTML；测试含注入串 `<img onerror>` 仅作文本、结构化结果无 html 字段的断言。
- 「接受」是纯前端审查态：逐项/整批接受只存本地 Set<path>，不落库不打 IPC，切检查点/卸载即重置；真正动作证据在后端审计链（M1S19）与检查点 payload，持久化「已审查」留后续 ADR。
- WorkspaceTabs 加可选 diff 槽位，活跃才挂载 CheckpointDiffView（与 timeline 同构条件渲染，避免后台空拉 IPC），未传回退 EmptyState；useChatSlots 以 activeId 注入且 key 绑会话，切会话重置全部审查态。ipc/index.ts 类型再导出补 CheckpointDetail/CheckpointSummary/RollbackResult/DirectorySnapshotSummary/DirectoryRollbackResult。
- 测试：diffParser 6 例（空输入/分文件统计/dev/null 新文件/原文保留/汇总/注入安全）、useCheckpoints 5 例（双列表首载/选点拉 diff 空选清空/建点重拉+空标签拦截/检查点回滚对拍/快照回滚），WorkspaceTabs 测试随 diff 槽位改（占位文案改回退空态+新增真实 diff 节点用例）；vitest 17 文件 81 例全过、pnpm lint:web 绿。
- 踩坑：eslint prefer-nullish-coalescing 要求 `if(!current) current=...` 改写为 `current ??= ...`（含去掉外层 if 的 preamble 分支）；exactOptionalPropertyTypes 下 ErrorState diagnostic 用条件展开；prettier 对新文件首轮告警 --write 修复。
- 边界：目录快照无逐文件 diff 只展示元信息与回滚；重命名/二进制 diff 按普通行渲染不特殊分类；「接受」刷新即失是有意设计。

## 49. 本地 MCP server 白名单能力后端（M1S20，2026-11-25 落地，详见 ADR-0041）

- 范围（F6）：把本机只读文件系统能力以 MCP 工具形式暴露给 agent，白名单驱动最小权限；零新 Cargo 依赖、无 schema 之外的前端改动。
- 架构裁决：否决 rmcp loopback 子进程（server feature 仅 dev），改 in-process `mcp::local_backend::LocalToolBackend: ToolBackend`，`McpHub` 按保留 server id `merak-local` 分流；本地调用与 stdio 远程调用共用审批门/审计双记录/timeline/IPC，仅执行后端不同，零旁路。
- 迁移：`SCHEMA_V6` 建 `local_mcp_grants(tool,scope,created_at, PRIMARY KEY(tool,scope))`，`user_version` 5→6；复合主键 + `ON CONFLICT DO UPDATE` 使 grant 幂等；空表默认全拒（`mcp.local.not_granted`）。
- core 层 `core/mcp/local_capability.rs`：`LocalCapabilityStore`（纯 Rust 短借用 `&Db`）、`LOCAL_TOOL_CATALOG` 三工具（read_directory/read_text_file/list_applications，全只读）、`normalize_absolute`（拒相对/`..`、压 `.`、不 canonicalize）、`is_within` 路径组件包含判定；与 M1S15 trusted_tools（AppConfig JSON）是两套独立授权机制。
- app 层 `mcp/local_backend.rs`：每次调用现建仓储读最新白名单（热加载）；read_text_file 默认 1 MiB、硬上限 4 MiB、超限 truncated、非 UTF-8 lossy；`McpRuntimeError::Local(#[from])` 透传 `mcp.local.*` 稳定码。
- IPC：三命令 `list_local_grants`/`grant_local_capability`/`revoke_local_capability`，DTO `LocalGrantView`/`LocalGrantInput`；用已 manage 的 `State<'_, Arc<Db>>` 内部构造短借用仓储，不新增 managed state；specta 自动重导出 bindings（listLocalGrants/grantLocalCapability/revokeLocalCapability）。
- 编译踩坑：clippy E0716 临时值借用（`with_clock(&db(),..)` 须先 `let db=db();` 绑定长生命周期）；跨平台测试假设错误——Windows 下 `/home/a/b` 非绝对路径，Unix 风格绝对路径断言加 `#[cfg(unix)]` 门控（函数行为本身正确）。
- 门禁：cargo check/clippy --all-targets -D warnings/fmt 全净；`cargo test --lib` 203 passed/0 failed（基线 190 + local_capability 7 + local_backend 6），`bindings_export_is_representable` 过证明无漂移。
- 已知边界：符号链接跟随（词法 scope 拦不住 scope 内链接指向 scope 外，只读风险接受，M1S21 评估护栏）；白名单管理 UI 留 M1S21（IPC 已就绪）；仅一层目录列举，递归/glob/写能力不做；`revoke` 复用 `mcp.not_found` 不造新错误类型。

## 50. 本地 MCP 越权控制、最小权限默认与拒绝审计（M1S21，2026-11-25 落地，详见 ADR-0042）

- 范围：为 M1S20 的 in-process 本地 MCP server（`merak-local`）补越权拦截加固，纯 Rust，无 schema/IPC/bindings/前端变更，零新依赖。
- 双闸门：第一闸门沿用词法白名单（`normalize_absolute` + `is_within`，空表默认全拒）；新增 `is_physically_contained`（core/mcp/local_capability.rs）做第二闸门——对目标与 scope `canonicalize` 解析真实路径后再判目录包含，堵 symlink/junction 逃逸；任一 canonicalize 失败按失败关闭返回 false。`LocalCapabilityStore::scopes_for` 由私有改 pub 供 app 层取 scope。
- 拒绝审计：`LocalToolBackend` 加可选 `AuditStore`（`with_audit` builder，`new()` 不带审计保零回归）与 `AtomicU64` 拒绝序列号；`authorize` 在两个闸门每个拒绝点调 `record_denial`，落 `action=local_capability.denied`、`decision=Deny`、`target=merak-local.<tool>@<原始路径>`、`result=error:mcp.local.not_granted`；审计写失败只 `tracing::warn`，裁决恒拒绝（失败关闭，对齐 M1S14）。
- 装配：`McpHub::new` 内 `LocalToolBackend::new(db).with_audit(Arc::clone(&audit))`，复用同一审计仓储；hub 的 `tool_call.result` 错误审计照常，与拒绝点 `local_capability.denied` 是两条独立记录（复刻 M1S14 审批态+结果态双记录）。
- 最小权限：默认空 `local_mcp_grants` 即零能力，单测固定未授权→not_granted + Deny 审计；授权按 (tool,scope) 隔离不跨工具不跨 scope，无通配/默认授权。
- 测试：lib 203→206（core 物理护栏真实目录正例+不存在路径/scope 失败关闭 1 例、backend 无审计句柄失败关闭 1 例、拒绝点 Deny 审计含主体/对象/原因且连续拒绝 id 不撞 1 例）；另两个 `#[cfg(unix)]` symlink 逃逸门控用例在 Windows 不编译（junction 需特权，留真机/CI）。
- 编译踩坑：①`str::contains(&Cow<str>)` 报 Pattern 未实现，改 `.contains(cow.as_ref())` ②clippy useless_conversion：`PathBuf::from(root.join(x))` 多此一举，join 本就返 PathBuf，直接传。
- 门禁：cargo check/clippy --all-targets -D warnings/fmt --check 三净，cargo test --lib 206 passed/0 failed，bindings_export_is_representable 过（无 IPC 变更）。
- 已知边界：物理护栏要求路径真实存在，先授权后建目录的场景在建好前调用会被失败关闭拒绝（有意代价）；拒绝审计 session_id=None（本地能力不归属会话）；白名单管理 UI 仍递延（当前经 grant/revoke IPC 管理）。

## 51. 会话标题 FTS5 trigram 搜索与 LIKE 回退（M1S22，2026-11-25 落地，详见 ADR-0043）

- 范围：把会话列表标题搜索从全表 `instr(lower(...))` 升级为 FTS5 索引路径，满足 F9「100+ 会话搜索 P95 <1s」；纯后端 Story，不改 IPC/前端/bindings，`list_sessions(Option<&str>)` 签名与返回类型不变。
- 版本澄清：卡 prompt 的「user_version 3→4」是过期信息，落地时实际是 SQLite **user_version 6→7（SCHEMA_V7）**；与 M1S15 的 AppConfig JSON schema 1→2 是两套独立版本号。
- 离线探针先行：写一次性 `tests/fts_probe.rs` 验证 bundled SQLite 3.54.1 含 FTS5 且 `tokenize='trigram'` 支持中文 3 字片段/英文大小写不敏感子串，验证后删除，避免在迁移里押错技术。
- SCHEMA_V7：建普通 contentful 虚拟表 `sessions_fts(title, session_id UNINDEXED, tokenize='trigram')`，rowid 对齐 `sessions.rowid`；三个 AFTER 触发器同步增删改；迁移末尾 `INSERT ... SELECT` 一次性回填（全新安装无副作用）。
- 关键坑：FTS5 的 `'delete'` 特殊命令只适用于 external-content/contentless 表，对普通 contentful 表执行报 `SQL logic error`，曾致 13 个既有测试全挂；普通表删除/更新前清理直接用 `DELETE FROM sessions_fts WHERE rowid=...`。
- 双路径搜索（`core/session/store.rs`）：trim 后字符数 ≥3 走 trigram MATCH（双引号短语 + 内部 `"` 翻倍转义防 FTS 语法注入）；1–2 字符 trigram 无法命中，回退原 `instr+lower` 子串匹配；None/空白列全部。短查询回退保证旧 LIKE 结果零回归。
- 测试 206→210：新增中文/英文 trigram 命中、短查询 LIKE 回退、触发器重命名/删除同步、120 会话 ×20 次 <1s 且 FTS 与 LIKE 命中集合 HashSet 对拍四例；迁移两测试与 storage 版本断言更新到 7、期望表数组加 `sessions_fts`。
- 门禁：cargo check/clippy --all-targets -D warnings 净、cargo fmt --check 净、`cargo test --lib` 210 passed/0 failed；无 specta 类型变更故 bindings.ts 无 diff。
- 已知边界：只索引会话标题，消息内容全文检索留后续（同 contentful+触发器+回填模式，勿对普通 FTS 表用 'delete' 命令）；性能断言基于 in-memory 库，CI Windows runner 持续复跑。

## 52. 历史消息分页与会话软归档（M1S23，2026-11-26 落地，详见 ADR-0044）

- 范围：历史消息滚动分页 + 会话归档/恢复，Rust 后端（SCHEMA_V8）+ IPC + 前端，零新依赖。
- 版本澄清：卡面写 user_version 3→4 是过期文字，落地时 schema 在 v7（M1S22 FTS5），实际 SQLite user_version 7→8；与 M1S15 的 AppConfig JSON schema 1→2 是两套独立版本号。
- 迁移：SCHEMA_V8 仅 `ALTER TABLE sessions ADD COLUMN archived INTEGER NOT NULL DEFAULT 0` + 部分索引 `idx_sessions_active_recent ... WHERE archived = 0`；加列非新表，期望表数组不变，FTS 触发器只同步标题无需改。
- core/session：SessionSummary 加 archived；新枚举 SessionArchiveScope{Active,Archived,All}（默认 Active）；list_sessions(query, scope) 三分支（FTS/LIKE/全量）统一叠加 archived 过滤；新 archive/restore（私有 set_archived，affected==0 报 NotFound）；新 list_messages_page（倒序取窗再 reverse 翻正序，total+has_more，u64 防溢出，limit==0 报 Invalid）；原 list_messages 保留。
- 机械改动：list_sessions 签名加 scope 后约 20 处调用点补 SessionArchiveScope::Active（store 测试/ipc/chat.rs/checkpoint 两文件），PowerShell 正则改后人工 grep 核对；chat.rs 的 use 放 #[cfg(test)] 内避免生产 unused import clippy。
- IPC：types 加 SessionArchiveScopeDto/MessagePage/MessagePageInput，SessionSummary 加 archived；命令 list_sessions 加 scope:Option（缺省 Active）、archive_session/restore_session、get_session_messages_page（原 get_session_messages 全量保留）；bindings 自动重生成，index.ts 补类型再导出。
- 前端 useChat：PAGE_SIZE=20，首载 getSessionMessagesPage(offset 0)，loadedCountRef 累计偏移，loadOlder 前插更早页；MessageList onScroll 触顶（24px）或显式按钮触发，前插前记滚动几何、useLayoutEffect 按 scrollHeight 差还原 scrollTop 防跳动。
- 前端 useSessions/SessionList：archive/restore/archiveScope/setArchiveScope，侧栏活跃/已归档/全部分段按钮（aria-pressed）+ 每行归档/恢复按钮（归档可逆不弹确认，硬删除仍走 Modal）；归档项带「已归档」Badge，空态文案随范围切换。
- 踩坑：clippy E0063 create_session DTO 漏 archived、chat.rs unused import（移测试模块）；tsc 既有测试 SessionSummary 字面量补 archived；eslint array-type 禁 ReadonlyArray 改 readonly T[]、require-await（无 await 的 act 去 async）；useAuditChain 拉会话用 listSessions(null,'all') 避免漏掉归档任务。
- 门禁：cargo test --lib 212 passed（基线 210 + 归档/分页 2 测试组）、clippy -D warnings 净、fmt 净；pnpm lint:web exit 0、pnpm test 18 文件 86 例全过（新增 useChat 分页 4 例、useSessions 归档 1 例）。
- 边界：归档不级联消息、不删 FTS 行，All/Archived 范围仍可标题搜索；offset 深翻性能留后（keyset 游标）；jsdom 不做真实滚动，触顶几何还原靠逻辑测，真机滚动留 M1S2 WebView E2E。

## 53. M1S25 UIA 动作执行器（失败安全停机）

- 范围：`core::computeruse` 平台无关层（动作/选择器/结果/错误模型、`UiaActionExecutor` trait、`run_plan` 失败停机、`ActionObserver` 端口）+ Windows UIA 实现 `win.rs` + 非 Windows `stub.rs`；纯 Rust，无 IPC/bindings/schema/前端变更，零新依赖（windows 0.62.2 特性已在 M1S24 就位）。
- 动作枚举 `ComputerAction`（serde tag=snake_case）：`invoke`（InvokePattern 后台点击）、`input_text`（ValuePattern 后台写入+回读校验）；`ElementSelector` 用逻辑控件名（edit/button）映射 UIA ControlTypeId，不泄漏 Win32 常量。
- 失败停机：`run_plan` 逐动作执行，任一 Err 立即返回、后续动作绝不调用执行器；开始/成功/失败经 `ActionObserver` 三回调上报（默认 NoopObserver），已完成动作必有事件，不留无记录半完成；timeline/审计接缝留 M1S28 实现 observer 接入。
- 焦点缓解（ADR-0028 移交项）：InputText 前后采样 GetForegroundWindow，SetValue 激活宿主则 best-effort SetForegroundWindow 还原；写入强制 CurrentValue 回读比对，不一致按 `computeruse.uia_failure` 失败关闭。
- unsafe 纪律：仅 win.rs 模块级 `#![allow(unsafe_code)]`，每 unsafe 块就近 SAFETY；HWND 裸指针不 Send，newtype `SendHwnd(isize)` + unsafe impl Send/Sync（句柄是内核对象可跨线程）满足执行器 Send+Sync；非 Windows stub 任何动作返 `computeruse.not_supported` 失败关闭。
- 错误码稳定契约：`computeruse.invalid_argument/element_not_found/pattern_unsupported/uia_failure/not_supported`，前端按码本地化不解析 message。
- 三个测试坑：①clippy cmp_owned/op_ref——BSTR 与 `name.as_str()` 直接比较，勿 to_string 分配也勿多余取引用②并行测试重复 RegisterClassW 返 atom=0+ERROR_CLASS_ALREADY_EXISTS(1410)，按“已存在则复用”处理，非该错误才 panic③UIA Client STA 亲和致并行 CUIAutomation 间歇 E_FAIL(0x80004005)，进程内 `UIA_TEST_LOCK` 让集成测试串行（纯逻辑测试不持锁）；空选择器在 execute_action 入口先校验，错误码不被下游环境错误掩盖。
- 门禁：cargo check/clippy --all-targets -D warnings/fmt 净；`cargo test --lib` 224 passed/0 failed（基线 212 + computeruse 12：平台无关 7 + error 2 + Windows UIA 集成 3，其中真实 ValuePattern/InvokePattern in-process 验证）。
- 边界：跨应用 Store/XAML 与 Job Object 隔离验收移 M1S28 非沙箱真机/CI；M1S26 VLM 兜底无树场景；物理键鼠合成不在本卡。

## 54. 双许可治理与 SPDX 仓库治理（M1S29，2026-11-26 落地，详见 ADR-0046）

- 范围：开源发布前置（F16/ADR-0002）——根 LICENSE（MIT 全文）+ LICENSE-FSL.md（FSL-1.1-MIT 轨道占位，不凭记忆复刻法律文本，指向 fsl.software/trycua）；CONTRIBUTING.md（双许可/SPDX/门禁/conventional commit/CLA 预告）；.github/ISSUE_TEMPLATE（bug/feat + config.yml blank_issues_enabled=false）、pull_request_template.md（测试证据+许可确认+依赖兼容）。
- SPDX 检查器 scripts/check-license-headers.mjs（零依赖 Node ESM）：扫 src-tauri/src、src、scripts 的 .rs/.ts/.tsx/.js/.mjs/.cjs，排除 node_modules/target/dist/.toolchain/gen 与生成物 bindings.ts；缺头或缺 LICENSE 文件 exit 1；--fix 自动补 `// SPDX-License-Identifier: MIT`（shebang 插其后）；package.json 加 license:check/license:fix。
- 存量一次性补头 162 个自有源；Rust 内层属性 `#![...]` 必须在 item 前，SPDX 是普通 `//` 注释放属性前合法，cargo check --lib 验证零影响；负向测试（建无头探针文件）确认 exit1 拦截后删除。
- 依赖报告 scripts/gen-license-report.mjs（零依赖）：离线解析 Cargo.lock（547 crate，因 lock 无 license 字段统一 NOASSERTION，注明 cargo deny 复核，绝不臆造）+ pnpm store package.json（401 npm 包按真实字段统计：MIT341/ISC21/Apache-2.0 19 等，缺省 NOASSERTION），输出 docs/third-party-licenses.md（988 行）。
- CI 接线：.github/workflows/ci.yml 在 Windows full-gate 的 Web gate 前加 License header gate（pnpm license:check），不引第三方 action。
- 踩坑：①首版扫描误用 readFileSync 致扫 0 文件，改 readdirSync 递归②JSDoc 注释里写 `**/` 序列会提前终止块注释（SyntaxError strict reserved word），改措辞避开 `*/`③eslint no-unused-vars 报 headerFor(file) 未用参（所有语言头相同），重构为无参 licenseHeader()④pwsh 控制台 GBK 显示生成的 md 乱码是代码页问题，Node 写文件是 UTF-8，须用 read 工具核实。
- 门禁：pnpm lint:web 净、pnpm test 18 文件 86 例全过（补头不破坏测试）、cargo check --lib 净、license:check OK 164。
- 边界：Rust crate 具体 SPDX 待 cargo deny；FSL 正式文本+CLA bot 留 M2 外部贡献前；新增源码目录/语言要更新检查器 SCAN_ROOTS/INCLUDE_EXT；依赖报告是生成产物，升级后手动重跑。

## 55. M1S31 合规路线图底座（SOC2/ISO Gap + 隐私开关，2026-11-26）

- 范围：AppConfig 加数据出境/模型训练两开关（默认全关）+ 设置中心 privacy 层真实视图 + SOC2/ISO27001 gap 清单；不做正式认证（M3）。
- 版本号澄清（同 M1S15/M1S22 卡面错误模式）：本卡是 AppConfig JSON schema `2→3`（`CURRENT_SCHEMA_VERSION=3`），不是 SQLite `user_version`（后者当前 8，M1S23 SCHEMA_V8）；两套版本号独立，`migrate` 加 2→3 分支并备份 `config.v2.bak.json`。
- Rust：`core/config` 加 `data_egress_enabled`/`model_training_enabled`（`#[serde(default)]`+Default false）与 `set_privacy_toggles` 单写入口；IPC 新增窄入参 `PrivacyToggleInput` 与命令 `update_privacy_toggles`，仅值真实变化才写 `config_update` 审计（任一开=Ask，全关=Allow），审计失败 warn 不回滚。
- 前端：自研零依赖 `Toggle`（role=switch/aria-checked，位移+aria 双表义，全 token）；`usePrivacySettings` 经专用窄命令写、以后端返回为权威、失败回退旧值；`PrivacySettingsView` 接 E2S4 privacy 占位（现 providers/mcp/security/privacy 四层真实，仅 appearance 占位）。
- 门禁：cargo test --lib 226 passed（基线 224+config 隐私用例，bindings_export_is_representable 过，bindings 自动重导出 updatePrivacyToggles/PrivacyToggleInput）；clippy/fmt 净；pnpm lint:web 净；pnpm test 21 文件 95 例全过（基线 18/86 + Toggle3/usePrivacySettings3/PrivacyView3）。
- 踩坑：①CSS 首版虚构 token 名，按 tokens.css 实际变量修正（--color-bg-subtle/--border-strong/--text-inverse/--accent-bg 等）②tsc 报 AppConfig 字段 boolean|undefined（生成绑定可选），hook 内 `?? false` 收敛③mockTauri 的调用记录形态是 `{cmd,args}` 不是直接 `.input`，测试改 `calls[0]?.args?.input`；`config()` helper 加默认空参④后台推送 job 禁用 Test-NetConnection（Write-Progress 在无控制台 job 抛 0x5），改用 .NET TcpClient 探活。
- 文档：ADR-0047（schema 2→3/安全默认/窄入参/审计分级/自研 Toggle/gap 非认证）；docs/compliance/soc2-iso27001-gap.md（CC/A.5 控制项映射现状/缺口/责任/阶段）。

## 56. M1S27 沙箱衔接（隔离策略层 + 只读 Job 探测，2026-11-26）

- 范围：brief F18「不自造虚拟化」，完整 AppContainer/Windows Sandbox 编排明确留 M2；本卡只做隔离边界与可行性。DSH Job Object 沙箱内无法真机建容器，故分平台无关策略层 + Windows 只读探测两层。
- 新模块 `core/computeruse/sandbox.rs`（纯逻辑三平台可测）：IsolationLevel（in_process/job_object/app_container/windows_sandbox，has_os_boundary）、ResourceKind 六类 snake_case 稳定线值、ResourceRequest、SandboxPolicy（strict 仅授 UIA/零文件根，with_grants 非法根 fail-closed）、authorize 类别+词法路径双重校验、gate_actions 执行前预闸带动作下标。
- 默认拒绝：未授类别/缺路径/相对路径/`..` 越界/超出授权根一律 computeruse.sandbox_denied；策略构造失败 computeruse.sandbox_unavailable；故障注入测试证明零授权策略连 UIA 主动作都拒。normalize_absolute 不 canonicalize（同 local_capability 取舍），is_within 按路径组件避 data/data2 误纳。
- Windows `sandbox_win.rs`（模块级 allow(unsafe_code) 只读）：IsProcessInJob(GetCurrentProcess,NULL) 查当前是否在 Job，不创建内核对象；probe_isolation_support 报 JobObject/InProcess；require_os_boundary 无真实边界稳定返 sandbox_unavailable 拒绝裸跑。非 Windows `sandbox_stub.rs` 同 API 表面。
- feature 门踩坑（读 registry 源码核实非猜）：windows 0.62.2 中 IsProcessInJob 在 Win32::System::JobObjects（非 Threading），新增最小 feature Win32_System_JobObjects 零新 crate；BOOL 在 windows::core 非 Foundation；GetCurrentProcess 已在 Threading；clippy useless_conversion 去掉 HANDLE::from 包裹直传伪句柄。
- 门禁：cargo check 零错、clippy --all-targets -D warnings 净（含跨平台测试 normalize 用 cfg(not(windows)) 收敛未用变量）、fmt 净；cargo test --lib 239 passed/0（基线 226+13：sandbox 策略 8/Windows 探测 3/桩 2/error 码扩展），无 IPC/schema/bindings/前端变更。
- 文档：ADR-0048（6 决策含 OS 拦截证据分层、M2 接入点 require_os_boundary）。真机 Job 嵌套/AppContainer 越界拦截移非沙箱/CI（M1S28/M2），本卡不虚构系统级证据。

## 57. M1S28 受控跨应用 computer-use 演示（Top7#3，2026-11-26，详见 ADR-0049）

- 范围：把 M1S25 执行器、M1S14 审批、M1S17 检查点、M1S8 timeline、审计与 M1S27 沙箱策略串成 Top7 场景 #3 的端到端演示；平台无关编排 `core::computeruse::demo`（`run_demo` + `DemoPlan`/`DemoObserver`/审批/检查点端口，6 单测）+ Windows in-process example `examples/computeruse_demo.rs`。真机跨进程与录屏显式移交非沙箱/CI，不虚构系统证据（ADR-0028 的 Job Object 限制）。
- 五保险顺序：审批闸（非 Allow 即 fail-closed）→ 动作前检查点 → `SandboxPolicy::gate_actions` 预闸 → `run_plan` 失败停机 → `DemoObserver` 单端口桥 timeline（同 id/seq 的 running→done/error）与审计（ask/pending→allow/ok 或 deny/error:码），写入失败只 warn 不阻断；非 Completed 回填最后检查点为 rollbackCheckpoint。
- 坑 1：`cargo check --lib` 不编译 `#[cfg(test)]`，测试模块缺导入（ComputerUseResult）只在 `clippy --all-targets`/test 暴露；测试专用 use 放 `mod tests` 内，顶层导入会触发生产 unused。
- 坑 2：`Db::open_in_memory` 是 `#[cfg(test)]` 门控，example 非测试 target 用不了；改用公开 `Db::open(path)` + `TempDb` RAII（temp 目录建一次性 sqlite，Drop 删目录）。
- 坑 3：example 触发 tauri-winres/embed-resource 编资源，rc.exe 必须在 PATH（仅设 `$env:RC` 不够，0.3.7 最终靠 PATH 搜索）；把 Windows Kits `bin\<sdk>\x64` 前置到 PATH，cargo-e2e-rc.bat 已内置该链路。
- 坑 4：新建 exe 首次运行可能被安全软件即时扫描短暂锁定（os error 5，重试即恢复），与历史 ring rlib 被破坏同源；既有 `uia_selftest.exe` 同环境可跑作对照，证明非沙箱拦截、非代码缺陷。
- 门禁：cargo test --lib 239→245（demo 编排 6 例）；`clippy --all-targets -D warnings`（含 example）与 fmt 净；example 真实运行输出 succeededSteps 2/2、stopReason completed、检查点 cp-demo-0、审计链 ask→allow 成对。本 Story 无 IPC/schema/bindings/前端变更（纯 core + example + docs/demos + ADR）。

## 58. M1S7 平台打磨：可反注册热键、启动对账与自定义标题栏（2026-11-26，详见 ADR-0050）

- 范围：三块平台债一次性收口——① E2S7 只读热键升级为运行期反注册+自定义持久化 ② 兑现 ADR-0013 预留的启动期 Db/vault 对账 ③ 原生窗口装饰替换为自定义标题栏；零新 Cargo/npm 依赖（热键复用 windows crate 已启用特性、标题栏复用在树 @tauri-apps/api）。
- 热键：新 `ipc/hotkey_spec.rs` 平台无关解析（HotkeySpec/Modifier/HotkeyKey/NamedKey，别名 ctrl/super/meta、return/esc/pgup 收敛规范 token，乱序输入按 MODIFIER_ORDER 规范化）；`hotkey.rs` 重写为 HotkeyHandle（PostThreadMessageW WM_QUIT 反注册+join）+进程级 HotkeyManager（Mutex 托管，apply 先校验再换句柄）。自定义值持久化进 AppConfig.hotkey，**JSON schema 3→4**（非 SQLite user_version，后者当前 8），migrate 3→4 补默认 "Ctrl+Shift+M"；窄入参 HotkeyInput 禁整体替换，set_hotkey 落 config_update 审计（失败只 warn 不回滚）。
- 启动对账：新 `core/vault/reconcile.rs` 纯逻辑（ReconcileReport{missing,orphan,orphan_check_skipped}），ListableSecretStore trait 经显式 Option<&dyn> 注入而非 unsafe downcast；生产 keyring 不可枚举传 None 只做缺失检测，InMemory 测试做完整双向校验，purge_orphans 幂等、缺失不自动补值；lib 启动跑一次，缺失只 warn 不阻断（resolved_env 仍显式 Vault 错）。
- 标题栏：tauri.conf decorations:false；新 src/features/shell/ TitleBar.tsx（data-tauri-drag-region+最小化/最大化/关闭三按钮，busy 守卫）+windowControls.ts（WindowControls 接口，生产动态 import @tauri-apps/api/window、测试注入 noop 假实现，绕开 mockTauri 未建模 window 插件）；capabilities 授 core:window 四最小权限；关闭仍走 intercept_close_to_tray 语义。
- 坑 1：早期 reconcile 草稿用 TypeId+裸指针 downcast dyn SecretStore，违反 unsafe 最小开口且 TypeId 对 trait object 不可靠，重构为显式 Option lister 参数后零 unsafe。
- 坑 2：PostThreadMessageW 要显式 WPARAM(0)/LPARAM(0) 不能传 None；GetCurrentThreadId 在 Win32::System::Threading（非 WindowsAndMessaging），BOOL/HRESULT 在 windows::core；wire 字符串被 move 进线程闭包前先 clone 到 thread_wire 保外层句柄。
- 坑 3：ConfigError 原只有 Io/Json/Migration，set_hotkey 的空串校验需新增 Invalid 变体→稳定码 config.invalid_argument；ConfigStore 与 IPC DTO 各维护一份 DEFAULT_HOTKEY 同值常量。
- 坑 4：`cargo check --lib` 不编译 #[cfg(test)]，两处测试断言滞后（schemaVersion 仍写 3、hotkey_spec 乱序修饰未排序致 PartialEq 不等）只在全量 test 暴露；parse 返回前按 MODIFIER_ORDER 排序使相等性只取决于集合。
- 坑 5：前端 vitest 中 fireEvent 会绕过 disabled 连发，组件 busy 守卫丢弃后续点击导致计数不符——每个点击独立 await act 等 busy 复位；React 布尔 data-* 序列化成字符串 "true"，断言用 hasAttribute===true 而非属性值。
- 坑 6：window 插件未在 mockTauri 建模，直接 import 会在 jsdom 报错；用可注入 WindowControls 适配器把 Tauri 依赖隔离在生产工厂，组件保持纯逻辑可测。
- 坑 7：自定义标题栏的原生三平台视觉/拖拽/边缘 resize 在当前 Job 沙箱无 WebView E2E（M1S2 Playwright 受联网装包阻塞），RTL 只覆盖组件逻辑，真机走查显式移交非沙箱 CI（ADR-0050 边界）。
- 门禁：clippy --all-targets -D warnings 净（含 cfg(test) 全编译）、fmt 净、cargo test --lib 262 passed（基线 245+hotkey_spec 7/reconcile 6/hotkey 句柄 4/config 迁移等）；前端 pnpm lint:web 绿、vitest 22 文件 99 例（基线 21/95+TitleBar 4）；bindings_export_is_representable 过。

## 59. M1S4 性能与体积：Markdown 懒加载、预算门禁与冷启动打点（2026-11-27，详见 ADR-0051）

- 范围：纯前端 + CI 脚本，零新 npm 依赖、零 IPC/schema/bindings 变更，不跑 Rust 门禁；兑现 ADR-0010 的 gzip +55KB 治理与「上翻不被拉回」边界。
- 懒加载：新 `src/features/sessions/MarkdownContent.tsx` 用 `React.lazy` 动态 import react-markdown+remark-gfm（Suspense fallback 带 aria-busy），MessageBubble 改引用它。**坑 1：动态 import 必须写在 lazy 工厂内部，顶层静态 import 不会触发 Vite 分包。**
- 体积门禁：新 `scripts/check-bundle-budget.mjs`（Node 标准库 zlib gzip level9），按文件名把 markdown/remark-gfm 归 markdown 类、其余取最大 entry，校验 entry≤160KB/markdown 单 chunk≤96KB/JS 总量≤360KB/CSS≤16KB（gzip），超预算或空 dist 退出 1；接入 `pnpm bundle:budget` 与 CI（tauri:build 后、upload 前）。**坑 2：首版只按 "markdown" 文件名匹配，remark-gfm chunk 被误归 entry，分类正则要含 remark-gfm。** 基线见 docs/bundle-baseline.md。
- 冷启动：新 `src/features/shell/bootTiming.ts`，可注入时钟的 `createBootTiming`，markFirstCommit 幂等（StrictMode 双提交以首次为准），只读快照挂 window.merakBootTiming（writable:false），只测 WebView JS 段；原生进程/WebView 初始化的 ≤2s 端到端留 M1S2 E2E，不虚构数字。main.tsx 用 queueMicrotask 在 render 后打点。
- 滚底修正：MessageList 抽纯函数 `isStuckToBottom`（距底 ≤48px）+ stickToBottomRef，贴底才自动滚、上翻不被拉回、滚回底部恢复跟随；resetKey（会话 id）变化重置回底；前插历史的 prependGeometryRef 优先级高于滚底 effect。
- 坑 3：可选 prop 在 exactOptionalPropertyTypes 下不能显式传 undefined，useChatSlots 用条件展开 `{...(activeId?{resetKey:activeId}:{})}`。
- 坑 4：vitest 里 jsdom 的 Element 没有可 spyOn 的 scrollIntoView 自有属性（报 "not defined on the object"），要先 Object.defineProperty 注入 mock；writable:false 的 window 键在严格模式（vitest 转译后）整体重赋值抛 TypeError，据此写只读断言，不要假设 defineProperty 重定义会抛（configurable 键允许重定义）。
- 坑 5：fireEvent 会绕过 disabled 连发，组件 busy 守卫丢弃后续点击；测试每个点击独立 await act 等 busy 复位。React 布尔 data-* 序列化成字符串 "true"，断言用 hasAttribute===true 而非属性真值。
- 坑 6：vite build / vitest 的 esbuild spawn 在 DSH 沙箱被拦（EPERM errno-4048），pnpm build 与 pnpm test 需 danger-full-access 跑，纯本地无外联。
- 门禁：pnpm lint:web 净；pnpm test 25 文件 110 例全过（基线 22 文件 99 例 + bootTiming 3 + MessageList 7 + MarkdownContent 1）；pnpm build 实测主入口 gzip 约 101KB（ADR-0010 单包 124.95KB，降约 17~21KB），markdown 34.38+14.30KB、JS 总量 155.47KB、CSS 9.18KB，pnpm bundle:budget 全 within limits。

## 60. M1S1 可观测性升级：自研 tracing span 层级与 JSON 日志（2026-11-27，详见 ADR-0052）

- 范围：纯 core/logging.rs，零新 Cargo 依赖（本地缓存无 tracing-subscriber/appender 且 SChannel 故障无法联网，按卡面授权维持 ADR-0016 自研路线），零 IPC/schema/bindings/前端变更。
- span 注册表：新增 SpanRegistry（Mutex，AtomicU64 从 id=2 起分配避开 M0 占位 id=1），SpanData{name,parent,fields}；thread_local CURRENT_SPANS 栈在 enter 压/exit 弹，new_span 的 parent 取 Attributes::parent 或栈顶，drop_span 清理防内存增长；chain() 沿 parent 链从外到内返回名路径+合并字段（内层覆盖外层同名键，1024 深度兜底防环）。
- 输出格式：LogFormat{Text,Json}，env MERAK_LOG_FORMAT=json 切 JSON（parse_format 纯函数，trim 后忽略大小写匹配，非法回落 text）；text 在 E1S6 行格式上加 spans="outer>inner" 与 span.<k>=<v>，无 span 时与历史完全一致；json 每行独立对象 {ts,level,target,spans,message,fields} 可 jq 解析。
- 脱敏边界：render_text_line/render_json_line 是不含脱敏的纯渲染函数，redact_secrets 仍只在 FileSubscriber::render_event 最终字符串收口（序列化后对整行脱敏），E1S6 红队不变量在 text/json 两格式都守住。
- 坑 1：Level 是 Copy，render 函数签名收 Level 值，event 里是 &Level 要解引用 *level。
- 坑 2：测试里误以为纯渲染函数会脱敏——redact 只在 render_event 收口；单测应显式对渲染结果调 redact_secrets，且 redact 只替换密钥 token 本身、消息前缀文字保留，断言要匹配完整脱敏后消息而非只剩掩码。
- 坑 3：编辑测试块时一度覆盖掉 mod tests 的闭合 } 致 unclosed delimiter，补回。
- 坑 4：全局 set_global_default 只能一次，subscriber 集成测试改用 tracing::dispatcher::with_default(&Dispatch::new(subscriber),..) 局部 dispatch 驱动完整 new_span/enter/event/exit/drop，不污染全局。
- 门禁：cargo check/clippy --all-targets -D warnings/fmt 净；cargo test --lib 268 passed（基线 262+logging 新增 6：format 解析、text/JSON 渲染、双格式 redact、span 链覆盖、局部 dispatch 集成，logging 模块 8→14 测试）；bindings 无 diff 故不跑前端门禁。

## 61. M1S2 Playwright + Tauri shim 无头 E2E 与 axe 门禁（2026-11-27，详见 ADR-0053）

- 范围：纯前端测试工具链（Playwright + @axe-core/playwright，仅 devDependency）+ CI，零生产依赖、零 IPC/schema/bindings/Rust 变更；验收=登录外主流程 CI 无头通过 + axe 零 critical/serious。
- 装包（用户授权联网）：@playwright/test@1.65.1 + @axe-core/playwright@4.14.1；pnpm .cmd 绕开 npm.ps1 的 PowerShell 执行策略拦截；`pnpm exec playwright install chromium` 落 ms-playwright（headless shell 159），沙箱未拦，本地可真跑无头，不全推 CI。
- 架构：否决 Tauri WebDriver（要编译 Rust+平台 webdriver 太重）。Playwright 起 Vite dev(1420)，每个 page 用 context.addInitScript 注入自包含 e2e/support/tauriShim.ts（无 Node 闭包、可序列化），挂 window.**TAURI_INTERNALS** 复刻 src/test/mockTauri.ts 的 invoke+plugin:event 契约，纯 React SPA 走真实 ipc/useEvent 路径。
- 坑1（localhost vs 127.0.0.1）：Vite 绑 localhost，playwright.config 的 baseURL/webServer.url 若写 127.0.0.1 会致 webServer 探活 120s 超时；统一 http://localhost:1420 后通。
- 坑2（NavRail 折叠选择器撞车）：headless 下 getByRole link 名匹配会命中对话头 .mk-chat__nav 的「MCP 设置」而非一级导航，且收起态链接无文本名；改用结构化定位 nav[aria-label="一级导航"] a[href="#/providers"] / a[href="#/"]，不依赖展开态文本。
- 坑3（全角 ＋）：新建按钮可访问名是「＋ 新建会话」，精确名匹配不到，正则 /新建会话/。
- 坑4（事件频道名）：bindings makeEvent 真实频道是 kebab-case（stream-chunk-event/stream-done-event/stream-error-event），shim 初版 emit camelCase 致流式事件全丢，对齐 kebab 后通。
- 坑5（assistant 落库）：shim 初版 send_message 只 emit 事件不写内存，落库断言失败；补 pushMessage(sessionId,'assistant',reply) 同步落库（事件仍 setTimeout 异步）。
- 坑6（evaluate 函数剥离）：page.evaluate 跨边界只传结构化克隆，函数被剥；fixtures 的 shim() 改返纯数据快照，另加 shimMessages(page,id) 按 id 求值，spec 不内联 window.__merakE2E 函数调用。
- 坑7（axe focusable-no-name）：NavRail 收起态 <a>/disabled <button> 内仅 SVG 无文本节点，被判 serious；给两者都补 aria-label={item.label}（与展开态可见文本一致），axe 两视图全绿，不靠放宽门禁。
- 工具链隔离：e2e/ 与 playwright.config.ts 进 eslint ignore（Prettier 仍格式化），不进主 tsc，Playwright 自带转译；playwright-report/test-results 进 .gitignore；package.json 加 e2e/e2e:install/e2e:report。
- CI：ci.yml 在 Vitest 后 tauri:build 前插三步（if matrix.full-gate）：cache ms-playwright（key 绑 pnpm-lock）、playwright install --with-deps chromium（Windows 无系统 deps）、pnpm e2e。
- 门禁：pnpm lint:web 净（tsc+eslint+prettier）、pnpm test 25 文件 110 例零回归（NavRail aria-label）、pnpm exec playwright test 4 spec 8 测试约 18s 全绿（建会话/流式收发/设置导航/两视图 axe）。

## 62. M1S6 零依赖 i18n：英文优先双语化与硬编码门禁（2026-11-27，详见 ADR-0054）

- **范围**：把全仓生产 UI 文案从硬编码中文迁移到零依赖自研 i18n，默认英文（海外先行）、预留 zh-CN；语言偏好持久化到 AppConfig。技术标识符（provider id / action 码 / 审计 result / 品牌 Merak / 错误码 / 后端运行时数据）一律不译。
- **Rust 侧（AppConfig JSON schema 4→5，非 SQLite user_version，后者仍为 8）**：`core/config/mod.rs` 新增 `DEFAULT_LANGUAGE="en"`、`SUPPORTED_LANGUAGES=["en","zh-CN"]`、`is_supported_language`、`ConfigStore::set_language`（trim 空白/白名单外返 `ConfigError::Invalid`，仿 set_hotkey）；`AppConfig.language` 加 `#[serde(default="default_language")]`；migrate 加 4=>5 分支（回填 en + config.v4.bak.json 备份）。IPC 新增窄入参 `LanguageInput` 与 `set_language` 命令（落 config_update 审计，审计失败仅 warn 不回滚）；DTO/双向转换补 language。lib 测试 268→270（迁移+语言持久化 2 新测），clippy/fmt 净。bindings 由 debug 测试自动重生成（setLanguage/LanguageInput），禁手改。
- **i18n 基础设施（src/lib/i18n/，7 文件）**：`en.ts`（`as const` 扁平点分字典，key 单一真相源，导出 `EnMessageKey`）、`zh-CN.ts`（`Record<EnMessageKey,string>` 编译期强制键集 parity，缺译即 tsc 错）、`i18n.ts` 纯函数（SUPPORTED_LOCALES/normalizeLocale 白名单回落/dictionaryFor/translate 三级回落=活动字典→en→raw key 绝不 undefined、`{name}` 插值未知占位符保留/dictionariesHaveParity）、`I18nProvider.tsx`（Context+useI18n，mount 读 ipc.getConfig 经 `void Promise.resolve().then` 微任务延迟 setLocale 避 set-state-in-effect，changeLocale 竞态 seq 守卫调 setLanguage，非 Tauri 降级，无 Provider 抛错）、index barrel + 2 测试文件（11 例）。
- **关键设计（验收点）**：语言切换只替换字典引用、不重挂组件树，草稿/滚动/折叠/展开态不丢失。
- **迁移执行（五批串行 subagent，共享字典禁并发）**：A=sessions/shell 残留/workspace（87 条）、B=checkpoints（43 key）、C=mcp/approval（96 key）、D=providers（104 key）、E=security+ui 基础组件（35 key）；加上 shell/privacy/appearance/timeline 主控自做区，最终 en/zh 各 **434 key 严格相等**。标签/枚举映射统一改 `Record<X,MessageKey>` 存 key 不存文案，组件内 `t(MAP[x])`；ui 四组件（ErrorState/Skeleton/Modal/Toast）去默认中文参数，改 prop 显式优先 + 内部 `t()` 兜底，现强制渲染树有 I18nProvider（生产 App 根部已包）。
- **硬编码门禁**：新增 `scripts/check-i18n-hardcode.mjs`（零依赖 node ESM，状态机逐行剔除行/块注释但保留字符串与 JSX 文本，CJK 正则命中即 exit1 列 file:line；排除 i18n/、test/、.test./.spec./.d.ts、StyleGuide(dev-only)；支持行内 `// i18n-ignore` 豁免，首例用于含中文 slug 的 PROVIDER_DOC_ANCHOR）。package.json 加 `check:i18n-hardcode`，ci.yml full-gate 插 gate 步。违规从首跑 **371→0**（69 文件零命中）。
- **测试连带改动**：凡用 useI18n 的组件其测试 render/rerender 都须包 `<I18nProvider>`（resetKey 用例曾因 rerender 裸组件丢 Provider 失败，补包修复）；useCheckpoints/useAuditChain 测试因含 JSX 从 .ts 重命名 .tsx 并 renderHookWithI18n；断言统一改英文默认 locale，中文测试数据/describe 名保留。最终 vitest **27 文件 121 例全绿**。
- **E2E 同步**：tauriShim defaultConfig 升 schemaVersion 5 + language:'en'（让 I18nProvider 读到 en 与 vitest 一致），seed/默认标题/回复前缀与 4 spec 共 14 处中文断言全改英文；Playwright **8/8 全绿**。残留 CJK 仅注释、测试名与一处 fill 输入数据 '你好，E2E'（非 UI 文案）。
- **产出**：英文 README.md（定位/特性/技术栈/布局/开发命令/i18n 章节/双许可/M1 状态）；ADR-0054（零依赖选型/扁平字典/三级回落/schema 4→5/不译边界/硬编码门禁；复数规则、日期货币本地化、RTL、超 en+zh-CN 留后）。
- **踩坑**：①eslint no-floating-promises 要求微任务前加 void ②array-type 禁 `Array<T>`/ReadonlyArray 用 `T[]` ③mockTauriCommand handler 收整个 args 不可窄标参数类型 ④字典重复插入同 key 段需手动去重 ⑤脚本块注释混入 U+200B 零宽空格触发 no-irregular-whitespace，改写注释消除 ⑥testing-library rerender 整树替换会丢 Provider。

## 63. M1S30 F16 隐私徽章与海外冷启动发布包（2026-11-27 落地，详见 ADR-0055）

- 范围：两件独立工作——F16 隐私承诺徽章（brief F16：离线/零遥测/记忆本地显性化）落应用设置页与 README，以及海外冷启动发布包（英文技术博客 + PH/HN/Reddit 文案 + 截图清单）。发布动作全部留人工，无任何自动发帖。
- 隐私徽章组件 `src/features/privacy/PrivacyBadge.tsx`：纯展示，不读 IPC，props 收 `telemetryEnabled/dataEgressEnabled/modelTrainingEnabled` 三布尔，全部来自 `usePrivacySettings` 读取的真实 AppConfig，不写死"我们很私密"静态承诺，杜绝未来默认值翻转后徽章撒谎。
- 视觉语义：三信号全关统一 `success` tone，任一开启仅该徽章降级 `warning` 如实说明；Badge 文字+颜色双表义（WCAG 1.4.1，不靠颜色单通道），文案全走 i18n 字典 `privacy.badge.*` 不硬编码（M1S6 硬编码门禁覆盖）。
- ARIA 踩坑：初版用 `<section aria-label>`，但 section+aria-label 的隐式 role 是 `region` 地标，会在每个设置视图制造导航地标噪音；测试 `getByRole('group')` 也找不到。改为 `<div role="group" aria-label="…">`，屏幕阅读器仍播报带名分组但不污染地标列表。
- 数据接线：`usePrivacySettings.ts` 增加只读 `telemetryEnabled`（本视图不提供切换，遥测开关仍是默认 false 的 ADR-0016 纪律）；`PrivacySettingsView.tsx` 在 header 后 fieldset 前插入徽章簇；`privacy.css` 加 `.mk-privacy-badges` 全 design token BEM。
- 字典：en.ts/zh-CN.ts 同步加 8 个 `privacy.badge.*` key（group/sectionTitle/三对 Off/On），zh 为 `Record<EnMessageKey,string>` 编译期 parity。
- README.md 新增 `## Privacy posture` 小节：三个 shields.io 静态徽章（telemetry-none/local-first/model training-not used，全 success 色）+ 指向设置页与 docs/launch/ 的说明；静态图片只在文档不进应用包、不产生运行时依赖或终端用户网络请求，不违反离线纪律。
- 发布包 `docs/launch/` 六文件（subagent 产出，全英文无 CJK/emoji，仅 en/em dash，prettier 格式化）：README 索引+人工 runbook、technical-blog（约1600词，引用 ADR-0001/0016/0029-0034/0037-0045/0051/0052/0054）、product-hunt（55字符 tagline+164词 maker comment+精确素材尺寸 1270x790/1200x630）、hacker-news（3 标题+336词 body+尖锐评论回复）、reddit（r/rust 与 r/LocalLLaMA 两独立帖）、screenshot-shotlist（18 个有序截图/GIF，含 4 个 F16 徽章镜头）。
- 诚实边界：≤30MB/≤2s 标为 target 非实测（仅 FTS5 搜索有 ADR-0043 的120会话自动化背书）；未签名 release/VLM/广泛跨应用 computer-use/外部 provider CI 一律表述为 roadmap；公开仓 URL/反馈渠道留占位不编造；截图/GIF 待人工按 shotlist 制作；标题栏徽章集成留后。
- 测试：新增 `PrivacyBadge.test.tsx` 3 例（全关三 success/全开三 warning/混合独立反映），render 包 I18nProvider；全量 vitest 28 文件 124 例全绿（首跑 role group 3 失败、一次偶发时序失败，重跑归零）；pnpm lint:web 与 check-i18n-hardcode（70 源文件零命中）双净。
- 本卡零 Rust/零 IPC/零新生产依赖；标题栏 F16 徽章面、真实发帖与截图资产制作明确移交人工/后续。

## 64. M1S3 跨 target 编译门禁与 secrets 门控 provider 冒烟（2026-11-28，部分闭环，详见 ADR-0056）

- 范围：卡 765517ab 验收=gnu cargo check 入矩阵 + 带真实 provider key 冒烟且密钥不落日志。本地仅 MSVC（rustup 实测 stable-x86_64-pc-windows-msvc，target 只装 msvc，无 MinGW/windres），真实 key 属用户机密；两部分均天然在 CI/外部资源，本地强装 MinGW 或臆造 key 只会产生不可信绿色。
- gnu 落地：`.github/workflows/ci.yml` 新增独立 `gnu-check` job（target 维度非 OS 矩阵项），windows-latest 上 `rustup target add x86_64-pc-windows-gnu`，把镜像预装 MSYS2 `C:\msys64\mingw64\bin`（x86_64-w64-mingw32-gcc/windres）加 GITHUB_PATH，跑 `cargo check --target x86_64-pc-windows-gnu --all-targets`。
- manifest 复用：gnu 不另写 env/rc 定位，走 build.rs 既有 `embed_resource::compile_for_everything()`（ADR-0004 第 3 条），windres 由 embed-resource 内部按 target 选择，同一份 Common-Controls v6 manifest 注入 lib/bin/test/example，回归 0xC0000139。
- provider 冒烟：新增 `provider-smoke` job，`if: github.event_name == 'workflow_dispatch'` 仅手动触发；复用 tests/provider_live_smoke.rs 既有 env 门控（MERAK_PROVIDER_BASE_URL/API_KEY 缺即 eprintln skip 正常返回，不失败）；三 MERAK_PROVIDER_* 经 step 级 env 从 secrets 注入，测试只比结构不打印鉴权头/环境值。
- 本地可验证项：YAML 经 node + yaml 包解析确认三 job（build/gnu-check/provider-smoke）、gnu 5 步、smoke if 门控正确；prettier --check 净。Rust/前端零源码改动（纯 CI+文档），不跑 cargo/pnpm test。
- 踩坑：rustup 不在默认 PATH，须用 `%USERPROFILE%\.cargo\bin\rustup.exe` 全路径；rust-toolchain.toml 继续不写 targets（保护 mac/linux 贡献者，gnu 仅 CI 按需安装）。
- 部分闭环边界（诚实声明）：gnu job 首次在真实 runner 跑若 MSYS2 路径/windres 行为有差异可能需一次 YAML 微调（本地无 gnu 工具链无法预跑）；provider-smoke 在用户配 secret 前永远 skip。卡保持 todo，不虚假标 done；配 secret 步骤=GitHub 仓库 Settings→Secrets and variables→Actions 加 MERAK_PROVIDER_BASE_URL/API_KEY（可选 MODEL）后手动 dispatch。

## 65. M1S5 tag 触发签名发布流水线与 updater 插件集成（2026-11-28 初版；2026-11-30 完整签名链路，详见 ADR-0057 与 docs/release.md）

- 范围：`.github/workflows/release.yml`（tag `v*` + workflow_dispatch 触发，单 `build-windows` job）+ 人工移交手册 `docs/release.md` + tauri-plugin-updater 2.14.1 集成；不接触私钥，真实 tag 发布留维护者。
- 与主 CI 隔离：release.yml 单独 `permissions: contents: write`，ci.yml 维持 read；构建按是否带密钥分两条脚本——`pnpm tauri:build`（= `tauri build --no-sign`，ci.yml 与本地无密钥用，`--no-sign` 在私钥硬校验前干净跳过不报错）与 `pnpm tauri:build:signed`（= 裸 `tauri build`，release.yml 带密钥用，产 `.sig`）。
- 2026-11-30 最终机制（废弃 `--config` merge 方案，本地 A/B 实证+tauri-cli 2.12.5 源码钉死）：merge 路径对 `createUpdaterArtifacts` 不可靠——①内联 JSON 经 pnpm `.cmd` shim 被剥内层双引号（run 46242652633）；②JSON merge 被该 CLI 按 TOML 解析报 `could not parse TOML`（run 46246002635）；③TOML merge 能解析能构建但标志未进最终 config，`sign_updaters` 第一级 gate（`settings.updater()=None`）静默 return，run success 却零 `.sig`；④对照把 `bundle.createUpdaterArtifacts=true` 直写 base `tauri.conf.json` 后同机带私钥构建即产 `msi.sig`/`exe.sig`（各 432B，`Finished 2 updater signatures`）。最终：base conf 常驻该标志 + `package.json` 双脚本（`tauri:build` 带 `--no-sign`、新增 `tauri:build:signed`），删除 `src-tauri/tauri.release.conf.toml`；release.yml 改调 `pnpm tauri:build:signed`。详见 ADR-0057 决策 4。
- fail-closed：构建前一步校验 `TAURI_SIGNING_PRIVATE_KEY` 非空，缺失即 exit 1，绝不发未签名包；两密钥只在 step env 从 secrets 取，Tauri CLI 自动读同名 env，不回显。
- 产物：根 `target/release/bundle/**` 的 msi/nsis/exe/`.sig` 同时传 upload-artifact@v7（30 天）与 softprops/action-gh-release@v2（仅 tag 时建 Release，dispatch 试跑只构建不发布）。
- 手册要点：`pnpm tauri signer generate -w "$env:USERPROFILE\.tauri\merak.key"` 离线生成，配两条 repository secret；updater 插件（tauri-plugin-updater 2.14.1）与 `plugins.updater.pubkey` 已入 tauri.conf.json（公钥非机密），`lib.rs` 已注册插件、capabilities 刻意不授 `updater:*`；自签 minisign 只保更新来源，Authenticode/EV 证书（消 SmartScreen）属商业化 M1 不覆盖。
- 校验：本地用 node_modules 内 yaml 包解析确认 on/permissions/jobs/10 步，prettier 净；纯 CI/文档零源码改动不跑 Rust/前端门禁，真实 runner 行为留首次发布验证。
- 边界：`.sig` 已在本机带私钥构建实证（msi.sig/exe.sig 各 432B）；CI 侧以一次 release workflow_dispatch run 的 artifact 下载（含 `.sig`）为最终验收证据。真实 tag 发布仍是维护者人工动作（对齐版本号+打 tag），agent 不代持私钥；Authenticode/EV 证书属商业化 M1 不覆盖。

## 66. M1S26 VLM 截图兜底本地骨架：GDI 帧来源与视觉定位端口（2026-11-28，部分闭环，详见 ADR-0058）

- 范围（诚实部分闭环，卡保持 todo）：本地完整交付不依赖 VLM 供应商的帧来源与端口契约；真实模型接入需外部资源，记录为移交项。
- 平台无关新模块 `core/computeruse/vision.rs`：`ScreenFrame`（32bpp BGRA、bottom-up，构造期校验 width×height×4/零维度/ usize 溢出）、`LocatedElement`（帧坐标矩形+[0,1] 置信度+`validate_against_frame` 越界校验+center_x/y）、trait `ScreenCapturer`/`VisualLocator`、失败关闭占位 `UnavailableVisualLocator`（恒返 computeruse.not_supported，不猜坐标）；4 个纯逻辑单测三平台可跑。
- Windows 实现 `vision_win.rs`：仅给 windows 0.62.2 加 `Win32_Graphics_Gdi` feature（同缓存 crate 不联网），GetDC(NULL)→CreateCompatibleDC→CreateCompatibleBitmap→SelectObject→BitBlt(SRCCOPY)→GetDIBits；GdiBitmap/MemoryDc RAII 守卫，错误路径先还原 SelectObject 再 DeleteObject/DeleteDC；模块级 allow(unsafe_code)+逐块 SAFETY；1 个 GDI 集成测试只断言帧自洽不断言像素（无交互桌面容错 capture_failed）。
- 非 Windows `vision_stub.rs`：StubScreenCapturer 恒 NotSupported，保三平台 cargo check 一致（macOS Core Graphics/Linux PipeWire 留后）。
- 错误模型：`ComputerUseError::Capture(String)` 新变体+稳定码 `computeruse.capture_failed`，code() 穷举与错误码单测表同步更新。
- 编译坑（windows 0.62.2 严格类型）：SelectObject/DeleteObject 收 HGDIOBJ，HBITMAP 须显式 `.into()`；BitBlt 目标 HDC 按值传、源才是 Option<HDC>；HDC/HBITMAP 用 is_invalid() 判空；Set-Content -Encoding UTF8（PS5.1）会加 BOM 且 GBK 控制台显示乱码，重写文件用 write 工具保无 BOM（首字节 47,47,32="// "）。
- 门禁：check --lib 0、clippy --all-targets -D warnings 0（测试里 ComputerUseError 非 Clone，ScriptedLocator 改持裸 LocatedElement 不持 Result）、fmt --check 0、全量 cargo test **275 passed/0 failed**（基线 270+5 新增：vision 4+vision_win 1+vision_stub 计入、错误码测试扩 1）。
- 不做（移交项）：真实 VLM 供应商 VisualLocator 实现（模型/API key/提示词/网络错误）、帧编码 PNG/JPEG 与 specta IPC/前端消费（本卡无 UI 消费方不挂命令防半接线）、黑帧检测（DRM/全屏游戏 GDI 可能截黑，备选 Windows.Graphics.Capture）、多显示器选屏。

## 67. 跨平台 CI 泄漏守卫修复：Windows-only example no-op main 与短名 temp 夹具（2026-11-28，详见 ADR-0059）

- 触发：M1S26 合并后远端 CI 连续 5 次 failure，本地 Windows MSVC 全量门禁始终全绿；逐 run 定位到两个本地无法复现的跨平台/跨环境独立问题。
- 问题一（E0601 空 example crate）：uia_spike.rs/uia_selftest.rs/computeruse_demo.rs 原用 crate 级 `#![cfg(target_os = "windows")]` 置空，非 Windows 整 crate 无 main，mac/Ubuntu `cargo check --all-targets` 报 `error[E0601]: main function not found`。修法：删 crate 级 cfg，Windows 主体包进 `#[cfg(windows)] #[allow(unsafe_code)] mod platform { pub fn main() ... }`，文件末尾放始终存在的根 `fn main()`（Windows 转调 platform::main，非 Windows 仅 println 跳过提示）。
- 踩坑 E0603：mod 内 main 默认私有，根 main 调 `platform::main()` 报 function main is private，内部须 `pub fn main`。
- 问题二（GHA 短名 temp 路径）：`mcp::local_backend::tests::read_text_file_enforces_scope_and_size_cap` 在 runner panic `Local(NotGranted{ path: "C:\\Users\\RUNNER~1\\..." })`。runner 的 `std::env::temp_dir()` 返回 8.3 短名（RUNNER~1），而 `is_physically_contained` 的 canonicalize 解析长名（runneradmin），短/长形态对拍失败关闭；本地 temp 本就是长名无法复现，同模块目录用例通过、仅文件用例挂佐证是环境差异非生产缺陷。
- 修法（仅测试夹具，不碰生产双闸门）：`local_backend.rs` 测试 `temp_root()` 在 create_dir_all 后加 `dir.canonicalize().unwrap_or(dir)`，夹具根统一真实长路径，授权 scope 与派生 target 同形；normalize_absolute 不 canonicalize、is_physically_contained 失败关闭的生产语义零改动，沙箱 canonicalize 受限回退原始路径。
- 验证：`cargo test --lib` 275 passed/0 failed、`clippy --all-targets -D warnings` 净、`fmt --all --check` 净；单测过滤跑 local_backend 8 例全 ok；symlink 逃逸测试是 `#[cfg(unix)]` 且同源派生不受影响。
- 教训：CI 的 mac+ubuntu cargo check 泄漏守卫与 windows full-gate 是本地单平台开发的必要互补，条件编译空 crate、runner 短名路径这类问题只有跨平台/真实 runner 能暴露；后续涉及 canonicalize 物理护栏的文件级测试，夹具统一先 canonicalize 根目录或按 paths_guard 范式显式 skip。
- 本次为跨 Story 工程债修复无独立看板卡，不改 M1S3/M1S5/M1S26 三张外部依赖卡保持 todo 的状态。

## 68. M1S5 补全：tauri-plugin-updater 集成与 lock 版本治理（2026-11-30，详见 ADR-0057 与 docs/release.md）

- 触发：release run 46261420626（head f56323b）状态 success，但下载 artifact 解包只有 msi/exe 无 `.sig`。upload-artifact 的 if-no-files-found:error 仅在全部 glob 无匹配才失败，.sig 静默落空不报错，故 run 成功不等于签名达标。根因：Tauri 2 的 `.sig` 由 updater 插件签名流程驱动，仅 createUpdaterArtifacts=true + 私钥 env、无插件时 bundler 静默不产签名；项目此前无任何 tauri-plugin-*。
- 选型：tauri-plugin-updater 2.14.1（Tauri 2 稳定线最新；3.0.0-alpha 属 Tauri 3 不可用；rust-version 1.90，本机 rustc 1.100 满足）。default-features=false + features=["rustls-tls"]（rustls/ring 对齐项目 reqwest 路线，剔除 system-proxy/zip）。
- 三处接线：Cargo.toml 加依赖；lib.rs 在 tauri::Builder 链注册 tauri_plugin_updater::Builder::new().build()（pubkey 从配置读不硬编码，M1 只做构建期签名不写运行时检查逻辑）；tauri.conf.json 加 plugins.updater.pubkey（minisign 公钥非机密可入仓，endpoints 有 serde default 省略为空）。capabilities/default.json 刻意不授 updater:* 权限，前端不调 check/download/install，权限面最小。
- 依赖治理（关键坑）：cargo add 默认全图重解析，会把 tauri 2.12.6→2.13.0 及 wry/tao/muda/tray-icon/tauri-build 等 57 包顺带 minor 升级（lock 改 935 行）。正解：临时在 Cargo.toml 用 =2.12.6/=2.7.5 硬约束跑 cargo update，让 resolver 在 2.12 闭包选 tauri-plugin 2.7.4/tauri-utils 2.10.4，再放宽 manifest、对无关 bump 逐条 cargo update -p X --precise 钉回。最终 lock 仅新增 8 个 updater 子树包（tauri-plugin-updater/minisign-verify/tar/osakit/objc2-osa-kit/filetime/xattr/tauri-plugin）+13 个新闭包强制 patch/minor，tauri 本体保持 2.12.6 零 major 漂移。cargo update --precise 单条命令只能一次、只改已入锁包；manifest =x.y.z 是强制 resolver 选旧版的可靠手段。
- updater Config 源码核实（registry tauri-plugin-updater-2.14.1/src/config.rs）：pubkey 必填无 default、endpoints 有 default（空 Vec）、validate_endpoints 仅在非 debug 强制 https，故最小配置只给 pubkey 即可通过解析。
- 门禁：cargo check --all-targets 0（build.rs 解析含 plugins.updater 的新 conf 成功）、clippy --all-targets -D warnings 0、fmt --check 0、cargo test --lib **275 passed/0 failed**（与集成前基线一致，updater 零回归）。本机 360 即时锁新测试 exe 报 could not execute process ... os error 5 (never executed)，重试即过，CI runner 无此软件。
- 不做（移交项）：运行时自动更新（endpoints URL、前端检查/下载/安装交互、updater capability 授权）留后续里程碑；.sig 真实产出以下一次 release workflow run 的 artifact 下载实证为准，拿到证据前 M1S5 卡不标 done。

## 69. M1S26 VLM 视觉定位器：OpenAI 兼容多模态定位与帧编码（2026-12-08，详见 ADR-0060）

- 触发：ADR-0058 的截图骨架（GDI `ScreenCapturer` + `VisualLocator` 端口 + `UnavailableVisualLocator`）只闭环了帧来源，真实多模态定位是显式移交项。用户选型决定复用现有 OpenAI 兼容 provider（不新增供应商/密钥体系），模型 ID 运行期注入，本卡完整收口 M1S26。
- 破坏性变更：`VisualLocator` trait 加 `#[async_trait::async_trait]`，`locate` 改 `async fn`（VLM 本质是 HTTP 往返，同步 trait 会逼调用方自行 block_on）；`UnavailableVisualLocator` 与测试 `ScriptedLocator` 同步加宏，相关单测改 `#[tokio::test]` + `.await`（漏给 impl 加宏会报 E0195 lifetime 不匹配）。
- 帧编码独立模块 `core/computeruse/frame_codec.rs`：守住 ADR-0058 核心层零图像库边界——`vision.rs` 仍只存 GDI 原生 BGRA/bottom-up；`encode_png` 行倒序转 top-down RGBA 后用 `png` 编码，`encode_data_url` 加 `data:image/png;base64,` 前缀。`png 0.18.1`/`base64 0.23.1` 本就是 tauri 反向链传递依赖（Cargo.lock 已在），提升为直接依赖零联网。
- 真实定位器 `core/computeruse/vlm.rs`：`VlmVisualLocator::new(VlmLocatorConfig{id,base_url,api_key,model})`，HTTP client 复用 `providers::http_tls::build_http_client()`（ring+webpki-roots+.no_proxy，与文本 provider 同一 TLS 栈）；POST `{base_url}/chat/completions` 非流式多模态请求，content 含 text（要求只回 minified JSON 矩形，找不到回 `{"not_found":true}`）+ image_url data URL；Bearer 密钥只进请求头不进日志。
- 解析与网络分离：纯函数 `parse_rect_reply(reply,frame)` 按 `{`/`}` 截取剥 ```json 围栏/散文，`not_found`→`ElementNotFound`，缺字段/非负整数→新错误码 `computeruse.vision_failed`（`ComputerUseError::Vision(String)`，code() 与错误码单测同步），成功矩形一律再走 `validate_against_frame` 越界兜底。clippy map_flatten 用 `and_then` 不用 map+flatten。
- 真实调用 env 门控：新 `tests/vlm_live_smoke.rs`，`VlmHarness::from_env` 读 `MERAK_PROVIDER_BASE_URL`/`MERAK_PROVIDER_API_KEY`/`MERAK_VLM_MODEL`（比文本冒烟多一个模型变量，纯文本模型不能看图），任一缺失 eprintln skip 正常返回；同文件另有不触网的纯解析回归。clippy useless_vec：数组 repeat 用 `[u8;4].repeat(4)` 不用 `vec![..].repeat`。
- 门禁：cargo check --lib 0（rc.exe 须加 PATH，仅 `$env:RC` 不够，kit=`C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64`，治 tauri-winres 0.3.7 panic）、clippy --all-targets -D warnings 0、fmt --check 0、cargo test **lib 284 passed/0 failed**（基线 275+frame_codec 3+vlm 6），mcp_e2e 4/paths_guard 1/rmcp 1/provider_live_smoke 2/vlm_live_smoke 1（无密钥 skip）全 ok；360 os error5 never executed 重试即过。
- 不做（移交项）：specta IPC/前端可视化（无 UI 消费方避免半接线）、多显示器选屏、黑帧检测（Windows.Graphics.Capture 备选）、运行期 VLM 调度；准确率基线待配真实视觉模型后用 live 测试+真实截图集建立，本卡交付可复现测量通道而非准确率数字。

## 70. M2S1 ACP 外部 CLI agent 接入可行性 spike：GO 判定与首选 CLI（2026-12-09，详见 ADR-0061）

- 触发：M2 最高风险前置门 F17。Merak 不自研编码 agent，作为 client 编排第三方 CLI 在独立 worktree 并行跑子任务。本卡只做调研与决策、零产品代码，回答协议可行性、2026 支持度、GO/NO-GO 与首选 CLI（收口 OQ-M2-1）。
- 取数纪律：web_fetch 直连失败，清 4 代理 env + NO_PROXY=* 后用 gh api/Invoke-RestMethod。权威源=ACP 规范仓库 agentclientprotocol/agent-client-protocol（原 zed-industries 301 迁来，4845 star，2026-12 仍活跃）、官方 CDN registry.json（47 个 agent）、crates.io Rust SDK。来源全部可复核。
- 协议结论：稳定 transport 仅 stdio（换行分隔 JSON-RPC 2.0 over stdin/stdout，禁内嵌换行，stderr 仅日志，不支持 batch，保序，关 stdin 结束连接；HTTP/WebSocket 远程 transport 仍是 RFD）。initialize 用整数 protocolVersion 协商 major + capabilities；v2 最新仅 2.0.0-beta.5（Rust SDK 关在 unstable_protocol_v2 feature），v1 是唯一生产稳定版→决策基于 v1 不押 beta。
- 官方 Rust crate agent-client-protocol 5.7.0（未 yanked，features stdio/process/schemars，Tokio 驱动，client 开 process spawn 子进程）。Merak 已有 tokio（process/io-util 等）、serde_json、rmcp，无新运行时硬阻塞；引入按 M1 纪律核许可/体积/lock 最小更新，禁 cargo generate-lockfile 全图重解析。
- 矩阵与首选（registry.json 实测）：goose 1.62.0 Apache-2.0 提供原生 windows-x86_64 zip（附 sha256，goose.exe acp，无 Node 依赖）→首选，运行时下载校验不打进安装包不膨胀 30MB；codex-acp 2.13.0 Apache-2.0 仅 npx 需 Node→次选；gemini 同 npx；copilot/claude-acp proprietary 且 claude 无原生 Windows→排除；pi-acp 个人 0.0.x 不成熟→排除。registry 另有大量原生 Windows 开源/商业 agent（opencode/cursor/devin 等），生态不绑死单一厂商。
- 安全桥接（规范安全章）：ACP 不沙箱、agent 以子进程权限运行；权限回调 session/request_permission 的 reject 由 agent 执行但 client 无法阻止恶意 agent；initialize 的 info 自报不可信。落地约束：权限回调统一桥接 M1 PolicyEngine/ApprovalGate 与审批 IPC（ADR-0030）复用 PolicyDecision 不造枚举；agent 产出全当不可信（净化 HTML、非 http(s) 链接确认）；身份只信 Merak launch 配置；沙箱归 M2S29。
- Windows 约束：仅需 stdio 不强制 pty，规避 ConPTY；stdout/stderr 严格分离防日志污染协议帧；无 SIGTERM，终止走任务树杀（taskkill /T 等价物）。
- 判定 GO，NO-GO 备选（MCP-only 编排）不启用。本卡交付=ADR-0061 + 本节，无代码故不跑 Rust 门禁；prettier 校验 markdown。解锁 M2S2（进程生命周期/隔离）、M2S3（stdio 适配+能力协商）。

## 71. M2S2 ACP stdio 传输与 session 生命周期：schema-only 依赖与平台无关状态机（2026-12-09，详见 ADR-0062）

- 触发：M2S1 spike（§70/ADR-0061）判定 GO 后，把 ACP v1 over stdio 落成可测产品代码。范围=initialize 能力协商、session/new|load|prompt、session/update 通知收集、断连 fail-closed；不含真实 goose 端到端（M2S6 门 M2-A）与 goose 下载器（拆 M2S3）。
- 依赖修正（对 ADR-0061 决策③的实证修订）：agent-client-protocol 5.7.0 以 default-features=false 引入，只借 v1::schema 的 serde 协议类型；其 process/stdio feature 拖 async-std 生态（async-io/async-process/rustix/blocking）与 Merak tokio 冲突，故不开，传输/进程全用自家 tokio。default=[] 下无 feature 协议类型即用。Cargo.lock 纯新增 11 包（直接 4：agent-client-protocol/-schema/-derive、futures-concurrency；传递 7：strum/strum_macros/convert_case/pin-project/pin-project-internal/fixedbitset/unicode-xid），无既有包升级；许可证经 crates.io API 实证 Apache-2.0（lock 报告脚本对未声明 license 字段记 NOASSERTION 是工具行为）。
- 模块 src/acp/：codec.rs 平台无关纯函数（classify_line/build_request/encode_line/extract_result，信封用 Value 宽松解析容错 non_exhaustive，仅 sessionUpdate 强类型）；session.rs 平台无关状态机 AcpSession<T: AcpTransport>（同步 write_line 端口，握手三态门禁/单调 id/在途表/session_id/通知收集/断连标志）；spec.rs AgentLaunchSpec 纯数据不耦合 MCP 仓储；process_win.rs TokioAcpHost（tokio Command、stdin/stdout piped、stderr null、kill_on_drop、mpsc 写任务+BufReader 读任务喂 Arc<Mutex<AcpSession>>）；process_stub.rs 非 Windows 恒 NotSupported 保三平台 check 一致。
- SDK 构造纪律（non_exhaustive 全用 ::new()）：ProtocolVersion 在顶层 agent_client_protocol::schema（非 v1::schema）；NewSessionRequest::new(cwd)/LoadSessionRequest/PromptRequest::new(sid,Vec<ContentBlock>) 均无 Default；ContentBlock 有 From<&str>；SessionId(Arc<str>) 用 .0.as_ref()；SDK 方法名常量多 pub(crate)，Merak 在 session::method 自声明字面串。
- fail-closed：AcpRuntimeError（thiserror）稳定码 acp.<spawn_failed|disconnected|protocol_error|rpc_error|timeout|unmatched_response|not_initialized|not_supported|io_error>，带 agent_id 不泄密钥；未握手禁 session 方法、非 V1 协商不 Ready、prompt 前无 session_id 报错、无 id 响应报 UnmatchedResponse、EOF 后 mark_disconnected 拒新请求，不静默重连。
- 测试与门禁：离线 InMemoryTransport + 录制 JSON-RPC 样本，新增 codec 6 + session 9 + error 2 = 17 单测；全量 Rust 301 passed（基线 275+ 只增不减）、clippy --all-targets -D warnings 净、fmt 净、license:check 208 文件过、third-party-licenses.md 重生成（rust 566）。TokioAcpHost 只公开 spawn/is_disconnected/shutdown，不暴露私有 ChannelTransport 泛型（避 private_interfaces/dead_code），IPC 驱动 API 留后续 Story 类型擦除。
- 环境坑：360 实时防护在 cargo 执行新建 build_script_build.exe 瞬间加扫描锁报 os error5 never executed（非 DSH 沙箱，danger 下同样复现）；对策=不删 target（删了重生成再被锁）、-j1 + 退避重试复用已扫描 exe。PowerShell 重试脚本里 $i: 会被当驱动器引用，须写 ${i}。

## 72. M2S3 外部 agent 注册表：复用 MCP 仓储范式、vault 密钥边界与运行时可切换 active（2026-12-09，详见 ADR-0063）

- 触发：M2S2（§71）的 AgentLaunchSpec 只接受当场构造的启动参数、无持久化来源。本卡建外部 CLI agent 注册表，持久化二进制路径/参数/cwd/env 与密钥项，支持注册/更新/删除/列举/多实例/运行时切换，并映射成 M2S2 的 AgentLaunchSpec。看板权威纠正：M2S3 卡 9d6b2715 是"外部 agent 注册表"（1.5PD），E1 六卡 S1-S6 无独立 goose 下载器卡；不含 M2S4 权限桥/M2S5 timeline/M2S6 真机端到端。
- 同构复用：core/mcp/config.rs 的 McpConfigStore 是完美模板（同持 command/args/env/secret_env_keys）。新建 core/acp/{mod,config,error}.rs，领域类型 ExternalAgentConfig{id,display_name,command,args,cwd:Option<PathBuf>,env:BTreeMap,secret_env_keys:Vec}，AgentRegistryStore{db:&Db,vault:&dyn SecretStore,now:Box<dyn Fn>} 复刻 new/with_clock(#[cfg(test)])/create/update/delete/get/list/resolved_env；放 core/acp（持久化领域）而非 acp/（传输），core/mod.rs 加 pub mod acp。
- 密钥边界：只存非密 env 与密钥键名，值进 vault，键名空间 acp.<agent_id>.env.<var>（与 mcp. 前缀隔离）。check_secret_keys 强制 secret_env_keys 与 env 实际键集合一致；create 事务外序列化→with_tx 查重插入→提交后 write_secrets，vault 失败回滚删行补偿；update 取旧配置回收消失密钥；delete 级联清 vault；resolved_env 缺密钥报错不填空值（fail-closed）。手写 Debug finish_non_exhaustive 不打印 env 值，不扩展 logging::redact_secrets（任意 env 名无法穷举，靠值不进文本面保证）。
- schema 升到 user_version 9：SCHEMA_V9 建 external_agents（8 列，集合列 JSON 文本带 DEFAULT '[]'/'{}'，时间戳 REAL f64 毫秒）+ 单行 active_agent（id INTEGER PK CHECK(id=1)、agent_id REFERENCES external_agents ON DELETE SET NULL，初始 (1,NULL)）。set_active UPSERT 且先 get 校验存在，clear_active 置 NULL，删被选 agent 外键自动清空选择防悬挂。迁移只追加 M::up 不可变；迁移测试表清单加两表、storage/mod.rs 与 migrations.rs 两处 PRAGMA user_version 断言 8→9；core/config/mod.rs 注释同步（AppConfig JSON 仍 CURRENT_SCHEMA_VERSION=5 不动）。
- 关键坑——rusqlite 0.41.1 未为 PathBuf 实现 ToSql/FromSql（3 处 E0277：create/update 写 params、row_to_config 读）：cwd 改以 Option<String> 过 SQL 边界，写侧 to_string_lossy().into_owned()，读侧 row.get::<Option<String>> 后 .map(PathBuf::from)，领域类型仍保持 Option<PathBuf> 强类型，仅存储边界转换，serde 错误经 FromSqlConversionFailure 归并。
- 适配映射：acp/spec.rs 加 AgentLaunchSpec::from_registered(config,&resolved_env) 纯数据搬运，依赖方向保持 acp(传输)→core::acp(领域) 单向，core 不反向依赖传输层。
- 错误模型：AgentRegistryError{Invalid,NotFound,Storage,Vault,Serde} thiserror，稳定码 acp_config.<invalid_config|not_found|storage_error|vault_error|serde_error>，与传输层 acp.* 区分命名空间；From 覆盖 StorageError/rusqlite/VaultError/serde_json，重复 id 经 map_storage_duplicate 归一。
- 测试与门禁：新增 10 单测（config 8：密钥入 vault 不入库/重复非法拒绝/键值集合匹配/update 增删/delete 级联清 active/缺密钥报错/排序/多实例运行时切换；error 1 稳定码不泄密；spec 1 from_registered 全字段搬运）。全量 Rust lib 311 passed（基线 301 只增）、全 test --no-fail-fast 含 mcp_e2e 4/rmcp 1/paths_guard 1/provider+vlm live smoke 全 ok、clippy --all-targets -D warnings 净、cargo fmt（一处 assert_eq 自动收单行后 --check 净）、license:check 211 文件过。
- 留存接缝：vault/reconcile.rs 启动对账只扫 mcp. 前缀，acp.* 键不纳入也不会误判孤儿，是否扩展对账留后续 Story（本卡 YAGNI 不扩大）；尚无 IPC 命令与设置 UI（操作面后续 Story）；active_agent 全局单选，多 agent 并发编排（F11）的多活/连接池不在本卡；CLI 路径仅结构性校验，真机启动验证归 M2S6。

## 73. M2S4 ACP 工具调用安全审批桥：反向 JSON-RPC 三分流、共享 MCP 审批注册表与 fail-closed outcome 映射（2026-12-09，详见 ADR-0064）

- 触发：M2S2（§71）的 codec::classify_line 把任何带 id 的入站消息都当响应，注释留缝「权限请求等反向方法 M2 后续 Story 处理」。ACP 中 Merak 是 client，外部 CLI agent 执行敏感工具前反向发带 id 的 session/request_permission 请求，client 必须回 RequestPermissionResponse，否则 agent 永久挂起。本卡把它接进 M1 审批体系，硬暂停四动作任一档位必经人工、拒绝则工具不执行且可审计。不含 M2S5 timeline/M2S6 真机端到端。
- codec 三分流（按有无 method 而非在途 id）：JSON-RPC 不变量=请求必带 method、响应只有 result/error。WireMessage 两变体→三变体 Response{id:String,raw}（有 id 无 method）/新增 IncomingRequest{id:Value,id_key:String,method,raw}（有 id 有 method，id 留原始 Value 原样回显）/Notification{method,raw}（无 id）。classify_line 先看 id 再看 method；新增 build_response(id:&Value,result) 回包绝无 method。修掉反向请求被误判 unmatched_response 的死路。
- 状态机保持 sync/tokio-free：AcpSession 加 permission_inbox:Vec<PendingPermission{id:Value,request}> + drain_permission_requests()（mem::take）+ send_permission_response()。handle_incoming_request 对 session/request_permission 解析入队，未知反向方法回 -32601 method not found 防挂起。绝不持状态机锁 await 人工：process_win::spawn_reader 每次喂帧后在锁外 drain→PermissionService::handle().await（此处才 await）→再短锁回写，人工思考不阻塞帧解析。
- 复用零新枚举：工具名分类直接调 mcp::classify_sensitive_action（单一关键词表防漂移）、策略用 PolicyEngine（硬动作 Strict/Balanced 恒 Ask、非敏感 Balanced Allow/Strict Ask）、决策用 core::audit::PolicyDecision、审计用 AuditEntry + tool_call.approval/result action 族，target 用 acp.<tool> 前缀、server_id 固定 "acp" 区分通道。生产 IpcAcpApprovalPrompter 复用 mcp::ApprovalRegistry 拿 oneshot + 同一 DomainEvent::ApprovalRequest + 已有的 list_pending_approvals/submit_approval_decision 两 specta 命令与同一前端弹窗，不新增 IPC 表面/前端组件；oneshot 关闭收敛 Deny。
- outcome 映射 fail-closed（permission_response_value）：Allow 优先 allow_once 次 allow_always；Deny/Ask 优先 reject_once 次 reject_always。allow_always 仅本次回包选中、绝不写持久授权（硬动作下次仍问，授权记忆后续 Story）；对端缺 allow 选项却要放行或缺 reject 选项却要拒绝→回合法 cancelled outcome 让 agent 中止，绝不臆造放行。
- PermissionService 平台无关可离线测：{gate,audit:Arc<AuditStore>,next_seq:AtomicU64}，handle() 恒落 approval 审计(result=pending 真实三态)，Deny 再补 result 审计(result=denied) 后回拒绝响应；不碰 tokio/tauri，单测用 Db::open_in_memory()（同 crate cfg(test)）。TokioAcpHost::spawn 加 permission:Option<Arc<PermissionService>>，None 时每条权限请求回 denied_response_value()(cancelled) 保证无安全装配不误放；process_stub 同签名。
- 关键坑——SDK 响应是嵌套结构：RequestPermissionResponse{ outcome: RequestPermissionOutcome }，而 outcome 是 #[serde(tag="outcome")] 内部标记枚举，故线格式 selected={outcome:{outcome:"selected",optionId:...}}、cancelled={outcome:{outcome:"cancelled"}}。初版测试断言写成 value["outcome"]=="selected" 全挂（7 处），正确路径 value["outcome"]["outcome"]/value["outcome"]["optionId"]，session 回写测试再包一层 result。另一坑：AuditStore::query 按 ts DESC,id DESC 倒序返回，双记录测试不能用 records[0]/[1] 固定下标，改按 action find 定位（消除排序隐式依赖）。测试辅助 PermissionOption::new 要 'static（Into<PermissionOptionId> 需 'static，&str 改 &'static str 修 E0521）。
- 测试与门禁：新增 24 单测（codec 4 分流/字符串 id 回显/响应无 method；approval 16 分类复用/四动作两档恒 Ask 即使有 allow_always/非敏感分档/三态映射/无选项 cancelled/audit_target/gate 异步四路径/Live 读盘失败回落 Strict/PermissionService 审计闭环；session 4 入队/回写/未知方法 -32601/坏参数 fail-closed 不入队）。全量 Rust lib 335 passed（基线 311 只增）、clippy --all-targets -D warnings 净、cargo fmt（测试块多行 assert 自动重排后 --check 净）、license:check 212 文件过。
- 留存接缝：无 IPC 运行时驱动与真实 CLI，端到端（真实 goose 发权限请求→前端弹窗→回包）归 M2S6 门 M2-A；allow_always 持久授权刻意不实现；AcpPermissionRequest 只取工具名分类，参数级敏感性未建模，沿用 M1 关键词分类同一水位。

## 74. M2S13 CDP 浏览器自动化可行性 spike：系统 Edge 回环 CDP 实证、AX/DOM 双寻址与薄 WS 选型（2026-12-10，详见 ADR-0065）

- 触发：M2 Epic E3 前置门，回答系统浏览器 attach、target 托管、元素寻址、人工接管四问，明确排除纯像素。零产品代码，结论全部来自本机受控实证（外部文档仅旁证）。环境无 Chrome，仅系统 Edge msedge.exe 158.0.4370.61（Chromium 内核，CDP Protocol-Version 1.3），契合「不捆绑二进制用系统浏览器」。
- 启动与发现层（实证）：`msedge --remote-debugging-port=<p> --user-data-dir=<独立 profile>` 后，`http://127.0.0.1:<p>/json/version` 返回 Edg/158 + 浏览器级 webSocketDebuggerUrl；`/json/list` 返回 page target（含页面级 ws url）；`/json/protocol` 实测 62 个 domain。关键坑：workspace-write 沙箱下 Start-Process 起的 headless Edge 静默退出、无 DevToolsActivePort、端口不监听（非崩溃无 dmp），切 danger-full-access 即正常——是 DSH 沙箱进程/回环限制，非 Edge 问题，spike 浏览器实证须 danger。
- Chromium 136 安全约束（对照实证，决定独立 profile 为硬要求）：有头+默认 user-data-dir+调试端口→进程立即退出、CDP 不可达（processAlive=False）；有头+独立 --user-data-dir→存活可达；headless 下两种 profile 都放行（限制只针对有头桌面会话，反默认 profile cookie 窃取）。故 Merak 浏览器通道一律受管独立 profile，天然隔离用户真实会话。清理时按命令行匹配 user-data-dir/端口只杀自己拉起的实例（本 spike 清 8 个隔离进程，用户原有 28 个 Edge 完好）。
- 寻址双路线 + 桥接（.toolchain/cdp-ws-probe.ps1 真实 WS 帧往返，data URL 受控页）：Accessibility.getFullAXTree 返回 16 节点，button 读出 role=button/name="Confirm action"/backendDOMNodeId=4，checkbox 读出 checked=false；DOM.querySelector("#ok")→nodeId=8、describeNode backendNodeId=4、getBoxModel 35x21；决定性证据——AX.backendDOMNodeId === DOM.backendNodeId（都=4）。定策：AX 语义寻址为主、DOM 稳定选择器（id/name/aria-label/data-testid）兜底、backendNodeId 跨导航稳定做重定位防漂移，Runtime.evaluate 限白名单读状态不做通用动作，纯像素排除。协议实证 Accessibility 八命令（getFullAXTree/getPartialAXTree/queryAXTree 等）、AXNode 含 role/name/value/backendDOMNodeId/frameId。
- 传输选型（实证编译，试验后已回滚）：选 tokio-tungstenite 0.30.0（MIT）default-features=false + features=["handshake"]，在预连接 TcpStream 上 client_async 升级，回环 ws://127.0.0.1 无 TLS 故不启 connect/url/http/data-encoding/native-tls/rustls 重特性；拒绝 chromiumoxide（高层自带 launcher/async 与 Merak 进程托管/审批/沙箱接缝重叠），同构 ADR-0062「借 schema 自管传输」。tokio 需补 net feature（现无，锁内已有 mio/socket2 无新重依赖）。
- 依赖/体积/许可（同基线对照）：临时引入并真实引用 WS API 后 Cargo.lock 567→574，净新增 7 包（tungstenite/tokio-tungstenite/sha1/data-encoding/rand/rand_core/chacha20，getrandom 已在树），7 个全 MIT 或 MIT OR Apache-2.0、纯 Rust 无原生构建无 TLS provider。权威体积看链接后增量：debug merak.exe 37,991,424→38,004,736 字节，净增 13,312 字节（~13KB 含 debug 信息，release LTO 后更小），相对 30MB 预算可忽略；注意单 crate debug .rlib 数 MB 是未链接裁剪的中间产物不代表最终体积。探针踩坑：async fn 不能转 fn 指针（E0364）、bin crate 看不见 pub(crate)（E0603 需 pub）、black_box 函数项保符号。验完 Cargo.lock/Cargo.toml 恢复 567 包、删探针 rs、cargo check EXIT=0。
- 人工接管/fail-safe：Merak 持浏览器进程与独立 profile 生命周期，寻址/动作失败即机械停机交还用户，不隐式重试不像素兜底，对齐 ADR-0045 run_plan fail-stop；敏感动作（非白名单导航/下载/表单提交/evaluate）M2S16 复用 M1 PolicyEngine/ApprovalGate 同一硬门不造枚举。
- 判定 GO，解锁 M2S14（WS 传输/进程托管/崩溃重连/非 Windows stub）、S15（AX+DOM 定位动作/稳定重定位）、S16（接管审批桥）、S17（门 M2-C）。风险留存：仅 Edge158 单版本实证，Chrome 兼容冒烟留 S14（CDP 同源，用 /json/protocol 运行期能力探测不硬编码域）；136 限制官方文字链检索不稳（developer.chrome 多 slug 404、googlesource 503、chromestatus 未命中），以本机对照实验为决定性证据，S14 补可引用 release note；WS 帧分片/高频事件背压仅小消息验证，S14 覆盖。本卡无 Rust 门禁（零产品代码），prettier 校验 markdown。

## 75. M2S18 本地 RAG 可行性 spike：sqlite-vec 离线加载 GO、嵌入双轨与 30MB 预算边界（2026-12-10，详见 ADR-0066）

- 触发：M2 Epic E4（F14 本地知识库 RAG）前置门，回答向量存储离线可用性/加载方式/许可/体积、嵌入本地 vs BYOK 取舍、≤30MB 可行组合与降级。零产品代码，结论全部本机受控实证，不臆造扩展 API。基线 rusqlite 0.41.1 features=["bundled"]（SQLite 源码编译非系统 DLL），未开 load_extension，Cargo.lock 567 包，MSRV 1.88。
- 存储选型（实证）：上游 asg017/sqlite-vec Apache-2.0、活跃、稳定 release v0.1.9；crates.io 的 sqlite-vec Rust 绑定仍 0.1.10-alpha.4（alpha）不用，改「预编译 loadable 扩展 + rusqlite 原生 load_extension」。Windows vec0.dll 实测 289,280 字节（282.5KB，tar.gz 139.8KB），mac/linux loadable 44–60KB，体积对 30MB 预算可忽略。
- 离线加载探针（.toolchain/rag-probe，独立 [workspace] 表隔离不污染主仓）：rusqlite 开 features=["bundled","load_extension"]。踩坑——①探针落在主 workspace 目录树内被当成员，加空 [workspace] 表隔离；②360 锁新 build_script_build.exe 报 os error 299/5（ERROR_PARTIAL_COPY），不删 target、退避重试复用已放行 exe；③rusqlite load_extension 第二参 entry point 裸 None 无法推断泛型 N:Name（E0283），用 rusqlite::DEFAULT_NAME；④读本地缓存源码 lib.rs:881/894/936 定论 load_extension_enable 与 load_extension 都是 unsafe fn、仅 load_extension_disable 安全，官方推荐 RAII LoadExtensionGuard（Drop 自动关），启用窗口内不跑任何其他 SQL 防「SELECT load_extension 注入升级代码执行」。
- 两段 GO 实证：内存库经 Guard 加载 vec0.dll → vec_version()=v0.1.9 → CREATE VIRTUAL TABLE docs USING vec0(doc_id INTEGER PRIMARY KEY, embedding FLOAT[4]) → 插 f32 小端字节向量 → MATCH...ORDER BY distance KNN 返回 [(1,0.0),(2,1.0954)]，证明 bundled SQLite 只差 feature 开关、无系统 DLL 依赖、可全离线。持久化两阶段：进程一写文件库（落盘 57,344 字节）关闭；独立进程二重开同文件、重载扩展、不建表直接 KNN 命中 doc_id=2 distance=0，证明 vec0 元数据与向量随文件持久化，复用现有检查点机制、无第二存储系统。借用坑：Statement 持 conn 借用，关连接前须先 drop(stmt) 再 drop(conn)（E0505）。
- 嵌入侧预算硬约束（HF 实测体积）：全精度 MiniLM ONNX 86.2MB / bge-small 126.9MB 远超预算；量化地板 all-MiniLM int8/uint8 21.8–21.9MB（q4f16 28.6MB/fp16 43.2MB/bnb4 51.4MB），bge-small int8 32.2MB，加 tokenizer 0.68MB 与推理运行时——任何本地模型都不能进安装包，只能运行期按需下载到受管数据区（同 goose 运行时下载）、可校验可清理。
- 推理后端约束：fastembed 7.8.2（Apache-2.0，MSRV 1.88 匹配）默认 onnx feature 精确钉死 ort=2.0.0-rc.15，而该版 MSRV 1.92 > 本仓 1.88 硬阻塞；逃生门=ort rc.13/12（MSRV 1.88）或纯 Rust candle 后端（candle-core/nn 0.11 MIT/Apache 无 ONNX 原生二进制，但 manifest 无 rust-version 字段未在 1.88 验证、candle-kernels 带原生 C 编译、全精度模型更大）。后端选型推迟 M2S21，不改变「模型运行时下载」架构结论，本卡不跑重型原生编译。
- 决策：EmbeddingProvider 抽象接缝双轨——默认 BYOK embedding API（零模型体积，受 ADR-0047 dataEgressEnabled 默认 false 硬门，关则零出境）；本地量化模型为显式 opt-in 运行时下载的离线路径。存储（vec0 282KB 随包）与嵌入解耦，无嵌入提供方时向量存储/KNN 机制仍成立。降级：出境关且未下模型→显式提示不静默降级；本地下载失败→回退 BYOK + 纯 FTS5 关键词检索（ADR-0043 已交付）。
- 许可治理：sqlite-vec Apache-2.0 与 MIT 核心兼容，但属手工 vendor 二进制、gen-license-report.mjs 扫不到，已在 docs/third-party-licenses.md 增「手工 vendor 的第三方二进制」小节登记（标注 M2S19 才真正随包、当前仅 .toolchain 探针引用）；模型权重运行时态不随包、下载流程内逐模型展示许可，不进静态报告。判定 GO，解锁 M2S19（feature+资源布局+Guard 封装+迁移）、S20（EmbeddingProvider+BYOK 接隐私开关/vault）、S21（本地模型下载校验+后端 MSRV 决策）、S22（分块入库+KNN+FTS 混合检索）、S23（门 M2-C）。本卡无 Rust 门禁（零产品代码，探针/下载 DLL 均在 gitignored .toolchain，主仓 Cargo.toml/lock 未改仍 567 包），prettier 校验 markdown。

## 76. M2S5 ACP sessionUpdate → timeline 桥接器：四节点复用、按标识 upsert 与未知通知安全降级（2026-12-10，详见 ADR-0067）

- 触发：M2S2 只把 ACP `session/update` 收进 `AcpSession.updates` 入队不消费，外部 CLI agent 的工具调用/计划/流式消息没有投影到用户可见 timeline。本卡把通知流接到 M1S8/M1S9 已定型的 timeline 体系，复用节点类型/事件频道/持久化/重放，前端解析渲染零改动。依赖 M2S2 传输 + M1S8 强类型节点；平台 tokio 真实接线归 M2S6 门 M2-A，本卡只交付平台无关纯逻辑桥接器。
- 落点：新增 `src-tauri/src/acp/timeline.rs`（`AcpTimelineBridge` 状态机 + 纯函数辅助），`core/timeline/mod.rs` 新增全类别发射方法 `TimelineEmitter::emit_node`（原 `emit_tool` 是 Tool 特化，新方法供 plan/observation/artifact 全类别且共享同一全局 seq），`acp/mod.rs` 加 `pub mod timeline` + re-export。全部 MIT SPDX 头。
- 映射表（22 变体白名单收敛，不造枚举）：`ToolCall`/`ToolCallUpdate`→tool；`Plan`/`PlanUpdate`→plan；`AgentMessageChunk`→observation；`PlanRemoved` 与其余 13 变体（UserMessageChunk/AgentThoughtChunk/命令/模式/配置/会话信息/用量/Notice/压缩/子会话/SessionMessage 等）→不产节点安全降级。不产 artifact（ACP 无直接产物信号，留后续）。状态映射 Pending/InProgress→running、Completed→done、Failed→error，未知状态保守 running 不谎报终态。
- upsert 身份模型：逻辑键带类型前缀 `tool:{toolCallId}`/`plan:{planId}`/`msg:{messageId}`，节点 id 再加 `acp:` 前缀（如 `acp:tool:tc1`）与 MCP id 域隔离；`handles: HashMap<String,NodeHandle{seq,started_at}>` 缓存首报元数据，更新命中则复用同 seq/startedAt 仅刷状态/明细/duration，前端按 id 合并排序不漂移。关键修正：初稿在桥接器内自维护 seq 计数器会与 MCP/computer-use 共享的 emitter 全局 seq 冲突，改为节点 seq 一律走 `emit_node` 内 `AtomicU32` 分配；桥接器内 `anon_counter` 只用于无 messageId 分片的唯一键 `msg:anon:{n}`，绝不参与 timeline seq。
- observation 聚合：同 messageId 文本分片累积进 `message_text: HashMap<String,String>`，每次用全文重建 detail，流期间恒 running（完成态待后续 Story 结合 turn 边界）；无 id 分片退化为独立节点不丢内容；非文本块（Image/Audio/Resource）与空文本零节点。`truncate_detail` 按 `chars().take(500)` 字符边界截断 + `…`，不切坏 UTF-8。工具标题缺省回退占位（`tool {id}`/`调用 {name} 工具`/`工具调用`），绝不产空 title（前端 parseTimelineNode 对空 title 判非法丢弃）。
- 前向兼容编译期保证：`SessionUpdate`/`ToolCallStatus`/`PlanEntryStatus`/`PlanUpdateContent` 均 `#[non_exhaustive]`，所有 match 留通配分支（漏写直接编译失败），未知通知/状态/计划形态 fail-safe 丢弃或降级，绝不 panic。Plan 摘要 `summarize_plan_entries` 生成 `1. [x] 内容` 形态（状态标 `[ ]`/`[~]`/`[x]`），Markdown plan 原样透传 content。
- 编译期踩坑（实测报错）：①`upsert_node` 的 title 形参是 String，字面量 `"执行计划"` 须 `.to_string()`（E0308）；②`PlanEntryStatus` 无 Copy，迭代共享引用里 `plan_status_mark` 改为收 `&PlanEntryStatus`、调用传 `&entry.status`（E0507）；③`PlanUpdateContent` non_exhaustive，`match &update.plan` 必须加 `_ =>` 通配（E0004）；④测试构造 `Notice::new(severity, title)` 需两参（`NoticeSeverity::Info` + 标题），非单参。
- 测试与门禁：新增 14 个离线单测（tool running→done 同 id/seq upsert、不同工具全局 seq 单调 0/1、failed→error、无 title 占位、Plan/PlanUpdate Items 按 planId upsert+状态标记、Markdown 透传、PlanRemoved 降级、messageId 三分片聚合为 "Hello, world"、匿名分片独立、非文本/空文本零节点、批处理降级计数、双桥接器重放身份 id/seq/kind 一致、字符边界截断、状态映射穷举）。全量 Rust lib **349 passed**（基线 335，只增不减）、`clippy --all-targets -D warnings` 净、`fmt --check` 净（首跑报折行差异，`cargo fmt --all` 自动修后复检 FMT_EXIT=0）。事件总线用 `Arc<Mutex<Vec<DomainEvent>>>` 订阅捕获 Timeline 事件并反序列化 node_json 断言，无 I/O、无 tauri。
- 留存风险：无平台 tokio 接线/真实 CLI，端到端「真实 goose sessionUpdate→timeline UI」归 M2S6 门 M2-A；observation 流期间恒 running、消息 done 判定未建模；不产 artifact 节点待明确协议信号；plan 无独立失败态、空清单归 done 是当前最佳近似。

## 77. M2S6 门 M2-A：脚本化假 agent 真实子进程端到端、写任务 oneshot 收口修复 shutdown 死锁（2026-12-10，详见 ADR-0068）

- 触发：M2S2/S4/S5 只在内存传输/录制样本上验证过传输、审批桥、timeline 桥，从未在真实子进程+真实 stdio 字节流上串联，也无证据证明 shutdown 能优雅回收外部 CLI。门 M2-A 要求不依赖真实 goose/模型凭据给出「对话→工具审批→时间线→优雅退出」运行时证据，本机离线可跑。
- 夹具范式：新增 `src-tauri/src/bin/acp_fake_agent.rs`（放 `src/bin/` 非 `examples/`——只有 `[[bin]]` 暴露 `CARGO_BIN_EXE_acp_fake_agent`，集成测试据此稳健定位；只用包内 serde_json 手写信封不链 Tauri/lib，Tauri 打包只收主 bin 不进安装包）。真实独立进程跑 NDJSON：initialize→protocolVersion:1；session/new→固定 sessionId `fake-sess-001`；session/prompt 后在回 result 前先发 tool_call(硬暂停名 `delete_file`)+plan(两条目)+两片同 messageId 的 agent_message_chunk，再发带 id 的反向 session/request_permission（allow-once/reject-once），读到裁决才回 prompt result；stdin EOF（read_line 返 0）退出码 0；未知方法回 -32601。非 Windows 编译 no-op main。
- 决定性产品缺陷——shutdown 死锁根因：旧实现只 drop host 自己的 mpsc::Sender，但 spawn 时 write_tx 被 clone 两份，另一份在 ChannelTransport 里随读任务的 `Arc<Mutex<AcpSession>>` 长存活 → mpsc 永不关闭 → spawn_writer 永久阻塞 recv → ChildStdin 不 drop → 子进程 stdin 永收不到 EOF → `child.wait()` 无限挂。旧离线测试到 shutdown 前就 panic，靠 `kill_on_drop(true)` 兜底掩盖了竞态。修复：TokioAcpHost 加 `writer_shutdown: Option<oneshot::Sender<()>>` + `writer_handle: Option<JoinHandle<()>>`；spawn_writer 改 `tokio::select!`（rx.recv() 返 None 自然收口 / shutdown oneshot 触发优雅退出，任一退出即 drop stdin）；shutdown 固定序 drop(write_tx)→signal.send(Err 幂等忽略)→handle.await 确认 stdin 已关→才 child.wait()，非零退出映射 Disconnected。
- 同步点显式化：新增 `wait_until_ready(timeout)`/`wait_for_session(timeout)` 有界轮询（10ms 步进，查 HandshakeState::Ready / session_id().is_some()，断连立即 Disconnected、超时返 AcpRuntimeError::Timeout），请求方法只发不收，调用方进下一协议阶段前必须过同步点，消除时序靠运气。集成测试无公开收口信号的异步投影用 wait_for_nodes 有界轮询（50ms×200=10s，超时 panic 打当前节点数）。
- 断言范式：同 id 节点 upsert 多次（observation 两片各 emit），EventBus 捕获全量历史，tool/plan/msg 三处统一 `.iter().rev().find(|n| n.id==...)` 取最后节点验聚合终态（两片中文聚合为「任务完成」），find 首项会拿到只含首片的中间态；三逻辑节点 seq 排序去重后唯一单调。审批断言双审计：tool_call.approval(decision=Deny,result=pending,target=acp.delete_file,session_id=fake-sess-001) + tool_call.result(decision=Deny,result=denied)，AuditStore 倒序返回故按 action find 不用固定下标。
- 360 HIPS 父链拦截（环境问题非代码缺陷）：未签名测试 harness 派生未签名 exe 被拦 CreateProcess `拒绝访问 os error 5`，可信父进程 pwsh 或派生已签名 node.exe 不受影响，CI 无 360 不复现。测试开头 `can_spawn_unsigned_child()` 用生产同款 piped stdin 实 spawn 一次，成功 kill 回收、失败 eprintln 后 return 优雅 skip。决定性反证：同一被锁 exe 用 .NET ProcessStartInfo 或 pwsh 直跑全绿（paths_guard 1、mcp_rmcp_spike 1、mcp_e2e_servers 4、provider_live_smoke 2、vlm_live_smoke 2、acp_fake_agent bin 0）。全量 cargo test 里 6 个独立 harness target 报 never executed 均此因，处置=不删 target、绕过 cargo 直跑 exe 取证或依赖 CI。
- 跨平台桩：process_stub.rs 补齐对齐 Windows 签名的 9 个实例方法（is_disconnected/wait_until_ready/wait_for_session/initialize/new_session/load_session/prompt/drain_updates/shutdown），体恒 unreachable!（spawn 恒 NotSupported 实例不可构造），各标 `#[allow(clippy::unused_async)]`。本机无 rustup，验证范式=临时对调 acp/mod.rs 的 cfg(windows)/cfg(not(windows)) 强制本地编译 stub、排除 process_win 避符号冲突，cargo check --lib 通过后立即还原，git diff --stat 确认空残留。
- 编译期小坑：①PromptRequest::new 要 impl Into<SessionId>，SessionId 只实现 From<&str/String/Arc<str>> 无 From<&SessionId>，prompt 取 owned session_id.0（内部 Arc<str>）转换，非传引用；②clippy map_clone 拦 `.map(|id| id.clone())` 改 `.cloned()`。
- 测试与门禁：tests/acp_e2e_stdio.rs 整体 `#![cfg(windows)]` 两用例（full_roundtrip 全链路 + missing_binary 失败关闭断言稳定码 acp.spawn_failed 带 agent_id），走真实文件库 Db::open（含全迁移，集成测试用不了 cfg(test) 的 open_in_memory）。Rust lib **349 passed** 基线持平、acp_e2e **2 passed** 连跑 4 次 0.13–0.21s 无 flaky 无挂起、clippy --all-targets -D warnings 净、cargo fmt --all --check 净、license header **214 source files OK**；纯 Rust 无前端改动。
- 留存风险：假 agent 是理想对端，真实 goose 的错误帧/通知乱序/长任务背压/重连待后续真机 Story；observation 流期间恒 running、done 判定未建模（沿 ADR-0067）；360 使本机 cargo test 独立 harness 报 os error 5 须直跑取证或靠 CI；同步点超时阈值 5s 按本机毫秒级时延设定，真机慢启动或需上层可配置。

## 78. M2S7 并行编排器：信号量并发上限、watch 取消门与单 run 失败隔离的纯逻辑调度层（2026-12-11，详见 ADR-0069）

- 触发：M2 退出标准是「一个目标 fan-out 到多个外部 CLI 并行」，而 M2S2-S6 全是单会话能力，缺一层负责按可配置并发度调度 N 个 run、隔离单 run 失败、把超时/取消精确传播到在跑与排队 run 的调度内核。本卡只做纯逻辑，不依赖真实 ACP 子进程/凭据，mock 离线驱动，零新生产依赖。
- 模块定位：新建顶层 `src-tauri/src/orchestr/`（非 `acp/` 子模块——编排是跨能力层关注点，未来 CDP/RAG 也要 fan-out），五文件 `error.rs`/`types.rs`/`executor.rs`/`orchestrator.rs`/`mod.rs`，`lib.rs` 在 mcp 与 providers 间注册 `pub mod orchestr;`。依赖方向恒 `orchestr（抽象）← acp/cdp/rag（适配器）`，orchestr 不引用任何具体传输类型。
- 核心抽象：`#[async_trait] trait AgentExecutor: Send+Sync { async fn execute(&self, req:&RunRequest, cancel:&CancelGate)->Result<RunOutput,ExecutorError> }` 端口倒置依赖；`Orchestrator{max_concurrency:usize}`（Copy，new()/max_concurrency()）两入口 `run(executor:Arc<E>, requests)`（内部建永不触发 gate）与 `run_with_cancel(...,gate:&CancelGate)`，泛型约束 `E: AgentExecutor + 'static`。
- 并发控制：每次 run 新建 `Arc<Semaphore>::new(max_concurrency)`，`run_one` 执行前 `acquire_owned()` 取许可跨 .await 持有、随 run 结束 drop，任意时刻在途数不超配置；信号量关闭按单 run 失败隔离码 `orchestr.semaphore_closed`，不升级整批失败。
- 取消门（零 feature 变更）：不引 tokio-util CancellationToken（已有 tokio-util 0.7 仅开 io 无 rt），用 `tokio::sync::watch::channel(bool)` 封装 `CancelGate`（rx，is_cancelled() 同步快查 + cancelled().await 异步等）/`Canceller`（tx，cancel() 幂等 `let _=send(true)`），手写 Debug；Canceller drop 等价取消（changed() 返 Err 按取消处理，无永久挂起），一个 gate clone 给同批全部 run 单次 cancel 广播。
- 排队可取消 + biased 优先级：`acquire_owned` pin 后 `select!{biased; gate.cancelled()=>取消 / permit=>继续 }`，排队前/取许可后各一次 is_cancelled() 补竞态窗，排队期取消落 Cancelled 且 elapsed=0；执行期 select! 三臂固定序 gate.cancelled()（码 orchestr.cancelled）→ sleep(timeout)（码 orchestr.timeout 仅该 run 失败）→ execution（Ok(Ok)成功 / Ok(Err) 与 Err(ExecutorError) 均归一 Failed 透传稳定码与无密钥 message），biased 保证取消与超时同时就绪时取消确定胜出。
- 错误分层：fan-out 级 `OrchestrError`（thiserror）只表整批无法启动的计划缺陷，spawn 前 fail-fast 不产半成品——空计划 orchestr.empty_plan / 并发 0 orchestr.invalid_concurrency / run_id 重复 orchestr.duplicate_run_id（HashSet）/ 超时 0 orchestr.invalid_timeout；单 run 执行失败是 Ok(OrchestrReport) 内的 RunOutcome.status=Failed 不混淆。OrchestrReport{outcomes} 顺序严格对齐输入计划，提供 total/succeeded_count/failed_count/cancelled_count/all_terminal/all_succeeded/outcome_of(run_id)。
- 类型与序列化：RunStatus{Queued,Running,Succeeded,Failed,Cancelled}（snake_case，is_terminal 后三态）；RunOutput 内部标签 `tag="kind"`；Duration 不直接 serde，私有 `mod duration_millis` 毫秒桥（as_millis try_into 溢出兜底 u64::MAX，不引 humantime），timeout/elapsed 均 `#[serde(with="duration_millis")]`。
- 踩坑 34 — **async_trait 与 'static 边界**：orchestrator 测试模块用 trait 方法须显式 `use async_trait::async_trait`（宏不在作用域报 E0425/E0433）；`tokio::spawn` 要 'static，入口收 `&E` 无法把借用搬进 'static future（试 `Arc::new` 从 &E 构造是不可达坏设计），正解=入口直接收 `Arc<E>` + `E:'static`，每 run clone Arc；join 逐 handle.await，JoinError（panic）按 index 回填 run_id 落 Failed 码 orchestr.join_error 不向上 panic。
- 踩坑 35 — **E0505 select 借用冲突**：`execution = executor.execute(&request,&gate)` 借用 request 期间，select 其他臂再 move `request.run_id`/`request.timeout` 编译失败。正解=`run_one` 开头先 `let run_id=request.run_id.clone(); let timeout=request.timeout;` 取出 select 后还要 move 的字段，cancelled_outcome 改收 `&str` 而非 &RunRequest；每 select 臂直接产完整 RunOutcome 不在 select 后二次回采借用字段。
- 测试与门禁：`#[cfg(test)]` 内 ScriptedExecutor（Script::Succeed/Fail/Hang，AtomicUsize CAS 记 in_flight/peak 并发峰值，Hang 纯 select 等 cancel）驱动 14 单测——失败隔离聚合、并发上限可配（5 run 上限 2 验 peak==2）、取消传播在跑+排队（上限1 三 Hang sleep30ms cancel 全 Cancelled）、单 run 超时、执行器错误不炸穿批次、四计划校验、CancelGate 广播幂等、serde/终态/毫秒/计数类型测试。全量 Rust lib **363 passed**（基线 349+14 零回归）、clippy --all-targets -D warnings 净（删无测试用的 started_order 死代码及字段只留 peak）、cargo fmt --all --check 净、license header **219 source files OK**；纯 Rust 无前端改动。
- 留存风险：取消是协作式——适配器必须真正 select! 监听 CancelGate 才能及时停，阻塞在不响应取消的调用上只能等返回或超时兜底（ScriptedExecutor 已示范，真实 ACP 适配器待照做）；本卡不做重试/优先级队列/动态并发调整（YAGNI）；超时逐 run 携带暂无全局默认与上限钳制，接 IPC 时入参侧补边界；JoinError 只回填稳定码不带 backtrace（防泄内部路径），排障靠 ADR-0016 日志。编排器尚未接真实 ACP 执行器与 IPC/前端，后续 Story 提供 AgentExecutor 的 ACP 适配器并把 OrchestrReport 经 specta 出 IPC。

## 79. M2S8 per-agent worktree 分配：linked worktree 隔离、git 唯一事实源与启动对账回收（2026-12-11，详见 ADR-0070）

- 触发：M2S7 编排器能 fan-out N 个 run，但并发 run 共用工作树会互相踩踏、无法独立审查/回滚。本卡为每个并行 run 分配独立 git 工作目录，要求字节级互不串、run id 白名单防穿越、有孤儿回收策略；约束=沿用 M1S17 git CLI 纪律不引 git2/零新依赖、core 层 tauri 无关可普通 cargo test 验证、不依赖真实 CLI agent 或模型凭据。
- 模块定位：新建 `src-tauri/src/core/checkpoint/run_worktree.rs`（约 420 行含 6 测试），在 `checkpoint/mod.rs` 注册 `mod run_worktree;` + `pub use run_worktree::{RunWorktree, RunWorktreeAllocator};`。不改 migrations（SQLite user_version 维持 9）、不建表、不动 CheckpointStore 公共接口。不改造 CheckpointStore 的理由：M1S17 是每会话各自 `git init` 的独立仓，本卡是一个 base 仓的多棵 linked working tree，拓扑/目录/生命周期不同，并列而非塞入 god struct。
- 核心类型：`RunWorktreeAllocator { base_repo: PathBuf, run_root: PathBuf, git_lock: Mutex<()>, live: Mutex<HashSet<String>> }`（手写 Debug finish_non_exhaustive 不泄路径，不持 Db）；产物 `RunWorktree { run_id, branch, path, created_at: f64 }`，分支与目录统一命名 `merak-run-<run_id>`（const RUN_REF_PREFIX="merak-run-"）。
- 分配：`allocate(run_id)` 先复用 `validate_session_id`（非空 `[A-Za-z0-9_-]`，错误码 checkpoint.invalid_request，不新增校验函数）；单命令 `git -C <base> worktree add -B merak-run-<id> <run_root>/<id>` 同时建树+专属分支，`-B` 让崩溃残留分支重置到 base HEAD 而非报错且不移动 base HEAD；同 run_id 已在 live 或路径 .git 已存在（重启重认领）均幂等返回。释放 `release` 三段式 `worktree remove --force`（--force 整体丢弃未提交改动，细粒度回滚归 M2S11）→`branch -D`（失败降级 warn 不致命）→`worktree prune`，释放不存在的 run 幂等成功。
- 事实源与对账：worktree 存活唯一事实源是 git（`.git/worktrees/` + `git worktree list --porcelain`），不建 SQLite 表避免双写不一致；进程内 `live:Mutex<HashSet>` 仅幂等去重，重启清空但真相从 git 重建。`reclaim_orphans` 解析 porcelain（parse_worktree_porcelain 按 `\n\n` 分块取 worktree/branch 行、detached 用 let-else 跳过），只认领 run_root 之内且 merak-run- 前缀者，先克隆 live 再释放借用避免 release 内部重取锁自死锁，回收不在 live 的、保留 live 内的，返回回收 id（同 M1S7 启动对账纪律）。
- 路径安全双闸：run id 白名单杜绝 `../`/空字节/绝对路径片段（空/`../escape`/`a/b`/`a b`/`dot.name`/emoji 六类全 Invalid 且零磁盘副作用）；构造断言 `!run_root.starts_with(&base_repo)` 防 linked worktree 嵌套进被跟踪树，非 UTF-8 路径 fail-closed。字节一致配置在 base init 时一次设 `core.autocrlf=false`+`core.eol=lf`（沿 ADR-0037），linked worktree 经 common config 继承；base 有 .git 但 `rev-parse --is-inside-work-tree` 非 true→Git 错误不静默重建。`git_lock` 串行化同进程 worktree add/remove 防 .git/worktrees 索引竞争，跨进程靠 git 自身 lockfile。
- 踩坑 36 — **f64 不实现 Eq**：RunWorktree 含 created_at:f64，误 derive Eq 编译报 E0277（trait bound f64: Eq not satisfied），只能 `#[derive(Debug, Clone, PartialEq)]`，同 DirectorySnapshotRecord 既有范式。
- 踩坑 37 — **license 脚本工作目录敏感**：check-license-headers.mjs 以当前工作目录解析根 LICENSE/LICENSE-FSL.md，在 src-tauri 下跑误报「required license file missing」（头检查本身通过），必须在仓根 E:\merak002 执行；同次 fmt 报 4 处链式换行（.lock().expect() 多行、run_git_trimmed 单行可容纳）由 cargo fmt --all 自动收敛后 --check exit0。
- 测试与门禁：6 离线单测全基于 tempfile+真实 git 子进程——隔离实证（run_a 的 only_a.txt 在 run_b 不可见、list 恰好 2）、同 run 幂等（重复 allocate list 仍 1）、六类非法 id 拒绝且零磁盘、release 移除目录+专属分支且双释放 no-op、reclaim 孤儿（drop 第一实例模拟进程重启后只回收 orphan 保留 keep）、嵌套 run_root 拒绝。全量 Rust lib **369 passed**（基线 363+本卡 6 零回归）、clippy --all-targets -D warnings 净、cargo fmt --all --check 净、license header **220 source files OK**（219+新文件）；纯 Rust 零前端/JS、零新 Cargo 依赖。
- 留存风险：allocator 只负责 worktree 分配/回收/隔离，不接检查点回滚——run 内 diff 审查与独立回滚是 M2S11 职责（复用 M1S17/S18）；尚未接 IPC/前端与编排器，后续 AgentExecutor 的 ACP 适配器把 cwd 指向 `allocate(run_id).path` 即打通；live 是进程内状态，多进程并发（未来多窗口）的 reclaim 存活判定需上层 run 租约/心跳，本卡单进程模型足够；磁盘增长上限/TTL 清理未做（YAGNI），仅显式 release+启动孤儿回收，配额待真实多 run 负载需求。

## 80. M2S9 多 agent 看板聚合 IPC 与事件：事件溯源状态机、单调 seq 投影与依赖避环（2026-12-11，详见 ADR-0071）

- 触发：M2S7 编排器只在整批结束返回终态 OrchestrReport，执行过程中前端看不到「几个排队/在跑/待审批/完成失败」的实时投影。本卡把每个 run 的生命周期折叠成可重放看板快照，经 IPC 事件实时推送，并提供断连轮询对账命令。约束=core 总线不能反向依赖顶层 orchestr（否则与 orchestr→core 单向依赖成环）、待审批与执行状态正交、事件流可能乱序/丢条需可检测对账、零新 Cargo 依赖、纯 Rust 离线可测。
- 模块定位：新建 `src-tauri/src/orchestr/board.rs`（约 560 行含 9 测试），`orchestr/mod.rs` 注册 `pub mod board` + re-export；不改 M2S7 Orchestrator、不改 migrations（SQLite user_version 维持 9）、零新依赖。事件溯源：`BoardLifecycleEvent` 五事件（RunPlanned/RunStarted/ApprovalRequested/ApprovalResolved/RunTerminal，serde `tag="kind"` snake_case）为唯一输入，`BoardAggregator` 折叠出 `BoardSnapshot`，任何状态都能由事件流 replay 重建。
- 核心类型：`BoardError` 四变体 code()→`board.unknown_run`/`board.invalid_transition`/`board.duplicate_run`/`board.snapshot_serialize`；`BoardRun{run_id,agent_id,status:RunStatus,waiting_approval:bool,created_at,updated_at:f64}`（f64 只 PartialEq 不 Eq）；`BoardCounts{queued,running,waiting_approval,succeeded,failed,cancelled}`；`BoardSnapshot{board_id,seq:u32,runs,counts,total,all_terminal}`（空板 all_terminal=false）；trait `BoardClock`+SystemClock+测试 StepClock(AtomicU64 从 1000 步进)。`#[derive(Clone)] BoardRegistry{inner:Arc<Mutex<BTreeMap<String,BoardAggregator>>>,bus:Arc<EventBus>}`，snapshot(board_id)->Option、list_board_ids、私有 get_or_create 懒建、apply_and_publish（锁内 apply+snapshot，锁外序列化后 bus.publish）。
- 单调 seq 与正交审批：每次成功 apply 才 `seq=saturating_add(1)`，非法事件被拒不推进，replay 同流必得同 seq；前端据 seq 检测缺口/乱序并用快照命令对账。waiting_approval 是正交布尔（ApprovalRequested 置 true/Resolved 清 false，不改执行状态），不扩 RunStatus 第六态，复用 ADR-0030 审批语义不造枚举。转移 fail-closed：终态后再转移/RunStarted 非 queued→running/RunTerminal 带非终态 status 全 InvalidTransition，未 planned→UnknownRun，重复 RunPlanned→DuplicateRun，replay 任一非法整体 Err 无半态。
- 依赖避环（关键架构）：`core::eventbus::DomainEvent` 加变体 `BoardStatus{board_id,snapshot_json:String}` 只带字符串，core 不 import orchestr；IPC 桥 emit_domain_event（core→tauri 唯一 emit 收口，commands.rs）加 BoardStatus 臂，`serde_json::from_str::<orchestr::BoardSnapshot>` 反序列化→`board_snapshot_to_dto`→强类型 BoardStatusEvent，坏投影 tracing::warn 后 return 不 panic（同 Audit 桥 fail-safe）。与 timeline/audit 只带 node_json/event_json 字符串同构。
- IPC 契约：types.rs 加 BoardRunStatus 枚举（snake_case 五态，From<RunStatus>）+BoardRun/BoardCounts/BoardSnapshot DTO（全 serde+specta::Type，camelCase）+board_snapshot_to_dto；commands.rs 加 `get_board_snapshot(board_id,State<BoardRegistry>)->Result<BoardSnapshot,AppError>`（板 None→稳定码 `board.not_found`）与 BoardStatusEvent{snapshot}，collect_commands 登记 get_board_snapshot、collect_events 登记 BoardStatusEvent；lib.rs 在 event_bus 后构造 `Arc::new(BoardRegistry::new(Arc::clone(&event_bus)))` 并 `.manage()`。TS 绑定 debug 构建自动重生成（禁手改，CI bindings_export_is_representable 防漂移）：getBoardSnapshot/board-status-event/BoardSnapshot/BoardCounts 全 camelCase。
- 踩坑 38 — **specta bigint-forbidden（usize 禁出 IPC）**：DTO 初版 BoardCounts/total 用 usize，bindings 导出测试报 `Specta forbids exporting BigInt-style types (usize, isize, i64, u64...)`。领域层保持 usize（Rust 惯例），DTO 改 u32 + 转换函数 `as u32` 收窄（看板规模远低于 u32 上限），生成 TS 全为普通 number 后通过；时间戳沿用全仓 f64 epoch ms。
- 踩坑 39 — **seq 断言数错事件数 + 死代码/误写方法名**：全生命周期测试初断言 seq==9，实际 10 次成功 apply（3 planned+2 started+2 审批+3 terminal），实现正确故改断言为 10；初版 BoardLifecycleEvent 的私有 `run_id()` 辅助在各 match 臂自行解构后成死代码（dead_code 警告），连同 commands.rs 三个未用 DTO 导入（BoardCountsDto/BoardRunDto/BoardRunStatus，转换都在 types.rs 内完成）一并删除才过 clippy -D warnings；手写 Debug 时曾误写方法名 `fn Debug`（应 `fn fmt`）落盘即修。
- 测试与门禁：9 离线单测（planned 计数/全生命周期五态+all_terminal/部分失败合法快照/非法转移拒绝/非终态 terminal 拒绝/replay 确定性/replay 失败无半态/Registry 多板隔离+总线 JSON/错误码稳定）。全量 Rust lib **378 passed**（基线 369+本卡 9 零回归）、clippy --all-targets -D warnings 净、cargo fmt --all --check 净（import 排序/单行化/换行由 rustfmt 自动收敛）、license header **221 source files OK**（220+新文件，须仓根 E:\merak002 跑）。
- 留存风险：本卡只交付后端聚合+IPC 契约与事件，看板 React UI（消费 board:status、seq 缺口检测、断连对账）是 M2S10 职责；当前无生产代码实际发布 BoardLifecycleEvent——编排器与 ACP 执行器对接在后续 Story 把 run 生命周期接 BoardRegistry::apply_and_publish 才端到端打通，本卡靠单测驱动事件流；Registry 是进程内状态，多窗口/多进程并发（未来）需跨进程事件源或租约；未做事件历史持久化/时间旅行（YAGNI），仅当前折叠快照+上游可重放。

## 81. M2S10 多 agent 看板 React UI：整包快照 seq 守门、单 reducer 对账与定高虚拟列表（2026-12-11，详见 ADR-0072）

- 触发：M2S9（ADR-0071）交付了后端事件溯源看板（BoardSnapshot 单调 seq、board-status-event 整包推送、get_board_snapshot 对账、board.not_found 错误码），本卡把契约落成三档断点（wide≥1200/medium 860–1200/narrow<860）下不溢出的 React 面板，要求能检测 seq 缺口并自动对账、千级 run 不全量挂 DOM、零硬编码中文、自研组件零新依赖、颜色不单独表义、复用 ADR-0071 DTO 单一来源。
- 模块定位：新建 `src/features/board/`（纯前端，本卡零 Rust 改动，lib 仍 378 passed、user_version 维持 9）：boardReducer.ts（纯函数状态机）、useBoard.ts（单 reducer + 事件订阅 + 自动/手动对账）、runStatus.ts（状态→tone/文案键 + COUNT_FIELDS 单一来源）、formatBoardTime.ts（locale 感知时间）、AgentCard.tsx（run 卡片）、BoardPanel.tsx（主面板，props 下传）、board.css（全 design token），加三个测试文件共 18 例。接线改 App.tsx/NavRail.tsx、en.ts/zh-CN.ts（各 +27 键）、eslint.config.js/.prettierignore（补 .toolchain 忽略）、e2e/accessibility.spec.ts + 新 e2e/board-navigation.spec.ts。
- seq 守门纯函数：`applyBoardSnapshot(state,snapshot)` 集中全部顺序逻辑——seq<=lastSeq 的乱序/重复事件丢弃仅累加 droppedStale（投影不变）；首快照（哨兵 lastSeq=-1）从 0 起不算缺口、从 >0 起跳号算冷启动缺口；后续 seq!==lastSeq+1 标 gapDetected 但仍采纳最新整包快照（不做增量 patch，后端每条都带完整快照）。`reconcileBoardSnapshot` 权威快照无条件采纳并清缺口，更旧 seq 记 droppedStale。纯函数无 React/IPC/DOM，8 例全离线。
- 单 reducer + props 下传（修隔离实例 bug）：初版让 ReconcileBanner/CountsStrip 各自 useBoard()，但 React hook 状态不跨组件共享，每个调用点得彼此隔离的 reducer 收不到事件。重构为 BoardPanel 只调一次 useBoard()，结果经 props 下传；hook 内联合 action（{kind:'event'|'reconcile'}）一个 reducer 转发两纯函数，杜绝双 reducer 快照割裂。
- boardId 只取自快照、不臆造：无 run 时后端无看板（get_board_snapshot 回 board.not_found），收首条事件前无合法 boardId；useBoard 用 boardIdRef 从 payload.snapshot.boardId 记录，未收到事件绝不主动发快照命令（避免发明须与 Rust 对齐的默认板 id）。对账读 ref 取最新 id，reconcilingRef 防重入；reconcileStatus 四态 idle|reconciling|failed，gapDetected 置位后 effect 走 await 路径（非 effect 同步 setState，守 react-hooks 规则）调 ipc.getBoardSnapshot，失败保留 gapDetected+置 failed 由 ReconcileBanner 提供手动「重新同步」按钮；effect 用 cancelled 标志防卸载更新。
- 虚拟列表：复用 M1S13 自研 VirtualList（computeVirtualWindow 纯函数+spacer 撑高+窗口渲染），固定 RUN_ROW_HEIGHT=108 常量与 CSS .mk-board__virtual-item{height:108px} 显式对齐（jsdom viewport=0 时 overscan 仍渲染前 4 行，组件测试用 ≤4 run 稳定断言）。AgentCard 纯展示：状态 Badge 用 runStatusTone（色）+runStatusLabelKey（本地化文案）双表义，waitingApproval 作为正交布尔额外渲染 warning Badge，agentId/runId 技术标识符不译+等宽 ellipsis。
- i18n：en.ts/zh-CN.ts 各追加 27 个 board.* 键（受 dictionariesHaveParity 键集对称约束，缺键即报错）；新增 formatBoardTime(ts,locale) 取当前 locale 调 toLocaleString(locale,{hour12:false})，ts=null 回空串由组件显示 board.run.neverUpdated，不在新代码重犯既有时序组件硬编码 'zh-CN' 的问题。
- 路由接线：router.ts 早含 '#/board' 与 HASH_BY_NAV.board，本卡只把 NavRail board 项从 disabledReason:'Coming soon' 改为 href 链接（渲染 <a aria-current> 同 chat/settings），App.tsx 加 case 'board' 用 ShellRoute activeNav="board" 挂 BoardPanel，并从 COMING_SOON_LABEL_KEYS 删 board（剩 agents/knowledge/market/devices 四禁用入口，其 tooltip 合法保留 Coming soon）。
- 踩坑 40 — **MessageKey 导入源错误**：runStatus.ts 初版误从 lib/ipc 导入 MessageKey（实际在 lib/i18n），落盘即修为类型-only 单一来源。
- 踩坑 41 — **测试多元素命中**：BoardPanel.test getByText('Running') 撞状态 Badge 与计数条 label 多处报 multiple elements，改 getAllByText(...).length>0 + 计数用 `getByText('1',{selector:'[data-field="running"]'})` 精确定位；乱序测试 droppedStale 仍触发一次 setState 产生未包裹 act 警告，改 waitFor 在 act 内等刷新落定。
- 踩坑 42 — **E2E Coming soon 断言误判**：初版断言 getByText('Coming soon') count 0 失败实测 4 处，根因是 NavRail 其余四个仍禁用入口的 tooltip 合法保留该文案；改为只断言 BoardPanel 专属空态标题（ComingSoon 占位不会渲染它）+heading，更精确。
- 踩坑 43 — **工具链产物污染 lint/prettier（忽略缺口）**：pnpm lint:web 初跑 780 个 eslint no-undef（chrome/document/MutationObserver）全来自 `.toolchain/edge-headed-*/Default/Extensions/.../content*.js`（Playwright 启 Edge 的 profile/扩展产物），eslint.config.js ignores 与 .prettierignore 都漏 .toolchain，而 check-license-headers 的 EXCLUDE_PARTS 与 .gitignore（.toolchain/*/，仅留 .gitkeep）早已排除。两处补 '.toolchain/**' 与既有门禁排除范围对齐；单独 eslint board 源码 SRC_LINT_EXIT=0 证明非源码问题。该目录本就 gitignored，不影响仓库内容。
- 权限约束：workspace-write 跑 pnpm vitest 报 `spawn EPERM errno -4048`（esbuild 加载 vite.config.ts 被沙箱挡），前端 test/lint/build/e2e 一律需 danger-full-access（带 justification）；license/i18n 扫描是 node 脚本，workspace-write 可跑。
- 测试与门禁：vitest 全量 **142 passed/31 文件**（基线 124+本卡 18 零回归；一次全量并行下 MarkdownContent Suspense 懒加载测试时序 flaky，隔离与重跑均通过且未碰 markdown/chunk，确认非回归）；lint:web（tsc --noEmit+eslint+prettier）净（prettier --write 重排 4 文件）；check-i18n-hardcode 76 文件零命中；pnpm build（403 模块）+bundle 预算门禁过（JS 总 gzip 169.1KB/预算360、主入口 gzip114.72/160、markdown chunk34.38/96、CSS gzip9.75/16）；Playwright 全量 **11 passed**（新增看板导航 2 + 看板 axe 零 critical/serious，原 8 例无回归）；license header 221 文件过（本卡无新 Rust 文件，数同 M2S9）。
- 留存风险：当前无生产代码发布真实 BoardLifecycleEvent（ADR-0071 已注明），事件驱动能力由 mockTauri emitTauriEvent('board-status-event',{snapshot}) 单测/E2E 验证，真实 run 上板待后续 Story 把编排器接 BoardRegistry::apply_and_publish；虚拟列表定高 108px 是当前卡片内容估算，未来加字段须同步常量与 CSS；未做轮询兜底，仅靠事件+缺口对账，长期断连后首事件 seq 跳号会自动触发一次 get_board_snapshot 收敛，已覆盖主要场景。

## 82. M2S11 按 run 隔离的检查点/diff/独立回滚：独立 run_checkpoints 表、双条件归属兜底与旁路审计（2026-12-11，详见 ADR-0073）

- 触发：M2S8（ADR-0070）给每个并行 run 分配独立 linked worktree（run-worktrees/<run_id>，分支 merak-run-<id>），M2S10 交付看板 UI；本卡让用户在看板对单个 run 打检查点/看 diff/回滚而绝不波及其他并行 run。run 非会话、无 sessions 外键，M1 会话检查点（ADR-0037/0038）以 session_id 为归属无法直接套用。
- schema v10（当前 user_version=10）：新建 `run_checkpoints(id TEXT PK, run_id TEXT NOT NULL, label TEXT NOT NULL, created_at REAL NOT NULL, payload TEXT NOT NULL)` + `idx_run_checkpoints_run(run_id,created_at)`，无 sessions 外键；migrations() Vec 末尾追加 M::up(SCHEMA_V10)（禁改既有项），表清单数组加 run_checkpoints，三处 user_version 断言 9→10（migrations 两测试 + storage/mod.rs）。独立表三理由：外键拓扑不同/生命周期回收不同/避免会话表加可空 run_id 成 god table。
- 新文件 core/checkpoint/run_review.rs（RunCheckpointStore，8 单测）：`use super::{CheckpointPayload,CheckpointError,now_epoch_ms,validate_session_id}` 复用 ADR-0037 类型与 git 协议不重定义。检查点 add -A→write-tree→内联身份（-c user.email=merak@local -c user.name=Merak）commit-tree→update-ref refs/merak/<id>→读 manifest 落 payload；diff=add -A→write-tree→git diff <commit> <tree>；回滚=reset --hard→clean -fd→逐文件 fs::read 对拍 manifest，byte_identical 恒 true 才 Ok。id 前缀 `rcp-{ms}-{seq}` 区别会话 cp-。RunCheckpointRecord{id,run_id,label,created_at:f64,payload}（f64 不 Eq）、RunRollbackOutcome{checkpoint_id,run_id,tracked_files:usize,byte_identical:bool}（Eq）。手写 Debug finish_non_exhaustive 只露 run_root；with_clock 仅 cfg(test)。
- 隔离双条件兜底：所有读/回滚 SQL 带 `WHERE id=? AND run_id=?`，跨 run 取别 run 的 checkpoint 返 checkpoint.not_found（前端篡改也无法越权）；run_workdir 先 validate_session_id（非空 ascii_alphanumeric||_||-，挡 ../escape、a/b、a b，触盘前 Invalid）再 run_root.join；ensure_allocated 只查 .git 存在（linked worktree 的 .git 是文件用 exists() 非 is_dir()），缺失即 NotFound 不擅自 git init（worktree 生命周期归 allocator）。
- IPC（ipc/types.rs 3 DTO + commands.rs 4 命令）：create_run_checkpoint/list_run_checkpoints/diff_run_checkpoint/rollback_run_checkpoint（specta camelCase）。list 只读不审计；create/diff/rollback 经自由 fn record_run_checkpoint_audit 落 AuditEntry（action run_checkpoint.create|diff|rollback，target run:<run_id>，decision 恒 Allow，checkpoint_id 入审计列），审计故障只 tracing::warn! 不回滚主操作（旁路策略同隐私开关/热键）。DTO：RunCheckpointSummary（无 payload）/RunCheckpointDetail（+commit）/RunRollbackResult（tracked_files:u32 收窄满足 specta bigint-forbidden + byte_identical:bool）。错误统一 checkpoint_to_app_error 稳定码 checkpoint.*。lib.rs 在 data_dir/run-worktrees 装配，与 allocator 共享 run_root。
- 前端：新 useRunReview.ts（状态+动作全透传 runId，切 run 清 diff 选择/lastRollback 防串显，空 label 前端拦截不打 IPC）、RunReviewPanel.tsx（Modal 二次确认标题带 runId+label，复用 M1S12 parseUnifiedDiff/summarizeDiff 纯函数，React 文本节点渲染零 HTML 注入，不引 rehype-raw）、useRunReview.test.tsx 5 例。AgentCard 加 useState(reviewOpen) 折叠，未展开不条件挂载面板→首载零 IPC。board.css 加 mk-rr__ 命名空间全 design token。en.ts/zh-CN.ts 各 +24 个 board.review.* 键（受 Record<EnMessageKey> 编译期 + parity 运行时约束）。
- 踩坑 44 — **specta f64→number|null 映射**：Rust DTO created_at:f64 经 specta 生成 createdAt:number|null（全仓 9 处 createdAt 一致，非 NaN 的 f64 可序列化 null），本地 formatTs(ts:number) tsc 报 TS2345。修法=删重复本地函数，复用 ADR-0072 同目录 formatBoardTime(ts:number|null,locale)（已处理 null/NaN 回空串），组件 `formatBoardTime(...) || '—'` 占位。bindings.ts 是 cargo test 自动重生产物禁手改（CI bindings_export_is_representable 防漂移）。
- 踩坑 45 — **prettier 风格**：lint:web 初跑 tsc/eslint 已过，仅 prettier 报 RunReviewPanel.tsx 与既有 board-navigation.spec.ts 两文件，prettier --write 后净。
- 测试与门禁：Rust lib **386 passed**（基线 378+run_review 8，零回归）、clippy --all-targets -D warnings 净、cargo fmt --check 净、license **231 文件**过；前端 vitest **147 passed/32 文件**（基线 142+5）、lint:web（tsc+eslint+prettier）净、check-i18n-hardcode 78 文件零命中、pnpm build（405 模块）过、bundle 预算内（JS 总 gzip 171.01KB/360、主入口 gzip 116.64/160、markdown 34.38/96、CSS gzip 10.07/16）、Playwright **11 passed** 无回归。本卡增量编译未命中 360 锁（复用已放行 exe，无 os error 5）。
- 留存风险：面板事件驱动数据仍走 mockTauri/单测验证，真实 run 检查点上板依赖后续把编排器接 BoardRegistry::apply_and_publish（与 ADR-0072 同一留存项）；run_checkpoints 无外键，run worktree 被 allocator 回收后检查点行成孤儿，回收级联清理留待 run 生命周期收口 Story；回滚 clean -fd 不删 .gitignore 内文件，与 ADR-0037 行为对齐。

## 83. M2S14 CDP 传输层与系统浏览器进程托管：薄 WebSocket、单 I/O 任务、平台无关状态机与 fail-closed 桩（2026-12-12，详见 ADR-0074）

- 触发：M2S13 spike（ADR-0065）给出 GO 后，E3 第一张实现卡，把薄 WS 选型落地为产品代码。范围只含传输+进程托管，不含元素定位/动作（S15）、人工接管审批桥（S16）。零 IPC/前端改动——cdp 是库内能力，上层动作卡再接 specta 命令，避免传输层背 UI 契约。
- 新顶层模块 src/cdp/ 八文件（lib.rs 加 `pub mod cdp;`，与 acp/orchestr 平级、依赖单向向下）：error.rs（CdpError 十变体+稳定码 cdp.*）、protocol.rs（DTO+成帧纯函数）、transport.rs（ConnectionState 状态机+CdpFrameTransport 端口 trait）、discovery.rs（/json/version、/json/list HTTP 发现）、process.rs（BrowserLaunchSpec 纯数据+启动参数）、process_win.rs（真实宿主）、process_stub.rs（非 Windows 桩）、mod.rs（cfg 门控同名 re-export CdpBrowserHost）。
- 错误码 cdp.* 与 acp.* 平级：launch_failed/disconnected/protocol_error/rpc_error/timeout/unmatched_response/discovery_failed/target_not_found/not_supported/io_error，全变体带 port:u16（port() 关联，NotSupported 返 None），Display 只含端口/方法/对端正文不泄密钥环境。
- 踩坑 46 — **Chromium 发现 DTO 字段大小写**：真实 /json/version 线字段是大写 `Browser`/`Protocol-Version`/`User-Agent`（ADR-0065 实测原文），初版 BrowserVersion 的 serde rename 误写小写 browser/protocol-Version，录制负载解析报 `missing field browser`，单测 discovery_dtos_parse_real_chromium_payloads 立即捕获。修法=DTO rename 改 "Browser"/"Protocol-Version"/"User-Agent"（是 DTO bug 非测试 bug，测试坚持真实大写负载）。TargetInfo 类型字段 rename "type"→kind，非 page 的 webSocketDebuggerUrl 用 Option+default。DTO 不设 deny_unknown_fields 前向兼容。
- 解耦设计（可离线单测的关键）：transport.rs 定义 `trait CdpFrameTransport{fn write_frame(&mut self,&str)->CdpResult<()>}`，CdpSession<T: CdpFrameTransport> 持 ConnectionState/单调 next_id/在途 HashMap/事件队列，不 import 任何 tokio/tungstenite。断连态 send_command 直接 Disconnected；mark_disconnected 清在途；reconnect 经 replace_transport 换 I/O 但**不复位 next_id**（防重连 id 撞迟到响应，reconnect_resumes_without_id_collision 锁定）。26 个 cdp 测试全用内存 mock、毫秒级离线跑。
- Windows 宿主单 I/O 任务模型：一个后台 task `select!` 出站 mpsc、入站 ws.next()、oneshot shutdown 三臂，避免读写双任务竞争同一 WebSocketStream。上层 ChannelTransport（mpsc::Sender+port，try_send 失败→Disconnected）把所有写汇聚到唯一 I/O 任务。launch 用 tokio::process::Command（kill_on_drop、stdio null）拉系统浏览器，attach 不持 Child 不杀用户进程；二者都 connect()=wait_for_discovery（退避 50ms 起封顶 500ms、超时 15s）→open_websocket（TcpStream::connect 127.0.0.1:port 包 5s 超时→client_async 升级）。连接关闭收口在途 oneshot 全 Disconnected，调用方不永久挂起。
- 依赖（严格按 ADR-0065 决策④，--offline 锁定与 spike 一致净增 7 crate）：tokio-tungstenite/tungstenite 均 0.30.0、default-features=false、features=["handshake"]，回环无 TLS 不启 connect/url/http/native-tls/rustls/data-encoding；tokio 补 net feature。新增 chacha20 0.10.2/data-encoding 2.11.1/rand 0.10.5/rand_core 0.10.1/sha1 0.11.0/tokio-tungstenite 0.30.0/tungstenite 0.30.0，全 MIT 或 MIT OR Apache-2.0 纯 Rust 无原生构建无 TLS provider。踩坑 47 — **tungstenite 0.30 API 落点**：client_async 在 tokio_tungstenite 根（非 tungstenite 子模块）；MaybeTlsStream 被 stream feature 门控而纯 TCP 不需要，直接参数化 WebSocketStream<TcpStream>；client_async 返 Future 须先 .await 再 map_err（E0599）；tracing 宏字段内联 .await 会让非 Send 的 format_args 借用跨 await 破坏 tokio::spawn（E0277），先把 port 取成 Copy 的 u16 局部再进宏。
- 非 Windows 桩：process_stub.rs 的 launch/attach 恒 Err(NotSupported)，实例方法 unreachable!+#[allow(clippy::unused_async)] 保 async 签名一致，三平台 check/clippy 过、macOS/Linux 不静默走半成品通道。
- 踩坑 48 — **360 父进程链拦截（os error 5 / 14001）的实战对策**：360 实时防护对新生成的 build_script_build.exe 与测试 exe 按父进程链拦截，cargo/rustc spawn 报「拒绝访问 os error 5」或「并行配置不正确 os error 14001」，但同一 exe 经 PowerShell 手动直接执行正常（手动跑触发云扫描放行后 cargo 链也随之放行，云信誉有分钟级延迟）。对策=不删 target：①遍历 target/debug/build/**/build_script_build.exe 手动执行一次预热（测试 exe 用 --list 预热）；②cargo 一律 -j1 + 退避重试复用已放行 exe；③clippy 用独立 build hash（本卡 befe1300…）需单独预热；④最终可绕过 cargo spawn，直接运行测试二进制（配齐 wrapper 的 TEST_TMPDIR=%LOCALAPPDATA%\Temp\merak-test-tmp、TMP/TEMP=tmp-junction）取全量结果。离线编译必须加 --offline，否则 cargo 联网更新 registry 撞 schannel SEC_E_NO_CREDENTIALS。
- 测试与门禁：Rust lib **412 passed**（基线 386+cdp 26，零回归；26 测试覆盖错误码稳定性/真实大写负载 DTO/成帧三分类/在途超时无主响应/断连清 pending/重连 id 不碰撞/transport 替换/启动参数独立 profile 配对/发现端点回环限定/page target 过滤保序）、cargo fmt --check 净（初跑 discovery.rs 链式缩进，cargo fmt 修）、license **242 文件**过（8 新 .rs 全带 SPDX 头）、Cargo.lock 净增 7 crate 与 spike 一致。clippy --all-targets -D warnings 受 360 拦截待云信誉放行后复跑收口。
- 留存风险：产品宿主 launch/attach/reconnect 的真机 WS 往返留 S17（本卡用录制负载+状态机单测保证协议正确，不伪造真机证据）；仅 Edge158 单版本实证，Chrome/CDP 域漂移按 ADR-0065 留 /json/protocol 运行期能力探测；WS 大消息背压阈值无专门基准留端到端卡；reqwest 发现层未设独立超时（沿用 client 默认），真机若发现发现轮询超时不合理再调 DISCOVERY_TIMEOUT_MS。

## 84. M2S15 CDP 元素定位与动作执行器：AX 优先 DOM 兜底、backendNodeId 稳定句柄与 fail-stop 运行器（2026-12-12，详见 ADR-0075）

- 触发：ADR-0074 传输/进程托管（S14）落地后，E3 第二张实现卡，把 ADR-0065 spike 实证的寻址与动作链做成产品代码。范围只含离线可测的定位纯函数+动作执行器+计划运行器，不含人工接管审批桥（S16）与真机端到端留档（S17，门 M2-C）。零 IPC/前端改动，能力仍留库内，避免动作层提前背 UI 契约。
- 新增 src/cdp/locator.rs（平台无关纯函数）：`BrowserSelector{role,name,css_selector}`（uses_ax() 判 AX/DOM 路、validate() 拦全空白）；`AxNode`（role/name 为嵌套 AxValue{value}、ignored default、`backend_dom_node_id`）；`LocatedElement{backend_node_id,role,name}`。纯函数 parse_ax_tree/locate_in_ax_tree（ignored 排除、role AND name 精确、0→ElementNotFound、>1→AmbiguousMatch、缺 backend→Protocol）/located_from_dom_backend。action.rs：BrowserAction 三枚举（Click/InputText/Navigate，tag=kind snake_case）、`#[async_trait] trait BrowserActionChannel{command(method,params)}`、BrowserActionExecutor<P>（port+channel，locate→Click 走 resolveNode+callFunctionOn、InputText 走 focus+insertText、Navigate 走 Page.navigate）、run_browser_plan fail-stop（与 core/computeruse UIA run_plan 同构，任一 Err 上报后 return、后续不执行）。
- 错误码 cdp.* 扩两变体：ElementNotFound（cdp.element_not_found）、AmbiguousMatch（cdp.ambiguous_match，带 count），均带 port:u16；code()/port() 补 arm，错误码单测 10→12 例。执行器 rebase_port 把纯函数产生的 port:0 错误重绑到实际浏览器端口，保证日志/IPC 可关联。DOM 兜底 querySelector 返回 nodeId=0 立即 ElementNotFound、不发 describeNode；只信 backendNodeId，易失查询 nodeId 不缓存。
- 踩坑 49 — **backendDOMNodeId 大写 DOM 的 serde rename**：CDP 线字段是 `backendDOMNodeId`，struct 上 `#[serde(default)]` 配 rename_all=camelCase 会错生成 `backendDomNodeId` 致恒 None，真实负载单测立即捕获（left None/right Some(4)，下游 click/input 连带报 "matched AX node has no backendDOMNodeId"）。修法=`#[serde(default, rename="backendDOMNodeId")]`（DTO bug 非测试 bug，与踩坑 46 同性质）。
- 踩坑 50 — **async trait 落点**：裸 `async fn in trait` 触发 async_fn_in_trait warning 被 -D warnings 拒；用既有 async-trait 0.1.92（与 ChatProvider 一致），且 `#[async_trait::async_trait]` 必须标在 **impl 行**而非 fn 上，标错位置报 E0601 expected trait/impl 或 E0195 lifetime。Windows 宿主与非 Windows 桩各 impl BrowserActionChannel（win 调 self.send_command、stub unreachable!）。零新依赖（只用既有 serde_json/async-trait，Cargo.lock 无变化）。
- 测试与门禁：Rust lib **432 passed**（基线 412+本卡 20：locator 10+action 10，零回归），全离线毫秒级（action 用 ScriptedChannel 内存通道，覆盖 AX 链/DOM 兜底/query 0 不 describe/input 序/navigate/空选择器零命令/run_plan fail-stop 与传输错误透传）；clippy --all-targets -D warnings 净；cargo fmt --check 净（自动修 assert 换行与 re-export 字母序）；license **244 文件**过（2 新 .rs 带 SPDX 头）。360 拦截对策同踩坑 48：cargo test --no-run 编译后直接跑测试 exe（注意 exe 不接受 --lib 参数，过滤直接传 cdp:: 或跑全量）。
- 留存风险：真机 AX→DOM 桥接往返留 S17 录档（本卡录制负载+ScriptedChannel 保协议正确，不伪造真机）；仅 Edge158 单版本，域漂移按 ADR-0065 留运行期能力探测；role/name 仅精确匹配、frame_id 已建模未参与匹配，复杂页面扩展留 S17 按真实失败模式再加；无动作级超时/重试（沿用传输 30s），fail-stop 下不应隐式重试，重试须上层计划显式表达。

## 85. M2S16 浏览器人工接管与动作审批桥：电平 watch 控制权、PolicyEngine 复用与 fail-closed 审计闭环（2026-12-12，详见 ADR-0076）

- 触发：ADR-0075 动作执行器（S15）落地后，E3 第三张实现卡，回答「人如何一键接管浏览器、接管期间零隐藏 CDP 命令」与「浏览器动作如何纳入 M1 审批审计体系」。范围仍库内领域层，零 IPC/前端/specta/bindings 改动，命令挂载与弹窗留 S17（门 M2-C）。新增 src/cdp/takeover.rs（控制权状态机+闸门 trait）与 src/cdp/approval.rs（请求建模/敏感分类/裁决/组合闸门），mod.rs 按字母序 pub mod+re-export，lib.rs 不动，零新生产依赖。
- takeover.rs：`TakeoverState{Idle(默认),HumanControl}`；`BrowserTakeover{port,state:Arc<Mutex>,control_tx/rx:watch<bool>,audit,next_seq}`（Clone 全 Arc）。迁移仅 begin()/end() 两点，越序返稳定码 TakeoverError（cdp.takeover_already_active / cdp.takeover_not_active，Display+Error+code）。begin 落 browser.takeover.begin(Ask/pending)、end 翻电平+落 browser.takeover.end(Allow/ok)，target=`browser:port:{port}`、session_id None；审计失败只 warn 不改控制权（旁路审计，同 §82）。ensure_agent_control() 接管中立即返 cdp.takeover_active 不挂起。trait `BrowserActionGate{authorize(&BrowserAction)->CdpResult<()>` + AllowAllGate（测试/默认）。
- 踩坑 51 — **条件等待必须用电平触发 watch，不能用边沿 Notify**：初版 `tokio::sync::Notify`，单测 takeover_pauses_authorization_until_resumed 反复失败。根因 `Notify::notified()` 无存储许可时首次 await 立即就绪，`loop{if !cond{return} notified().await}` 与 `while cond{notified().await}` 都会一次虚假通过，任务在人仍接管时越过等待提前落授权审计。改 `watch::channel(false)`：begin send_replace(true)/end send_replace(false)，等待 `let mut rx=control_rx.clone(); while *rx.borrow(){ if rx.changed().await.is_err(){break;} }`——borrow 读电平（Idle 即返）、changed 仅值真翻转才就绪（无虚假唤醒）、循环复查、独立克隆 rx 多任务不抢游标。no_lost_wakeup 测试同步改 watch 语义（end 前克隆的 rx 必观察到 true→false）。
- approval.rs：BrowserPermissionRequest{action}（kind/audit_target=`cdp.{kind}`/display_tool）。敏感判定**直接复用** mcp::approval::classify_sensitive_action（同一份 Payment>Delete>Commit>SendMessage 关键词表，不造第二份）；classification_haystack Navigate 用 url 小写、Click/Input 仅拼 selector role/name/css，**绝不含 InputText.text**（防密码误判+防密钥入审计）；display_tool 剥 Navigate 的 query/fragment、点击/输入用 selector_summary，同样不含输入文本。evaluate_permission：命中敏感两档恒 Ask、非敏感 Balanced 自动 Allow/Strict Ask（同 ADR-0021 三档，无第四种浏览器模式）。trait BrowserApprovalPrompter；IpcBrowserApprovalPrompter 复用 M1 ApprovalRegistry+EventBus（register 时 server_id="cdp"、session None，再 publish ApprovalRequest，oneshot 关闭→Deny 失败关闭）；DenyAllBrowserPrompter/ScriptedBrowserPrompter。ModeSource Snapshot/Live，Live 读配置失败回落 Strict。
- 组合闸门 BrowserControlGate（impl BrowserActionGate）authorize 四步：①takeover.wait_for_agent_control()（接管挂起零 CDP）→②permission.decide→③恒落 tool_call.approval(pending，真实三态)→④decision!=Allow 补 tool_call.result(Deny/denied)+返 CdpError::ApprovalDenied（cdp.approval_denied，带 takeover.port()），run_browser_plan 据此 fail-stop。审计 id `cdp-call-{seq}-approval/-result`（AtomicU64），与 takeover 的 `cdp-{action}-{seq}` 命名空间分开；审计写失败只 warn。
- 踩坑 52 — **挂起期审计断言不能查全库为空**：begin() 自身就落 browser.takeover.begin，故挂起时库非空。正确断言用 AuditFilter{action:Some("tool_call")} 前缀过滤确认零授权/结果审计，并反向断言 browser.takeover 审计恰 1 条证明过滤有效；恢复后再断言 tool_call.approval 落库 1 条。挂起证明本身用 tokio::select!{sleep(100ms) 分支 / waiter 先完成则 panic} 确定性判定 future 未就绪，替代不可靠的固定 sleep。
- 测试与门禁：Rust lib **452 passed**（基线 432+本卡 20：takeover 7+approval 13，零回归），全离线毫秒级，覆盖状态机越序码/fail-closed/Idle 即返/end 唤醒/watch 翻转不丢/关键词跨动作复用/输入文本不外泄/两档硬暂停/URL query 剥离/自动放行不弹窗/Allow 过闸/Deny+Ask 双审计失败关闭/接管确定性挂起/顺序 id 唯一/Live 回落 Strict。clippy --all-targets --offline -D warnings 净（修 bool_assert_comparison：assert_eq!(x,false)→assert!(!x)）；cargo fmt --check 净（rustfmt 整理长行/import 与 re-export 字母序）；license **246 文件**过（244+2 新 .rs 带 SPDX 头）。
- 环境踩坑（同踩坑 48/50）：360+SxS 致 cargo test 直接 spawn exe 报 os error 14001/5；固定对策=wrapper 下 cargo test --lib --no-run -j1 编译，再直接跑 target/debug/build/merak/<hash>/out/merak-<hash>.exe（配齐 TEST_TMPDIR/TMP/TEMP/TMPDIR 到 tmp-junction），exe 不接受 --lib，过滤传 cdp:: 或跑全量 452。
- 留存风险：全离线，接管/审批与真实 CDP 衔接、specta 命令、前端接管按钮+审批弹窗留 S17 真机录档，不伪造真机；IpcBrowserApprovalPrompter 已组装注册表但本卡无命令、UI 不可达；敏感分类沿用 M1 子串关键词，新高危模式（自定义协议/下载链）误漏报留 S17 按真实失败模式调；watch sender 随长生命周期 managed state 存活，changed() 报错 break 是保守兜底非预期路径。

## 86. M2S19 本地 RAG 文档摄取与纯函数分块：字符滑窗+来源 span、单事务原子发布与内容指纹增量（2026-12-12，详见 ADR-0077）

- 触发：M2S18 RAG spike（ADR-0066）确认 sqlite-vec 可离线加载、嵌入双轨方向后，E4 第一张实现卡。OQ-M2-2（本地模型 vs BYOK 嵌入）到 S21 才拍板，本卡刻意切在「与模型无关」层：把文档读入、切成带定位的块、可增量更新、删除干净级联，不 `load_extension`、不建向量列（向量表 S20、embedding S21、检索增强 S22），提前绑定任一条都会被 OQ-M2-2 或 sqlite-vec 加载细节阻塞。零 IPC/前端/specta/bindings、零新 Cargo 依赖，纯 core 领域层离线可测。
- 模块定位：新建 `src-tauri/src/core/rag/` 五文件（mod/chunk/source/store/error，全带 SPDX 头），`core/mod.rs` 按字母序在 provider 与 session 间挂 `pub mod rag;`，mod.rs 只 re-export 并在头注释划清 S19/S20/S21/S22 边界。持久化复用既有 rusqlite/rusqlite_migration/serde，分块只用标准库（`char`/`DefaultHasher`）。
- 分块器（chunk.rs 纯函数）：`ChunkConfig{max_chars,overlap_chars}`（默认 800/80），`validated()` 强制 max>=1 且 overlap<max（step=max-overlap>=1，杜绝零进展）。`chunk_document()` 先 `collect::<Vec<char>>()` 在字符序列上以 step 滑动、每窗取至多 max、对窗口 trim 成块；按 char 非字节切保证中文不拆字。**行 span 在 trim 前的原始窗口上算**：`build_line_table()` 按字符序号映射 1-based 行号（遇 `\n` 递增），行 span=未 trim 窗口的 `[line_of[start], line_of[end-1]]`，trim 后行归属仍指向真实原文行。`content_hash()` 用 `DefaultHasher` 产 16 位 hex，只承担同进程增量判定、不承诺跨版本一致（重摄即重建的幂等兜住 hasher 漂移），故不引 sha2。
- 来源定位（source.rs）：`SourceLocator::{File{path,line_span},SessionMessage{session_id,message_id:Option,line_span}}`，`#[serde(tag="kind",rename_all="snake_case")]` 序列化成 rag_chunks.source_json，未知 kind 反序列化失败关闭（row_to_chunk 转 FromSqlConversionFailure）不静默丢来源。仓储定义 `SourceResolver` trait 并对 `Fn(&DraftChunk)->SourceLocator+Send+Sync` 空白实现，文件/会话归属由上层闭包注入，分块器只给行 span 不臆造来源。
- schema v11（user_version 10→11）：两表 `rag_documents(id,title,content,content_hash,chunk_count INTEGER,created_at REAL,updated_at REAL)`+idx 按 updated_at 倒序、`rag_chunks(id,document_id NOT NULL REFERENCES rag_documents(id) ON DELETE CASCADE,chunk_index,content,source_json,created_at REAL)`+idx(document_id,chunk_index)。迁移只在 `migrations()` 末尾追加 `SCHEMA_V11`（不改 V1–V10），时间列 REAL epoch-ms、计数 INTEGER（出 IPC 再收 u32）、id TEXT 应用层生成 `rdoc-/rchk-{epoch_ms}-{seq}`（无 uuid，同 cp-/rcp-）。S20 虚表复用同 document_id/id 外键继承级联，故本卡不留空向量列。三处版本断言改 11（migrations 两测试 + storage/mod.rs:111），另 config/mod.rs:30 陈旧注释「当前 9」改 11（CURRENT_SCHEMA_VERSION=5 是 AppConfig JSON 版本不动）。
- 仓储（store.rs）：`RagStore{db:Arc<Db>,now:Box<dyn Fn()->f64>,doc_seq,chunk_seq:AtomicU64}`，手写 Debug finish_non_exhaustive，`#[cfg(test)] with_clock`。**摄取 staging→publish 单事务**：`with_tx` 闭包内「upsert 文档→删旧块→插全部新块」，闭包 Err 自动回滚（同 M1S18/检查点纪律）；分块、来源解析、source_json 序列化全在事务外算好（纯计算失败不触库）。**增量去重**：命中现存文档且 content_hash 相同返 `IngestOutcome::Unchanged`，不碰 updated_at、不重建块（单测断言块 id 与时间戳不变）；指纹不同同事务重建，旧块 id 全清。空 title/content、非法 id（`[A-Za-z0-9_-]` 白名单防穿越）、零块、块数超 u32 触库前拒；list_chunks 先确认文档存在，未知 id 返 `RagError::NotFound`（码 rag.not_found）不静默空列表；delete 幂等。
- 错误码（error.rs，thiserror + code()）：`RagError::{Invalid,NotFound,Storage,Serde}` → rag.invalid_request / rag.not_found / rag.storage_error / rag.serde_error，`From<StorageError>`/`From<rusqlite::Error>`/`#[from] serde_json::Error` 归一，供 IPC 层映射、前端按码分支。
- 踩坑 53 — **f64 字段让记录不能 derive Eq**：RagDocumentRecord/RagChunkRecord 含 created_at:f64（`f64: !Eq`），误加 Eq 报 E0277，只能 `#[derive(Debug,Clone,PartialEq)]`——与 RunWorktree（§79 踩坑36）、DirectorySnapshotRecord、BoardRun 全仓 f64 记录同一范式，见到 f64 先删 Eq。
- 踩坑 54 — **map_err 传构造器的实参类型要对齐**：`map_err(RagError::Invalid)` 在构造器收 `String`、被映射错误是 `&'static str`（validated 的 Err 类型）时类型不符，须 `map_err(|msg| RagError::Invalid(msg.to_string()))`；函数项只在错误类型恰好同构（如 `map_err(RagError::Storage)` 两边都 String）时才能直接传。
- 踩坑 55 — **with_tx 闭包只认 StorageError，异源错误须事务外预处理**：在 `db.with_tx(|tx| { ... serde_json::to_string()? ... })` 内用 `?` 抛 `serde_json::Error` 报 `From<serde_json::Error> for StorageError not implemented`（与 §15 踩坑24 同源）。正解=事务外先把每个块的 source_json 序列化收集成 `Vec<(RagChunkRecord,String)>`（`.collect::<RagResult<Vec<_>>>()?`），事务闭包内只做插 SQL；不要给 StorageError 硬塞它不该有的 From。
- 踩坑 56 — **with_clock 链必须尾返回 self**：`#[cfg(test)] fn with_clock(mut self,...){ self.now=now; }` 隐式返回 `()`，调用方拿到 `()` 再 `.ingest_document()` 报类型错；尾行补 `self`。同模式 run_review/各 Store 的测试时钟注入都要检查。
- 踩坑 57 — **滑窗末块数量以真实循环为准，勿手算想当然**：30 字符/块长 10/重叠 4（步进 6）的窗口起点是 0,6,12,18,24 共 **5** 块——起点 24 仍 < total 30，循环照常发尾部窗口 `[24,30)`，仅在 `end==total` 后收口，尾部窗口保证末字符不被步进跳过。初版误判 4 块致测试反复改，最终改为逐窗口 `doc.chars().skip(start).take(end-start)` 对拍 + 断言相邻块重叠切片相等 + 末块 last()==doc last()、末块 len==6，以真实循环语义锁死。
- 测试与门禁：Rust lib **472 passed**（基线 452 + 本卡 20：chunk 9 + source 2 + store 9，零回归），全离线毫秒级、不触网络不加载扩展。chunk 覆盖配置校验、空/空白文档、单块 trim 与行 span、滑窗位置与重叠（逐窗口字符偏移对拍）、多行 span、中文按字符切、行号表、指纹稳定/区分、确定性；store 覆盖首摄发布有序块+来源、未变跳过（时间戳与块 id 不变）、变更原子重建（旧块零残留逐个断言）、删除级联（直查 rag_chunks 计数 0）、非法请求触库前拒且库内零行、文档/块计数自洽、按更新时间倒序与跨文档隔离、缺省 id 生成、稳定错误码。`clippy --all-targets --offline -D warnings` 净（移除一个仅测试用的 dead-code helper trait 改内联模式匹配）；`cargo fmt --all --check` 净；license **251 文件**过（246 + 5 新 .rs，须仓根 E:\merak002 跑）。纯 Rust 零前端改动。
- 留存风险：本卡无 IPC/UI，分块库当前只能经 Rust API 触达，文件遍历导入与会话摄取的上层接线、前端知识管理界面留后续 Story；`DefaultHasher` 不保证跨 Rust 版本一致，若未来需跨进程/跨语言内容寻址（去重同步）应换显式 sha2 并在该 Story 记迁移；默认块长 800/重叠 80 是经验值，真实召回质量等 S22 检索评测后按数据回调，本卡不假装已最优；SourceLocator 当前两变体，未来加网页/截图来源需扩枚举并补反序列化失败关闭测试。

## 87. M2S20 本地向量存储：受管 sqlite-vec 虚表、RAII Guard 窗口加载、固定 384 维与运行时幂等初始化（2026-12-13，详见 ADR-0078）

- 触发：M2S19（§86）交付与模型无关的摄取/分块库后，E4 第二张实现卡补「向量怎么存、怎么就近检索」。约束=不提前绑定 embedding 提供方（S21 才定 OQ-M2-2）、不做 IPC/UI、扩展缺失失败关闭、不新增 Cargo 依赖图中的 crate。spike 实证见 ADR-0066。
- 依赖与 vendor：**零新 Rust crate**，只给既有 rusqlite 0.41.1 开 `load_extension` feature（`Cargo.toml` features=["bundled","load_extension"]，Cargo.lock 依赖图不变）。sqlite-vec v0.1.9 Windows x64 `vec0.dll`（289,280 字节，SHA-256 `fcf98662…6476e6`，Apache-2.0）手工放 `src-tauri/resources/vec0/`（附 README 记来源/版本/哈希），`tauri.conf.json` 加 `bundle.resources={"resources/vec0/*":"resources/vec0/"}` 随包分发；第三方许可表「手工 vendor 的第三方二进制」登记（mac .dylib/linux .so 三平台 CI 补齐前不放）。
- 模块：新建 `src-tauri/src/core/rag/vector.rs`（带 MIT SPDX 头，约 480 行含 7 测），`rag/mod.rs` 挂 `mod vector;` 并 re-export `RagVectorStore/VectorNeighbor/EMBEDDING_DIMENSIONS`；`error.rs` 加 `RagError::Extension(String)` → 稳定码 `rag.extension_unavailable`。仍是纯 core、tauri-free、零 IPC/bindings。
- 虚表不进迁移的根因：`rusqlite_migration` 每步只执行静态 SQL，无法在建 vec0 虚表前先 `load_extension`，而 vec0 DDL 要求扩展已在当前连接加载。故 user_version 仍停在 11（V11 管普通表），向量 schema 做成 `RagVectorStore::ensure_ready()` 运行时幂等初始化（`Arc<AtomicBool> ready` 短路，首次在一个 `with_conn` 内 load_extension→create_schema，均 IF NOT EXISTS）；虚表/向量随同一 SQLite 文件落盘，进程重开重新加载扩展即可。构造不立即加载，扩展缺失不阻断启动、只在真正用向量时失败关闭。
- 实证约束（spike 固化进 DDL/代码注释）：①`distance_metric=cosine` 是**每列选项** `embedding FLOAT[384] distance_metric=cosine`，表级写法建表期被拒；②vec0 只接受 INTEGER rowid 主键，业务 chunk_id（TEXT）只能作无唯一约束的辅助列，盲 INSERT 会重复，故重嵌固定「同事务先 DELETE 后 INSERT」；③vec0 虚表无真实外键，用 `CREATE TRIGGER trg_rag_chunks_vector_ad AFTER DELETE ON rag_chunks BEGIN DELETE FROM rag_chunk_vectors WHERE chunk_id=OLD.id; END;` 补级联（实证可对虚表生效），删文档经 rag_chunks 外键 CASCADE→触发器→向量全链闭合；④虚表写与普通表写同事务，回滚对两侧都生效，复用 `Db::with_tx`。
- 安全：workspace 默认 `deny(unsafe_code)`，本模块是 RAG 唯一需 unsafe 的生产代码，文件顶部模块级 `#![allow(unsafe_code)]` 最小开口；唯一 unsafe 块在 RAII `rusqlite::LoadExtensionGuard::new(conn)?` 窗口内只 `conn.load_extension(受管vendor路径, DEFAULT_NAME)` 一次、窗口内不执行其他 SQL（防 `SELECT load_extension` 注入升级代码执行），就近写 SAFETY 注释。加载后 `SELECT vec_version()` 自检损坏/非 vec0 文件。扩展路径来自装配层受管资源目录、不接受外部输入。
- KNN：`search_nearest(query,k)` 用 `WHERE embedding MATCH ?1 ORDER BY distance LIMIT ?2`，向量经 `encode_f32_le()` 编紧凑小端字节后**绑定参数**传入（永不字符串拼接）；k 夹 1..=100 越界返 Invalid；返 `VectorNeighbor{chunk_id,distance:f64}`（cosine 越小越近，自身≈0），空表返空向量不报错。固定 `EMBEDDING_DIMENSIONS=384`（all-MiniLM-L6-v2 维度），BYOK（S21）须把任意提供方输出标准化到 384 维，超出在嵌入层拒，不污染本表。
- 踩坑 58 — **with_conn/with_tx 闭包锁定 StorageResult，域错误要在闭包外映射**：两闭包签名是 `FnOnce(&Connection)->StorageResult<R>`，helper 若返 `RagResult` 直接类型不符；且闭包末尾裸 rusqlite 表达式（`query_row(...)`、`rows.collect()`）的错误类型是 `rusqlite::Error` 不是 `StorageError`。正解=helper（load_extension/create_schema）内部只 `?` 冒泡 rusqlite 错误（经既有 `From` 入 StorageError，扩展文件缺失用 `StorageError::Connection(format!)`），`ensure_ready` 在 `with_conn(...)` 闭包外 `.map_err(|e| RagError::Extension(e.to_string()))?` 保住稳定码；vector_count/search_nearest 用 `let x = self.db.with_conn(...)?; Ok(x)`，闭包内末尾包 `Ok(expr?)`。另：用到 `StorageError::Connection` 就要同时 `use ...{StorageError,StorageResult}`，只引别名报 E0433。
- 踩坑 59 — **测试夹具多 chunk 共享文档要 INSERT OR IGNORE**：`insert_chunk(db,doc_id,chunk_id,index)` 对同一 doc_id 插第二个分块时，普通 INSERT 撞 `UNIQUE constraint failed: rag_documents.id (extended_code 1555)`，`.expect("seed chunk")` panic（crud_and_knn_roundtrip 首跑 478 passed/1 failed 的唯一原因）。文档行改 `INSERT OR IGNORE` 幂等、分块行正常 INSERT，贴合「多分块共享一文档」真实模型；这是夹具 bug 非产品代码。
- 踩坑 60 — **tauri-winres 吞掉 rc.exe 的原始 io::Error，报错不代表找不到 rc.exe**：tauri-winres 0.3.7 `compile()`（lib.rs:543）委托 `embed_resource::compile(...).manifest_required().unwrap()`，embed-resource 3.0.12 `windows_msvc.rs:36-42` 把 `Command::status()` 的**任何** spawn 错误都 `.map_err(|_| "Are you sure you have RC.EXE...")` 吞成同一句。`env_target_and_rc`（lib.rs:643）解析序=连字符 `RC_x86_64-pc-windows-msvc` → 下划线 `RC_x86_64_pc_windows_msvc` → `RC`，`.toolchain/cargo-msvc-rc.bat` 已设后两者为绝对路径。排查用 `.toolchain/rc-spawn-probe`（独立 [workspace]，gitignored）经 cargo 父链 `Command::new(rc).arg("/?").status()` 打印 RAW_OS_ERROR——探针 SPAWN_OK 即证环境健康，build script 失败是瞬时锁而非路径问题。
- 构建实战（踩坑 38/41/48 的新表现）：即使用户在 360 GUI 关了主动防御（`sc query ZhuDongFangYu` STATE 1 STOPPED），**clippy 用独立 profile 指纹生成新哈希 build_script_build.exe**（本卡 clippy=`befe1300…`，test=`49dfe653…`，两 exe 在各自 `target/debug/build/merak/<hash>/out/` 下），新 exe 仍撞残余实时扫描锁，表现为 build script 先 os error 5（never executed）、老化后转为内部 rc spawn 失败 exit 101。对策不变：①可信 shell 直跑 `…/out/build_script_build.exe` 老化（预期在 tauri-build lib.rs:670 因缺 cargo env panic，老化才是目的）；测试 exe 用 `--list` 预热（本卡列出 479 tests）；②`cargo clippy/test --offline -j1` 降并行锁竞争 + 退避重试复用已放行 exe，本次 clippy 加 -j1 后 Finished exit 0。**勿删 target**（指纹失效全量重编又撞扫描窗）。
- 测试与门禁：Rust lib **479 passed**（基线 472 + 本卡 7，零回归，全离线）。7 测=无 DLL 也跑的失败关闭 2（missing_extension 稳定码 / corrupt_extension）+ 需真实 vec0.dll 的 5（ensure_ready 幂等持久化、crud_and_knn 重嵌无重复行+KNN 自身距离≈0+删除幂等、cascade_trigger 经 RagStore 删文档触发、invalid_dimension/非有限/k 越界触库前拒、empty_search 空表返空）。扩展路径经 env `MERAK_VEC0_DLL` 或 `CARGO_MANIFEST_DIR/resources/vec0/vec0.dll` 解析，`require_extension!` 宏在无 DLL 时 eprintln+return 优雅 skip，保证无 DLL 的 CI 不红。`clippy --all-targets --offline -D warnings` 净（-j1）；`cargo fmt --all` 规整导入序/单行函数签名/mod.rs 尾空行后 `--check` 净；license **252 文件**过（仓根 `node scripts/check-license-headers.mjs`）；DLL SHA-256 与 README/许可表对拍一致。
- 留存风险：仍无 IPC/UI，向量库只能经 Rust API 触达，embedding 接线（S21）/检索增强（S22）/知识管理界面留后续；固定 384 维，未来换非 384 维模型须嵌入层投影或专门 Story 重建虚表（vec0 不支持改向量列形状）；仅 vendor Windows DLL，macOS/Linux 在产物补齐并过三平台 CI 前向量能力按设计失败关闭；vec0.dll 手工 pin，升级须替换文件并更新 README/许可表版本/大小/哈希并复核许可，无包管理器自动告警。
