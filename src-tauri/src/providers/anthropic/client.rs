// SPDX-License-Identifier: MIT

//! Anthropic Messages API adapter（E4S2）。
//!
//! 与 [`crate::providers::openai::client::OpenAiChatProvider`] 同构，差异只在：
//! - 端点 `POST {base}/messages`、`GET {base}/models`。
//! - 鉴权头 `x-api-key` + 固定 `anthropic-version`，而非 Bearer。
//! - 流解析走有状态的 [`super::convert::StreamParser`]（工具参数跨片聚合）。
//!
//! 传输关注点（TLS 装配、reqwest 客户端）在 [`crate::providers::http_tls`]；
//! 线协议解析全部在 [`super::convert`] 纯函数/解析器里，本文件只编排字节流与错误映射。

use async_trait::async_trait;
use futures_util::TryStreamExt;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::io::StreamReader;

use crate::providers::cancel::CancellationToken;
use crate::providers::error::{ProviderError, ProviderResult};
use crate::providers::provider::{ChatProvider, StreamSink};
use crate::providers::sse::SseDecoder;
use crate::providers::types::{ChatRequest, ModelInfo};

use super::convert::{self, StreamParser};
use super::wire::{ErrorResponse, ListModelsResponse};

/// 固定的 Anthropic API 版本头（Messages 流式协议稳定版）。
const ANTHROPIC_VERSION: &str = "2023-06-01";

/// Anthropic provider 的运行时配置。
#[derive(Debug, Clone)]
pub struct AnthropicProviderConfig {
    /// 稳定标识（对应 provider 配置 id），用于 ChatProvider::id 与日志。
    pub id: String,
    /// 已去尾斜杠的 base URL，官方为 `https://api.anthropic.com`。
    pub base_url: String,
    /// API key；本地无鉴权后端可为空串（此时不发 x-api-key 头）。
    pub api_key: String,
}

/// 基于 reqwest + SSE 的 Anthropic ChatProvider。
#[derive(Debug, Clone)]
pub struct AnthropicChatProvider {
    config: AnthropicProviderConfig,
    client: reqwest::Client,
}

impl AnthropicChatProvider {
    /// 用共享 TLS 策略构造；base URL 规范化（去末尾斜杠）。
    pub fn new(config: AnthropicProviderConfig) -> ProviderResult<Self> {
        let client = crate::providers::http_tls::build_http_client()?;
        Ok(Self {
            config: AnthropicProviderConfig {
                base_url: config.base_url.trim_end_matches('/').to_string(),
                ..config
            },
            client,
        })
    }

    /// 叠加 Anthropic 固定头与可选鉴权头。
    fn auth_headers(&self, mut request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        request = request.header("anthropic-version", ANTHROPIC_VERSION);
        if !self.config.api_key.is_empty() {
            request = request.header("x-api-key", &self.config.api_key);
        }
        request
    }

    /// 把非 2xx 响应体映射成带稳定错误码的 ProviderError。
    async fn map_error_response(status: reqwest::StatusCode, body: String) -> ProviderError {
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
impl ChatProvider for AnthropicChatProvider {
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
        let url = format!("{}/messages", self.config.base_url);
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

        // reqwest ByteStream → AsyncBufRead，按行喂给既有 SseDecoder，再交有状态解析器。
        let byte_stream = response.bytes_stream();
        let stream_reader = StreamReader::new(byte_stream.map_err(std::io::Error::other));
        let mut line_reader = BufReader::new(stream_reader);
        let mut decoder = SseDecoder::new();
        let mut parser = StreamParser::new();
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
                break;
            }

            for event in decoder.push(&line) {
                match convert::parse_sse_data(&event.data)? {
                    None => continue,
                    Some(stream_message) => {
                        for stream_event in parser.handle(&stream_message) {
                            sink(stream_event);
                        }
                    }
                }
            }
        }

        // flush 解码器内可能残留的最后一个事件（无尾换行的边界）。
        if let Some(event) = decoder.finish() {
            if let Some(stream_message) = convert::parse_sse_data(&event.data)? {
                for stream_event in parser.handle(&stream_message) {
                    sink(stream_event);
                }
            }
        }
        Ok(())
    }
}
