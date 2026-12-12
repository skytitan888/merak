# ADR-0075：CDP 元素定位与动作执行器——AX 优先 DOM 兜底、backendNodeId 稳定句柄与 fail-stop 运行器

- 状态：Accepted
- 日期：2026-12-12
- 关联：M2S15（CDP 元素定位与动作，卡 e19d331c，E3 浏览器自动化第二张实现卡）、ADR-0065（M2S13 CDP spike GO，本卡按其「AX 主/DOM 兜底经 backendDOMNodeId 桥接、失败 fail-safe 停机」决策落地）、ADR-0074（M2S14 CDP 传输层与系统浏览器进程托管，本卡的 `send_command` 地基）、ADR-0045（UIA 动作执行器 fail-safe，浏览器通道并列的第二执行器，运行器同构）、ADR-0003（Windows 首发平台顺序）

## 背景

ADR-0074 已把 CDP 传输与进程托管落地为平台无关的 `cdp` 模块：`CdpBrowserHost::send_command(method, params)` 经单 I/O 任务把命令发到系统浏览器，`CdpSession` 状态机保证断连 fail-closed、重连 id 不碰撞。本卡向上一层，把 spike（ADR-0065）实证过的寻址与动作链做成产品代码，范围只含**离线可测的定位纯函数 + 动作执行器 + 计划运行器**，不含人工接管审批桥（M2S16）与真机端到端留档（M2S17，门 M2-C）。验收硬约束（拆解 §M2S15）：①AX 树优先、CDP DOM 兜底；②用稳定标识（backendNodeId）而非易失 nodeId 绑定元素；③受控页面点击/输入/导航可重复成功；④元素失效明确报错、不盲点；⑤纯逻辑离线单测，不伪造真机证据。

## 决策

1. **定位与动作分两文件、全部平台无关纯逻辑，真实浏览器只在端口 trait 之后。** 新增 `src/cdp/locator.rs`（选择器、AX 解析与匹配、AX/DOM 双路定位纯函数）与 `src/cdp/action.rs`（动作枚举、执行器、命令端口 trait、计划运行器），与 `transport.rs` 平级，不 import 任何 tokio/tungstenite 类型。`mod.rs` 按字母序加 `pub mod action; pub mod locator;` 并 re-export 公开符号；`lib.rs` 不动（`cdp` 模块已在 ADR-0074 挂载）。本卡零 IPC/前端改动——能力仍留在库内，待 M2S16/S17 接审批与端到端时再挂 specta 命令，避免动作层提前背 UI 契约。

2. **选择器三段式，AX 条件与 CSS 条件显式区分。** `BrowserSelector { role: Option<String>, name: Option<String>, css_selector: Option<String> }`（serde camelCase，字段 skip_serializing_if None）：`uses_ax()` 在 role/name 任一有值时为真，决定走 AX 还是 DOM 路；`validate()` 拒绝全空白选择器并返 `CdpError::Protocol`（port 0），从入口拦截「无任何定位条件」的动作。role/name 与 CSS 可并存（AX 命中后仍可用 backend 句柄，CSS 仅在无 AX 条件时作为 DOM 路的查询式），语义与 spike 受控页探针一致。

3. **AX 树严格按真实 Chromium 线格式建模，显式 rename 大小写敏感字段。** `AxNode` 只建模消费字段：`role: Option<AxValue>`、`name: Option<AxValue>`（`AxValue { value: String }`，线格式是 `role.value`/`name.value` 嵌套对象而非裸字符串）、`ignored: bool`（`#[serde(default)]`）、`frame_id`。**`backend_dom_node_id` 必须 `#[serde(default, rename = "backendDOMNodeId")]`：CDP 线字段是大写 `DOM`，`rename_all = "camelCase"` 会错误生成 `backendDomNodeId` 导致恒为 None。** 初版漏写 rename，用录制真实负载的单测立即捕获（`parse_real_chromium_ax_tree_payload` 断言 `left: None, right: Some(4)`，下游 click/input 两例连带报 "matched AX node has no backendDOMNodeId"），修正后通过——这是 DTO bug 不是测试 bug，与 ADR-0074 决策③（Browser/Protocol-Version 大写）同性质，故两卡各留一条显式 rename 教训。`parse_ax_tree` 取 `result.nodes` 数组，缺字段 fail-closed 返 Protocol，不 `deny_unknown_fields` 前向兼容。

4. **AX 优先匹配、DOM 兜底经 backendNodeId 桥接，未命中与歧义都 fail-closed 不盲点。** `locate_in_ax_tree(nodes, selector)` 纯函数：`ignored` 节点直接排除；role 与 name 按 AND 精确匹配；0 命中→`CdpError::ElementNotFound`，>1 命中→`CdpError::AmbiguousMatch{count}`，命中但缺 backendDOMNodeId→`CdpError::Protocol`（无法桥 DOM 即不动作）。DOM 兜底 `locate_via_dom`：`DOM.getDocument` 取 `/root/nodeId` → `DOM.querySelector` 查询，**query 返回 nodeId=0 立即 ElementNotFound、不发起 describeNode**；非 0 才 `DOM.describeNode` 取跨文档稳定的 `/node/backendNodeId`，经 `located_from_dom_backend(backend, css)` 包成 `LocatedElement`。全程只信任 backendNodeId，易失的查询 nodeId 仅在同一命令序列内瞬用、不缓存（对齐 spike 决策②与 M2S15 验收②「稳定标识绑定」）。

5. **稳定错误码前缀 `cdp.*` 扩两变体，前端按码分支不依赖 Display。** `CdpError` 增 `ElementNotFound { port, detail }`（码 `cdp.element_not_found`）与 `AmbiguousMatch { port, count, detail }`（码 `cdp.ambiguous_match`），与 ADR-0074 的十变体平级；`code()`/`port()` 各补 arm，错误码单测由 10 例扩到 12 例。`BrowserActionExecutor` 持 `port: u16`，私有 `rebase_port` 把纯函数产生的 port:0 错误（Protocol/ElementNotFound/AmbiguousMatch 三变体）重绑到执行器实际端口，保证上层日志与 IPC 错误都能关联到具体浏览器实例；传输类错误原样上抛不吞。

6. **动作枚举三操作、执行器经端口 trait 发命令，计划运行器与 UIA `run_plan` 同构 fail-stop。** `BrowserAction`（serde tag="kind" snake_case）：`Click{selector}`、`InputText{selector,text}`、`Navigate{url}`（Navigate 无 selector，`selector()` 返 None）。命令端口 `#[async_trait::async_trait] trait BrowserActionChannel: Send+Sync { async fn command(&self, method, params) -> CdpResult<Value> }`——用 async-trait 0.1.92（Cargo.toml 既有，与 ChatProvider 一致）而非裸 async-fn-in-trait（后者触发 `async_fn_in_trait` warning 会被 `-D warnings` 拒；**`#[async_trait]` 必须标在 impl 行而非 fn 上，否则 E0601/E0195**）。Windows 宿主与非 Windows 桩各 impl 该 trait：win 体内调 `self.send_command().await`，stub 体 `unreachable!`（构造即 NotSupported，实例不可达，沿用 ADR-0074 桩纪律）。执行链：Click=locate→`DOM.resolveNode{backendNodeId}` 取 objectId→`Runtime.callFunctionOn{objectId, functionDeclaration:"function() { this.click(); }", returnByValue:true}`；InputText=locate→resolve→`DOM.focus{backendNodeId}`→`Input.insertText{text}`；Navigate=`Page.navigate{url}` 取 frameId。**`Runtime.evaluate` 不作通用动作通道**（spike 决策⑤），点击只走绑定到具体 objectId 的 callFunctionOn。`run_browser_plan(executor, observer, actions)` 逐动作执行，任一 Err 经 `observer.on_action_failure` 上报后立即 return、后续动作不执行（与 `core/computeruse` UIA 运行器同构），成功返 `Vec<BrowserActionOutcome{action_index,detail,duration_ms}>`，运行器统一测 duration_ms 覆盖占位 0。

7. **零新依赖、零 IPC、零前端，纯库内扩展不破体积预算。** 全部实现只用既有 `serde_json` 与 `async-trait`（ADR-0074 已引入的 tokio-tungstenite 链本卡不触），Cargo.lock 无变化；不新增 specta 命令、不改 bindings.ts、不动 React，故无前端门禁回归面。这与 ADR-0074 决策①「上层动作卡再接 IPC，避免传输层背 UI 契约」的分层一致，把 UI/审批契约推迟到 M2S16。

## 后果

- E3 浏览器自动化的「寻址 + 动作」层就绪，解锁 M2S16（人工接管 + PolicyEngine 审批桥，复用 M1S14/M1S16 的 oneshot 审批注册表，在 Click/InputText/Navigate 发出前插硬暂停）与 M2S17（端到端门 M2-C，真机 Edge 受控页面录档点击/输入/导航可重复成功、失效元素报错留证）。本卡产物是可被两卡直接复用的 `BrowserActionExecutor` + `run_browser_plan`，上层只需提供 `BrowserActionChannel` 实现与审批闸门。
- 测试与门禁：Rust lib **432 passed**（基线 412 + 本卡 20：locator 10 + action 10，零回归），20 例全部离线毫秒级——locator 覆盖真实 Chromium AX 负载解析、ignored 排除、role/name AND、未命中/歧义/缺 backend 三 fail-closed、DOM 兜底 query 0 不 describe、backend 0 拦截；action 用 `ScriptedChannel`（calls/replies 双 Mutex 的内存通道）覆盖 click AX 链、DOM 兜底链、input focus→insertText 序、navigate、空选择器零命令、run_plan fail-stop 成功前缀与传输错误透传。`cargo clippy --all-targets -D warnings` 净、`cargo fmt --check` 净（rustfmt 自动修两处：assert 换行与 re-export 字母序）、license **244 文件**过（2 个新 .rs 均带 SPDX 头）。
- 环境踩坑（与代码无关、须留存）：本机 360 实时防护对 cargo spawn 的测试 exe 做父进程链拦截（`os error 5 拒绝访问`），`cargo test` 起不来；对策沿用 ADR-0074——`cargo test --no-run` 先编译，再直接运行 `target/debug/build/merak/<hash>/out/merak-<hash>.exe`（配齐 wrapper 的 `TEST_TMPDIR`/`TMP`/`TEMP`），432 全绿。注意直接跑测试二进制**不接受 `--lib` 参数**（报 Unrecognized option），过滤直接传 `cdp::` 或不带过滤跑全量。
- 留存风险：①真实浏览器的 AX→DOM 桥接往返本卡只在 spike（ADR-0065 Edge 158）实证过，产品执行器的真机验证留 M2S17，本卡用录制负载 + ScriptedChannel 保证协议正确性，不伪造真机证据；②仅 Edge 158 单版本实证，Chrome/其他 Chromium 的 AX 字段或 DOM 域漂移按 ADR-0065 留运行期能力探测（后续卡），本卡不硬编码域存在性；③role/name 用精确匹配，模糊/子串匹配与多 frame 穿透（`frame_id` 已建模但未参与匹配）在真实复杂页面可能需要扩展，留 S17 录档后按实际失败模式再加，不提前抽象；④尚无动作级超时/重试配置（沿用传输层 30s 默认），fail-stop 语义下也不应隐式重试，重试策略若需要应由上层计划编排显式表达。
