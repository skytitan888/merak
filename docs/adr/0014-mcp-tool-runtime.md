# ADR-0014：MCP 工具调用运行时——可注入后端、审批占位、审计双记录与超时/取消

- 状态：Accepted（2026-11-17，E5S3 落地，`cargo test --lib` 63 全绿，其中 mcp 模块 15、audit 4；clippy `-D warnings` 净）
- 相关：`src-tauri/src/mcp/{runtime,stdio,backend,error,types}.rs`、`src-tauri/src/core/audit/`、ADR-0007（事件总线）、ADR-0011（rmcp）、ADR-0013（MCP 配置与密钥注入）、E5S3/E5S4/E5S5

## 背景

E5S3 要把"LLM tool_call → 审批 → MCP 调用 → 结果回灌上下文"串成可测试的链路，并满足拆解验收：审批钩子在 M0 只写审计 + 触发前端 ask 占位（不真拦截）、调用可超时可取消、每次动作有审计可见。生产后端是 rmcp stdio 子进程，但单测不能依赖外部进程。

调研 rmcp 3.10.0 源码得到两个关键约束：

1. `Peer<RoleClient>` 只有请求方法（`list_all_tools`/`call_tool` 等），**没有关闭方法**；关闭能力在 `RunningService`（`cancel`/`close`）与其 `cancellation_token() -> RunningServiceCancellationToken` 上，该类型在 `rmcp::service` 模块，未在 crate 根 re-export。
2. `ClientConfig` 已实现 `ClientHandler`（`impl ClientHandler for ClientConfig`），生产侧无需自定义 client 类型，`ClientConfig::default().serve(transport)` 即可完成握手。

## 决策

1. **可注入的 `ToolBackend` trait 隔离传输**：运行时 `McpRuntime` 依赖 `Arc<dyn ToolBackend>`（`list_tools`/`call_tool`，async-trait），不直接出现 rmcp 类型。生产实现 `StdioToolBackend`（rmcp + `TokioChildProcess`），测试实现 `MemoryToolBackend`（进程内确定性工具，含可注入失败与慢后端）。这让超时/取消/审批/审计逻辑全部能用普通 `#[tokio::test]` 验证，无外部进程。
2. **审批门 `ApprovalGate` 是独立 trait**：M0 实现 `AskAndAllowGate` 恒返回 `PolicyDecision::Ask` 但放行；运行时把 `DomainEvent::ApprovalRequest` 发上总线（驱动前端 ask UI 占位），并落一条 `decision=ask, result=pending` 的审批审计。真实 `Deny` 拦截留给 E3S7/F3，替换 gate 实现即可，编排不变。
3. **每次工具调用双审计**：审批态（`*-approval`，ask/pending）+ 结果态（`*-result`，ok / tool_error / `error:<code>` / cancelled）。审计经 `core::audit::AuditStore` 落 `audit_events` 表并投影 `DomainEvent::Audit`；成功调用额外发 `DomainEvent::Timeline` 节点（结果预览截 200 字符），供对话流展示"调了哪个工具"。
4. **超时与取消用 `tokio::select! { biased; }` 三路竞争**：取消轮询（25ms 周期观察 `CancelToken` 的 `AtomicBool`）/ `time::sleep(timeout)`（默认 `DEFAULT_TOOL_TIMEOUT_MS=30000`，请求可覆盖）/ 真实 `backend.call_tool`。取消是一等结局：预取消短路、竞争中取消都收敛为 `mcp.runtime.cancelled`，**取消不是错误**（与 ADR-0008 provider 取消语义一致），超时是 `mcp.runtime.timeout` 且照样落审计。
5. **`AuditStore` 持有 `Arc<Db>` 而非借用**：初版 `AuditStore<'a>` 借 `&Db`/`&Arc<EventBus>`，与 `McpRuntime` 内 `Arc<AuditStore<'static>>` 的长生命周期冲突（E0597/E0505）。重构为持有 `Arc<Db>` + `Option<Arc<EventBus>>`，去掉生命周期参数，使审计仓储本身 `'static + Send + Sync`，可进 Tauri managed state 并被多个服务共享；测试不再需要 `Box::leak` 造 `'static` Db。
6. **stdio 连接表存 Peer + 取消句柄二元组**：`HashMap<server_id, ClientSession { peer, cancel: RunningServiceCancellationToken }>`。连接用双检锁（先读判存在，再写内复查，后到者取消自己的重复连接）；`disconnect` 移除后调用 `cancel.cancel()`（消费 self）终止服务，`TokioChildProcess` 的 Drop 负责回收子进程，无僵尸进程。单 server 连接/调用失败只返回该调用的 `McpRuntimeError`，不 panic、不影响其他 server（自动重连留 E5S4）。
7. **审计入参收敛为 `AuditEntry` 结构**：`AuditStore::record` 原 8 个散参触发 clippy `too_many_arguments (8/7)`；引入不含时间戳的 `AuditEntry`（`ts` 仍由仓储时钟填充），运行时侧再包一个私有 `audit_tool_call` helper 供 6 个调用点共用。

## 错误模型

`McpRuntimeError` 稳定错误码（Display 不含密钥，只含 server id/工具名）：
`mcp.runtime.not_connected` / `spawn_failed` / `protocol_error` / `timeout` / `cancelled` / `tool_error` / `no_text_content` / `config_error`（From `McpConfigError`）/ `audit_error`（From `AuditError`）。

## 后果

- 正面：15 个 mcp 单测覆盖 happy path 双审计、未连接发 failed 状态、预取消短路、慢后端确定性超时（500ms 后端 vs 50ms 超时）+ 超时审计、工具语义错误 `is_error` 标志；传输与编排解耦，E5S4 的重连/隔离只改 `StdioToolBackend`，E5S5 的端到端演示可先用 Memory 后端在 CI 跑、再接真实 filesystem/fetch server。
- 代价/边界：stdio 后端本身无单测（依赖真实子进程，验证放 E5S5 端到端）；`select!` 的取消靠 25ms 轮询原子量而非直接取消 future（rmcp 调用不接外部 CancellationToken），最大取消延迟约 25ms，M0 可接受；慢后端超时后其 future 被 select 丢弃但未必立即停止（rmcp 请求在后台收敛），无资源泄漏因为 Peer 仍受连接表管理。
- 依赖变化：`tokio` 从 dev-dependency 提升为正式依赖，feature 收敛为 `macros/rt/sync/time/process`；无新增第三方 crate。
