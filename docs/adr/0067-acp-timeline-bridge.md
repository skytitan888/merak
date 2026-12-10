# ADR-0067：ACP sessionUpdate → timeline 桥接器——四节点复用、按标识 upsert 与未知通知安全降级

- 状态：Accepted
- 日期：2026-12-10
- 关联：M2S5（ACP session/update 映射 timeline 节点，卡 73e8de8f）、ADR-0062（ACP stdio 传输与 session 生命周期，提供 `drain_updates`/`SessionNotification` 来源）、ADR-0064（ACP 审批桥，纯逻辑平台无关分层范式）、ADR-0033（Rust 侧 timeline 强类型节点与发射器）、ADR-0034（timeline 持久化与重放，本卡复用其 `TimelineStore` 收口）、ADR-0024（前端 timeline 数据骨架与 `parseTimelineNode` 零信任解析）

## 背景

M2S2 交付的 `AcpSession` 已把 ACP `session/update` 通知收进 `updates: Vec<SessionNotification>`，但当时只入队不消费——没有任何东西把外部 CLI agent 的执行过程投影到用户可见的 timeline。M2S5 要把这条通知流接到 M1S8/M1S9 已定型并经前端验证的 timeline 体系：agent 的工具调用、执行计划、流式消息要与 MCP 工具调用出现在同一条时间线上，复用同一套节点类型、同一事件频道、同一持久化与重放路径，前端解析/渲染零改动。

约束：①不新增节点枚举、事件频道或前端组件——M1 的四类 `TimelineNode`（plan/tool/observation/artifact）×三态（running/done/error）与 `DomainEvent::Timeline` 已足够；②桥接逻辑必须平台无关、不做 I/O、不依赖 tauri/async，可用录制的协议样本离线穷举单测（对齐 ADR-0064 的 `PermissionService` 分层）；③ACP 的 `SessionUpdate` 带 `#[non_exhaustive]`，未来版本会新增通知类型，桥接器对未知类型必须安全降级、绝不 panic；④多个生产者（MCP/ACP/computer-use）共享同一 timeline 与同一全局单调 seq 空间，不能各立计数器导致 seq 冲突。本卡不含平台读任务的真实装配（`drain_updates` → 桥接器的 tokio 接线归 M2S6 门 M2-A）与 artifact 节点的产出（当前 ACP 通知无直接对应的产物信号）。

## 决策

1. **只映射四类既有节点，不造同义枚举；22 个 SessionUpdate 变体按白名单收敛。** `ToolCall`/`ToolCallUpdate` → `tool`；`Plan`/`PlanUpdate` → `plan`；`AgentMessageChunk` → `observation`；`PlanRemoved` 与其余 13 个变体（用户消息、思考分片、模式/配置/用量/通知/压缩/子会话等）安全降级为不产节点。不产出 `artifact`：ACP 当前通知里没有「任务产物」的直接信号，强行映射会制造语义含糊的节点，留待后续有明确产物事件时再接入。映射表在模块头文档逐条列出，可与协议版本对照审计。

2. **按 ACP 稳定标识 upsert，同一逻辑实体复用 id/seq/startedAt，排序位置不漂移。** 桥接器用带类型前缀的逻辑键（`tool:{toolCallId}`、`plan:{planId}`、`msg:{messageId}`）在 `handles: HashMap<String, NodeHandle>` 里缓存每个已发射节点的 `seq`/`started_at`。首报由 `TimelineEmitter::emit_node`（本卡新增的全类别发射方法，`emit_tool` 是其 Tool 特化）分配全局 seq 并落 handle；后续更新命中 handle 时用同一 seq/startedAt 重建节点、仅刷新状态/明细/duration，再走唯一收口 `emitter.emit`。这与 M1S8 `finish_tool` 的 upsert 语义一致，前端 `upsertTimelineNode` 按 id 合并后排序不错位。节点 id 统一加 `acp:` 前缀（最终形如 `acp:tool:tc1`），与 MCP 节点的 id 域隔离。

3. **节点 seq 一律由 emitter 全局原子分配，桥接器不另立 seq 计数器。** 初稿曾在桥接器内维护本地 `next_local_seq` 传给节点，这会与 MCP/computer-use 生产者共享的 emitter seq 空间冲突（同一 seq 被两个来源各自分配）。修正后：timeline 节点 seq 只来自 `TimelineEmitter` 内部的 `AtomicU32`；桥接器内仅保留一个 `anon_counter`，且它只用于「无 messageId 的流式分片」的唯一键（`msg:anon:{n}`），绝不参与 timeline seq。`TimelineEmitter::emit` 是透传不重分配 seq 的唯一收口，保证调用方传入的 seq 即最终 seq。

4. **observation 按 messageId 聚合流式分片，累积文本独立缓存。** `AgentMessageChunk` 的同一 `messageId` 多个文本分片累加到 `message_text: HashMap<String,String>`，每次 upsert 用累积全文重建 detail，节点在流期间保持 running（消息边界/终态由后续 Story 的流收尾处理，本卡保证不丢片、可重放）。无 messageId 的分片退化为每条独立节点（`msg:anon:{n}`），保证内容不丢。非文本块（Image/Audio/Resource）与空文本安全降级不产节点。detail 经 `truncate_detail` 按字符边界（`chars().take(500)`，非字节）截断到 500 字符加 `…`，避免单节点撑爆 node_json，且不切断 UTF-8。

5. **所有 `#[non_exhaustive]` 类型保留通配分支，未知值 fail-safe 不谎报终态。** `SessionUpdate` 的 match 保留 `_ => false` 通配，未来 ACP 版本新增通知类型直接丢弃不崩溃；`ToolCallStatus` 未知状态保守归 running（不谎报 done/error）；`PlanEntryStatus`/`PlanUpdateContent` 的非穷举通配分别降级为待办标记与 default 空计划。这把「前向兼容」从约定变成编译期保证——漏写通配分支直接编译失败。工具状态映射：Pending/InProgress→running、Completed→done、Failed→error。工具标题缺省时回退占位（`tool {id}` / `调用 {name} 工具` / `工具调用`），绝不产空 title（前端 `parseTimelineNode` 对空 title 判非法丢弃）。

6. **纯逻辑状态机 + 共享 emitter，平台层只剩薄接线。** `AcpTimelineBridge { emitter: Arc<TimelineEmitter>, handles, message_text, anon_counter }` 以 `&mut self` 在单个消费任务内使用，只做映射/聚合/发射，不碰 tokio/tauri；持久化由 `emitter.emit` 收口处的可选 `TimelineStore` 统一负责（落库失败仅 warn 不阻断，沿用 M1S9 策略），实时事件经既有 `DomainEvent::Timeline` 扇出。实际的 `drain_updates` 读取与进程托管仍在平台读任务，桥接器在锁外消费一批 `handle_batch`，与 ADR-0064「锁外消费、状态机不持锁 await」一致。

## 后果

- M2S5 交付 ACP 执行过程到 timeline 的完整离线映射：新增 `acp/timeline.rs`（`AcpTimelineBridge` + 纯函数辅助），在 `core/timeline/mod.rs` 新增全类别 `emit_node` 发射方法，`acp/mod.rs` 注册模块并 re-export。全部带 MIT SPDX 头。前端零改动——产出的节点逐字段满足 `parseTimelineNode` 的白名单（kind/status 合法、title 非空、camelCase、detail 仅非空字符串）。
- 新增 14 个离线单测（tool running→done 同 id/seq upsert、不同工具全局 seq 单调、failed→error、无 title 占位、Plan/PlanUpdate Items 按 planId upsert 与状态标记、Markdown 原样透传、PlanRemoved 降级、messageId 三分片聚合、匿名分片独立、非文本/空文本零节点、批处理降级计数、双桥接器重放身份一致、字符边界截断、状态映射穷举），全量 Rust lib 测试 **349 passed**（基线 335，只增不减），`clippy --all-targets -D warnings` 净、`fmt --check` 净。
- 重放契约：同一通知序列喂给两个独立桥接器，产出节点的 id/seq/kind/status/source 完全一致，仅 startedAt/durationMs 随时钟不同——持久化重放（ADR-0034）不依赖运行时时钟，事件总线捕获 + node_json 反序列化即可断言。
- 风险留存：①本卡无平台 tokio 接线与真实 CLI，端到端「真实 goose sessionUpdate → timeline UI」验证归 M2S6 门 M2-A；②observation 流期间恒 running，消息完成态（done）的判定信号本卡未建模，待后续 Story 结合流收尾/turn 边界处理；③不产 artifact 节点，ACP 产物（文件/diff）的投影待明确协议信号后另卡接入；④plan 节点无独立失败态（ACP plan entry 只有 pending/in_progress/completed），空清单归 done 是当前可表达的最佳近似。
