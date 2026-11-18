//! Merak core library（M0 骨架）。
//!
//! E1S2：Tauri Builder 入口。core/ 下各模块（config/storage/vault/audit/policy）、
//! providers、mcp 在后续 Story 挂载；E3S1 起 IPC 命令与事件统一经 `ipc` 模块的
//! tauri-specta builder 登记，强类型绑定导出到前端 src/lib/ipc/bindings.ts。
//! E3S6 起进程内事件总线（core::eventbus）作为 managed state 共享，经单一桥接缝
//! 转发为前端强类型事件。

use std::sync::Arc;

use tauri::Manager;

use crate::core::audit::AuditStore;
use crate::core::eventbus::EventBus;
use crate::core::storage::Db;
use crate::core::vault::{KeyringSecretStore, SecretStore};
use crate::ipc::ChatRuntime;
use crate::mcp::McpHub;

pub mod core;
pub mod ipc;
pub mod mcp;
pub mod providers;

/// 应用名，跨 Rust/前端/日志统一引用，禁止散落字符串字面量。
pub const APP_NAME: &str = "Merak";

/// M0 阶段版本号，与 workspace package version 保持一致（E1S6 接错误码/日志底座时改为集中导出）。
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Tauri 应用入口。bin 与集成测试都通过此函数启动，保持单一路径。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // E3S1：构建 IPC 契约（debug 下同时导出 TS 绑定）。
    let specta_builder = ipc::build_specta_builder();

    // E3S6：进程内事件总线，Arc 共享给命令/未来 provider 与 MCP 模块发布领域事件。
    let event_bus = Arc::new(EventBus::new());

    // E4S4：对话运行时（M0 为离线 MockProvider），复用同一总线把流式分片推给前端。
    let chat_runtime = ChatRuntime::new_mock(Arc::clone(&event_bus));

    tauri::Builder::default()
        .manage(Arc::clone(&event_bus))
        .manage(chat_runtime)
        .invoke_handler(specta_builder.invoke_handler())
        .setup(move |app| {
            // 事件频道挂载（E3S6 事件总线复用同一注册面）。
            specta_builder.mount_events(app);

            // E5S4：生产持久化装配——文件 SQLite + 平台保险库 + 审计仓储 + MCP 门面。
            // 全部以 Arc 持有的 `'static + Send + Sync` 服务挂为 managed state，覆盖进程生命周期。
            // Tauri 2：path()/manage() 在 Manager trait 上，经 AppHandle 调用（App 自身不直接提供）。
            let handle = app.handle().clone();
            let data_dir = handle
                .path()
                .app_data_dir()
                .map_err(|err| format!("resolve app_data_dir failed: {err}"))?;
            std::fs::create_dir_all(&data_dir).map_err(|err| {
                format!("create app_data_dir {} failed: {err}", data_dir.display())
            })?;
            let db = Arc::new(
                Db::open(data_dir.join("merak.db"))
                    .map_err(|err| format!("open merak.db failed: {err}"))?,
            );
            // M0 显式快失败：平台凭据库不可用直接中止启动，避免静默降级让用户误以为密钥已持久化。
            let vault: Arc<dyn SecretStore> = Arc::new(
                KeyringSecretStore::new()
                    .map_err(|err| format!("init platform secret vault failed: {err}"))?,
            );
            let audit = Arc::new(AuditStore::with_bus(
                Arc::clone(&db),
                Arc::clone(&event_bus),
            ));
            let mcp_hub = McpHub::new(
                Arc::clone(&db),
                Arc::clone(&vault),
                Arc::clone(&event_bus),
                Arc::clone(&audit),
            );
            handle.manage(db);
            handle.manage(vault);
            handle.manage(audit);
            handle.manage(mcp_hub);

            // E3S6 桥接缝：core 领域事件 → tauri-specta 强类型前端事件。
            // 订阅句柄绑定应用单例生命周期（setup 只跑一次、无热卸载），用下划线变量
            // 显式表达"刻意保留、不退订"，而非 forget（SubscriptionId 是 Copy，forget 无效）。
            // 复用前面装配服务时的同一 AppHandle（此处 move 进闭包，装配阶段已用完）。
            let _bridge_subscription = event_bus.subscribe(move |domain_event| {
                ipc::commands::emit_domain_event(&handle, domain_event);
            });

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
