# 0030. 审批 IPC 事件链：oneshot 注册表把人工裁决接进生产 MCP 门面

- 状态：Accepted
- 日期：2026-11-24
- 关联：[ADR-0029 真实审批拦截器](./0029-approval-gate-hard-block.md)、[ADR-0021 权限策略引擎硬规则骨架](./0021-policy-engine-hard-gate-skeleton.md)、[ADR-0007 事件总线桥接](./0007-event-bus-bridge.md)、[ADR-0018 审计查询导出](./0018-audit-query-export.md)、M1 拆解 M1S16（审批 IPC 事件链）/ M1S11（审批弹窗 UI）/ M1S15（档位规则持久化）、商业 brief F3
- 载体：`src-tauri/src/mcp/approval_registry.rs`（跨进程 oneshot 注册表 + IPC prompter）、`src-tauri/src/mcp/hub.rs`（生产门面接 gate）、`src-tauri/src/ipc/commands.rs`（list/submit 两命令）、`src-tauri/src/lib.rs`（装配）、`src/features/mcp/useApprovals.ts` + `mcpErrors.ts`（前端 hook 与错误本地化）

## 背景

M1S14 把策略引擎接进了**应用服务层** `mcp::runtime::McpRuntime`，但真实 IPC 工具调用走的是另一条并行结构 `mcp::hub::McpHub`（生产 managed state），两者互不调用；当时的 `ApprovalPrompter` 只有测试替身（`DenyAllPrompter`/`ScriptedPrompter`），没有任何通道能拿到真实人工裁决。M0 的 `DomainEvent::ApprovalRequest` 也只是占位频道，从不被生产路径发布。

M1S16 要把这条链接通：后端硬暂停动作阻塞时发出 `approval:request`，前端（M1S11 弹窗）展示并通过 IPC 命令回传 Allow/Deny，后端被唤醒后继续或中止；同时保留 M1S14 已闭环的审计动作链。本 Story 边界：做 IPC 命令、事件、生产门面接线与数据 hook，**不含弹窗视觉**（M1S11）、**不含档位持久化/变更订阅**（M1S15）。

## 决策

### 1. 用 `ApprovalRegistry`（request_id → oneshot）做跨异步任务的裁决交接

新增纯 Rust 注册表：内部 `tokio::sync::Mutex<HashMap<String, PendingEntry>>` 守护一张 `request_id -> (元数据, oneshot::Sender<PolicyDecision>)` 表，配一个原子计数器发放全局唯一 id（`approval-{seq}`）。prompter（生产侧）`register` 拿到 `(id, oneshot::Receiver)` 后阻塞 `await` 接收端；IPC 命令（另一异步任务）凭 id `resolve` 经发送端投递裁决。锁只覆盖极短的表操作、不跨 `.await` 持锁。

id 用全局原子序列而非 `server-tool` 拼接：同一工具并发调用时拼接 id 会撞键、覆盖旧 oneshot 导致先到的请求被误 Deny；唯一 id 从根上消除该竞态。注册表对 tauri/specta 无依赖，DTO 转换留在 IPC 层，模块可纯 Rust 单测。

### 2. `IpcApprovalPrompter` 先注册再发事件，保证前端收到事件时裁决命令必命中表

实现 M1S14 固定的 `ApprovalPrompter` seam：`adjudicate` 内**先** `registry.register`（条目已入表）**再** `bus.publish(ApprovalRequest)`，然后 `receiver.await`。这个顺序是正确性约束——若先发事件，前端极快回传裁决时注册表还没有对应条目，`submit_approval_decision` 会得到 `Unknown`。接收端被 drop（条目被替换/注册表丢弃）时收敛为 `Deny`，即失败关闭，绝不静默放行。事件复用既有 `ApprovalRequestEvent` DTO 与 E3S6 的单一桥接缝，不新建事件类型。

### 3. 生产门面 `McpHub` 以可选 gate 注入，None 时退回 M0 恒 Ask 占位（零回归）

`McpHub` 增加 `gate: Option<Arc<dyn ApprovalGate>>` 字段与 `with_approval_gate` builder，`new()` 维持原 4 参签名（既有 4 个 hub 测试零改动）。`call_tool` 里 gate 存在走真实 `decide`（硬暂停会经 IpcApprovalPrompter 阻塞等人工），不存在则 `PolicyDecision::Ask` 复刻 M0 行为。`record_audit` 的决策参数从写死 `Ask` 改为透传真实决策，审批态/结果两条审计都反映实际裁决；`Deny` 分支先落 `deny/denied` 审计再零后端调用上抛 `mcp.runtime.approval_denied`，与 M1S14 运行时拦截点同构。

### 4. 两个 IPC 命令 + 一个 DTO，未知请求给稳定错误码而非崩溃

- `list_pending_approvals() -> Vec<PendingApproval>`：读注册表快照（按 request_id 排序），供前端首载与事件后重拉。
- `submit_approval_decision(request_id, decision: PolicyDecision)`：`resolve` 返回 `Resolved` 则成功，`Unknown`（不存在/已裁决，幂等场景）返回 `AppError{code:"approval.unknown_request"}`，不 panic。
- DTO `PendingApproval{requestId,action,target,sessionId?}` 经 specta 自动进 bindings；命令沿用双标注 + `collect_commands!` 注册，`ApprovalRegistry` 作为 managed state 注入（`lib.rs` 在构造 prompter 后 `handle.manage`，clone 廉价因为内部全是 Arc）。

### 5. 审批档位读配置快照，前端以事件驱动重拉、不轮询

`lib.rs` 装配时从 `ConfigStore::load()` 读一次 `approval_mode` 传给 `PolicyApprovalGate`，读盘失败回落默认 `Strict`；运行期改档位的热订阅留给 M1S15，本 Story 不做半接线。前端 `useApprovals` 对齐 `useMcpServers` 范式：首载异步 effect 拉列表、`approvalRequestEvent` 事件触发 `refresh()` 收敛权威视图（事件只携带 id/action/target，完整元数据以列表命令为准，不维护第二份状态）、裁决动作带 busy/错误收敛。新增 `mcpErrors.ts` 把 `mcp.runtime.approval_denied` 与 `approval.unknown_request` 映射为中文可诊断文案，沿用 providerErrors 的稳定码映射纪律（不解析英文 message）。

## 后果

- **正向**：F3 硬暂停从领域层贯通到真实 IPC——生产工具调用现在真的会等人，Deny 零副作用且全程留审计；M1S11 只需做弹窗 UI 并调两个现成命令即可端到端；注册表/ prompter 有 5 个 tokio 单测覆盖唤醒、未知幂等、并发唯一 id、事件回收与失败关闭。
- **边界**：弹窗视觉不在本 Story（M1S11）；档位是启动快照、运行期改配置不热生效（M1S15）；启发式动作分类器的误判面继承自 ADR-0029；端到端人工点击仍需 Tauri 真机，自动化只到 IPC 替身 + 事件模拟层（vitest）。
- **验证**：`cargo test --no-fail-fast` 全绿（lib 157 passed，含新增 approval_registry 5 测；加集成测试共 165 passed/0 failed），`clippy --all-targets -D warnings` 与 `cargo fmt --check` 净；`pnpm lint:web` exit 0，`pnpm test` 6 文件 27 用例全过（含 useApprovals 5 例）。specta `bindings_export_is_representable` 通过，bindings 自动产出两命令与 `PendingApproval` 类型。
