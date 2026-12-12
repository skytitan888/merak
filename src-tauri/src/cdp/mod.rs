// SPDX-License-Identifier: MIT

//! CDP（Chrome DevTools Protocol）浏览器自动化适配层（M2S14）。
//!
//! 模块划分（对齐 [`crate::acp`] 的平台门控范式）：
//! - [`error`]：稳定错误码（`cdp.*`）与结果别名，失败关闭不泄敏感信息。
//! - [`protocol`]：平台无关的 CDP 线协议类型、信封分类/构造与发现层 DTO（可离线单测）。
//! - [`transport`]：平台无关的会话状态机（在途命令表、事件队列、断连/重连门禁），经
//!   [`transport::CdpFrameTransport`] 端口抽象实际 WebSocket I/O。
//! - [`discovery`]：HTTP 发现层（`/json/version`、`/json/list`），URL 构造为可单测纯函数。
//! - [`process`]：浏览器启动规格纯数据与命令行参数纯函数（强制独立 `--user-data-dir`）。
//! - 平台宿主：Windows 用 tokio 子进程 + tokio-tungstenite（[`CdpBrowserHost`]）；非 Windows
//!   为失败关闭桩，保证三平台 `cargo check` 一致。
//!
//! 设计边界（ADR-0065）：只用系统浏览器、不捆绑二进制；回环 WebSocket 无 TLS；薄 WS 栈
//! （`tokio-tungstenite` 仅 `handshake`，预连接 TcpStream 上 `client_async`），拒绝高层 chromiumoxide；
//! 元素定位/动作语义留给 M2S15，本层只做进程托管与帧 I/O。

pub mod action;
pub mod approval;
pub mod discovery;
pub mod error;
pub mod locator;
pub mod process;
pub mod protocol;
pub mod takeover;
pub mod transport;

#[cfg(windows)]
mod process_win;
#[cfg(windows)]
pub use process_win::{managed_profile_dir, CdpBrowserHost};

#[cfg(not(windows))]
mod process_stub;
#[cfg(not(windows))]
pub use process_stub::CdpBrowserHost;

pub use action::{
    run_browser_plan, BrowserAction, BrowserActionChannel, BrowserActionExecutor,
    BrowserActionObserver, BrowserActionOutcome, NoopBrowserObserver,
};
pub use approval::{
    classify_browser_action, evaluate_permission, BrowserApprovalPrompter, BrowserControlGate,
    BrowserPermissionGate, BrowserPermissionRequest, DenyAllBrowserPrompter,
    IpcBrowserApprovalPrompter,
};
pub use error::{CdpError, CdpResult};
pub use locator::{
    locate_in_ax_tree, located_from_dom_backend, parse_ax_tree, AxNode, AxValue, BrowserSelector,
    LocatedElement,
};
pub use process::BrowserLaunchSpec;
pub use protocol::{BrowserVersion, TargetInfo};
pub use takeover::{
    AllowAllGate, BrowserActionGate, BrowserTakeover, TakeoverError, TakeoverState,
};
pub use transport::{CdpSession, ConnectionState};
