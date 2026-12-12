// SPDX-License-Identifier: MIT

//! Merak 领域核心层：与 Tauri / IPC 传输解耦的纯 Rust 业务能力。
//!
//! 分层约定：
//! - `config`：应用配置的 JSON 持久化（schema 版本 + 迁移 + 默认安全值 + 单写入口，E3S2）。
//! - `storage`：SQLite 持久化层（rusqlite + rusqlite_migration，schema v1 占位表，E3S3）。
//! - `eventbus`：tauri 无关的进程内事件总线（订阅/退订/同步扇出，E3S6）。
//! - `vault`：密钥保险库（SecretStore trait + keyring 原生后端 + 内存后端，E3S4）。
//! - `mcp`：MCP server 配置仓储与密钥注入（SQLite + vault 组合，E5S2）。
//! - `acp`：外部 ACP agent 注册表、密钥注入与活动选择（SQLite + vault 组合，M2S3）。
//! - `audit`：审计记录落库与事件总线投影（E5S3 最小切片，E3S5 扩展策略面）。
//! - `policy`：权限策略引擎骨架——四动作硬规则与三态决策纯函数求值（E3S7）。
//!
//! core 不依赖 tauri，便于在普通 `cargo test` 里无窗口单测；传输层（`crate::ipc`）
//! 负责把 core 的领域类型与 IPC DTO 互转。

pub mod acp;
pub mod audit;
pub mod checkpoint;
pub mod computeruse;
pub mod config;
pub mod eventbus;
pub mod logging;
pub mod mcp;
pub mod paths;
pub mod policy;
pub mod provider;
pub mod rag;
pub mod session;
pub mod storage;
pub mod timeline;
pub mod vault;
