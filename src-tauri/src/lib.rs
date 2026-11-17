//! Merak core library（M0 骨架）。
//!
//! E1S2：Tauri Builder 入口。core/ 下各模块（config/storage/vault/audit/policy/eventbus）、
//! providers、mcp 在后续 Story 挂载；E3S1 起 IPC 命令与事件统一经 `ipc` 模块的
//! tauri-specta builder 登记，强类型绑定导出到前端 src/lib/ipc/bindings.ts。

pub mod core;
pub mod ipc;

/// 应用名，跨 Rust/前端/日志统一引用，禁止散落字符串字面量。
pub const APP_NAME: &str = "Merak";

/// M0 阶段版本号，与 workspace package version 保持一致（E1S6 接错误码/日志底座时改为集中导出）。
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Tauri 应用入口。bin 与集成测试都通过此函数启动，保持单一路径。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // E3S1：构建 IPC 契约（debug 下同时导出 TS 绑定）。
    let specta_builder = ipc::build_specta_builder();

    tauri::Builder::default()
        .invoke_handler(specta_builder.invoke_handler())
        .setup(move |app| {
            // 事件频道挂载（E3S6 事件总线复用同一注册面）。
            specta_builder.mount_events(app);

            // E1S2 验收点：窗口由 tauri.conf.json 声明创建，这里只做启动日志占位。
            // Tauri 2 的 App 无 platform() 方法，平台信息走 std::env::consts。
            #[cfg(debug_assertions)]
            println!(
                "{} {} dev setup on {}/{}",
                APP_NAME,
                APP_VERSION,
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Merak tauri application");
}
