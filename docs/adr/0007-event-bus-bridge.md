# ADR-0007：进程内事件总线与 IPC 桥接缝（E3S6）

- 状态：Accepted
- 日期：2026-11-17
- 关联：拆解文档 §4.2 事件命名空间；ADR-0005（specta 类型生成）；M0 Story E3S6 / E4S1

## 背景

M0 要求一条 Rust → 前端的推送通道，覆盖五个固定命名空间：`stream:chunk/done/error`、
`timeline:event`、`approval:request`、`audit:event`、`mcp:status`。后续 E4（provider 流式）、
E5（MCP 状态）、F3（审批）都依赖它。约束：

- 事件 payload 必须与 command 共用同一份 Rust 类型，TS 侧由 specta 生成，禁止前端手写影子类型。
- core 层不依赖 tauri，能在普通 `cargo test` 里无窗口单测（ADR-0006 确立的分层约定）。
- 持久化（rusqlite）是同步模型，M0 未引入应用自有 async runtime。

## 决策

### 1. core 层手卷同步总线，不直接依赖 tokio / parking_lot

`core::eventbus::EventBus` 用 `std::sync::Mutex<Vec<Slot>>` 实现
`subscribe / unsubscribe / publish`，回调类型 `Arc<dyn Fn(&DomainEvent) + Send + Sync>`。
tokio 1.54 与 parking_lot 0.12 虽经 tauri 传递存在于依赖树，但都不是本 crate 直接依赖：
M0 没有跨 `.await` 的广播需求，引入 broadcast channel 会强迫总线绑定 async 模型，与同步的
rusqlite 调用链不匹配。YAGNI：需要真正异步扇出时再升级，接口（DomainEvent + 订阅句柄）保持稳定。

### 2. 领域事件与传输 DTO 分离

core 定义不引用 serde/specta/tauri 的 `enum DomainEvent`（七个变体，对齐五个命名空间，
stream 拆 chunk/done/error）。携带结构化节点的 `Timeline`/`Audit` 变体在 core 侧已序列化为
JSON 字符串透传，避免 core 反向依赖 IPC DTO。`ipc::commands::emit_domain_event` 是**唯一接缝**，
负责把 DomainEvent 映射到七个 tauri-specta 事件结构体并 `emit`。

### 3. 事件结构体走与命令相同的双 derive + collect_events! 登记

七个事件（StreamChunk/StreamDone/StreamError/Timeline/ApprovalRequest/AuditEvent/McpStatus）
都 derive `serde + specta::Type + tauri_specta::Event`，字段 `#[serde(rename_all = "camelCase")]`，
在 `commands::register` 的 `collect_events!` 内登记，bindings.ts 自动生成带类型的 `events.*` 访问器。
过程宏的模块文本作用域约束（ADR-0005 踩坑 6）同样适用，登记必须留在 commands.rs。

### 4. 派发安全：快照 + catch_unwind

`publish` 先在锁内克隆订阅槽（Arc 浅拷贝）再释放锁、随后派发，回调内 subscribe/unsubscribe
不会重入死锁（有专门单测覆盖）。单个订阅者 panic 经 `catch_unwind` 隔离，不影响其他订阅者与发布者。
Mutex 中毒直接 expect：临界区极短且无合理恢复路径，中毒即进程状态 bug。

### 5. 前端 useEvent：类型来自生成绑定，非 Tauri 安全降级

`src/lib/events/useEvent.ts` 以 `EventPayloadMap` 把频道键映射到生成的 payload 类型，
effect cleanup 自动 unlisten，异步 listen 的竞态用 `cancelled` 标志处理；回调经 ref 持有
（ref 写入放在 effect 内，满足 react-hooks 规则），监听只在 eventName 变化时重建。
非 Tauri 环境（`pnpm dev` 浏览器预览、Vitest）按 `isTauriRuntime()` 静默 no-op，与 IPC 入口同一判据。

## 后果

- 优点：core 总线零 tauri 依赖、5 个单测无窗口覆盖扇出/退订/全 payload/panic 隔离/重入；
  传输层改动（甚至未来换事件机制）不污染领域层；前端零手写频道名与 payload 类型。
- 代价：DomainEvent 与 IPC 事件结构体存在一层手写映射（七个变体），新增频道要改两处 + 一次绑定生成；
  同步派发要求桥接回调保持轻量（当前只做一次 emit，满足）。
- 后续：E4S1 provider 抽象通过 managed state 里的 `Arc<EventBus>` 发布 Stream* 事件；
  E3S7 审批引擎接 ApprovalRequest；若出现长耗时订阅者，再评估异步化而不改动 DomainEvent 词汇表。

## 验证

- `cargo test --lib`：17 passed（含 eventbus 5 个：扇出/退订/全 payload/panic 隔离/重入订阅）。
- bindings.ts 生成 7 个事件访问器；`pnpm typecheck` 对 useEvent 泛型与 payload map 严格校验通过。
- `pnpm lint`（tsc + eslint + prettier + cargo fmt --check + clippy -D warnings）与 `pnpm build` 全绿。
