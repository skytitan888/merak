// SPDX-License-Identifier: MIT

//! 非 Windows 平台的 ACP 进程宿主桩（M2S2，失败关闭）。
//!
//! Merak M2 的 ACP 进程托管首发 Windows（对齐产品决策：computer-use 与桌面集成
//! Windows 优先）。为保证三平台 `cargo check` 一致，非 Windows 提供同签名桩，
//! 任何 spawn 尝试都返回 [`AcpRuntimeError::NotSupported`]，不静默成功。
//! 协议状态机（`session.rs`）与成帧（`codec.rs`）平台无关，仍可在所有平台单测。
//!
//! 实例方法（`initialize`/`prompt`/`shutdown` 等）在本桩上**不可达**：唯一构造入口
//! [`TokioAcpHost::spawn`] 恒返回错误，外部拿不到实例。它们仍须与 Windows 实现逐一对齐
//! 签名，使平台无关的上层调用代码在 mac/Linux 上通过类型检查（CI 三 OS 矩阵要求）。

use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::v1::schema::{ContentBlock, LoadSessionRequest, SessionNotification};

use super::approval::PermissionService;
use super::error::{AcpRuntimeError, AcpRuntimeResult};
use super::spec::AgentLaunchSpec;
use crate::core::timeline::TimelineEmitter;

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
    /// `_permission` / `_timeline` 仅为与 Windows 实现保持同签名，桩实现不消费。
    ///
    /// # 错误
    /// 恒为 [`AcpRuntimeError::NotSupported`]。
    pub async fn spawn(
        _spec: &AgentLaunchSpec,
        _permission: Option<Arc<PermissionService>>,
        _timeline: Option<Arc<TimelineEmitter>>,
    ) -> AcpRuntimeResult<Self> {
        Err(AcpRuntimeError::NotSupported)
    }

    /// 不可达（无实例可构造）；签名对齐 Windows 实现以通过三平台类型检查。
    #[allow(clippy::unused_async)]
    pub async fn is_disconnected(&self) -> bool {
        unreachable!("stub host is never constructed: spawn always returns NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn wait_until_ready(&self, _timeout: Duration) -> AcpRuntimeResult<()> {
        unreachable!("stub host is never constructed: spawn always returns NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn wait_for_session(&self, _timeout: Duration) -> AcpRuntimeResult<()> {
        unreachable!("stub host is never constructed: spawn always returns NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn initialize(&self) -> AcpRuntimeResult<i64> {
        unreachable!("stub host is never constructed: spawn always returns NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn new_session(&self, _mcp_path: std::path::PathBuf) -> AcpRuntimeResult<i64> {
        unreachable!("stub host is never constructed: spawn always returns NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn load_session(&self, _request: LoadSessionRequest) -> AcpRuntimeResult<i64> {
        unreachable!("stub host is never constructed: spawn always returns NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn prompt(&self, _blocks: Vec<ContentBlock>) -> AcpRuntimeResult<i64> {
        unreachable!("stub host is never constructed: spawn always returns NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn drain_updates(&self) -> Vec<SessionNotification> {
        unreachable!("stub host is never constructed: spawn always returns NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现（消费 self 与 Windows 版一致）。
    #[allow(clippy::unused_async)]
    pub async fn shutdown(self) -> AcpRuntimeResult<()> {
        unreachable!("stub host is never constructed: spawn always returns NotSupported")
    }
}
