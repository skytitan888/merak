# ADR-0057：tag 触发的签名发布流水线（密钥外置，fail-closed）

- 状态：Accepted
- 日期：2026-11-28
- 关联：M1S5（签名与 release 流水线）、ADR-0026（CI 流水线）、ADR-0004（MSVC 默认工具链）、`.github/workflows/release.yml`、`docs/release.md`

## 背景

M1S5 要求 tag 自动产出可验证来源的签名安装包与 release 资产，但 `TAURI_SIGNING_PRIVATE_KEY` 是维护者持有的机密，不能进入 agent 面、仓库源码或 CI 日志。同时日常 push/PR 的 `ci.yml` 在没有密钥的环境运行，不能因为缺签名 key 而失败。需要把"日常无签名构建"与"发布期签名构建"彻底隔离，并让缺密钥的发布尝试显式失败而非静默降级为未签名包。

## 决策

1. **独立 release workflow，与 ci.yml 零耦合。** 新建 `.github/workflows/release.yml`，仅在 `v*` tag 推送（外加 workflow_dispatch 试跑）触发；`permissions: contents: write` 只在此文件声明，主 CI 维持 `contents: read`、零发布副作用。
2. **不改 tauri.conf.json，用 `--config` 指向独立 TOML merge 文件开启签名产物。** 发布构建执行 `pnpm tauri:build -- --config tauri.release.conf.toml`，该文件只含 `[bundle] createUpdaterArtifacts = true`，只在发布构建产出 `.sig` 旁车签名；默认配置保持无签名，ci.yml 的 `tauri:build` 行为完全不变，避免无 key 环境报错。该写法经三层实测确定（本地探针与 CI 同错可复现）：①内联 JSON 经 Windows pnpm `.cmd` shim 被剥内层双引号，tauri 收到 `{bundle:{...}}` 报 `TOML parse error: invalid key-value pair`（run 46242652633）；②`--config` 路径相对 tauri 项目目录（src-tauri）解析而非进程 CWD，带 `src-tauri/` 前缀会被解析成不存在的 `src-tauri/src-tauri/...`，回退成 dotted-key 表达式再报错（run 46246002635）；③tauri-cli 2.12.5 对 merge 文件按 TOML 解析，JSON 文件报 `could not parse TOML configuration`。最终用 src-tauri 内的裸文件名 `.toml`，探针确认能越过全部配置解析进入编译阶段。
3. **密钥只走 GitHub Secrets，fail-closed 校验前置。** 两个 `TAURI_SIGNING_PRIVATE_KEY*` 变量在 step 级 env 从 secrets 取值；构建前单独一步校验私钥非空，缺失即 `exit 1` 终止，绝不发布无法验证来源的安装包。Tauri CLI 自动从同名 env 读取，无需在命令行回显。
4. **私钥生成与配置是人工移交项，agent 不接触。** `docs/release.md` 写明 `pnpm tauri signer generate` 离线生成、写入两条 repository secret 的完整步骤、updater 公钥未来衔接点、发布后验证清单。本卡交付流水线骨架+手册，真实 tag 发布由维护者执行。
5. **发布资产经 softprops/action-gh-release 挂到 tag Release。** 仅在 `startsWith(github.ref,'refs/tags/')` 时创建 Release（workflow_dispatch 试跑只构建不发布）；msi/nsis/exe/`.sig` 同时传 artifact（保留 30 天）与 Release 资产。

## 后果

- 看板卡保持 todo：在维护者按 `docs/release.md` 完成一次真实签名 tag 发布前，没有可引用的签名产物证据，不虚假标 done。
- 自签 minisign 密钥只保证更新包来源可校验；操作系统级 Authenticode/EV 代码签名（消除 SmartScreen 警告）需向 CA 采购证书，属商业化阶段，M1 显式不覆盖，手册中诚实标注。
- 覆盖项当前仅 `bundle.createUpdaterArtifacts` 一个键，放在 `src-tauri/tauri.release.conf.toml`（TOML merge 文件，原 ADR 预留的演进选项因 Windows 两层 shell/CLI 解析坑而提前启用并定型为 TOML）；Tauri 按 merge 语义与默认 `tauri.conf.json` 合并，覆盖项增多时继续在该文件扩展，不双源漂移。
- 本卡纯 CI/文档变更，零 Rust/前端源码改动、零新依赖、不影响本地门禁；YAML 结构经本地 yaml 解析与 prettier 校验，真实 runner 行为留首次发布验证（与 M1S3 gnu job 同类的、显式声明的 CI 边界）。
