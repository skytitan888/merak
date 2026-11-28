# ADR-0058：VLM 截图兜底通道的本地骨架（GDI 帧来源 + 视觉定位端口）

- 状态：Accepted
- 日期：2026-11-28
- 关联：M1S26（VLM 截图兜底）、ADR-0028（UIA spike 可行性）、ADR-0045（UIA 动作执行器 fail-safe）、ADR-0048（沙箱衔接）

## 背景

M1S25 的 UIA 执行器依赖目标应用暴露可访问性树；自绘 UI、Canvas 应用、远程桌面与部分游戏没有可用 UIA 树，需要「截图 → 多模态模型（VLM）看图定位 → 回落到坐标/UIA 动作」的兜底通道（F8）。但真实 VLM 供应商接入需要外部模型资源与网络，属本卡的硬阻塞部分。决策是：把不依赖供应商的**帧来源与端口契约**在本地完整闭环，供应商集成作为显式移交项，看板卡保持 todo 不虚假标 done。

## 决策

1. **平台无关核心放 `core/computeruse/vision.rs`，零新依赖。** 定义 `ScreenFrame`（32bpp BGRA、自底上行序、构造期校验 `width×height×4` 长度与零维度/溢出）、`LocatedElement`（帧坐标系矩形+[0,1] 置信度+`validate_against_frame` 越界校验+中心坐标）、两个端口 trait：`ScreenCapturer`（同步截屏，与 `UiaActionExecutor` 一样由集成层 `spawn_blocking`）与 `VisualLocator`（帧+自然语言提示→矩形）。
2. **Windows 帧来源用经典 GDI 离屏拷贝（`vision_win.rs`）。** 复用已在树的 windows 0.62.2，仅新增 `Win32_Graphics_Gdi` feature（同缓存 crate 开 feature 不联网）。流程 `GetDC(NULL) → CreateCompatibleDC → CreateCompatibleBitmap → SelectObject → BitBlt(SRCCOPY) → GetDIBits`，全部句柄走 RAII 守卫（`GdiBitmap`/`MemoryDc`），错误路径先还原 DC 选择再释放，不泄漏 GDI 对象；模块级 `#![allow(unsafe_code)]` 最小开口、逐块 SAFETY 注释。非 Windows 给 `StubScreenCapturer` 返 `NotSupported` 失败关闭，保三平台 `cargo check` 一致。
3. **VLM 供应商不绑定，默认 `UnavailableVisualLocator` 失败关闭。** 任何定位请求在未配置真实实现时返 `computeruse.not_supported`，绝不产出猜测坐标导致误点击；供应商实现是注入 `VisualLocator` 的后续工作，核心层不发起网络、不引图像/HTTP 库。
4. **新增稳定错误码 `computeruse.capture_failed`。** `ComputerUseError::Capture(String)` 承载 GDI 失败原因（HRESULT/零扫描线/尺寸异常），前端按码本地化不解析英文 message；错误枚举穷举匹配点（`code()` 与单测表）同步更新。
5. **位图保留 GDI 原生布局不做颜色转换。** BGRA/bottom-up 由最终 VLM 编码器消费时再转 RGB/top-down，核心不承担图像处理职责，避免在 M1 引入图像依赖；`ScreenFrame` serde camelCase 为未来 IPC 预留但本卡不挂 specta 命令（无 UI 消费方，避免半接线）。

## 后果

- 本地可验证：平台无关层 4 个纯逻辑单测（帧校验/矩形校验/端口注入/失败关闭）+ Windows GDI 集成测试（真实截屏只断言帧自洽不断言像素，沙箱 Job 不阻止同进程 GDI，区别于跨进程 UIA）；非 Windows 桩 1 测。全量 `cargo test` 275 passed（基线 270+5 新增），clippy `-D warnings`/fmt 净。
- 显式移交项（卡保持 todo 的原因）：真实 VLM 供应商的 `VisualLocator` 实现（模型选择、API key 管理、提示词与响应 schema、网络错误映射）、截图帧的编码（PNG/JPEG）与 IPC/前端消费、黑帧检测（GDI 对 DRM/部分全屏内容可能截黑，Windows.Graphics.Capture 是备选）、多显示器选屏。这些需要外部模型资源，按用户决策记录为 M2/供应商集成阶段工作。
- GDI 路径在无交互桌面的极特殊 runner 上允许失败关闭（测试对 `capture_failed` 容错），不把环境前提误判成代码缺陷。
- 与 ADR-0045 的 fail-safe 一脉相承：视觉通道任何一环不可用都显式报错而非静默降级，坐标动作仍受 M1S14 审批闸与 M1S27 沙箱预闸约束。
