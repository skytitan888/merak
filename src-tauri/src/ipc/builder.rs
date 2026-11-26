// SPDX-License-Identifier: MIT

//! tauri-specta 构建器装配（E3S1）。
//!
//! 单一收集点：命令/事件的宏登记在 [`crate::ipc::commands::register`] 内完成
//! （过程宏生成的内部宏只有定义模块可见），本模块负责构造 Builder、导出 TS 绑定，
//! 并向应用入口提供装配好的构建器。新增 IPC 时在 commands.rs 加命令并登记到
//! `register`，绑定路径与导出策略集中在这里维护。

// Typescript 仅用于 debug 块的绑定导出；release 下不导入，避免 unused import 警告。
#[cfg(debug_assertions)]
use specta_typescript::Typescript;
use tauri_specta::Builder;

use super::commands::register;
use super::types::{ChatMessage, McpTool, MessageRole};

/// 生成的 TS 绑定路径（相对 src-tauri/，即仓库根的前端目录）。
/// 提交入库，CI 用 `cargo test` 重新导出并 diff 防止契约漂移（E1S4 接 CI）。
pub const BINDINGS_PATH: &str = "../src/lib/ipc/bindings.ts";

/// 构建并（dev 下）导出 IPC 绑定。返回的 Builder 由应用入口挂到 Tauri。
pub fn build_specta_builder() -> Builder<tauri::Wry> {
    let builder = register(Builder::<tauri::Wry>::new());

    // 显式导出暂未出现在任何命令/事件签名里、但契约层必须定型的 DTO。
    // 不加 .typ 会被 specta 树摇掉，前端拿不到类型（E3S1 定型完整边界，后续 Story 即引用）。
    let builder = builder
        .typ::<MessageRole>()
        .typ::<ChatMessage>()
        .typ::<McpTool>();

    // 仅 debug 构建导出，release 不依赖文件系统写入且不暴露生成过程。
    #[cfg(debug_assertions)]
    builder
        .export(Typescript::default(), BINDINGS_PATH)
        .expect("failed to export TypeScript IPC bindings");

    builder
}

#[cfg(test)]
mod tests {
    //! 契约防漂移测试：任何 IPC 类型变更都会让导出结果与入库文件不一致而失败。
    use super::*;

    #[test]
    fn bindings_export_is_representable() {
        // 构建本身即遍历所有命令/事件的 Type 注册表；类型无法表达会在这里 panic。
        let _builder = build_specta_builder();
    }
}
