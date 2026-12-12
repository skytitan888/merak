// SPDX-License-Identifier: MIT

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
use crate::core::checkpoint::{CheckpointStore, DirectorySnapshotStore, RunCheckpointStore};
use crate::core::config::ConfigStore;
use crate::core::eventbus::EventBus;
use crate::core::mcp::McpConfigStore;
use crate::core::session::SessionStore;
use crate::core::storage::Db;
use crate::core::timeline::TimelineStore;
use crate::core::vault::{reconcile, KeyringSecretStore, SecretStore, ServerSecretDeclaration};
use crate::ipc::provider_registry::{ActiveProviderBackend, ProviderRegistry};
use crate::ipc::ChatRuntime;
use crate::mcp::{ApprovalRegistry, IpcApprovalPrompter, McpHub, PolicyApprovalGate};

pub mod acp;
pub mod cdp;
pub mod core;
pub mod ipc;
pub mod mcp;
pub mod orchestr;
pub mod providers;

/// 应用名，跨 Rust/前端/日志统一引用，禁止散落字符串字面量。
pub const APP_NAME: &str = "Merak";

/// M0 阶段版本号，与 workspace package version 保持一致（E1S6 接错误码/日志底座时改为集中导出）。
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 计算 Windows LocalLow 回退数据目录：`%USERPROFILE%\AppData\LocalLow\<identifier>`。
///
/// 部分终端安全软件（本机实测为 360 主动防御）会拦截**未签名宿主**在受保护用户目录
/// （LocalAppData/Roaming/Documents/ProgramData/TEMP）写入文件或派生 WebView2 浏览器进程，
/// 但放行 LocalLow 与开发工作区目录。标准路径探测不可写时用它兜底；非 Windows 返回 `None`。
fn local_low_data_dir(identifier: &str) -> Option<std::path::PathBuf> {
    if std::env::consts::OS != "windows" {
        return None;
    }
    std::env::var_os("USERPROFILE").map(|base| {
        std::path::PathBuf::from(base)
            .join("AppData")
            .join("LocalLow")
            .join(identifier)
    })
}

/// 目录可写性探针：在 `dir` 内创建临时文件、写入、同步并删除，全程原子化。
/// 仅当完整写-删链路成功才判定可写，避免被"目录存在但不可写"的假象误导。
fn is_dir_writable(dir: &std::path::Path) -> bool {
    let probe = dir.join(format!(".merak-write-probe-{}", std::process::id()));
    match std::fs::File::create(&probe)
        .and_then(|mut f| std::io::Write::write_all(&mut f, b"ok").and_then(|_| f.sync_all()))
    {
        Ok(()) => std::fs::remove_file(&probe).is_ok(),
        Err(_) => false,
    }
}

/// Tauri 应用入口。bin 与集成测试都通过此函数启动，保持单一路径。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // E3S1：构建 IPC 契约（debug 下同时导出 TS 绑定）。
    let specta_builder = ipc::build_specta_builder();

    // E3S6：进程内事件总线，Arc 共享给命令/未来 provider 与 MCP 模块发布领域事件。
    let event_bus = Arc::new(EventBus::new());

    // M2S9：多 agent 看板注册表。事件溯源状态机，生命周期事件经同一 event_bus 投影为
    // board:status 频道；作为 managed state 供 get_board_snapshot 命令注入。
    let board_registry = Arc::new(crate::orchestr::BoardRegistry::new(Arc::clone(&event_bus)));

    tauri::Builder::default()
        .manage(Arc::clone(&event_bus))
        .manage(board_registry)
        // M1S5：注册 updater 插件以启用构建期 .sig 签名产物（pubkey 读 tauri.conf.json 的
        // plugins.updater）。M1 仅做构建期签名，不写运行时检查更新逻辑，故不授 updater capability。
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(specta_builder.invoke_handler())
        .setup(move |app| {
            // 事件频道挂载（E3S6 事件总线复用同一注册面）。
            specta_builder.mount_events(app);

            let handle = app.handle().clone();
            let identifier = app.config().identifier.clone();

            // 解析可写数据根目录：标准 Roaming 应用目录优先，探测不可写则回退 LocalLow。
            // 背景：本机安全软件拦截未签名宿主写受保护用户目录（Roaming/LocalAppData 等），
            // 标准用户机无此拦截时仍走 Roaming，回退只在探测失败时触发，不改变正常部署路径。
            let standard_data_dir = handle
                .path()
                .app_data_dir()
                .map_err(|err| format!("resolve app_data_dir failed: {err}"))?;
            std::fs::create_dir_all(&standard_data_dir).map_err(|err| {
                format!(
                    "create app_data_dir {} failed: {err}",
                    standard_data_dir.display()
                )
            })?;
            let data_dir = if is_dir_writable(&standard_data_dir) {
                standard_data_dir
            } else {
                let fallback = local_low_data_dir(&identifier)
                    .ok_or("no LocalLow fallback available on this platform")?;
                std::fs::create_dir_all(&fallback).map_err(|err| {
                    format!(
                        "create fallback data dir {} failed: {err}",
                        fallback.display()
                    )
                })?;
                tracing::warn!(
                    fallback_dir = %fallback.display(),
                    "standard data dir not writable, falling back to LocalLow"
                );
                fallback
            };

            // E1S6：日志底座——stderr + data_dir/logs 下按天滚动文件，全局只初始化一次。
            // 初始化失败不阻断启动（模块内部已降级为仅 stderr），这里只记录结果。
            match crate::core::logging::init_file_logging(&data_dir) {
                Ok(log_path) => {
                    tracing::info!(log_dir = %log_path.display(), "file logging initialized")
                }
                Err(err) => eprintln!("merak logging: global subscriber init failed: {err}"),
            }

            // WebView2 数据目录（浏览器多进程目录，与受同一拦截的文件写入共用同一可写根）。
            // 声明式窗口已在 tauri.conf.json 设 "create": false，这里复用 WindowConfig 并覆盖
            // data_directory 为绝对路径（tauri.conf 的 dataDirectory 仅支持相对 localDataDir）。
            let window_config = app
                .config()
                .app
                .windows
                .first()
                .ok_or("main window config missing in tauri.conf.json")?;
            let webview_data_dir = data_dir.join("EBWebView");
            std::fs::create_dir_all(&webview_data_dir).map_err(|err| {
                format!(
                    "create webview data dir {} failed: {err}",
                    webview_data_dir.display()
                )
            })?;
            tauri::WebviewWindowBuilder::from_config(&handle, window_config)?
                .data_directory(webview_data_dir)
                .build()?;

            // E2S7：关窗驻留 tray——拦截主窗口 close-request，改为隐藏而非销毁进程；
            // 并装配系统托盘（右键菜单显窗/退出、左键单击唤起）。两者都依赖窗口已创建。
            if let Some(main_window) =
                handle.get_webview_window(crate::ipc::system::MAIN_WINDOW_LABEL)
            {
                // on_window_event 的接收者与 'static 闭包都要持有窗口句柄，clone 一份（内部 Arc 廉价克隆）。
                let close_target = main_window.clone();
                main_window.on_window_event(move |event| {
                    crate::ipc::system::intercept_close_to_tray(&close_target, event);
                });
            }
            crate::ipc::system::build_tray(&handle)
                .map_err(|err| format!("build system tray failed: {err}"))?;

            // E5S4：生产持久化装配——文件 SQLite + 平台保险库 + 审计仓储 + MCP 门面。
            // 全部以 Arc 持有的 `'static + Send + Sync` 服务挂为 managed state，覆盖进程生命周期。
            let db = Arc::new(
                Db::open(data_dir.join("merak.db"))
                    .map_err(|err| format!("open merak.db failed: {err}"))?,
            );

            // 应用配置 JSON 存储（E3S2 领域层就绪，M0 集成起真正实例化落盘）：
            // 承载 active_provider_id/审批档位/主题/遥测开关，单写入口 ConfigStore::update。
            let config_store = Arc::new(ConfigStore::new(data_dir.join("config.json")));

            // M1S7：全局快捷键托管——读持久化的 config.hotkey（脏数据回落默认），
            // 作为 managed state 供 set_hotkey 命令运行期换绑；FFI 注册失败只记日志不阻断启动。
            let initial_hotkey = config_store
                .load()
                .map(|cfg| cfg.hotkey)
                .unwrap_or_else(|err| {
                    tracing::warn!(error = %err, "load hotkey config failed; using default");
                    crate::ipc::system::DEFAULT_HOTKEY.to_string()
                });
            let hotkey_manager = Arc::new(crate::ipc::hotkey::HotkeyManager::new(
                handle.clone(),
                &initial_hotkey,
            ));
            handle.manage(Arc::clone(&hotkey_manager));

            // E4S5：会话/消息仓储（用户消息在命令层落库、assistant 回复在流收尾落库）。
            let session_store = Arc::new(SessionStore::new(Arc::clone(&db)));
            handle.manage(Arc::clone(&session_store));
            // M1S9：timeline 节点仓储——发射器收口处随工具调用落库，IPC 按会话重放。
            let timeline_store = Arc::new(TimelineStore::new(Arc::clone(&db)));
            handle.manage(Arc::clone(&timeline_store));
            // M1S17：检查点仓储——托管 worktree 根放在应用数据目录下，按会话子目录隔离。
            let checkpoint_store = Arc::new(CheckpointStore::new(
                Arc::clone(&db),
                data_dir.join("worktrees"),
            ));
            handle.manage(Arc::clone(&checkpoint_store));
            // M1S18：通用目录快照仓储——非 git 场景的目录级副本，独立根按会话子目录隔离。
            let directory_snapshot_store = Arc::new(DirectorySnapshotStore::new(
                Arc::clone(&db),
                data_dir.join("dir-snapshots"),
            ));
            handle.manage(Arc::clone(&directory_snapshot_store));
            // M2S11：并行 run 检查点仓储——run_root 与 RunWorktreeAllocator 共享
            // （workdir = run_root/<run_id>），持久化到独立表 run_checkpoints（schema v10）。
            let run_checkpoint_store = Arc::new(RunCheckpointStore::new(
                Arc::clone(&db),
                data_dir.join("run-worktrees"),
            ));
            handle.manage(Arc::clone(&run_checkpoint_store));
            // M0 显式快失败：平台凭据库不可用直接中止启动，避免静默降级让用户误以为密钥已持久化。
            let vault: Arc<dyn SecretStore> = Arc::new(
                KeyringSecretStore::new()
                    .map_err(|err| format!("init platform secret vault failed: {err}"))?,
            );
            let audit = Arc::new(AuditStore::with_bus(
                Arc::clone(&db),
                Arc::clone(&event_bus),
            ));

            // M1S7（ADR-0013 启动期对账）：扫 mcp_servers 声明密钥 vs vault 实际键。
            // 生产 keyring 非 Listable（跨平台无法安全枚举），lister 传 None → 只做缺失检测，
            // 报告 orphan_check_skipped；发现缺失仅警告不阻断启动（resolved_env 调用点会显式 Vault 错）。
            let mcp_config_store = McpConfigStore::new(&db, vault.as_ref());
            let declarations = mcp_config_store
                .list()
                .unwrap_or_default()
                .into_iter()
                .map(|server| ServerSecretDeclaration {
                    server_id: server.id,
                    secret_env_keys: server.secret_env_keys,
                })
                .collect::<Vec<_>>();
            match reconcile(&declarations, vault.as_ref(), None) {
                Ok(report) => {
                    if report.has_issues() {
                        tracing::warn!(
                            missing = report.missing.len(),
                            orphan_check_skipped = report.orphan_check_skipped,
                            "startup vault reconcile found missing secrets"
                        );
                    } else {
                        tracing::info!("startup vault reconcile consistent");
                    }
                }
                Err(err) => tracing::warn!(error = %err, "startup vault reconcile failed"),
            }

            // M1S16：跨进程审批注册表 + IPC 人工通道（失败关闭），接成真实策略门注入 McpHub。
            // M1S15：策略门改走 ConfigStore 热加载（Live），档位切换与「始终允许」授权运行期即时生效，
            // 读盘失败由 gate 内部失败关闭回落 Strict，无需启动期快照。
            let approval_registry = ApprovalRegistry::new();
            let approval_prompter = Arc::new(IpcApprovalPrompter::new(
                approval_registry.clone(),
                Arc::clone(&event_bus),
            ));
            let approval_gate = Arc::new(PolicyApprovalGate::with_config_store(
                Arc::clone(&config_store),
                approval_prompter,
            ));
            let mcp_hub = McpHub::new(
                Arc::clone(&db),
                Arc::clone(&vault),
                Arc::clone(&event_bus),
                Arc::clone(&audit),
            )
            .with_approval_gate(approval_gate)
            .with_timeline_store(timeline_store);

            // E4S2：provider 运行时注册表——读 provider_configs 表 + vault 密钥，
            // 装配 OpenAI/Anthropic/OpenAI 兼容 adapter（单个 provider 装配失败不阻断启动）。
            let provider_registry = ProviderRegistry::new(Arc::clone(&db), Arc::clone(&vault))
                .map_err(|err| format!("init provider registry failed: {err}"))?;

            // M0 集成：对话运行时按 active_provider_id 路由真实 adapter，无激活回落内置 mock。
            // 后端解析器组合配置存储与注册表；store 与 backend 均以 builder 注入，保留 new_mock 测试签名。
            let chat_backend = Arc::new(ActiveProviderBackend::new(
                Arc::clone(&config_store),
                provider_registry.clone(),
            ));
            let chat_runtime = ChatRuntime::new_mock(Arc::clone(&event_bus))
                .with_store(Arc::clone(&session_store))
                .with_backend(chat_backend);
            handle.manage(chat_runtime);

            handle.manage(config_store);
            handle.manage(db);
            handle.manage(vault);
            handle.manage(audit);
            handle.manage(mcp_hub);
            handle.manage(provider_registry);
            // M1S16：审批注册表作为 managed state，供 list/submit 两个 IPC 命令注入。
            handle.manage(approval_registry);

            // E3S6 桥接缝：core 领域事件 → tauri-specta 强类型前端事件。
            // 订阅句柄绑定应用单例生命周期（setup 只跑一次、无热卸载），用下划线变量
            // 显式表达"刻意保留、不退订"，而非 forget（SubscriptionId 是 Copy，forget 无效）。
            // 复用前面装配服务时的同一 AppHandle（此处 move 进闭包，装配阶段已用完）。
            let _bridge_subscription = event_bus.subscribe(move |domain_event| {
                ipc::commands::emit_domain_event(&handle, domain_event);
            });

            // E1S2 验收点：窗口由 tauri.conf.json 声明创建，这里只做启动日志。
            // Tauri 2 的 App 无 platform() 方法，平台信息走 std::env::consts。
            #[cfg(debug_assertions)]
            tracing::info!(
                app = APP_NAME,
                version = APP_VERSION,
                os = std::env::consts::OS,
                arch = std::env::consts::ARCH,
                "dev setup complete"
            );
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Merak tauri application");
}
