# ADR-0035：主工作区标签容器（timeline/屏幕直播/diff/产物）

- 状态：Accepted
- 日期：2026-11-25
- 关联：F2 过程可视化、DESIGN.md:37、M1S10（卡 40699ecb）、ADR-0024（timeline 数据骨架）、ADR-0033（Rust timeline 定型）、ADR-0034（持久化重放）、E2S6 无障碍基线

## 背景

DESIGN.md:37 规定主工作区以标签切换「timeline / 屏幕直播 / diff / 产物」四种视图。E4S6/M1S8/M1S9 已把 timeline 做成内嵌折叠面板（TimelinePanel），但它直接塞在对话面板里，没有视图切换容器，屏幕直播/diff/产物也无落点。M1S10 要建立统一的标签容器，把 timeline 收编为其中一个标签，并为后三个能力留占位。

约束：遵守 E2S2 三档断点（1200/860）与 design token；遵守 E2S6 无障碍基线（ARIA tab 模式、纯键盘、可见焦点环、reduced-motion）；react-hooks 7 规则；零新依赖、纯前端（不动 Rust/bindings）。

## 决策

1. **WAI-ARIA Tabs 模式而非自造语义。** 容器 `role="tablist"`（带 aria-label），每个标签 `role="tab"` + `aria-selected` + `aria-controls`，内容 `role="tabpanel"` + `aria-labelledby`。采用 roving tabindex：仅活跃标签 `tabindex=0`，其余 -1，整个标签组在 Tab 序中只占一个停点，符合 WCAG 2.1 Tabs 实践。

2. **roving tabindex + 方向键键盘导航。** Left/Right 在标签间循环移动（首尾相接），Home/End 跳首尾；移动焦点的同时切换激活态与面板。无关键（Enter 等）不处理，避免吞掉原生行为。标签 id 用 `useId()` 生成，tab 与 panel 的 aria 关联稳定且不碰撞。

3. **非活跃标签条件卸载（不渲染），而非仅视觉隐藏。** 活跃标签之外的内容不挂载，使 timeline 的 IPC 订阅与历史重放副作用（useTimeline）只在其可见时运行，避免多视图无谓占用；切回时重新挂载。用可计数探测组件在测试中验证挂载/卸载/重挂。

4. **后三个能力做静态占位，不预埋交互。** 屏幕直播/diff/产物各为一个 EmptyState 占位（标题带 Coming soon、描述指明承接 Story：diff→M1S12，屏幕直播/产物→后续 F8/F12），不引入假控件或假数据。标签定义集中在 `TAB_DEFINITIONS` 单一数据源，顺序即产品 IA 顺序，键盘导航与渲染都遍历它。

5. **全 token 与断点镜像，零新依赖。** 样式只用 design token（space/font-size/radius/color/focus-ring/motion），窄档在 860px 断点（@media 无法消费 CSS 变量，沿用 859px 镜像写法）收紧内边距并允许标签横向滚动不溢出；`prefers-reduced-motion` 下过渡归零。组件自带 CSS（feature 目录约定），不进 ui barrel。

## 后果

- 正向：主工作区视图切换的可访问容器就位，timeline 从内嵌折叠升级为一级标签；后续 M1S12 等只需把对应占位替换为真实面板，容器与键盘契约不变。
- 边界：标签激活态是组件内 useState，不跨会话持久化（M0/M1 无此需求，刷新回到默认 timeline）；条件卸载意味着切走 timeline 会中断其在视图层的实时呈现，但数据在 Rust 侧已持久化（M1S9），切回经历史重放+实时订阅恢复，不丢节点。
- 测试：新增 4 个 RTL 用例（默认语义/切换卸载重挂/方向键循环/defaultActive），前端 vitest 47→51 全过；纯前端零 Rust 改动，不触发 bindings 变更。
