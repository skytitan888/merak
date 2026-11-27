# 前端产物体积基线（M1S4）

- 状态：Accepted（随 M1S4 建立，后续 Story 若移动 chunk 边界须更新本表）
- 日期：2026-11-27
- 关联：ADR-0010（react-markdown 体积账）、ADR-0051（lazy 分包与体积预算）；brief 安装包长期预算 ≤30MB、冷启动 ≤2s
- 测量方式：`pnpm build`（vite production，gzip level 9）后 `pnpm bundle:budget`（scripts/check-bundle-budget.mjs，零第三方依赖）

## 基线测量（2026-11-27，M1S4 落地后首次入档）

| chunk                      | 角色                                     | raw       | gzip      | 首屏加载                 |
| -------------------------- | ---------------------------------------- | --------- | --------- | ------------------------ |
| index-s5XWxskY.js          | 主入口（应用+路由+各 feature）           | 326.79 KB | 101.09 KB | 是                       |
| index-CvJLCbWj.js          | 入口引导小 chunk                         | 5.90 KB   | 2.47 KB   | 是                       |
| window-C1QLuKtV.js         | 标题栏窗口控制（@tauri-apps/api/window） | 13.21 KB  | 3.21 KB   | 是（标题栏常驻）         |
| react-markdown-DojLu2X-.js | Markdown 渲染 lazy chunk                 | 112.78 KB | 34.38 KB  | 否（assistant 消息触发） |
| remark-gfm-D5fuWKRM.js     | GFM 语法 lazy chunk（markdown 依赖）     | 46.43 KB  | 14.30 KB  | 否（随 markdown 链加载） |
| index-O4UVdnAW.css         | 全部样式                                 | 66.18 KB  | 9.18 KB   | 是                       |

- 首屏 entry JS gzip 合计 ≈ **106.77 KB**；markdown lazy 链 gzip 合计 ≈ **48.68 KB**（不计入首屏）。
- 全部 JS gzip 合计 ≈ **155.47 KB**。
- 对照 ADR-0010 单包时代（JS 403.30KB raw / 124.95KB gzip，markdown 内联主包）：主入口 gzip 降至约 101–107KB，**首屏 gzip 减少约 17–21KB**，最重的 react-markdown 体系移出关键路径。

## 预算门禁（check-bundle-budget.mjs，超预算 CI fail）

| 维度                | 预算（gzip） | 说明                                    |
| ------------------- | ------------ | --------------------------------------- |
| 单个 entry chunk    | ≤ 160 KB     | 主入口当前 101KB，留约 58KB 增长空间    |
| 单个 markdown chunk | ≤ 96 KB      | 当前最大 34.38KB；lazy 链独立预算       |
| 全部 JS 总和        | ≤ 360 KB     | 当前 155.47KB，长期对照 ADR-0010 体积账 |
| CSS 总和            | ≤ 16 KB      | 当前 9.18KB                             |

预算刻意宽于当前实测值，避免正常迭代频繁触红；真正的劣化（如把重依赖重新内联进 entry）会被拦住。
调整预算须在本文件记录原因并经 ADR 评审，不得为过 CI 直接放宽。

## 安装包体积（MSI/NSIS）

前端 JS/CSS 只是安装包的一部分；Rust 二进制、WebView2 引导、图标与 Tauri 运行时占大头。
MSI/NSIS 实际体积由 CI 的 `pnpm tauri:build` 产出（历史实测见 setup.md 各发布记录，M0 阶段 MSI ≈7.7MB / NSIS ≈5.5MB，远低于 brief 的 30MB 上限）。
本门禁只守前端 chunk；安装包级体积基线在 release Story（M1S5 签名发布）补 CI 自动归档，当前仍以 upload-artifact 产物为准。

## 冷启动测量边界

- WebView 内 JS 引导耗时由 `bootTiming`（src/features/shell/bootTiming.ts）打点，挂 `window.merakBootTiming`，
  衡量「模块求值→React 首次提交」，可在真机 WebView 控制台读取；属前端可控段。
- 原生进程创建、WebView 初始化在 Tauri 侧，本仓暂无自动化测量，留 M1S2 WebView E2E（Playwright/tauri-driver）
  在 CI 做端到端冷启动基准，对照 brief 的 ≤2s。当前不虚构该数字。
