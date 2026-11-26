// SPDX-License-Identifier: MIT

//! Windows 沙箱可行性只读探测（M1S27）。
//!
//! 本模块**不创建** AppContainer / Job Object / Windows Sandbox——那属于完整
//! F18 编排，明确留 M2（ADR-0048）。这里只做两件只读、确定性的事：
//! 1. [`current_process_in_job`]：用 `IsProcessInJob(GetCurrentProcess, NULL)`
//!    判断当前进程是否已运行在某个 Job Object 内（DSH 沙箱即把 agent 子进程
//!    收进 Job，M1S24 已用 P/Invoke 实证）；用于启动期环境自检与 ADR 证据。
//! 2. [`probe_isolation_support`]：汇总当前构建/环境能提供的隔离级别，
//!    AppContainer / Windows Sandbox 在 M1 一律报「需要 M2 编排」。
//!
//! # SAFETY 总则
//! 与 `win.rs` 一致，workspace 默认 `deny(unsafe_code)`，本模块模块级最小开口；
//! 每个 unsafe 块就近注释调用约定，只调只读 Win32 查询，不接收裸指针入参、
//! 不创建内核对象、不 panic。
#![allow(unsafe_code)]

use windows::core::BOOL;
use windows::Win32::System::JobObjects::IsProcessInJob;
use windows::Win32::System::Threading::GetCurrentProcess;

use super::error::ComputerUseResult;
use super::sandbox::IsolationLevel;

/// 当前进程是否已在某个 Job Object 内（只读查询，不创建 Job）。
///
/// `IsProcessInJob` 第二参传 NULL 表示「任意 Job」。DSH/CI 沙箱下返回 true；
/// 普通桌面双击启动通常返回 false（除非父进程把自己放进 Job）。
#[must_use]
pub fn current_process_in_job() -> bool {
    // SAFETY: GetCurrentProcess 返回伪句柄（-1），始终有效且无需 CloseHandle；
    // 第三参指向本函数栈上的 BOOL，调用只写该标量，生命周期覆盖调用全程。
    unsafe {
        let mut in_job = BOOL(0);
        // GetCurrentProcess 返回伪句柄 HANDLE，直接按值传入，无需 CloseHandle。
        if IsProcessInJob(GetCurrentProcess(), None, &mut in_job).is_ok() {
            in_job.as_bool()
        } else {
            // 查询失败按「无法证明已隔离」处理，调用方据此 fail-closed。
            false
        }
    }
}

/// 启动期隔离能力探测结果（只读事实，供 ADR/日志/未来 M2 装配决策）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsolationProbe {
    /// 当前进程已在 Job Object 内（系统级边界已存在，可承载基础限制）。
    pub in_job: bool,
    /// M1 可立即使用的级别：在 Job 内则报 JobObject，否则只有进程内策略。
    pub available_level: IsolationLevel,
}

/// 探测当前环境可提供的隔离级别。M1 不创建 OS 沙箱，因此：
/// - 在 Job 内 → [`IsolationLevel::JobObject`]（边界由外部宿主提供）；
/// - 不在 Job 内 → [`IsolationLevel::InProcess`]（仅 [`super::sandbox::SandboxPolicy`] 收口）。
///
/// AppContainer / Windows Sandbox 即便在 Windows 上也不在此返回——它们需要
/// 显式进程编排与能力清单（capability SID），是 M2 的 F18 工作。
#[must_use]
pub fn probe_isolation_support() -> IsolationProbe {
    let in_job = current_process_in_job();
    let available_level = if in_job {
        IsolationLevel::JobObject
    } else {
        IsolationLevel::InProcess
    };
    IsolationProbe {
        in_job,
        available_level,
    }
}

/// 要求进入带 OS 边界的隔离上下文；M1 做不到时显式失败关闭，不降级裸跑。
///
/// M2 在此处接 AppContainer/Job 创建逻辑；当前实现是一个语义占位，确保
/// 调用方在没有真实边界时拿到稳定错误码 `computeruse.sandbox_unavailable`，
/// 而不是误以为动作已被系统隔离。
///
/// # Errors
/// 当前环境只有进程内策略（无 Job/容器）时返回
/// [`crate::core::computeruse::error::ComputerUseError::SandboxUnavailable`]。
pub fn require_os_boundary() -> ComputerUseResult<IsolationProbe> {
    let probe = probe_isolation_support();
    if probe.available_level.has_os_boundary() {
        Ok(probe)
    } else {
        Err(super::error::ComputerUseError::SandboxUnavailable(
            "OS-level isolation (AppContainer/Windows Sandbox) is an M2 capability; \
             only in-process policy is available in M1"
                .to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_returns_consistent_level_and_job_flag() {
        let probe = probe_isolation_support();
        // 级别与 in_job 标志必须自洽。
        assert_eq!(
            probe.available_level.has_os_boundary(),
            probe.in_job,
            "available level must match the observed Job boundary"
        );
        if probe.in_job {
            assert_eq!(probe.available_level, IsolationLevel::JobObject);
        } else {
            assert_eq!(probe.available_level, IsolationLevel::InProcess);
        }
    }

    #[test]
    fn current_process_in_job_is_deterministic_across_calls() {
        // 只读查询在同一进程内结果稳定（不创建/销毁 Job）。
        let first = current_process_in_job();
        let second = current_process_in_job();
        assert_eq!(first, second);
    }

    #[test]
    fn require_os_boundary_agrees_with_probe() {
        let probe = probe_isolation_support();
        match require_os_boundary() {
            Ok(got) => {
                assert!(probe.in_job);
                assert_eq!(got.available_level, IsolationLevel::JobObject);
            }
            Err(err) => {
                assert!(!probe.in_job);
                assert_eq!(err.code(), "computeruse.sandbox_unavailable");
            }
        }
    }
}
