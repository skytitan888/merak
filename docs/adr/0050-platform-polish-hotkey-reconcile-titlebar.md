# ADR-0050：平台打磨——可反注册热键、启动对账与自定义标题栏（M1S7）

- 状态：Accepted
- 日期：2026-11-26
- 关联：ADR-0013（MCP 配置与密钥注入的崩溃窗口边界）、ADR-0023（系统托盘与全局快捷键）、ADR-0017（应用外壳）、ADR-0032（AppConfig JSON schema 迁移）、M1S7
- 范围：把 E2S7 的只读默认热键占位升级为「可运行期反注册 + 自定义持久化」，兑现 ADR-0013 预留的启动期 Db/vault 对账，并以自定义标题栏替换原生窗口装饰。

## 背景

E2S7（ADR-0023）交付的全局快捷键是进程级只读注册：`RegisterHotKey` 绑在独立线程的消息循环上，线程随进程退出由 OS 回收，明确不做运行期反注册，自定义持久化留待设置中心。ADR-0013 则记录了「先库后 vault + 失败补偿删除」在极端崩溃窗口（库已提交、vault 未写完且补偿也失败）下的理论残留，并把更强保证显式推迟到 M1 的启动期对账任务。窗口装饰当时用原生 `decorations:true`。

M1S7 一次性收口这三项平台债，约束是离线零新依赖、不破坏既有三平台构建，并把无法在当前沙箱验证的部分诚实移交给非沙箱 CI。

## 决策

### 1. 平台无关热键规格 + 可反注册句柄，配置走 AppConfig JSON schema 3→4

新增 `ipc/hotkey_spec.rs` 纯逻辑层：`HotkeySpec{modifiers,key}` 负责解析/规范化/唯一线格式（`Ctrl+Shift+M`），支持 Control/Alt/Shift/Win 修饰与字母/数字/F1-F12/命名键，别名（ctrl/super/meta、return/esc/pgup 等）收敛到规范 token，非法输入显式报错。Windows 层 `HotkeyHandle` 持有线程句柄与线程 id，`unregister` 经 `PostThreadMessageW(...,WM_QUIT,...)` 通知消息循环退出再 join，取代 E2S7 的「只注册不回收」。进程级 `HotkeyManager` 用 `Mutex<Option<HotkeyHandle>>` 托管，`apply(wire)` 先解析校验（非法保留旧句柄）、反注册旧句柄、注册新句柄。

自定义热键持久化进 `AppConfig.hotkey`（`#[serde(default)]` 缺省 `Ctrl+Shift+M`），**JSON schema 从 3 迁到 4**（`migrate` 的 3→4 分支补默认热键，迁移前写 `config.v3.bak.json`）。这是 AppConfig 自己的版本号，与 SQLite `PRAGMA user_version`（当前 8）是两套独立体系——卡面文字写的「user_version 3→4」是过期信息，落地以 `CURRENT_SCHEMA_VERSION` 为准。窄 IPC 入参 `HotkeyInput{hotkey}` 禁止整体替换配置。

### 2. 启动期 vault 对账用显式可选 lister，拒绝 unsafe downcast

新增 `core/vault/reconcile.rs` 纯逻辑：输入 `ServerSecretDeclaration`（从 `mcp_servers.secret_env_keys_json` 派生）与 `SecretStore`，输出 `ReconcileReport{missing, orphan, orphan_check_skipped}`。缺失检测对任意 store 用 `exists`；孤儿检测需要枚举键，定义 `ListableSecretStore: SecretStore { list_keys() }`，通过 `reconcile(decls, store, lister: Option<&dyn ListableSecretStore>)` 显式注入——生产 `KeyringSecretStore` 跨平台无法安全枚举，传 `None`，此时只做缺失检测并置 `orphan_check_skipped=true`；测试用 `InMemorySecretStore` 实现该 trait 做完整双向校验。`purge_orphans` 幂等删除，缺失项不自动补值（留用户重录，避免凭空造密钥）。

早期草稿试图用 `TypeId` + 裸指针把 `dyn SecretStore` 向下转型成 lister，违反项目「unsafe 最小开口」原则且 `TypeId` 对 trait object 站不住，重构为显式 `Option` 参数后零 unsafe。启动时（`lib.rs`）vault 与 MCP 配置就绪后跑一次对账，发现缺失仅 `tracing::warn` 不阻断启动——真正调用 `resolved_env` 时仍会以显式 Vault 错暴露，不带病运行。

### 3. 自定义标题栏：decorations:false + 可注入窗口控制适配器，视觉验证移 CI

`tauri.conf.json` 窗口改 `decorations:false`，新增 `TitleBar` 组件（拖拽区标 `data-tauri-drag-region`，最小化/最大化还原/关闭三按钮）。窗口操作不直接散落在组件里，而是收口到 `WindowControls` 接口：生产 `tauriWindowControls()` 动态 import `@tauri-apps/api/window` 调核心 window 插件，测试注入 `createNoopWindowControls()` 假实现——使纯组件在 jsdom/RTL 完整可测，绕开 mockTauri 未建模 window 插件、jsdom 无 Tauri internals 的限制。capabilities 显式授予 `core:window:allow-minimize/toggle-maximize/close/start-dragging` 四个最小权限。

关闭按钮调 `window.close()`，仍触发既有 `intercept_close_to_tray` 的 `CloseRequested` → 隐藏到托盘，真正退出继续由托盘菜单承担，语义与 E2S7 一致不冲突。动作进行中三按钮全禁用，避免并发窗口操作。

### 4. 变更留审计，失败不回滚主操作

`set_hotkey` IPC 在热键句柄切换并落盘后，写一条 `config_update` 审计（target=`hotkey`，决策 Allow，result 记录规范化线格式）；审计写入失败只 `tracing::warn`，不回滚已生效的热键与配置（与隐私开关 `update_privacy_toggles` 同一旁路策略）。

## 后果与边界

- 零新 Cargo/npm 依赖：热键复用 windows crate 已启用特性，标题栏复用在树的 `@tauri-apps/api`，对账纯 Rust。
- 热键 FFI 注册失败（如热键被占用）仅日志，`HotkeyManager` 句柄为 `None` 但 `current_wire()` 仍返回配置值，应用不阻断；反注册依赖线程消息循环，进程崩溃时由 OS 回收的兜底不变。
- 生产 keyring 不枚举，孤儿键检测在真实部署长期 `orphan_check_skipped`；要完整双向对账需后续引入可枚举的后端，不在本 Story。
- 自定义标题栏的原生三平台视觉、拖拽手感、窗口边缘 resize 在当前 DSH Job 沙箱内无法做 WebView E2E（M1S2 Playwright 受联网装包阻塞），相关走查与 `data-tauri-drag-region` 真机行为显式移交非沙箱 CI；RTL 仅覆盖组件逻辑（按钮分发、busy 禁用、属性存在）。
- 启动对账当前只在进程启动跑一次并写日志，未暴露 IPC 查询/手动触发入口，需要时后续补 `ReconcileReport` DTO。
- 测试：Rust 侧新增 hotkey_spec 7、reconcile 6、hotkey 句柄 4、config v3→4 迁移等；前端 TitleBar 4 例。全量 `cargo test --lib` 与 `pnpm test` 绿，`bindings_export_is_representable` 防 specta 漂移。
