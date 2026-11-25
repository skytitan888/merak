# ADR-0033：Rust 侧 timeline 强类型节点与真实发射点（M1S8）

- 状态：Accepted
- 日期：2026-11-25
- 关联：F2 步骤流时间线；ADR-0024（timeline 数据骨架，E4S6）、ADR-0030（审批事件链）；Story M1S8（关键路径 B 起点）
- 影响面：`core/timeline`、`mcp/hub`、前端 `features/timeline`

## 背景

E4S6（ADR-0024）在前端用 mock 事件验证了步骤节点的数据结构与折叠 UI，但 `timeline-event` 频道在 Rust 侧一直是占位——没有任何真实发射点，节点类型只存在于 TypeScript。M1S8 要在 Rust 侧把 plan/tool/observation/artifact 四类节点定型，并在真实工具调用路径上发射，替换掉纯前端 mock，使「长任务不做黑盒」的信任机制端到端打通。

M0 已有的接缝可直接复用：`DomainEvent::Timeline{session_id,node_json}` 事件、IPC `TimelineEvent` DTO 与 `emit_domain_event` 桥接（原样透传 `node_json`）、前端 `parseTimelineNode` 零信任解析与 `upsertTimelineNode` 去重。

## 决策

### 1. 节点在 Rust 强类型化，序列化形态对齐前端既有契约

新建 `core/timeline`：`TimelineNodeKind{Plan,Tool,Observation,Artifact}` 与 `TimelineNodeStatus{Running,Done,Error}` 均 `serde(rename_all="snake_case")`，线值与前端 `'plan'|'tool'|'observation'|'artifact'`、`'running'|'done'|'error'` 逐字一致；`TimelineNode` 用 `rename_all="camelCase")` 输出 `sessionId/startedAt/durationMs` 等键，`detail` 用 `skip_serializing_if="Option::is_none"` 缺省省略。前端 `parseTimelineNode` 无需改解析规则即可消费，单一序列化形态由 Rust 侧 serde 注解锁定。

### 2. start/finish 配对发射，seq 由 emitter 单调分配

`TimelineEmitter` 持 `AtomicU32` 分配 seq。`start_tool(...)` 建 Running 节点、分配 seq、立即发射并把节点返回给调用方；`finish_tool(node,status,duration_ms,detail)` 复用同一节点改终态后再次发射。同一逻辑步骤的 running/done 两条事件 id 与 seq 完全一致，前端 `upsertTimelineNode` 按 id 覆盖而非新增，杜绝了「终态手搓新节点导致 seq 错位/列表出现重复行」的问题（实现期确曾踩到此坑后重构为配对模型）。

### 3. 仅在带会话上下文的工具调用上发射，挂在生产 McpHub

发射点放在 `McpHub::call_tool`：审批 Deny 早返回之后、真实 backend 调用之前 start，Ok/Err 两分支 finish。仅当 `session_id` 为 Some 才发射（无会话的内部调用不产生时间线噪声）。`tool_error` 归一为 `Error` 状态，与审计结果判定保持一致；Err 分支 detail 带稳定错误码 `error:{code}`，不放原始英文 message。emitter 作为 McpHub 字段在 `new()` 内构造，构造签名保持 4 参不变（零回归）。

### 4. 时钟与 id 自包含，不引入新依赖

`now_epoch_ms()` 用标准库 `SystemTime`（u64 毫秒，`unwrap_or(0)` 兜底时钟回绕），节点 id 用 `{request_id}-tool`。不引 chrono/time 到生产路径，延续 ADR-0016 的零联网/最小依赖纪律。

### 5. 删除前端 mock，真实频道为唯一数据源

删除 `mockTimeline.ts` 与 `useTimeline` 的 `runMock/mockRunning` 演示入口，`TimelinePanel` 去掉「播放 mock 步骤」按钮，空态文案改为真实语义。`useTimeline` 收敛为只订阅 `timelineEvent` + 清空动作；`TimelineNodeRow` 折叠、`role=log`/`aria-live` 等 UI 与既有 11 个前端测试零改动保留。

## 后果

- 正面：时间线从演示骨架变为真实可观测链路；节点类型有 Rust 编译期保证；前端零信任解析仍兜住脏数据/跨会话过滤（`key={sessionId}` + parse 双保险）。
- 边界：M1S8 只发射 tool 类节点（plan/observation/artifact 的真实生产者在后续 Story 接入，枚举与序列化已就位）；节点尚未持久化，刷新后丢失——持久化与重放是 M1S9；当前仅 McpHub 生产路径发射，`mcp::runtime` 测试应用服务不挂 emitter。
- 本地环境说明：M1S15 期间本地 ring rlib 曾被安全软件破坏导致无法链接，本 Story 期间链接恢复，`cargo test` 全量可跑；CI 的 `bindings_export_is_representable` 同时校验了 M1S15 手工补的 bindings 与重新生成结果一致。

## 验证

- Rust：`core/timeline` 4 单测（枚举 snake_case 线值、camelCase 序列化且省略空 detail、emitter seq 单调并发布 Timeline 事件、时钟非负且前进）；全量 `cargo test --no-fail-fast` = lib 168 + 集成 8，共 176 passed/0 failed；clippy `-D warnings` 净、`fmt --check` 净。
- 前端：`pnpm lint:web` exit 0；`pnpm test` 8 文件 44 用例全过（timeline 11 例保留通过）。
