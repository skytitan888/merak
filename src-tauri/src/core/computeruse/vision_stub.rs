// SPDX-License-Identifier: MIT

//! 非 Windows 平台的截图桩（M1S26）。
//!
//! 与 [`super::stub`] 同一失败关闭策略：显式返回 `NotSupported`，让三平台
//! `cargo check` 共享同一套平台无关 vision 类型与端口，真实截图能力仅在 Windows
//! （GDI）提供。macOS（Core Graphics）/Linux（PipeWire/X11）实现留后续里程碑。

use super::error::{ComputerUseError, ComputerUseResult};
use super::vision::{ScreenCapturer, ScreenFrame};

/// 非 Windows 平台的截图器：任何截屏请求都失败关闭，不返回空帧冒充成功。
#[derive(Debug, Clone, Copy, Default)]
pub struct StubScreenCapturer;

impl ScreenCapturer for StubScreenCapturer {
    fn capture_primary_screen(&self) -> ComputerUseResult<ScreenFrame> {
        Err(ComputerUseError::NotSupported(
            "screen capture is only implemented for Windows (GDI) in M1; \
             macOS/Linux capture is a later milestone"
                .to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_capturer_fails_closed_with_stable_code() {
        let err = StubScreenCapturer.capture_primary_screen().unwrap_err();
        assert_eq!(err.code(), "computeruse.not_supported");
    }
}
