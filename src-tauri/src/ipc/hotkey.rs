// SPDX-License-Identifier: MIT

//! 全局快捷键（E2S7）。
//!
//! 设计见 ADR-0023：M0 不引入 `tauri-plugin-global-shortcut`（本机离线拉取有 TLS/安全软件
//! 风险，与 E1S6/E4S2 的零联网依赖纪律一致），改用已在依赖树内的 `windows` crate 直接调
//! Win32 [`RegisterHotKey`]。
//!
//! 实现要点：
//! - 注册时 `hwnd = None`，热键绑定到**调用线程**而非窗口，因此专门起一条后台线程跑消息循环；
//! - 线程在 `GetMessageW` 阻塞等 [`WM_HOTKEY`]，收到后经 [`AppHandle`] 回主线程唤起主窗口；
//! - 进程退出时线程随进程终止，OS 自动回收热键；M0 不做运行期反注册（单一固定快捷键，无切换需求）。
//!
//! 非 Windows 平台提供 no-op 桩，保证 `cargo check` 跨平台可编译（实际快捷键仅 Windows 验收）。

// Win32 FFI 是本模块唯一职责，unsafe 集中在消息循环与热键注册的系统调用边界，
// 每条调用的安全前提在紧邻处说明。workspace 默认 deny(unsafe_code)，在此最小范围显式开口。
#![cfg_attr(windows, allow(unsafe_code))]

use tauri::AppHandle;

use crate::ipc::system::DEFAULT_HOTKEY;

/// 热键的线程内标识（RegisterHotKey 的 id 参数）；单热键固定 1。
const HOTKEY_ID: i32 = 1;

/// 注册全局快捷键并启动后台消息线程。
///
/// 失败（例如快捷键被其它程序占用）只记录日志、不阻断应用启动——tray 与关窗驻留不依赖热键。
#[cfg(windows)]
pub fn register_global_hotkey(app: AppHandle) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, MOD_CONTROL, MOD_SHIFT, VK_M,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, TranslateMessage, MSG, WM_HOTKEY,
    };

    std::thread::Builder::new()
        .name("merak-global-hotkey".into())
        .spawn(move || {
            // SAFETY：本线程此前无任何窗口/消息队列，RegisterHotKey 传 None 把热键绑到该线程，
            // 随后的 GetMessageW 在同一线程取出其消息；所有调用都在单一线程内，无跨线程句柄共享。
            // Ctrl+Shift+M：MOD_CONTROL | MOD_SHIFT + 虚拟键 VK_M(0x4D)，与 DEFAULT_HOTKEY 线值对应。
            let register_result =
                unsafe { RegisterHotKey(None, HOTKEY_ID, MOD_CONTROL | MOD_SHIFT, VK_M.0 as u32) };
            if let Err(err) = register_result {
                tracing::warn!(
                    error = %err,
                    hotkey = DEFAULT_HOTKEY,
                    "global hotkey registration failed; continuing without it"
                );
                return;
            }
            tracing::info!(hotkey = DEFAULT_HOTKEY, "global hotkey registered");

            let mut msg = MSG::default();
            loop {
                // SAFETY：&mut MSG 是本栈内有效内存，hwnd=None 取本线程所有消息；
                // 过滤范围 0,0 表示不筛选。GetMessageW 在 WM_QUIT 前一直阻塞。
                let retrieved = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                if !retrieved.as_bool() {
                    break; // 收到 WM_QUIT（返回 0）或出错（返回 -1），结束循环。
                }
                if msg.message == WM_HOTKEY {
                    crate::ipc::system::show_main_window(&app);
                    continue;
                }
                // 非热键消息走标准转译/派发，维持消息循环的常规语义（本线程无窗口，实际几乎不触发）。
                // SAFETY：msg 由 GetMessageW 填充且仍有效。
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        })
        .map_err(|err| {
            tracing::error!(error = %err, "failed to spawn global hotkey thread");
        })
        .ok();
}

/// 非 Windows 桩：M0 桌面壳只在 Windows 验收快捷键，其它平台编译通过但不注册。
#[cfg(not(windows))]
pub fn register_global_hotkey(_app: AppHandle) {
    tracing::debug!(
        hotkey = DEFAULT_HOTKEY,
        "global hotkey is Windows-only; no-op on this platform"
    );
}

#[cfg(all(test, windows))]
mod tests {
    //! 原生注册依赖线程消息队列与全局热键表，无法在 lib 单测里无副作用地实例化；
    //! 线值契约（DEFAULT_HOTKEY/VK_M=0x4D）在 ipc::system 与 ADR-0023 中固化，行为走手工走查。

    #[test]
    fn hotkey_id_is_stable() {
        assert_eq!(super::HOTKEY_ID, 1);
    }

    #[test]
    fn virtual_key_m_matches_win32() {
        // 防止 windows crate 版本升级时 VK_M 线值漂移（Win32 契约：'M' = 0x4D = 77）。
        use windows::Win32::UI::Input::KeyboardAndMouse::VK_M;
        assert_eq!(VK_M.0, 0x4D);
    }
}
