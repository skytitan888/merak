# ADR-0001：技术栈选型 — Tauri 2.x + Rust 核 + React/TypeScript

- 状态：Accepted（2026-11-16 产品负责人确认三决策之二）
- 决策者：产品负责人
- 相关：`research/merak-commercial-project-brief.md` §7.4、`DESIGN.md` Implementation constraints、竞品报告 §5

## 背景

Merak 定位本地优先桌面 AI agent 工作台，硬约束：安装包 ≤30MB、三平台（Win/macOS/Linux）、系统 WebView 不捆 Chromium、敏感凭据本地保管。竞品中 Jan（Tauri+Rust，45.7k★）与 cua 的 Cua Spaces（Win/Linux Tauri 壳+Rust 核）验证了该栈在同类产品的可行性；Electron 阵营（Cherry Studio、goose 壳等）安装包与内存占用普遍高出一个数量级。

## 决策

1. 桌面壳：**Tauri 2.x**，WebView 用系统组件（Win WebView2 / mac WKWebView / Linux WebKitGTK）。
2. 应用核：**Rust**，crate 内 lib（`merak`，集成测试复用）+ bin（入口）分离。
3. 前端：**React 19 + TypeScript strict + Vite**（2026-11-16 决策，放弃 Solid/Svelte 候选，取人才池与生态成熟度）。
4. IPC：Tauri commands/events，类型经 specta 生成 TS（E3S1 spike，备选 .d.ts 手写）。

## 后果

- 正面：体积/内存优势；Rust 侧内存安全降低本地凭据与审计模块的漏洞面；前端招人容易。
- 负面/风险：WebKitGTK 与 WebView2 的 CSS/输入法差异需三平台抹平测试（E2S6 a11y 与 E1S5 测试底座覆盖）；Tauri 2 生态比 Electron 年轻，插件缺口需自研。
- 三平台排期另见 ADR-0003（computer-use 平台顺序），桌面壳本身首发即三平台构建。
