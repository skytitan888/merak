# ADR-0015：会话与消息的本地持久化（E4S5）

- 状态：Accepted
- 日期：2026-11-22
- 关联：拆解文档 §3 E4S5；ADR-0006（rusqlite 本地持久化）、ADR-0010（对话运行时与流式）；M0 Story E4S5

## 背景

E4S4 的对话运行时把单会话消息全留在内存，重启即失。E4S5 要在不改动流式链路语义的前提下，
把多会话的新建/列表/重命名/删除与消息持久化落到 ADR-0006 已建好的 SQLite 库，做到重启完整恢复。
约束与既有事实：

- schema 迁移 v1 已建好 `sessions`/`messages` 两表：`messages.session_id` 外键 `ON DELETE CASCADE`，
  role 受 `CHECK(role IN ('user','assistant','system','tool'))` 约束，索引 `idx_messages_session(session_id, created_at)`。
  本 Story 不新增迁移、不动 `user_version`（保持 3），迁移测试的表清单/版本断言原样保留。
- core 层纯 Rust、不依赖 tauri；领域类型与 IPC DTO 的互转只能在传输层做。
- 时间戳统一是 Unix epoch 毫秒 `f64`（specta bigint-forbidden），id 在既有代码里全由调用方给字符串，
  全仓没有 uuid/nanoid 依赖，`ipc/types.rs` 注释明确"uuid crate 留待按需要引入"。
- ChatRuntime 是 Tauri managed state，构造发生在 Db 打开之前（Builder 链前），而仓储必须在 setup
  内 Db 打开后才能建——两者生命周期错位，需要显式接线。

## 决策

### 1. 仓储持 Arc<Db> 而非借用，成为可共享的 managed state

`SessionStore{db: Arc<Db>, now: Box<dyn Fn()->f64>, id_seq: AtomicU64}` 采用 AuditStore 的
`Arc<Db>` 持有风格（而非 McpConfigStore 的 `&'a Db` 借用——后者因还要借 vault 才需要生命周期，
会话无密钥、不需要 vault）。这样仓储是 `'static + Send + Sync`，同一个实例既能经
`State<SessionStore>` 注入 IPC 命令，又能 `Arc::clone` 进 ChatRuntime 做流内落库。
时钟用可注入 `Box<dyn Fn>`，测试经 `with_clock(fixed_now)` 钉死时间。

### 2. 不引 uuid：时间戳 + 进程内自增序号生成 id

新增依赖要过依赖阶梯评审，而 M0 是单机单进程本地库，没有分布式/多写入方冲突。id 用
`format!("{prefix}-{}-{seq}", now() as u64, id_seq.fetch_add(1, Relaxed))` 生成，会话前缀
`merak-session`、消息 `merak-msg`：毫秒时间戳保证跨重启不撞，AtomicU64 序号保证同一毫秒内唯一，
前缀让 id 自描述实体类型。若未来引入同步/多端合并再评估 uuid。

### 3. 消息落库分两层：用户消息在命令层，assistant 在流收尾

- 用户消息：`send_message` 命令在调运行时之前先 `append_message(User)`，命令级失败（会话不存在、
  空内容）直接回 AppError，不会发起一个无法落库的流。
- assistant 消息：ChatRuntime 经 builder `with_store(store)` 获得 `Option<Arc<SessionStore>>`，
  `run_stream` 在 TextDelta 回调里一边发 StreamChunk 一边累积全文，收尾时 `persist_assistant` 落库。
  构造体默认 `store: None`，`new_mock`/`with_provider` 签名与 ADR-0010 的既有测试完全不变。
- 延续 ADR-0010"取消不是错误"：Ok 与 Cancelled 两条收尾路径都落库已生成的 assistant 文本，
  只有非取消错误才只发 StreamError、不留半成品消息。落库本身失败用 `eprintln!` 记录但不打断流收尾
  （E1S6 日志底座落地后接正式管线），避免持久化故障把已完成的流变成用户可见错误。

### 4. 自动标题：首条用户消息替换默认标题，仓储内单事务完成

免登录态没有"给会话起名"的前置动作，新会话统一落默认标题 `"New chat"`。首条 User 消息落库时，
若标题仍是默认值且该会话此前无消息，在同一事务内把标题替换为正文前 30 字符（超长加 `…`），
否则只刷新 `updated_at`。列表因此始终能展示有区分度的标题，无需前端额外维护。

### 5. 本地搜索用 instr+lower 做等价 LIKE，100+ 性能验证挂 M1

`list_sessions(query)` 的过滤条件是
`(?1 IS NULL OR instr(lower(s.title), lower(?1)) > 0)`，空白 query 绑定 NULL 等同全量。
选 `instr` 而非 `LIKE` 是免去 `%`/`_` 转义义务，语义仍是 M0 验收要求的"先做 LIKE"子串匹配。
M0 规模是本地数十量级、走全表扫描可接受；拆解文档明确的"100+ 会话性能验证"连同 FTS 方案一起挂 M1，
本 Story 不提前建索引或引 FTS5（YAGNI）。

### 6. 角色枚举实现标准 FromStr，core 与 IPC 各有一套类型

core 的 `session::Role` 实现 `std::str::FromStr`（Err 用领域 `SessionError` 而非关联类型的 Infallible，
对齐 `ProviderKind` 的既有做法），未知线值归 `Invalid` 而非静默兜底——role 受 CHECK 约束，库里出现
未知值本身就是数据损坏。IPC 层复用既有 DTO `MessageRole`/`ChatMessage`/`SessionSummary`，不新建传输类型，
core↔DTO 转换函数集中在 commands.rs；provider 栈那套 `providers::types::Role` 是第三方线值模型，
两套类型不混用。

### 7. 装配移入 setup，消解 ChatRuntime 与 Db 的生命周期错位

lib.rs 删掉 Builder 链前的 `ChatRuntime::new_mock(...).manage()`，改在 setup 内 Db 打开之后构造
`SessionStore`，再 `ChatRuntime::new_mock(bus).with_store(store)`，把 session_store 与 chat_runtime
分别 manage。事件总线仍在链前构造并 manage（它不依赖 Db）。

## 后果

- 优点：流式语义零改动（ADR-0010 的 6 个运行时测试不动，只新增 1 个持久化测试）；重启恢复由
  SQLite 外键级联与单事务写入天然保证；无新增第三方依赖；仓储/运行时/前端三层职责清晰，
  真实 provider 接入时只需替换 ChatRuntime 的 provider，持久化路径不变。
- 代价：ChatRuntime 多了一个 `Option<store>` 字段与一条 builder，内存-only 的测试路径要靠
  `store: None` 表达；前端 useChat 从"自生成 sessionId 的自治 hook"变成受控 hook
  （`useChat({sessionId, onMessagesSettled})`），首载选择/删除切换的编排上移到 ChatView。
- 已知边界：对话仍走 MockProvider，ProviderRegistry 真实 provider 与 ChatRuntime 的接线是独立集成项
  （E4S4 复核已记录）；消息历史一次性全量加载、无分页；自动滚底"用户上翻不拉回"与 LIKE 100+ 性能
  验证均挂 M1。

## 验证

- `cargo test --no-fail-fast`：lib 111（新增 10 个 SessionStore 仓储测试覆盖默认/裁剪标题、
  rename/delete 级联与 NotFound、自动标题与截断、缺会话/空内容报错、消息时序与 role 往返、
  LIKE 搜索与排序计数、id 唯一前缀；新增 1 个 `completed_stream_persists_full_assistant_message`
  覆盖流收尾落库）+ mcp E2E 4 + rmcp spike 1 + 真实端点冒烟 2 = 118 passed / 0 failed。
- `clippy --all-targets -D warnings` 净（过程把固有 `from_str` 改成标准 FromStr 以满足
  should_implement_trait）、`cargo fmt --check` 净、`pnpm lint:web`（tsc strict + eslint + prettier）净。
- 前端 react-hooks 规则：effect 内 setState 全部置于异步路径（await 之后或微任务），ref 写入只在
  effect 内；noUncheckedIndexedAccess 下数组首项访问显式 `?.id ?? null`。
- 真实 WebView 的重启恢复人工验证留 `pnpm tauri:dev` 走查，自动化证据以仓储单测 + 流持久化单测 + 门禁为准。
