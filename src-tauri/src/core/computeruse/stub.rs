// SPDX-License-Identifier: MIT

//! 非 Windows 平台的 UIA 执行器桩。
//!
//! UIA 是 Windows 专属能力；macOS（AX）/Linux（AT-SPI）在路线图上另立模块。
//! 为保证三平台 `cargo check`/编译产物一致，这里给一个实现了 [`UiaActionExecutor`]
//! 的桩：任何动作都显式返回 [`ComputerUseError::NotSupported`]，失败关闭，
//! 绝不静默成功。

use super::{
    ActionOutcome, ComputerAction, ComputerUseError, ComputerUseResult, UiaActionExecutor,
};

/// 非 Windows 平台桩执行器（无状态、零字段）。
#[derive(Debug, Clone, Copy, Default)]
pub struct StubUiaExecutor;

impl UiaActionExecutor for StubUiaExecutor {
    fn execute_action(&self, _action: &ComputerAction) -> ComputerUseResult<ActionOutcome> {
        Err(ComputerUseError::NotSupported(
            "UIA computer-use is only implemented on Windows".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::computeruse::ElementSelector;

    #[test]
    fn stub_fails_closed_with_not_supported() {
        let executor = StubUiaExecutor;
        let action = ComputerAction::Invoke {
            selector: ElementSelector::any(),
        };
        match executor.execute_action(&action) {
            Err(ComputerUseError::NotSupported(_)) => {}
            other => panic!("expected NotSupported, got {other:?}"),
        }
    }
}
