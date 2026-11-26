// SPDX-License-Identifier: MIT

//! 系统集成域（E2S7）：托盘驻留、关窗隐藏、全局快捷键占位。
//!
//! 本模块只承载**不跨 IPC 类型边界**的 Tauri 运行时接线（tray、窗口事件、原生快捷键），
//! 因此不依赖 specta。需要暴露给前端的命令仍在 [`crate::ipc::commands`] 用双标注定义并转调
//! 这里的纯函数，原因同该模块注释：过程宏生成的内部宏只有定义模块可见。
//!
//! M0 范围（拆解 §3 E2S7、breakdown:134）：
//! 1. 关闭主窗口不退出进程，拦截 close-request 后隐藏（关窗驻留 tray）；
//! 2. tray 图标 + 右键菜单（显示主窗口 / 退出），左键单击也唤起窗口；
//! 3. 全局快捷键默认 `Ctrl+Shift+M` 唤起窗口，「可配置位」先以常量占位，真实注册随平台实现落地。

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Runtime, WebviewWindow,
};

/// 主窗口 label，与 tauri.conf.json `app.windows[0].label` 单一对应。
pub const MAIN_WINDOW_LABEL: &str = "main";

/// tray 右键菜单「显示主窗口」项 id。
const MENU_SHOW: &str = "merak.tray.show";
/// tray 右键菜单「退出」项 id。
const MENU_QUIT: &str = "merak.tray.quit";

/// M0 默认全局快捷键（Windows 下注册时由原生层补 Win/Ctrl 修饰，见 ADR-0023）。
/// 「可配置位先建」：以常量定型线值，用户自定义持久化留待设置中心接入后再迁移到 AppConfig。
pub const DEFAULT_HOTKEY: &str = "Ctrl+Shift+M";

/// 唤起并聚焦主窗口：隐藏态先 show 再 set_focus，最小化态由 set_focus 还原。
///
/// 窗口缺失（生命周期竞态）时只记录日志不 panic——tray 回调可能在窗口重建间隙触发。
pub fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) else {
        tracing::warn!(
            label = MAIN_WINDOW_LABEL,
            "tray show requested but window missing"
        );
        return;
    };
    if let Err(err) = reveal_window(&window) {
        tracing::warn!(error = %err, "failed to reveal main window from tray");
    }
}

/// 窗口显隐的最小可测动作序列，独立成函数便于在无 Tauri runtime 的单测里约束顺序语义。
fn reveal_window<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    window.show()?;
    window.unminimize()?;
    window.set_focus()?;
    Ok(())
}

/// 关闭请求拦截：阻止销毁窗口并隐藏，实现「关窗驻留 tray」。
///
/// 在主窗口的 `on_window_event` 中调用；返回 `true` 表示事件已被接管（已隐藏）。
pub fn intercept_close_to_tray<R: Runtime>(
    window: &WebviewWindow<R>,
    event: &tauri::WindowEvent,
) -> bool {
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        api.prevent_close();
        if let Err(err) = window.hide() {
            tracing::warn!(error = %err, "prevent_close succeeded but hide failed");
        }
        true
    } else {
        false
    }
}

/// 装配系统托盘：默认应用图标 + 右键菜单（显示主窗口 / 分隔线 / 退出）+ 左键单击唤起。
///
/// 必须在 `setup` 内、主窗口创建之后调用（菜单回调需要 AppHandle 解析窗口）。
pub fn build_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, MENU_SHOW, "显示主窗口", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT, "退出 Merak", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &separator, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("merak-main-tray")
        .tooltip("Merak")
        .menu(&menu)
        // Windows 左键默认弹菜单；关闭该行为，把左键让给单击唤起，右键仍出菜单。
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_SHOW => show_main_window(app),
            MENU_QUIT => app.exit(0),
            other => tracing::debug!(menu_id = other, "unhandled tray menu event"),
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: tauri::tray::MouseButton::Left,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    // 复用打包的默认窗口图标，不新增二进制资源；缺失时退回无图标 tray（不阻断启动）。
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    } else {
        tracing::warn!("no default window icon available; tray runs without icon");
    }

    builder.build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    //! 系统域的可测部分是纯常量/线值契约；tray 与窗口动作依赖 Tauri runtime，无法在 lib 单测
    //! 实例化，其行为由 ADR-0023 记录的手工走查（关窗驻留/菜单/单击）验收。

    use super::*;

    #[test]
    fn hotkey_default_is_stable() {
        // 线值漂移会让文档与设置占位失配，固化它。
        assert_eq!(DEFAULT_HOTKEY, "Ctrl+Shift+M");
    }

    #[test]
    fn main_window_label_matches_config_contract() {
        assert_eq!(MAIN_WINDOW_LABEL, "main");
    }

    #[test]
    fn tray_menu_ids_are_distinct_stable_strings() {
        assert_ne!(MENU_SHOW, MENU_QUIT);
        assert_eq!(MENU_SHOW, "merak.tray.show");
        assert_eq!(MENU_QUIT, "merak.tray.quit");
    }
}
