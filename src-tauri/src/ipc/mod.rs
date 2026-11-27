// SPDX-License-Identifier: MIT

//! IPC 契约层（E3S1）。
//!
//! 所有跨 Rust ↔ TypeScript 边界的类型与命令在此登记，由 tauri-specta 生成
//! `src/lib/ipc/bindings.ts`。前端禁止手写影子类型（拆解文档 §4.2）。
//!
//! 模块按域拆分，与 §4.1 命令表对齐：
//! `types`（共享 DTO）→ 各域 command → [`builder`] 统一收集。

pub mod builder;
pub mod chat;
pub mod commands;
pub mod hotkey;
pub mod hotkey_spec;
pub mod provider_registry;
pub mod system;
pub mod types;

pub use builder::build_specta_builder;
pub use chat::ChatRuntime;
pub use provider_registry::ProviderRegistry;
