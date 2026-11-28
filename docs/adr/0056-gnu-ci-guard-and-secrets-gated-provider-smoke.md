# ADR-0056：windows-gnu CI 编译门禁与 secrets 门控的真实 provider 冒烟

- 状态：Accepted
- 日期：2026-11-28
- 关联：M1S3（跨 target 与真实 provider E2E）、ADR-0004（默认 MSVC，gnu 受限预案）、ADR-0026（CI 流水线）、ADR-0025（测试底座）、`src-tauri/tests/provider_live_smoke.rs`

## 背景

M1S3 验收包含两件性质不同的事：

1. gnu target 的 `cargo check` 进入 CI 矩阵（ADR-0004 把 gnu 标为"启用时必须先补一条 gnu 测试流水线"的受限预案）；
2. 带真实 provider key 的端到端冒烟，且密钥不落日志。

本机只有 `stable-x86_64-pc-windows-msvc` 一个工具链、仅装 MSVC target，没有 MinGW-w64/windres，无法在本地真跑 gnu 编译；真实 provider key 是用户持有的机密，不应进入 agent 面或仓库。两者都天然属于 CI/外部资源范畴，本地强行半装 MinGW 或臆造 key 都会产生不可信的"绿色"。

## 决策

1. **gnu 用独立 job 表达，而非 OS 矩阵项。** gnu 是 target 维度而非 OS 维度：新增 `gnu-check` job 跑在 `windows-latest`，`rustup target add x86_64-pc-windows-gnu` 后把镜像预装的 MSYS2 `mingw64\bin`（gcc/windres）加入 PATH，执行 `cargo check --target x86_64-pc-windows-gnu --all-targets`。`--all-targets` 让 `build.rs` 的 `embed_resource::compile_for_everything()` 对 lib/bin/test/example 全量经 windres 注入同一份 Common-Controls v6 manifest，在 gnu ABI 下回归 ADR-0004 记录的 `0xC0000139 ENTRYPOINT_NOT_FOUND`。
2. **本地不安装 gnu，`rust-toolchain.toml` 继续不写 targets。** 默认且唯一本地/发布 target 仍是 MSVC；不写死 targets 以保护 macOS/Linux 贡献者，gnu 仅在 CI 按需安装，避免把 MinGW 环境负担强加给每个开发者。
3. **真实 provider 冒烟独立为 `provider-smoke` job，仅 `workflow_dispatch` 手动触发。** push/PR 不触发（省 runner，且无密钥时运行无意义）。复用 `provider_live_smoke.rs` 既有的 env 门控 skip 机制：`MERAK_PROVIDER_BASE_URL`/`MERAK_PROVIDER_API_KEY` 任一缺失即打印 skip 并正常返回，job 不会因缺密钥而失败。
4. **密钥只经 GitHub Secrets 注入，全程不落盘不进日志。** 三个 `MERAK_PROVIDER_*` 变量在 step 级 `env` 从 `${{ secrets.* }}` 取值；测试断言只比较响应结构，不打印鉴权头或环境值（既有测试已遵守）。加一个解释性 step 在缺密钥时明确提示去 Settings → Secrets 配置后重跑。
5. **诚实的部分闭环：本卡本地可做部分全部完成（CI YAML + 本 ADR），真实冒烟的"运行"作为移交项。** 用户在仓库 Secrets 配好 provider 凭据后手动 dispatch 即得到真实 TLS+Bearer+SSE 端到端证据；在此之前 `provider-smoke` 只会 skip。卡保持 todo，不虚假标 done。

## 后果

- `gnu-check` 与 `build` 并列在 push/PR 上运行，是常驻编译门禁，会增加 CI 时长；但它是 target 泄漏（平台特定 API/ABI 问题）的唯一自动防线，值得该成本。
- gnu job 首次在真实 runner 运行时，若 MSYS2 路径或 windres 行为与预期有差异，可能需要一次 YAML 微调——本地无 gnu 工具链无法预跑，这是显式接受的验证边界，不通过臆测掩盖。
- `provider-smoke` 在配置 secret 前永远走 skip 分支，不产生真实覆盖；这是设计内的"安全静默"，不是失效。配 secret 的操作步骤写入 setup 文档，由用户执行，agent 不接触私钥。
- 不引入新的第三方 action、不改 `build.rs` manifest 方案、不改任何 Rust 源码；本卡纯 CI/文档变更，零生产代码影响。
