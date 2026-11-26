// SPDX-License-Identifier: MIT

//! 本地 MCP server 能力白名单与工具目录（M1S20 / F6）。
//!
//! 安全模型（最小权限默认开，见 ADR-0041）：
//! - 本机能力（读目录/读文本文件/列应用）不是默认可用：每个 `(tool, scope)` 二元组必须
//!   经白名单显式授权（落 `local_mcp_grants` 表，schema v6）；表为空时一切调用被拒。
//! - `scope` 是词法归一后的绝对目录；调用方给出的目标路径经同一归一逻辑后，必须落在某个
//!   已授权 scope 之内（等于 scope 或其后代）才放行。刻意不 `canonicalize`：沙箱/junction
//!   环境下解析物理路径会破坏逻辑隔离（同 `core::paths::is_repo` 的取舍）。
//! - 本模块是纯 Rust（无 tauri、无 async、无 mcp app 层类型），便于确定性单测；真正的
//!   `ToolBackend` 实现放在 app 层 `crate::mcp::local_backend`，避免 core→mcp 反向依赖。

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::error::{McpConfigError, McpConfigResult};
use crate::core::storage::Db;

/// 保留 server id：Merak 内置的 in-process 本地能力后端，不对应任何 stdio 子进程。
pub const LOCAL_SERVER_ID: &str = "merak-local";

/// 一个本机能力的静态描述（工具目录的单一数据源，app 层与 IPC 共用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalToolDescriptor {
    /// 工具名（白名单 `tool` 列取值与 MCP 调用的 tool 名）。
    pub name: &'static str,
    /// 人类可读描述（中/英稳定文案，不随环境变化）。
    pub description: &'static str,
    /// 入参 JSON Schema 字符串（specta bigint 无关，全字符串/数字受限入参）。
    pub input_schema_json: &'static str,
}

/// 内置工具目录：顺序即 `list_tools` 的暴露顺序。
///
/// 三个能力全部只读、全部 scope 受限；写/执行类本机能力不在 M1 范围（越权控制见 M1S21）。
pub const LOCAL_TOOL_CATALOG: &[LocalToolDescriptor] = &[
    LocalToolDescriptor {
        name: "read_directory",
        description: "列出已授权目录的一层条目（文件/子目录名与类型）",
        input_schema_json: r#"{"type":"object","properties":{"path":{"type":"string","description":"绝对目录路径"}},"required":["path"]}"#,
    },
    LocalToolDescriptor {
        name: "read_text_file",
        description: "读取已授权目录内的文本文件内容（默认上限 1 MiB）",
        input_schema_json: r#"{"type":"object","properties":{"path":{"type":"string","description":"绝对文件路径"},"max_bytes":{"type":"integer","minimum":1,"description":"可选读取上限字节数"}},"required":["path"]}"#,
    },
    LocalToolDescriptor {
        name: "list_applications",
        description: "列出已授权应用目录的一层子目录（每个视为一个应用入口）",
        input_schema_json: r#"{"type":"object","properties":{"path":{"type":"string","description":"绝对应用根目录"}},"required":["path"]}"#,
    },
];

/// 一条白名单授权记录（对应 `local_mcp_grants` 一行）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalGrant {
    pub tool: String,
    /// 词法归一后的绝对目录路径。
    pub scope: String,
    pub created_at: f64,
}

/// 本地能力域错误；稳定码供 IPC 映射与前端分支。
#[derive(Debug, thiserror::Error)]
pub enum LocalCapabilityError {
    /// 入参不合法（空路径/相对路径/含 `..`/未知工具等）。
    #[error("invalid local capability argument: {0}")]
    Invalid(String),
    /// 目标路径不在该工具的任何已授权 scope 内（最小权限拦截）。
    #[error("path not covered by any granted scope for tool {tool}: {path}")]
    NotGranted { tool: String, path: String },
    /// 文件系统操作失败。
    #[error("local capability io failure: {0}")]
    Io(String),
    /// 持久化层失败。
    #[error("local capability storage failure: {0}")]
    Storage(String),
}

impl LocalCapabilityError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            LocalCapabilityError::Invalid(_) => "mcp.local.invalid_argument",
            LocalCapabilityError::NotGranted { .. } => "mcp.local.not_granted",
            LocalCapabilityError::Io(_) => "mcp.local.io_error",
            LocalCapabilityError::Storage(_) => "mcp.local.storage_error",
        }
    }
}

impl From<crate::core::storage::StorageError> for LocalCapabilityError {
    fn from(e: crate::core::storage::StorageError) -> Self {
        LocalCapabilityError::Storage(e.to_string())
    }
}

impl From<rusqlite::Error> for LocalCapabilityError {
    fn from(e: rusqlite::Error) -> Self {
        LocalCapabilityError::Storage(e.to_string())
    }
}

/// 本地能力结果别名。
pub type LocalCapabilityResult<T> = Result<T, LocalCapabilityError>;

/// 词法归一化一个绝对路径：拒绝相对路径与 `..` 越界，压掉 `.`，统一用 `/` 比较。
///
/// 不触碰文件系统（不 canonicalize），因此对不存在的路径也能判定，且不受 junction 影响。
#[must_use]
pub fn normalize_absolute(path: &str) -> Option<PathBuf> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = Path::new(trimmed);
    if !candidate.is_absolute() {
        return None;
    }
    let mut out = PathBuf::new();
    for component in candidate.components() {
        match component {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            // 显式拒绝父目录跳转：授权判定只接受完全限定、无回溯的绝对路径。
            Component::ParentDir => return None,
            Component::Normal(seg) => out.push(seg),
        }
    }
    Some(out)
}

/// 判断 `target` 是否等于 `scope` 或位于其目录树之内（两者均须已归一化）。
#[must_use]
pub fn is_within(target: &Path, scope: &Path) -> bool {
    if target == scope {
        return true;
    }
    target.starts_with(scope)
}

/// 物理路径逃逸护栏（M1S21，防御纵深）：在词法白名单判定之外，再用 `canonicalize`
/// 解析符号链接/junction 后的真实路径，确认目标确实落在某个已授权 scope 的真实目录树内。
///
/// 与词法层（[`is_within`]）的分工：词法层不碰文件系统、对不存在路径也能判；本函数只在
/// 目标与 scope 都真实存在时生效，用于堵住「scope 内的 symlink 指向 scope 外」这类词法层
/// 看不见的逃逸。任一 `canonicalize` 失败（路径尚不存在/沙箱禁解析）返回 `false`——
/// 调用方按失败关闭处理，宁可拒绝也不绕过物理校验。
#[must_use]
pub fn is_physically_contained(target: &Path, scopes: &[PathBuf]) -> bool {
    let Ok(real_target) = target.canonicalize() else {
        return false;
    };
    scopes.iter().any(|scope| {
        scope
            .canonicalize()
            .map(|real_scope| is_within(&real_target, &real_scope))
            .unwrap_or(false)
    })
}

/// 白名单仓储：组合 SQLite，对上层只暴露领域类型；纯同步、可在普通 cargo test 单测。
pub struct LocalCapabilityStore<'a> {
    db: &'a Db,
    now: Box<dyn Fn() -> f64 + Send + Sync>,
}

impl std::fmt::Debug for LocalCapabilityStore<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalCapabilityStore")
            .finish_non_exhaustive()
    }
}

impl<'a> LocalCapabilityStore<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self {
            db,
            now: Box::new(now_epoch_ms),
        }
    }

    /// 注入固定时钟（测试用）。
    #[cfg(test)]
    pub fn with_clock(db: &'a Db, now: fn() -> f64) -> Self {
        Self {
            db,
            now: Box::new(now),
        }
    }

    /// 目录里是否存在该工具（防止把授权发给未知能力）。
    #[must_use]
    pub fn is_known_tool(tool: &str) -> bool {
        LOCAL_TOOL_CATALOG.iter().any(|d| d.name == tool)
    }

    /// 新增一条授权；工具未知或路径非法返回 Invalid，重复 `(tool,scope)` 幂等刷新时间戳。
    pub fn grant(&self, tool: &str, scope: &str) -> LocalCapabilityResult<()> {
        let tool = tool.trim();
        if !Self::is_known_tool(tool) {
            return Err(LocalCapabilityError::Invalid(format!(
                "unknown local tool: {tool}"
            )));
        }
        let normalized = normalize_absolute(scope).ok_or_else(|| {
            LocalCapabilityError::Invalid(format!(
                "scope must be an absolute path without '..': {scope}"
            ))
        })?;
        let scope_text = normalized.to_string_lossy().to_string();
        let ts = (self.now)();
        self.db.with_tx(|tx| {
            tx.execute(
                "INSERT INTO local_mcp_grants (tool, scope, created_at) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(tool, scope) DO UPDATE SET created_at = excluded.created_at",
                rusqlite::params![tool, scope_text, ts],
            )?;
            Ok(())
        })?;
        Ok(())
    }

    /// 撤销一条授权；不存在返回 NotFound（语义对齐其它仓储的删除）。
    pub fn revoke(&self, tool: &str, scope: &str) -> McpConfigResult<()> {
        let normalized = normalize_absolute(scope).ok_or_else(|| {
            McpConfigError::Invalid(format!("scope must be an absolute path: {scope}"))
        })?;
        let scope_text = normalized.to_string_lossy().to_string();
        let affected = self.db.with_tx(|tx| {
            Ok(tx.execute(
                "DELETE FROM local_mcp_grants WHERE tool = ?1 AND scope = ?2",
                rusqlite::params![tool.trim(), scope_text],
            )?)
        })?;
        if affected == 0 {
            return Err(McpConfigError::NotFound(format!(
                "grant {}/{}",
                tool.trim(),
                scope_text
            )));
        }
        Ok(())
    }

    /// 列出全部授权，按工具、scope 排序。
    pub fn list_grants(&self) -> LocalCapabilityResult<Vec<LocalGrant>> {
        let rows = self.db.with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT tool, scope, created_at FROM local_mcp_grants \
                 ORDER BY tool ASC, scope ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(LocalGrant {
                    tool: r.get(0)?,
                    scope: r.get(1)?,
                    created_at: r.get(2)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })?;
        Ok(rows)
    }

    /// 某工具当前全部已授权 scope（归一化形态）。
    pub fn scopes_for(&self, tool: &str) -> LocalCapabilityResult<Vec<PathBuf>> {
        let scopes = self.db.with_conn(|c| {
            let mut stmt =
                c.prepare("SELECT scope FROM local_mcp_grants WHERE tool = ?1 ORDER BY scope ASC")?;
            let rows = stmt.query_map(rusqlite::params![tool], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })?;
        Ok(scopes.iter().map(PathBuf::from).collect())
    }

    /// 授权判定：目标路径归一化后，须落在该工具任一 scope 内；无授权或路径非法即拒。
    pub fn is_allowed(&self, tool: &str, target: &str) -> bool {
        self.check_allowed(tool, target).is_ok()
    }

    /// 同 [`Self::is_allowed`]，但返回带原因的结果，供 app 层构造可解释错误。
    pub fn check_allowed(&self, tool: &str, target: &str) -> LocalCapabilityResult<PathBuf> {
        let normalized = normalize_absolute(target).ok_or_else(|| {
            LocalCapabilityError::Invalid(format!(
                "target must be an absolute path without '..': {target}"
            ))
        })?;
        let scopes = self.scopes_for(tool)?;
        if scopes.iter().any(|scope| is_within(&normalized, scope)) {
            Ok(normalized)
        } else {
            Err(LocalCapabilityError::NotGranted {
                tool: tool.to_string(),
                path: target.to_string(),
            })
        }
    }
}

/// 当前 Unix epoch 毫秒（f64，与全仓 REAL/IPC 约定一致）。
fn now_epoch_ms() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        Db::open_in_memory().unwrap()
    }

    fn fixed_now() -> f64 {
        1_700_000_000_000.0
    }

    #[test]
    fn catalog_tools_have_valid_names_and_schemas() {
        assert_eq!(LOCAL_TOOL_CATALOG.len(), 3);
        let names: Vec<&str> = LOCAL_TOOL_CATALOG.iter().map(|d| d.name).collect();
        assert_eq!(
            names,
            vec!["read_directory", "read_text_file", "list_applications"]
        );
        for d in LOCAL_TOOL_CATALOG {
            assert!(LocalCapabilityStore::is_known_tool(d.name));
            // schema 必须是合法 JSON object。
            let parsed: serde_json::Value = serde_json::from_str(d.input_schema_json).unwrap();
            assert_eq!(parsed["type"], "object");
        }
        assert!(!LocalCapabilityStore::is_known_tool("rm_rf"));
    }

    #[test]
    fn normalize_rejects_relative_and_parent_paths() {
        assert!(normalize_absolute("C:\\Users\\a\\b").is_some());
        // Unix 风格绝对路径仅在 Unix 平台被视为绝对（Windows 无盘符前缀即相对）。
        #[cfg(unix)]
        assert!(normalize_absolute("/home/a/b").is_some());
        assert!(normalize_absolute("  ").is_none());
        assert!(normalize_absolute("relative/dir").is_none());
        assert!(normalize_absolute("C:\\Users\\a\\..\\b").is_none());
        // 点段被压掉但不报错。
        let collapsed = normalize_absolute("C:\\Users\\.\\a").unwrap();
        assert_eq!(collapsed, PathBuf::from("C:\\Users\\a"));
    }

    #[test]
    fn within_respects_directory_boundary() {
        let scope = PathBuf::from("C:\\data");
        assert!(is_within(&PathBuf::from("C:\\data"), &scope));
        assert!(is_within(&PathBuf::from("C:\\data\\sub\\f.txt"), &scope));
        // 前缀字符串相同但不是目录后代（data2 不是 data 的子目录）。
        assert!(!is_within(&PathBuf::from("C:\\data2"), &scope));
        assert!(!is_within(&PathBuf::from("C:\\other"), &scope));
    }

    #[test]
    fn grant_rejects_unknown_tool_and_bad_scope() {
        let db = db();
        let store = LocalCapabilityStore::with_clock(&db, fixed_now);
        assert!(matches!(
            store.grant("rm_rf", "C:\\data"),
            Err(LocalCapabilityError::Invalid(_))
        ));
        assert!(matches!(
            store.grant("read_directory", "not/absolute"),
            Err(LocalCapabilityError::Invalid(_))
        ));
        assert!(store.grant("read_directory", "C:\\data").is_ok());
    }

    #[test]
    fn grant_is_idempotent_and_listed_sorted() {
        let db = db();
        let store = LocalCapabilityStore::with_clock(&db, fixed_now);
        store.grant("read_text_file", "C:\\docs").unwrap();
        store.grant("read_directory", "C:\\data").unwrap();
        // 重复授权不报错（upsert）。
        store.grant("read_directory", "C:\\data").unwrap();

        let grants = store.list_grants().unwrap();
        assert_eq!(grants.len(), 2);
        assert_eq!(grants[0].tool, "read_directory");
        assert_eq!(grants[0].scope, "C:\\data");
        assert_eq!(grants[0].created_at, fixed_now());
        assert_eq!(grants[1].tool, "read_text_file");

        // 表内确实只有两行（upsert 未制造重复）。
        let count: i64 = db
            .with_conn(|c| {
                Ok(c.query_row("SELECT COUNT(*) FROM local_mcp_grants", [], |r| r.get(0))?)
            })
            .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn allow_requires_matching_tool_and_scope_containment() {
        let db = db();
        let store = LocalCapabilityStore::with_clock(&db, fixed_now);
        // 空表：默认全拒（最小权限）。
        assert!(!store.is_allowed("read_directory", "C:\\data\\a.txt"));

        store.grant("read_directory", "C:\\data").unwrap();
        // 同工具、scope 内放行。
        assert!(store.is_allowed("read_directory", "C:\\data"));
        assert!(store.is_allowed("read_directory", "C:\\data\\sub\\a.txt"));
        // scope 外拒绝。
        assert!(!store.is_allowed("read_directory", "C:\\data2\\x"));
        assert!(!store.is_allowed("read_directory", "C:\\secret"));
        // 授权不跨工具：read_text_file 仍全拒。
        assert!(!store.is_allowed("read_text_file", "C:\\data\\a.txt"));
        // 非法路径拒绝而非 panic。
        assert!(!store.is_allowed("read_directory", "../etc/passwd"));
    }

    #[test]
    fn revoke_removes_grant_and_unknown_is_not_found() {
        let db = db();
        let store = LocalCapabilityStore::with_clock(&db, fixed_now);
        store.grant("read_directory", "C:\\data").unwrap();
        assert!(store.revoke("read_directory", "C:\\data").is_ok());
        assert!(!store.is_allowed("read_directory", "C:\\data\\x"));
        // 再删一次：NotFound。
        assert!(matches!(
            store.revoke("read_directory", "C:\\data"),
            Err(McpConfigError::NotFound(_))
        ));
    }

    #[test]
    fn physical_containment_accepts_real_descendants_and_fails_closed() {
        let root = std::env::temp_dir().join(format!(
            "merak-phys-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub").join("f.txt"), b"x").unwrap();
        let scopes = vec![PathBuf::from(&root)];

        // 真实存在的 scope 与其后代通过物理校验。
        assert!(is_physically_contained(&root, &scopes));
        assert!(is_physically_contained(&root.join("sub/f.txt"), &scopes));
        // scope 外的真实目录不被包含。
        let outside = root.parent().unwrap().join("merak-phys-outside-sibling");
        std::fs::create_dir_all(&outside).ok();
        assert!(!is_physically_contained(&outside, &scopes));
        // 不存在的目标 canonicalize 失败→失败关闭（false），绝不放行。
        assert!(!is_physically_contained(
            &root.join("does-not-exist"),
            &scopes
        ));
        // 不存在的 scope 也按失败关闭处理。
        assert!(!is_physically_contained(
            &root,
            &[root.join("missing-scope")]
        ));

        std::fs::remove_dir_all(&root).ok();
        std::fs::remove_dir_all(&outside).ok();
    }

    #[cfg(unix)]
    #[test]
    fn physical_containment_blocks_symlink_escape() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!(
            "merak-symlink-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let scope_dir = base.join("scope");
        let outside_dir = base.join("outside");
        std::fs::create_dir_all(&scope_dir).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();
        std::fs::write(outside_dir.join("secret.txt"), b"secret").unwrap();
        // scope 内的符号链接指向 scope 外目录：词法路径在 scope 内，物理路径逃逸。
        symlink(&outside_dir, scope_dir.join("link")).unwrap();

        let scopes = vec![PathBuf::from(&scope_dir)];
        // 词法层误判为 scope 内……
        assert!(is_within(
            &PathBuf::from(scope_dir.join("link/secret.txt")),
            &scope_dir
        ));
        // ……物理层必须拦住（canonicalize 解析后落在 scope 外）。
        assert!(!is_physically_contained(
            &scope_dir.join("link/secret.txt"),
            &scopes
        ));

        std::fs::remove_dir_all(&base).ok();
    }
}
