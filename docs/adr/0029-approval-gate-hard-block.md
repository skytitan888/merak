# 0029. 真实审批拦截器：四动作硬暂停 + Deny 裁决接入 MCP 工具运行时

- 状态：Accepted
- 日期：2026-11-24
- 关联：[ADR-0021 权限策略引擎硬规则骨架](./0021-policy-engine-hard-gate-skeleton.md)、[ADR-0014 MCP 工具运行时](./0014-mcp-tool-runtime.md)、[ADR-0018 审计查询导出](./0018-audit-query-export.md)、M1 拆解 M1S14（真实审批拦截器）/ M1S15（档位规则持久化）/ M1S16（审批 IPC 事件链）、商业 brief F3
- 载体：`src-tauri/src/mcp/approval.rs`（分类器 + 可裁决门 + 人工裁决通道）、`src-tauri/src/mcp/runtime.rs`（Deny 拦截点与测试）、`src-tauri/src/mcp/error.rs`（`Denied` 变体）

## 背景

M0 的 E3S7 落地了纯函数 `core::policy::PolicyEngine`（四动作在 Strict/Balanced 任一档恒产出 `Ask`，但不接执行面），MCP 运行时里的 `AskAndAllowGate` 是个“恒 Ask 但放行”的占位：它只写审计、不阻断，工具照常执行。F3 的硬要求是**付款 / 发信 / 删除 / 提交四类动作在任何档位都不可被自动放行，必须经人工裁决，且拒绝后工具绝不执行、错误可解释**。M1S14 要把策略引擎真正接进 `mcp::runtime::ApprovalGate`，并补齐 M0 刻意缺失的 `Deny` 裁决。

本 Story 边界明确：只做应用服务层（`mcp::runtime`），不含 IPC/弹窗（M1S16）、不含策略持久化与 Balanced 自动放行（M1S15），也不改生产 IPC 门面 `McpHub`（其接线随 M1S16 的事件链一起做）。

## 决策

### 1. 工具名→敏感动作采用启发式关键词分类器，作为 M1 占位而非最终事实

`ToolCallRequest` 没有结构化的“动作/敏感性”字段，只有自由形态的 `tool` 名。新增纯函数 `classify_sensitive_action(tool_name) -> Option<SensitiveAction>`，对小写工具名做子串匹配，按爆炸半径从大到小固定优先级：**付款 > 删除 > 提交 > 发信**。一个工具名同时命中多类时取更高优先级，保证分类确定、可单测。这是占位方案：未来由工具级声明（MCP tool annotations / 服务端清单元数据）取代关键词，分类器届时退化为兜底。非敏感工具返回 `None`。

### 2. 复用 M0 的 `PolicyEngine` 与 `PolicyDecision`，不造同义枚举

`PolicyApprovalGate` 组合 `core::policy::PolicyEngine` + 当前 `ApprovalMode` + 一个 `ApprovalPrompter`，实现既有 `mcp::runtime::ApprovalGate` trait（保留 trait 与 `AskAndAllowGate` 兼容，旧测试不破坏）。决策三态全部复用 `core::audit::PolicyDecision{Allow,Ask,Deny}`，不新建审批枚举。硬暂停动作经引擎得到 `Ask` verdict 后，再交给人工裁决通道得到最终三态之一——引擎负责“该不该问”，prompter 负责“人怎么答”，职责分离。

### 3. 引入 `ApprovalPrompter` 人工裁决通道，默认失败关闭

新 trait `ApprovalPrompter::adjudicate(request, action, verdict) -> PolicyDecision` 是 M1S16 接 IPC 弹窗的唯一接缝。本 Story 提供两个测试/默认实现：`DenyAllPrompter`（恒 Deny，失败关闭的安全默认）与 `ScriptedPrompter`（按脚本队列返回，队列耗尽回退 Deny，逼测试显式声明每个裁决）。非敏感工具不进 prompter，门直接返回保守 `Ask`（M0 语义：带审计放行）；Balanced 档对低风险动作的自动 `Allow` 留给 M1S15，本 Story 不提前实现。

### 4. Deny 在运行时硬阻断：先落 denied 审计，再零后端调用上抛可解释错误

`McpRuntime::invoke_tool` 在审批态审计之后、取消检查与后端调用之前插入拦截点：`decision == Deny` 时先写一条结果审计（`deny/denied`，与既有 `ask/pending` 配对形成完整动作链），然后返回 `McpRuntimeError::Denied{server_id,tool,reason}`，稳定错误码 `mcp.runtime.approval_denied`。`Ask`/`Allow` 路径完全不动，保证 M0“带审计放行”零回归。测试用计数后端断言 **Deny 后后端调用次数为 0**，把“拒绝即无副作用”做成可回归的硬保证。

### 5. 只接应用服务层，生产门面与 IPC 留给后续 Story

`mcp::hub::McpHub`（生产 managed state，IPC 命令入口）本 Story 不注入新门，避免在没有 IPC 弹窗通道时让真实调用提前被 `DenyAllPrompter` 卡死。新门在 `mcp::runtime` 层完整可用并由单测覆盖，待 M1S16 把 `ApprovalRequest` 事件接到前端弹窗、prompter 能拿到真实人工裁决后，再在 `lib.rs` 装配进 Hub。这保持每个 Story 都能独立合入且不产生半接线的生产行为。

## 后果

- **正向**：F3 的“硬暂停 + 可拒绝”在领域/服务层闭环，Deny 零副作用有测试守护；策略引擎从 M0 的纯模型升级为真实拦截器；M1S16 只需实现一个 `ApprovalPrompter` 适配器即可打通 UI，接缝已固定。
- **边界**：分类器是关键词启发式，存在误判/漏判面（已在 ADR 记录为 M1 占位，需工具声明取代）；Balanced 自动放行、策略持久化不在本 Story；生产 IPC 路径仍走旧 Hub 行为，真实端到端审批弹窗要等 M1S16+M1S11；`McpRuntimeError` 新增变体需前端错误映射（M1S16 接线时一并处理本地化）。
- **验证**：`cargo test --no-fail-fast` 全绿（lib 152 passed，含新增 approval 6 + runtime Deny/Allow 2 + error 码 1），`clippy --all-targets -D warnings` 与 `cargo fmt --check` 净。
