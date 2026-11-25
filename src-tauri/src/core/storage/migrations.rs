//! 数据库 schema 与版本迁移。
//!
//! 设计：
//! - 迁移用 `rusqlite_migration`，schema 版本由库内部维护（SQLite `PRAGMA user_version`），
//!   每个迁移是一个不可变的 `M::up(...)`，**一经发布永不原地修改**，只能新增迁移。
//! - M0 只有 schema v1（索引从 1 起），四张核心表均为后续 Story 的持久化底座：
//!   `sessions`/`messages`（E4S5 会话）、`audit_events`（E3S5 审计）、`checkpoints`（回滚点，M1 接面）。
//! - 时间戳统一存 `REAL`，承载 Unix epoch 毫秒（与 IPC 的 f64 约定同源，见 `ipc::types` 模块头）。
//!   不用 64 位整数：跨 IPC 受 specta bigint-forbidden 限制，且 epoch ms 在 2^53 内毫秒无损。
//! - ID 一律 `TEXT`（应用层生成字符串 id，M0 不绑定 uuid 生成器）。
//! - 每张表显式 `STRICT` 不可用（SQLite 版本由 bundled 决定），改用显式类型 + NOT NULL 约束；
//!   外键在连接层 `PRAGMA foreign_keys = ON` 开启（见 [`super::Db::open`]）。

use rusqlite_migration::{Migrations, M};

/// schema v1 建表 SQL。单个迁移内用分号分隔多条语句，rusqlite_migration 在一个事务内执行。
const SCHEMA_V1: &str = "
CREATE TABLE sessions (
    id          TEXT PRIMARY KEY,
    title       TEXT NOT NULL,
    created_at  REAL NOT NULL,
    updated_at  REAL NOT NULL
);

CREATE TABLE messages (
    id          TEXT PRIMARY KEY,
    session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('user', 'assistant', 'system', 'tool')),
    content     TEXT NOT NULL,
    created_at  REAL NOT NULL
);
CREATE INDEX idx_messages_session ON messages(session_id, created_at);

CREATE TABLE audit_events (
    id             TEXT PRIMARY KEY,
    ts             REAL NOT NULL,
    action         TEXT NOT NULL,
    target         TEXT NOT NULL,
    decision       TEXT NOT NULL CHECK (decision IN ('allow', 'ask', 'deny')),
    result         TEXT NOT NULL,
    session_id     TEXT,
    checkpoint_id  TEXT
);
CREATE INDEX idx_audit_ts ON audit_events(ts);
CREATE INDEX idx_audit_action ON audit_events(action);

CREATE TABLE checkpoints (
    id          TEXT PRIMARY KEY,
    session_id  TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    label       TEXT NOT NULL,
    created_at  REAL NOT NULL,
    payload     TEXT NOT NULL
);
CREATE INDEX idx_checkpoints_session ON checkpoints(session_id, created_at);
";

/// schema v2：MCP server 配置（E5S2）。
///
/// 安全边界：本表只存非敏感数据。
/// - `env_json`：明文环境变量（JSON 对象），只允许放非密钥值；
/// - `secret_env_keys_json`：需要从保险库注入的环境变量**键名数组**（JSON 数组），
///   对应值只存在 SecretStore（keyring），键约定 `mcp.<server_id>.env.<var>`，
///   数据库与配置文件里永不出现密钥值。
const SCHEMA_V2: &str = "
CREATE TABLE mcp_servers (
    id                     TEXT PRIMARY KEY,
    display_name           TEXT NOT NULL,
    command                TEXT NOT NULL,
    args_json              TEXT NOT NULL DEFAULT '[]',
    env_json               TEXT NOT NULL DEFAULT '{}',
    secret_env_keys_json   TEXT NOT NULL DEFAULT '[]',
    created_at             REAL NOT NULL,
    updated_at             REAL NOT NULL
);
";

/// schema v3：模型 provider 配置（E4S2）。
///
/// 安全边界与 v2 `mcp_servers` 一致，本表只存非敏感数据：
/// - `kind`：厂商线值 `openai` / `anthropic` / `openai_compatible`；
/// - `base_url`：自定义端点（可空），官方厂商为 null 走内置默认端点；
/// - `secret_keys_json`：需要从保险库注入的密钥**键名数组**（M0 固定单个 `api_key`），
///   对应值只存在 SecretStore（keyring），键约定 `provider.<id>.api_key`，
///   数据库、配置文件、日志里永不出现密钥值；
/// - `default_model`：该 provider 的默认/最近选用模型 id，非敏感。
const SCHEMA_V3: &str = "
CREATE TABLE provider_configs (
    id                TEXT PRIMARY KEY,
    display_name      TEXT NOT NULL,
    kind              TEXT NOT NULL CHECK (kind IN ('openai', 'anthropic', 'openai_compatible')),
    base_url          TEXT,
    secret_keys_json  TEXT NOT NULL DEFAULT '[]',
    default_model     TEXT,
    created_at        REAL NOT NULL,
    updated_at        REAL NOT NULL
);
";

/// schema v4：timeline 步骤节点持久化（M1S9 / F2）。
///
/// - 节点的完整强类型形态以 `node_json`（camelCase JSON，与前端 `TimelineNode` 逐字段对齐）
///   为唯一真相源落库；`seq`/`session_id` 仅作查询/排序/外键的冗余列，不拆平全部字段，
///   避免节点类型演进时反复改表。
/// - 主键是节点 `id`：同一 id 的 running→done/error 走 upsert（ON CONFLICT 覆盖），
///   与前端按 id upsert 的合并语义一致，重放时只保留终态、不会重复。
/// - 外键挂 sessions 并 `ON DELETE CASCADE`：删除会话连同其时间线一起清理（同 messages）。
/// - 时间列沿用全仓 REAL（Unix epoch 毫秒）约定；seq 是应用层单调序号，用 INTEGER。
const SCHEMA_V4: &str = "
CREATE TABLE timeline_nodes (
    id          TEXT PRIMARY KEY,
    session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    seq         INTEGER NOT NULL,
    node_json   TEXT NOT NULL,
    created_at  REAL NOT NULL
);
CREATE INDEX idx_timeline_nodes_session ON timeline_nodes(session_id, seq, id);
";

/// schema v5：非 git 目录的通用快照（M1S18 / F4 通用场景）。
///
/// - 与 v1 `checkpoints`（git worktree 检查点）分表：后者 payload 是 git commit+blob 清单，
///   本表记录一次**目录复制快照**的元数据（托管副本路径 + 文件数），字节一致性在回滚时
///   逐文件对拍保证，不依赖 git，也不引入哈希 crate。
/// - `source_dir`：被快照的用户目录绝对路径；`snapshot_dir`：应用数据目录下的托管副本。
/// - 外键挂 sessions 并 `ON DELETE CASCADE`：删会话清表行（磁盘副本的孤儿回收留启动对账）。
/// - 时间列沿用全仓 REAL（Unix epoch 毫秒）；file_count 用 INTEGER。
const SCHEMA_V5: &str = "
CREATE TABLE directory_snapshots (
    id            TEXT PRIMARY KEY,
    session_id    TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    label         TEXT NOT NULL,
    source_dir    TEXT NOT NULL,
    snapshot_dir  TEXT NOT NULL,
    file_count    INTEGER NOT NULL,
    created_at    REAL NOT NULL
);
CREATE INDEX idx_directory_snapshots_session ON directory_snapshots(session_id, created_at);
";

/// schema v6：本地 MCP server 能力白名单（M1S20 / F6）。
///
/// 安全模型（最小权限默认开）：
/// - 每个授权是 `(tool, scope)` 二元组：`tool` 是本机能力名（read_directory/read_text_file/
///   list_applications），`scope` 是该能力允许触及的根目录（词法归一后的绝对路径）；
///   表为空时一切本机能力调用都被拒绝，不存在隐式放行。
/// - 复合主键让重复授权幂等（ON CONFLICT 刷新 created_at），不引入自增 id。
/// - 只存非敏感的路径/能力名，无密钥；时间列沿用全仓 REAL（Unix epoch 毫秒）。
const SCHEMA_V6: &str = "
CREATE TABLE local_mcp_grants (
    tool        TEXT NOT NULL,
    scope       TEXT NOT NULL,
    created_at  REAL NOT NULL,
    PRIMARY KEY (tool, scope)
);
";

/// 构建全量迁移序列。新增 schema 版本时向 Vec 末尾追加 `M::up(...)`，禁止改动既有项。
#[must_use]
pub fn migrations() -> Migrations<'static> {
    Migrations::new(vec![
        M::up(SCHEMA_V1),
        M::up(SCHEMA_V2),
        M::up(SCHEMA_V3),
        M::up(SCHEMA_V4),
        M::up(SCHEMA_V5),
        M::up(SCHEMA_V6),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn migration_creates_all_tables_at_latest_version() {
        let mut conn = Connection::open_in_memory().unwrap();
        let m = migrations();
        m.to_latest(&mut conn).unwrap();

        // v1 四张表 + v2 mcp_servers 都应存在。
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for expected in [
            "audit_events",
            "checkpoints",
            "directory_snapshots",
            "local_mcp_grants",
            "mcp_servers",
            "messages",
            "provider_configs",
            "sessions",
            "timeline_nodes",
        ] {
            assert!(
                tables.contains(&expected.to_string()),
                "missing table {expected}"
            );
        }

        // 迁移版本停在 6。
        let user_version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(user_version, 6);
    }

    #[test]
    fn migration_is_idempotent_on_reopen() {
        // 同一迁移序列对已迁移库再次 to_latest 应无操作、无报错。
        let mut conn = Connection::open_in_memory().unwrap();
        migrations().to_latest(&mut conn).unwrap();
        migrations().to_latest(&mut conn).unwrap();
        let user_version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(user_version, 6);
    }
}
