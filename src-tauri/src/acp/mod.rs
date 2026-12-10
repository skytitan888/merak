// SPDX-License-Identifier: MIT

//! ACP（Agent Client Protocol）适配层（M2S2）。
//!
//! 模块划分（对齐 `computeruse` 的平台门控范式）：
//! - [`error`]：稳定错误码（`域.动作_原因`）与结果别名，失败关闭不泄密钥。
//! - [`codec`]：平台无关的 JSON-RPC 行成帧/分类纯函数（可离线单测）。
//! - [`session`]：平台无关的协议状态机（握手门禁、在途请求表、通知收集）。
//! - [`spec`]：启动外部 ACP CLI 的纯数据规格。
//! - 平台宿主：Windows 用 tokio 子进程（[`TokioAcpHost`]）；非 Windows 为失败关闭桩，
//!   保证三平台 `cargo check` 一致。
//!
//! 设计边界：只借 `agent-client-protocol` crate 的 serde 协议类型（no-default-features，
//! 不引入其 async-std 传输/连接层），传输与进程托管复用 Merak 自家 tokio 与 mcp 范式。

pub mod approval;
pub mod codec;
pub mod error;
pub mod session;
pub mod spec;
pub mod timeline;

#[cfg(windows)]
mod process_win;
#[cfg(windows)]
pub use process_win::TokioAcpHost;

#[cfg(not(windows))]
mod process_stub;
#[cfg(not(windows))]
pub use process_stub::TokioAcpHost;

pub use error::{AcpRuntimeError, AcpRuntimeResult};
pub use session::{AcpSession, AcpTransport};
pub use spec::AgentLaunchSpec;
pub use timeline::AcpTimelineBridge;
