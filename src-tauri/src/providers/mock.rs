// SPDX-License-Identifier: MIT

//! 内存 MockProvider（E4S1 测试与后续 UI 联调的离线后端）。
//!
//! 不做任何网络 IO：把一段固定回复按词切成 TextDelta，再发 Done。
//! 支持构造期注入失败与预取消，用于在无窗口单测里覆盖错误与取消路径。
//! E4S2 真实 adapter 落地前，前端 E4S4 也可先用它联调流式渲染。

use async_trait::async_trait;

use crate::providers::cancel::CancellationToken;
use crate::providers::error::{ProviderError, ProviderResult};
use crate::providers::provider::{ChatProvider, StreamSink};
use crate::providers::types::{ChatRequest, FinishReason, ModelInfo, StreamEvent, TokenUsage};

/// 确定性的内存 provider。所有输出在构造时固定，测试可完全预测。
#[derive(Debug, Clone)]
pub struct MockProvider {
    id: String,
    models: Vec<ModelInfo>,
    /// 每个词作为一个 TextDelta（含尾随空格，join 后还原原句）。
    chunks: Vec<String>,
    /// 若设置，list_models / stream_chat 直接返回该错误（错误路径测试）。
    fail_with: Option<ProviderError>,
}

impl MockProvider {
    /// 用固定回复构造；回复按空格切词，每个词带一个空格成为独立 delta。
    pub fn new(id: impl Into<String>, reply: impl Into<String>) -> Self {
        let reply = reply.into();
        let chunks = reply
            .split_inclusive(' ')
            .map(str::to_string)
            .collect::<Vec<_>>();
        Self {
            id: id.into(),
            models: vec![ModelInfo {
                id: "mock-model-1".to_string(),
                display_name: Some("Mock Model 1".to_string()),
            }],
            chunks,
            fail_with: None,
        }
    }

    /// 注入一个必然返回的错误（builder 风格，覆盖错误分支）。
    pub fn with_error(mut self, error: ProviderError) -> Self {
        self.fail_with = Some(error);
        self
    }
}

#[async_trait]
impl ChatProvider for MockProvider {
    fn id(&self) -> &str {
        &self.id
    }

    async fn list_models(&self) -> ProviderResult<Vec<ModelInfo>> {
        if let Some(err) = &self.fail_with {
            return Err(err.clone());
        }
        Ok(self.models.clone())
    }

    async fn stream_chat(
        &self,
        request: ChatRequest,
        cancel: &CancellationToken,
        sink: StreamSink<'_>,
    ) -> ProviderResult<()> {
        if let Some(err) = &self.fail_with {
            return Err(err.clone());
        }
        // 入口先校验请求语义，再响应预取消（两者都应在产出任何 delta 前短路）。
        request.validate()?;
        cancel.check()?;

        for chunk in &self.chunks {
            // 每个分片前都检查取消，保证停止延迟不超过一个分片。
            cancel.check()?;
            sink(StreamEvent::TextDelta {
                delta: chunk.clone(),
            });
        }

        sink(StreamEvent::Done {
            reason: FinishReason::Stop,
            usage: Some(TokenUsage {
                prompt_tokens: Some(request.messages.len() as u32),
                completion_tokens: Some(self.chunks.len() as u32),
                total_tokens: None,
            }),
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::types::{ChatMessage, Role};

    fn text_request() -> ChatRequest {
        ChatRequest::new("mock-model-1", vec![ChatMessage::text(Role::User, "hello")])
    }

    #[tokio::test]
    async fn streams_deltas_then_done_and_reassembles_reply() {
        let provider = MockProvider::new("mock", "the quick brown fox");
        let mut events = Vec::new();
        let result = provider
            .stream_chat(text_request(), &CancellationToken::new(), &mut |ev| {
                events.push(ev)
            })
            .await;

        assert!(result.is_ok());
        // 4 个 TextDelta + 1 个 Done。
        assert_eq!(events.len(), 5);
        let text: String = events
            .iter()
            .filter_map(|ev| match ev {
                StreamEvent::TextDelta { delta } => Some(delta.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "the quick brown fox");
        assert!(matches!(
            events.last(),
            Some(StreamEvent::Done {
                reason: FinishReason::Stop,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn pre_cancelled_request_emits_nothing() {
        let provider = MockProvider::new("mock", "should not appear");
        let token = CancellationToken::new();
        token.cancel();
        let mut emitted = 0u32;

        let err = provider
            .stream_chat(text_request(), &token, &mut |_| emitted += 1)
            .await
            .expect_err("pre-cancelled stream must error");

        assert!(err.is_cancelled());
        assert_eq!(emitted, 0);
    }

    #[tokio::test]
    async fn cancellation_mid_stream_stops_before_done() {
        // 单字符分片：每片前检查，取消后既不会有后续 delta 也不会有 Done。
        let provider = MockProvider::new("mock", "a b c d e");
        let token = CancellationToken::new();
        let mut seen = 0u32;
        let token_clone = token.clone();

        let err = provider
            .stream_chat(text_request(), &token, &mut |ev| {
                if matches!(ev, StreamEvent::TextDelta { .. }) {
                    seen += 1;
                    if seen == 2 {
                        token_clone.cancel();
                    }
                }
            })
            .await
            .expect_err("mid-stream cancel must surface as error");

        assert!(err.is_cancelled());
        assert_eq!(seen, 2);
    }

    #[tokio::test]
    async fn list_models_returns_configured_models() {
        let provider = MockProvider::new("mock", "hi");
        let models = provider.list_models().await.expect("models");
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "mock-model-1");
        assert_eq!(provider.id(), "mock");
    }

    #[tokio::test]
    async fn injected_error_propagates_from_both_methods() {
        let provider = MockProvider::new("mock", "x").with_error(ProviderError::timeout());
        assert!(provider
            .list_models()
            .await
            .is_err_and(|e| e.code() == "provider.timeout"));
        let err = provider
            .stream_chat(text_request(), &CancellationToken::new(), &mut |_| {})
            .await
            .expect_err("error must propagate");
        assert_eq!(err.code(), "provider.timeout");
    }

    #[tokio::test]
    async fn empty_messages_are_rejected_before_streaming() {
        let provider = MockProvider::new("mock", "anything");
        let request = ChatRequest::new("mock-model-1", vec![]);
        let err = provider
            .stream_chat(request, &CancellationToken::new(), &mut |_| {})
            .await
            .expect_err("empty request rejected");
        assert_eq!(err.code(), "provider.bad_request");
    }
}
