# ADR-0011：MCP client 采用官方 rmcp SDK，放弃手写 JSON-RPC（E5S1 spike）

- 状态：Accepted
- 日期：2026-11-17
- 关联：拆解文档 §3 E5S1（spike 限时 0.5d，备选=手写 JSON-RPC）、§4.2 mcp:status；ADR-0007（事件总线）；M0 Story E5S1

## 背景

E5（MCP client）的第一个 Story 是限时技术验证：评估官方 Rust SDK **rmcp** 对 stdio transport 的
成熟度，决定用 SDK 还是手写 JSON-RPC。验收要求实现 initialize / tools.list / tools.call 三个原语。
约束：Merak 生产侧只做 MCP **client**（连接外部 server，如 filesystem/fetch），不内置 server；
包体积与依赖要克制（brief 的 ≤30MB 预算）；协议实现的正确性不能靠自信，要有真实往返测试。

## 调研证据（crates.io + 源码，2026-11-17）

- rmcp 是 MCP 官方组织 `modelcontextprotocol/rust-sdk` 的 Rust SDK，非社区野库；最新 3.10.0（2026-11-12），
  周级发版节奏，总下载 5085 万、近期下载 2976 万，MSRV 1.88。
- 强制 normal 依赖克制：tokio/futures/serde/serde_json/thiserror/tracing/tokio-util/chrono/indexmap 等，
  **无 HTTP 栈**；hyper/reqwest/oauth2/sse 等全在 optional feature 后。
- stdio client 只需两个 feature：`client`（tokio-stream）+ `transport-child-process`（tokio/process +
  process-wrap，子进程清理与跨平台信号处理）。实测 `cargo add --no-default-features` 仅新增 8 个 crate，
  无 HTTP/hyper 进入生产依赖树。
- 客户端 API 完备且面向真实使用：`ServiceExt::serve` 完成 initialize 握手，Peer 上有
  `list_all_tools` / `call_tool` / `call_tool_once`，`TokioChildProcess::new(tokio::process::Command)`
  直接承接 stdio 子进程；`ClientHandler` 所有回调都有默认实现，空单元结构体即可当 client。

## 决策

### 1. 采用 rmcp，不手写 JSON-RPC

spike 的硬验证（非纸面评估）：在 `src-tauri/tests/mcp_rmcp_spike.rs` 用 `tokio::io::duplex` 建内存双端，
起一个带 `#[tool_router]` 的最小 tool server（echo 无参工具 + add 带 JsonSchema 入参工具）与一个空 client，
真实跑通 initialize 握手 → `list_all_tools`（发现 2 工具、校验 inputSchema 非空且 type=object）→
两次 `call_tool`（无参返回固定串、带参 40+2 返回 "42"）→ `cancel()` 优雅关闭、server 任务正常收尾。
协议正确性由 SDK 保证且有测试钉死，手写 JSON-RPC 要自行处理帧切分、握手、错误码、取消与 MRTR 多轮，
0.5d 内达不到同等可靠度。

### 2. 生产依赖与测试依赖分离

Merak 是 client，不把 server 能力带进生产产物：

- `[dependencies] rmcp`：`default-features=false`，只开 `client` + `transport-child-process`。
- `[dev-dependencies] rmcp`：追加 `server` + `macros` + `transport-async-rw`（dev 与 normal feature
  自动取并集，测试里 client/server 都可见），另加 `schemars`（tool 宏生成 inputSchema 所需）。
- 内存双端测试是仓库内唯一用到 server 侧宏的地方；`src/mcp/mod.rs` 仅保留对 `TokioChildProcess`/`ServiceExt`
  的编译期引用与 `McpSubsystem` 占位，使 normal 依赖不悬空，E5S2/E5S3 直接填充。

### 3. workspace MSRV 从 1.85 上调到 1.88

rmcp 3.10 要求 rustc 1.88。本机 stable 1.100 满足；`rust-toolchain.toml` 用 `channel="stable"` 无需改动，
但 workspace `rust-version` 必须诚实反映真实下限，避免旧工具链贡献者得到误导性编译错误。这是依赖选型的
直接代价，记入 setup 前置条件。

### 4. stdio 为 M0 唯一 transport，HTTP/SSE 不进场

M0 只连本地 stdio MCP server（拆解 §1 范围）。streamable-http / SSE / OAuth 相关 feature 全部不开，
对应依赖（hyper/reqwest/oauth2/sse-stream）不进图；远程 MCP server 是 M2+ 需求，届时按 ADR 复审再加 feature。

## 后果

- 优点：协议细节（JSON-RPC 帧、initialize 协商、工具 schema、取消、MRTR 多轮工具调用）由官方库承担并随
  规范升级；生产依赖增量小（8 crate、无 HTTP）；spike 测试即回归测试，E5S2/E5S3 在已验证的 API 上搭建。
- 代价：引入一个 MSRV 1.88 的外部 SDK 与周级发版节奏（跟进升级需评审，本项目用精确版本 `=3.10.0` 之外的
  caret 约束，升级时跑 spike 回归）；rmcp 仍在 3.x 快速演进，API 未来可能有 breaking change；
  server 宏依赖 schemars，仅 dev 作用域，不影响产物体积。
- 备选放弃理由：手写 JSON-RPC 表面零依赖，实则要重复实现 rmcp 已测试的协议状态机，维护成本与出错概率更高，
  与「限时 spike、失败当周转备选不恋战」的设定相比，SDK 在限时内即给出通过证据，无需启用备选。

## 验证

- `cargo test --test mcp_rmcp_spike`：1 passed（真实 initialize/list_tools/call_tool/取消往返）。
- `cargo test`：40 个既有 lib 单测 + spike 集成测试全绿，无回归。
- `cargo clippy --all-targets -- -D warnings`：无 warning（含修掉 unused-dependency：用 mcp 模块编译期引用替代悬空依赖）。
- 依赖审计：生产 feature 集下 `cargo tree` 确认无 hyper/reqwest/oauth2；新增 crate 限定在 process-wrap/nix/tokio-stream/futures 等。
- 后续 E5S2 接真实 stdio 子进程时，复用 `TokioChildProcess::new(Command::new(server_command))` + `serve` 模式。
