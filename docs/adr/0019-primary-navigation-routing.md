# ADR-0019：一级导航与 hash 路由（E2S3）

- 状态：Accepted
- 日期：2026-11-22
- 关联：拆解文档 §3 E2S3；DESIGN.md:35 七入口 IA 与 :38 设置五层；ADR-0017（应用外壳，本 Story 把路由职责正式接管并修订其决策 6）；M0 Story E2S3

## 背景

E2S2 交付了三栏 `AppShell` 与含 7 个 IA 入口的 `NavRail`，但路由仍是 E4S4 时期的占位实现：`App.tsx`
用一个 `useHashRoute` + 一串 `if (hash === ...)` 在 `ChatView`/`McpSettingsView`/`ProviderSettingsView`
间切换，且设置页是**独立全屏视图、不包 AppShell**，进入设置后看不到一级导航，只能靠页面内的「返回对话」
链接回退。卡面验收要求：

1. 按 IA 实现 7 个一级入口（会话/智能体/看板/知识库/市场/设备配对/设置）；
2. M0 仅会话与设置可进入，其余入口 disabled + 「Coming soon」tooltip，且不可成为可点死链；
3. 路由状态（当前入口 + 必要参数）持久化，重启应用回到上次位置；
4. 当前入口有清晰 `aria-current` 与视觉高亮，导航可纯键盘操作。

## 决策

### 1. hash 为路由真相源，localStorage 仅做冷启动冗余恢复

继续以 `location.hash` 作为路由真相源而非引入 react-router：它天然支持 WebView 的前进/后退、可收藏、
刷新不丢，且零新依赖（延续 ADR-0017 的零依赖约束）。新增 `router.ts` 集中维护 `HASH_ROUTES` 路由表
（hash → `{nav, settingsSub?, hash}`）与 `useRoute()` hook（订阅 `hashchange`）。

单纯依赖 hash 无法满足「**无 hash 冷启动**也回到上次位置」——应用重开通常落在裸 origin（无 hash）。
因此另把当前一级入口冗余写一份到 localStorage（键 `merak.route.last`，只存 `nav` 不存完整 hash），
挂载时若当前无 hash 且恢复出非会话入口，则用 `history.replaceState`（不污染历史栈）跳到上次位置。
存储不可用/值非法时 try/catch 静默回退会话页，hash 始终是运行期真相源。

### 2. App 成为路由 + 外壳的唯一装配点，AppShell 全局常驻（修订 ADR-0017 决策 6）

ADR-0017 决策 6 让设置页保持独立全屏、不进 AppShell。E2S3 正式接管路由后该决定被修订：所有生产路由
都统一包在 `AppShell` 里，`App.tsx` 成为唯一装配点，一级导航在任何页面都常驻可见，消除「进设置即失去
导航」的断层。设置页自己的「← 返回对话」链接与对应死 CSS（`.mk-mcp__nav`/`.mk-provider__nav`）删除，
返回动作由 NavRail 的会话入口承担。

### 3. 对话区改为 hook 产出 slots，按路由条件挂载，避免设置页触发会话副作用

原 `ChatView` 是一个内部调用 `useSessions`/`useChat`（含首载自动建会话、IPC 订阅）的组件。外壳所有权
上移后，若在 App 顶层无条件调用这些 hook，进入设置页也会触发会话自动创建与事件订阅。故把对话数据编排
重构为 `useChatSlots()` hook（文件改名 `ChatView.tsx` → `useChatSlots.tsx`），返回 `{sidebar, workspace}`
两个片段；App 仅在 `nav === 'chat'` 时挂载 `ChatRoute` 子组件来调用它——hooks 规则要求 hooks 不能条件
调用，用「路由子组件」边界把条件挂载变成组件挂载，干净规避。

### 4. 未交付入口：disabled 不进 Tab 序，但保留可直达 hash + ComingSoon 占位

5 个未交付入口在 `NavRail` 渲染为 `disabled` + `aria-disabled="true"` 的按钮（包 Tooltip 给原因），
disabled 按钮天然不进键盘 Tab 序、不是死链。同时在路由表为它们保留规范 hash（`#/board` 等），直接访问
时渲染复用 `EmptyState` 的 `ComingSoon` 占位视图而非空白/404——为未来接线预留入口，也方便手动核对 IA。
未知 hash 一律经 `routeFromHash` 归一到会话页（nav 归一、原始 hash 保留，见决策 5），不产生死链。

### 5. 未识别 hash（dev style-guide）归一 nav 但保留原始 hash

`#/style-guide` 这类不在 `HASH_ROUTES` 内的 dev 路由，`routeFromHash` 返回 `{...CHAT_ROUTE, hash: 原始}`：
导航归属归一到会话（NavRail 不高亮任何未交付项），但 `hash` 字段保留原值，使 App 里
`route.hash === '#/style-guide'` 的 dev 判断仍能命中。冷启动恢复只在「当前确实无 hash」时才
replaceState，绝不会把一个已存在的未识别 hash 强行改写成会话页。

### 6. 导航 href 单一数据源，激活态与键盘可达性

NavRail 可点击入口的 href 从 `router.ts` 的 `HASH_BY_NAV` 映射取（不再在组件内硬编码 `#/...`），
路由表与导航同源。激活高亮由 App 传入的 `activeNav` 驱动：视觉上 `mk-shell__rail-item--active`，
语义上可点击 `<a>` 带 `aria-current="page"`。可点击入口是原生 `<a href>`，天然可 Tab 聚焦、Enter 激活；
disabled 入口不进 Tab 序。导航项 id 类型 `RouteId` 在 router 定义，`NavItemId` 作为别名再导出，
避免导航与路由各定义一份联合类型。

## 后果

- 正面：零新依赖、零 Rust 改动（纯前端，门禁只跑 `pnpm lint:web`）；7 入口行为、重启恢复、键盘与 aria
  语义全部在类型系统与静态走查内闭合；设置页获得常驻导航，去掉了重复的返回链接与死 CSS。
- 边界/递延：
  - 冷启动恢复只持久化一级入口（`nav`），不恢复设置子页/会话 id 等深层参数——卡面要求的「当前入口 +
    必要参数」在 M0 即入口级；深层路由参数留待对应模块交付时扩展路由表；
  - 持久化是 localStorage，非跨设备同步，符合 local-first；
  - 路由表是手工对象，未做嵌套/参数化路由（M0 入口扁平，无此需要）；
  - 前端无单测目录（Vitest 属 E1S5），路由正确性以 tsc 类型门禁 + 静态走查 + 人工/浏览器验证为准。
- 验证：`pnpm lint:web`（tsc --noEmit + eslint + prettier）exit 0；react-hooks 7 的
  `set-state-in-effect`/`refs`/`immutability` 规则全过；Rust 侧零改动，不触发 cargo 门禁。
