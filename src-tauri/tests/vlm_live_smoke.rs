//! M1S26 端到端：对真实 OpenAI 兼容多模态端点发一帧截图，验证 VLM 定位全链路。
//!
//! 与纯逻辑单测（`core::computeruse::vlm::tests`，全 mock、无网络）互补：本测试真正
//! 发起 HTTPS 多模态调用，覆盖 TLS、Bearer 鉴权、image_url data URL、严格 JSON 矩形
//! 解析到 [`merak::core::computeruse::LocatedElement`] 的端到端翻译。
//!
//! 运行前提（CI/无密钥环境不配置即优雅 skip，不计失败）：
//! - `MERAK_PROVIDER_BASE_URL`：OpenAI 兼容网关根，如 `https://example.com/v1`
//! - `MERAK_PROVIDER_API_KEY`：Bearer token（仅经环境变量注入，绝不写源码/配置/日志）
//! - `MERAK_VLM_MODEL`：支持视觉（image_url）的模型 ID（纯文本模型无法看图）
//!
//! 密钥纪律：本文件不出现任何真实 key；断言只比较结构，不打印鉴权头或环境值。

use merak::core::computeruse::{
    parse_rect_reply, ScreenFrame, VisualLocator, VlmLocatorConfig, VlmVisualLocator,
};

/// 测试前置；base/key/model 任一缺失即 skip。
struct VlmHarness {
    base_url: String,
    api_key: String,
    model: String,
}

impl VlmHarness {
    fn from_env() -> Option<Self> {
        let base_url = std::env::var("MERAK_PROVIDER_BASE_URL").ok()?;
        let api_key = std::env::var("MERAK_PROVIDER_API_KEY").ok()?;
        let model = std::env::var("MERAK_VLM_MODEL").ok()?;
        if base_url.trim().is_empty() || api_key.trim().is_empty() || model.trim().is_empty() {
            return None;
        }
        Some(Self {
            base_url,
            api_key,
            model,
        })
    }

    fn locator(&self) -> VlmVisualLocator {
        VlmVisualLocator::new(VlmLocatorConfig {
            id: "vlm-live-smoke".to_string(),
            base_url: self.base_url.clone(),
            api_key: self.api_key.clone(),
            model: self.model.clone(),
        })
        .expect("build VLM locator")
    }
}

/// 构造一帧确定性纯色 2×2 BGRA 位图（bottom-up），仅用于打通编码+请求链路；
/// 真实坐标正确性由模型对真实截图的回复决定，这里只验证返回矩形落在帧内。
fn tiny_frame() -> ScreenFrame {
    // 4 像素 × 4 字节，全不透明灰（B=G=R=128,A=255）。
    let bgra = [128u8, 128, 128, 255].repeat(4);
    ScreenFrame::new(2, 2, bgra).expect("valid 2x2 frame")
}

/// 真实多模态定位：请求返回可解析且矩形通过帧边界校验。
#[tokio::test]
async fn live_vlm_locates_inside_frame() {
    let Some(harness) = VlmHarness::from_env() else {
        eprintln!(
            "skip: MERAK_PROVIDER_BASE_URL / API_KEY / MERAK_VLM_MODEL 未配置（真实 VLM 冒烟，CI 无密钥跳过）"
        );
        return;
    };

    let frame = tiny_frame();
    let locator = harness.locator();
    // 2×2 帧里让模型定位“画面中心区域”；无论模型如何理解，返回矩形都必须落在 2×2 内。
    let element = locator
        .locate(&frame, "the center of the image")
        .await
        .expect("live VLM locate succeeds");
    element
        .validate_against_frame(&frame)
        .expect("returned rect is inside the frame");
}

/// 纯解析回归（不触网）：即便在 live 文件里也保证 not_found 路径稳定可测。
#[test]
fn parse_not_found_reply_maps_to_element_not_found() {
    let frame = tiny_frame();
    let err = parse_rect_reply(r#"{"not_found":true}"#, &frame).unwrap_err();
    assert_eq!(err.code(), "computeruse.element_not_found");
}
