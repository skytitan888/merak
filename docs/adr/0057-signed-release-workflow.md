# ADR-0057：tag 触发的签名发布流水线与 updater 插件集成（密钥外置，fail-closed）

- 状态：Accepted
- 日期：2026-11-28（初版）；2026-11-29 修订（updater 插件集成）；2026-11-30 修订（base conf 直写 + `--no-sign`/双脚本，废弃 merge 方案）
- 关联：M1S5（签名与 release 流水线）、ADR-0026（CI 流水线）、ADR-0004（MSVC 默认工具链）、`.github/workflows/release.yml`、`docs/release.md`

## 背景

M1S5 要求 tag 自动产出可验证来源的签名安装包与 release 资产，但 `TAURI_SIGNING_PRIVATE_KEY` 是维护者持有的机密，不能进入 agent 面、仓库源码或 CI 日志。同时日常 push/PR 的 `ci.yml` 在没有密钥的环境运行，不能因为缺签名 key 而失败。需要把"日常无签名构建"与"发布期签名构建"彻底隔离，并让缺密钥的发布尝试显式失败而非静默降级为未签名包。

初版只交付了 release workflow 骨架（TOML merge 开启 `createUpdaterArtifacts`），假设"Tauri 仅凭该标志+私钥 env 就能产出 `.sig`"。真实 CI 三次运行证伪了该假设：没有 updater 插件与 pubkey 时，bundler 静默不产 `.sig`，且 `if-no-files-found: error` 因仍有 msi/exe 命中而不报错，run 显示 success 却无签名产物。第一次修订补齐插件集成（决策 2/3），但仍依赖 `--config` merge 开启标志；第二次修订（2026-11-30）经 tauri-cli 2.12.5 源码与本地 A/B 实证发现 merge 路径对该字段不可靠（决策 4），改为 base conf 直写 + `--no-sign`/双脚本机制，本地带私钥构建已实证产出 `.sig`。

## 决策

1. **独立 release workflow，与 ci.yml 零耦合。** `.github/workflows/release.yml` 仅在 `v*` tag 推送（外加 workflow_dispatch 试跑）触发；`permissions: contents: write` 只在此文件声明，主 CI 维持 `contents: read`、零发布副作用。

2. **完整集成 tauri-plugin-updater（2.14.1，Tauri 2 稳定线），不再把 updater 当"未来项"。** 三处接线：
   - `Cargo.toml` 加 `tauri-plugin-updater = { version = "2.14.1", default-features = false, features = ["rustls-tls"] }`，走 rustls/ring 路线对齐项目既有 reqwest 配置，剔除 `system-proxy`（不走 schannel）与 `zip`（Windows 用原生 msi/nsis，不需归档解包）。3.0.0-alpha 属 Tauri 3 线，不用。
   - `lib.rs` 在 `tauri::Builder` 链注册 `tauri_plugin_updater::Builder::new().build()`；pubkey 从配置读取，不在代码硬编码。
   - `tauri.conf.json` 加 `plugins.updater.pubkey`（minisign 公钥，非机密可入仓）。updater `Config` 的 `endpoints` 有 serde default（空 Vec），M1 只做构建期签名、不做运行时检查更新，故省略 endpoints。

3. **最小权限：不授 updater capability。** 插件注册的 `check/download/install` 命令前端不调用，`capabilities/default.json` 因此不追加任何 `updater:*` 权限，构建期 `.sig` 签名不依赖 capability，保持权限面最小。运行时自动更新（含 endpoints 与前端调用）留后续里程碑。

4. **`createUpdaterArtifacts` 直写 base `tauri.conf.json`，用 `--no-sign` 区分日常/发布构建（merge 文件方案已废弃）。** 早期方案经 `--config <merge>` 在发布期开启该标志，连续四次实证失败后放弃，根因经 tauri-cli 2.12.5 源码（`interface/rust.rs` 的 `UpdaterSettings` 映射 + `bundle.rs::sign_updaters` 四级 gate）与本地 A/B 构建钉死：①内联 JSON 被 Windows pnpm `.cmd` shim 剥内层双引号（run 46242652633，`TOML parse error: invalid key-value pair`）；②JSON merge 文件被该 CLI 按 TOML 解析报 `could not parse TOML`（run 46246002635）；③TOML merge 能解析能构建，但标志未进入最终 config，`settings.updater()` 为 `None`，`sign_updaters` 第一级 gate 静默 return，run success 却零 `.sig`；④对照实验把 `bundle.createUpdaterArtifacts=true` 直写 base conf 后同机带私钥构建即产出 `msi.sig`/`exe.sig`（各 432B，日志 `Finished 2 updater signatures`）。最终机制：base conf 常驻 `createUpdaterArtifacts=true`；`package.json` 的 `tauri:build`（= `tauri build --no-sign`）供 ci.yml 与本地无密钥构建，`--no-sign` 在 `sign_updaters` 私钥硬报错（缺 `TAURI_SIGNING_PRIVATE_KEY` 即 fail）之前的 gate 干净返回，保证无 key 不炸；新增 `tauri:build:signed`（裸 `tauri build`，不带 `--no-sign`）供 release.yml 带密钥签名。`src-tauri/tauri.release.conf.toml` 已删除。

5. **密钥只走 GitHub Secrets，fail-closed 校验前置。** 两个 `TAURI_SIGNING_PRIVATE_KEY*` 变量在 step 级 env 从 secrets 取值；构建前单独一步校验私钥非空，缺失即 `exit 1`。私钥生成与配置是人工移交项（见 `docs/release.md`），agent 不接触私钥明文。

6. **依赖治理：强制 resolver 钉版本，拒绝整树 minor 漂移。** `cargo add` 默认全图重解析，会把 tauri 2.12.6→2.13.0 及 wry/tao/muda 等 57 包顺带升级（lock 改 935 行）。治理手段：临时在 Cargo.toml 用 `=2.12.6`/`=2.7.5` 硬约束跑 `cargo update`，让 resolver 在 tauri 2.12 闭包内选 tauri-plugin 2.7.4/tauri-utils 2.10.4，再放宽 manifest、对无关 bump 逐条 `cargo update -p X --precise` 钉回。最终 lock 相对 HEAD 仅新增 8 个 updater 子树包（tauri-plugin-updater/minisign-verify/tar/osakit/objc2-osa-kit/filetime/xattr/tauri-plugin）+ 13 个新闭包强制的 patch/minor（tauri 本体保持 2.12.6，零 major 漂移）。

## 后果

- 本地全门禁通过：`cargo check --all-targets`、`clippy --all-targets -D warnings`、`fmt --check` 净，`cargo test --lib` 275 passed/0 failed（与集成前基线一致，updater 零回归）。
- 本机 360 安全软件会即时锁定重新生成的测试 exe（`could not execute process ... os error 5 (never executed)`），属环境问题非断言失败，重试即过；CI Windows runner 无此软件。
- `.sig` 已在本机带私钥构建实证：base conf 直写 `createUpdaterArtifacts=true` + `tauri build`（无 `--no-sign`）产出 `Merak_0.1.0_x64_en-US.msi.sig` 与 `Merak_0.1.0_x64-setup.exe.sig`（各 432B，日志 `Finished 2 updater signatures`）；release workflow 用同一脚本（`pnpm tauri:build:signed`）在 runner 上复现，最终以一次 release run 的 artifact 下载（含 `.sig`）为 CI 侧验收证据。
- 自签 minisign 密钥只保证更新包来源可校验；操作系统级 Authenticode/EV 代码签名（消除 SmartScreen 警告）需向 CA 采购证书，属商业化阶段，M1 显式不覆盖，手册诚实标注。
- 运行时自动更新（endpoints、前端检查/下载/安装交互、updater capability 授权）尚未实现，本卡只闭环"构建期签名产物可验证来源"。
