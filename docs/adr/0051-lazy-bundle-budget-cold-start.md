# ADR-0051：Markdown 懒加载分包、体积预算门禁与冷启动打点（M1S4）

- 状态：Accepted
- 日期：2026-11-27
- 关联：ADR-0010（Markdown 选型与 gzip +55KB 边界）、M1S4、brief 安装包 ≤30MB / 冷启动 ≤2s、M1S2（WebView E2E）、M1S5（签名 release）
- 范围：纯前端（React/Vite）+ CI 脚本，零新 npm 依赖、零 IPC/schema/bindings 变更。

## 背景

ADR-0010 引入 react-markdown + remark-gfm 后，JS 主包 gzip 从约 70KB 升到 125KB（+55KB），
并在边界里明确「自动滚底未做上翻判断」与体积需在后续里程碑治理。M1S4 要兑现两件事：
把重依赖移出首屏关键路径、给体积/冷启动建立可在 CI 拦截的基线，同时补齐滚底体验。
当前环境联网装包受阻（SChannel 凭据故障），因此全程只用仓库内已有依赖与 Node 标准库。

## 决策

1. **react-markdown 走 React.lazy 动态 import 拆 chunk，不替换解析器。**
   仅 assistant 消息气泡需要 Markdown，新增 `MarkdownContent.tsx` 作为懒加载边界（Suspense fallback
   带 `aria-busy`）。动态 import 必须写在 `lazy(async () => ...)` 工厂内部，Vite 才会真正分包；
   顶层静态 import 不产生独立 chunk（本 Story 实测踩坑后修正）。库默认转义原始 HTML、不引 rehype-raw，
   不可信模型输出无 XSS 面，沿用 ADR-0010 决策 4。

2. **体积预算用零依赖 Node 脚本在 CI 强拦截，不引 bundle 分析 SaaS。**
   `scripts/check-bundle-budget.mjs` 扫 `dist/assets` 的 JS/CSS，用 zlib gzip level9 流算字节，
   按文件名把 `markdown`/`remark-gfm` chunk 归为 markdown 类、其余取最大作 entry，校验
   entry(≤160KB gzip)/markdown 单 chunk(≤96KB)/JS 总量(≤360KB)/CSS(≤16KB) 四档预算，
   超预算或 dist 为空即非零退出。接入 `pnpm bundle:budget` 与 CI 的 tauri:build 之后、
   upload 之前；基线数字与长期目标记录在 `docs/bundle-baseline.md`。预算放宽必须走新 ADR 评审。

3. **冷启动只测 WebView JS 段，用可注入时钟保证确定性，不联网上报。**
   `bootTiming.ts` 暴露 `createBootTiming(clock?)`，采样模块求值 origin 与 React 首次提交时刻
   （`markFirstCommit` 幂等，StrictMode 双提交以首次为准），把只读快照挂到
   `window.merakBootTiming`（`writable:false`、`configurable:true`），仅开发期 console.info。
   原生进程/WebView 初始化段不在本模块可测范围，≤2s 的端到端冷启动留给 M1S2 WebView E2E，
   本 Story 不虚构该数字。

4. **自动滚底改为贴底跟随，纯函数承载阈值判定。**
   抽出 `isStuckToBottom({scrollHeight,scrollTop,clientHeight})`（距底 ≤48px 视为贴底），
   `MessageList` 用 `stickToBottomRef` 记录：贴底时新消息（含流式 delta）自动滚底，用户上翻后
   不再被强制拉回，滚回底部附近恢复跟随；`resetKey`（会话 id）变化时重置并回底。
   前插历史的几何还原（M1S23 `prependGeometryRef`）优先级高于滚底 effect，二者不冲突。
   jsdom 不做真实布局，阈值逻辑用纯函数单测、组件行为用 mock `scrollIntoView` 测，
   真实滚动手感留 M1S2 E2E。

5. **零新依赖、零 IPC 变更。** 全部能力用 react（已在树）、Node 标准库（zlib/fs/url）实现；
   不新增 Tauri 命令、不改 SQLite/ AppConfig schema、bindings 无 diff，因此不跑 Rust 门禁。

## 后果与边界

- 实测（pnpm build，388 modules）：主入口 gzip 从 ADR-0010 单包 124.95KB 降到约 101–104KB
  （-17~21KB），react-markdown(34.38KB)+remark-gfm(14.30KB) 成为按需 chunk，首条 assistant
  消息才加载；JS 总量 gzip 155.47KB、CSS 9.18KB，均远低于预算。
- markdown chunk 首次加载有一次性网络/解析耗时，Suspense fallback 已给可访问忙碌态；
  桌面端为本地资源，影响可忽略。
- 安装包级体积（MSI≈7.7MB / NSIS≈5.5MB，远低于 30MB）的 release 归档与自动基线留 M1S5
  签名流水线；本 Story 只记录当前一次性实测，不假装持续采集。
- 冷启动 `window` 快照仅为调试/ E2E 读取，不做遥测上报，对齐 telemetry 默认关与隐私开关。
- 预算脚本依赖 Vite 产物文件名启发式分类（markdown|remark-gfm），若未来重命名 chunk 需同步脚本。
