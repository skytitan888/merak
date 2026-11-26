// SPDX-License-Identifier: MIT

//! 会话管理领域模块（E4S5）：会话与消息的 SQLite 仓储、领域类型与错误。
//!
//! - [`SessionStore`] 承载新建/列表/重命名/删除/追加消息/读历史，重启后由 SQLite 完整恢复。
//! - core 层不依赖 tauri/specta；与 IPC DTO 的互转在 `crate::ipc` 完成。

mod error;
mod store;

pub use error::{SessionError, SessionResult};
pub use store::{
    MessagePage, MessageRecord, Role, SessionArchiveScope, SessionRecord, SessionStore,
    SessionSummary, DEFAULT_SESSION_TITLE,
};
