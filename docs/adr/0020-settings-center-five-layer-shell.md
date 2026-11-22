# ADR-0020：设置中心五层骨架的分区导航与静态占位

- 状态：Accepted
- 日期：2026-11-22
- 关联：`research/merak-m0-breakdown.md` 第 3 节 E2S4、`DESIGN.md:38`、ADR-0017（响应式 AppShell）、ADR-0019（一级导航与路由）

## 背景

E2S4 要求设置中心按固定五层呈现：模型提供商 → MCP/工具 → 权限与安全 → 外观 → 数据与隐私，
顺序固定不可换，M0 交付「导航 + 空页 + 占位」。E2S3 已把设置收编为一级 `settings` 路由的两个子页
（`#/providers`、`#/mcp`），但没有分区导航，也没有后三层的落点；直接访问不存在的设置 hash 会被
`routeFromHash` 归一到会话页。

## 决策

1. **五层是 `settings` 一级入口下的子路由，不提升为一级 IA。** 扩展 `router.ts` 的 `SettingsSub`
   为五值联合，新增 `#/settings/security`、`#/settings/appearance`、`#/settings/privacy` 三条 hash；
   既有 `#/providers`、`#/mcp` 保持不变，`#/settings` 仍默认落 providers。一级 NavRail 仍只有一个
   「设置」入口，分区切换在设置中心内部完成。
2. **分区顺序单一数据源。** `SETTINGS_SECTION_ORDER`（`as const satisfies readonly SettingsSub[]`）
   与 `HASH_BY_SETTINGS_SUB` 放在 router 模块，SettingsShell 只消费不另写顺序，杜绝双处维护漂移；
   分区中文名与描述集中在 SettingsShell 的 `Record<SettingsSub, string>`。
3. **新增 `SettingsShell` 作为设置域的二级外壳。** 左侧 220px 分区导航（复用 `--nav-width-expanded`）
   - 右侧内容列；导航用原生 `<a href>` + hashchange，与一级 NavRail 同构，天然支持 Tab/Enter、
     前进后退与可收藏，激活项 `aria-current="page"`。App 的 `SettingsRoute` 按 `settingsSub` 决定渲染
     真实视图（providers/mcp）还是 `SettingsPlaceholder`。
4. **后三层只做静态占位，不预埋交互。** `SettingsPlaceholder` 复用 EmptyState 呈现
   「名称 · Coming soon」与一句规划描述，纯展示、零 IPC 依赖；不引入开关/表单等无后端支撑的假控件，
   避免在后续 Story 里拆除半成品。
5. **响应式退化复用既有断点。** 宽屏左右分栏；`max-width:859px`（对齐 `--breakpoint-narrow:860px`，
   @media 无法消费自定义属性，字面量在 tokens.css/SettingsShell.css/shell/layout.ts 镜像）退化为顶部
   横向可换行分区条 + 下方内容，不引入新的抽屉机制。
6. **零新依赖、纯前端。** 不引路由库（延续 ADR-0019 的 hash 真相源），不动 Rust 与 bindings；
   状态持久化继续由 E2S3 的 `merak.route.last` + hash 承担，设置子页可经 hash 直达与刷新恢复。

## 后果

- 设置五层全部有可达落点与固定顺序，满足 E2S4「导航 + 空页 + 占位、顺序固定不可换」；后三层后续
  Story 只需把 `SettingsPlaceholder` 换成真实视图，路由与外壳不动。
- 占位页明确区分于 E2S3 的一级 `ComingSoon`：前者是设置域内已规划分区，后者是未交付的一级 IA 入口，
  两个组件语义不混用。
- 已知边界（留后续）：M0 冷启动只恢复一级入口（ADR-0019 已记录），设置子页深度恢复依赖 hash 本身；
  分区导航在窄屏是横向条而非独立抽屉；前端无单测（Vitest 属 E1S5），正确性靠 tsc + 静态走查 +
  人工/浏览器验证。
