# ADR-0043：会话标题 FTS5 trigram 索引与 LIKE 回退搜索

- 状态：Accepted
- 日期：2026-11-25
- 关联：M1S22（卡 24f25cb0，F9 性能）、ADR-0015（100+ 会话搜索性能递延）、SCHEMA_V7 迁移、`core/session/store.rs`、`core/storage/migrations.rs`

## 背景

M0 的 `SessionStore::list_sessions` 用 `instr(lower(title), lower(?))` 做全表子串匹配，ADR-0015
明确把「100+ 会话搜索 P95 <1s」递延到 M1。M1S22 卡 prompt 要求引入 SQLite FTS5 虚拟表与触发器，
替换 LIKE 路径，并验证中文可检索性与旧结果不回归。

开工前用一次性集成测试（验证后删除）确认两件环境事实：bundled rusqlite 0.41.1 自带的
SQLite 3.54.1 编译进了 FTS5，且 `tokenize='trigram'` 对中文 3 字片段（如「设计评」）与英文
大小写不敏感子串（如「SESSION」）都能命中；但 **trigram 对短于 3 字符的查询返回 0 命中**。

另注：卡 prompt 写的「user_version 3→4」是过期信息（与 M1S15 卡面同类错误）。本 Story 落地时
schema 已在 v6，实际迁移是 **SQLite user_version 6→7（SCHEMA_V7）**；这与 AppConfig 的 JSON
schema 版本（M1S15 的 1→2）是两套独立版本号，互不影响。

## 决策

1. **按查询长度双路径，而非全量替换 LIKE。** trim 后字符数 ≥3 走 FTS5 trigram MATCH（索引路径，
   满足 100+ 会话 <1s）；1–2 字符回退原 `instr(lower(...))` 子串匹配（trigram 物理上无法表达
   不足 3 字符的模式）；None/空白仍列全部。这样旧 LIKE 的全部可观察结果保持零回归，短查询不丢结果。
2. **普通 contentful FTS 表 + 行级触发器同步，不采用 external-content 形态。** 建独立
   `sessions_fts(title, session_id UNINDEXED, tokenize='trigram')`，rowid 与 `sessions.rowid`
   对齐，三个 AFTER 触发器（INSERT/DELETE/UPDATE）维护；迁移末尾一条 `INSERT ... SELECT`
   一次性回填既有会话（全新安装时 sessions 为空，语句无副作用）。external-content/contentless
   表要求用 FTS5 `'delete'` 特殊命令同步删除，该命令对普通 contentful 表会报 SQL logic error
   （实测曾因此导致 13 个既有测试全挂），普通表直接 `DELETE ... WHERE rowid=` 更简单可靠。
3. **MATCH 查询用双引号短语并转义内部双引号**（`"..."` 中 `"` 翻倍为 `""`），把用户输入当作
   纯文本短语而非 FTS 布尔语法，杜绝查询文本注入 FTS 操作符。
4. **零新依赖。** FTS5/trigram 由现有 `rusqlite = { features = ["bundled"] }` 的 SQLite 编译产物
   直接提供，不增加 crate；不引入 unicode61 自定义分词或外部分词器，trigram 对 CJK 按字符
   n-gram 工作，天然支持中文子串。
5. **性能与对拍同时入测试。** 构造 120 个会话，对同一 3 字关键词重复 20 次 FTS 查询，每次断言
   耗时 <1s；并把 FTS 命中 id 集合与直接 `instr(lower(...))` 的命中集合做 HashSet 对拍，
   从机制上保证两条路径语义一致。另补触发器同步测试（重命名后旧标题不命中、新标题命中；
   删除会话 FTS 行同步消失）与短查询回退测试。
6. **不改 IPC/前端/bindings。** `list_sessions(Option<&str>)` 签名与返回类型不变，性能提升对
   `ipc::list_sessions` 命令与 `useSessions` 完全透明；本 Story 无 specta 类型变更。

## 后果

- 正面：100+ 会话搜索走索引，标题子串（含中文）毫秒级；触发器在同事务内同步，FTS 与基表不会
  漂移；短查询经 LIKE 回退无结果缺口；升级路径自动回填，无需手动重建索引。
- 代价/边界：FTS 表冗余存储一份标题，写入路径多三个触发器（会话写入频率低，可忽略）；trigram
  索引对极短词无意义，靠回退兜底；本 Story 只索引会话标题，消息内容全文检索不在范围内
  （卡 prompt 标注为「评估 messages 内容范围」，当前会话列表搜索仅需标题，消息级 FTS 留后续）；
  性能断言基于本机 in-memory 库，CI Windows runner 复跑同测试作为持续门禁。
- 复用提示：后续若要索引 messages，可沿用同一 contentful + 触发器 + 回填模式，不要对普通 FTS
  表使用 `'delete'` 命令。
