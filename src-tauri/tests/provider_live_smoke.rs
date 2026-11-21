//! E4S2 端到端：对**真实 OpenAI 兼容端点**发请求，验证 reqwest + rustls + SSE 全链路。
//!
//! 与纯函数单测（`providers::openai::convert`，全 mock、无网络）互补：本测试真正发起
//! HTTPS 调用，覆盖 TLS 握手、Bearer 鉴权、`/models` 与流式 `/chat/completions`、
//! SSE 分帧到 [`merak::providers::StreamEvent`] 的端到端翻译。
//!
//! 运行前提（CI/无密钥环境不配置即优雅 skip，不计失败）：
//! - `MERAK_PROVIDER_BASE_URL`：OpenAI 兼容网关根，如 `https://example.com/v1`
//! - `MERAK_PROVIDER_API_KEY`：Bearer token（仅经环境变量注入，绝不写源码/配置/日志）
//! - `MERAK_PROVIDER_MODEL`：可选，默认 `agnes-3.0-flash`
//!
//! 密钥纪律：本文件不出现任何真实 key；失败断言只比较结构，不打印鉴权头或环境值。

use merak::providers::cancel::CancellationToken;
use merak::providers::openai::{OpenAiChatProvider, OpenAiProviderConfig};
use merak::providers::provider::ChatProvider;
use merak::providers::types::{ChatMessage, ChatRequest, Role, StreamEvent};

/// 测试前置；base/key 任一缺失即 skip（model 有默认值）。
struct LiveHarness {
    base_url: String,
    api_key: String,
    model: String,
}

impl LiveHarness {
    fn from_env() -> Option<Self> {
        let base_url = std::env::var("MERAK_PROVIDER_BASE_URL").ok()?;
        let api_key = std::env::var("MERAK_PROVIDER_API_KEY").ok()?;
        if base_url.trim().is_empty() || api_key.trim().is_empty() {
            return None;
        }
        let model =
            std::env::var("MERAK_PROVIDER_MODEL").unwrap_or_else(|_| "agnes-3.0-flash".to_string());
        Some(Self {
            base_url,
            api_key,
            model,
        })
    }

    fn provider(&self) -> OpenAiChatProvider {
        OpenAiChatProvider::new(OpenAiProviderConfig {
            id: "live-smoke".to_string(),
            base_url: self.base_url.clone(),
            api_key: self.api_key.clone(),
        })
        .expect("build OpenAI-compatible provider")
    }
}

/// 真实 GET /models：返回非空模型列表且每项 id 非空。
#[tokio::test]
async fn live_openai_compatible_lists_models() {
    let Some(harness) = LiveHarness::from_env() else {
        eprintln!("skip: MERAK_PROVIDER_BASE_URL / API_KEY 未配置（真实端点冒烟，CI 无密钥跳过）");
        return;
    };

    let provider = harness.provider();
    let models = provider
        .list_models()
        .await
        .expect("live /models call succeeds");
    assert!(!models.is_empty(), "endpoint should advertise models");
    assert!(
        models.iter().all(|m| !m.id.is_empty()),
        "every model id must be non-empty"
    );
}

/// 真实流式对话：收集分片，断言至少拿到文本 delta 且以 Done 收尾，usage 字段可缺省。
#[tokio::test]
async fn live_openai_compatible_streams_chat_completion() {
    let Some(harness) = LiveHarness::from_env() else {
        eprintln!("skip: MERAK_PROVIDER_BASE_URL / API_KEY 未配置（真实端点冒烟，CI 无密钥跳过）");
        return;
    };

    let provider = harness.provider();
    let request = ChatRequest::new(
        harness.model.clone(),
        vec![ChatMessage::text(Role::User, "Reply with exactly: pong")],
    );
    let token = CancellationToken::new();
    let mut deltas: Vec<String> = Vec::new();
    let mut saw_done = false;

    provider
        .stream_chat(request, &token, &mut |event| match event {
            StreamEvent::TextDelta { delta } => deltas.push(delta),
            StreamEvent::Done { .. } => saw_done = true,
            // M0 对话流不渲染工具分片，真实冒烟端点也不期望工具调用。
            StreamEvent::ToolCallDelta { .. } => {}
        })
        .await
        .expect("live streaming chat succeeds");

    assert!(!deltas.is_empty(), "should receive at least one text delta");
    assert!(saw_done, "stream should terminate with a Done event");
    let assembled = deltas.join("");
    assert!(
        !assembled.trim().is_empty(),
        "assembled reply must be non-empty"
    );
}
