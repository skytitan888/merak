# ADR-0008：Provider 抽象——厂商无关的流式对话接缝（E4S1）

- 状态：Accepted
- 日期：2026-11-17
- 关联：拆解文档 §3 E4S1/E4S2、§4.1 provider/chat 命令；ADR-0006（core 分层）、ADR-0007（事件总线）；M0 Story E4S1

## 背景

M0 要在不绑定任何具体厂商的前提下，先把"流式对话"这条最长关键路径（E4S1→E4S4→E5S3→E5S5）
的接缝定下来，随后 E4S2 再填 OpenAI / Anthropic / OpenAI-compatible（含 OpenRouter、本地 Ollama）
三家真实 adapter。约束：

- E4S1 只做抽象与可测原语，不引入 HTTP 客户端（reqwest 留到真正发请求的 E4S2），不接真实 API key。
- provider 层与 `core` 一样必须 tauri-free，能在普通 `cargo test` 里无窗口、无网络覆盖流式/取消/错误路径。
- 取消（`cancel_stream` 命令）要能从另一个调用句柄触发，且不依赖某个 async runtime。
- SSE 是三家共同的流式承载，但厂商 JSON 形状不同，解析职责不能混进通用层。

## 决策

### 1. 模块布局：tauri-free 领域层，六个单一职责文件

`src-tauri/src/providers/`：`error.rs`（结构化错误与稳定码）、`cancel.rs`（取消令牌）、
`types.rs`（领域类型与流式事件）、`sse.rs`（纯 SSE 解码器）、`provider.rs`（trait）、
`mock.rs`（内存实现 + 单测）。模块不 derive serde/specta、不 `use tauri`，
与 `core` 遵守同一条分层规则（ADR-0006）。

### 2. 领域类型与线协议 DTO、IPC DTO 三套分离

`types.rs` 的 `Role/ChatMessage/ToolCall/ToolSpec/ModelInfo/ChatRequest/StreamEvent/...`
是厂商无关的内部词汇，**不挂 serde**。E4S2 各 adapter 自定义线协议 DTO（OpenAI/Anthropic JSON）
并在边界互转；IPC 层的 `ipc::types::ChatMessage` 是另一套边界 DTO，由命令层映射。
理由：现在就给领域类型绑 serde 会被迫预判某一家的 JSON 形状，制造错误的复用暗示；
三层各有独立变化原因（厂商 API / 前端契约 / 内部模型），分离后替换厂商不污染核心。

### 3. ChatProvider trait：async-trait + FnMut 回调，不返回 channel

```rust
#[async_trait]
pub trait ChatProvider: Send + Sync {
    fn id(&self) -> &str;
    async fn list_models(&self) -> ProviderResult<Vec<ModelInfo>>;
    async fn stream_chat(
        &self,
        request: ChatRequest,
        cancel: &CancellationToken,
        sink: StreamSink<'_>,
    ) -> ProviderResult<()>;
}
pub type StreamSink<'a> = &'a mut (dyn FnMut(StreamEvent) + Send);
```

- 用 `async-trait` 而非原生 RPITIT：trait object 需要被放进 Tauri managed state 做动态分发，
  原生 `impl Trait` 在 object-safe 动态分发上仍有限制；async-trait 0.1 是成熟稳妥选择。
- 用回调 `FnMut` 而非返回 `Stream`/channel：本层不绑定 async runtime（M0 未引入自有 tokio 运行时，
  tokio 仅作 dev-dependency 驱动测试）。命令层在回调里把 `StreamEvent` 转成 ADR-0007 的 DomainEvent。
- `StreamSink` 必须带 `Send`：`#[async_trait]` 默认生成 Send future，跨 await 持有的回调引用
  若非 Send，整个 future 编译失败（实测 "future cannot be sent between threads safely"）。

### 4. CancellationToken：Arc<AtomicBool> 的可克隆句柄

`CancellationToken` 内部 `Arc<AtomicBool>`，Clone 出的所有句柄共享同一状态；`cancel()` 幂等，
`check()` 在取消时返回 `ProviderError::Cancelled`。adapter 在每个 SSE 帧/分片之间检查，
把停止延迟限制在一个分片内。纯原子量、无 runtime 依赖，同步异步通用。

### 5. SSE 解码器是纯状态机，不含 IO 与厂商 JSON

`sse::SseDecoder` 按 WHATWG HTML §9.2.6 事件流规则，把任意切分的 `&str` chunk 还原成 `SseEvent`
（处理 CRLF、多 `data` 行以 `\n` 连接、注释/`retry`/未知字段忽略、空行分发、无尾随空行时 `finish` 容错刷新）。
它只解帧，**不解析 data 里的 JSON**——OpenAI 的 `choices[].delta` 与 Anthropic 的事件类型留给 E4S2，
保证通用层零厂商知识。纯函数带来 8 个无 IO 单测（含非均匀字节切分重组、心跳、sentinel `[DONE]`）。

### 6. 结构化错误带稳定码

`ProviderError` 八变体（Auth/RateLimited/Network/Timeout/Cancelled/BadRequest/Unsupported/Unknown），
`code()` 输出 `provider.*` 稳定字符串。取消是一等变体而非特殊返回值，调用方可 `is_cancelled()`
静默处理（用户主动停止不应弹错误态）。ipc 层后续把它映射成 `AppError`，前端据码映射文案与文档链接。

### 7. MockProvider 作为离线测试后端

`mock.rs` 实现一个确定性内存 provider：固定回复按词切成 TextDelta 再发 Done，
支持 `with_error` 注入失败、构造后预取消。它让 E4S4 前端流式渲染在真实 adapter 落地前就能联调，
也让取消/错误路径无需真实网络即可测（6 个 tokio 单测）。

## 后果

- 优点：trait 一旦稳定，E4S2 三家 adapter 是纯增量文件，不动核心；18 个新单测（error 2 + cancel 2 +
  sse 8 + mock 6）全部无窗口无网络；取消语义、错误码、流式词汇在写第一行 HTTP 代码前就被测试钉死。
- 代价：三层类型（领域/线协议/IPC）存在手写映射，新增消息形态要改多处；async-trait 带来一次 Box 开销
  （桌面单用户场景可忽略）；SSE 解码器只覆盖文本帧，二进制帧等未来需求出现再扩。
- 后续：E4S2 引入 reqwest（rustls，不用系统 OpenSSL）实现真实 adapter 与各自 wire DTO；
  E4S4 在命令层把 StreamEvent 经 EventBus 桥接为 `stream:*` 前端事件；E5S3 复用 ToolCall/ToolSpec 回填 MCP 结果。

## 验证

- `cargo test --lib`：35 passed（原 17 + providers 18）。
- `cargo clippy --all-targets -- -D warnings` 与 `cargo fmt --check` 通过；
  过程中修复两处真实问题：StreamSink 缺 Send 致 future 非 Send、CancellationToken 缺 Debug。
- `pnpm lint`（含 tsc/eslint/prettier）与 `pnpm build` 通过；本 Story 无前端改动。
