# ADR-0036：组件可靠性补强——焦点陷阱/碰撞翻转/虚拟列表的自研重估（M1S13）

- 状态：Accepted
- 日期：2026-11-25
- 关联：ADR-0009（组件库零 UI 框架依赖路线）；ADR-0022（无障碍基线）；ADR-0031（审批硬暂停弹窗）；M1S13 卡 fd6d719d；F9（100+ 会话性能）
- 前序：ADR-0009 决策 1 把「焦点陷阱、碰撞翻转、虚拟列表」明确推迟到 M1，并约定届时「按组件单点引入 headless 原语（如 Radix Dialog）而非整库进场，若自研成本过高则重估本 ADR」。本 ADR 即该重估的结论。

## 背景

M0 遗留三处组件可靠性缺口，均在代码注释中标注归属 M1：

- `Modal.tsx` 打开仅 `panelRef.current?.focus()`，不做 Tab 循环，也不还原打开前焦点；M1S11 审批弹窗只能在业务层（`ApprovalDialog.tsx`）补一份局部 `useFocusTrap`，无法被其它弹窗复用。
- `Tooltip.tsx` 气泡固定在锚点上方，贴近视口顶部时会被裁切，无碰撞翻转。
- `SessionList.tsx` 全量渲染所有会话行，F9 要求 100+ 会话搜索 <1s，长列表缺少虚拟化承载面。

约束不变：包体积预算 ≤30MB、零新增运行时依赖优先、React 19 strict、全 design token、WCAG 2.2 AA。

## 决策

### 1. 重估 ADR-0009：三项复杂交互均自研落地，不引入 Radix/headless 库

实际实现成本低于引入 headless 原语的接入成本（样式适配层、token 对齐、版本耦合、产物体积），且三件套都能用「纯函数 + 薄 React 组件」清晰拆分：

- 焦点陷阱是约 70 行的捕获阶段 keydown 逻辑，无第三方必要；
- 碰撞翻转的决策可抽成无 DOM 纯函数，组件只负责测量；
- 虚拟列表在「定高行」前提下只需窗口切片 + 总高占位，不需要 react-window 等通用库的动态高度复杂度。

因此不触发 ADR-0009 预设的「按组件单点引入」条件，维持零 UI 框架依赖路线；ADR-0009 决策 1 继续有效，本 ADR 是其 M1 重估的落地记录而非推翻。

### 2. 焦点陷阱上移为通用 hook，Modal 内建，新增关闭焦点还原

新建 `src/components/ui/Modal/useFocusTrap.ts`，导出 `useFocusTrap(active, containerRef)`、`getFocusableElements`、`FOCUSABLE_SELECTOR`：

- 容器由调用方以 ref 提供，取代 `ApprovalDialog` 旧实现的 `document.querySelector('[role=dialog]')`，避免多弹层时选错节点；
- 打开即把焦点移入首个可聚焦元素（容器 `tabIndex=-1` 兜底），捕获阶段拦截 Tab/Shift+Tab 在边界循环；
- 关闭 cleanup 把焦点还给打开前记录的触发元素（`previouslyFocused`），补齐键盘焦点闭环——这是 M0 两版实现都没有的能力；
- `Modal.tsx` 内建调用，`ApprovalDialog.tsx` 删除局部实现，M1S11 既有 10 个测试零回归。

### 3. Tooltip 翻转：纯定位函数 + 测量状态，默认 top 不抖动

新建 `Tooltip/computeTooltipPlacement.ts`（纯函数，无 DOM 依赖可 jsdom 单测）：仅当上方放不下（`spaceAbove < bubbleHeight + gap`）且下方确实更宽裕时才返回 `bottom`，两边都不够时保持 `top`，避免无意义翻转。`Tooltip.tsx` 在 pointerenter/focus 时经 `getBoundingClientRect` 测量并驱动 `data-placement`，CSS 用 `--top/--bottom` 修饰类承载两位置，hover/focus-within 显隐与 reduced-motion 行为不变。

### 4. 定高虚拟列表：窗口计算纯函数化，阈值 + 编辑态双降级

新建 `components/ui/VirtualList/`：`computeVirtualWindow` 纯函数负责 `[startIndex, endIndex)`/offsetY/totalHeight（overscan 预渲染、首尾 clamp），`VirtualList` 泛型组件只渲染窗口内行并用 spacer 撑出完整高度，保留 `role=list/listitem` 语义与原生 onScroll，ResizeObserver 缺失时安全降级。

`SessionList.tsx` 集成采用两道降级闸门：会话数 < 50（`VIRTUALIZE_THRESHOLD`）保持全量渲染，避免小列表复杂化；行内重命名进行中（`editingId !== null`）强制原始路径，防止虚拟窗口卸载正在编辑的输入框。行 JSX 抽成 `renderSessionItem` 供两条路径共用，杜绝两套实现漂移。

### 5. 测试策略：纯函数全覆盖 + 薄组件 jsdom 验证，承认 jsdom 焦点/布局边界

- 两个纯函数（窗口计算 5 例、碰撞翻转 4 例）做完整边界单测；
- `VirtualList.test.tsx` mock `clientHeight` 验证窗口切片、滚动平移、总高占位与空列表；
- `Modal.test.tsx` 验证初始焦点、Tab/Shift+Tab 两个 wrap 分支、关闭焦点还原、`dismissible=false`。jsdom 不实现 Tab 原生焦点遍历（只有显式 `.focus()` 改变 activeElement），因此「中间元素自然跳到下一个」属浏览器原生行为不在 jsdom 断言范围，真实键盘走查留 M1S2 的 WebView E2E。

## 后果

- 优点：零新增依赖，符合包体积预算；焦点陷阱从业务层回收进组件库，所有 Modal 消费方（含未来 M1S12 diff 确认弹窗）自动获得陷阱与焦点还原；长列表具备 F9 性能承载面；纯函数与组件分离使核心逻辑在 jsdom 可完全回归。
- 代价/约束：虚拟列表仅支持定高行（`SESSION_ROW_HEIGHT=72`），未来出现可变高卡片需重估或换通用库；Tooltip 翻转依赖 hover/focus 时测量，程序化触发的气泡不重算（当前无此场景）；jsdom 测试不覆盖真实 Tab 遍历与真实滚动渲染，依赖后续 E2E 补证。
- 后续：M1S22 FTS 搜索结果同样走 SessionList，自动继承虚拟化；M1S2 WebView E2E（Playwright）补真实键盘 Tab 循环与滚动走查；若 M2 出现动态高度/嵌套虚拟化需求，再按 ADR-0009 原约定单点评估 headless 库。

## 验证

- `pnpm lint:web`（tsc --noEmit && eslint && prettier --check）exit 0；过程修复：空数组泛型退化为 `never`（显式 `<Row>` 标注）、`non-nullable-type-assertion-style`（`as HTMLElement` 改 `querySelector<HTMLElement>()!` 组合）、prettier 两文件。
- `pnpm test`：14 个测试文件 66 例全过（基线 10 文件 51 例 + 新增 15 例：computeVirtualWindow 5、VirtualList 3、Modal 3、computeTooltipPlacement 4），ApprovalDialog 既有 10 例零回归。
- 纯前端 Story，无 Rust/bindings 改动，不跑 cargo 门禁。
