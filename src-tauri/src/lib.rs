//! Merak core library（M0 骨架）。
//!
//! E1S2：Tauri Builder 入口。core/ 下各模块（config/storage/vault/audit/policy/eventbus）、
//! providers、mcp、ipc 在后续 Story 挂载到 Builder 的 invoke_handler 与插件链。

/// 应用名，跨 Rust/前端/日志统一引用，禁止散落字符串字面量。
pub const APP_NAME: &str = "Merak";

/// M0 阶段版本号，与 workspace package version 保持一致（E1S6 接错误码/日志底座时改为集中导出）。
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Tauri 应用入口。bin 与集成测试都通过此函数启动，保持单一路径。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|_app| {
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
