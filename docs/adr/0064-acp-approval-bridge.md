# ADR-0064：ACP 工具调用审批桥——反向 JSON-RPC 分流、共享审批注册表与 fail-closed 响应映射

- 状态：Accepted
- 日期：2026-12-09
- 关联：M2S4（ACP 工具调用安全审批桥，卡 21595bfa）、ADR-0062（ACP stdio 传输与 session 生命周期，本卡扩展其 codec/session 接缝）、ADR-0063（外部 agent 注册表，提供 `AgentLaunchSpec` 来源）、ADR-0029（MCP 审批硬暂停四动作与 PolicyEngine）、ADR-0030（MCP 审批 IPC 事件链与 oneshot 注册表，本卡直接复用）、`mcp/approval.rs`/`mcp/approval_registry.rs`（复用模板）

## 背景

M2S2 交付的 ACP 传输有一个显式留缝：`codec::classify_line` 把任何带 `id` 的入站消息都当作对 Merak 出站请求的响应，注释标注「权限请求等反向方法，M2 后续 Story 处理」。ACP 中 Merak 是 client，外部 CLI agent 在要执行敏感工具时会反向发一条**带 id 的请求** `session/request_permission`，client 必须回 `RequestPermissionResponse`（`outcome: selected | cancelled`），否则 agent 永久挂起。M2S4 要把这条反向请求接到 M1 已建成的审批体系：硬暂停四动作（付款/删除/提交/发信）在任一档位都必须经人工裁决，拒绝时工具绝不执行，且全程可审计。

约束：①不新增审批枚举、分类器、策略引擎或前端弹窗——M1 的 `PolicyEngine`/`PolicyDecision`/`ApprovalRegistry`/IPC 命令已经过验证；②状态机必须保持平台无关、可离线单测，不能在状态机锁内 await 人工裁决；③无安全装配时 fail-closed，绝不静默放行；④三平台 `cargo check` 一致。本卡不含 M2S5 的 timeline 映射、M2S6 的真机端到端运行时 IPC 驱动。

## 决策

1. **codec 按「有无 method」三分流，而非按在途 id 判断。** JSON-RPC 2.0 的不变量是：请求必带 `method`，响应只带 `result`/`error` 而无 `method`。`WireMessage` 从两变体扩为三变体——`Response { id: String, raw }`（有 id、无 method）、新增 `IncomingRequest { id: Value, id_key: String, method, raw }`（有 id 且有 method，`id` 保留原始 `Value` 以便原样回显）、`Notification { method, raw }`（无 id）。`classify_line` 先看有无 id，有 id 再看有无 method 分流。这样反向权限请求不会被错误地丢进「在途表匹配不上 → unmatched_response」的死路。新增 `build_response(id: &Value, result)`，回包 `jsonrpc`+原样 `id`+`result`，**绝不带 method**（响应与请求靠 id 关联）。

2. **状态机保持 sync/tokio-free：反向请求只入 inbox，人工裁决隔离到平台读任务的锁外。** `AcpSession` 加 `permission_inbox: Vec<PendingPermission>`（`PendingPermission { id: Value, request: AcpPermissionRequest }`）与 `drain_permission_requests()`（`mem::take` 清空）、`send_permission_response()`。`handle_line` 对 `IncomingRequest` 调 `handle_incoming_request`：`session/request_permission` 解析后入队；**未知的反向方法回 JSON-RPC `-32601 method not found`**，防止对端发了 Merak 不认识的请求后永久等待。状态机本身不 await 任何人工通道——平台读任务（`process_win::spawn_reader`）在每次喂帧后于**状态机锁外** drain inbox，逐条调 `PermissionService::handle().await`（这里才允许 await 人工），再短暂上锁回写响应。人工思考多久都不阻塞后续帧解析，也不持有状态机锁。

3. **复用单一 `ApprovalRegistry` + `EventBus` + 两个 specta 命令，ACP 与 MCP 共享同一待决列表与前端弹窗。** 生产实现 `IpcAcpApprovalPrompter` 不另造注册表，而是调 M1 的 `mcp::ApprovalRegistry::register(...)` 拿 oneshot，经同一个 `DomainEvent::ApprovalRequest` 发布，前端同一个弹窗渲染、经已有的 `list_pending_approvals`/`submit_approval_decision` 回裁决。区分通道靠 `target` 的 `acp.` 前缀与 `server_id` 固定为 `"acp"`，不新增 IPC 表面、不新增前端组件。oneshot 关闭时收敛为 `Deny`，与 MCP 的失败关闭默认一致。

4. **分类、策略、决策、审计全部复用 M1 类型，零新枚举。** 工具名到硬暂停动作的归类直接调 `mcp::classify_sensitive_action`（单一关键词表，杜绝两套表漂移），工具名缺失容错为非敏感。策略求值复用 `PolicyEngine`：命中硬动作在 Strict/Balanced 恒 `Ask`（硬规则不可关）；非敏感动作 Balanced 自动 `Allow`、Strict 保守 `Ask`。决策三态复用 `core::audit::PolicyDecision`。审计复用 `AuditEntry` 与 `tool_call.approval`/`tool_call.result` action 族，仅 `target` 用 `acp.<tool>` 前缀区分通道，不新增 `AuditAction` 变体。

5. **三态决策到 ACP outcome 的映射 fail-closed，且 `allow_always` 绝不持久授权。** `permission_response_value`：`Allow` 优先选 `allow_once`、其次 `allow_always` 选项；`Deny`/`Ask` 优先 `reject_once`、其次 `reject_always`。关键安全语义：选中 `allow_always` 仅表示「这一次回包用了该 optionId」，Merak **不**据此写任何持久授权——硬动作下次仍走人工（持久授权是后续 Story 的范围）。对端没给任何 allow 选项却要放行、或没给任何 reject 选项却要拒绝时，回 ACP 合法的 `cancelled` outcome，让 agent 中止本次工具调用，绝不臆造一个放行选项。

6. **`PermissionService` 平台无关、用内存库离线测审计闭环；平台层只做薄接线。** 完整的「策略裁决 → 人工通道 → 审计 → ACP 响应」编排放进平台无关的 `acp::approval::PermissionService { gate, audit: Arc<AuditStore>, next_seq }`，`handle()` 恒落一条 approval 审计（result=pending，承载真实三态），`Deny` 再补一条 result 审计（result=denied）后返回拒绝响应。它不碰 tokio/tauri，单测用 `Db::open_in_memory()`（同 crate `cfg(test)` 可用）驱动。`TokioAcpHost::spawn` 签名加 `permission: Option<Arc<PermissionService>>`：注入则读任务 drain 后走真实服务，`None` 则对每条权限请求回 `denied_response_value()`（cancelled），保证 M2S6 之前无安全装配的任何调用方都不会误放行。非 Windows 桩同步同签名。

## 后果

- M2S4 交付完整的 ACP 反向权限请求闭环：codec 三分流、状态机 inbox、共享人工通道、硬暂停四动作 fail-closed、双记录审计。改动落在 `acp/codec.rs`、`acp/session.rs`、新增 `acp/approval.rs`、`acp/process_win.rs`、`acp/process_stub.rs`、`acp/mod.rs`，全部带 MIT SPDX 头，许可头门禁 212 文件通过。
- 新增 24 个单测（codec 分流/回显 4、approval 纯域分类/映射/通道/gate/PermissionService 16、session 入队/回写/未知方法/坏参数 4），全量 Rust lib 测试 **335 passed**（基线 311，只增不减），`clippy --all-targets -D warnings` 净、`fmt --check` 净。平台 tokio 接线无真实 CLI 不可单测，但其逻辑全部下沉到可离线测的 `PermissionService` 与状态机，平台层仅剩 drain/await/回写的薄编排。
- 审计面：ACP 审批与 MCP 工具调用落在同一 `audit_events` 表、同一 `tool_call.*` action 族，现有审计查询/导出（M1S19）无需改即可按 `target` 的 `acp.` 前缀过滤区分两条通道。
- 风险留存：①本卡无 IPC 运行时驱动与真实 CLI，端到端验证（真实 goose 发权限请求→前端弹窗→回包）归 M2S6 门 M2-A；②`allow_always` 的持久授权语义本卡刻意不实现，硬动作每次都问，授权记忆待后续 Story；③`AcpPermissionRequest` 当前只取工具名做分类，工具参数级敏感性（如命令注入面的参数审查）未建模，沿用 M1 关键词分类的已知局限，与 MCP 侧保持同一水位。
