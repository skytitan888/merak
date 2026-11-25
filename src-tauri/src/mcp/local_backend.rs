//! 本地 MCP server 的 in-process 工具后端（M1S20 / F6）。
//!
//! 设计定位（见 ADR-0041）：不拉起 rmcp loopback 子进程（rmcp `server` feature 仅测试用），
//! 而是实现应用层 [`ToolBackend`]，由 [`super::hub::McpHub`] 按保留 server id
//! [`LOCAL_SERVER_ID`] 路由。审批/审计/timeline/IPC 全部复用既有链路，零旁路。
//!
//! 安全：每个能力调用先经 [`LocalCapabilityStore`] 的白名单闸门（`check_allowed`），
//! 未授权即 `LocalCapabilityError::NotGranted`，默认空表全拒；所有能力只读。

use std::fs;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::json;

use crate::core::mcp::{
    LocalCapabilityError, LocalCapabilityStore, LOCAL_SERVER_ID, LOCAL_TOOL_CATALOG,
};
use crate::core::storage::Db;

use super::backend::{RawToolOutput, ToolBackend};
use super::error::{McpRuntimeError, McpRuntimeResult};
use super::types::McpToolInfo;

/// read_text_file 默认读取上限（1 MiB），防止把超大文件整体读进内存。
const DEFAULT_MAX_BYTES: u64 = 1024 * 1024;
/// 显式允许的读取上限（4 MiB），入参超过即钳制到该值。
const HARD_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// in-process 本地能力后端：持有共享数据库以在每次调用时读取最新白名单（热加载）。
pub struct LocalToolBackend {
    db: Arc<Db>,
}

impl std::fmt::Debug for LocalToolBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalToolBackend").finish_non_exhaustive()
    }
}

impl LocalToolBackend {
    #[must_use]
    pub fn new(db: Arc<Db>) -> Self {
        Self { db }
    }

    /// 从参数对象取字符串字段，缺失/非字符串即参数错误。
    fn require_string(
        arguments: &serde_json::Map<String, serde_json::Value>,
        key: &str,
    ) -> McpRuntimeResult<String> {
        match arguments.get(key).and_then(serde_json::Value::as_str) {
            Some(value) if !value.trim().is_empty() => Ok(value.to_string()),
            _ => Err(McpRuntimeError::Local(LocalCapabilityError::Invalid(
                format!("missing or non-string argument: {key}"),
            ))),
        }
    }

    /// 白名单闸门：归一化 + scope 包含判定，返回归一后的绝对路径。
    fn authorize(&self, tool: &str, raw_path: &str) -> McpRuntimeResult<std::path::PathBuf> {
        let store = LocalCapabilityStore::new(&self.db);
        store
            .check_allowed(tool, raw_path)
            .map_err(McpRuntimeError::from)
    }

    /// read_directory / list_applications 共用的一层目录列举，`dirs_only` 过滤子目录。
    fn list_one_level(&self, dir: &Path, dirs_only: bool) -> McpRuntimeResult<RawToolOutput> {
        let entries = fs::read_dir(dir).map_err(|e| {
            McpRuntimeError::Local(LocalCapabilityError::Io(format!(
                "read_dir {}: {e}",
                dir.display()
            )))
        })?;
        let mut items: Vec<serde_json::Value> = Vec::new();
        for entry in entries {
            let entry = entry
                .map_err(|e| McpRuntimeError::Local(LocalCapabilityError::Io(e.to_string())))?;
            let file_type = entry
                .file_type()
                .map_err(|e| McpRuntimeError::Local(LocalCapabilityError::Io(e.to_string())))?;
            if dirs_only && !file_type.is_dir() {
                continue;
            }
            items.push(json!({
                "name": entry.file_name().to_string_lossy(),
                "is_directory": file_type.is_dir(),
            }));
        }
        items.sort_by(|a, b| {
            a["name"]
                .as_str()
                .unwrap_or_default()
                .cmp(b["name"].as_str().unwrap_or_default())
        });
        Ok(RawToolOutput {
            text: serde_json::to_string(&items).map_err(|e| {
                McpRuntimeError::Local(LocalCapabilityError::Storage(e.to_string()))
            })?,
            is_tool_error: false,
        })
    }

    fn read_text(
        &self,
        file: &Path,
        arguments: &serde_json::Map<String, serde_json::Value>,
    ) -> McpRuntimeResult<RawToolOutput> {
        let metadata = fs::metadata(file).map_err(|e| {
            McpRuntimeError::Local(LocalCapabilityError::Io(format!(
                "stat {}: {e}",
                file.display()
            )))
        })?;
        if !metadata.is_file() {
            return Err(McpRuntimeError::Local(LocalCapabilityError::Invalid(
                format!("not a regular file: {}", file.display()),
            )));
        }
        // 解析可选 max_bytes，钳制到 [1, HARD_MAX_BYTES]，缺省用默认上限。
        let max_bytes = match arguments.get("max_bytes") {
            Some(serde_json::Value::Number(n)) => n
                .as_u64()
                .unwrap_or(DEFAULT_MAX_BYTES)
                .clamp(1, HARD_MAX_BYTES),
            _ => DEFAULT_MAX_BYTES,
        };
        let mut content = fs::read(file).map_err(|e| {
            McpRuntimeError::Local(LocalCapabilityError::Io(format!(
                "read {}: {e}",
                file.display()
            )))
        })?;
        let truncated = content.len() as u64 > max_bytes;
        content.truncate(max_bytes as usize);
        // 非 UTF-8 数据用 lossy 转换，避免单个非法字节让整个工具调用失败。
        let text = String::from_utf8_lossy(&content).into_owned();
        Ok(RawToolOutput {
            text: serde_json::to_string(&json!({
                "path": file.to_string_lossy(),
                "content": text,
                "truncated": truncated,
            }))
            .map_err(|e| McpRuntimeError::Local(LocalCapabilityError::Storage(e.to_string())))?,
            is_tool_error: false,
        })
    }
}

#[async_trait]
impl ToolBackend for LocalToolBackend {
    async fn list_tools(&self, server_id: &str) -> McpRuntimeResult<Vec<McpToolInfo>> {
        if server_id != LOCAL_SERVER_ID {
            return Err(McpRuntimeError::NotConnected(server_id.to_string()));
        }
        Ok(LOCAL_TOOL_CATALOG
            .iter()
            .map(|d| McpToolInfo {
                server_id: LOCAL_SERVER_ID.to_string(),
                name: d.name.to_string(),
                description: Some(d.description.to_string()),
                input_schema_json: d.input_schema_json.to_string(),
            })
            .collect())
    }

    async fn call_tool(
        &self,
        server_id: &str,
        tool: &str,
        arguments: &serde_json::Map<String, serde_json::Value>,
    ) -> McpRuntimeResult<RawToolOutput> {
        if server_id != LOCAL_SERVER_ID {
            return Err(McpRuntimeError::NotConnected(server_id.to_string()));
        }
        let raw_path = Self::require_string(arguments, "path")?;
        // 先过白名单（归一化 + scope 包含判定），再分派到具体只读能力。
        let target = self.authorize(tool, &raw_path)?;
        match tool {
            "read_directory" => {
                if !target.is_dir() {
                    return Err(McpRuntimeError::Local(LocalCapabilityError::Invalid(
                        format!("not a directory: {}", target.display()),
                    )));
                }
                self.list_one_level(&target, false)
            }
            "list_applications" => {
                if !target.is_dir() {
                    return Err(McpRuntimeError::Local(LocalCapabilityError::Invalid(
                        format!("not a directory: {}", target.display()),
                    )));
                }
                self.list_one_level(&target, true)
            }
            "read_text_file" => self.read_text(&target, arguments),
            other => Err(McpRuntimeError::Protocol(format!(
                "unknown local capability tool: {other}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::mcp::LocalCapabilityStore;
    use std::collections::HashMap;

    fn temp_root() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "merak-local-mcp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn args(path: &str) -> serde_json::Map<String, serde_json::Value> {
        let mut map = serde_json::Map::new();
        map.insert("path".to_string(), json!(path));
        map
    }

    #[tokio::test]
    async fn lists_catalog_tools_only_for_local_server() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let backend = LocalToolBackend::new(db);
        let tools = backend.list_tools(LOCAL_SERVER_ID).await.unwrap();
        assert_eq!(tools.len(), 3);
        assert_eq!(tools[0].server_id, LOCAL_SERVER_ID);
        // 非本地 server id 不认领。
        assert!(matches!(
            backend.list_tools("other").await,
            Err(McpRuntimeError::NotConnected(_))
        ));
    }

    #[tokio::test]
    async fn ungranted_call_is_rejected_by_default() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let backend = LocalToolBackend::new(Arc::clone(&db));
        let root = temp_root();
        let err = backend
            .call_tool(
                LOCAL_SERVER_ID,
                "read_directory",
                &args(&root.to_string_lossy()),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), "mcp.local.not_granted");
        fs::remove_dir_all(&root).ok();
    }

    #[tokio::test]
    async fn granted_read_directory_lists_entries_within_scope() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let root = temp_root();
        fs::write(root.join("a.txt"), "x").unwrap();
        fs::create_dir_all(root.join("sub")).unwrap();
        LocalCapabilityStore::new(&db)
            .grant("read_directory", &root.to_string_lossy())
            .unwrap();

        let backend = LocalToolBackend::new(db);
        let out = backend
            .call_tool(
                LOCAL_SERVER_ID,
                "read_directory",
                &args(&root.to_string_lossy()),
            )
            .await
            .unwrap();
        let items: Vec<HashMap<String, serde_json::Value>> =
            serde_json::from_str(&out.text).unwrap();
        let names: Vec<&str> = items.iter().map(|i| i["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"a.txt"));
        assert!(names.contains(&"sub"));

        // scope 外仍拒绝。
        let sibling = root.parent().unwrap().join("merak-outside-scope");
        fs::create_dir_all(&sibling).ok();
        let err = backend
            .call_tool(
                LOCAL_SERVER_ID,
                "read_directory",
                &args(&sibling.to_string_lossy()),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), "mcp.local.not_granted");
        fs::remove_dir_all(&sibling).ok();
        fs::remove_dir_all(&root).ok();
    }

    #[tokio::test]
    async fn list_applications_only_returns_subdirectories() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let root = temp_root();
        fs::create_dir_all(root.join("AppA")).unwrap();
        fs::create_dir_all(root.join("AppB")).unwrap();
        fs::write(root.join("notes.txt"), "n").unwrap();
        LocalCapabilityStore::new(&db)
            .grant("list_applications", &root.to_string_lossy())
            .unwrap();

        let backend = LocalToolBackend::new(db);
        let out = backend
            .call_tool(
                LOCAL_SERVER_ID,
                "list_applications",
                &args(&root.to_string_lossy()),
            )
            .await
            .unwrap();
        let items: Vec<HashMap<String, serde_json::Value>> =
            serde_json::from_str(&out.text).unwrap();
        let names: Vec<&str> = items.iter().map(|i| i["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"AppA"));
        assert!(names.contains(&"AppB"));
        assert!(!names.contains(&"notes.txt"));
        fs::remove_dir_all(&root).ok();
    }

    #[tokio::test]
    async fn read_text_file_enforces_scope_and_size_cap() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let root = temp_root();
        let file = root.join("doc.txt");
        fs::write(&file, "hello merak").unwrap();
        LocalCapabilityStore::new(&db)
            .grant("read_text_file", &root.to_string_lossy())
            .unwrap();

        let backend = LocalToolBackend::new(Arc::clone(&db));
        let out = backend
            .call_tool(
                LOCAL_SERVER_ID,
                "read_text_file",
                &args(&file.to_string_lossy()),
            )
            .await
            .unwrap();
        let payload: HashMap<String, serde_json::Value> = serde_json::from_str(&out.text).unwrap();
        assert_eq!(payload["content"], json!("hello merak"));
        assert_eq!(payload["truncated"], json!(false));

        // 缺 path 参数报 invalid_argument。
        let empty = serde_json::Map::new();
        let err = backend
            .call_tool(LOCAL_SERVER_ID, "read_text_file", &empty)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "mcp.local.invalid_argument");

        // max_bytes 钳制：读 11 字节文件但限 5 字节，truncated=true。
        let mut limited = args(&file.to_string_lossy());
        limited.insert("max_bytes".to_string(), json!(5));
        let capped = backend
            .call_tool(LOCAL_SERVER_ID, "read_text_file", &limited)
            .await
            .unwrap();
        let payload: HashMap<String, serde_json::Value> =
            serde_json::from_str(&capped.text).unwrap();
        assert_eq!(payload["truncated"], json!(true));
        assert_eq!(payload["content"], json!("hello"));
        fs::remove_dir_all(&root).ok();
    }

    #[tokio::test]
    async fn grant_does_not_cross_tools() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let root = temp_root();
        fs::write(root.join("f.txt"), "y").unwrap();
        // 只授权 read_directory，read_text_file 仍被拒。
        LocalCapabilityStore::new(&db)
            .grant("read_directory", &root.to_string_lossy())
            .unwrap();
        let backend = LocalToolBackend::new(db);
        let err = backend
            .call_tool(
                LOCAL_SERVER_ID,
                "read_text_file",
                &args(&root.join("f.txt").to_string_lossy()),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), "mcp.local.not_granted");
        fs::remove_dir_all(&root).ok();
    }
}
