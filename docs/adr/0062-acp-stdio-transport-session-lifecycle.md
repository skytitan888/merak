# ADR-0062：ACP stdio 传输与 session 生命周期——schema-only 依赖与平台无关状态机

- 状态：Accepted
- 日期：2026-12-09
- 关联：M2S2（ACP stdio 传输与 session 生命周期，卡 4b31b22d）、ADR-0061（ACP spike GO 判定）、ADR-0024（MCP stdio 传输，进程托管范式同源）、ADR-0029（MCP 本地白名单，外置+校验思路）、ADR-0030（审批 IPC 事件链）

## 背景

ADR-0061 判定 GO，采用 ACP v1 over stdio 编排外部 CLI agent，并首选 goose。M2S2 要把该决策落成可编译、可离线测试的产品代码：复用 M1 已验证的 MCP stdio 成帧（`mcp/stdio.rs`）与进程托管（`mcp/hub.rs`）范式，建 ACP client 的 `initialize` 能力协商、`session/new`/`session/load`/`session/prompt` 生命周期与 `session/update` 通知收集，并用录制的协议样本离线驱动状态机（不依赖真实 CLI）。本卡不做真实 goose 端到端（那是 M2S6 门 M2-A），也不做 goose 下载器（ADR-0061 曾提及，按 M2 拆分归 M2S3，本卡范围不含）。

落地时对 ADR-0061 的依赖方案做了实证修正（见决策 1），其余协议层结论（v1、stdio、安全边界、Windows 无 SIGTERM）保持不变。

## 决策

1. **修正 ADR-0061 决策③：只引 `agent-client-protocol` 5.7.0 的 serde 协议类型，`default-features = false`，不开 `process`/`stdio` feature；传输与连接层用 Merak 自家 tokio 自建。** 实证依据：crates.io 元数据与 docs.rs 特性页显示该 crate `default = []`，而 `process` feature 拉入 `async-io`/`async-process`/`rustix`/`shell-words`/`windows-sys`，`stdio` feature 拉入 `blocking`——这是一套 **async-std 生态**，与 Merak 既定的 tokio 运行时并存会产生两套异步运行时与重复的进程/IO 抽象，违背零冗余纪律。crate 文档明示：无 feature 下 `v1::schema` 全部协议类型可用，嵌入方可自带运行时（`agent_client_protocol::lib.rs` 的 lib 文档）。因此 Merak 只借它的 `#[non_exhaustive]` serde 类型（保证协议字段演进可兼容），JSON-RPC 成帧、子进程 spawn、读写任务全部复用 tokio，与 MCP 侧同构。许可证经 crates.io API 实证为 **Apache-2.0**（lock 报告脚本只解析 Cargo 元数据，对未在 manifest 声明 license 字段的包记 NOASSERTION，属工具行为而非真实许可缺失）。

2. **分层：平台无关纯逻辑状态机 + 平台进程宿主，仿 `computeruse` 的 cfg 门控保证三平台 check 一致。** 模块 `src/acp/`：
   - `codec.rs`：平台无关纯函数。`classify_line` 按信封有无 `id`/`method` 区分响应/通知；`build_request`（params 为 null 时省略 params 键，对齐 ACP 线格式）、`encode_line`（序列化 + 单个 `\n`）、`extract_result`（有 `error` 映射为 `AcpRuntimeError::RpcError`，无 `result` 回落 Null）。信封层刻意用 `serde_json::Value` 宽松解析，使 `#[non_exhaustive]` 的未来通知变体/未知消息容错不断连；仅已知负载（`sessionUpdate`）在状态机做强类型解析。
   - `session.rs`：平台无关状态机 `AcpSession<T: AcpTransport>`。`AcpTransport` 是同步单方法端口（`write_line`），让状态机不依赖任何运行时、可在任意平台单测。状态机维护握手门禁（`Uninitialized`/`Initializing`/`Ready`）、单调请求 id、在途请求表（id→method）、`session_id`、按序收集的 `session/update` 通知与断连标志。
   - `spec.rs`：`AgentLaunchSpec`（agent_id/command/args/cwd/env）纯数据，刻意不与 `McpServerConfig`/仓储耦合——持久化与配置 UI 是后续 Story。
   - `process_win.rs`（`#[cfg(windows)]`）：`TokioAcpHost` 用 `tokio::process::Command` spawn，stdin/stdout piped、stderr `Stdio::null()`（防日志污染协议帧与管道写满阻塞）、`kill_on_drop(true)` 兜底回收；一个 mpsc 写任务消费行写 stdin，一个 `BufReader` 读任务按行读 stdout 并锁共享 `Arc<Mutex<AcpSession>>` 喂入。
   - `process_stub.rs`（`#[cfg(not(windows))]`）：同签名 `TokioAcpHost::spawn` 恒返回 `AcpRuntimeError::NotSupported`，失败关闭不静默成功，保证 macOS/Linux `cargo check` 一致（对齐产品 Windows 首发决策）。

3. **fail-closed 错误模型：稳定的 `域.动作_原因` 错误码，不泄密钥。** `AcpRuntimeError`（thiserror）变体 Spawn/Disconnected/Protocol/RpcError/Timeout/UnmatchedResponse/NotInitialized/NotSupported/Io，各带 `agent_id`（NotSupported 除外）与人类可读 detail，`code()` 产出 `acp.spawn_failed`/`acp.disconnected`/`acp.protocol_error`/`acp.rpc_error`/`acp.timeout`/`acp.unmatched_response`/`acp.not_initialized`/`acp.not_supported`/`acp.io_error`。门禁规则：未完成 `initialize` 握手不得调 session 方法；`initialize` 协商版本非 `ProtocolVersion::V1` 报 Protocol 且不置 Ready；`prompt` 前无 `session_id` 报 Protocol；无匹配在途 id 的响应报 UnmatchedResponse；传输断开（读任务 EOF/致命 IO 调 `mark_disconnected`）后新请求立即 Disconnected，不向死管道写入。断连不做静默自动重连——重连策略属后续 Story。

4. **SDK 类型构造纪律：`#[non_exhaustive]` 一律用 `::new()` builder，禁结构体字面量。** 关键事实（源码实证）：`ProtocolVersion` 在顶层 `agent_client_protocol::schema`（跨版本共享），v1 负载类型在 `v1::schema`；`NewSessionRequest::new(cwd: impl Into<PathBuf>)` 与 `LoadSessionRequest` 不实现 Default（必填 cwd）；`PromptRequest::new(session_id, Vec<ContentBlock>)` 不实现 Default；`ContentBlock` 有 `impl From<&str>`（经 `TextContent`），故 `ContentBlock::from("hi")` 可用；`SessionId(pub Arc<str>)` 透明元组，`.0.as_ref()` 取 &str。SDK 方法名常量多为 `pub(crate)` 不可引用，Merak 在 `session::method` 模块自声明方法名字面串。

5. **离线测试优先，不依赖真实 CLI 或网络。** 状态机测试注入 `InMemoryTransport`（缓存写出行、脚本化注入对端响应行），用录制的 JSON-RPC 样本驱动完整握手→建会话→prompt→通知收集流程，并覆盖重复 initialize、非 V1 协商、prompt 前置缺失、未知通知忽略/未知响应报错、RPC error 映射、断连拒新请求等失败路径。codec 6 测、session 9 测、error 2 测，共 17 个新单测，全量 Rust 测试 301 passed（基线 275+，只增不减）。

## 后果

- M2S2 交付 ACP 传输与 session 生命周期的可测骨架，为 M2S3（goose 下载器/sha256 与具体 CLI 适配）、M2S4（`session/request_permission` 桥接 PolicyEngine）、M2S6（单 CLI 端到端门 M2-A）铺好接缝。
- 依赖增量最小且为纯新增（Cargo.lock 无既有包升级/移除）：`default-features=false` 下直接引入 `agent-client-protocol`/`-schema`/`-derive` 与 `futures-concurrency` 4 包，连同 schema/derive 的传递依赖（`strum`/`strum_macros`/`convert_case`/`pin-project`/`pin-project-internal`/`fixedbitset`/`unicode-xid` 7 包）共 11 包，不引入 async-std/async-process/rustix 等第二套运行时；已重新生成 `docs/third-party-licenses.md`（rust 566 包），7 个新源文件全部带 MIT SPDX 头，许可头门禁 208 文件通过。
- 公开 API 边界：`TokioAcpHost` 当前仅暴露 `spawn`/`is_disconnected`/`shutdown`，不公开携带私有 `ChannelTransport` 泛型的状态机访问器（避免 `private_interfaces`/dead_code）；面向 IPC 的完整驱动 API 在后续 Story 用类型擦除/trait 对象设计，本卡不提前抽象（YAGNI）。
- 风险留存：①状态机为单连接内逻辑，多 agent 并发编排（F11 看板）与连接池是 M2S9+ 的职责；②真实 goose 的字段兼容、取消（`cancel` 通知）、权限回调行为仍待 M2S6 真机验证，离线样本不能替代；③`is_disconnected` 是轮询式健康信号，事件推送式断连通知待 IPC 层接线时补。
- 工程环境注记：本机 360 实时防护会在 cargo 执行新建的 `build_script_build.exe` 瞬间加扫描锁致 `os error 5 (never executed)`，非 DSH 沙箱所致（danger 下同样复现）；对策是不删 target 目录（删除触发重生成再被锁）、单 job + 退避重试复用已扫描 exe。
