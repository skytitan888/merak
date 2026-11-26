// SPDX-License-Identifier: MIT

//! Merak 桌面入口（bin）—— 防止 Windows release 下额外弹控制台窗口。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    merak::run();
}
