// SPDX-License-Identifier: MIT

//! 非 Windows 平台的 ACP 进程宿主桩（M2S2，失败关闭）。
//!
//! Merak M2 的 ACP 进程托管首发 Windows（对齐产品决策：computer-use 与桌面集成
//! Windows 优先）。为保证三平台 `cargo check` 一致，非 Windows 提供同签名桩，
//! 任何 spawn 尝试都返回 [`AcpRuntimeError::NotSupported`]，不静默成功。
//! 协议状态机（`session.rs`）与成帧（`codec.rs`）平台无关，仍可在所有平台单测。

use super::approval::PermissionService;
use super::error::{AcpRuntimeError, AcpRuntimeResult};
use super::spec::AgentLaunchSpec;

/// 非 Windows 占位宿主：不可构造运行实例。
pub struct TokioAcpHost {
    // 私有单元字段阻止外部构造，统一从 spawn 失败关闭。
    _private: (),
}

impl std::fmt::Debug for TokioAcpHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokioAcpHost(stub)").finish_non_exhaustive()
    }
}

impl TokioAcpHost {
    /// 始终失败关闭：当前平台不支持 ACP 进程托管。
    ///
    /// `_permission` 仅为与 Windows 实现保持同签名，桩实现不消费。
    ///
    /// # 错误
    /// 恒为 [`AcpRuntimeError::NotSupported`]。
    pub async fn spawn(
        _spec: &AgentLaunchSpec,
        _permission: Option<std::sync::Arc<PermissionService>>,
    ) -> AcpRuntimeResult<Self> {
        Err(AcpRuntimeError::NotSupported)
    }
}
