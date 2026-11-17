//! E5S1 spike：验证官方 rmcp Rust SDK 能在 Merak 内跑通 MCP 三原语
//! （initialize 握手 / tools.list / tools.call）。
//!
//! 这是限时 0.5d 的技术验证，不是生产代码：用 `tokio::io::duplex` 在内存里连一个
//! 最小 tool server 与一个 client，替代真实 stdio 子进程（stdio transport 的 API 已在
//! ADR-0011 记录，E5S2/E5S3 接真实 server）。server/macros feature 只在 dev-dependencies
//! 开启，故本测试是仓库内唯一用到 server 侧宏的地方，生产产物只含 client + child-process。

use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolRequestParams, ClientConfig},
    tool, tool_handler, tool_router, ClientHandler, ServerHandler, ServiceExt,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// add 工具的入参，JsonSchema 供 rmcp 生成 MCP inputSchema。
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct AddRequest {
    /// First operand.
    a: i64,
    /// Second operand.
    b: i64,
}

/// 最小内存 MCP server，暴露两个工具：echo（无参）与 add（带 JSON schema 入参）。
#[derive(Debug, Clone)]
struct EchoServer {
    tool_router: ToolRouter<Self>,
}

impl EchoServer {
    fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }
}

impl Default for EchoServer {
    fn default() -> Self {
        Self::new()
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for EchoServer {}

#[tool_router(router = tool_router)]
impl EchoServer {
    /// 无参工具，验证空 inputSchema 路径。
    #[tool(name = "echo", description = "Return a fixed greeting.")]
    async fn echo(&self) -> String {
        "merak-rmcp-spike-ok".to_string()
    }

    /// 带 schema 入参工具，验证 arguments 反序列化与结果回传。
    #[tool(name = "add", description = "Add two integers.")]
    async fn add(&self, params: Parameters<AddRequest>) -> String {
        (params.0.a + params.0.b).to_string()
    }
}

/// 空 client：ClientHandler 所有方法都有默认实现，单元结构体即可充当 MCP client。
#[derive(Debug, Clone, Default)]
struct DummyClient;

impl ClientHandler for DummyClient {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

#[tokio::test]
async fn rmcp_roundtrip_initialize_list_tools_and_call_tool() {
    // 内存双端管道：server 与 client 各拿一端，等价于一条 stdio 字节流。
    let (server_transport, client_transport) = tokio::io::duplex(4096);

    let server = EchoServer::new();
    let server_task = tokio::spawn(async move {
        // serve() 内部完成 initialize 握手并持续处理请求直到 transport 关闭。
        let running = server.serve(server_transport).await.expect("server serves");
        running.waiting().await.expect("server runs to completion");
    });

    let client = DummyClient
        .serve(client_transport)
        .await
        .expect("client initialize handshake succeeds");

    // 原语 1+2：握手已在 serve 内完成，这里 tools.list 应发现两个注册工具。
    let tools = client.list_all_tools().await.expect("list_all_tools");
    // Tool.name 是 Cow<'static, str>，经 deref 取 &str。
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
    assert!(names.contains(&"echo"), "echo tool discovered: {names:?}");
    assert!(names.contains(&"add"), "add tool discovered: {names:?}");
    assert_eq!(tools.len(), 2, "exactly the two registered tools");

    // add 工具应带由 JsonSchema 生成的非空 inputSchema（rmcp 暴露为 Arc<Map>）。
    let add_tool = tools
        .iter()
        .find(|t| t.name == "add")
        .expect("add tool present");
    assert!(
        !add_tool.input_schema.is_empty(),
        "add tool exposes a non-empty inputSchema"
    );
    assert_eq!(
        add_tool.input_schema.get("type").and_then(|v| v.as_str()),
        Some("object"),
        "inputSchema declares JSON object type"
    );

    // 原语 3a：无参工具调用。
    let echo_result = client
        .call_tool(CallToolRequestParams::new("echo"))
        .await
        .expect("echo call succeeds");
    let echo_text = echo_result
        .content
        .first()
        .and_then(|c| c.as_text())
        .map(|t| t.text.as_str())
        .expect("echo returns text content");
    assert_eq!(echo_text, "merak-rmcp-spike-ok");

    // 原语 3b：带参数工具调用，验证 arguments 经 JSON 反序列化进 AddRequest。
    let add_result = client
        .call_tool(
            CallToolRequestParams::new("add").with_arguments(
                serde_json::json!({ "a": 40, "b": 2 })
                    .as_object()
                    .expect("json object")
                    .clone(),
            ),
        )
        .await
        .expect("add call succeeds");
    let add_text = add_result
        .content
        .first()
        .and_then(|c| c.as_text())
        .map(|t| t.text.as_str())
        .expect("add returns text content");
    assert_eq!(add_text, "42", "arguments round-trip and sum correctly");

    // 关闭连接，server 任务应正常收尾（验证优雅关闭路径）。
    client.cancel().await.expect("client cancels cleanly");
    let join = tokio::time::timeout(std::time::Duration::from_secs(5), server_task).await;
    assert!(join.is_ok(), "server task finishes after client shutdown");
    join.expect("not timed out")
        .expect("server task does not panic");
}
