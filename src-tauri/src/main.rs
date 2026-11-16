//! Merak 桌面入口（bin）。
//!
//! E1S1 骨架：只做一次库调用冒烟，证明 lib/bin 分离与工具链可用。
//! E1S2 替换为 `merak::run()` —— 内部由 Tauri Builder 启动窗口与 WebView。

fn main() {
    println!("{} {} skeleton OK", merak::APP_NAME, merak::APP_VERSION);
}
