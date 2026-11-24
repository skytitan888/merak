# 0031. 审批硬暂停弹窗：不可绕过的三选项 UI 与自实现焦点陷阱

- 状态：Accepted
- 日期：2026-11-24
- 关联：[ADR-0030 审批 IPC 事件链](./0030-approval-ipc-event-chain.md)、[ADR-0029 真实审批拦截器](./0029-approval-gate-hard-block.md)、[ADR-0022 无障碍基线](./0022-accessibility-baseline.md)、M1 拆解 M1S11（审批弹窗 UI）/ M1S13（组件可靠性补强）/ M1S15（档位规则持久化）、商业 brief F3
- 载体：`src/features/mcp/ApprovalDialog.tsx` + `approval.css`（硬暂停弹窗与焦点陷阱）、`ApprovalCenter.tsx`（全局挂载与 FIFO）、`approvalLabels.ts`（动作线值→中文/语义色）、`ApprovalDialog.test.tsx` / `ApprovalCenter.test.tsx`（11 个 RTL 用例）、`src/app/App.tsx`（根部挂载）

## 背景

M1S16 把后端硬暂停接通了真实 IPC：敏感工具调用阻塞时发 `approval:request`，前端经 `list_pending_approvals`/`submit_approval_decision` 两命令回传 Allow/Deny，后端 oneshot 唤醒继续或中止。但当时只交付了数据 hook（`useApprovals`），没有任何可见 UI——用户无法感知请求、无处裁决。M1S11 要补这块弹窗，并满足 F3 的硬约束：**付款/发信/删除/提交四动作的人工确认不可被任何便捷操作绕过**。

本 Story 边界：只做弹窗视觉与交互，消费 M1S16 现成命令与事件；不含策略持久化（M1S15，故「始终允许」只能禁用占位）、不含后端逻辑变更（纯前端，无 Rust/bindings 改动）。

## 决策

### 1. 硬暂停语义直接复用 Modal 的 `dismissible=false`，不自建遮罩层

基础组件 `Modal` 已支持 `dismissible`：为 false 时 Esc 不关闭、遮罩 mousedown 不关闭、右上角 × 渲染为 disabled。`ApprovalDialog` 固定传 `dismissible={false}` 与一个 no-op `onClose`，从组件契约层保证用户只能在「允许/拒绝」之间显式裁决，无法用 Esc、点遮罩或关闭钮绕过硬暂停。不另起遮罩/锁焦点实现，避免与既有 z 层级（`--z-modal`）和动画体系分叉。

### 2. 焦点陷阱在本组件内自实现，容器按 `[role="dialog"]` 查询以纳入 footer 按钮

`Modal` 只在打开时把焦点移入面板、无 Tab 循环（注释标注留待 M1S13 上移为通用能力）。本组件加私有 `useFocusTrap`：在 document 捕获阶段拦 Tab/Shift+Tab，把焦点限制在弹窗可聚焦元素集合内首尾循环。关键修正：陷阱容器查询整个 `[role="dialog"]` 而非 body 区的 ref——裁决按钮渲染在 Modal 的 `footer` 插槽里、不属于 body 容器，按 body ref `querySelectorAll` 会漏掉按钮导致陷阱失效。可见性过滤用 `hidden`/`aria-hidden` 判断而非 `offsetParent`：jsdom 不做布局，`offsetParent` 恒为 null，会误删全部元素。M1S13 可把此 hook 上移进通用 Modal。

### 3. 「始终允许」渲染为禁用占位，不给出无法兑现的交互

后端 `PolicyDecision` 只有 allow/ask/deny 三态，「始终允许」需要把规则持久化进策略存储（M1S15 的档位/规则持久化）。当前把该按钮渲染为 `disabled` 并配 `title` 与 `aria-describedby` 说明「M1S15 开放」，而非先做一个点了无效果或只在内存生效的假按钮。可用裁决严格收敛为 allow/deny 两个，与后端能力一致。

### 4. 全局单弹 + FIFO：`ApprovalCenter` 挂在 App 根部，一次只裁决队首

审批是横切关注点，不属于任一路由/feature 子树，故 `ApprovalCenter` 挂在 `App.tsx` 根部、与路由视图并列（style-guide 等 dev 全屏视图提前 return 不挂审批）。它消费 `useApprovals()`，取 `pending[0]` 队首一次只弹一个，提交后由事件驱动的 `refresh()` 收敛权威视图、下一个自动递补，避免多个硬暂停弹窗叠加争焦点。`ApprovalCenter` 只做编排，展示与陷阱全在受控的 `ApprovalDialog`，后者可独立用 props 单测。

### 5. 动作线值映射集中在 `approvalLabels`，颜色不单独承载信息

`approvalLabels.ts` 把后端稳定线值（payment/send_message/delete/commit）映射为中文标签与 Badge tone（付款/删除=danger、发信/提交=warning），未知线值原样返回不丢信息。危险等级同时用颜色 + 文字表达（WCAG 1.4.1，不依赖颜色单一通道）。拒绝后果在弹窗内明文说明（后端记录 `mcp.runtime.approval_denied` 且不执行动作），错误文案经 M1S16 的 `mcpErrors` 稳定码本地化，`role=alert` 暴露给读屏。

## 后果

- **正向**：F3 硬暂停端到端可用——后端阻塞→事件→全局弹窗→显式裁决→oneshot 唤醒/中止，全程无绕过路径；焦点陷阱与 `role=dialog`/`aria-modal` 满足键盘与读屏基线；M1S15 落地时只需启用「始终允许」并接策略存储，弹窗骨架不动。
- **边界**：焦点陷阱是组件级实现、未上移到通用 Modal（M1S13）；「始终允许」禁用待 M1S15；端到端人工点击仍需 Tauri 真机，自动化只到 vitest 的 IPC 替身 + 事件模拟层；未做弹窗队列的批量裁决（M0 一次一个足够）。
- **验证**：`pnpm lint:web`（tsc --noEmit + eslint + prettier）exit 0；`pnpm test` 8 文件 38 用例全过，其中本 Story 新增 11 例（ApprovalDialog 8：null 不渲染/dialog 语义/allow-deny 下推/Esc+遮罩不绕过/始终允许禁用/busy 加载态/role=alert/焦点陷阱循环；ApprovalCenter 3：无待决不渲染/FIFO 递补/deny 下推）。纯前端改动，Rust 门禁与 bindings 不受影响。
