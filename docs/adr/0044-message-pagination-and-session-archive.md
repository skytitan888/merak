# 0044. 历史消息分页与会话软归档

- 状态：Accepted
- 日期：2026-11-26
- 关联：M1S23、F9（会话性能）、ADR-0043（FTS5 搜索）、ADR-0015（会话存储）
- 范围：`core/session`、`ipc`、`src/features/sessions`

## 背景

M0 的会话存储一次性 `get_session_messages` 全量返回、`list_sessions` 不区分活跃与归档。随着大会话与 100+ 会话规模，两个问题需要在 M1 收口：

1. 大会话历史全量挂载会让首屏与渲染随消息数线性变重，需要滚动到顶增量加载更早消息。
2. 用户需要「归档」软删除：从默认列表隐藏但不丢数据、可恢复，并让搜索默认不命中已归档会话。

卡面文字写「user_version 3→4」，但落地时 schema 已在 v7（M1S22 FTS5），实际迁移是 SQLite `user_version` 7→8（SCHEMA_V8）。这与 M1S15 的 AppConfig JSON schema 1→2 是两套独立版本号，互不影响。

## 决策

### 1. 归档用加列软删除，不新建表、不级联消息

SCHEMA_V8 仅 `ALTER TABLE sessions ADD COLUMN archived INTEGER NOT NULL DEFAULT 0`，加部分索引
`idx_sessions_active_recent ON sessions(updated_at DESC) WHERE archived = 0` 服务默认列表。
归档只翻转标记，消息与外键（`messages.session_id`、审计/时间线引用）原样保留，恢复即置回 0。
FTS5 触发器只同步标题、不读 archived，因此迁移无需改触发器。

### 2. 列表范围是显式三态枚举，默认只看活跃

新增 `SessionArchiveScope { Active, Archived, All }`（serde snake_case，默认 Active）。
`list_sessions(query, scope)` 的 FTS / LIKE / 全量三条路径统一叠加 `archived` 过滤：
Active 只看未归档、Archived 只看已归档、All 不过滤。搜索因此天然尊重当前范围，
默认视图与默认搜索都不会泄露已归档会话。IPC 入参用 `Option<SessionArchiveScopeDto>`，
缺省归一 Active，保持对旧调用方的向后兼容。

### 3. 分页用 offset 窗口，倒序取窗、正序返回

`list_messages_page(session_id, limit, offset)` 的 offset 从**最新消息起算**：
SQL 先 `ORDER BY created_at DESC, rowid DESC LIMIT ? OFFSET ?` 取倒序窗口，再 `reverse()`
翻成时间正序返回，配合 `total` 与 `has_more`（用 u64 加法防溢出）。前端首载拉最新一页
（PAGE_SIZE=20），滚动到顶以「已加载条数」为下一页 offset 向更早翻页。原全量
`list_messages` 保留给内部/测试，IPC 新增 `get_session_messages_page` 而非改旧命令签名。

### 4. 前端前插保持视觉位置，归档是可逆的显式动作

`useChat` 维护 `hasMoreHistory/loadingOlder/loadOlder`，更早一页整体前插；`MessageList`
在 onScroll 触顶（阈值 24px）或显式「加载更早消息」按钮触发，前插前记录滚动几何、
`useLayoutEffect` 按新旧 scrollHeight 差值还原 scrollTop，避免列表跳动。
`useSessions` 增加 `archive/restore/archiveScope/setArchiveScope`，侧栏用活跃/已归档/全部
分段按钮（aria-pressed）+ 每行归档/恢复按钮；归档不弹二次确认（可逆、不删数据），
硬删除仍走原 Modal 二次确认。

### 5. 零新依赖、IPC 与绑定自动收敛

不引入游标库或无限滚动库，分页是纯 limit/offset + 前端状态。新增 IPC DTO/命令经
specta 自动导出 bindings（`MessagePage/MessagePageInput/SessionArchiveScopeDto`、
`archiveSession/restoreSession/getSessionMessagesPage`），SessionSummary 增加
`archived` 布尔，前端类型再导出同步补齐。

## 后果

- 归档不级联消息、不清理 FTS 行，归档会话在 All/Archived 范围仍可被标题搜索命中，符合「不丢数据」。
- offset 深翻在极大历史下会有线性扫描成本，M1 页大小 20 足够；keyset 游标留作后续性能优化。
- 分页只覆盖消息列表，时间线/审计的重放各自有独立查询，不受本卡影响。
- 前端 jsdom 不做真实滚动布局，触顶自动加载的几何还原靠逻辑单测覆盖，真机滚动行为留 WebView E2E（M1S2）。
- 软归档与硬删除并存：归档可逆、删除不可撤销，UI 上用不同动作与确认强度区分。
