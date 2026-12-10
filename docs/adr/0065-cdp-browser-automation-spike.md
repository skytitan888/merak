# ADR-0065：CDP 浏览器自动化可行性 spike（GO 判定、系统浏览器接入与传输选型）

- 状态：Accepted
- 日期：2026-12-10
- 关联：M2S13（CDP spike 前置门）、research/merak-m2-breakdown.md（M2 Epic E3）、ADR-0028（UIA spike 可行性范式）、ADR-0045（UIA 动作执行器 fail-safe，浏览器通道并列的第二执行器）、ADR-0062（ACP 传输「借 schema 自管传输」范式，本卡同构）、ADR-0003（Windows 首发的 computer-use 平台顺序）

## 背景

M2 Epic E3 要把 computer-use 从原生桌面（UIA）扩展到浏览器内自动化（F 系列浏览器任务）。本 spike 不写产品代码，只回答四个验收问题：①能否 attach 系统已装的 Chrome/Edge（远程调试端口），不捆绑浏览器二进制；②标签页/页面 target 如何托管与寻址；③元素寻址走 accessibility 树还是 DOM/`Runtime.evaluate`，如何绑定稳定标识防导航漂移；④人工接管的切换点与降级路径。明确排除纯像素/坐标点击路线。全部结论以本机受控实证（非文档推测）为准，外部资料仅作机制旁证。

调研环境：Windows 11，无任何 Chrome（四个标准安装路径全 absent），仅系统自带 Microsoft Edge `C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe`，文件版本 `158.0.4370.61`（Chromium 内核，`Edg/158.0.0.0`，CDP `Protocol-Version: 1.3`）。这恰好契合「不捆绑二进制、用系统浏览器」的约束：Edge 是 Windows 默认可用的完整 CDP 宿主。

## 决策

1. **判定 GO：用 Chrome DevTools Protocol（CDP）经回环 WebSocket 接入系统浏览器，不捆绑任何浏览器二进制。** Edge（Chromium 版）官方文档明确其 DevTools Protocol 与 Chrome CDP API 完全一致，旧 EdgeHTML 的 `ms` 前缀方法已弃用。实证：以 `msedge.exe --remote-debugging-port=<port> --user-data-dir=<独立 profile>` 启动后，HTTP 发现层 `http://127.0.0.1:<port>/json/version` 返回 `Browser=Edg/158.0.4370.61`、`Protocol-Version=1.3`、浏览器级 `webSocketDebuggerUrl=ws://127.0.0.1:<port>/devtools/browser/<uuid>`；`/json/list` 返回 page target（含 `id`/`type:"page"`/`title`/`url`/页面级 `webSocketDebuggerUrl=ws://127.0.0.1:<port>/devtools/page/<id>`）；`/json/protocol` 返回本机浏览器实际支持的完整协议面，实测 **62 个 domain**。
2. **强制独立 `--user-data-dir`，绝不 attach 用户默认 profile——这是 Chromium 136+ 的安全硬约束，本机已实证。** 对照实验（Edge 158）：①有头模式 + 默认 user-data-dir + `--remote-debugging-port` → 进程启动后立即退出、端口不监听、CDP 不可达（`processAlive=False, cdpReachable=False`）；②有头模式 + 独立 `--user-data-dir` → 进程存活、CDP 可达（`Edg/158.0.4370.61`）；③headless 模式下两种 profile 均放行（限制针对有头桌面会话，反恶意软件借调试端口窃取默认 profile 的 cookie/session）。因此 Merak 的浏览器通道一律用受管独立 profile（数据目录纳入应用数据区，可整体清理），既满足安全约束又天然隔离用户真实会话。该行为与 Puppeteer 故障排除文档「只读容器须指定可写 `userDataDir`」及独立缓存目录（`PUPPETEER_CACHE_DIR`）的实践一致。
3. **元素寻址主路线 = Accessibility 域（AX 树），DOM 选择器为兜底，二者经 `backendDOMNodeId` 桥接；纯像素/坐标路线排除。** 本机 `/json/protocol` 实证 Accessibility domain 存在且含 `enable/disable/getFullAXTree/getPartialAXTree/getRootAXNode/getChildAXNodes/getAXNodeAndAncestors/queryAXTree`；`AXNode` 关键字段含 `role`/`name`/`value`/`ignored`/`properties`/`nodeId`/`backendDOMNodeId`/`frameId`。DOM domain 含 `getDocument/querySelector/querySelectorAll/describeNode/resolveNode/requestNode/getBoxModel/getOuterHTML`。受控页面（data URL 内联一个带 `aria-label` 的 button、text input、`role=checkbox`）经真实 WebSocket 帧往返实证：
   - `Accessibility.getFullAXTree` 返回 16 个节点，按钮被识别为 `role=button, name="Confirm action", backendDOMNodeId=4`；checkbox 读出 `role=checkbox, name="Agree", checked=false`——语义信息无需解析视觉。
   - `DOM.querySelector(root, "#ok")` → `nodeId=8`，`describeNode` 得 `nodeName=BUTTON, backendNodeId=4`，`getBoxModel` 得几何 `width=35 height=21`。
   - **桥接一致性实锤**：AX 节点的 `backendDOMNodeId`（4）=== DOM `describeNode.backendNodeId`（4）。导航/重渲染后前端 `nodeId` 会失效，但 `backendNodeId` 跨文档稳定，配合稳定标识（`id`/`name`/`aria-label`/`data-testid`）做重定位，这是防元素漂移的落点（M2S15 实现）。
   - 降级链固定为：AX 语义寻址 → DOM 稳定选择器 → 人工接管（见决策 5）；`Runtime.evaluate` 仅在受控白名单场景用于读状态，不作为通用动作通道（任意 JS 执行面过大）。
4. **传输层选 `tokio-tungstenite`（薄 WebSocket），`default-features=false, features=["handshake"]`，在预连接的 `TcpStream` 上 `client_async` 升级；拒绝高层 `chromiumoxide`。** 与 ADR-0062「只借 schema、传输自管」同构：Merak 要自己掌控进程托管、审批桥（M2S16 接 PolicyEngine）、沙箱与崩溃重连，高层库自带的 launcher/async 抽象与这些接缝重叠、可控性差。依赖实证（crates.io 2026-12，MSRV 均 1.85 ≤ 本仓 1.88）：
   - `tokio-tungstenite 0.30.0`（MIT，28.7KB 源）+ `tungstenite 0.30.0`（MIT OR Apache-2.0）。只开 `handshake` 特性、回环走 `ws://127.0.0.1` 无 TLS，故 `connect`/`url`/`http`/`data-encoding`/native-tls/rustls 等重特性全部不启用；在已建立的 `TcpStream` 上 `client_async` 而非 URL connect，规避 url/idna 依赖链。
   - 临时引入并真实引用 WS API 的对照编译：锁文件从 567 增至 **574 包，净新增 7 个**（tungstenite、tokio-tungstenite、sha1、data-encoding、rand、rand_core、chacha20；getrandom 已在树）。7 个许可全部为 MIT 或 MIT OR Apache-2.0，纯 Rust、无原生构建、无 TLS provider（不碰 aws-lc-rs/cmake/nasm），兼容双许可治理。
   - 体积权威口径（同基线对照、真实入链后链接）：debug `merak.exe` 基线 37,991,424 字节 → 含 WS 栈 38,004,736 字节，**净增 13,312 字节（~13KB，含 debug 信息；release 经 LTO/裁剪会更小）**，相对 ≤30MB 安装预算可忽略。注意各 crate 的 debug `.rlib` 单看是数 MB 级中间产物（含调试信息、未链接裁剪），不代表最终二进制体积，以链接后增量为准。现有依赖树已含 bytes/httparse/log/thiserror/futures-util/tokio-util，新增面被进一步压缩。试验后清单与探针代码已全部回滚（锁恢复 567 包、`cargo check` EXIT=0），正式依赖在 M2S14 落地时引入。
   - tokio 需补开 `net` feature（当前 features 为 macros/rt/sync/time/process/io-util，无 net；锁内已有 mio/socket2，开 net 无新重型依赖）。
5. **人工接管切换点：Merak 持有浏览器进程与独立 profile 的生命周期，任一寻址/动作失败即 fail-safe 停机并把控制权交还用户，不做隐式重试或像素兜底。** 进程由 Merak 启动/终止（实证可经命令行精确匹配 `--user-data-dir`/调试端口只清理自己拉起的实例，用户真实浏览器进程不受影响——本 spike 清理 8 个隔离实例后用户原有 28 个 Edge 进程完好）。标签页托管走 CDP Target domain（`/json/list` 枚举 + Target.createTarget/attachToTarget，M2S14 细化）。失败语义对齐 ADR-0045 的 `run_plan` 机械 fail-stop：第 N 步出错即停、N+1 不执行、成功前缀经 observer 上报，无半状态。审批桥复用 M1 PolicyEngine/ApprovalGate（M2S16），浏览器敏感动作（导航到非白名单域、文件下载、表单提交、`Runtime.evaluate`）走与 ACP/MCP 同一套硬门，不另造枚举。

## 后果

- 前置门通过，E3 后续 Story 解锁：M2S14（CDP 传输层——tokio-tungstenite WebSocket/JSON、进程托管、崩溃重连、非 Windows fail-closed stub）、M2S15（AX 优先 + DOM 兜底的元素定位与动作、backendNodeId 稳定重定位）、M2S16（人工接管与审批桥）、M2S17（端到端门 M2-C）。NO-GO 备选（浏览器任务降级为引导用户手动操作 + UIA 兜底）不启用。
- 明确不做（留给后续 Story）：真实产品代码（本卡零产品代码落地，试验依赖已回滚）、Target 多标签页会话管理与崩溃重连（M2S14）、动作执行器与 `computeruse` trait 的具体整合形态（M2S15，评估是实现现有 `UiaActionExecutor` 同构 trait 还是浏览器专用 trait）、审批/沙箱接线（M2S16/M2S29）、Chrome（无 Chrome 环境，仅 Edge 实证；二者 CDP 同源，S14 需在有 Chrome 的 CI/机器补一次兼容冒烟）、macOS AX/CDP 差异（OQ-M2-4，M3）。
- 风险留存：①仅在 Edge 158 单版本实证，Chrome 与其他 Chromium 版本/未来 CDP 域漂移需 M2S14 用 `/json/protocol` 运行期能力探测做兼容，不硬编码域存在性；②136 默认 profile 限制的官方文字来源在线检索不稳定（developer.chrome.com 多个 slug 404、chromium.googlesource.com 503、chromestatus milestone 过滤未命中），本卡以本机一手对照实验为决定性证据，Edge 官方 CDP 文档与 Puppeteer 文档作机制旁证，S14 补一条可引用的 Chromium release note 链接；③headless 与有头在焦点/输入法/真实渲染时序上有差异，跨应用演示（M2S17）须用有头独立 profile 验证；④WebSocket 帧分片/二进制消息与高频事件背压在本 spike 只用小消息验证，S14 需覆盖分片重组与事件丢弃策略。
- 可复核证据留存：探针脚本 `.toolchain/cdp-ws-probe.ps1`（gitignored，含 WS 握手/AX/DOM/桥接完整调用，可对隔离 Edge 重跑）；关键实测——62 domain、AXTree 16 节点、backendDOMNodeId 桥接相等、7 新增 crate、链接增量 +13,312 字节、有头默认 profile 被拒/独立 profile 放行对照。
- 来源（均可复核）：Microsoft Learn《Edge DevTools Protocol》（`learn.microsoft.com/en-us/microsoft-edge/devtools/protocol/`，CDP 一致性与 `/json/list`、`webSocketDebuggerUrl` 接入步骤）；`devtools-protocol` GitHub（browser_protocol.json/js_protocol.json 机器生成、viewer 三档 tip-of-tree/Stable 1.3/V8）；Puppeteer `pptr.dev/troubleshooting` v26.1.0（userDataDir/缓存目录/沙箱权限）；crates.io versions API（tokio-tungstenite/tungstenite/chromiumoxide 的许可、MSRV、体积与 features）。
