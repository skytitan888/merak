// SPDX-License-Identifier: MIT

//! 沙箱可行性探测的非 Windows 桩（M1S27）。
//!
//! macOS/Linux 的 OS 隔离机制（App Sandbox、seatpack/bubblewrap 等）不在 M1
//! 范围；本桩提供与 `sandbox_win` 相同的 API 表面，使平台无关策略层与调用方
//! 在三平台都能编译。真实边界一律报「需要后续里程碑」，失败关闭。

use super::error::{ComputerUseError, ComputerUseResult};
use super::sandbox::IsolationLevel;

/// 非 Windows 平台没有 Job Object 概念，恒为 false。
#[must_use]
pub fn current_process_in_job() -> bool {
    false
}

/// 启动期隔离能力探测（非 Windows）：M1 只有进程内策略可用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsolationProbe {
    /// 恒 false：无 Job Object。
    pub in_job: bool,
    /// 恒为进程内策略级别。
    pub available_level: IsolationLevel,
}

#[must_use]
pub fn probe_isolation_support() -> IsolationProbe {
    IsolationProbe {
        in_job: false,
        available_level: IsolationLevel::InProcess,
    }
}

/// 要求 OS 边界在非 Windows/M1 始终失败关闭，不降级裸跑。
///
/// # Errors
/// 恒返回 [`ComputerUseError::SandboxUnavailable`]，OS 沙箱是后续里程碑能力。
pub fn require_os_boundary() -> ComputerUseResult<IsolationProbe> {
    Err(ComputerUseError::SandboxUnavailable(
        "OS-level isolation is not implemented on this platform in M1; \
         only in-process policy is available"
            .to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_reports_in_process_only() {
        let probe = probe_isolation_support();
        assert!(!probe.in_job);
        assert_eq!(probe.available_level, IsolationLevel::InProcess);
        assert!(!current_process_in_job());
    }

    #[test]
    fn stub_require_os_boundary_fails_closed() {
        let err = require_os_boundary().unwrap_err();
        assert_eq!(err.code(), "computeruse.sandbox_unavailable");
    }
}
