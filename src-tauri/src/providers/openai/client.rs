// SPDX-License-Identifier: MIT

//! OpenAI 兼容 Chat Completions adapter（E4S2）。
//!
//! 同一个 [`OpenAiChatProvider`] 同时承载三种厂商形态，差异只在 base URL 与鉴权：
//! - 官方 OpenAI：base `https://api.openai.com/v1`
//! - 自定义 OpenAI 兼容网关（OpenRouter、Ollama `/v1`、agnes 等）：调用方给 base URL
//! - Anthropic 走独立的 Messages API，由另一 adapter 承接，不在此处。
//!
//! 传输关注点（TLS 装配、reqwest 客户端）在 [`crate::providers::http_tls`]；
//! 线协议解析全部在 [`super::convert`] 纯函数里，本文件只编排字节流与错误映射。

use async_trait::async_trait;
use futures_util::TryStreamExt;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::io::StreamReader;

use crate::providers::cancel::CancellationToken;
use crate::providers::error::{ProviderError, ProviderResult};
use crate::providers::provider::{ChatProvider, StreamSink};
use crate::providers::sse::SseDecoder;
use crate::providers::types::{ChatRequest, ModelInfo};

use super::convert;
use super::wire::{ErrorResponse, ListModelsResponse};

/// OpenAI 兼容 provider 的运行时配置。
#[derive(Debug, Clone)]
pub struct OpenAiProviderConfig {
    /// 稳定标识（对应 provider 配置 id），用于 ChatProvider::id 与日志。
    pub id: String,
    /// 已去尾斜杠的 base URL，如 `https://api.openai.com/v1`。
    pub base_url: String,
    /// Bearer token；本地无鉴权后端可为空串（此时不发 Authorization 头）。
    pub api_key: String,
}

/// 基于 reqwest + SSE 的 OpenAI 兼容 ChatProvider。
#[derive(Debug, Clone)]
pub struct OpenAiChatProvider {
    config: OpenAiProviderConfig,
    client: reqwest::Client,
}

impl OpenAiChatProvider {
    /// 用共享 TLS 策略构造；base URL 规范化（去末尾斜杠，避免拼出 `//chat`）。
    pub fn new(config: OpenAiProviderConfig) -> ProviderResult<Self> {
        let client = crate::providers::http_tls::build_http_client()?;
        Ok(Self {
            config: OpenAiProviderConfig {
                base_url: config.base_url.trim_end_matches('/').to_string(),
                ..config
            },
            client,
        })
    }

    fn auth_headers(&self, mut request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if !self.config.api_key.is_empty() {
            request = request.bearer_auth(&self.config.api_key);
        }
        request
    }

    /// 把非 2xx 响应体映射成带稳定错误码的 ProviderError。
    async fn map_error_response(status: reqwest::StatusCode, body: String) -> ProviderError {
        // 尽量解析 OpenAI 错误体拿 message；解析失败就用原始 body 前缀。
        let message = serde_json::from_str::<ErrorResponse>(&body)
            .map(|e| e.error.message)
            .unwrap_or_else(|_| body.chars().take(300).collect::<String>());

        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            ProviderError::Auth { message }
        } else if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            ProviderError::RateLimited {
                retry_after_ms: None,
            }
        } else if status.is_client_error() {
            ProviderError::BadRequest { message }
        } else {
            ProviderError::Unknown {
                message: format!("HTTP {}: {message}", status.as_u16()),
            }
        }
    }

    /// 把 reqwest 传输层错误映射为领域错误（区分超时/连接/其他）。
    fn map_request_error(err: reqwest::Error) -> ProviderError {
        if err.is_timeout() {
            ProviderError::Timeout
        } else if err.is_connect() {
            ProviderError::Network {
                message: format!("connection failed: {err}"),
            }
        } else {
            ProviderError::Network {
                message: err.to_string(),
            }
        }
    }
}

#[async_trait]
impl ChatProvider for OpenAiChatProvider {
    fn id(&self) -> &str {
        &self.config.id
    }

    async fn list_models(&self) -> ProviderResult<Vec<ModelInfo>> {
        let url = format!("{}/models", self.config.base_url);
        let request = self.auth_headers(self.client.get(&url));
        let response = request.send().await.map_err(Self::map_request_error)?;

        let status = response.status();
        let body = response.text().await.map_err(|e| ProviderError::Network {
            message: format!("failed to read models response: {e}"),
        })?;
        if !status.is_success() {
            return Err(Self::map_error_response(status, body).await);
        }

        let parsed: ListModelsResponse =
            serde_json::from_str(&body).map_err(|e| ProviderError::Unknown {
                message: format!("failed to decode /models response: {e}"),
            })?;
        Ok(convert::parse_models(&parsed))
    }

    async fn stream_chat(
        &self,
        request: ChatRequest,
        cancel: &CancellationToken,
        sink: StreamSink<'_>,
    ) -> ProviderResult<()> {
        request.validate()?;
        cancel.check()?;

        let wire_request = convert::request_to_wire(&request)?;
        let url = format!("{}/chat/completions", self.config.base_url);
        let http_request = self.auth_headers(
            self.client
                .post(&url)
                .header(reqwest::header::ACCEPT, "text/event-stream")
                .json(&wire_request),
        );
        let response = http_request.send().await.map_err(Self::map_request_error)?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(Self::map_error_response(status, body).await);
        }

        // 把 reqwest 的 ByteStream 适配成 AsyncBufRead，按行喂给既有 SseDecoder。
        let byte_stream = response.bytes_stream();
        let stream_reader = StreamReader::new(byte_stream.map_err(std::io::Error::other));
        let mut line_reader = BufReader::new(stream_reader);
        let mut decoder = SseDecoder::new();
        let mut line = String::new();

        loop {
            cancel.check()?;
            line.clear();
            let bytes_read =
                line_reader
                    .read_line(&mut line)
                    .await
                    .map_err(|e| ProviderError::Network {
                        message: format!("error reading SSE stream: {e}"),
                    })?;
            if bytes_read == 0 {
                // 对端正常关闭但未见 [DONE]：视为流提前结束，交由上层判断是否缺 Done。
                break;
            }

            for event in decoder.push(&line) {
                match convert::parse_sse_data(&event.data)? {
                    None => continue, // [DONE] 或空负载
                    Some(chunk) => {
                        for stream_event in convert::chunk_to_events(&chunk) {
                            sink(stream_event);
                        }
                    }
                }
            }
        }

        // flush 解码器内可能残留的最后一个事件（无尾换行的边界）。
        if let Some(event) = decoder.finish() {
            if let Some(chunk) = convert::parse_sse_data(&event.data)? {
                for stream_event in convert::chunk_to_events(&chunk) {
                    sink(stream_event);
                }
            }
        }
        Ok(())
    }
}
