# ADR-0009：基础组件库——零 UI 框架依赖的 token 化自研路线（E2S5）

- 状态：Accepted
- 日期：2026-11-17
- 关联：拆解文档 §3 E2S5/E2S6；DESIGN.md「Components」；ADR-0001（技术栈）；M0 Story E2S5

## 背景

E4S4（ChatComposer）、E5S4（MCP 设置 UI）等关键路径 Story 都依赖一套基础组件：
Button/Input/Select/Modal/Tooltip/Toast/Badge/Skeleton/EmptyState/ErrorState，每个异步组件要齐
五态（loading/empty/error/success/disabled）。约束：

- 包体积长期预算 ≤30MB（brief 风险表），桌面端依赖要克制；DESIGN.md 要求所有色/间距/字号引用 design token，禁止硬编码。
- 无障碍是硬要求（WCAG 2.2 AA，E2S6 要做焦点环/tab 序/live region 基线），组件从第一版就要带对的 ARIA 语义。
- 技术栈 React 19 + TypeScript strict，无任何既有 UI 库（DESIGN.md 明确"从零建组件清单"）。

## 决策

### 1. 自研轻量组件，不引入 Radix/Headless UI/MUI 等组件库

M0 只需要 10 个形态稳定的基础件，自研可完全贴合既有 design token 与深色默认主题，不带来
样式覆盖层、运行时体积与版本耦合。复杂交互（焦点陷阱、碰撞翻转、虚拟列表）明确推迟到 M1，
届时若需求成立再**按组件单点引入** headless 原语（如 Radix Dialog），而非现在整库进场（YAGNI）。

### 2. 原生元素优先，只封装视觉与状态，不重造行为

Select 直接基于原生 `<select>`（键盘与读屏行为免费获得），Modal 用 `role="dialog"`+`aria-modal`，
Toast 用 `role="status"|"alert"`，Skeleton 用 `role="status"`+`aria-busy`，Input/Select 的错误态经
`aria-invalid`+`aria-describedby` 关联提示文本。组件不自行实现键盘导航等浏览器已有的可访问性行为。

### 3. 样式：每组件一个 CSS 文件 + 全局 design token，不用 CSS-in-JS

组件目录为 `Component/Component.tsx` + `Component.css`，class 统一 `mk-` 前缀。所有取值只引用
`src/tokens/tokens.css` 的语义变量（实测 grep 组件目录零 hex/rgb/z-index 字面量，层级只引用
`--z-modal/--z-toast/--z-tooltip` 枚举）。不引入 styled-components/emotion，避免运行时开销与
SSR/序列化复杂度；reduced-motion 由 token 层媒体查询统一归零，组件不重复处理。

### 4. 样式加载：barrel 侧效应 + Vite glob eager 自动收集

`src/components/ui/styles.ts` 用 `import.meta.glob('./**/*.css', { eager: true })` 收集注入，
`index.ts` 顶部 `import './styles'`，因此业务侧 `import { Button } from '../../components/ui'`
即自带样式，新增组件放对目录就自动纳入，无需手工登记。注意 glob 不能带 `query: '?inline'`，
那只会拿到 CSS 字符串而不注入（本 Story 实测踩坑）。

### 5. 五态用 props 显式表达，而非让调用方拼 class

- loading：Button 内置 spinner + `aria-busy` + 自动禁用；异步容器用 Skeleton/SkeletonText。
- empty/error：独立的 EmptyState（图标+标题+描述+动作）与 ErrorState（role=alert+错误码诊断+
  重试+一键复制诊断，对齐 DESIGN.md「error 可重试+诊断复制」）。
- success/disabled：表单件经 `hint`/`error` 与原生 `disabled` 表达，错误色只作强调、语义同时由文字承载。

### 6. 错误诊断与 provider 错误码预留衔接

ErrorState 的 `diagnostic` 设计为接收 ADR-0008 的 `provider.*` 稳定错误码字符串，
为 E4S3 连通性自测失败、E4S4 流式错误态提供统一落点，避免各页面自造错误展示。

## 后果

- 优点：零新增依赖、产物体积影响极小（本 Story 后 JS gzip 仅 +0.5KB，CSS gzip 4.3KB 含全部组件）；
  样式与 token 强约束可被 grep 机械校验；ARIA 语义内建，E2S6 无障碍基线有了承载组件。
- 代价：复杂浮层能力（Modal 焦点陷阱、Tooltip 碰撞检测、Select 自定义下拉）目前缺失，已在代码注释
  标明归属 M1/E2S6；组件没有运行时主题切换之外的样式定制能力，过度定制需求出现时再评估 token 扩展。
- 后续：E2S6 在这些组件上补焦点环走查、tab 序、全局 live region 容器（ToastViewport 已是落点）；
  E4S4/E5S4 直接消费；若 M1 自研焦点陷阱成本过高，按组件引入 Radix 原语并重估本 ADR。

## 验证

- `pnpm typecheck`（strict）、`pnpm lint`（eslint -D warnings 等价配置 + prettier + cargo 门禁）全绿；
  过程中修掉三个真实 eslint 问题：引用了未启用的 `react/button-has-type` 规则、布尔 `||` 触发
  prefer-nullish-coalescing、async onClick 触发 no-misused-promises。
- `pnpm build` 成功，CSS 产物 23.04KB（gzip 4.30KB）确认 glob 样式注入生效。
- dev-only StyleGuide（`#/style-guide`）追加 10 组件五态展示区，供人工走查双主题。
