// SPDX-License-Identifier: MIT

//! 全局快捷键（E2S7 初版，M1S7 扩展运行期反注册与自定义）。
//!
//! 设计见 ADR-0023：不引入 `tauri-plugin-global-shortcut`（离线零联网依赖纪律），
//! 用已在依赖树内的 `windows` crate 直接调 Win32 [`RegisterHotKey`]。
//!
//! M1S7 变化：
//! - 快捷键不再写死：平台无关的解析/规范化在 [`super::hotkey_spec`]（三平台单测）；
//! - 本模块把 [`HotkeySpec`] 映射成 Win32 `MOD_*`/`VK_*` 原始数值（映射函数本身纯逻辑、
//!   三平台可测，FFI 调用只在 Windows 构建）；
//! - [`register_hotkey`] 返回 [`HotkeyHandle`]，[`HotkeyHandle::unregister`] 经
//!   `PostThreadMessage(WM_QUIT)` 让消息线程优雅退出并 `join`，实现运行期反注册/换绑。
//!
//! 非 Windows 平台提供同签名 no-op 桩，保证 `cargo check` 跨平台可编译（实际仅 Windows 验收）。

// 与 E2S7 一致：FFI 集中在本模块，Windows 构建显式开口，逐块写 SAFETY。
#![cfg_attr(windows, allow(unsafe_code))]

use tauri::AppHandle;

use crate::ipc::hotkey_spec::{HotkeyKey, HotkeySpec, Modifier, NamedKey};
use crate::ipc::system::DEFAULT_HOTKEY;

/// 热键的线程内标识（RegisterHotKey 的 id 参数）；单热键固定 1。
const HOTKEY_ID: i32 = 1;

// Win32 MOD_* 修饰位（文档化数值，见 winuser.h）；FFI 调用处再转成 windows crate 类型。
const MOD_ALT: u32 = 0x0001;
const MOD_CONTROL: u32 = 0x0002;
const MOD_SHIFT: u32 = 0x0004;
const MOD_WIN: u32 = 0x0008;

/// 把规格里的修饰键集合转成 Win32 MOD 位掩码（顺序无关，纯函数可跨平台单测）。
#[must_use]
fn modifiers_to_flags(modifiers: &[Modifier]) -> u32 {
    let mut flags = 0u32;
    for m in modifiers {
        flags |= match m {
            Modifier::Alt => MOD_ALT,
            Modifier::Control => MOD_CONTROL,
            Modifier::Shift => MOD_SHIFT,
            Modifier::Win => MOD_WIN,
        };
    }
    flags
}

/// 把主键映射成 Win32 虚拟键码（VK_* 文档化数值）；不支持的命名键返回 `None`。
#[must_use]
fn key_to_vk(key: &HotkeyKey) -> Option<u32> {
    let vk = match key {
        // A-Z → 0x41..0x5A；0-9 → 0x30..0x39。
        HotkeyKey::Letter(c) => u32::from(*c),
        HotkeyKey::Digit(d) => 0x30 + u32::from(*d),
        // F1-F12 → 0x70..0x7B。
        HotkeyKey::Function(n) => 0x70 + u32::from(*n) - 1,
        HotkeyKey::Named(n) => match n {
            NamedKey::Space => 0x20,
            NamedKey::Enter => 0x0D,
            NamedKey::Escape => 0x1B,
            NamedKey::Tab => 0x09,
            NamedKey::Home => 0x24,
            NamedKey::End => 0x23,
            NamedKey::PageUp => 0x21,
            NamedKey::PageDown => 0x22,
            NamedKey::ArrowUp => 0x26,
            NamedKey::ArrowDown => 0x28,
            NamedKey::ArrowLeft => 0x25,
            NamedKey::ArrowRight => 0x27,
        },
    };
    Some(vk)
}

/// 一次注册的句柄：持有消息线程，丢弃前可调 [`Self::unregister`] 优雅反注册。
pub struct HotkeyHandle {
    /// Windows 下是消息线程句柄；非 Windows 为 `None`（no-op 桩）。
    thread: Option<std::thread::JoinHandle<()>>,
    /// 消息线程的原生线程 id，用于 PostThreadMessage；无线程时为 0。
    thread_id: u32,
    /// 实际生效的线格式快捷键（日志/回显用）。
    wire: String,
}

impl std::fmt::Debug for HotkeyHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // 不暴露 JoinHandle 内部，只给可观测的线程 id 与生效快捷键。
        f.debug_struct("HotkeyHandle")
            .field("thread_id", &self.thread_id)
            .field("wire", &self.wire)
            .field("has_thread", &self.thread.is_some())
            .finish()
    }
}

impl HotkeyHandle {
    /// 当前生效快捷键的规范线格式。
    #[must_use]
    pub fn wire(&self) -> &str {
        &self.wire
    }

    /// 反注册：向消息线程投递 WM_QUIT 令其退出消息循环（线程结束即释放热键），再 join。
    /// 幂等、失败只记日志不 panic——进程退出时 OS 也会回收。
    #[cfg(windows)]
    pub fn unregister(self) {
        if self.thread_id == 0 {
            return;
        }
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
        // SAFETY：thread_id 来自本进程内消息线程启动时回传的 GetCurrentThreadId，
        // 目标线程在 GetMessageW 阻塞，PostThreadMessage 向其线程队列投递 WM_QUIT 是
        // 文档化的优雅退出方式；wparam/lparam 传 0。
        let posted = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Err(err) = posted {
            tracing::warn!(error = %err, "failed to post WM_QUIT to hotkey thread");
        }
        if let Some(thread) = self.thread {
            if let Err(err) = thread.join() {
                tracing::warn!(?err, "hotkey thread join failed");
            }
        }
        tracing::info!(hotkey = %self.wire, "global hotkey unregistered");
    }

    /// 非 Windows：无可反注册资源。
    #[cfg(not(windows))]
    pub fn unregister(self) {
        tracing::debug!(hotkey = %self.wire, "hotkey unregister is Windows-only; no-op");
    }
}

/// 按规格注册全局快捷键并启动后台消息线程，返回可反注册句柄。
///
/// 失败（快捷键被占用、不支持的主键等）只记录日志、返回 `None`，不阻断应用启动——
/// tray 与关窗驻留不依赖热键。
#[cfg(windows)]
#[must_use]
pub fn register_hotkey(app: AppHandle, spec: &HotkeySpec) -> Option<HotkeyHandle> {
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, MOD_ALT as W_MOD_ALT, MOD_CONTROL as W_MOD_CONTROL,
        MOD_SHIFT as W_MOD_SHIFT, MOD_WIN as W_MOD_WIN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, TranslateMessage, MSG, WM_HOTKEY,
    };

    let vk = key_to_vk(&spec.key)?;
    let flags = modifiers_to_flags(&spec.modifiers);
    let wire = spec.to_wire_string();

    // 把原始位掩码转回 windows crate 的 MOD_* 常量（数值一一对应）。
    let mut win_flags = windows::Win32::UI::Input::KeyboardAndMouse::HOT_KEY_MODIFIERS(0);
    if flags & MOD_ALT != 0 {
        win_flags |= W_MOD_ALT;
    }
    if flags & MOD_CONTROL != 0 {
        win_flags |= W_MOD_CONTROL;
    }
    if flags & MOD_SHIFT != 0 {
        win_flags |= W_MOD_SHIFT;
    }
    if flags & MOD_WIN != 0 {
        win_flags |= W_MOD_WIN;
    }

    // 线程 id 经通道回传：spawn 后先取 id 再进消息循环，注册方据此反注册。
    let (id_tx, id_rx) = std::sync::mpsc::channel::<u32>();
    // 闭包内日志用一份克隆，外层保留 wire 用于构造句柄。
    let thread_wire = wire.clone();
    let thread = std::thread::Builder::new()
        .name("merak-global-hotkey".into())
        .spawn(move || {
            // SAFETY：GetCurrentThreadId 仅取本线程 id，无参数、无安全前提。
            let thread_id = unsafe { GetCurrentThreadId() };
            let _ = id_tx.send(thread_id);

            // SAFETY：本线程此前无窗口/消息队列，RegisterHotKey 传 None 把热键绑到该线程，
            // 随后 GetMessageW 在同一线程取其消息；单线程内无跨线程句柄共享。
            let register_result = unsafe { RegisterHotKey(None, HOTKEY_ID, win_flags, vk) };
            if let Err(err) = register_result {
                tracing::warn!(
                    error = %err,
                    hotkey = %thread_wire,
                    "global hotkey registration failed; continuing without it"
                );
                return;
            }
            tracing::info!(hotkey = %thread_wire, "global hotkey registered");

            let mut msg = MSG::default();
            loop {
                // SAFETY：&mut MSG 是本栈有效内存，hwnd=None 取本线程所有消息。
                let retrieved = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                if !retrieved.as_bool() {
                    break; // WM_QUIT（返回 0）或出错（-1），结束循环、线程退出即释放热键。
                }
                if msg.message == WM_HOTKEY {
                    crate::ipc::system::show_main_window(&app);
                    continue;
                }
                // 非热键消息走标准转译/派发（本线程无窗口，实际几乎不触发）。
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
        .ok()?;

    // 等线程回传 id（进程内通道，瞬时完成；线程注册失败也会先发送 id）。
    let thread_id = id_rx.recv().unwrap_or(0);
    // 若线程根本没起来或没回传 id，尽力 join 避免悬挂。
    if thread_id == 0 {
        if let Err(err) = thread.join() {
            tracing::warn!(?err, "hotkey thread ended before reporting id");
        }
        return None;
    }
    Some(HotkeyHandle {
        thread: Some(thread),
        thread_id,
        wire,
    })
}

/// 非 Windows 桩：返回 no-op 句柄，线格式仍回显便于上层统一逻辑。
#[cfg(not(windows))]
#[must_use]
pub fn register_hotkey(_app: AppHandle, spec: &HotkeySpec) -> Option<HotkeyHandle> {
    tracing::debug!(
        hotkey = %spec.to_wire_string(),
        "global hotkey is Windows-only; no-op on this platform"
    );
    Some(HotkeyHandle {
        thread: None,
        thread_id: 0,
        wire: spec.to_wire_string(),
    })
}

/// 用默认快捷键注册（保留 E2S7 的便捷入口，lib 启动期在配置加载前可用）。
#[must_use]
pub fn register_global_hotkey(app: AppHandle) -> Option<HotkeyHandle> {
    match HotkeySpec::parse(DEFAULT_HOTKEY) {
        Ok(spec) => register_hotkey(app, &spec),
        Err(err) => {
            tracing::error!(error = %err, "default hotkey spec is invalid; no hotkey registered");
            None
        }
    }
}

/// 进程级快捷键托管（M1S7）：作为 Tauri managed state，在运行期换绑/反注册全局快捷键。
///
/// - 内部用 `Mutex<Option<HotkeyHandle>>` 持有当前句柄，换绑时先 `unregister` 旧句柄（投递
///   WM_QUIT 让消息线程退出、OS 释放热键），再注册新句柄，避免两个线程争用同一 HOTKEY_ID；
/// - 解析失败返回 [`HotkeyManagerError::Invalid`] 且**不触碰**旧句柄，保证失败时旧快捷键仍生效；
/// - 注册本身在 FFI 层失败只记日志（`register_hotkey` 返回 None），管理器仍记录目标 wire，
///   与 E2S7「热键不可用不阻断应用」的容错语义一致。
pub struct HotkeyManager {
    app: AppHandle,
    handle: std::sync::Mutex<Option<HotkeyHandle>>,
    /// 当前目标线格式（即使 FFI 注册失败也保留，供前端回显/重试）。
    wire: std::sync::Mutex<String>,
}

impl std::fmt::Debug for HotkeyManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HotkeyManager")
            .field(
                "wire",
                &self.wire.lock().map(|w| w.clone()).unwrap_or_default(),
            )
            .field(
                "has_handle",
                &self.handle.lock().map(|h| h.is_some()).unwrap_or(false),
            )
            .finish()
    }
}

/// HotkeyManager 操作错误：当前仅「快捷键语法非法」一类，携带解析错误信息。
#[derive(Debug, thiserror::Error)]
pub enum HotkeyManagerError {
    /// 快捷键线格式无法解析。
    #[error("invalid hotkey spec: {0}")]
    Invalid(String),
}

impl HotkeyManager {
    /// 用初始快捷键构造（通常取 AppConfig.hotkey）；非法时回退默认快捷键，不返回错误，
    /// 保证启动路径不因配置脏数据而中断。
    #[must_use]
    pub fn new(app: AppHandle, initial_wire: &str) -> Self {
        let manager = Self {
            app,
            handle: std::sync::Mutex::new(None),
            wire: std::sync::Mutex::new(initial_wire.to_string()),
        };
        // 初始注册：非法配置回落默认，注册失败仅日志（句柄为 None）。
        let spec = HotkeySpec::parse(initial_wire)
            .ok()
            .or_else(|| HotkeySpec::parse(DEFAULT_HOTKEY).ok());
        if let Some(spec) = spec {
            let wire = spec.to_wire_string();
            if let Some(handle) = register_hotkey(manager.app.clone(), &spec) {
                *manager.handle.lock().expect("hotkey handle mutex") = Some(handle);
            }
            *manager.wire.lock().expect("hotkey wire mutex") = wire;
        }
        manager
    }

    /// 换绑快捷键：先解析校验，通过才反注册旧句柄并注册新句柄；非法入参保留旧快捷键。
    /// 返回实际生效的规范化线格式。
    pub fn apply(&self, wire: &str) -> Result<String, HotkeyManagerError> {
        let spec =
            HotkeySpec::parse(wire).map_err(|err| HotkeyManagerError::Invalid(err.to_string()))?;
        let normalized = spec.to_wire_string();

        let mut guard = self.handle.lock().expect("hotkey handle mutex");
        // 先反注册旧句柄（释放 OS 热键与消息线程），再注册新句柄。
        if let Some(old) = guard.take() {
            old.unregister();
        }
        *guard = register_hotkey(self.app.clone(), &spec);
        *self.wire.lock().expect("hotkey wire mutex") = normalized.clone();
        Ok(normalized)
    }

    /// 当前目标快捷键线格式（FFI 注册失败时仍返回配置值）。
    #[must_use]
    pub fn current_wire(&self) -> String {
        self.wire
            .lock()
            .map(|w| w.clone())
            .unwrap_or_else(|_| DEFAULT_HOTKEY.to_string())
    }
}

// AppHandle 是 Send+Sync，Mutex 提供内部可变性，整体满足 Tauri managed state 的 Send+Sync。

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkey_maps_to_ctrl_shift_vk_m() {
        let spec = HotkeySpec::parse(DEFAULT_HOTKEY).expect("default parses");
        assert_eq!(modifiers_to_flags(&spec.modifiers), MOD_CONTROL | MOD_SHIFT);
        assert_eq!(key_to_vk(&spec.key), Some(0x4D)); // 'M'
    }

    #[test]
    fn modifier_flag_mapping_covers_all_four() {
        let spec = HotkeySpec::parse("Ctrl+Alt+Shift+Win+M").unwrap();
        assert_eq!(
            modifiers_to_flags(&spec.modifiers),
            MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN
        );
    }

    #[test]
    fn vk_mapping_for_letters_digits_functions_and_named() {
        assert_eq!(key_to_vk(&HotkeyKey::Letter(b'A')), Some(0x41));
        assert_eq!(key_to_vk(&HotkeyKey::Letter(b'Z')), Some(0x5A));
        assert_eq!(key_to_vk(&HotkeyKey::Digit(0)), Some(0x30));
        assert_eq!(key_to_vk(&HotkeyKey::Digit(9)), Some(0x39));
        assert_eq!(key_to_vk(&HotkeyKey::Function(1)), Some(0x70));
        assert_eq!(key_to_vk(&HotkeyKey::Function(12)), Some(0x7B));
        assert_eq!(key_to_vk(&HotkeyKey::Named(NamedKey::Space)), Some(0x20));
        assert_eq!(key_to_vk(&HotkeyKey::Named(NamedKey::Enter)), Some(0x0D));
        assert_eq!(
            key_to_vk(&HotkeyKey::Named(NamedKey::ArrowRight)),
            Some(0x27)
        );
    }

    #[test]
    fn hotkey_id_contract_stays_stable() {
        assert_eq!(HOTKEY_ID, 1);
    }
}
