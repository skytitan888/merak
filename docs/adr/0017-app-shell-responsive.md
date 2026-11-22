# ADR-0017：响应式三栏应用外壳与零依赖可拖拽面板（E2S2）

- 状态：Accepted
- 日期：2026-11-22
- 关联：拆解文档 §3 E2S2；DESIGN.md「Responsive behavior」与 AppShell/ResizablePanels 布局清单；ADR-0015（会话持久化，本 Story 收编其中栏）；M0 Story E2S2

## 背景

E2S2 之前前端是单页 hash 路由：`App.tsx` 在 `ChatView`/`McpSettingsView`/`ProviderSettingsView`
之间切换，对话页在 E4S5 已自行用 `grid 18rem + 1fr` 拼出会话列表两栏，但没有应用级外壳、没有
一级导航、没有响应式断点，也没有可拖拽的面板宽度。卡面验收要求：

1. 左窄图标导航（56px 收起 / 220px 展开，引用 `--nav-width-*` token）+ 中栏会话列表 + 右栏上下文/工具区；
2. `ResizablePanels` 拖拽调宽并持久化到本地配置，min-width 受 token 约束；
3. 三断点：≥1200 三栏、860–1200 非主工作区折叠为可展开抽屉、<860 单栏 + 抽屉式导航；
4. 窗口连续缩放无溢出/重叠，全部走 design token，刷新后宽度恢复。

硬约束延续 ADR-0004：`package.json` 只有 react/react-dom/react-markdown/remark-gfm/@tauri-apps/api，
没有任何 resizable 面板库，且本机前端依赖安装受沙箱与网络约束。DESIGN.md:81 写「860–1200 中栏折叠」，
卡 prompt 写「右栏折叠为抽屉」，两处措辞冲突，需要明确裁决。

## 决策

### 1. 三栏语义：rail ｜ 中栏（会话列表，可折叠/可拖拽）｜ 主工作区（永不折叠）

把三栏固定为：左窄导航 `NavRail`、中栏会话列表 `SessionList`、右栏主工作区（对话）。响应式折叠时
**永远保留主工作区可见**，被收进抽屉的是 rail 与中栏——这与 DESIGN.md:81「中栏折叠」一致，也符合
UX 逻辑（用户正在进行的对话不能被一个断点藏起来）。卡 prompt 的「右栏折叠」按此裁决理解为「非主工作区
折叠」，setup.md §25 显式记录该措辞冲突与取舍，E2S3 正式路由时不再重复争论。

### 2. 零新依赖：pointer events 自研 PanelDivider，不引 resizable 库

`PanelDivider` 用 Pointer Events 自研：`pointerdown` 时 `setPointerCapture` 并在元素上挂
`pointermove`/`pointerup`，move 汇报 `startWidth + dx` 原始值，up 释放捕获并退出拖拽态；命中区
8px（`--space-2`，满足触控）、视觉线 1px。同时实现键盘可达：`role="separator"` +
`aria-orientation="vertical"` + `aria-value*`，方向键步进（步长取 `--sidebar-width-default`）、
Home/End 到 min/max，直接为 E2S6 无障碍基线铺路。组件本身不做钳制，只汇报期望值，钳制与持久化全部
在父组件 `AppShell` 内按 token 完成，职责单一、可独立测试。

### 3. 宽度与折叠态持久化走 localStorage，不接后端 AppConfig

面板宽度与 rail 折叠是纯前端 UI 偏好，不涉及任何领域数据，因此用 `usePersistentState` 写
localStorage（键 `merak.shell.sidebarWidth` / `merak.shell.navCollapsed`），存储不可用（隐私模式/
WebView 禁存储）时 try/catch 静默降级为内存态，功能不报错。**不扩展后端 `AppConfig`、不动 Rust、
不生成新 bindings**，使本 Story 成为纯前端变更，门禁只跑 `pnpm lint:web`。这也避免了为一个 UI 偏好
增加 IPC 往返与 specta 类型面。

### 4. 断点单一数据源 + 三处镜像，宽度钳制运行时读 token

JS 侧 `layout.ts` 导出 `BREAKPOINT_NARROW=860`/`BREAKPOINT_WIDE=1200` 与 `tierFromWidth`，
`useShellTier` 用 `window.innerWidth` 单一数据源 + `requestAnimationFrame` 合帧监听 resize，
初始值用 matchMedia 判档避免首帧错档。CSS 的 `@media` 无法消费自定义属性，故断点字面量在
`tokens.css`（`--breakpoint-*`）、`AppShell.css`（`max-width:1199px/859px`）、`layout.ts`
三处镜像，注释要求改动时三处同步。宽度钳制区间不在 JS 写死：`readShellWidthTokens()` 运行时经
`getComputedStyle` 读 `--panel-min-width`/`--sidebar-width-default`/`--sidebar-width-max`，
token 缺失才回退常量，保证「全 token、不硬编码」验收。

### 5. 抽屉互斥与 Esc 关闭，跨档收束在 resize 事件链而非 effect 同步 setState

中/窄档 rail 抽屉与中栏抽屉同一时刻只允许开一个（开一个必先关另一个），统一 backdrop 点击与 Esc
关闭（`role="dialog"` + `aria-modal`）。跨入 wide 档时自动收束抽屉——该 setState 放在
`useShellTier` 的 tier 变化回调里（resize 事件 → rAF 回调路径），而不是 effect 体同步调用，
以满足 react-hooks 7 的 `set-state-in-effect` 规则。宽度 token 用 `useState` 持有、在 resize
事件回调刷新，渲染期不读 ref（`refs` 规则）。

### 6. AppShell 是布局容器，不接管路由；设置页保持独立全屏

`AppShell` 只接收 `sidebar`/`children`/`activeNav`，不内置路由。`App.tsx` 的 hash 路由本轮不改：
`#/mcp`、`#/providers` 仍是自带「返回对话」链接的独立全屏页（它们有自己的两栏设置布局，强行塞进
外壳会产生嵌套侧栏），正式的一级导航路由与 7 入口接线留给 E2S3。`NavRail` 的 7 个 IA 入口中仅
会话（`#/`）与设置（`#/providers`）可用，其余 5 个 `disabled` + 「Coming soon」Tooltip，
符合 DESIGN「disabled 须给原因」。

## 后果

- 正面：纯前端、零新依赖、零 Rust 改动；三档断点、拖拽、键盘、持久化刷新恢复全部可在 WebView 验证；
  E4S5 的会话列表被外壳收编为中栏，删除了 ChatView 自带的 grid 两栏与 720px 媒体查询，布局职责单一归位。
- 边界/递延：
  - 右栏「上下文/工具区」在 M0 没有实际内容，本 Story 只交付 rail + 中栏 + 主工作区三区结构，右侧不另设占位空栏；
  - 断点字面量三处镜像是手工同步，没有构建期校验，改值需同时改 tokens.css/AppShell.css/layout.ts；
  - 持久化是 localStorage 而非跨设备同步，符合 local-first；
  - 窗口连续缩放的无溢出走查以 `min-width:0`/`min-height:0` flex 约束 + 人工/浏览器验证为准，项目前端无单测目录（E1S5 再补 Vitest）。
- 验证：`pnpm lint:web`（tsc --noEmit + eslint + prettier）exit 0；react-hooks 7 的
  `set-state-in-effect`/`refs`/`immutability` 规则全过；Rust 侧零改动，不触发 cargo 门禁。
