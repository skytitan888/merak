// SPDX-License-Identifier: MIT

//! VLM 视觉定位器（M1S26）：截图兜底通道的真实供应商实现。
//!
//! 当 UIA 元素树缺失（自绘/Canvas/远程桌面）时，把 [`crate::core::computeruse::vision::ScreenFrame`]
//! 编码成 PNG data URL，发给一个 OpenAI 兼容的多模态模型，让它只回一个严格 JSON 矩形，
//! 再解析为 [`crate::core::computeruse::vision::LocatedElement`]。
//!
//! # 设计约束（ADR-0058/ADR-0060）
//! - 复用现有 OpenAI 兼容网关与 reqwest(rustls/ring) 装配，不新增供应商、不引多模态 SDK。
//! - 失败关闭：HTTP/解析/越界任一环节失败都返回错误，绝不返回猜测坐标。
//! - 纯解析逻辑（[`parse_rect_reply`]）与网络分离，离线可完整单测；真实调用走 env 门控的
//!   集成测试（无密钥自动 skip）。
//! - 模型 ID 是运行期注入参数（[`VlmLocatorConfig::model`]），不硬编码具体厂商型号。

use serde::Deserialize;

use crate::core::computeruse::error::{ComputerUseError, ComputerUseResult};
use crate::core::computeruse::frame_codec::encode_data_url;
use crate::core::computeruse::vision::{LocatedElement, ScreenFrame, VisualLocator};
use crate::providers::http_tls::build_http_client;

/// VLM 定位器的运行期配置（与 OpenAI 兼容 provider 同形）。
#[derive(Debug, Clone)]
pub struct VlmLocatorConfig {
    /// 稳定标识，用于日志/路由。
    pub id: String,
    /// 已去尾斜杠的 OpenAI 兼容网关根，如 `https://api.example.com/v1`。
    pub base_url: String,
    /// Bearer token；本地无鉴权后端可为空串（此时不发 Authorization 头）。
    pub api_key: String,
    /// 支持视觉（image_url 多模态）的模型 ID，由调用方/配置提供。
    pub model: String,
}

/// 基于 OpenAI 兼容多模态接口的视觉定位器。
#[derive(Debug, Clone)]
pub struct VlmVisualLocator {
    config: VlmLocatorConfig,
    client: reqwest::Client,
}

impl VlmVisualLocator {
    /// 用共享 TLS 策略构造；base URL 规范化（去末尾斜杠）。
    ///
    /// # Errors
    ///
    /// HTTP 客户端装配失败时返回 [`ComputerUseError::Vision`]。
    pub fn new(config: VlmLocatorConfig) -> ComputerUseResult<Self> {
        let client = build_http_client()
            .map_err(|err| ComputerUseError::Vision(format!("build HTTP client failed: {err}")))?;
        Ok(Self {
            config: VlmLocatorConfig {
                base_url: config.base_url.trim_end_matches('/').to_string(),
                ..config
            },
            client,
        })
    }

    /// 构造发给模型的提示词：要求只回 JSON 矩形，并给出帧尺寸作为坐标边界。
    fn build_prompt(prompt: &str, frame: &ScreenFrame) -> String {
        format!(
            "You are a UI element locator. In the supplied {w}x{h} screenshot, locate the element described by: \
             \"{user_prompt}\". Respond with ONLY a minified JSON object and no prose, shaped \
             {{\"x\":number,\"y\":number,\"width\":number,\"height\":number,\"confidence\":number}} using \
             top-left origin pixel coordinates within the image. confidence must be in [0,1]. If the element \
             is not visible, respond with exactly {{\"not_found\":true}}.",
            w = frame.width,
            h = frame.height,
            user_prompt = prompt
        )
    }

    /// 非流式多模态 chat/completions 调用，返回模型文本回复。
    async fn request_rect_text(
        &self,
        frame: &ScreenFrame,
        prompt: &str,
    ) -> ComputerUseResult<String> {
        let data_url = encode_data_url(frame)?;
        let url = format!("{}/chat/completions", self.config.base_url);
        let body = serde_json::json!({
            "model": self.config.model,
            "max_tokens": 256,
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "text", "text": Self::build_prompt(prompt, frame) },
                    { "type": "image_url", "image_url": { "url": data_url } }
                ]
            }]
        });

        let mut request = self.client.post(&url).json(&body);
        if !self.config.api_key.is_empty() {
            request = request.bearer_auth(&self.config.api_key);
        }
        let response = request
            .send()
            .await
            .map_err(|err| ComputerUseError::Vision(format!("VLM request failed: {err}")))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|err| ComputerUseError::Vision(format!("read VLM response failed: {err}")))?;
        if !status.is_success() {
            return Err(ComputerUseError::Vision(format!(
                "VLM returned HTTP {}: {}",
                status.as_u16(),
                text.chars().take(300).collect::<String>()
            )));
        }
        let parsed: ChatCompletionResponse = serde_json::from_str(&text).map_err(|err| {
            ComputerUseError::Vision(format!("decode VLM response failed: {err}"))
        })?;
        parsed
            .choices
            .first()
            .and_then(|c| c.message.content.clone())
            .ok_or_else(|| {
                ComputerUseError::Vision("VLM response had no message content".to_string())
            })
    }
}

#[async_trait::async_trait]
impl VisualLocator for VlmVisualLocator {
    async fn locate(&self, frame: &ScreenFrame, prompt: &str) -> ComputerUseResult<LocatedElement> {
        let reply = self.request_rect_text(frame, prompt).await?;
        parse_rect_reply(&reply, frame)
    }
}

/// 非流式 chat/completions 响应的最小 DTO（只取需要的字段，忽略其余）。
#[derive(Debug, Deserialize)]
struct ChatCompletionResponse {
    #[serde(default)]
    choices: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    message: Message,
}

#[derive(Debug, Deserialize)]
struct Message {
    #[serde(default)]
    content: Option<String>,
}

/// 模型回的矩形 JSON（字段全部可选，缺失即解析失败，不猜默认坐标）。
#[derive(Debug, Deserialize)]
struct RectReply {
    #[serde(default)]
    x: Option<serde_json::Number>,
    #[serde(default)]
    y: Option<serde_json::Number>,
    #[serde(default)]
    width: Option<serde_json::Number>,
    #[serde(default)]
    height: Option<serde_json::Number>,
    #[serde(default)]
    confidence: Option<serde_json::Number>,
    #[serde(default)]
    not_found: Option<bool>,
}

/// 从模型文本回复中解析矩形；容忍 ```json 代码围栏与前后多余 prose，但不接受缺字段。
///
/// # Errors
///
/// 模型显式回 `not_found` → [`ComputerUseError::ElementNotFound`]；
/// 找不到 JSON、缺字段、数值非法或矩形越界 → [`ComputerUseError::Vision`] /
/// [`ComputerUseError::Invalid`]（越界由 [`LocatedElement::validate_against_frame`] 判定）。
pub fn parse_rect_reply(reply: &str, frame: &ScreenFrame) -> ComputerUseResult<LocatedElement> {
    // 截取第一个 { 到最后一个 } 之间的子串，剥离代码围栏/散文。
    let start = reply.find('{').ok_or_else(|| {
        ComputerUseError::Vision("VLM reply contained no JSON object".to_string())
    })?;
    let end = reply.rfind('}').ok_or_else(|| {
        ComputerUseError::Vision("VLM reply JSON object was not closed".to_string())
    })?;
    if end < start {
        return Err(ComputerUseError::Vision(
            "VLM reply JSON delimiters are malformed".to_string(),
        ));
    }
    let json_text = &reply[start..=end];
    let rect: RectReply = serde_json::from_str(json_text)
        .map_err(|err| ComputerUseError::Vision(format!("parse VLM rect JSON failed: {err}")))?;

    if rect.not_found == Some(true) {
        return Err(ComputerUseError::ElementNotFound {
            selector: crate::core::computeruse::ElementSelector::default(),
        });
    }

    let num = |n: Option<serde_json::Number>, field: &str| -> ComputerUseResult<u32> {
        let n =
            n.ok_or_else(|| ComputerUseError::Vision(format!("VLM rect missing field `{field}`")))?;
        n.as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| {
                ComputerUseError::Vision(format!(
                    "VLM rect field `{field}` is not a non-negative integer: {n}"
                ))
            })
    };

    let confidence = rect
        .confidence
        .as_ref()
        .and_then(serde_json::Number::as_f64)
        .unwrap_or(1.0);

    let element = LocatedElement {
        x: num(rect.x, "x")?,
        y: num(rect.y, "y")?,
        width: num(rect.width, "width")?,
        height: num(rect.height, "height")?,
        confidence,
    };
    element.validate_against_frame(frame)?;
    Ok(element)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> ScreenFrame {
        ScreenFrame::new(100, 100, vec![0u8; 40_000]).unwrap()
    }

    #[test]
    fn parses_clean_rect_json() {
        let reply = r#"{"x":10,"y":20,"width":30,"height":40,"confidence":0.92}"#;
        let got = parse_rect_reply(reply, &frame()).unwrap();
        assert_eq!(
            got,
            LocatedElement {
                x: 10,
                y: 20,
                width: 30,
                height: 40,
                confidence: 0.92
            }
        );
    }

    #[test]
    fn tolerates_fence_and_surrounding_prose() {
        let reply =
            "Here is the result:\n```json\n{\"x\":1,\"y\":2,\"width\":3,\"height\":4}\n```\nDone.";
        let got = parse_rect_reply(reply, &frame()).unwrap();
        assert_eq!(got.x, 1);
        assert_eq!(got.confidence, 1.0); // 缺省置信度回落 1.0
    }

    #[test]
    fn not_found_maps_to_element_not_found() {
        let err = parse_rect_reply(r#"{"not_found":true}"#, &frame()).unwrap_err();
        assert_eq!(err.code(), "computeruse.element_not_found");
    }

    #[test]
    fn missing_field_is_vision_error_not_guess() {
        let err = parse_rect_reply(r#"{"x":1,"y":2}"#, &frame()).unwrap_err();
        assert_eq!(err.code(), "computeruse.vision_failed");
    }

    #[test]
    fn out_of_frame_rect_rejected() {
        let reply = r#"{"x":90,"y":90,"width":30,"height":30,"confidence":1}"#;
        let err = parse_rect_reply(reply, &frame()).unwrap_err();
        assert_eq!(err.code(), "computeruse.invalid_argument");
    }

    #[test]
    fn no_json_at_all_is_vision_error() {
        let err = parse_rect_reply("I cannot see anything", &frame()).unwrap_err();
        assert_eq!(err.code(), "computeruse.vision_failed");
    }
}
