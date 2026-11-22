# ADR-0023：系统托盘驻留与 Win32 全局快捷键

- 状态：Accepted
- 日期：2026-11-22
- 关联：`research/merak-m0-breakdown.md` §3 E2S7（breakdown:76、:134）、ADR-0016（日志/依赖零联网纪律）、ADR-0017（应用外壳）

## 背景

E2S7 要求四项桌面系统集成能力：①关闭主窗口不退出进程、驻留系统托盘；②tray 图标 + 右键菜单（显示主窗口 / 退出）；③全局快捷键默认 `Ctrl+Shift+M` 唤起窗口，「可配置位」先建；④system 域 IPC 命令 `register_hotkey` / `show_main_window`。

依赖侧的硬约束是**离线零联网**（与 E1S6 自研日志 Subscriber、E4S2 rustls 装配同一纪律）：tauri 2.12.6 已无内置 global-shortcut feature，全局快捷键被拆成独立插件 `tauri-plugin-global-shortcut`，该插件不在本地 cargo 缓存与 Cargo.lock 中，联网拉取有 SChannel TLS / 360 拦截风险。而 `tray-icon 0.25.1`、`muda 0.20.0`（tauri 的 tray feature）与 `windows 0.62.2`（keyring 传递依赖）均已在缓存内。

## 决策

1. **tray 用 tauri 内置 `tray-icon` feature，零新增外部插件。** `TrayIconBuilder` 复用 `app.default_window_icon()`（打包图标），不新增二进制资源；右键菜单为「显示主窗口 / 分隔线 / 退出 Merak」，经固定 `MenuId` 常量分发；关闭左键默认弹菜单（`show_menu_on_left_click(false)`），把左键单击让给唤起窗口，右键保留菜单。

2. **关窗驻留靠拦截 `WindowEvent::CloseRequested`。** 在主窗口 `on_window_event` 中调 `api.prevent_close()` 后 `window.hide()`，进程与后台服务（MCP/对话运行时）保持存活；退出只走 tray 菜单的 `app.exit(0)`。窗口句柄在闭包内 clone（内部 Arc 廉价克隆），消解 receiver 与 `'static` 闭包的借用冲突。

3. **全局快捷键走 Win32 `RegisterHotKey` + 独立线程消息循环，不引官方插件。** 注册时 `hwnd=None` 把热键绑到调用线程，专起一条命名线程（`merak-global-hotkey`）用 `GetMessageW` 阻塞等 `WM_HOTKEY`，收到后经 `AppHandle` 回主线程调显窗逻辑。修饰键 `MOD_CONTROL|MOD_SHIFT` + `VK_M(0x4D)`，与 `DEFAULT_HOTKEY="Ctrl+Shift+M"` 线值对应。进程退出线程随之终止、OS 自动回收热键，M0 不做运行期反注册（单一固定快捷键、无切换需求）。

4. **`windows` crate 仅声明 Windows target 依赖并开最小 feature 集。** 复用依赖树已有的 0.62.2 版本避免双版本；feature 精确到 `Win32_Foundation` + `Win32_UI_Input_KeyboardAndMouse`（RegisterHotKey/UnregisterHotKey、MOD_*、VK_M）+ `Win32_UI_WindowsAndMessaging`（消息循环、MSG、WM_HOTKEY）。FFI 的 `unsafe` 集中在 hotkey 模块，以模块级 `#![cfg_attr(windows, allow(unsafe_code))]` 对 workspace `deny(unsafe_code)` 最小开口，每条 unsafe 调用就近注释安全前提；非 Windows 提供 no-op 桩保持跨平台 `cargo check`。

5. **IPC 面与运行时接线分离。** 不跨 specta 边界的 Tauri 运行时逻辑（tray、窗口事件、原生线程）放 `ipc/system.rs` 与 `ipc/hotkey.rs`，不带 specta；需要暴露前端的命令仍在 `ipc/commands.rs` 双标注定义（过程宏内部宏仅定义模块可见），转调 system 纯函数。`show_main_window` 返回 `()`、`register_hotkey` 返回当前生效快捷键字符串作为「可配置位」只读占位，自定义持久化待设置中心接入后再迁 AppConfig（避免现在动 SQLite 迁移）。

6. **显窗与注册失败都降级不阻断启动。** 窗口缺失（生命周期竞态）只 `tracing::warn`；热键被占用导致 `RegisterHotKey` 失败只记日志、线程退出，tray 与关窗驻留仍完整可用。

## 后果

- 正：四项验收全部离线落地，无新外部插件、无联网拉取；tray/热键/关窗三条链路彼此解耦，单点失败不拖垮启动；Win32 线值有单测固化（VK_M=0x4D、菜单 id、默认快捷键、窗口 label）。
- 边界：快捷键仅 Windows 实现与验收（macOS/Linux 为 no-op 桩，三平台化时再补）；无运行期反注册与自定义热键持久化（M0 单固定键）；tray 菜单与热键的实际交互依赖桌面环境，属手工走查项，lib 单测只覆盖纯常量契约。
- 不做：不引入 `tauri-plugin-global-shortcut`（离线约束）；不新增图标资源；不为快捷键改 AppConfig/schema 迁移（可配置位以常量 + 只读命令占位）。
