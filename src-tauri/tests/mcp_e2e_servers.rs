//! E5S5 端到端：用生产 `StdioToolBackend` 拉起**真实子进程** MCP server，
//! 验证 Merak 的 Rust rmcp 客户端与 TS SDK v2 社区 server 的完整链路
//! （spawn → initialize 握手 → tools/list 工具发现 → tools/call 结果回灌 → 优雅关闭）。
//!
//! 与 `mcp_rmcp_spike.rs` 的区别：spike 用内存 `tokio::io::duplex` 连 Rust 双端，
//! 本测试走 `TokioChildProcess` 拉起真实 node 进程，跨越语言运行时与真实 stdio 字节流，
//! 是 E5S5「对话→工具发现→调用→结果回灌」在运行时侧的验收证据。
//!
//! 运行前提（由仓库根 `.toolchain/` 下的安装脚本准备，见 docs/setup.md §18）：
//! - `MERAK_E2E_NODE`：node 可执行文件绝对路径
//! - `MERAK_E2E_FILESYSTEM_ENTRY`：@modelcontextprotocol/server-filesystem 的 dist/index.js
//! - `MERAK_E2E_EVERYTHING_ENTRY`：@modelcontextprotocol/server-everything 的 dist/index.js
//!
//! 任一缺失则测试 `return` 优雅跳过（不计失败），保证未安装社区 server 的环境/CI 仍全绿。
//!
//! 分帧兼容性已核实：TS SDK v2 与 rmcp 3.10 的 stdio 均为 NDJSON（每行一个 JSON-RPC，
//! 见 TS ReadBuffer.readMessage 按 '\n' 切行、rmcp JsonRpcMessageCodec encode 末尾 push b'\n'），
//! 无需 Content-Length 适配层。

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use merak::core::mcp::McpServerConfig;
use merak::mcp::backend::ToolBackend;
use merak::mcp::stdio::StdioToolBackend;

/// 从环境变量取一个必需路径；缺失返回 None（调用方据此 skip）。
fn required_env(key: &str) -> Option<PathBuf> {
    let raw = std::env::var(key).ok()?;
    let path = PathBuf::from(raw);
    path.exists().then_some(path)
}

/// 测试前置资源；任一缺失则整体 skip。
struct E2eHarness {
    node: PathBuf,
    filesystem_entry: PathBuf,
    everything_entry: PathBuf,
}

impl E2eHarness {
    fn from_env() -> Option<Self> {
        Some(Self {
            node: required_env("MERAK_E2E_NODE")?,
            filesystem_entry: required_env("MERAK_E2E_FILESYSTEM_ENTRY")?,
            everything_entry: required_env("MERAK_E2E_EVERYTHING_ENTRY")?,
        })
    }

    /// 组装一个 stdio server 配置（command=node，args=[entry, ...extra]）。
    fn config(&self, id: &str, entry: &std::path::Path, extra_args: &[String]) -> McpServerConfig {
        let mut args = vec![entry.display().to_string()];
        args.extend(extra_args.iter().cloned());
        McpServerConfig {
            id: id.to_string(),
            display_name: format!("E2E {id}"),
            command: self.node.display().to_string(),
            args,
            env: BTreeMap::new(),
            secret_env_keys: Vec::new(),
        }
    }
}

/// 真实子进程：filesystem server 工具发现 + tools/call 回灌。
#[tokio::test]
async fn filesystem_server_real_stdio_roundtrip() {
    let Some(harness) = E2eHarness::from_env() else {
        eprintln!("skip: MERAK_E2E_NODE / FILESYSTEM_ENTRY 未配置（见 docs/setup.md §18）");
        return;
    };

    // filesystem server 启动需要至少一个允许目录，指向系统临时目录保证可写存在。
    let allowed_dir = std::env::temp_dir();
    let backend = StdioToolBackend::new();
    let config = harness.config(
        "e2e-filesystem",
        &harness.filesystem_entry,
        &[allowed_dir.display().to_string()],
    );

    backend
        .connect(&config, &BTreeMap::new())
        .await
        .expect("filesystem server spawn + initialize handshake");
    assert!(backend.is_connected("e2e-filesystem").await);

    // 工具发现：filesystem 2.4.0 暴露 16 个文件操作工具，挑代表性工具断言。
    let tools = backend
        .list_tools("e2e-filesystem")
        .await
        .expect("tools/list over real stdio");
    let names: BTreeSet<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    for expected in [
        "read_text_file",
        "write_file",
        "list_directory",
        "list_allowed_directories",
    ] {
        assert!(
            names.contains(expected),
            "filesystem exposes {expected}: {names:?}"
        );
    }
    assert!(
        tools.len() >= 10,
        "filesystem exposes a full tool set, got {}",
        tools.len()
    );

    // 工具调用：list_allowed_directories 无参，回灌文本应包含我们传入的允许目录。
    let output = backend
        .call_tool(
            "e2e-filesystem",
            "list_allowed_directories",
            &serde_json::Map::new(),
        )
        .await
        .expect("tools/call round-trips with text content");
    assert!(
        !output.is_tool_error,
        "list_allowed_directories is not a tool error"
    );
    let expected_fragment = expected_dir_fragment(&allowed_dir);
    assert!(
        output.text.contains(&expected_fragment),
        "call result names the allowed dir {}; got: {}",
        expected_fragment,
        output.text
    );

    backend
        .disconnect("e2e-filesystem")
        .await
        .expect("graceful disconnect kills child");
    assert!(!backend.is_connected("e2e-filesystem").await);
}

/// 真实子进程：everything 参考 server，验证带参工具调用的参数序列化与回显。
#[tokio::test]
async fn everything_server_real_stdio_roundtrip() {
    let Some(harness) = E2eHarness::from_env() else {
        eprintln!("skip: MERAK_E2E_NODE / EVERYTHING_ENTRY 未配置（见 docs/setup.md §18）");
        return;
    };

    let backend = StdioToolBackend::new();
    let config = harness.config("e2e-everything", &harness.everything_entry, &[]);

    backend
        .connect(&config, &BTreeMap::new())
        .await
        .expect("everything server spawn + initialize handshake");

    let tools = backend
        .list_tools("e2e-everything")
        .await
        .expect("tools/list over real stdio");
    let names: BTreeSet<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains("echo"), "everything exposes echo: {names:?}");
    assert!(
        names.contains("get-sum"),
        "everything exposes get-sum: {names:?}"
    );

    // 带参调用：echo 回显入参，验证 arguments 经 NDJSON 正确序列化进子进程。
    let mut args = serde_json::Map::new();
    args.insert(
        "message".to_string(),
        serde_json::Value::String("merak-e2e".to_string()),
    );
    let output = backend
        .call_tool("e2e-everything", "echo", &args)
        .await
        .expect("echo call round-trips");
    assert!(!output.is_tool_error);
    assert!(
        output.text.contains("merak-e2e"),
        "echo returns the supplied message; got: {}",
        output.text
    );

    backend
        .disconnect("e2e-everything")
        .await
        .expect("disconnect");
}

/// 故障隔离：命令指向不存在的二进制时 connect 收敛为错误，且不 panic、不污染连接表。
#[tokio::test]
async fn missing_binary_connect_fails_cleanly() {
    let Some(harness) = E2eHarness::from_env() else {
        eprintln!("skip: E2E 环境未配置");
        return;
    };

    let backend = StdioToolBackend::new();
    let config = McpServerConfig {
        id: "e2e-missing".to_string(),
        display_name: "missing".to_string(),
        command: harness.node.display().to_string(),
        // 不存在的入口脚本：node 启动即退出，握手失败应被收敛为 Spawn/Protocol 错误。
        args: vec![harness
            .node
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .join("merak-definitely-missing-entry.cjs")
            .display()
            .to_string()],
        env: BTreeMap::new(),
        secret_env_keys: Vec::new(),
    };

    let result = backend.connect(&config, &BTreeMap::new()).await;
    assert!(result.is_err(), "missing entry must fail, not succeed");
    assert!(
        !backend.is_connected("e2e-missing").await,
        "failed server is never registered in the connection table"
    );
}

/// Windows 路径大小写/分隔符归一：取临时目录的稳定片段用于回灌文本包含断言。
fn expected_dir_fragment(dir: &std::path::Path) -> String {
    // 临时目录通常是 C:\Users\...\Temp；取最后一个组件做跨格式包含判断。
    dir.components()
        .next_back()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .unwrap_or_default()
}

/// hub 级端到端（E5S5 主验收链路）：经生产 `McpHub` 门面把真实 node 子进程驱动起来，
/// 覆盖「配置入库 → connect 拉起/握手 → list_tools 工具发现 → call_tool 结果回灌 → 审计可见」。
///
/// 与前面直连 `StdioToolBackend` 的用例互补：这里额外经过配置仓储、重连装饰器与审计内核，
/// 是应用真实调用路径（IPC 命令最终也汇聚到这些 hub 方法）。审计断言用一个共享同一内存 Db
/// 的独立 `AuditStore` 读取，验证 hub 的审批占位 + 结果两条记录确实落库可查。
#[tokio::test]
async fn hub_drives_real_server_and_writes_audit_trail() {
    use merak::core::audit::{AuditStore, PolicyDecision};
    use merak::core::eventbus::EventBus;
    use merak::core::mcp::SecretEnvs;
    use merak::core::storage::Db;
    use merak::core::vault::{InMemorySecretStore, SecretStore};
    use merak::mcp::McpHub;
    use std::sync::Arc;

    let Some(harness) = E2eHarness::from_env() else {
        eprintln!("skip: MERAK_E2E_NODE / ENTRY 未配置（见 docs/setup.md §18）");
        return;
    };

    // 共享文件 Db（open_in_memory 是 #[cfg(test)] 仅库内单测可见，集成测试走临时文件 Db）：
    // hub 写配置/审计，独立 AuditStore 读审计，同库即可见；tempdir 在函数结束时自动清理。
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let db =
        Arc::new(Db::open(temp_dir.path().join("merak-e2e.db")).expect("file db with migrations"));
    let vault: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::new());
    let bus = Arc::new(EventBus::new());
    let audit_reader = Arc::new(AuditStore::new(Arc::clone(&db)));
    let hub = McpHub::new(
        Arc::clone(&db),
        Arc::clone(&vault),
        Arc::clone(&bus),
        Arc::new(AuditStore::with_bus(Arc::clone(&db), Arc::clone(&bus))),
    );

    // ① 配置入库（command=node，args=[everything entry]），无密钥。
    let config = harness.config("e2e-hub", &harness.everything_entry, &[]);
    hub.create_server(&config, &SecretEnvs::default())
        .expect("config persisted");

    // ② connect：hub 经重连装饰器拉起真实子进程并完成 initialize 握手。
    hub.connect_server("e2e-hub")
        .await
        .expect("hub connect spawns and handshakes");

    // ③ 工具发现：经 hub（而非裸 backend）拿到工具清单。
    let tools = hub.list_tools("e2e-hub").await.expect("hub list_tools");
    assert!(
        tools.iter().any(|t| t.name == "echo"),
        "hub tool discovery finds echo among {} tools",
        tools.len()
    );

    // ④ 工具调用 + ⑤ 结果回灌：echo 回显入参，验证参数序列化与文本回灌。
    let mut args = serde_json::Map::new();
    args.insert(
        "message".to_string(),
        serde_json::Value::String("merak-hub-e2e".to_string()),
    );
    let session_id = Some("e2e-session".to_string());
    let result = hub
        .call_tool("e2e-hub", "echo", args, session_id.clone())
        .await
        .expect("hub call_tool round-trips");
    assert!(!result.is_tool_error);
    assert!(
        result.text.contains("merak-hub-e2e"),
        "hub result text carries the echo payload; got: {}",
        result.text
    );

    // ⑥ 审计可见：同库独立 reader 应读到审批占位 + 结果两条记录。
    let records = audit_reader.list_recent(10).expect("audit readable");
    let target = "mcp.e2e-hub.echo";
    let approval = records
        .iter()
        .find(|r| r.action == "tool_call.approval" && r.target == target)
        .expect("approval audit record persisted");
    let result_record = records
        .iter()
        .find(|r| r.action == "tool_call.result" && r.target == target)
        .expect("result audit record persisted");
    assert_eq!(
        approval.decision,
        PolicyDecision::Ask,
        "M0 approval is ask placeholder"
    );
    assert_eq!(approval.result, "pending");
    assert_eq!(approval.session_id.as_deref(), Some("e2e-session"));
    assert_eq!(
        result_record.result, "ok",
        "successful call records ok, not error"
    );
    // 两条记录共享同一 request id 前缀（mcp-call-N-approval / -result）。
    assert_eq!(
        approval.checkpoint_id.as_deref(),
        result_record.checkpoint_id.as_deref(),
        "approval and result share the same request checkpoint id"
    );

    hub.disconnect_server("e2e-hub")
        .await
        .expect("graceful disconnect");
}
