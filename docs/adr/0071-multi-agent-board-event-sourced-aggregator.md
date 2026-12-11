# ADR-0071：多 agent 看板——事件溯源聚合器、单调 seq 投影与 core/orchestr 依赖避环

- 状态：Accepted
- 日期：2026-12-11
- 关联：M2S9（看板聚合 IPC 与事件，卡 9275558a，E2 多 agent 看板关键路径）、ADR-0069（M2S7 并行编排器，提供 RunStatus 五态与 run 生命周期语义，本卡不改其只返回终态的设计）、ADR-0070（M2S8 per-agent worktree，与本卡同为 E2 多 agent 看板支柱）、ADR-0030（M1 PolicyEngine/ApprovalGate，审批三态的既有来源）、ADR-0018/0019（M0 事件总线与 hash 路由，core 总线不依赖传输层的纪律来源）

## 背景

M2S7 的并行编排器解决了「一个 goal fan-out 成 N 个 run 并发执行 + 单 run 失败隔离」，但它只在整批结束时返回终态 `OrchestrReport`，前端在执行过程中看不到任何中间状态——没有「几个在排队、几个在跑、几个正等人工审批、几个已完成/失败」的实时投影。M2S9 要求把每个 run 的生命周期折叠成一个可重放的看板快照，经 IPC 事件实时推给前端，并提供断连后的轮询对账命令。硬约束：①core 事件总线（`core::eventbus`）位于最底层，被 orchestr 依赖，绝不能反向依赖顶层 orchestr 模块，否则与既有的 orchestr→core 单向依赖成环；②待审批与执行状态正交（一个 running 的 run 可同时 waiting_approval），不能塞进 `RunStatus` 当第六态；③事件流在传输层可能乱序/丢条，前端需要可检测缺口并对账的依据；④零新 Cargo 依赖，纯 Rust 逻辑 + 既有 tauri-specta/serde 接缝，离线可全测。

## 决策

1. **新建独立的事件溯源状态机 `orchestr::board`，不改造 M2S7 Orchestrator。** 编排器的职责是并发调度与失败隔离，其「整批返回终态」接口保持稳定；看板是对生命周期事件流的独立投影（read model），二者解耦。新增 `BoardLifecycleEvent`（RunPlanned/RunStarted/ApprovalRequested/ApprovalResolved/RunTerminal 五事件，serde 内部标签 `tag="kind"` + snake_case）作为唯一输入，`BoardAggregator` 吃事件流、折叠出 `BoardSnapshot`。任何看板状态都能由事件流重放重建（replay 确定性），不引入第二份可变真相。

2. **单调 `seq` 投影序号，每次成功 apply 才 +1（saturating）。** 快照携带 `seq`，前端据此检测事件缺口/乱序：收到的事件 seq 不连续即知本地投影落后，转用 `get_board_snapshot` 快照命令做权威对账。seq 是「投影版本」而非业务 id，非法事件（未知 run、非法转移、重复 planned）被拒时不推进 seq，保证序号只对应真实状态变迁，重放同一条事件流必然得到同一 seq。

3. **待审批建模为正交布尔 `waiting_approval`，不扩展 RunStatus。** `ApprovalRequested` 仅置 true、`ApprovalResolved` 仅清 false，二者都不改执行状态（running 仍 running）。这让「正在跑且等人裁决」可被 `counts.waiting_approval` 独立计数，与 queued/running/succeeded/failed/cancelled 五个执行态计数并存，语义无歧义，且复用 ADR-0030 的审批三态而不新造枚举。

4. **core 总线只携带 JSON 字符串，强类型 DTO 集中在 IPC 层，从结构上避环。** `DomainEvent` 新增变体 `BoardStatus { board_id, snapshot_json: String }`——core 不 import 任何 orchestr 类型。`BoardRegistry::apply_and_publish` 在锁内完成聚合 + 序列化，锁外把字符串发上总线；IPC 桥接层（`emit_domain_event`，core→tauri 唯一 emit 收口）再 `serde_json::from_str::<orchestr::BoardSnapshot>` 反序列化、经 `board_snapshot_to_dto` 转成 specta 强类型 `BoardStatusEvent`。这与 timeline/audit 事件「core 只带 node_json/event_json 字符串」的既有纪律完全同构。一条坏投影反序列化失败只 `tracing::warn!` 后 return，绝不 panic、不打断主流程（fail-safe，同 Audit 桥臂）。

5. **`BoardRegistry` 懒建多板 + 进程内 Mutex 状态，不做持久化（YAGNI）。** `Arc<Mutex<BTreeMap<board_id, BoardAggregator>>>` 按 board_id 隔离多个看板，`get_or_create` 懒建，`snapshot(board_id)` 对不存在的板返回 None、由 IPC 命令映射成稳定错误码 `board.not_found`（前端据此区分「未开始」与「空板」）。看板是可由事件流重建的派生投影，进程重启后上游重新发事件即可恢复，无需 SQLite 表与 schema 迁移（user_version 维持 9），避免投影与真相双写不一致。

6. **IPC 边界计数用 `u32` 而非 `usize`，领域层保持 `usize`。** specta 禁止导出 bigint 风格类型（usize/isize/i64/u64 等，JS Number 仅 53 位精度，bigint-forbidden）。领域 `BoardCounts`/`total` 用 `usize` 符合 Rust 惯例，`board_snapshot_to_dto` 以 `as u32` 收窄（看板规模远低于 u32 上限），DTO 与生成的 TS 绑定因此都是普通 `number`。时间戳沿用全仓 f64 epoch ms 约定。

7. **状态转移 fail-closed，错误码统一 `board.<reason>` 命名空间。** `BoardError` 四变体：`UnknownRun`（事件作用于从未 RunPlanned 的 run）、`InvalidTransition`（终态后再转移、RunStarted 非 queued→running、RunTerminal 带非终态 status）、`DuplicateRun`（同一 run_id 重复 RunPlanned）、`SnapshotSerialize`（投影序列化失败）。`code()` 产出 `board.unknown_run`/`board.invalid_transition`/`board.duplicate_run`/`board.snapshot_serialize`，与既有 `acp.*`/`orchestr.*`/`checkpoint.*` 命名空间并列，前端可稳定映射文案。`replay` 遇任一非法事件整体回 Err、不返回半成快照。

## 后果

- 新增 `src-tauri/src/orchestr/board.rs`（约 560 行含 9 测试），在 `orchestr/mod.rs` 注册 `pub mod board` 并 re-export 公开类型；改动 `core/eventbus/mod.rs`（+BoardStatus 变体）、`ipc/types.rs`（+BoardRun/BoardCounts/BoardSnapshot/BoardRunStatus DTO 与 board_snapshot_to_dto）、`ipc/commands.rs`（+BoardStatusEvent、get_board_snapshot 命令、emit_domain_event 桥臂、collect_commands/events 登记）、`lib.rs`（构造 `BoardRegistry` 并 `.manage()`）。不改 migrations（user_version 维持 9）、不改 M2S7 Orchestrator、零新 Cargo 依赖。
- IPC 契约：命令 `getBoardSnapshot(boardId): Promise<BoardSnapshot>`（板缺如 reject `board.not_found`），事件频道 `board-status-event` 载荷 `{ snapshot: BoardSnapshot }`；TS 绑定由 debug 构建自动重生成（bindings.ts 禁手改，CI `bindings_export_is_representable` 防漂移），BoardCounts 六计数与 total 均为 `number`、BoardRunStatus 为 `"queued"|"running"|"succeeded"|"failed"|"cancelled"` 联合、字段全 camelCase。
- 9 个离线单测覆盖：planned 初始计数、全生命周期五态计数与 all_terminal、部分失败仍产出合法快照、非法转移拒绝、非终态 RunTerminal 拒绝、replay 确定性、replay 失败无半态、Registry 多板隔离 + 总线发布 JSON、board.* 错误码稳定性。全量 Rust lib **378 passed**（基线 369 + 本卡 9，零回归）；`clippy --all-targets -D warnings` 净；`cargo fmt --all --check` 净；license header **221 source files OK**（220 + 新文件）。
- 踩坑：①初版测试断言全生命周期 `seq==9`，实际是 10 次成功 apply（3 planned + 2 started + 2 审批 + 3 terminal），实现「每次成功投影 +1」正确，修正断言为 10；②DTO 误用 `usize` 触发 specta bigint-forbidden，统一改 `u32` + 转换函数 `as u32` 后 bindings_export_is_representable 通过；③初版给 `BoardLifecycleEvent` 写了私有 `run_id()` 辅助但各 match 臂已自行解构，删除唯一调用后成为死代码（dead_code 警告），连同未用的三个 DTO 导入一并清除才过 clippy -D warnings；④手写 `Debug` 时曾误把方法名写成 `fn Debug`（应为 `fn fmt`），落盘即修。
- 边界与留存：①本卡只交付后端聚合 + IPC 契约与事件，**看板 React UI（消费 board:status、seq 缺口检测、断连对账）是 M2S10 的职责**；②当前没有任何生产代码实际发布 `BoardLifecycleEvent`——编排器（M2S7）与 ACP 执行器的对接在后续 Story 把 run 生命周期接到 `BoardRegistry::apply_and_publish` 才端到端打通，本卡用单测驱动事件流验证；③Registry 是进程内状态，多窗口/多进程并发（未来）需要跨进程事件源或租约，单进程模型下足够；④未做事件历史持久化与时间旅行查询（YAGNI），仅保留当前折叠快照 + 可由上游重放的能力。
