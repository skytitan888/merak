# ADR-0026：CI 流水线——单 workflow OS 矩阵与本地可验证边界

- 状态：Accepted
- 日期：2026-11-22
- 关联：E1S4 卡（c29242f7，breakdown 五步验收）、ADR-0004（manifest 注入）、ADR-0025（测试底座，CI 挂载 Vitest 与 TEST_TMPDIR 的前置）、`research/merak-m0-breakdown.md` §2.2

## 背景

E1S4 要求 GitHub Actions：Windows 跑 fmt/clippy/cargo test/tsc/eslint 并出安装包 artifact，macOS/Ubuntu 做编译门禁防平台特定 API 泄漏，pnpm/Rust 缓存、依赖锁定，签名与 release 占位，PR 与 main push 触发且全绿才允许合并。两个现实约束：① 当前仓库**没有 git 远端、没有 `.github/`**，"真实 PR 全矩阵通过 + artifact 可下载"的硬验收在远端就绪前无法完成；② 仓库 `.toolchain/cargo-*.bat` 是绑定本机 MSVC/RC/TMP 路径的 Windows 封装，不能进 CI。本 ADR 记录在该约束下把 workflow 做到"本地可静态验证、推送即可运行"的完整设计，并明确把真实绿勾留作远端待办。

## 决策

1. **单一 workflow + OS 矩阵，用 `full-gate` 布尔门控而非多 job。** 一个 `build` job 的 matrix include 三个 runner（windows-latest 全量、macos-latest/ubuntu-latest 仅编译），每个矩阵项带 `full-gate` 标志；重步骤用 `if: matrix.full-gate`，前端工具链（pnpm/Node/frozen install）也只在全量项安装，cargo check 两平台不背 Node 依赖成本。三 OS 都跑 `cargo check --all-targets` 作为平台泄漏门禁，对齐 hotkey（`#[cfg(windows)]`/`#[cfg(not(windows))]`）与 vault（三 target 后端）已有的 cfg 隔离。

2. **CI 调用原生 cargo/pnpm，不复用 `.toolchain` 封装。** GHA runner 自带稳定 MSVC、Rust（`rust-toolchain.toml` 锚定 stable+rustfmt+clippy）与系统 Node，封装脚本里的 vcvars/RC 绝对路径/TMP junction 都是本机特有问题，进 CI 反而是噪声。Rust 工具链用 `dtolnay/rust-toolchain@stable`，缓存用 `Swatinem/rust-cache@v2`（workspaces 指向 src-tauri）；pnpm 用 `pnpm/action-setup@v6` + `actions/setup-node@v7`（`cache: pnpm`），安装固定 `--frozen-lockfile`。

3. **Linux 显式装系统库，macOS 零额外系统步骤。** Tauri/wry 在 Ubuntu 需要 webkit2gtk-4.1/appindicator/librsvg，Linux keyring 后端 `zbus-secret-service-keyring-store` 需要 libdbus-1；加一个仅 `runner.os == 'Linux'` 的 apt 步骤装齐（含 patchelf）。macOS runner 自带 Cocoa/WebKit 框架，apple-native-keyring-store 无额外系统依赖。

4. **测试在 CI 的 skip 语义被有意保留而非绕过。** `mcp_e2e_servers`（缺 `MERAK_E2E_*`）与 `provider_live_smoke`（缺 `MERAK_PROVIDER_*`）本就设计为环境缺失即优雅 skip、不计失败，CI 不配密钥/社区 server 因此全绿，真实端到端留给本机或后续专用 workflow。`TEST_TMPDIR` 显式设为 `runner.temp`（仓外目录），让 ADR-0025 的 `is_repo` 守卫在 CI 跑完整断言而非 skip——这是该测试唯一需要的 CI 注入项。

5. **打包走直接 `pnpm tauri:build` + upload-artifact，不引带发布语义的 action。** `tauri.conf.json` 的 `beforeBuildCommand` 先跑 `pnpm build`（tsc+vite）再出 msi/nsis（`bundle.targets=all`）；产物用通配 `target/release/bundle/**/*.{msi,exe}` 经 `actions/upload-artifact@v7` 归档（`if-no-files-found: error`、保留 14 天）。刻意不用 tauri-apps/tauri-action 的 release 模式，workflow 保持 `permissions: contents: read`、零发布副作用；签名/release 只在文件末尾留注释占位。

6. **action 主版本联网核对后钉当前主流，触发与并发策略固定。** 引用版本经 GitHub API 核对（checkout v7、setup-node v7、pnpm action v6、upload-artifact v7、rust-cache v2、rust-toolchain stable）；触发 `push:main` + `pull_request` + `workflow_dispatch`，`concurrency` 按 ref 取消旧 run，`fail-fast: false` 让三平台独立报结果。分支保护是仓库设置而非 YAML，写进 setup.md §34 操作清单。

## 后果

- 正：推送远端后无需改 YAML 即可运行；矩阵/门控/缓存/产物路径全部本地静态验证（yaml 解析 + 命令与 package.json/Cargo/tauri.conf 逐项对齐 + action 版本联网核对）；跨平台 cfg 隔离有了持续门禁；测试 skip 语义与 CI 环境自洽，`is_repo` 在 CI 跑完整断言。
- 边界（诚实声明）：**本 Story 在无远端前提下无法满足卡面"真实 PR 全矩阵通过 + artifact 可下载"硬验收，看板卡保持 backlog 不标 done**；workflow 未在真实 runner 执行过，仍可能有 runner 环境细节（如 webkit 包名版本、tauri 打包前置）需首次运行时修；签名/release 是注释占位非功能；MCP/真实 provider E2E 在 CI 仍 skip。
- 不做：不配置代码签名证书与自动 release；不建第二个 workflow（E2E/发布等有真实需求再拆）；不把 `.toolchain` 脚本搬进 CI；不改 `tauri.conf.json` 的 bundle 目标与更新器配置。

## 远端就绪后的收尾清单（E1S4 转 done 的条件）

1. 建 GitHub 仓库并 `git remote add origin`，推送 main 与一个验证分支开 PR。
2. 观察三矩阵全绿；Windows 项确认 `merak-windows-installer` artifact 可下载且包含 msi/exe。
3. 首次运行若有 runner 环境报错，按日志修 workflow 并复跑至全绿。
4. 仓库 Settings → Branches 建保护规则：要求 `ci` 三矩阵全绿、Require branches to be up to date before merging。
5. 全绿后把看板卡 c29242f7 以真实 run 链接为证据 record-external-outcome 标 done。

## 远端闭环记录（2026-11-23 更新，收尾清单 1-3、5 已满足）

- 建仓与认证：私有仓 `https://github.com/skytitan888/merak`，经 `gh auth login` 浏览器 OAuth 授权（token scopes 含 repo/workflow），全程不接触 PAT 明文。首次 push 撞 `curl 55 Send failure / Connection was reset`，本地 git config 调 `http.version=HTTP/1.1`、`http.postBuffer=524288000`、放宽 lowSpeed 后重试成功；所有 gh/git 联网命令须先清空 127.0.0.1:7890 死代理 env，否则 gh 误判 keyring token invalid。
- 首跑（run [45155710968](https://github.com/skytitan888/merak/actions/runs/45155710968)，sha a3e4c8a）：ubuntu/macos 两矩阵 cargo check 全绿；windows 的 cargo check/fmt/clippy/cargo test/web lint/Vitest/Tauri 打包全部通过，**唯一失败步骤是 Upload Windows installer artifacts**。`--log-failed` 定位根因：根 Cargo.toml 是 workspace，cargo/tauri 的 target 落在仓库根 `target/`（runner 实测 `D:\a\merak\merak\target\release\bundle\...`），而 upload glob 误带 `src-tauri/` 前缀致零匹配（if-no-files-found: error）。同跑还暴露一个 release-only 警告：`builder.rs` 的 `specta_typescript::Typescript` import 唯一使用点在 `#[cfg(debug_assertions)]` 块，release 下变 unused。
- 修复（commit d2f941d）：upload path 改 `target/release/bundle/**/*.{msi,exe}`（去前缀）；`Typescript` import 加 `#[cfg(debug_assertions)]` 门控。本地复验 prettier 净、grep 确认无其他错误路径、debug cargo check Finished。
- 复跑（run [45187453552](https://github.com/skytitan888/merak/actions/runs/45187453552)，sha d2f941d，conclusion=success）：三矩阵全绿——ubuntu 3m25s、macos 55s、windows 29m48s（含完整门禁+打包+artifact 上传）。`gh run download` 实测 `merak-windows-installer` 可下载且含两个非空安装包：`msi/Merak_0.1.0_x64_en-US.msi`（7,725,056 字节 ≈7.37 MiB）、`nsis/Merak_0.1.0_x64-setup.exe`（5,459,894 字节 ≈5.21 MiB），与 runner 日志体积吻合。
- 状态修订：原"无远端无法闭环、卡保持 backlog"的边界随上述真实 run 解除；本 ADR 的本地静态验证结论全部被 runner 实测确认，未出现预判外的 webkit 包名/tauri 前置问题。
- 仍未做（非本 Story 代码范围）：分支保护规则是 GitHub 仓库 Settings 的人工策略（收尾清单第 4 项），需在 Settings → Branches 配置要求 ci 三矩阵全绿 + Require branches to be up to date before merging；代码签名/自动 release 仍按决策 5 保持注释占位。
