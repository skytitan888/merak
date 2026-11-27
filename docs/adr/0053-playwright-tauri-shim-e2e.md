# ADR-0053：Playwright + Tauri shim 的无头 E2E 与 axe 无障碍门禁（M1S2）

- 状态：Accepted
- 日期：2026-11-27
- 关联：M1S2、ADR-0022（无障碍基线与 axe 自动化递延）、ADR-0025（Vitest/RTL 单测底座）、ADR-0036（组件可靠性，真实键盘走查移 E2E）、ADR-0050（标题栏视觉验证移 CI）
- 范围：纯前端测试工具链（Playwright + axe）+ CI，devDependency 仅测试用、零生产依赖、零 IPC/schema/bindings/Rust 变更。

## 背景

M0/M1 前期的测试底座是 Vitest + jsdom（ADR-0025），它能覆盖纯逻辑与组件行为，但 jsdom 不做真实布局、
不实现原生 Tab 焦点遍历、没有跨页面导航与真实滚动，因此把真实键盘走查、拖拽、路由跳转、可访问性扫描
（ADR-0022/ADR-0036/ADR-0050 多次递延）统一推给了 WebView 级 E2E。M1S2 要在不引入 Tauri WebDriver
（需额外编译 Rust 二进制与平台 webdriver，沙箱负担重且偏离既有 mockTauri 替身思路）的前提下，让纯 React SPA
在普通 Chromium 里跑通「建会话 / 发消息 / 设置导航」主流程，并接入 axe 做无障碍回归。

## 决策

1. **用 Playwright + Vite dev server + 页面级 Tauri shim，不引 Tauri WebDriver。**
   `playwright.config.ts` 复用 Vite 的 1420 端口（`strictPort`），`webServer` 起 `pnpm dev`；
   每个 page 通过 `context.addInitScript` 注入自包含的 `e2e/support/tauriShim.ts`，在页面脚本执行前挂上
   `window.__TAURI_INTERNALS__`，复刻 `src/test/mockTauri.ts` 的 invoke 命令分发与 `plugin:event|listen`
   事件契约。shim 是无 Node 闭包的纯序列化脚本，内建 sessions/messages/config 内存态与种子会话，
   使应用走真实的 `ipc`/`useEvent` 代码路径而非另造 mock，行为与生产同构。

2. **未建模命令韧性回退，不硬 reject。**
   shim 对没显式实现的命令返回 `null` 并记入 `window.__merakE2E.unknownCommands`，保证任意路由都能启动；
   已建模命令（list/create/rename/delete、分页、流式 send、config/privacy/hotkey、各 list 类）返回符合
   bindings 形状的数据。流式回复既 `setTimeout` 发 kebab-case 事件（`stream-chunk-event`/
   `stream-done-event`，与 bindings 的 `makeEvent` 频道名严格一致），也同步把 assistant 消息写入内存，
   让「事件渲染」与「落库断言」两条路径都可验证。

3. **axe 门禁按 impact 过滤，critical 与 serious 零容忍。**
   `accessibility.spec.ts` 用 `@axe-core/playwright` 的 `AxeBuilder`，tags 覆盖 WCAG 2.0/2.1 A/AA 与 2.2，
   对 chat 与 providers 两个视图扫描，`critical|serious` 违规即失败并输出 id/help/html。
   本 Story 实测发现 NavRail 收起态焦点项仅含 SVG、无文本节点（`focusable-no-name` serious），
   修复方式是给可点击 `<a>` 与 disabled `<button>` 补 `aria-label`，而非放宽门禁。

4. **E2E 独立工具链，不进主 tsc/eslint 严格门禁。**
   `e2e/` 与 `playwright.config.ts` 加入 eslint/prettier 的 ignore（Prettier 仍格式化），
   由 Playwright 自带 TypeScript 转译与类型；这样 E2E 的 Node 上下文（`@playwright/test`）不污染
   面向浏览器的主 `tsconfig`。测试产物 `playwright-report/`、`test-results/` 进 `.gitignore`。
   选择器一律用结构化定位（`nav[aria-label=...] a[href=...]`、role+可访问名正则），不依赖 NavRail 展开态文本。

5. **CI 在 Windows 完整门禁矩阵跑无头 Chromium，浏览器落缓存。**
   ci.yml 在 Vitest 之后、tauri:build 之前插入三步（均 `if: matrix.full-gate`）：cache `ms-playwright`
   （key 绑定 pnpm-lock）、`playwright install --with-deps chromium`（Windows 无系统级 deps）、`pnpm e2e`。
   本地沙箱已能真跑无头（chromium headless shell 159），CI 只是同一套的稳定复跑。

## 后果与边界

- 实测全量 `pnpm exec playwright test`：4 个 spec 共 8 个测试，chromium 单 worker 约 18s 全绿；
  主流程（建会话、流式收发含空消息禁用、providers/mcp 设置导航与返回、两视图 axe）均有自动化覆盖，
  补齐了 jsdom 测不了的真实导航/焦点/可访问性缺口。
- shim 只模拟 WebView 内的 IPC 面；Tauri 原生能力（窗口控制/托盘/全局快捷键/UIA/真进程 stdio）
  仍由 Rust 单测与非沙箱真机/CI 覆盖，本 Story 不假装这些在浏览器 E2E 里被验证。
- `baseURL`/`webServer.url` 必须统一用 `http://localhost:1420`：Vite 绑定 localhost，用 127.0.0.1 会让
  webServer 探活 120s 超时（实测踩坑）；跨浏览器（Firefox/WebKit）矩阵与移动端视口留后续按需扩展。
- shim 与真实 bindings 契约靠人工对齐+E2E 行为间接保证；若 IPC 命令签名演进，需同步更新 shim 处理器，
  unknownCommands 计数可作为「测试未覆盖命令」的观察口。
- Playwright/axe 仅 devDependency，不进生产包，不影响安装包体积预算（ADR-0051）。
