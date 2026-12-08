// SPDX-License-Identifier: MIT

//! 截图与视觉定位的平台无关层（M1S26）。
//!
//! M1S25 的 UIA 动作执行器依赖元素树；当目标应用是自绘/无 UIA 树（游戏、
//! 远程桌面、Canvas 应用）时需要「截图 → VLM 看图定位 → 回落到 UIA/坐标」的
//! 兜底通道。本模块只定义**端口与纯数据类型**：
//! - [`ScreenCapturer`]：产出一帧原始屏幕位图（平台子模块用 GDI 实现）；
//! - [`VisualLocator`]：把位图+自然语言提示解析为元素矩形，真实 VLM 供应商
//!   接入是后续工作，M1 提供 [`UnavailableVisualLocator`] 显式失败关闭，
//!   绝不返回猜测坐标导致误点击。
//!
//! 设计边界（ADR-0058）：
//! - 不绑定任何 VLM 供应商、不发起网络请求；trait 是注入点，集成层按需装配。
//! - 位图保留 GDI 原生 BGRA、自底上行序，由最终消费方（VLM 编码器）转换，
//!   核心层不引图像库、不做颜色空间处理（零新依赖）。
//! - 所有失败走 [`super::error::ComputerUseError`] 稳定错误码，前端按码本地化。

use super::error::{ComputerUseError, ComputerUseResult};

/// 一帧原始屏幕位图。
///
/// `bgra` 为 32 位/像素、每像素 4 字节（B-G-R-A 顺序，A 通常为 255），
/// 行序自底向上（GDI `GetDIBits` 的原生布局，与 DIB 正高度语义一致）。
/// 长度恒等于 `width * height * 4`，由构造处校验。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenFrame {
    /// 帧宽度（像素）。
    pub width: u32,
    /// 帧高度（像素）。
    pub height: u32,
    /// BGRA 原始字节，长度 = width × height × 4。
    pub bgra: Vec<u8>,
}

impl ScreenFrame {
    /// 构造一帧并校验字节长度与维度自洽；不一致返回稳定错误而非 panic。
    ///
    /// # Errors
    /// 维度为 0 或字节长度不等于 `width * height * 4` 时返回
    /// [`ComputerUseError::Invalid`]。
    pub fn new(width: u32, height: u32, bgra: Vec<u8>) -> ComputerUseResult<Self> {
        let pixel_len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| ComputerUseError::Invalid("frame dimensions overflow usize".into()))?;
        if width == 0 || height == 0 {
            return Err(ComputerUseError::Invalid(
                "screen frame must have non-zero dimensions".into(),
            ));
        }
        if bgra.len() != pixel_len {
            return Err(ComputerUseError::Invalid(format!(
                "screen frame byte length {} does not match width×height×4 = {pixel_len}",
                bgra.len()
            )));
        }
        Ok(Self {
            width,
            height,
            bgra,
        })
    }

    /// 像素总数（width × height）。
    #[must_use]
    pub fn pixel_count(&self) -> usize {
        self.width as usize * self.height as usize
    }
}

/// VLM 定位返回的元素矩形（帧坐标系，左上原点）。
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocatedElement {
    /// 矩形左上角 x（帧像素坐标）。
    pub x: u32,
    /// 矩形左上角 y（帧像素坐标）。
    pub y: u32,
    /// 矩形宽度（像素，恒 > 0）。
    pub width: u32,
    /// 矩形高度（像素，恒 > 0）。
    pub height: u32,
    /// 供应商置信度，区间 [0.0, 1.0]；无置信度概念的实现可回 1.0。
    pub confidence: f64,
}

impl LocatedElement {
    /// 矩形中心点 x（供坐标回落动作使用，向下取整）。
    #[must_use]
    pub fn center_x(&self) -> u32 {
        self.x + self.width / 2
    }

    /// 矩形中心点 y（供坐标回落动作使用，向下取整）。
    #[must_use]
    pub fn center_y(&self) -> u32 {
        self.y + self.height / 2
    }

    /// 校验矩形落在帧内且尺寸为正；越界/退化矩形返回稳定错误。
    ///
    /// # Errors
    /// 尺寸为 0、置信度越界或矩形超出帧边界时返回 [`ComputerUseError::Invalid`]。
    pub fn validate_against_frame(&self, frame: &ScreenFrame) -> ComputerUseResult<()> {
        if self.width == 0 || self.height == 0 {
            return Err(ComputerUseError::Invalid(
                "located element must have non-zero size".into(),
            ));
        }
        if !(0.0..=1.0).contains(&self.confidence) {
            return Err(ComputerUseError::Invalid(format!(
                "locator confidence {} outside [0.0, 1.0]",
                self.confidence
            )));
        }
        let right = self
            .x
            .checked_add(self.width)
            .ok_or_else(|| ComputerUseError::Invalid("located element x+width overflow".into()))?;
        let bottom = self
            .y
            .checked_add(self.height)
            .ok_or_else(|| ComputerUseError::Invalid("located element y+height overflow".into()))?;
        if right > frame.width || bottom > frame.height {
            return Err(ComputerUseError::Invalid(format!(
                "located element rect ({right}×{bottom}) exceeds frame ({}×{})",
                frame.width, frame.height
            )));
        }
        Ok(())
    }
}

/// 屏幕截图端口：平台子模块提供 GDI/系统 API 实现。
///
/// 同步签名与 [`super::UiaActionExecutor`] 一致——系统图形 API 是阻塞调用，
/// 需要异步时由集成层 `spawn_blocking` 包裹。
pub trait ScreenCapturer: Send + Sync {
    /// 截取主显示器整屏，返回原始 BGRA 帧。
    ///
    /// # Errors
    /// 无可用显示器、GDI 调用失败或位图校验失败时返回
    /// [`ComputerUseError::Capture`] / [`ComputerUseError::Invalid`]。
    fn capture_primary_screen(&self) -> ComputerUseResult<ScreenFrame>;
}

/// 视觉定位端口：把「帧 + 自然语言提示」解析为元素矩形。
///
/// 实现方负责调用具体 VLM（或未来的本地多模态模型）；核心层只定义契约。
/// 提示语示例：`"the Send button in the chat composer"`。
///
/// M1S26：定位器的真实实现是一次多模态 HTTP 调用，故 trait 为 async
/// （[`async_trait`]）；纯逻辑测试用脚本化实现，无网络。
#[async_trait::async_trait]
pub trait VisualLocator: Send + Sync {
    /// 在给定帧中定位与提示匹配的元素；找不到返回
    /// [`ComputerUseError::ElementNotFound`]，不得用猜测坐标兜底。
    ///
    /// # Errors
    /// 供应商调用失败、响应无法解析或元素未命中时返回对应稳定错误码。
    async fn locate(&self, frame: &ScreenFrame, prompt: &str) -> ComputerUseResult<LocatedElement>;
}

/// 未配置真实 VLM 时的失败关闭占位定位器。
///
/// 任何定位请求都返回 [`ComputerUseError::NotSupported`]，确保在供应商接入前
/// 视觉兜底通道不会静默产出错误坐标。装配默认值，待 M2 供应商集成时替换。
#[derive(Debug, Clone, Copy, Default)]
pub struct UnavailableVisualLocator;

#[async_trait::async_trait]
impl VisualLocator for UnavailableVisualLocator {
    async fn locate(
        &self,
        _frame: &ScreenFrame,
        _prompt: &str,
    ) -> ComputerUseResult<LocatedElement> {
        Err(ComputerUseError::NotSupported(
            "no VLM visual locator configured; vision fallback is an M2 supplier integration"
                .to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_constructor_validates_dimensions_and_byte_length() {
        // 2×2 32bpp = 16 字节，合法。
        let frame = ScreenFrame::new(2, 2, vec![0u8; 16]).unwrap();
        assert_eq!(frame.pixel_count(), 4);
        assert_eq!(frame.bgra.len(), 16);

        // 零维度拒绝。
        assert!(matches!(
            ScreenFrame::new(0, 2, vec![0u8; 16]),
            Err(ComputerUseError::Invalid(_))
        ));
        // 字节长度不匹配拒绝（防半帧/越界读取）。
        assert!(matches!(
            ScreenFrame::new(2, 2, vec![0u8; 15]),
            Err(ComputerUseError::Invalid(_))
        ));
        // 维度乘积溢出 usize 的极端输入不 panic。
        assert!(matches!(
            ScreenFrame::new(u32::MAX, u32::MAX, vec![]),
            Err(ComputerUseError::Invalid(_))
        ));
    }

    #[test]
    fn located_element_center_and_frame_validation() {
        let frame = ScreenFrame::new(100, 100, vec![0u8; 40_000]).unwrap();
        let ok = LocatedElement {
            x: 10,
            y: 20,
            width: 30,
            height: 40,
            confidence: 0.9,
        };
        ok.validate_against_frame(&frame).unwrap();
        assert_eq!(ok.center_x(), 25);
        assert_eq!(ok.center_y(), 40);

        // 越界矩形拒绝。
        let overflow = LocatedElement {
            x: 90,
            y: 0,
            width: 20,
            height: 10,
            confidence: 1.0,
        };
        assert!(matches!(
            overflow.validate_against_frame(&frame),
            Err(ComputerUseError::Invalid(_))
        ));
        // 退化（零尺寸）拒绝。
        let degenerate = LocatedElement {
            x: 0,
            y: 0,
            width: 0,
            height: 10,
            confidence: 1.0,
        };
        assert!(matches!(
            degenerate.validate_against_frame(&frame),
            Err(ComputerUseError::Invalid(_))
        ));
        // 置信度越界拒绝。
        let bad_conf = LocatedElement {
            x: 0,
            y: 0,
            width: 10,
            height: 10,
            confidence: 1.5,
        };
        assert!(matches!(
            bad_conf.validate_against_frame(&frame),
            Err(ComputerUseError::Invalid(_))
        ));
    }

    /// 脚本化定位器：验证 trait 可注入，测试只覆盖成功路径的矩形校验。
    struct ScriptedLocator {
        reply: LocatedElement,
    }

    #[async_trait::async_trait]
    impl VisualLocator for ScriptedLocator {
        async fn locate(
            &self,
            _frame: &ScreenFrame,
            _prompt: &str,
        ) -> ComputerUseResult<LocatedElement> {
            Ok(self.reply)
        }
    }

    #[tokio::test]
    async fn unavailable_locator_fails_closed_with_stable_code() {
        let frame = ScreenFrame::new(4, 4, vec![0u8; 64]).unwrap();
        let err = UnavailableVisualLocator
            .locate(&frame, "the submit button")
            .await
            .unwrap_err();
        assert_eq!(err.code(), "computeruse.not_supported");
    }

    #[tokio::test]
    async fn locator_trait_is_injectable_and_returns_validated_rect() {
        let frame = ScreenFrame::new(8, 8, vec![0u8; 256]).unwrap();
        let locator = ScriptedLocator {
            reply: LocatedElement {
                x: 1,
                y: 1,
                width: 2,
                height: 2,
                confidence: 1.0,
            },
        };
        let got = locator.locate(&frame, "edit").await.unwrap();
        got.validate_against_frame(&frame).unwrap();
        assert_eq!(got.center_x(), 2);
    }
}
