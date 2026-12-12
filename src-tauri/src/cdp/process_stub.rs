// SPDX-License-Identifier: MIT

//! 非 Windows 平台的 CDP 浏览器宿主桩（M2S14，失败关闭）。
//!
//! Merak M2 的浏览器自动化首发 Windows（对齐产品决策：computer-use 与桌面集成 Windows 优先，
//! 系统浏览器托管依赖 Windows 上的 Edge/Chrome 进程与会话隔离）。为保证三平台 `cargo check`
//! 一致，非 Windows 提供同签名桩，任何 launch/attach 尝试都返回 [`CdpError::NotSupported`]，
//! 不静默成功。平台无关的协议状态机（`transport.rs`）、成帧（`protocol.rs`）、发现 URL 纯函数
//! （`discovery.rs`）与启动规格（`process.rs`）仍可在所有平台离线单测。
//!
//! 实例方法在本桩上**不可达**：唯一构造入口（`launch`/`attach`）恒返回错误，外部拿不到实例。
//! 它们仍须与 Windows 实现逐一对齐签名，使平台无关的上层调用代码在 mac/Linux 通过类型检查。

use std::time::Duration;

use super::action::BrowserActionChannel;
use super::error::{CdpError, CdpResult};
use super::process::BrowserLaunchSpec;
use super::protocol::TargetInfo;

/// 非 Windows 占位宿主：不可构造运行实例。
pub struct CdpBrowserHost {
    // 私有单元字段阻止外部构造，统一从 launch/attach 失败关闭。
    _private: (),
}

impl std::fmt::Debug for CdpBrowserHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CdpBrowserHost(stub)")
            .finish_non_exhaustive()
    }
}

impl CdpBrowserHost {
    /// 始终失败关闭：当前平台不支持浏览器进程托管。
    ///
    /// # 错误
    /// 恒为 [`CdpError::NotSupported`]。
    pub async fn launch(_spec: &BrowserLaunchSpec) -> CdpResult<Self> {
        Err(CdpError::NotSupported)
    }

    /// 始终失败关闭：附加也不支持。
    ///
    /// # 错误
    /// 恒为 [`CdpError::NotSupported`]。
    pub async fn attach(_port: u16) -> CdpResult<Self> {
        Err(CdpError::NotSupported)
    }

    /// 不可达（无实例可构造）；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn is_disconnected(&self) -> bool {
        unreachable!("stub host is never constructed: launch/attach always return NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn send_command(
        &self,
        _method: &str,
        _params: Option<serde_json::Value>,
    ) -> CdpResult<serde_json::Value> {
        unreachable!("stub host is never constructed: launch/attach always return NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn send_command_with_timeout(
        &self,
        _method: &str,
        _params: Option<serde_json::Value>,
        _timeout: Duration,
    ) -> CdpResult<serde_json::Value> {
        unreachable!("stub host is never constructed: launch/attach always return NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn drain_events(&self) -> Vec<(String, serde_json::Value)> {
        unreachable!("stub host is never constructed: launch/attach always return NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn list_page_targets(&self) -> CdpResult<Vec<TargetInfo>> {
        unreachable!("stub host is never constructed: launch/attach always return NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现。
    #[allow(clippy::unused_async)]
    pub async fn reconnect(&mut self) -> CdpResult<()> {
        unreachable!("stub host is never constructed: launch/attach always return NotSupported")
    }

    /// 不可达；签名对齐 Windows 实现（消费 self 与 Windows 版一致）。
    #[allow(clippy::unused_async)]
    pub async fn shutdown(self) -> CdpResult<()> {
        unreachable!("stub host is never constructed: launch/attach always return NotSupported")
    }
}

/// 签名对齐 Windows 宿主的动作通道适配；桩实例不可构造，方法不可达（M2S15）。
#[async_trait::async_trait]
impl BrowserActionChannel for CdpBrowserHost {
    async fn command(
        &self,
        _method: &str,
        _params: Option<serde_json::Value>,
    ) -> CdpResult<serde_json::Value> {
        unreachable!("stub host is never constructed: launch/attach always return NotSupported")
    }
}
