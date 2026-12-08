// SPDX-License-Identifier: MIT

//! computer-use 动作执行器的统一错误模型（M1S25）。
//!
//! 稳定错误码（[`ComputerUseError::code`]）是跨 IPC/前端的契约：前端按码本地化，
//! 不解析英文 message。与既有 `mcp.local.*`、`session.*` 等域保持同一风格。

use super::ElementSelector;

/// computer-use 执行期错误。
#[derive(Debug, thiserror::Error)]
pub enum ComputerUseError {
    /// 动作或选择器入参非法（空文本、空选择器等）。
    #[error("computer-use invalid argument: {0}")]
    Invalid(String),

    /// 选择器在目标子树内未命中任何元素。
    #[error("computer-use element not found for selector {selector:?}")]
    ElementNotFound { selector: ElementSelector },

    /// 命中元素但不支持该动作所需的 UIA 模式（如非可编辑元素做 InputText）。
    #[error("computer-use pattern unsupported: {0}")]
    PatternUnsupported(String),

    /// Windows UIA/COM 调用失败（HRESULT 经 message 携带，不泄漏裸指针）。
    #[error("computer-use UIA failure: {0}")]
    Uia(String),

    /// 当前平台不支持 UIA（非 Windows 桩执行器）。
    #[error("computer-use not supported on this platform: {0}")]
    NotSupported(String),

    /// 动作请求的资源超出当前隔离上下文的授权边界（预闸拒绝，fail-closed）。
    #[error("computer-use sandbox denied {resource}: {reason}")]
    SandboxDenied { resource: String, reason: String },

    /// 隔离运行时在当前环境不可用（无法进入受限上下文，拒绝降级裸跑）。
    #[error("computer-use sandbox unavailable: {0}")]
    SandboxUnavailable(String),

    /// 屏幕截图失败（无显示器/GDI 调用失败，M1S26 视觉兜底通道）。
    #[error("computer-use screen capture failed: {0}")]
    Capture(String),

    /// VLM 视觉定位调用失败（网络/非 2xx/响应无法解析，M1S26 视觉兜底通道）。
    #[error("computer-use vision locator failure: {0}")]
    Vision(String),
}

impl ComputerUseError {
    /// 构造“元素未找到”错误的便捷入口。
    #[must_use]
    pub fn element_not_found(selector: &ElementSelector) -> Self {
        Self::ElementNotFound {
            selector: selector.clone(),
        }
    }

    /// 稳定错误码（snake_case，IPC/前端契约，勿随措辞改动）。
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            ComputerUseError::Invalid(_) => "computeruse.invalid_argument",
            ComputerUseError::ElementNotFound { .. } => "computeruse.element_not_found",
            ComputerUseError::PatternUnsupported(_) => "computeruse.pattern_unsupported",
            ComputerUseError::Uia(_) => "computeruse.uia_failure",
            ComputerUseError::NotSupported(_) => "computeruse.not_supported",
            ComputerUseError::SandboxDenied { .. } => "computeruse.sandbox_denied",
            ComputerUseError::SandboxUnavailable(_) => "computeruse.sandbox_unavailable",
            ComputerUseError::Capture(_) => "computeruse.capture_failed",
            ComputerUseError::Vision(_) => "computeruse.vision_failed",
        }
    }
}

/// 模块级 Result 别名。
pub type ComputerUseResult<T> = Result<T, ComputerUseError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_are_stable_strings() {
        let cases = [
            (
                ComputerUseError::Invalid("x".into()),
                "computeruse.invalid_argument",
            ),
            (
                ComputerUseError::element_not_found(&ElementSelector::any()),
                "computeruse.element_not_found",
            ),
            (
                ComputerUseError::PatternUnsupported("invoke".into()),
                "computeruse.pattern_unsupported",
            ),
            (
                ComputerUseError::Uia("0x800".into()),
                "computeruse.uia_failure",
            ),
            (
                ComputerUseError::NotSupported("linux".into()),
                "computeruse.not_supported",
            ),
            (
                ComputerUseError::SandboxDenied {
                    resource: "fs".into(),
                    reason: "outside boundary".into(),
                },
                "computeruse.sandbox_denied",
            ),
            (
                ComputerUseError::SandboxUnavailable("appcontainer".into()),
                "computeruse.sandbox_unavailable",
            ),
            (
                ComputerUseError::Capture("gdi".into()),
                "computeruse.capture_failed",
            ),
            (
                ComputerUseError::Vision("decode".into()),
                "computeruse.vision_failed",
            ),
        ];
        for (err, expected) in cases {
            assert_eq!(err.code(), expected);
        }
    }

    #[test]
    fn element_not_found_carries_selector_snapshot() {
        let selector = ElementSelector {
            name: Some("确定".into()),
            control_type: Some("button".into()),
            automation_id: None,
        };
        match ComputerUseError::element_not_found(&selector) {
            ComputerUseError::ElementNotFound { selector: got } => assert_eq!(got, selector),
            other => panic!("unexpected variant: {other:?}"),
        }
    }
}
