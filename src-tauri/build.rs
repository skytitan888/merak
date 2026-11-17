//! Merak build script。
//!
//! E1S2：接入 tauri-build，生成上下文与平台资源（图标、版本信息）。
//!
//! E3S1：统一 Common-Controls v6 SxS manifest 注入。
//! Tauri 栈（tao/wry/tray-icon）静态导入 comctl32 v6 的
//! GetWindowSubclass / TaskDialogIndirect；缺 manifest 时系统加载 comctl32 v5.82
//! （缺这两个导出），任何含 Tauri 代码的二进制在加载期即
//! STATUS_ENTRYPOINT_NOT_FOUND (0xC0000139)，包括 lib 单元测试 harness。
//!
//! 为什么不用 tauri-build 自带的 manifest（实测 tauri-build 2.7.5 源码）：
//! - 其默认模板 windows-app-manifest.xml 本身就含 Common-Controls v6 依赖；
//! - 但它经 tauri-winres 的 `compile()` 只发 `cargo:rustc-link-arg-bins`，
//!   资源只进 bin target，lib 单测 harness（`cargo test --lib`）拿不到；
//! - 若再自行嵌一份，则与 tauri 的那份在 bin target 上撞 RT_MANIFEST ID 1，
//!   link 报 CVT1100 重复资源 + LNK1123。
//!
//! 本方案（单一 manifest 来源，覆盖所有 target）：
//! 1. tauri-build 用 `new_without_app_manifest()` 关闭它那份 manifest（图标/版本资源保留）；
//! 2. 本脚本把 v6 manifest + 引用它的 .rc 写进 OUT_DIR，交给 embed-resource 的
//!    `compile_for_everything()`——它发全局 `cargo:rustc-link-arg`，
//!    一份资源同时进 bin、集成测试、bench、cdylib 与 lib 单测 harness；
//! 3. embed-resource 自动定位 rc.exe（注册表/vswhom）并配好 INCLUDE，
//!    非 Windows 平台其编译为 no-op（CompilationResult::NotWindows）。
//!
//! 详见 ADR-0004。

use std::path::PathBuf;

/// Common-Controls v6 SxS 依赖清单（与 tauri-build 默认模板等价）。
const COMMON_CONTROLS_V6_MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
</assembly>
"#;

/// .rc 内容：资源 ID 1 / 类型 24（RT_MANIFEST），引用同目录下的 manifest。
/// 不 #include <winuser.h>，直接用字面值 24，使 rc.exe 无需 INCLUDE 即可编译。
const MANIFEST_RC: &str = "1 24 \"common-controls-v6.manifest\"\n";

fn main() {
    // 关闭 tauri-build 自带 manifest：改由下方 embed-resource 统一注入，
    // 避免 bin target 出现两份 RT_MANIFEST（CVT1100）。
    let attributes = tauri_build::Attributes::new()
        .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
    tauri_build::try_build(attributes).expect("failed to run tauri-build");

    embed_common_controls_manifest();
}

/// 把 Common-Controls v6 manifest 嵌进所有可链接 target。
///
/// 仅 Windows 有意义；embed-resource 在非 Windows 上是 no-op，
/// 但 rc/manifest 只有 Windows 需要，故在此提前返回。
fn embed_common_controls_manifest() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let manifest_path = out_dir.join("common-controls-v6.manifest");
    let rc_path = out_dir.join("common-controls-v6.rc");

    std::fs::write(&manifest_path, COMMON_CONTROLS_V6_MANIFEST)
        .expect("write common-controls-v6.manifest");
    std::fs::write(&rc_path, MANIFEST_RC).expect("write common-controls-v6.rc");

    println!("cargo:rerun-if-changed=build.rs");

    // compile_for_everything → 全局 rustc-link-arg，覆盖 bin/test/bench/lib harness。
    // manifest_required()：manifest 是激活 v6 的强制项，缺失即构建失败而非静默跳过。
    embed_resource::compile_for_everything(&rc_path, embed_resource::NONE)
        .manifest_required()
        .expect("embed Common-Controls v6 manifest into all targets");
}
