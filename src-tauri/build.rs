//! Merak build script（E1S1 占位，当前全 no-op）。
//!
//! 预留点（拆解文档 §2.2，E1S5 落地）：
//! - `embed_gnu_common_controls_manifest()`：仅 `#[cfg(target_env = "gnu")]` 时生效，
//!   用 windres 把 Microsoft.Windows.Common-Controls v6 的 manifest 编成 .o，
//!   经 `cargo:rustc-link-arg-tests` 注入 tests/ target，修复 MinGW 测试二进制
//!   0xC0000139 ENTRYPOINT_NOT_FOUND（comctl32 v5.82 缺 GetWindowSubclass/TaskDialogIndirect）。
//! - MSVC 与非 Windows target 必须保持 no-op。
//! - 注意 cargo 1.99 无 rustc-link-arg-benches；lib harness 场景需 env
//!   MERAK_TEST_COMMON_CONTROLS_MANIFEST=1 走 cargo:rustc-link-arg。
fn main() {
    // E1S2 接入 tauri-build 时在此调用 tauri_build::build()。
}
