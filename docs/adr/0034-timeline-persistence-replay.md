# ADR-0034：timeline 节点持久化与按会话重放（M1S9）

- 状态：Accepted
- 日期：2026-11-25
- 关联：F2 步骤流时间线、F9 会话持久化；ADR-0033（Rust 强类型节点与真实发射点）、ADR-0024（前端 timeline 骨架）；Story M1S9
- 影响面：`core/storage` 迁移、`core/timeline`、`mcp/hub`、IPC `list_timeline_nodes`、前端 `features/timeline/useTimeline`

## 背景

M1S8（ADR-0033）让 `McpHub::call_tool` 在真实工具调用上发射强类型 timeline 节点，但节点只经事件总线实时下发，进程重启或刷新后即丢失，不满足 F9「会话过程可重放」。M1S9 要把节点随会话落库，并提供按会话查询的重放入口，让前端挂载时恢复历史、与实时事件在同一条合并路径上呈现。

版本号体系需先厘清（M1S15 曾出现文档混淆）：本卡迁移的是 **SQLite schema，user_version 3→4**；M1S15 的策略持久化是 AppConfig **JSON 文件 schema 1→2**。两者是独立版本号，互不影响。

## 决策

### 1. 新增 SCHEMA_V4 建 timeline_nodes 表，外键级联随会话

迁移走既有 `rusqlite_migration` 链（V1 sessions/messages/audit_events/checkpoints → V2 mcp_servers → V3 provider_configs → **V4 timeline_nodes**）。表结构：`id TEXT PK / session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE / seq INTEGER NOT NULL / node_json TEXT NOT NULL / created_at REAL NOT NULL`，并建 `idx_timeline_nodes_session(session_id,seq,id)`。删除会话时节点随外键级联清理，不产生孤儿数据；时间列沿用全库 REAL=epoch ms 约定（specta bigint 禁用）。

### 2. node_json 为真相源，不把节点字段拆平成列

节点类型由 Rust serde 形态锁定、且未来 plan/observation/artifact 生产者会扩展字段，拆平列会导致每次节点演进都改表。表只对查询必需的 `session_id/seq/id/created_at` 建结构化列，节点本体整体存 `node_json`（与 `timeline-event` 频道的 `nodeJson` 同一份序列化）。读取时反序列化回 `TimelineNode`，解析失败报 `StorageError` 而不静默丢弃，避免重放出现无声缺步。

### 3. ON CONFLICT upsert，与前端按 id 合并语义对齐

`TimelineStore::upsert_node` 用 `INSERT ... ON CONFLICT(id) DO UPDATE`：start/finish 配对发射的同 id 节点（ADR-0033 决策 2）落库时只保留终态行，不产生重复。这与前端 `upsertTimelineNode` 的 id 覆盖语义一致，实时与重放两条入口收敛到同一去重模型。

### 4. 持久化挂在发射器唯一收口，失败只告警不阻断

`TimelineEmitter` 加可选 `store: Option<Arc<TimelineStore>>` 与 `with_store` builder；`new()` 不挂存储（测试与无持久化装配零回归）。所有发射（start/finish/emit_tool）都经过唯一收口 `emit()`，在其中先 `upsert_node` 再 `bus.publish`——持久化失败 `tracing::warn!` 记录但不阻断工具调用（可观测性是辅助面，不能让一次写库失败拖垮主操作）。`McpHub::with_timeline_store` 把生产存储注入 emitter。

### 5. IPC 返原始 node_json 字符串，前端复用同一零信任解析器

`list_timeline_nodes(session_id) -> Vec<String>` 直接透传 `node_json`，不在 IPC 层重复定义 timeline DTO。前端 `useTimeline` 挂载时调用，对每条字符串用既有的 `parseTimelineNode(raw, sessionId)` 解析（脏数据/跨会话返回 null 被过滤），再经同一个 `upsertTimelineNode` 灌进状态——历史重放与实时事件共用解析+合并路径，契约不漂移。非 Tauri 环境（纯前端单测）静默跳过 IPC，仅保留事件通道。

## 后果

- 正面：timeline 从「会话内实时可见」升级为「跨刷新/重启可重放」；迁移有版本断言与独立测试；外键级联保证会话删除不留残数据；前端无新增 DTO、解析逻辑单一。
- 边界：M1S9 只持久化 McpHub 工具调用产生的 tool 类节点（plan/observation/artifact 的真实生产者仍待后续 Story，表与序列化已能承载）；不做分页/上限裁剪，超长会话的重放量治理留后续；`clear_session` 仅供显式清理/测试，生产当前靠会话级联。
- 测试基建修正：测试 helper 原先每次新建 `SessionStore`（各自 `AtomicU64` 从 0 起），多会话同毫秒生成相同 id 撞 `sessions.id` 唯一约束；改为测试内复用单个共享 `SessionStore` 造会话。

## 验证

- Rust：`core/timeline/store.rs` 6 单测（同 id upsert 保终态、5 节点重放顺序/状态/耗时/来源、会话隔离与空会话不报错、删会话级联、未知 session 外键拒绝、与 messages 表共存）；迁移测试断言 user_version==4 且含 timeline_nodes；`cargo test --lib` = 174 passed/0 failed；clippy `-D warnings` 净、`fmt --check` 净；`bindings_export_is_representable` 通过（bindings 自动导出 `listTimelineNodes`）。
- 前端：`pnpm lint:web` exit 0；`pnpm test` 9 文件 47 用例全过，含新增 `useTimeline.test.ts` 3 例（挂载重放+脏数据/跨会话过滤、历史与实时事件按 id upsert 合并、clear 清空）。
