# Merak M0 阶段任务拆解：工程地基与可信对话骨架

> 版本：v1.0（2026-11-16）
> 上游：`research/merak-commercial-project-brief.md` 第 13 章 M0（0–2 月）、`DESIGN.md`
> 已锁定决策：海外首发 / React+TypeScript / Tauri 2.x + Rust / computer-use Windows 首发（M0 不含 computer-use）
> 估时口径：**理想人日（PD，不含会议/缓冲）**，待 OQ-10（团队人员与工时）校准；本文件合计 38 PD。

---

## 1. M0 范围与退出标准

### 1.1 范围（做什么）

把 Merak 从空目录推进到可演示的工程骨架：**三栏桌面壳 + 单 provider 流式对话 + 一个 MCP server 工具调用端到端打通 + 审计日志落盘**。对应商业文档功能号 F1（模型接入）、F5（MCP client）、F7（设置 IA）、F9（会话管理底座）、F10（审计底座）。

### 1.2 明确不做（留给 M1+）

- computer-use / UIA / 沙箱（M1 的 F8/F18）
- 审批闸真实拦截与检查点 diff（M0 只建策略模型与事件占位，F3/F4）
- 本地 MCP server（F6）、本地模型推理二进制（OQ-6：M0 只留 Ollama 兼容接口，不打包 llama.cpp）
- 多 agent 看板、RAG、市场、手机配对、账号/付费体系
- macOS/Linux 打包（CI 可做编译检查，release 仅 Windows）

### 1.3 退出标准（M0 DoD，全部可验证）

1. Windows 安装包产出，体积基线记录入档（对照 ≤30MB 长期预算建跟踪表）。
2. 三栏壳跑通单 provider 流式对话：配置 key → 连通性自测 → 发消息 → 流式渲染 → 重启后会话恢复。
3. ≥2 个 MCP server（filesystem + 一个社区 server）成功发现并调用工具，单 server 崩溃不影响主进程。
4. 一次完整对话+工具调用的动作链全部进入审计日志，可导出 JSONL。
5. CI 全绿：fmt / clippy / tsc / eslint / cargo test / Windows build。
6. DESIGN.md 中 P0 组件的静态骨架（AppShell、SettingsNav、StepTimeline 数据结构、五态组件）可点击走查。

---

## 2. 工作区现状与已知工程教训

### 2.1 现状（2026-11-16 实测）

`E:\merak002` 仅含 `research/` 两个 md 与根目录 `DESIGN.md`；**无 .git、无 src-tauri、无 package.json——M0 从零初始化**。

### 2.2 必须继承的 Rust/Tauri 工程教训（来自此前 Merak 代码库实测，critical 级）

1. **windows-gnu 测试二进制 0xC0000139 ENTRYPOINT_NOT_FOUND**：根因是缺 Common-Controls v6 SxS manifest（系统 comctl32.dll 默认 v5.82，无 `GetWindowSubclass`/`TaskDialogIndirect`，Tauri 静态导入在加载期绑定即崩），**不是 WebView2Loader ABI 问题**。MSVC 下 tauri-build 只给 app target 注 manifest，test target 不注。
   - M0 对策：**默认 toolchain 锁定 `x86_64-pc-windows-msvc`**，gnu target 仅备选；若启用 gnu，需在 `src-tauri/build.rs` 实现 `embed_gnu_common_controls_manifest()`（windres 编 manifest 成 .o，发 `cargo:rustc-link-arg-tests`；`cargo test --lib` 的 lib harness 不被该指令覆盖，需 env `MERAK_TEST_COMMON_CONTROLS_MANIFEST=1` 走 `rustc-link-arg`；cargo 1.99 无 `rustc-link-arg-benches`）。
2. **tempfile 与 .git 误判**：测试的 TMP/TEMP/TMPDIR 必须指向 junction（此前方案 `E:\merak-link→.toolchain\tmp-junction`，逻辑路径向上无 .git 且原生 gcc 可穿透），否则工作区内 tempfile 因向上命中仓库 .git 导致 non-git 测试误判 `is_repo=true`。
3. 排查工具沿用纯 Node PE 解析器思路（免 spawn）：pe-inspect / cmp-webview / check-entrypoints，放 `.toolchain/`。
4. `api-ms-win-core-*` 是 API-set 宿主 DLL 由 loader 解析，静态导入检查器会误报，不要当成缺依赖。

---

## 3. Epic 与 Story 分解

> 依赖记号：`→` 强依赖；同 Epic 内默认顺序依赖。估时为理想人日。

### Epic E1：工程地基（6 PD）

| ID   | Story                   | 内容与验收                                                                                                                                                                                      | 依赖 | PD  |
| ---- | ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- | --- |
| E1S1 | 仓库与 workspace 初始化 | git init；Cargo workspace（`src-tauri` core lib + bin 分离，lib 便于集成测试）；pnpm + Vite + React 18/19 + TS strict；目录结构（第 6 节）；rust-toolchain.toml pin stable；.gitignore；engines | —    | 1   |
| E1S2 | Tauri 2.x 脚手架打通    | tauri.conf.json、窗口与 WebView 配置、dev 热更新（`tauri dev`）、MSVC target 跑通空窗口；自定义标题栏留 M1                                                                                      | E1S1 | 1   |
| E1S3 | 质量工具链              | rustfmt + clippy（-D warnings 分级）、ESLint + Prettier、tsc --noEmit strict、pre-commit（lint-staged）、commit 规范                                                                            | E1S1 | 1   |
| E1S4 | CI 流水线               | GitHub Actions：fmt/clippy/test/tsc/eslint + Windows build 出 artifact；mac/ubuntu 先做 cargo check 编译门禁；签名与 release 留占位                                                             | E1S3 | 1.5 |
| E1S5 | 测试底座                | cargo test 集成测试目录、Vitest + React Testing Library、Tauri 测试模式；落地 §2.2 两条 gnu/tempfile 预案（MSVC 下先写文档与开关，不提前实现 gnu 分支）                                         | E1S2 | 1   |
| E1S6 | 日志与错误底座          | tracing + 滚动日志文件（app data 目录）；thiserror 统一错误类型并映射到前端可展示错误码；遥测开关默认关的配置位                                                                                 | E1S1 | 0.5 |

### Epic E2：应用外壳与设计系统（8 PD，可与 E3/E4 并行）

| ID   | Story                 | 内容与验收                                                                                                                           | 依赖 | PD  |
| ---- | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------ | ---- | --- |
| E2S1 | Design token 初版     | 第 5 节全部 CSS Variables，深/浅双主题 + `prefers-color-scheme`，Token 文档页（Style guide 路由，仅 dev 可见）                       | E1S1 | 1.5 |
| E2S2 | AppShell 三栏布局     | 窄导航/中栏/右栏 ResizablePanels；断点 ≥1200 三栏、860–1200 中栏折叠、<860 单栏+抽屉；窗口缩放走查                                   | E2S1 | 1.5 |
| E2S3 | 一级导航与路由        | 7 个入口（会话/智能体/看板/知识库/市场/设备/设置），未做的入口 disabled + Coming soon tooltip；路由状态持久化                        | E2S2 | 1   |
| E2S4 | 设置中心五层静态骨架  | 模型提供商 → MCP/工具 → 权限与安全 → 外观 → 数据与隐私，导航+空页+占位，顺序固定不可换                                               | E2S2 | 1   |
| E2S5 | 基础组件库初版        | Button/Input/Select/Modal/Tooltip/Toast/Badge/Skeleton/EmptyState/ErrorState；每个组件齐五态（loading/empty/error/success/disabled） | E2S1 | 1.5 |
| E2S6 | 无障碍基线            | 可见焦点环、tab 序检查、ARIA live region 全局容器、reduced-motion 媒体查询、文本对比度 ≥4.5:1 自查表                                 | E2S5 | 1   |
| E2S7 | tray 与全局快捷键骨架 | 关窗驻留 tray、tray 菜单、快捷键唤起窗口（F15 的壳；默认 Win `Ctrl+Shift+M`，可配置位先建）                                          | E1S2 | 0.5 |

### Epic E3：Rust 核心与 IPC 骨架（9 PD，关键路径）

| ID   | Story              | 内容与验收                                                                                                                                | 依赖 | PD  |
| ---- | ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------- | ---- | --- |
| E3S1 | IPC 契约与类型生成 | 第 4 节 command/event 清单定型；评估 **specta** 生成 TS 类型（spike 半天，含 React 19 + TS strict 兼容），备选手写 .d.ts；所有 IPC 强类型 | E1S2 | 1   |
| E3S2 | 配置存储           | app config JSON + schema 版本号与迁移机制；默认安全值（遥测关、Strict 审批、最小权限开）；更新走单写入口                                  | E3S1 | 1   |
| E3S3 | SQLite 持久化层    | rusqlite/sqlx 选型 spike（0.3d）→ 定库；session/message/audit/checkpoint 占位表 schema v1 + migration；连接单例与事务封装                 | E3S1 | 1.5 |
| E3S4 | 密钥保险库         | keyring crate 接 Windows Credential Manager；API key 不落明文、不进日志；trait 抽象预留 mac Keychain/Linux secret service                 | E3S2 | 1   |
| E3S5 | 审计日志内核       | AuditEvent 结构（ts/action/target/decision/result/session_id/checkpoint_id）；写 SQLite + JSONL 导出 command（F10 底座）                  | E3S3 | 1.5 |
| E3S6 | 事件总线           | Rust→前端推送频道（stream/timeline/approval/audit/mcp），事件类型与 IPC 契约同源；前端 useEvent hook                                      | E3S1 | 1.5 |
| E3S7 | 权限策略引擎骨架   | PolicyDecision(allow/ask/deny) + 四动作硬规则枚举（付款/发信/删除/提交，任何档位不可关）；M0 只建模型与单测，不接执行面                   | E3S5 | 1   |

### Epic E4：模型 Provider 接入（F1，8 PD）

| ID   | Story                        | 内容与验收                                                                                                               | 依赖       | PD  |
| ---- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------ | ---------- | --- |
| E4S1 | provider 抽象                | Rust trait：chat 流式（SSE）/取消/模型列表/消息与 tool_call 结构；OpenAI 兼容协议优先                                    | E3S6       | 1   |
| E4S2 | 三家适配                     | OpenAI、Anthropic、OpenAI-compatible 自定义 base URL（覆盖 OpenRouter 与本地 Ollama，落实 OQ-6"只做接口不绑推理二进制"） | E4S1       | 1.5 |
| E4S3 | provider 设置表单            | 前端表单 + key 录入走保险库 + **连通性自测按钮**（1-token ping，失败给可诊断错误码与文档链接）                           | E4S4↔E3S4  | 1   |
| E4S4 | ChatComposer 与消息流        | 流式 token 渲染、中断取消、重试、基础 Markdown、错误态；严格走事件总线                                                   | E4S1, E2S5 | 1.5 |
| E4S5 | 会话管理（F9 底座）          | 新建/列表/重命名/删除/持久化，重启完整恢复；本地搜索先 LIKE 实现，100+ 会话性能验证项挂 M1                               | E3S3, E4S4 | 1.5 |
| E4S6 | timeline 数据骨架（F2 前置） | 步骤节点数据结构（规划/工具/观察/产物 + 耗时/状态/来源）与折叠 UI，用 mock 事件驱动验证，真实事件 M1 接                  | E3S6, E2S5 | 1.5 |

### Epic E5：MCP client（F5，7 PD）

| ID   | Story                  | 内容与验收                                                                                                                  | 依赖       | PD  |
| ---- | ---------------------- | --------------------------------------------------------------------------------------------------------------------------- | ---------- | --- |
| E5S1 | MCP 协议 spike 与适配  | 评估官方 **rmcp** Rust SDK（stdio transport）成熟度（spike 0.5d），备选手写 JSON-RPC；实现 initialize/tools.list/tools.call | E3S1       | 1.5 |
| E5S2 | server 配置管理        | 增删启停 MCP server（command/args/env），配置入库与密钥注入（env 从保险库取，不明文落配置）                                 | E5S1, E3S4 | 1   |
| E5S3 | 工具调用链             | LLM tool_call → 审批钩子（M0 写审计+ask UI 占位，不真拦截）→ MCP call → 结果回灌上下文；超时与取消                          | E5S2, E4S1 | 1.5 |
| E5S4 | MCP 设置 UI 与故障隔离 | server 卡片/工具列表/连通状态；子进程崩溃隔离与自动重连，单 server 失败不拖垮主进程（有测试）                               | E5S2, E2S5 | 1.5 |
| E5S5 | 端到端演示场景         | filesystem MCP + 一个社区 server（如 fetch/time）跑通"对话→工具发现→调用→结果回灌→审计可见"，录屏入档                       | E5S3, E5S4 | 1.5 |

**合计 38 理想人日**：1 人约 8 周（含 20% 缓冲）；2 人并行（E2 与 E3/E4/E5 两条线）约 4.5–5 周。排期需 OQ-10 输入后转日历计划。

---

## 4. IPC 命令契约草案（M0 定型，Tauri command + event）

### 4.1 Commands（前端 → Rust）

| 域       | command                                                                  | 入参（摘要）                            | 返回                     | 备注                    |
| -------- | ------------------------------------------------------------------------ | --------------------------------------- | ------------------------ | ----------------------- |
| config   | `get_config`                                                             | —                                       | AppConfig                |                         |
|          | `update_config`                                                          | partial AppConfig                       | AppConfig                | 单写入口，触发审计      |
| provider | `list_providers` / `list_models`                                         | provider_id?                            | 列表                     |                         |
|          | `test_provider_connection`                                               | provider 配置（不含明文 key，取保险库） | {ok, latency_ms, error?} | 连通性自测              |
| chat     | `create_session` / `list_sessions` / `rename_session` / `delete_session` | —                                       | Session/Session[]        |                         |
|          | `send_message`                                                           | session_id, content                     | ()，结果走事件           | 异步                    |
|          | `cancel_stream`                                                          | session_id                              | ()                       |                         |
| mcp      | `list_mcp_servers` / `upsert_mcp_server` / `remove_mcp_server`           | 配置                                    | 列表/()                  |                         |
|          | `list_mcp_tools`                                                         | server_id?                              | Tool[]                   |                         |
|          | `call_mcp_tool`                                                          | server_id, tool, args                   | ToolResult               | M0 仅手动/调试入口      |
| audit    | `query_audit_events`                                                     | filter（时间/动作/session）             | AuditEvent[]             |                         |
|          | `export_audit_jsonl`                                                     | filter, path                            | 文件路径                 |                         |
| vault    | `store_secret` / `get_secret` / `delete_secret`                          | key, value?                             | —/value                  | 对接 Credential Manager |
| system   | `register_hotkey` / `show_main_window`                                   | —                                       | ()                       | E2S7                    |

### 4.2 Events（Rust → 前端，命名空间固定）

- `stream:chunk` / `stream:done` / `stream:error`（token 流，带 session_id）
- `timeline:event`（步骤节点，M0 mock + M1 真实）
- `approval:request`（M0 仅占位频道，M1 接 F3）
- `audit:event`（审计实时投影）
- `mcp:status`（server 上下线/崩溃/重连）

所有事件 payload 与 command 共用同一份 Rust 类型定义，TS 侧由 specta 生成，禁止前端手写影子类型。

---

## 5. Design Token 清单（E2S1 落地为 `src/tokens/tokens.css`）

| 类别 | Token（示例名）                                                         | 值/阶                                    |
| ---- | ----------------------------------------------------------------------- | ---------------------------------------- |
| 背景 | `--color-bg-base / surface / elevated`                                  | 深色默认：zinc-950/900/800；浅色等质映射 |
| 边框 | `--color-border-subtle / strong`                                        | 明度差受控，面板与窗口明度差 ≤2 级       |
| 文本 | `--color-text-primary / secondary / tertiary / disabled`                | 对比度 ≥4.5:1                            |
| 强调 | `--color-accent-*`（indigo 500/600/700 + on-accent）                    | 单一强调色                               |
| 语义 | `--color-success / warning / danger / info`（各含 bg/fg/border 三角色） | 不单独承载信息，配图标/文字              |
| 间距 | `--space-0/1/2/3/4/6/8/12`                                              | 0/4/8/12/16/24/32/48px，4px 网格         |
| 字号 | `--font-size-xs/sm/base/lg/xl/2xl`                                      | 12/13/14/16/20/24；行高 1.5              |
| 字体 | `--font-sans / --font-mono`                                             | 系统无衬线 + 等宽                        |
| 圆角 | `--radius-sm/md/lg/full`                                                | 6/8/12/9999px                            |
| 阴影 | `--shadow-sm/md`                                                        | 弱投影，禁止重阴影                       |
| 层级 | `--z-dropdown/modal/overlay/toast/tooltip`                              | 固定枚举                                 |
| 动效 | `--motion-fast/base/slow` + `--ease-standard`                           | 150/200/250ms；reduced-motion 时归零     |
| 布局 | `--nav-width-collapsed/expanded`、面板 min-width                        | 56/220px                                 |

---

## 6. 目标目录结构

```
merak002/
├─ src/                          # React + TS 前端
│  ├─ app/                       # AppShell、路由、provider
│  ├─ components/ui/             # 五态基础组件
│  ├─ features/
│  │  ├─ sessions/  ├─ providers/  ├─ mcp/
│  │  ├─ settings/  ├─ timeline/   └─ shell/
│  ├─ tokens/tokens.css
│  └─ lib/ipc/                   # specta 生成类型 + 封装
├─ src-tauri/
│  ├─ src/
│  │  ├─ main.rs
│  │  ├─ ipc/                    # command 模块（按域分文件）
│  │  ├─ core/{config,storage,vault,audit,policy,eventbus}/
│  │  ├─ providers/              # trait + openai/anthropic/ollama
│  │  └─ mcp/
│  ├─ build.rs                   # 预留 gnu manifest 注入（§2.2）
│  ├─ tauri.conf.json
│  └─ Cargo.toml
├─ .toolchain/                   # PE 检查器、junction 脚本等
├─ docs/                         # ADR、风格指南、测试说明
└─ research/                     # 既有调研文档
```

---

## 7. 关键路径、并行面与里程碑门

- **关键路径**：E1S1→E1S2→E3S1→E3S3→E4S1→E4S4→E5S3→E5S5（端到端演示是最长链）。
- **并行面**：E2（外壳/token）全程不阻塞后端，可由第二人独立推进，在 E4S4/E5S4 前合流。
- **里程碑门**：
  1. **门 M0-A（第 2 周末）**：空窗口 + CI 全绿 + token 文档页（E1 全部 + E2S1）。
  2. **门 M0-B（第 4–5 周）**：单 provider 流式对话 + 会话持久化 + 审计可见（E3+E4）。
  3. **门 M0-C（第 7–8 周）**：MCP 端到端演示 + Windows 安装包 + DoD 六项全过。
- 每个门做一次 30 分钟 demo 走查，缺陷进 GitHub issue 并按 P0/P1 标记。

---

## 8. M0 风险登记

| 风险                                        | 等级 | 对策                                                                                         |
| ------------------------------------------- | ---- | -------------------------------------------------------------------------------------------- |
| windows-gnu manifest 崩溃（0xC0000139）复发 | 高   | 默认 MSVC；build.rs 预案与测试 env 开关写进 E1S5，不主动开 gnu target                        |
| rmcp / specta SDK 成熟度不足                | 中   | 各设 0.5d spike 门，备选手写 JSON-RPC / 手写 .d.ts，spike 失败当周转备选不恋战               |
| 包体积超预算（长期 ≤30MB）                  | 中   | M0 建体积基线表（每个 release 记录），Rust 依赖严格 feature 裁剪，sqlx 慎选 TLS/runtime 特性 |
| 工具调用链的审批占位在 M1 返工              | 低   | E3S7 策略模型与 E5S3 钩子按最终 F3 形态设计接口，M0 只缺真实拦截器                           |
| 单人力关键路径无缓冲                        | 中   | E2 先行并行化；spike 类故事超时即升级，不静默延期                                            |
| 测试 tempfile 命中 .git 误判                | 中   | §2.2 junction 方案文档化进 E1S5，CI 用固定 TEST_TMPDIR                                       |

---

## 9. 待确认与交接

- **OQ-10（阻塞日历排期）**：团队人数、角色（Rust/前端）、每周可投入工时；给出后把 38 PD 转成带日期的甘特计划与负责人分配。
- 其余未决 OQ（2/3/6/7/8/9）不阻塞 M0 开工；OQ-6 已按"只留 Ollama 兼容接口"的最小假设推进。
- 开工建议第一刀：E1S1 + E2S1 并行（仓库初始化与 token 无依赖），当天即可有可运行窗口与样式基线。

---

## 10. DSH 任务看板映射（2026-11-16 建卡）

全部 36 张卡片（5 Epic 父卡 + 29 Story 子卡，父子层级 depth 0/1）位于看板 **backlog** 列，不会自动执行；开工时由人工移 todo 后再 run。工作区 86e019b2-a036-4082-8e89-166ad6a96faa，标签统一含 `M0` + Epic 标签，关键路径 Story 额外带 `关键路径` 标签。

| Epic         | 父卡 ID                              | 子卡数 |
| ------------ | ------------------------------------ | ------ |
| E1 工程地基  | cb43ff9c-1566-4e05-b869-56f1c54ba8c7 | 6      |
| E2 外壳设计  | 413cedfc-cc22-4a23-8dea-503637f5491c | 7      |
| E3 Rust 核心 | df0e7562-f8fc-4c15-9fa7-54af388f7f4c | 7      |
| E4 Provider  | 5409e2a7-4f20-4d28-a7b3-a1b8ee5bbaf5 | 6      |
| E5 MCP       | 301c743a-1fce-41e5-a71b-05d7e0b46d23 | 5      |

每张 Story 子卡的执行 prompt 内含：前置依赖、分步实施、可验证验收（与本文第 3 节一致）、证据要求；spike 类（E3S1 specta、E3S3 选库、E5S1 rmcp）均带限时与备选方案，超时当周转备选不恋战。
