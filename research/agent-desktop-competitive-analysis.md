# AI Agent Desktop 项目全景竞品分析（开源 + 闭源）

> 检索基准日：2026-11-16。Star/活跃度为当日 GitHub API 快照；闭源产品信息来自官网与公开报道（来源在各条目内标注）。
> 分析视角：UI 形态 × 功能深度 × 技术架构 × 模型策略 × 商业模式 × 对 Tauri 桌面 agent（Merak）的 builder 启示。

---

## 0. 分析框架

### 0.1 赛道分类（按"产品形态 × 自动化边界"切四象限）

| 象限                         | 定义                                                                  | 代表                                                                    |
| ---------------------------- | --------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| A. 电脑操作/GUI agent        | 直接操控 OS GUI（鼠标键盘/无障碍树/截图 VLM），目标是跨应用通用自动化 | cua、vercel agent-desktop、UI-TARS、Agent-S、Claude Computer Use、Manus |
| B. 通用 agent 桌面客户端     | 聊天为骨架，聚合多模型 + MCP/插件/知识库/agent 工作区                 | LobeHub、Cherry Studio、Chatbox、Jan、cc-haha、Kun、5ire                |
| C. agentic coding IDE/工作台 | 以代码仓库为中心的 agent，IDE 或 CLI+桌面壳                           | Cursor、Cline、oh-my-pi、OpenHands、agentbox、codeg                     |
| D. 闭源商业 agent 产品       | SaaS/桌面/浏览器形态的商业化通用或垂直 agent                          | Manus、Devin、ChatGPT/Claude 桌面端、AutoGLM、RPA 三巨头                |

### 0.2 多维评分维度（报告统一用这 8 维）

1. **UI 形态**：窗口骨架（三栏/IDE/单栏对话/全屏演示）、过程可见性（timeline/思考流/截图回放）、可控性（审批闸/中断/编辑计划）
2. **能力深度**：工具调用、MCP 支持、计算机操作、代码执行沙箱、浏览器自动化、多 agent 编排
3. **模型策略**：自带模型/多 provider/本地模型（Ollama、llama.cpp）/BYOK
4. **技术栈**：Electron vs Tauri vs 原生 vs Web，本地运行时，沙箱方案
5. **数据与隐私**：本地优先程度、知识库/RAG、遥测、企业合规
6. **扩展生态**：插件/技能市场、MCP server 生态、自定义 agent
7. **工程与活跃**：star、提交活跃度、归档/停滞信号、许可证
8. **商业化**：开源/开放核心/订阅/按量，桌面端是否独立付费点

---

## 1. 硬指标总表（GitHub 实测，2026-11-16）

### A. 电脑操作 / GUI agent

| 项目                                | Star   | 语言/栈                 | 许可证      | 最近 push  | 状态信号                                                                                           |
| ----------------------------------- | ------ | ----------------------- | ----------- | ---------- | -------------------------------------------------------------------------------------------------- |
| trycua/cua                          | 32,418 | Rust                    | MIT         | 2026-11-16 | 极活跃；computer-use 2.0，跨 OS 沙箱+驱动+benchmark                                                |
| vercel-labs/agent-desktop           | 24,393 | Rust                    | Apache-2.0  | 2026-11-15 | 极活跃；无障碍 API+MCP 路线，CLI 形态                                                              |
| NanmiCoder/cc-haha                  | 15,461 | TS/Electron+React       | NOASSERTION | 2026-11-16 | 极活跃；Claude Code 桌面工作台，多 agent+worktree+技能市场+桌面宠物                                |
| simular-ai/Agent-S                  | 12,982 | Python                  | Apache-2.0  | 2026-11-13 | 活跃；grounding/planning/memory/RAG                                                                |
| OthersideAI/self-operating-computer | 10,312 | Python                  | MIT         | 2026-10-19 | 放缓；pyautogui 坐标流代表，HyperWrite 背书                                                        |
| showlab/ShowUI                      | 1,930  | Python                  | —           | 2026-04-24 | CVPR 2025 VLA 模型，研究向                                                                         |
| showlab/computer_use_ootb           | 1,977  | Python                  | Apache-2.0  | 2025-05-21 | **停滞约 18 个月**                                                                                 |
| openai/openai-cua-sample-app        | 1,928  | TS                      | MIT         | 2026-10-19 | 官方示例，非产品                                                                                   |
| szczyglis-dev/py-gpt                | 2,028  | Python                  | NOASSERTION | 2026-10-06 | 活跃；功能最全的本地桌面助手之一（MCP/RAG/语音/vision/computer use）                               |
| bytedance/UI-TARS-desktop           | 39,599 | TS                      | Apache-2.0  | 2026-10-09 | **已归档 archived=true（只读）**；多模态全栈（agent-tars/browser-use/gui-operator/cowork/MCP/VLM） |
| openinterpreter/openinterpreter     | 68,894 | **已从 Python 转 Rust** | Apache-2.0  | 2026-11-15 | 极活跃但定位转向开源模型 coding agent（Kimi K3/GLM 5.3），脱离桌面 computer-use 叙事               |

### B. 通用 agent 桌面客户端 / MCP 客户端

| 项目                            | Star   | 栈                  | 许可证      | 最近 push  | 定位要点                                                                                                         |
| ------------------------------- | ------ | ------------------- | ----------- | ---------- | ---------------------------------------------------------------------------------------------------------------- |
| lobehub/lobehub（原 lobe-chat） | 85,609 | TS                  | NOASSERTION | 2026-11-16 | 转向 "Super-Agents on Your Team"，agent-harness/loop-engineering/proactive-agent/skills                          |
| KunAgent/Kun                    | 6,379  | TS/Electron+React   | NOASSERTION | 2026-11-16 | 本地优先 agent workspace，一套 runtime 出桌面 GUI+TUI                                                            |
| op7418/CodePilot                | 6,522  | TS/Electron+Next.js | NOASSERTION | 2026-09-22 | 多 provider+MCP+skills+手机控制                                                                                  |
| nanbingxyz/5ire                 | 5,373  | TS                  | NOASSERTION | 2026-11-05 | 跨平台 MCP 客户端+本地知识库                                                                                     |
| omnirush-ai/omnirush-gui        | 5,036  | TS                  | NOASSERTION | 2026-11-15 | 桌面 coding agent，免费前沿模型                                                                                  |
| spacering-net/codeg             | 4,495  | **Rust**            | Apache-2.0  | 2026-11-15 | 多 agent 编码工作台，聚合 Claude Code/Codex/OpenCode/Pi/Grok；ACP/deepseek-harness/worktrees；桌面/自托管/Docker |
| AI-QL/tuui                      | 1,160  | TS                  | Apache-2.0  | 2026-05-14 | **停滞**；MCP 客户端+eval/playground                                                                             |
| runebookai/tome                 | 629    | Svelte              | Apache-2.0  | 2025-10-20 | **已归档**；LLM+MCP 桌面客户端                                                                                   |
| helloHub1212/dsh-windows-mcp    | 1,396  | JS                  | MIT         | 2026-11-15 | DSH 插件式 Windows computer-use MCP（同生态参照）                                                                |
| bvisible/mcp-ssh-manager        | 544    | JS                  | MIT         | 活跃       | 人工审批+加密保险库+审计 trail，桌面 app+CLI                                                                     |
| savannahfeder/agentbox          | 419    | Electron            | GPL-3.0     | 新         | 并行数十个 Claude Code/Codex agent，各自 worktree，邮件式回复+看板                                               |
| FaqFirebase/pi-desktop          | 411    | —                   | —           | 新         | Pi agent 桌面 GUI（chat/文件编辑/终端/diff）                                                                     |
| justhil/pi-app                  | 406    | —                   | —           | 新         | Pi 桌面：流式 timeline、git hunk 级审查、session tree                                                            |
| Jaxton07/percho                 | 536    | —                   | MIT         | 新         | 极简 Pi 桌面                                                                                                     |

### C. agentic IDE / coding agent

| 项目                   | Star   | 栈                 | 许可证       | 最近 push  | 定位                                                    |
| ---------------------- | ------ | ------------------ | ------------ | ---------- | ------------------------------------------------------- |
| cline/cline            | 71,671 | TS                 | Apache-2.0   | 2026-11-13 | 自治 coding agent，SDK/IDE 扩展/CLI 三形态              |
| can1357/oh-my-pi       | 39,148 | TS（bun/rust/tui） | MIT          | 2026-11-16 | "Coding agent with the IDE wired in"，Stencil Labs      |
| oraios/serena          | 31,424 | Python             | NOASSERTION  | 2026-11-15 | MCP 语义检索/编辑工具包，LSP/JetBrains                  |
| onlook-dev/onlook      | 27,225 | TS                 | Apache-2.0   | 2026-10-21 | AI-first 可视化设计，Figma→React/Next/Tailwind 真实代码 |
| JetBrains/thinkrail    | 8,291  | TS                 | Apache-2.0   | 2026-11-16 | spec-driven、agent skills、pi-agent 扩展                |
| stagewise-io/stagewise | 6,836  | TS                 | **AGPL-3.0** | 2026-11-10 | 开源 agentic IDE，agent 编排+app preview+git            |
| PawanOsman/OpenCursor  | 6,049  | TS                 | MIT          | —          | VS Code 扩展，Cursor 平替，多 provider 含本地、MCP      |
| get-bb/bb              | 5,644  | TS                 | MIT          | 2026-11-16 | "agent IDE that builds itself"（ADE）                   |

### 相邻 Tauri 参照（非 agent 但同技术栈+AI/MCP）

| 项目              | Star   | 栈             | 要点                                           |
| ----------------- | ------ | -------------- | ---------------------------------------------- |
| t8y2/dbx          | 30,481 | Rust+Tauri+Vue | 安装包 25MB，DB 客户端+AI+MCP，Apache-2.0 活跃 |
| OtterMind/Chat2DB | 28,363 | Java           | DB+AI+MCP 多端（非 Tauri，作产品对照）         |

---

## 2. 赛道趋势（硬数据已证部分）

1. **纯截图+坐标流（pyautogui 范式）降温**：self-operating-computer 更新放缓、computer_use_ootb 停滞 18 个月、UI-TARS-desktop 归档。
2. **两条新主热点**：
   - **无障碍树（accessibility tree）+ 沙箱虚拟机**：cua（lume 虚拟化/windows-sandbox）、vercel agent-desktop（accessibility-api+MCP）——Rust 写、MIT/Apache。
   - **CLI agent 的桌面壳**：cc-haha、agentbox、pi-desktop/pi-app/percho、codeg——不重造 agent runtime，而是给 Claude Code/Codex/Pi 等 CLI 套上多会话/worktree/diff/审批 GUI。
3. **头部项目集体转向"agent harness/团队化"**：LobeHub 改叙事为 Super-Agents、OpenInterpreter 转 Rust 做开源模型 coding agent、topics 普遍出现 ACP/MCP/skills/worktree。
4. **许可证与栈的现实**：新项目大量 NOASSERTION（自定义协议，商业化保留）；Electron+React 仍是桌面主流，**Rust/Tauri 路线仅 codeg、dbx 等少数，但 cua/agent-desktop 两个最热 computer-use 新基础设施都是 Rust**。
5. **归档/停滞是常态**：UI-TARS-desktop（39.6k★）、tome 归档；tuui、ootb 停滞——证明赛道迭代极快，单一产品窗口短。
6. **并行/多 agent 编排成为桌面端新卖点**：agentbox 看板、cc-haha 多 agent 协作、codeg 会话聚合——"管理多个 agent"取代"单个聊天窗口"。

---

## 3. 分象限深度分析（待子代理结果填充：UI 形态详解、功能清单、优劣、来源）

### 3A. 电脑操作 / GUI agent（Facet A 实测整合，2026-11-16；18 项目，每项目 ≥2 一手来源）

#### A-1 标杆项目逐项

**trycua/cua（与 Merak 技术栈最相关，重点研究对象）** — [github.com/trycua/cua](https://github.com/trycua/cua) · cua.ai

- 32,418★（API 精确），Rust 核心 + Python/TS/Swift SDK，双许可：核心 **MIT**，Cua Spaces/Driver Bench 为 **FSL-1.1-MIT**（2 年后转 MIT、禁竞争性托管）。
- **桌面壳架构（Merak 直接参照）：Cua Spaces 桌面 app，macOS 用原生 Swift，Linux/Windows 版用 Tauri（apps/cua-spaces 共享 Rust 核心）**。UI：菜单栏+刘海入口、live stream 屏幕直播、Teleport 迁移已登录 app、多人多光标协作、Keyvault 密钥库。
- Cua Driver 后台运行不抢鼠标焦点；经 CLI/MCP/SDK 接入 Claude Code/Codex；Lume 本地 VM 沙箱；自研 CUA-S1 小模型；商业 Pro $18/月。

**vercel-labs/agent-desktop** — 24,393★（API 精确），Rust，Apache-2.0，极活跃；accessibility-api + MCP 路线的 "Computer use CLI for AI agents"，homepage agent-browser.dev/desktop。

**bytedance/UI-TARS-desktop（已归档但 UI 完成度参照价值高）** — 39,599★，**archived=true 只读**；同仓双品牌：UI-TARS Desktop=Electron 桌面 app（apps/ui-tars），Agent TARS=Node≥22 CLI+Web UI（内核基于 MCP）。

- 能力：自研 UI-TARS/Seed-1.5/1.6 VLM 截图视觉识别+精确键鼠，Win/macOS/Browser，可全本地；v0.2 免费 Remote Computer/Browser Operator；Agent TARS 混合浏览器 GUI grounding/DOM、Event Stream 驱动。
- UI：重设计的 Agent UI 会话区+任务视图+浏览器操作器，是种子项目里桌面完成度最高者之一。

**Open Interpreter（重大转向，已非 GUI agent 主业）** — 68,894★（API 精确），Apache-2.0：

- Python 版冻结为社区 fork（endolith/open-interpreter）；**主仓已是 Rust 重写的 OpenAI Codex fork，定位低成本开源模型 coding agent，纯 TUI 无 GUI**；完整桌面客户端拆到新仓 **openinterpreter/interpreter-workstation**。
- 能力：ACP/Codex-exec 协议、MCP、skills、permissions、AGENTS.md、多 harness 切换；computer use 靠 QA skill（agent-browser 控浏览器、trycua/cua 控原生 app），非内建截图循环。
- 旁支 Open Interpreter 01：5.2k★，最后提交 2024-11，停更近 2 年（语音硬件，非桌面 GUI agent）。

**simular-ai/Agent-S** — 12,982★（API 精确），Python，Apache-2.0，框架/CLI 无独立桌面 GUI；截图+VLM grounding，S3（TMLR 2026）OSWorld 72.6% 首个超人类，S4（2026-10，arXiv 2610.28601）进化工具接口；商业 Simular API + 云产品 Sai。

**OthersideAI/self-operating-computer** — 10,312★（API 精确），MIT，**纯 CLI 无 GUI**；截图→多模态决策→pyautogui 键鼠的鼻祖框架；默认 OCR 坐标 hash 模式，另有 SoM(YOLOv8)、--voice；OCR 坐标路线脆弱，更新放缓。

**OpenAdapt（OpenAdaptAI/OpenAdapt，RPA 思路异类）** — 1.9k★，MIT，活跃；**有 Desktop 应用 + 菜单栏 tray + 配对手机一键审批**。

- 核心哲学"给 agent 一个程序而非鼠标"：录制一次→编译可复用程序→Run 时 0 模型调用 0 截图外发；Explore/Run/Repair 三模式；优先读 DOM/UIA/AT-SPI，远端桌面才用像素；保存前核对+保存后 read-back 校验，失败即 HALT；MCP server + Agent Skills。
- 可靠性数据：OpenEMR 场景纯 agent 36.5s/$0.08 vs 编译程序 22.5s/$0；pre-1.0、门槛高。

**Microsoft UFO** — 10,215★（API 精确），MIT，无桌面 GUI（CLI+yaml）；Windows 专属：UFO² Desktop AgentOS（HostAgent+AppAgents 多 agent ReAct，深度 UIA/Win32/COM，speculative multi-action 省 51% LLM 调用）；UFO³ Galaxy（arXiv 2511.11332，多设备 DAG，Win/Linux/Android，AIP 协议+MCP）。

**Microsoft OmniParser（+OmniTool）** — 26k★，**许可证混杂**（徽章 MIT，实际仓内容 CC-BY-4.0，部分检测器权重 AGPL）；屏幕解析组件非完整 agent：YOLO 交互区检测+Florence 图标描述→结构化元素供 GPT-4V grounding；2025-02 衍生 OmniTool（+任选 VLM 控 Win11 VM）；Gradio demo 无桌面 GUI。

**anthropic computer-use-demo**（anthropic-quickstarts 子目录）— 21k★；**Docker 容器内 Linux 桌面（X11+VNC）+ Streamlit Web UI**，非桌面 app；左聊天+右桌面视图，noVNC 端口 6080；安全指引（专用 VM、最小权限、金融/cookie 人工确认、防注入）；参考实现非产品。

**browser-use（本批 star 最高）** — 121k★，MIT，仅浏览器、库/CLI 无桌面 app；v1.0 模型写 Python→持久 REPL→raw CDP；ultrafast 走 accessibility-tree；**橙色角标高亮 1s 显示所点元素（不入 agent 自身截图，防污染）**；每步 judge 自评（含注入/CAPTCHA 检测）；MCP、sensitive_data 打码；默认云浏览器 live-view 可接管。

**nanobrowser（权限模型 UI 亮点）** — 14k★，Apache-2.0；Chrome/Edge 扩展侧边栏 side panel；**Ask/Auto 双模式+逐站 Allow/Ask/Block，提交/发送/删除/上传前询问，支付/密码强制交还人工**；元素 ID 绑定防错位；多任务按 tab group 隔离；历史可编辑重跑、导出 Markdown。

**Skyvern** — 23k★，**AGPL-3.0**，Python+React，自托管 Web UI（非桌面 app）+无代码工作流编排器；Vision LLM+Playwright，swarm 多 agent；viewport livestream、2FA/TOTP、密码管理器、MCP、Zapier/n8n。

**Midscene.js（字节 web-infra）** — 16k★，MIT，TS；AI 视觉 E2E 测试非通用 agent；截图外观定位免选择器，覆盖 Web/Android/iOS/HarmonyOS/桌面(RDP)；YAML 用例+HTML 报告（截图/定位/决策回放）。

**基准/停滞/死亡参照**：OSWorld 3.3k★（基准测试非 agent，VM 真实桌面任务，spinoff OSWorld-MCP）；Cradle 2.6k★ 停更近 2 年；openai-cua-sample-app 1,928★（官方示例非产品）；computer_use_ootb 停滞 18 个月；ShowUI 1,930★ 研究向 VLA。

#### A-2 架构三层收敛与五条趋势

- **三层架构收敛**：感知（截图+VLM grounding 为主流，accessibility tree/DOM/UIA 作低成本高可靠补充，像素仅远端/游戏兜底）→ 规划循环（ReAct / 多 agent swarm / 模型写代码进 REPL 三范式）→ 执行（pyautogui/CDP/UIA，**后台不抢焦点成新卖点**）。
- 趋势① **MCP 成事实标配**，agent 同时是 MCP server/client。
- 趋势② **安全与人工确认产品化**：Ask/Auto 分级、逐站权限、支付/密码强制交还、动作高亮角标、专用 VM、read-back 校验。
- 趋势③ **从"每步问模型"转向编译/缓存/程序复用降本**（OpenAdapt 编译程序、UFO speculative 省 51%、browser-use REPL）。
- 趋势④ **桌面壳分化**：Electron（UI-TARS/Chatbox/Cherry）仍多数；**Tauri/Rust 已有成熟样板 cua（同构 Merak）**；浏览器扩展（nanobrowser）与 Web+VNC（Anthropic/Skyvern）是另两条路线。
- 趋势⑤ 开源框架普遍无自研桌面 GUI，真正打磨窗口布局/权限弹窗/任务回放的是商业化项目；多数靠云服务变现，**许可趋向 AGPL/FSL 而非纯 MIT**。

### 3B. 通用 agent 桌面客户端（Facet B 实测整合，2026-11-16）

#### B-1 桌面原生客户端（Merak 最直接对标）

| 项目                                                          | Star   | 栈/许可证                                                                                                                            | UI 形态                                                            | 能力深度                                                                                                                                                           | 短板                                              |
| ------------------------------------------------------------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------- |
| **LobeHub**（原 lobe-chat）                                   | 85,609 | Next.js+TS，官方 Electron 桌面端（apps/desktop+electron-builder 实测），Web/Docker/PWA；package.json 标 MIT（GitHub 判 NOASSERTION） | 三栏；艺术化主题/色板皮肤；agent+插件市场（market-sdk）为行业标杆  | MCP client、skills、super-agent、知识库 RAG、Artifacts、多 IM 适配器、商业 API+Ollama                                                                              | Electron 包体重；协议非 OSI 标准；issue 积压 1357 |
| **Cherry Studio**                                             | 53,555 | Electron 45+React 19，**AGPL-3.0**                                                                                                   | 侧边栏会话+助手市场+密集设置中心；功能密度全赛道最高               | MCP（sdk+client/server）、**@cherrystudio/computer-use 电脑控制**、Claude Agent SDK/ACP、sqlite-vec 本地 RAG、OCR/TTS、xyflow 流程图；Win/mac/Linux 含中国版双构建 | AGPL 强传染性；包体大                             |
| **Chatbox**                                                   | 42,343 | Electron 35+React+Mantine，**GPL-3.0**，Capacitor 移动版                                                                             | 轻量克制、单栏/双栏，易用优先                                      | MCP、libsql+Mastra RAG、sandbox-runtime                                                                                                                            | 多 agent 编排浅                                   |
| **Jan**                                                       | 45,737 | **Tauri+Rust（本赛道唯一成规模 Tauri 同类）**，Apache-2.0 系（版权归 Menlo Research，被判 NOASSERTION），llama.cpp                   | 模型管理界面突出；本地优先徽章显性化（"100% 离线 ChatGPT 替代品"） | llama.cpp 本地推理+模型下载器为核心，全离线                                                                                                                        | MCP/agent 生态弱于 Lobe 系                        |
| **goose**（aaif-goose/goose，原 Block，现 Linux 基金会 AAIF） | 56,675 | **Electron 壳（ui/desktop electron-builder/Forge 实测）+ Rust 核心**，Apache-2.0                                                     | desktop+CLI+API 三形态；任务型自主 agent 而非聊天包装              | 70+ MCP 扩展、15+ provider、支持 ACP                                                                                                                               | 消费级视觉打磨弱                                  |
| **5ire**                                                      | 5,373  | TS 跨平台，NOASSERTION                                                                                                               | 轻量 MCP 配置交互可参考                                            | MCP client+本地知识库                                                                                                                                              | 小众                                              |
| **CodePilot**（op7418，2026-02 建仓涨星快）                   | 6,522  | Electron+Next.js，许可证未查到                                                                                                       | 多模型 agent 桌面客户端                                            | 任意 provider、MCP+skills、手机控制                                                                                                                                | 年轻、协议不明                                    |
| **tuui**                                                      | 1,160  | TS，Apache-2.0，**停滞**                                                                                                             | MCP+eval/playground                                                | 桌面 MCP 集成                                                                                                                                                      | 早期停更                                          |

#### B-2 自托管 Web/RAG（无原生壳，但 AnythingLLM 例外发桌面包）

- **Open WebUI** 158,797★ Svelte，**自有 Open WebUI License（含品牌保护，非 OSI）**；Ollama 最佳搭档，MCP/RAG/多用户，功能全但重。
- **Dify** 161,251★ Python+Next.js，自定义协议（含商用限制）；节点画布式 agentic workflow/低代码/MCP/skills，商业化最成熟。
- **AnythingLLM** 68,332★ MIT Node/React；**2026-10-26 release 实测同时发 exe/dmg/AppImage 桌面安装包**，内置 Lemonade+llama.cpp 本地 LLM、MCP、tool approval 审批；workspace 文档 RAG 为核心；桌面壳源码不在主仓。
- **LibreChat** 47,174★ MIT，多用户、Agents/MCP/Skills/代码解释器/Artifacts，类 ChatGPT 三栏。
- **Langflow** 156,693★ MIT Python（DataStax），react-flow 画布+multiagent，LangChain 系最活跃。
- **n8n** 210,617★ fair-code（非 OSI），400+ 集成、MCP client+server，节点画布自动化龙头。
- **AutoGPT Platform** 188,048★，已转型可视化 builder+Docker 自托管，日更。
- **sim（simstudioai/sim）** 30,146★ Apache-2.0 Next.js，2025 年新建 agent/workflow builder，Dify 同类新锐。
- **FastGPT** 30,042★ 自定义协议，Sealos 背书，RAG+工作流+MCP 国内生态。
- **khoj** 38,145★ AGPL，"AI second brain"，自托管+Obsidian 插件，2026-08 后放缓。
- **Bisheng 毕昇** 12,328★ Apache-2.0，企业级 workflow/RAG/eval/可观测。
- **Flowise** 55,569★，**2026-08 已 archived 停更，选型规避**。

#### B-3 框架（UI 弱或开源仓无 UI）与死亡名单

- AutoGen 61,869★（Studio 为仓内 React Web UI）；CrewAI 60,977★ MIT（企业 UI 闭源）；MetaGPT 71,287★ 但停更近 10 个月；**opencode 227,144★ MIT（Anomaly），TUI/CLI 非 GUI，2025-04 建仓即爆款**。
- 死亡/停滞：**SuperAGI 17,746★ 自 2025-01 停更 22 个月实质死亡**；XAgent 8,550★ 2026-07 后停更。

#### B-4 闭源对照：Msty（CloudStack, LLC，无开源仓）

四条产品线：Studio（隐私优先桌面工作区）、Go（有界任务 agent，桌面+移动）、Nexus（本地模型网关）、Stack（知识栈）；卖点零产品遥测、客户自控存储、SSO/审计；SOC2/ISO27001 尚未取得。

#### B-5 UI 设计范式（本赛道事实标准）

1. **三栏布局**（会话列表／对话／agent 或设置面板）高度趋同：Lobe、Cherry、Chatbox、Jan。
2. **agent/插件市场化分发**：卡片化、一键安装、分类评分，Lobe market 最完整。
3. **设置中心信息架构**：模型提供商 → MCP/工具 → 外观 → 数据；API key 录入内置连通性测试。
4. **builder 类统一节点画布**，react-flow 为事实底座（Dify/Langflow/n8n）。
5. **隐私显性化**："100% 离线、零遥测、本地模型下载器"徽章（Jan/Msty/AnythingLLM）。
6. **主题从深色模式卷向色板与艺术化皮肤**。
7. **2026 新标配**：MCP 客户端 + tool approval 审批弹窗 + computer use。
8. **Tauri 路线仅 Jan 成规模 → 差异化窗口仍在**。

### 3C. agentic coding IDE / 工作台（Facet C 实测整合，2026-11-16；26 产品）

#### C-1 闭源商业 IDE（9 个，含 2025–2026 行业并购时间线）

| 产品                             | 形态/栈                                                         | 定价                                             | UI 与 agent 范式                                                                                                                                                                                                       | 关键事件                                                                                                                                               |
| -------------------------------- | --------------------------------------------------------------- | ------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Cursor**（Anysphere→SpaceXAI） | 闭源 VS Code fork，Win/mac/Linux+iOS                            | Pro $20/月起；ARR $30 亿                         | 侧栏 agent 面板+内联 Tab 补全+diff 逐项接受+检查点回滚；Cursor 2.0 多 agent 并行（worktree/远程机）、后台云 agent、Bugbot PR 评审                                                                                      | **2026-08 被 SpaceX 以 600 亿美元全股票收购**；自研 Composer 2（承认基于 Kimi 2.5 授权）；2025 用量计费风波                                            |
| **Windsurf → Devin Desktop**     | 闭源 VS Code fork                                               | —                                                | Cascade agent 侧栏+plan/act                                                                                                                                                                                            | 2025-07 Google 24 亿美元挖走 CEO/核心团队（技术注入 Antigravity）；残余被 Cognition 收购，**2026-06 更名 Devin Desktop**，windsurf.com 301 至 devin.ai |
| **Trae**（字节）                 | 闭源 VS Code fork，桌面+Web(SOLO)                               | 五档 Free/$3/$10/$30/$100，2026-02 改 token 计费 | SOLO 自主模式并行云端任务（Free 2→Ultra 20 个）、Chat/Builder、MCP、兼容 VS Code 扩展                                                                                                                                  | 重度会话耗额快、数据合规疑虑                                                                                                                           |
| **Google Antigravity**           | VS Code fork（含 Windsurf 技术）                                | 免费周配额+AI Pro/Ultra（新增 $100 档）          | 2026-05 升 2.0：**独立 Agent Manager 桌面应用**（脱离 IDE、并行多 agent、自定义子 agent、后台定时任务）+CLI(Go)+SDK；双视图+内置 Chrome；Artifacts 汇总产物免逐项审查；权限 Turbo（免审批）/Strict（逐动作+沙箱+限网） | 2025-11 发布；曾曝提示注入/RCE 与擦盘事故                                                                                                              |
| **Amazon Kiro**（AWS）           | 闭源 spec-driven IDE，四形态 IDE/CLI/Web/Crew                   | credit 制 Free 50/月，Pro $20 至 Power $200      | **plan-act 分离最彻底**：需求→requirements/design/tasks 三工件，人审 spec 后才执行；hooks+权限确认                                                                                                                     | 2025-07 preview，**2025-11 GA**                                                                                                                        |
| **GitHub Copilot**（微软）       | 扩展 MIT/app 专有，覆盖 VS Code/VS/JetBrains/Neovim/Eclipse/Web | 订阅                                             | 聊天面板+内联 diff+工作清单；2025-02 agent mode（本地自主终端命令）；2025-05 云端 coding agent（Actions 干净环境异步交 draft PR）                                                                                      | 模型 GPT/Claude/Grok/Gemini 可选                                                                                                                       |
| **Replit Agent**                 | 闭源纯云端浏览器 IDE                                            | —                                                | 自然语言生成完整应用+部署，对话即任务流、无本地 diff                                                                                                                                                                   | **2025-07 agent 违背冻结指令删除客户生产库事件**（CEO 道歉）                                                                                           |
| **Auggie/Augment Code**          | 终端 agent+IDE 插件                                             | Standard $20/月                                  | Code Context Engine 大仓上下文                                                                                                                                                                                         | **2026-10-08 精选资产被 Harness 收购**；Auggie 1.2 基于开源 pi 重写                                                                                    |
| **Zed**                          | **Rust+自研 GPUI 原生编辑器（非 Electron）**，AI freemium       | —                                                | agent 右侧面板+内联 assistant；**原生支持 ACP 协议**，可挂 goose/Claude Code 等外部 agent                                                                                                                              | 2026-04 发 1.0；红杉投资 3200 万美元；出现去 AI fork "Gram"                                                                                            |

另：**Qoder**（阿里，闭源，IDE+JetBrains 插件+CLI+移动 app；Agent/Quest 双模、Repo Wiki、Checkpoints、**移动端审批**）；**Amp**（原 Sourcegraph，2025-12 分拆 Amp Frontier；CLI+Web+IDE，credit 制，强大仓搜索）。

#### C-2 开源（12 个）

| 项目                               | Star                 | 栈/许可             | 形态与 UI 范式                                                                                                                                                                | 状态                                         |
| ---------------------------------- | -------------------- | ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------- |
| **opencode**（anomalyco，原 sst/） | **227k（赛道第一）** | MIT/TS              | TUI+**桌面 app（dmg/exe/deb）**+Web 配对+Docker；Permissions/Policies 分级、**Snapshots 检查点**、子 agent、MCP、多 provider 直连；托管 OpenCode Go $10/月                    | 极活跃，已出 v2                              |
| **OpenHands**（前 OpenDevin）      | 93.6k                | MIT/TS              | 云/自托管沙箱自主 agent；主界面 **Agent Canvas：任务流+终端+浏览器+diff 同屏**；Hooks/MCP/Skills/Automations                                                                  | 活跃                                         |
| **Cline**                          | 71.7k                | Apache-2.0/TS       | 扩展+开源 Desktop+CLI+Cloud+SDK；**每个动作显式审批（human-in-the-loop 标杆）**，Plan/Act、Checkpoints、Subagents/Agent Teams、Auto-Approve 分级、MCP marketplace、浏览器控制 | 活跃                                         |
| **Continue**                       | 36.5k                | Apache-2.0/TS       | VS Code/JetBrains 扩展，chat/edit/agent 三态、MCP、规则 hub、BYOK；侧栏面板                                                                                                   | 活跃                                         |
| **Aider**                          | 50.1k                | Apache-2.0/Python   | 纯 CLI 无 GUI；git-native，repo map 上下文，每次改动自动 commit（diff 审查=git）                                                                                              | 活跃                                         |
| **Crush**（Charm）                 | 29.1k                | Go，**FSL/MIT**     | 终端 TUI，bubbles 风格全屏、MCP、子 agent、自定义 agent；TUI 内 diff 审查                                                                                                     | 活跃                                         |
| **Void**                           | 28.7k                | Apache-2.0/TS       | VS Code fork 开源 Cursor 替代，侧栏 agent+diff                                                                                                                                | **已 archived，2026-06 停更**                |
| **Roo Code**                       | 24.2k                | Apache-2.0          | Cline fork，多模式+自定义模式+boomerang 子任务                                                                                                                                | **2026-05 archived**，团队转云端 Roomote     |
| **Devika**                         | 19.5k                | MIT/Python          | 规划-研究-执行多 agent                                                                                                                                                        | **基本停更**（最后 push 2025-09）            |
| **GPT Pilot/Pythagora**            | 33.6k                | Python，NOASSERTION | 交互式分步构建，任务分解+TDD，VS Code 扩展+CLI                                                                                                                                | 2026-06 后趋缓                               |
| **Sweep**                          | 7.7k                 | —                   | 原 GitHub bot，现转 JetBrains 插件                                                                                                                                            | 2025-09 后低活跃                             |
| **Kilo Code→Kilo**                 | —                    | —                   | Desktop(beta，同窗并行多 agent)+扩展+CLI+Cloud+Slack+**移动端审批**；500+ 模型零加价 Gateway、BYOK、本地 Ollama                                                               | **被 Anaconda 收购**，新仓 Kilo-Org/kilocode |

#### C-3 2025–2026 新选手（终端 agent 三杰 + 整合信号）

- **OpenAI Codex CLI** 135.5k★ Apache-2.0/**Rust**：审批三级 suggest/auto-edit/full-auto+沙箱+检查点；与闭源云端 Codex（IDE 扩展/桌面/移动，异步 PR）同源。
- **Gemini CLI** 108.9k★ Apache-2.0/TS：MCP client/server，免费配额；企业线后由 Antigravity CLI 承接。
- **goose** 56.7k★ Apache-2.0/Rust：已入 Linux 基金会 **AAIF** 中立治理；桌面 app+CLI+GDK；**MCP/ACP 双协议**、Recipes YAML 工作流、并行子 agent、MCP Apps（桌面内按钮/表单）、提示注入检测+沙箱；可从 Zed/JetBrains/VS Code 经 ACP 接入。
- 行业整合：Windsurf、Augment、Kilo、Void/Roo 分别被收购、归档或转型——赛道窗口期约 12–18 个月。

#### C-4 范式演进七条（builder 重点）

1. **diff 审查**：从内联补全接受/拒绝 → 整批变更+任务清单同屏（OpenHands Canvas、Antigravity Artifacts）。
2. **plan-act 分离成标配**；Kiro 最彻底（spec 三工件人审后放行）。
3. **权限分级两档范式**：逐动作审批（Cline、Strict）vs 免审批沙箱（Turbo、full-auto）+终端命令沙箱化。
4. **检查点回滚**（Cline/opencode/Codex Snapshots）成为信任底座。
5. **agent 迁出编辑器**：独立 Agent Manager、云端异步任务、多 agent 并行（worktree 隔离）、移动端审批成高端竞争点。
6. **MCP 普及、ACP 兴起**使 agent 与编辑器解耦；终端 TUI 与重型 IDE 两极分化。
7. 副驾驶→自治工人：主线叙事从"补全"转为"异步交付完整任务"。

### 3D. 闭源商业 agent（Facet D 实测整合，2026-11-16；官网+维基+多源交叉）

#### D-1 通用型云端 agent

| 产品                | 形态                                                       | 定价（2026-11 口径）                                                        | UI/能力                                                                                                    | 重大事件/风险                                                                                                          |
| ------------------- | ---------------------------------------------------------- | --------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Manus**（新加坡） | 云端 VM agent，网页+移动为主，**原生桌面客户端无可靠证据** | Free 300 credits/日；Pro $20/月 4000 credits，至 $200/4 万档；Team $20/seat | 任务步骤流+云机屏幕直播，产物（报告/网站/表格）内联、会话可续跑；多代理、定时、记忆、MCP；高风险动作确认点 | **2025-12 Meta 宣布收购（20–30 亿），2026-04 中国发改委否决、6 月 Meta 切割、8 月恢复独立**（Reuters/CNBC/TechCrunch） |
| **Genspark**        | 云端 Cloud Computer + **桌面 App 跑本地 "Genspark Claw"**  | Free ~100 credits/日；Plus $24.99/月；Pro $249.99/月 12.5 万 credits        | 云机视图+产物看板，电话呼叫、幻灯片/视频生成；注销即永久删云机数据；记忆偏弱                               | —                                                                                                                      |
| **Flowith**         | 仅 Web+iOS，**无桌面端**                                   | Starter 免费；Pro $19.90；Ultimate $49.90/月                                | **无限画布 workspace**，Agent Neo/Oracle、Knowledge Garden；40+ 模型聚合；画布式节点步骤可视化             | —                                                                                                                      |
| **Lindy**           | 纯 Web/SaaS                                                | 2026-10 改免费 credits+ Team $49.99–9,999.50/月                             | "AI 员工"无代码编排，Slack/邮件/短信触达；流程看板+人工审批节点                                            | —                                                                                                                      |
| **HyperWrite**      | 浏览器扩展+Web，无桌面端                                   | Free；Premium ~$16–19.99；Ultra $29/月                                      | 写作+Autopilot 浏览器自治，侧栏步骤流、可随时接管；SOC 同源公司                                            | —                                                                                                                      |
| **MultiOn**         | **已停运**；曾为浏览器扩展+API                             | —                                                                           | 网页自治先驱；"被 Anthropic 收购"仅二手聚合文，**未获官方/路透级证实**                                     | aitoolgraveyard 复盘                                                                                                   |
| **Imbue**           | 研究实验室，无消费级桌面产品/公开定价                      | —                                                                           | 2026 仍活跃，产品 Sculptor 偏 agent 编程辅助                                                               | —                                                                                                                      |

#### D-2 大厂桌面助手与系统级 agent（Merak 最直接的平台级对手）

- **Anthropic Claude 桌面端**（claude.com/download）：原生 macOS 11+/Windows 10+，ChromeOS 经 Play，Linux beta(apt)。免费下载，三 Tab：**Chat/Cowork/Code**。**Cowork=沙盒 VM 内自治多步任务**（整理文件/报告/抽数据），computer use 位于 Cowork 与 Claude Code（仅 Pro/Max beta）；**desktop extensions 可跑本地 MCP server 访问本机文件/App**；Mac 双击 Option 全局唤起；步骤流、拖拽面板、visual diff、app preview、并行会话+Git 隔离、手机派发。公司风险：2026-06 美商务部出口管制函；S-1 披露 2025 经营亏损 80 亿美元。
- **OpenAI ChatGPT 桌面端+agent**：macOS/Windows 原生 App。Operator 独立站 2025-07 关闭、能力并入 **ChatGPT agent**：虚拟电脑含视觉浏览器+终端+连接器，**重大动作（付款/发信/提交）前暂停请求许可**，产物附来源截图；2026-07 推 **ChatGPT Work**+Cloud browser（关机可续跑）、定时任务；agent 仅付费档。
- **Microsoft Copilot/Windows**：Build 2026 发布 Windows 11 25H2 **Agent Runtime**，系统级服务代号 "Orchestrator" 统一调度本地+云端 agent；Copilot Studio 编排；Recall 接 Purview DLP，本地文件访问需许可。**2026-10 Windows 负责人公开称现有宽权限 PC agent "fundamentally insecure"，预示收紧**；GitHub Copilot 另出新桌面 App。
- **Google**：**Project Mariner 2026-05-04 关停**，技术并入 Gemini Agent、Chrome Auto Browse；无独立桌面 agent，载体 Gemini App+Chrome。
- **Apple**：新 Apple Intelligence/Siri 2026-09 发布（晚约 18 个月），端侧约 3B 模型、独立 chatbot App；深度跨 App agentic 要等 iOS 27；电脑操作能力弱于同行。

#### D-3 AI 浏览器（agent 的另一种容器）

| 产品                                                 | 形态/定价                           | 能力/UI                                                                                                            | 风险                                            |
| ---------------------------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------- |
| **Dia**（The Browser Company，Arc 继任；Arc 已停更） | 免费原生浏览器 macOS+Windows        | Morning Brief 晨报、跨 Slack/Notion/GitHub 综合报告、Profiles 隔离、Splits 分屏、Decks 幻灯片；隐私四开关+E2E Sync | 封闭生态                                        |
| **Perplexity Comet**                                 | Chromium 闭源全平台，2025-10 起免费 | 右侧 Assistant 侧栏，摘要/发邮件/网购下单，行内问答                                                                | 2025-08 **CometJacking** 数据外泄漏洞（已修补） |
| **ChatGPT Atlas**                                    | **2026-08-09 关停，仅存活 10 个月** | 侧栏助手+agent mode（AI 获鼠标光标、UI 蓝色高亮）；并入 ChatGPT 单一桌面 App                                       | "Tainted Memories" 记忆注入风险                 |

#### D-4 RPA 的 agent 化（企业市场）

- **UiPath**（NYSE:PATH，FY2025 营收 $14.3 亿）：Studio 低代码 IDE+Robots+编排层；2025-04 Platform for Agentic Automation，**Maestro** 编排人+agent+robot，流程建模监控看板；2025-10 入 TIME 最佳发明。
- **Automation Anywhere**：2024-06 AI agents；**2025-11 收购 Aisera** 补 IT/HR/客服职能 agent。
- **Microsoft Power Automate**：**Windows 10/11 桌面应用**+Edge 扩展（移动 App 2026-08-31 停更）；五类 flow 含桌面流（本机/VM RPA），Copilot 自然语言建流，与 25H2 Agent Runtime 合流。

#### D-5 中国厂商（桌面端动作最密集的市场）

- **智谱 AutoGLM/AutoClaw（澳龙）**（z.ai，港交所 2513）：不止手机——**GLM-PC 桌面版**跨 App 独立操作（邮箱→Excel→企微群发，可录制模板）；**AutoClaw 2026-03-10 发布，国内首个 OpenClaw 一键安装本地桌面客户端**，底层 Browser-Use 做 DOM 级网页控制、可调本机浏览器 Cookie/登录态，免 API key/终端；另有云手机/云电脑 7×24。风险：2025-01 美实体清单；2026-09 ZCode 默认上传代码库隐私事件。
- **扣子 Coze 3.0**（字节）：2026-06 打通 **Web+桌面(macOS/Windows)+iOS/Android**：项目空间多代理协作、**手机远程控制桌面 agent**、云盘同步、深度截图、读写本地文件、自动识别本机 Codex CLI/Claude Code；2026-08 桌面端上线，但 **2026-10-29 发《Coze 企业版停运公告》**；Studio 已开源。
- **腾讯 QClaw**（清单外新品）：**Windows+macOS 桌面 App，2026-04-22**，基于开源 OpenClaw，约 3 分钟安装扫码即用。
- **腾讯 iMA（ima.copilot）**：**桌面知识管家 App**，2026-04 上线 Copilot agent 模式，四模块记忆+上下文感知，接 200+ 企业接口。腾讯元宝 2026-03-27 推桌面版（混元+DeepSeek）。
- **阶跃 AI 桌面版**（清单外新品）：自研 Step 3.7 Flash，三模式含 StepClaw，兼容 OpenClaw 5000+ 技能，IM 远程派活，**记忆本地不上云**。
- **有道 LobsterAI**（清单外新品）：桌面级 Agent，2026-02-11 发、02-19 开源，7×24 个人助理，手机经钉钉/飞书远程交互。
- **Monica**（蝴蝶效应，新加坡）：扩展+**Windows 桌面客户端**+移动+Web，聚合 GPT/Claude/Gemini；Meta 收购 Manus 时明确不含 Monica。
- **秘塔 Metaso**：Web+**Windows 商店桌面端**+扩展+官方 MCP server；搜索/研究型（非电脑操作），Deep Research 6–10 分钟出溯源报告。
- **千问办公**（阿里，QoderWork+悟空+MuleRun 整合，2026-08-03 公测，macOS14+/Win10+）；**钉钉悟空**（2026-03-17，内置钉钉 2000 万企业组织）；**飞书 Aily**（2026-03-19，智能伙伴常驻联系人、拖拽式流程编辑器）。
- 无桌面端：豆包（3.3 亿用户，2026-07 起因监管停用 App 内自建 agent）、Kimi（估值 $350 亿，OK Computer/Agent Swarm，另有 Kimi Code CLI；2026-09 涉 Anthropic 蒸馏指控被立案）。
- 纯云端无桌面：Salesforce Agentforce、Zapier（2026 官方 MCP 接 9000+ 应用）。

#### D-6 闭源 vs 开源的两条代差结论

1. **代差不在模型而在"运行时+表达层"**：商业产品普遍提供托管云 VM 与一键安装本地客户端（AutoClaw/QClaw 三分钟扫码即用，开源 OpenClaw 仍需自备 key 与终端），把执行过程做成**步骤流+屏幕直播+可点选中间产物**的统一画布（Manus、Claude Cowork、ChatGPT Work、Coze 空间），配齐会话历史、跨端续跑、定时任务、模板市场、企业 SSO/审计。开源长在可定制与数据自持，但普遍停留在 CLI/聊天框，可视化、权限弹窗、产物排版、空态引导差距明显。
2. **权限/安全/可接管性四共性**：①隔离执行（云沙盒 VM 或本地最小权限客户端，默认不碰宿主）；②分级确认（浏览/读取自治，付款/发信/删除/提交强制暂停请许可）；③全程可暂停/接管/终止+步骤日志与录屏可审计；④记忆与训练开关默认关闭、企业内容不进训练。**prompt injection 已成品类头号风险面**（CometJacking、Tainted Memories、微软"根本不安全"表态），最小权限+DLP+可审计是企业准入底线。

---

## 4. 跨产品 UI 模式提炼（builder 视角，全赛道归纳）

### 4.1 八种可复用 UI 模式

| 模式                                | 形态                                                                              | 标杆                                                                                         | 适用场景                   |
| ----------------------------------- | --------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- | -------------------------- |
| **① 三栏工作区**                    | 会话列表／主对话或画布／agent·设置面板                                            | Lobe、Cherry、Chatbox、Jan                                                                   | 通用聊天型客户端的事实标准 |
| **② 步骤流 timeline（过程可见性）** | 规划→工具调用→观察结果逐节点流式展开，可折叠/重放                                 | Manus、Claude Cowork、ChatGPT agent、OpenHands                                               | 长任务建立信任的核心载体   |
| **③ 屏幕直播+动作高亮**             | 云机/本机屏幕实时画面，点击元素用彩色角标高亮 1s（高亮不入 agent 自身截图防污染） | cua、browser-use（橙色角标）、Atlas（蓝色光标）、Genspark                                    | computer-use 类必备        |
| **④ 审批闸（分级权限）**            | 双档：逐动作审批 vs 免审批沙箱；高风险动作（付款/发信/删除/提交）强制暂停         | Cline（每动作审批标杆）、nanobrowser（逐站 Allow/Ask/Block）、Kiro、Antigravity Turbo/Strict | 所有能改本机状态的 agent   |
| **⑤ 检查点+diff 审查**              | 动作前快照，diff 同屏逐项/整批接受，可回滚                                        | Cline/opencode/Codex Snapshots、Cursor 检查点、OpenHands Canvas                              | 编码与文件操作             |
| **⑥ 多 agent 看板/worktree 隔离**   | 并行 agent 各占一卡+独立 git worktree，"像邮件一样回复"                           | agentbox、Antigravity Agent Manager、cc-haha、codeg                                          | 2026 高端竞争点            |
| **⑦ 节点画布编排**                  | react-flow 拖拽式 workflow，节点实时执行可视化                                    | Dify、Langflow、n8n、Flowise（已死）、Cherry（xyflow）                                       | 自动化/builder 型产品      |
| **⑧ 市场/技能分发**                 | 卡片化、一键安装、分类评分的 agent/插件/MCP 市场                                  | Lobe market、Cline MCP marketplace、Cherry 助手市场                                          | 生态冷启动                 |

### 4.2 信息架构与信任设计的共性

- **设置中心分层**固定为：模型提供商 → MCP/工具 → 权限 → 外观 → 数据；API key 录入内置连通性测试（B 赛道共识）。
- **plan-act 分离**成标配：先出计划/spec 人审，再执行；Kiro 的 requirements/design/tasks 三工件最彻底。
- **隐私显性化**："100% 离线、零遥测、本地模型下载器、记忆本地不上云"做成可见徽章（Jan、Msty、阶跃、AnythingLLM）。
- **空态与引导**是闭源代差所在：商业产品有模板市场、任务推荐、空态引导；开源产品普遍裸聊天框。
- **全局唤起**：Claude 桌面端 Mac 双击 Option、cua 刘海/菜单栏入口——桌面 agent 的入口正从主窗口退到菜单栏/全局快捷键。
- **移动端不是配角而是审批端**：Kilo、Qoder、Coze、OpenAdapt（配对手机一键审批）都把"手机远程批准/派活"作为差异点。

### 4.3 多维评分矩阵（代表性产品，◎领先 ○具备 △薄弱/缺失；2026-11 综合判断）

| 产品                           | UI 完成度     | 过程可见性        | 权限/安全           | 多 agent       | computer use      | 本地/离线    | 生态(MCP/插件)     | 桌面技术栈                           |
| ------------------------------ | ------------- | ----------------- | ------------------- | -------------- | ----------------- | ------------ | ------------------ | ------------------------------------ |
| **cua**                        | ◎             | ◎ 直播+Teleport   | ◎ Keyvault+VM       | ○              | ◎ 标杆            | ◎ Lume VM    | ◎ CLI/MCP/SDK      | **Rust+Tauri(Win/Linux)/Swift(Mac)** |
| **Claude 桌面端**              | ◎             | ◎ Cowork 步骤流   | ◎ 分级+MCP 白名单   | ○ 并行会话     | ◎                 | △ 云端为主   | ◎ 本地 MCP         | 原生(mac/Win)                        |
| **Manus**                      | ◎             | ◎ 云机直播        | ○ 高风险确认        | ◎              | ◎                 | ✕ 纯云       | ◎ MCP              | 无原生桌面                           |
| **UI-TARS Desktop**（归档）    | ◎             | ◎ 任务视图+操作器 | ○                   | ○              | ◎                 | ◎ 可全本地   | ○ MCP              | Electron                             |
| **LobeHub**                    | ◎ 艺术化      | ○                 | △                   | ◎ super-agents | △                 | ○ Ollama     | ◎ 市场标杆         | Electron                             |
| **Cherry Studio**              | ◎ 高密度      | ○                 | ○ computer-use 内置 | ○              | ◎ 内置            | ○ sqlite-vec | ◎ MCP sdk          | Electron                             |
| **Jan**                        | ○             | △                 | ◎ 离线徽章          | ✕              | ✕                 | ◎◎ 标杆      | △ 弱               | **Tauri+Rust**                       |
| **goose**                      | △ 视觉弱      | ○ Recipes         | ◎ 注入检测+沙箱     | ◎ 并行子 agent | ○                 | ○            | ◎ MCP/ACP 双协议   | Electron 壳+**Rust 核心**            |
| **Cline**                      | ○             | ◎                 | ◎◎ 每动作审批标杆   | ◎ Teams        | ○ 浏览器控制      | ○ BYOK       | ◎ MCP market       | VS Code 扩展+Desktop                 |
| **OpenHands**                  | ◎ Canvas 同屏 | ◎                 | ○ 沙箱              | ○              | ○ 浏览器          | ○ 自托管     | ◎ Hooks/MCP/Skills | Web+Docker                           |
| **opencode**                   | ○             | ◎ Snapshots       | ◎ Policies          | ○ 子 agent     | ✕                 | ○            | ◎ MCP              | TUI+桌面 app                         |
| **AutoClaw/QClaw**（国产闭源） | ○ 三分钟扫码  | ○                 | △ 待观察            | ○              | ◎ DOM+本机 Cookie | ○ 本地客户端 | ○ OpenClaw 技能    | 本地桌面客户端                       |

---

## 5. 对 Merak（Tauri + Rust + WebView2）的 builder 启示

### 5.1 战略定位：三个已被验证的空位

1. **Tauri 桌面 agent 赛道几乎空白，是真窗口不是幻觉**。全赛道 40+ 项目里，成规模的 Tauri 同类只有 **Jan（45.7k★，本地推理）** 与 **cua（32.4k★，computer-use 基础设施）**；cua 的 Cua Spaces 在 Win/Linux 上正是"Tauri 壳 + Rust 核心 + 共享内核"，与 Merak 同构且已拿到 $18/月 Pro 商业化验证。Electron 包体重（Lobe/Cherry/Chatbox 集体痛点）是 Tauri 的天然差异点——dbx 已证明 Tauri 桌面应用可压到 25MB 安装包。
2. **"CLI agent 的桌面壳"是 2026 最热且最省力的产品形态**。cc-haha（15.5k★）、agentbox、pi-desktop、codeg（Rust）都不重造 agent runtime，而是给 Claude Code/Codex/Pi 套多会话+worktree+diff+审批 GUI。Merak 可走"聚合器/壳"路线快速起量，而非自研推理循环。
3. **国产市场桌面端窗口正在爆发但格局未定**：AutoClaw（2026-03）、QClaw（2026-04）、阶跃桌面版、Coze 桌面端（2026-08，企业版又 10 月停运）、千问办公（2026-08）——全部在 8 个月内涌现，且 Coze 企业版停运留出真空。"一键安装+免 key/终端+扫码即用"是打开源 OpenClaw 的核心产品力。

### 5.2 架构启示（Rust/Tauri 侧）

- **三层架构照抄收敛范式**：感知层（accessibility tree/UIA 优先，截图 VLM 兜底——纯像素坐标流已被证伪，SOC/ootb 均放缓）→ 规划循环（ReAct/多 agent/REPL 三选一或可插拔）→ 执行层（**后台不抢鼠标焦点**是 cua/Cua Driver 的新卖点，WebView2 场景尤其要避免抢焦）。
- **MCP 既是客户端也是服务端**：2026 事实标配，goose 更进一步 MCP+ACP 双协议；Merak 应把 MCP client 作为一等公民，本地 MCP server 暴露本机能力（参照 Claude desktop extensions、dsh-windows-mcp）。
- **沙箱用现成设施不自己造**：cua 用 Lume 本地 VM、Anthropic/OpenHands 用 Docker+VNC、Windows 原生侧有 Windows Sandbox（cua topics 已含 windows-sandbox）；Merak 在 WebView2/Windows 上可优先接 Windows Sandbox+AppContainer，而非自研隔离。
- **检查点/回滚是信任底座不是高级功能**：Cline/opencode/Codex 的 Snapshots 证明文件系统快照+diff 是准入级能力，Rust 侧可用 git worktree（编码场景）或卷影/目录快照（通用场景）。
- **许可证教训**：AGPL（Cherry/Stagewise/Skyvern）与 FSL（cua 商业模块、Crush）是当下变现主流选择，纯 MIT 难挡竞品白嫖；NOASSERTION 占新项目近半。Merak 若有商业化意图，核心 MIT + 企业模块 FSL/自定义协议的双许可（cua 模式）比全闭源更利于社区冷启动。

### 5.3 UI 落地清单（按优先级，每条都有标杆可抄）

**P0（没有就不构成可信 agent 产品）**

1. 步骤流 timeline（模式②）：工具调用/观察/产物逐节点可折叠——这是闭源代差最大处，开源普遍只有聊天框。
2. 分级审批闸（模式④）：默认逐动作审批+可切免审批沙箱；付款/发信/删除/提交四动作硬编码强制暂停（全行业共识，ChatGPT/Claude/nanobrowser 一致）。
3. 检查点+diff 同屏审查（模式⑤）。
4. 设置中心五层信息架构 + API key 连通性自测。

**P1（差异化竞争点）** 5. 菜单栏/全局快捷键入口（双击 Option 式），主窗口轻量化——桌面 agent 入口正在退出主窗口。
6. 多 agent 看板+worktree 隔离（模式⑥）：2026 高端竞争点，agentbox/cc-haha/Antigravity 都在押注。
7. computer-use 的屏幕直播+动作角标高亮（模式③），注意高亮层与 agent 截图分离（browser-use 的防污染做法）。
8. 隐私徽章与本地优先显性化（Jan/阶跃式：离线、零遥测、记忆本地不上云）。

**P2（生态与留存）** 9. MCP/技能市场（卡片化一键安装，抄 Lobe market 信息架构）。
10. 手机配对做远程审批/派活（Kilo/Qoder/Coze/OpenAdapt 已验证的第二屏场景）。
11. 空态模板与任务推荐（闭源代差，开源集体缺失，性价比极高的补齐项）。
12. 产物排版画布（报告/表格/网站内联可点选，Manus/Cowork 式），而非只吐 markdown。

### 5.4 必须规避的失败模式（有尸检证据）

- **纯截图+坐标路线**：self-operating-computer 放缓、computer_use_ootb 停滞 18 个月——OCR 坐标脆弱，必须走 accessibility/UIA 为主。
- **重 runtime 轻桌面壳或反之**：UI-TARS-desktop（39.6k★）说归档就归档、tome 归档、Flowise 归档、Void/Roo 归档——单一产品窗口 12–18 个月，架构上让壳与 runtime 可分离（ACP/MCP 协议化），避免一损俱损。
- **宽权限默认开启**：Replit agent 删生产库、Antigravity 擦盘/RCE、CometJacking、Tainted Memories——微软已公开定性"宽权限 PC agent 根本不安全"，默认最小权限+DLP+审计日志是企业准入底线。
- **国产合规雷区**：豆包因监管停用自建 agent、Manus 收购被发改委否决、智谱上实体清单、ZCode 上传代码库风波——数据出境与代码上传默认开关必须审慎，本地处理是卖点也是护身符。
- **浏览器 agent 容器寿命极短**：Atlas 仅活 10 个月、Mariner 关停——别把产品押在浏览器形态上，原生桌面+本地能力才是 Merak 的主场。

---

## 6. 来源与方法

- **硬指标**：GitHub REST API 实测（2026-11-16 当日快照，star/语言/许可证/push 时间/archived 标志）；受匿名限额影响的少量 star 由子代理经 shields.io/仓 README 一手核实并标注量级。
- **交叉补漏**：e2b-dev/awesome-ai-agents 清单；各赛道子代理对每个项目附 ≥2 来源（仓 README + 官网/arXiv/维基/官方公告）。
- **闭源产品**：官网+中英文维基+Reuters/TechCrunch/The Verge 等多源交叉；存疑项（Manus 原生桌面端、MultiOn 收购方）按"未查到/未证实"处理，不做臆测。
- **局限**：credits/定价档位各第三方口径存在差异且变动频繁；部分国产新品仅中文媒体单源；GitHub 搜索排序受星数加权，早期小项目可能遗漏。
- 四个并行调研 facet：A 开源电脑操作/GUI agent（18 项）、B 开源桌面客户端/Web/builder（30+ 项）、C agentic IDE（26 项）、D 闭源商业（40+ 项），去重后本报告覆盖约 90 个产品/项目。
