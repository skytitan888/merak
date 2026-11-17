# Design — Merak 桌面 AI 智能体工作台

> 本文件是仓库的持久设计契约（design skill 权威来源）。产品/商业论证见 `research/merak-commercial-project-brief.md`，竞品事实见 `research/agent-desktop-competitive-analysis.md`。
> 凡未与产品负责人确认的取舍均标注 **[假设]**，并登记在文末 Open questions。

## Source of truth

- 状态：**Draft**（待 OQ 评审后转 Active）
- 日期：2026-11-16
- 产品面：Merak 桌面客户端（Tauri + Rust 核心 + WebView，Win/macOS/Linux；Win 先行）
- 已审阅证据：`research/agent-desktop-competitive-analysis.md`（约 90 个竞品实测）；本仓库当前无既有 UI/组件/主题文件（glob 仅命中 research/ 两个 md），无截图/稿图/Storybook/设计 token——视觉语言章节为**从零提案**，属推断而非沿用。
- 决策记录（2026-11-16，产品负责人确认）：① 首发市场=**海外先行**（英文开发者社区、美元定价、SOC2/ISO 优先，中国二期）；② 前端=**React + TypeScript**；③ computer-use 首发 **Windows**，下一步 macOS，再 Linux（桌面壳仍三平台目标）。对应 OQ-1/OQ-4/OQ-5 关闭。

## Brand

- 个性：克制、专业、工程师审美；可信赖优先于炫技。
- 信任信号：本地优先徽章、零遥测开关、开源可审计、动作审计日志、沙箱状态指示、数据流向可视化。
- 禁忌：不做拟人 mascot/桌面宠物；不用"全自动、无需看管"话术；不设无法关闭的云端默认；不用重投影与软萌大圆角。

## Product goals

- 目标：本地优先、≤30MB 的桌面 AI 智能体工作台；统一聚合多 CLI/MCP 智能体，提供步骤可视化、分级审批、检查点回滚、本机 computer-use。
- 非目标：不自研基础模型；不做重资产云 VM；不做浏览器形态产品；不做通用低代码 RPA 平台；手机不作主工作台。
- 成功信号：安装→首个成功任务转化 ≥40%；W4 留存；审批/检查点功能被实际使用；免费→Pro 转化 3–5%（North Star=周活跃智能体会话 WAAS）。

## Personas and jobs

- P1 开发者（首发）：多 CLI agent 并行、worktree 隔离、diff 审查、检查点回滚、统一聚合。
- P2 知识工作者：自然语言多步任务、本地 RAG、产物内联、过程可见可接管。
- P3 小团队/企业（收入主体）：SSO、审计、权限治理、私有市场、数据不外流。
- 主场景 Top7 与优先级见项目文档 3.2。

## Information architecture

- 左侧常驻窄导航（可折叠图标栏）：会话 / 智能体 / 看板 / 知识库 / 市场 / 设备配对 / 设置。
- 全局入口：菜单栏 tray + 全局快捷键 **[假设]** Win `Ctrl+Shift+M`、mac 可自定义（双击 Option 风格）；关窗驻留 tray。
- 主窗口三栏：窄导航 | 会话任务列表 | 主工作区（标签切换 timeline / 屏幕直播 / diff / 产物）；底部输入区（附件、模型、权限模式、plan-act、发送）。
- 设置固定五层：模型提供商 → MCP/工具 → 权限与安全 → 外观 → 数据与隐私。

## Design principles

1. 可控优先于自治：默认最小权限，任何自治都可暂停/接管/回滚。
2. 过程可见：长任务以 timeline 建立信任，不做黑盒。
3. 本地优先显性化：数据去向始终可见。
4. 协议化不锁定：MCP/ACP 可替换 runtime。
5. 轻量克制：≤30MB、系统 WebView、留白分层而非装饰。

- 权衡：密度（Cherry 式高功能密度）让位于可读性；画布式编排（Dify）仅 P2，不进主界面。

## Visual language

- 色彩：中性灰阶（slate/zinc）为底，单一强调色 **[假设]** 靛蓝 indigo；语义色 成功绿/警告琥珀/危险红/信息蓝；深色默认、浅色等质。
- 排版：系统无衬线 UI + 等宽（代码/日志/diff）；字号阶 12/13/14/16/20/24，行高 1.5。
- 间距：4px 网格（4/8/12/16/24/32）；卡片圆角 8–12px。
- 形状/层级：线性图标统一 1.5px 描边；细分割线+弱阴影分层，面板与窗口明度差 ≤2 级；状态用语义色点。
- 动效：150–250ms 缓动，尊重 `prefers-reduced-motion`；功能性直播高亮除外。
- 图像：空态简洁线稿插画，无拟人 mascot。
- 注：尚无 token 文件，落地时需建立 design token（色/间距/字号/圆角/阴影）并三平台抹平 WebView2/WKWebView/WebKitGTK 差异。

## Components

- 新增（从零，无既有组件库）：
  - 布局：AppShell（三栏+窄导航）、ResizablePanels、TrayEntry、SettingsNav（五层）。
  - 过程表达：StepTimeline（节点折叠/重放/耗时 token 来源）、ScreenLiveView（动作角标高亮，高亮层与 agent 截图分离）、ArtifactCanvas。
  - 安全控制：ApprovalGate（审批弹窗，本次/始终/拒绝）、PermissionModeSwitch（Strict/Turbo）、CheckpointList、DiffReviewer（逐项/整批接受、回滚）、AuditLogViewer、DataFlowIndicator、SandboxBadge。
  - 多 agent：AgentBoardCard、WorktreeBadge、SessionTree。
  - 基础：ModelProviderForm（含 key 连通性自测）、McpMarketCard、EmptyState（带模板推荐）、ChatComposer。
- 变体/状态：每个异步组件含 loading(骨架)/empty/error(可重试+诊断复制)/success/disabled(原因 tooltip)；另含 offline、沙箱态、待审批态。
- token 归属：所有色/间距/字号引用 design token，禁止组件内硬编码。

## Accessibility

- 目标 WCAG 2.2 AA。
- 全键盘可达；审批/暂停/接管/回滚有快捷键与可见焦点环；tab 顺序贴合视觉顺序。
- 文本对比 ≥4.5:1；颜色不单独承载信息（图标+文字双编码）。
- timeline/审批/diff 提供 ARIA 语义与 live region 状态播报。
- 支持 reduced motion、高对比、字号 200% 不破版。

## Responsive behavior

- 窗口断点：≥1200 三栏；860–1200 中栏折叠；<860 单栏+抽屉。
- 平台：窗口控件遵循系统惯例（Win 右上 / mac 左上红绿灯）。
- 触屏二合一：命中区 ≥40px，hover 降级为 tap。
- 手机端仅审批/派活视图（第二屏），不搬三栏。

## Interaction states

- loading：骨架屏+长任务步骤进度；empty：模板/任务推荐+一键示例；error：重试+详情+复制诊断；success：轻提示不打断；disabled：原因 tooltip。
- offline/弱网：本地能力可用，云端能力灰显并说明。
- 沙箱/审批：常驻指示当前沙箱状态与待审批项。

## Content voice

- 简洁、动词先行、无夸张；危险动作写明后果（"将永久删除 3 个文件，不可恢复"）。
- 术语统一：智能体/检查点/审批/沙箱/工具，首次给英文对照。
- 错误可复制、带错误码与文档链接。

## Implementation constraints

- 壳 Tauri 2.x；核心 Rust；前端 **React + TypeScript（2026-11-16 决策）**；系统 WebView，不捆 Chromium。
- 选型倾向：MCP/ACP 官方 SDK、sqlite-vec、react-flow(P2)、git2/worktree、系统 UIA；避免 GPL/AGPL 强传染依赖。
- 性能预算：安装包 ≤30MB、冷启动 **[假设]** ≤2s、100+ 会话搜索 <1s、computer-use 后台不抢焦点。
- 测试/截图预期：关键路径建立组件测试与三平台视觉基线（当前无 Playwright/Storybook，需新建）。

## Open questions

- [x] ~~OQ-1 首发市场~~ → **已决策 2026-11-16：海外先行，中国二期**
- [ ] OQ-2 12 月商业目标与团队资源校准 —— owner: 产品 —— 影响路线图时间盒
- [ ] OQ-3 品牌名/中文名是否沿用 Merak —— owner: 产品
- [x] ~~OQ-4 前端框架~~ → **已决策 2026-11-16：React + TypeScript**
- [x] ~~OQ-5 computer-use 首发平台与 mac/Linux 排期~~ → **已决策 2026-11-16：Windows 首发，macOS 次之，Linux 最后；壳保持三平台**
- [ ] OQ-6 本地模型推理 P0 还是 P1 —— owner: 产品/客户端 —— 影响体积与范围
- [ ] OQ-7 MIT 核心与 FSL 商业层的模块边界 —— owner: 法务/产品
- [ ] OQ-8 是否做托管云/云机 —— owner: 产品 —— 影响成本与定位
- [ ] OQ-9 手机端技术形态 —— owner: 客户端
- [ ] OQ-10 团队人员结构与工时 —— owner: 管理 —— 决定 M0–M3 时间盒
