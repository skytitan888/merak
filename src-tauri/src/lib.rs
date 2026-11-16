//! Merak core library（M0 骨架）。
//!
//! E1S1：仅承载应用常量与模块占位，零外部依赖，联网后可直接 `cargo test`/`cargo run` 验证。
//! E1S2：在此引入 `tauri::Builder` 与 `generate_context!`，并把 core/ 下各模块挂上 IPC。
//! 模块目录（core/config、core/storage、core/vault、core/audit、core/policy、
//! core/eventbus、providers、mcp、ipc）已按拆解文档第 6 节建空，后续 Story 逐个填充。

/// 应用名，跨 Rust/前端/日志统一引用，禁止散落字符串字面量。
pub const APP_NAME: &str = "Merak";

/// M0 阶段版本号，与 workspace package version 保持一致（E1S6 接错误码/日志底座时改为集中导出）。
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
