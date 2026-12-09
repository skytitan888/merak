# ADR-0061：ACP 外部 CLI agent 接入可行性 spike（GO 判定与首选 CLI）

- 状态：Accepted
- 日期：2026-12-09
- 关联：M2S1（ACP spike 前置门）、OQ-M2-1（首选接入 CLI）、research/merak-m2-breakdown.md（M2 Epic E1）、ADR-0024（MCP stdio 传输，进程托管范式同源）、ADR-0029（MCP 本地白名单）、ADR-0030（审批 IPC 事件链）

## 背景

M2 的最高风险前置项是接入「外部 CLI agent」（F17）：Merak 不自研编码 agent，而是作为 client 编排已有的第三方 CLI（Claude Code、Codex、goose 等），让它们在独立 worktree 里并行跑子任务（F11 多 agent 看板）。候选协议是 Zed 发起、现由 `agentclientprotocol` 组织治理的 Agent Client Protocol（ACP）。本 spike 不写产品代码，只回答三个问题：①ACP 协议机制能否在 Merak 的 Windows + Rust/Tokio + Tauri 栈上落地；②2026 年各 CLI 的真实支持度与分发形态；③GO/NO-GO 与首选 CLI，回答 OQ-M2-1。

调研以官方一手资料为准：ACP 规范仓库 `agentclientprotocol/agent-client-protocol`（由原 `zed-industries/...` 301 迁移，4845 star，2026-12-08 仍活跃）、官方 `registry.json`（CDN 发布，47 个注册 agent）、官方 Rust SDK crate 页与 ACP 官网文档。web_fetch 直连失败，改用清代理后的 `gh api` 与 `Invoke-RestMethod` 取数，来源均可复核。

## 决策

1. **判定 GO：采用 ACP 作为外部 CLI agent 的统一编排协议，基于稳定 v1，不押注 v2 beta。** 证据：v2 schema 最新 CHANGELOG 仍为 `2.0.0-beta.5`（2026-12-07），官方 Rust SDK 把 v2 关在 `unstable_protocol_v2` feature 后；v1 是当前唯一生产稳定的 major 版本，且 ACP 用整数 `protocolVersion` 做 major 协商、非破坏性演进走 capabilities，后续 v2 stable 可平滑升级。Merak 新集成不承担 beta 协议漂移风险。
2. **唯一稳定传输用 stdio：换行分隔的 JSON-RPC 2.0 over stdin/stdout。** 规范明确当前只有 stdio 一种稳定 transport（Streamable HTTP/WebSocket 远程传输仍是 RFD）。client 按需 spawn agent 子进程，UTF-8 帧以 `\n` 分隔且禁内嵌换行，stderr 仅日志不参与协议，不支持 JSON-RPC batch（收数组回 `-32600`），消息必须保序、`session/update` 按收序应用，client 关闭 stdin 结束连接。这与 M1 已落地的 MCP stdio 进程托管（ADR-0024）同构，`tokio::process` 经验与 io-util 可直接复用。
3. **用官方 Rust SDK crate `agent-client-protocol`（client 侧开 `process` feature），不手写协议帧。** crates.io 最新 5.7.0（未 yanked），features 含 `stdio`/`process`/`schemars`，Tokio 驱动并提供 client spawn 子进程的 builder 与 yolo/交互式示例。Merak 已有 `tokio`（含 process/io-util/sync/time/macros）、`serde_json`、`rmcp`，无新运行时硬阻塞；引入时按 M1 依赖纪律核许可（crate 自身许可）、体积与 lock 最小更新，不走 `cargo generate-lockfile` 全图重解析。
4. **首选 CLI = goose（Block 出品，Apache-2.0），次选 codex-acp。** 依据见下方矩阵。goose 是少数提供**原生 `windows-x86_64` 二进制**且 registry 附 `sha256` 的开源 agent：`goose ... pc-windows-msvc.zip`，`cmd=./goose-package/goose.exe`、`args=["acp"]`，无需 Node 运行时，与 Merak 零额外运行时、≤30MB 安装包纪律一致。goose 运行时从 GitHub Releases 下载并校验 sha256，不打进安装包（同 M1 本地工具白名单的外置 + 校验思路，ADR-0029），故不膨胀包体。codex-acp 生态强但仅 npx 分发、依赖 Node，作为次选。
5. **安全桥接：ACP 不提供沙箱，Merak 必须自担隔离与审批，不另建安全通道。** 规范安全章明确：agent 以子进程权限运行、ACP 不沙箱化；权限由 agent 侧执行（client 的 `session/request_permission` 回调给 `reject_once`/`reject_always` 后 agent MUST NOT 执行），但 client 无法阻止恶意 agent；`initialize` 的 `info` 是自报、不可用于安全判定，client 应只信任自己的 launch 配置。落地约束：①`session/request_permission` 统一桥接 M1 已有的 `PolicyEngine`/`ApprovalGate` 与审批 IPC 事件链（ADR-0030），复用 `PolicyDecision` 不造同义枚举；②所有 agent 产出的字符串/URI/path 当不可信，Markdown 禁/净化 HTML、不自动执行、非 http(s) 链接需确认（与 M1 零 HTML diff 渲染纪律一致）；③agent 身份以 Merak launch 配置为准，不信自报 `info`；④进程隔离与文件系统沙箱（Job Object/AppContainer）是 M2S29 的职责，本 spike 不含。
6. **Windows 进程约束按 stdio 模型处理，不引入 pty。** ACP 仅需 stdio 不强制伪终端，规避了 Windows ConPTY 的复杂度；落地（M2S2）要点：stdout/stderr 严格分离防日志污染协议帧、按行读帧、Windows 无 SIGTERM，终止用任务树杀（`taskkill /T` 或 `TerminateProcess` 等价物）而非 Unix 信号。

## 2026 CLI 支持度矩阵（来源：官方 registry.json v/latest，47 agent）

| 候选               | 版本    | 许可        | Windows 分发                                            | 运行时依赖       | 评估                                               |
| ------------------ | ------- | ----------- | ------------------------------------------------------- | ---------------- | -------------------------------------------------- |
| **goose**          | 1.62.0  | Apache-2.0  | 原生 `windows-x86_64` zip（附 sha256，`goose.exe acp`） | 无（自包含 exe） | **首选**：开源、原生 Windows、可校验、无额外运行时 |
| codex-acp          | 2.13.0  | Apache-2.0  | 仅 npx `@agentclientprotocol/codex-acp`                 | Node             | 次选：生态强，但需 Node 运行时                     |
| gemini             | 0.72.1  | Apache-2.0  | 仅 npx `@google/gemini-cli --acp`                       | Node             | 可选：同 npx 约束                                  |
| github-copilot-cli | 1.0.123 | proprietary | 仅 npx `@github/copilot --acp`                          | Node             | 排除为首选：专有许可，与双许可治理不契合           |
| claude-acp         | 0.115.1 | proprietary | 仅 darwin/linux 二进制，**无 windows**；另有 npx        | Node（npx 路径） | 排除：无原生 Windows 且专有                        |
| pi-acp             | 0.0.35  | MIT         | 仅 npx（个人作者 svkozak）                              | Node             | 排除：0.0.x 早期、个人维护、成熟度不足             |

补充：registry 中另含大量原生 Windows（x64/arm64）二进制的开源/商业 agent（opencode、cursor、devin、antigravity、cortex-code、gitlab-duo、junie、kimi、amp 等），证明 ACP 在 Windows 原生进程形态上已有足够生态，协议选型不绑定单一厂商。npx 系（codex/gemini/copilot 等）跨平台但统一要求 Node，是「是否捆绑 Node 运行时」这一后续决策的输入（M2S2/S3）。

## 后果

- 前置门通过，E1 后续 Story 解锁：M2S2（进程生命周期/隔离）、M2S3（stdio JSON-RPC 适配 + 能力协商）可按 v1 + `agent-client-protocol` crate 启动；NO-GO 备选（退回 MCP-only 编排）不启用。
- OQ-M2-1 收口：首选 goose（原生 Windows + Apache-2.0 + sha256），codex-acp 为需要 Node 生态时的次选；OQ-M2-2/3/4（embedding、license、macOS）不在本 spike 范围，保持开放。
- 显式边界（本 spike 不做、留给后续 Story）：真实 spawn goose 并跑通 initialize/session/new 的端到端验证（M2S2/M2S3）、agent 下载器与 sha256 校验（M2S2）、`session/request_permission` 到 PolicyEngine 的具体接线（M2S4）、worktree 隔离（M2S8）、沙箱（M2S29）。本卡交付物仅为可复核的决策与矩阵，零产品代码。
- 风险留存：①ACP v2 仍 beta，v1→v2 迁移成本待 stable 后评估（有 major version 协商兜底）；②goose 等外部 agent 的实际行为合规性（是否尊重 reject、输出净化）需 M2S6 单 CLI 端到端真机验证，不能只凭规范假设；③npx 系 CLI 的 Node 运行时分发与 30MB 预算冲突未解，优先走原生二进制路线规避。
- 来源（均可复核）：ACP 规范 `github.com/agentclientprotocol/agent-client-protocol`（docs/protocol/v2 的 overview/transport/initialization/security/tool-calls、schema/v2/meta.json 与 CHANGELOG）；registry `cdn.agentclientprotocol.com/registry/v1/latest/registry.json`；Rust SDK `crates.io/crates/agent-client-protocol`（5.7.0 features）。
