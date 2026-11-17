# ADR-0010：事件驱动的对话运行时与流式渲染（E4S4）

- 状态：Accepted
- 日期：2026-11-17
- 关联：拆解文档 §3 E4S4、§4.2 事件命名空间；ADR-0007（事件总线）、ADR-0008（provider 抽象）、ADR-0009（组件库）；M0 Story E4S4

## 背景

E4S4 要打通最长关键路径上第一个"用户可见的完整功能"：输入消息 → 后端流式生成 → token 逐个渲染 →
可中断/重试/Markdown 展示/错误态。前置已就绪：E4S1 的 `ChatProvider` 抽象与 `CancellationToken`、
E3S6 的进程内事件总线与七个强类型前端事件、E2S5 的基础组件库。约束：

- 流式内容必须严格走事件总线，命令只负责发起与取消，不通过 invoke 返回值回流 token。
- 单会话 M0，但状态结构要能平滑扩到 E4S5 的多会话持久化。
- Markdown 渲染不能引入 XSS 面；桌面端加载的是模型输出，属不可信内容。

## 决策

### 1. 后端：ChatRuntime 作为 Tauri managed state，命令只做发起/取消

`ipc::chat::ChatRuntime` 持有 `MockProvider`（E4S1）、`Arc<EventBus>` 与
`Mutex<HashMap<session_id, CancellationToken>>`。`send_message` 做入参/并发校验后
`tauri::async_runtime::spawn` 一个 run_stream 任务并**立即返回**；run_stream 内的 provider sink
把每个 `StreamEvent::TextDelta` 转成 `DomainEvent::StreamChunk` 发布，结束时发 StreamDone，
出错时发 StreamError。`cancel_stream` 翻转对应令牌（幂等，无此会话返回 false）。
命令层（commands.rs）经 `State<ChatRuntime>` 接线，State 参数不进生成的 TS 签名。

### 2. 取消不是错误

provider 在分片之间 `token.check()`，取消后 run_stream 收到 `ProviderError::Cancelled`，
统一收敛为 **StreamDone 而非 StreamError**（ADR-0008 已把取消定为一等变体）。前端因此无需区分
"正常结束"与"用户停止"，都把流式占位标为 done；真正的失败才走错误态。重复取消是安全 no-op。

### 3. 前端：useChat 是唯一状态聚合点，事件回调零手写频道名

`useChat` 用三个 `useEvent('streamChunkEvent'|'streamDoneEvent'|'streamErrorEvent')` 订阅，
按 `sessionId` 过滤后：chunk 追加到当前 streaming assistant 消息的 content、done 收尾、error
落错误态并记录稳定错误码。当前流式消息 id 存 `streamingIdRef`（ref 只在事件回调/命令内读写，
**禁止渲染期赋值**，react-hooks/refs 规则）。发送走 `ipc.sendMessage` 后不期待返回数据，
命令级 reject（入参非法、并发流）才就地收敛错误态。重试=丢弃末尾失败 assistant 占位后重发最后一条 user 内容。

### 4. Markdown：react-markdown + remark-gfm，默认安全配置

选用 react-markdown 10 + remark-gfm 4（React 19 兼容）。库默认不渲染原始 HTML（不引 rehype-raw），
模型输出里的 `<script>` 等只会被转义成文本，从机制上杜绝内嵌脚本，而非靠过滤。覆盖标题/列表/
代码块/引用/表格/删除线等基础语法，满足 M0"基础 Markdown"验收；复杂组件（数学公式、流程图）推迟。

### 5. 组件分层：容器/列表/气泡/输入各司其职，复用 E2S5

- `ChatView` 组装 useChat + MessageList + ChatComposer，顶层错误用 role=alert callout。
- `MessageList` 空态用 EmptyState，列表 role=log + aria-live=polite，新内容自动滚底。
- `MessageBubble` 错误态直接用 E2S5 ErrorState（retryLabel=Retry、diagnostic 接 provider.* 错误码），
  streaming 空内容用闪烁光标占位。
- `ChatComposer` 受控 textarea（自适应高度，上限 200px），Enter 发送 / Shift+Enter 换行，
  `isComposing` 期间不拦截 Enter（中文 IME 候选确认），流式中主按钮切换为 Stop（danger）。

### 6. token 命名以 tokens.css 实际定义为准

本 Story 校正了一批"想当然"的变量名：强调色是 `--color-accent-bg/accent-on/accent-fg/accent-border`
（没有 accent-500/600、on-accent），边框只有 `--color-border-subtle/strong/focus`（没有 border-default），
危险色文本角色是 `--color-danger-fg`（不是 danger-text），背景只有 base/surface/elevated（没有 bg-app）。
组件 CSS 经 grep 校验零未定义引用、零 hex 字面量。

## 后果

- 优点：流式链路端到端事件驱动，后端换真实 provider（E4S2）时前端零改动——ChatRuntime 只依赖
  `ChatProvider` trait；取消/重试/错误语义在写第一行 HTTP 代码前就被 5 个 Rust 单测钉死；
  Markdown 默认安全；40 个单测全绿（新增 chat 5）。
- 代价：react-markdown/micromark 体系使 JS 产物从 gzip 70KB 增至 **125KB**（+55KB gzip，
  总体 403KB）。桌面端本地加载可接受，但记入体积账；M1 评估按需 `React.lazy` 分包或换更轻解析器。
  单会话模型下 messages 全在内存，E4S5 接 SQLite 持久化时再补分页与历史恢复。
- 已知边界：自动滚底未做"用户上翻时不强制拉回"判断（M1）；Tooltip 碰撞、Modal 焦点陷阱等仍按 E2S5 备注留待 E2S6/M1。

## 验证

- `cargo test --lib`：40 passed（含 ChatRuntime 空输入拒绝/并发拒绝/流式事件序列/取消发 Done/取消幂等 5 项）。
- `pnpm lint`（tsc strict + eslint + prettier + cargo fmt/clippy -D warnings）全绿；过程修复：
  相对路径深一级、React 19 移除全局 JSX 命名空间（改 React.JSX.Element）、exactOptionalPropertyTypes
  下可选 prop 条件展开、react-hooks 禁渲染期写 ref（去掉 statusRef，status 进 useCallback 依赖）。
- `pnpm build` 成功；CSS 27.42KB（gzip 5.05KB），JS 403.30KB（gzip 124.95KB）。
- 运行时端到端（真实 WebView 出字、取消、重试）需 `pnpm tauri:dev` 人工验证，本 Story 以单测+构建门禁为自动化证据。
