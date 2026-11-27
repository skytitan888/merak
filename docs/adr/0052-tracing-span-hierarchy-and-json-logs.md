# ADR-0052：自研 tracing span 层级与结构化 JSON 日志（M1S1）

- 状态：Accepted
- 日期：2026-11-27
- 关联：[ADR-0016 自研结构化日志底座](./0016-self-built-structured-logging.md)、M1S1 可观测性升级、M1 退出标准（任务日志可聚合）

## 背景

E1S6（ADR-0016）在零联网约束下用 `tracing` facade 自研了 `FileSubscriber` 与
滚动文件 writer，但明确不维护 span 树：`new_span` 恒返回占位 id，`enter/exit` 为空，
span 上下文只能通过 `record!` 平铺字段。M1S1 要求：

1. 一次任务的日志可按 span 聚合（如 `task > tool_call > approval` 的层级关系）；
2. 提供结构化 JSON 落盘开关，每行可被 `jq` 解析；
3. `redact_secrets` 脱敏在新格式下不回归。

本地 cargo 缓存只有 `tracing`/`tracing-core`/`tracing-attributes` 三件套，
无 `tracing-subscriber`/`tracing-appender`；叠加 SChannel 凭据故障无法联网装包。
卡面授权「缺失且需联网时维持自研」，故继续在 ADR-0016 的自研 subscriber 上扩展，
不引入外部 crate。

## 决策

### 1. 进程内 span 注册表 + 线程本地当前 span 栈

- `SpanRegistry`（`Mutex` 保护）：`AtomicU64` 从 id=2 起分配（避开 M0 占位 id=1），
  保存 `SpanData { name, parent, fields }`；`new_span` 时 parent 取
  `Attributes::parent()` 或线程本地栈顶；`drop_span` 清理，避免长期运行内存增长。
- `thread_local! CURRENT_SPANS: RefCell<Vec<Id>>`：`enter` 压栈、`exit` 弹栈，
  只存 id，真实数据在注册表，职责分离。exit 对错配做防御性移除而非 panic。
- `chain(leaf)` 沿 parent 链从外到内返回 span 名路径与合并字段（内层键覆盖外层同名键，
  外层独有键保留），带 1024 深度兜底防异常成环。

### 2. 两种输出格式，text 向后兼容

- 默认 `LogFormat::Text`：在 E1S6 行格式基础上，有当前 span 时追加
  `spans="outer>inner"` 与 `span.<key>=<value>`，事件自身字段仍裸 `key=value`；
  无 span 时输出与历史完全一致，旧日志解析不受影响。
- `LogFormat::Json`（`MERAK_LOG_FORMAT=json`）：每行一个独立 JSON 对象，字段名稳定
  `{ts,level,target,spans:[...],message,fields:{...}}`，span 字段在 `fields` 内带
  `span.` 前缀；可直接 `jq` 聚合。
- 格式开关走环境变量而非 AppConfig：core logging 保持 tauri-free，不读配置仓储，
  也省一次 JSON schema 迁移。`parse_format` 是纯函数，仅精确匹配 `json`
  （忽略大小写/空白）切 JSON，任何非法值安全回落 text。

### 3. 脱敏仍在最终字符串收口，两种格式都过

渲染拆成纯函数 `render_text_line`/`render_json_line`（不含脱敏，便于单测），
`FileSubscriber::render_event` 在拿到最终行后统一调 `redact_secrets`。
JSON 模式是「序列化→对整行脱敏」，因此既保持每行可被 `jq` 解析，又保证
`sk-` 密钥与 `Authorization: Bearer` 绝不落盘，E1S6 的红队不变量测试继续守护。

### 4. 测试不依赖全局 subscriber

全局 `set_global_default` 只能调一次，单测里难隔离。因此：

- 渲染/格式解析/span 链全部抽成纯函数直接单测；
- Subscriber 集成用 `tracing::dispatcher::with_default(&Dispatch::new(subscriber), …)`
  做局部 dispatch，在闭包内 `info_span!` + `enter` 驱动完整
  new_span/enter/event/exit/drop 路径，不污染全局状态。

## 后果

- 正向：零新依赖即可按 span 聚合一次任务的完整日志；JSON 行满足 `jq` 解析与后续
  日志采集；text 完全向后兼容；span drop 清理无内存泄漏。
- 边界：
  - span 字段经 `record_debug` 渲染为字符串，JSON 内也是字符串类型，不保留原始标量类型；
  - `record_follows_from` 因果链接仍是 no-op（当前模型只展示 parent 链，需要时再扩展）；
  - JSON 开关仅 env，无设置界面；运行期切换需重启进程（与 `MERAK_LOG` 级别开关一致）；
  - 跨线程 span 上下文不传播（thread_local 语义），异步任务需在各自线程内 enter，
    这是自研 subscriber 相对 `tracing-subscriber` 的能力差距，记入后续可观测性增强。
- 测试：`core::logging` 由 8 个增至 14 个（新增 format 解析、text/JSON 渲染、
  双格式 redact、span 链覆盖、局部 dispatch 集成共 6 个），全量 lib 268 passed。
