# ADR-0022：无障碍基线（WCAG 2.2 AA）

- 状态：Accepted
- 日期：2026-11-22
- 关联：`research/merak-m0-breakdown.md` §3 E2S6、`docs/tokens.md` §3、ADR-0009（组件库）、ADR-0017（应用外壳）

## 背景

E2S6 要求建立无障碍基线，验收五项：可见焦点环、tab 序检查、ARIA live region 全局容器、reduced-motion 媒体查询、文本对比度 ≥4.5:1 自查表，目标 WCAG 2.2 AA。

勘察发现前置 Story（E2S1 token、E2S5 基础组件、E2S2/E2S3/E2S4 外壳与路由）已落地大部分能力：`--focus-ring` 双环 token、tokens.css 全局 reduced-motion 归零、ToastViewport 已是 `aria-live` 容器、各组件普遍带 role/aria-label/aria-current。E2S6 的工作因此收敛为「核查补漏 + 自查表落档」，而非从零搭建。

## 决策

1. **焦点环以 token 为唯一真源，加全局兜底。** 每个可交互组件在 `:focus-visible` 上 `outline:none` 后必须补 `box-shadow:var(--focus-ring)`（tokens.md §4 已立纪律）。本轮补齐唯一遗漏（MCP textarea），并在 `app.css` 增加全局 `:focus-visible` outline 兜底，保证未单独处理的原生元素（如裸 `<a>`）也有可见焦点，不依赖逐个组件自觉。

2. **skip-link 作为键盘用户绕过导航的统一入口（WCAG 2.4.1）。** AppShell 顶部放「跳到主内容」链接，默认用 1px + clip-path 视觉隐藏但保留可聚焦性（不用 `display:none`，否则读屏与 Tab 都到不了），聚焦时显现；主内容 `<main>` 挂固定 id 与 `tabIndex={-1}` 使其可编程聚焦。层级取 `--z-tooltip` 确保不被遮挡。

3. **语言声明与可见/可播报文案一致（WCAG 3.1.1）。** `index.html` 的 `lang` 从 `en` 改为 `zh-CN`——当前 M0 界面文案以中文为主体。同时把 E4S4 遗留的英文 UI（对话输入区、消息气泡、消息列表的 label/按钮/空态/错误态）统一中文化；技术专有名词（Provider ID、Base URL、API key、GITHUB_TOKEN 等标识符）保留英文不翻译，dev-only StyleGuide 不纳入。

4. **ARIA live region 分级，不新建重复容器。** 复用既有承载面：全局通知走 ToastViewport（`aria-live=polite`，danger/warning 单条 Toast 升级 `role=alert`）；对话流走 MessageList（`role=log` + polite）；即时错误就地 `role=alert`；加载态用 `aria-busy` + Skeleton `role=status`。避免在应用根再加一个全局 live region 与 Toast 重复播报。

5. **对比度以手工逐对自查表落档，自动化回归留 M1。** tokens.md §3 增补深色语义色（3.1）与浅色主题（3.2）两张逐对表，用 WCAG 相对亮度公式核算，全部承载文本的 token ≥4.5:1；禁用态按 WCAG 对非活动控件豁免。真实渲染的 axe/Pa11y 自动化检查列入 M1 回归，M0 离线环境不引入新依赖。

6. **reduced-motion 维持全局归零策略。** tokens.css 已对 `*` 做 `animation/transition-duration:0 !important` + `scroll-behavior:auto`，组件无需各自处理；SettingsShell 内的局部媒体查询属防御性冗余，保留不删。

## 后果

- 正：五项验收全部有代码或文档落点；新增控件有全局焦点兜底，降低漏环概率；语言声明与实际文案一致，读屏播报正确。
- 边界：对比度为手工/工具估算而非真实渲染自动化测量；skip-link 与英文清理仅覆盖当前 M0 已交付界面，未来新模块需沿用同样纪律；Tab 序依赖自然 DOM 顺序，约定禁止正 `tabIndex`（当前仅 0/-1）。
- 不做：不引入 axe/Pa11y 等测试依赖（离线 + M1 回归）；不做完整 i18n 框架（中英切换属后续本地化 Story）；不改造技术标识符的语言。
