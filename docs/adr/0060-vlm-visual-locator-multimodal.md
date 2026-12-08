# ADR-0060：VLM 视觉定位器——OpenAI 兼容多模态定位与帧编码（M1S26 完整闭环）

- 状态：Accepted
- 日期：2026-12-08
- 关联：M1S26（VLM 截图兜底）、ADR-0058（截图兜底骨架）、ADR-0008（Provider 抽象）、ADR-0045（UIA 执行器 fail-safe）、F8（基础 computer-use）

## 背景

ADR-0058 交付了不依赖供应商的帧来源（GDI `ScreenCapturer`）与端口契约（`VisualLocator` trait + `UnavailableVisualLocator` 失败关闭占位），把真实 VLM 集成显式留作移交项。M1S26 的完整验收要求：对没有 UIA 树的控件，经截图通道由多模态模型返回坐标矩形，准确率建立可复现基线。用户在选型问卷中决定**复用现有 OpenAI 兼容 provider**（不新增供应商、不引入独立密钥体系），模型 ID 作为运行期注入参数。

## 决策

1. **`VisualLocator` 由同步改为 async（破坏性变更，全树统一）。** VLM 定位本质是一次 HTTP 往返，同步 trait 会迫使调用方自行 `block_on`。给 trait 加 `#[async_trait::async_trait]`，`UnavailableVisualLocator` 与测试替身（`ScriptedLocator`）同步加宏，`locate` 签名变 `async fn`。这是 ADR-0058 端口的有意识升级，不是临时绕过。

2. **帧编码独立成 `frame_codec.rs`，守住 ADR-0058 的核心层零图像库边界。** `core/computeruse/vision.rs` 仍只定义 `ScreenFrame`（GDI 原生 BGRA/bottom-up）与端口，不引图像/HTTP 库。编码放新模块：`encode_png` 把 bottom-up BGRA 行倒序转 top-down RGBA 后用 `png` crate 编码（`png`/`base64` 本就是 tauri 反向链的传递依赖，提升为直接依赖零联网、不增总体积面），`encode_data_url` 产出 `data:image/png;base64,` 前缀。颜色转换是纯函数，离线单测覆盖行翻转与 PNG 魔数往返。

3. **真实定位器 `VlmVisualLocator` 复用现有 reqwest rustls 栈，不新增供应商。** 构造收 `VlmLocatorConfig{id,base_url,api_key,model}`，HTTP client 走 `providers::http_tls::build_http_client()`（ring + webpki-roots + `.no_proxy()`，与文本 provider 同一 TLS 装配）。向 `{base_url}/chat/completions` 发非流式多模态请求：`content` 数组含一条 text（要求只回 minified JSON 矩形 `{x,y,width,height,confidence}`，找不到回 `{"not_found":true}`，附帧宽高约束）与一条 `image_url`（data URL）。Bearer 鉴权，密钥只进请求头不进日志。

4. **解析与网络分离，离线可测；失败关闭不猜坐标。** `parse_rect_reply(reply, frame)` 是纯函数：先按 `{`/`}` 截取剥离 ```json 围栏与散文，`not_found` 映射 `ElementNotFound`，缺字段/非负整数失败映射新错误码 `computeruse.vision_failed`（`ComputerUseError::Vision(String)`），成功构造的 `LocatedElement` 一律再走 `validate_against_frame` 越界兜底。HTTP/解码/非 2xx 错误统一收敛到 `Vision`，不泄漏 reqwest 类型到核心端口。

5. **真实调用走 env 门控 live 测试，无密钥优雅 skip。** 新增 `tests/vlm_live_smoke.rs`，`VlmHarness::from_env` 读 `MERAK_PROVIDER_BASE_URL`/`MERAK_PROVIDER_API_KEY`/`MERAK_VLM_MODEL`（比文本冒烟多一个模型变量，因纯文本模型不能看图），任一缺失即 `eprintln!` skip 正常返回，CI 无密钥不计失败。纯解析回归用例同文件但不触网。模型 ID 不写死、不进配置文件，由运行环境注入。

## 后果

- 离线门禁：lib **284 passed/0 failed**（基线 275 + `frame_codec` 3 + `vlm` 6 纯逻辑测试），clippy `--all-targets -D warnings`、fmt 净；live 套件在无 `MERAK_VLM_MODEL` 时安全 skip。准确率基线需在配置真实视觉模型后用 `vlm_live_smoke` 与后续真实截图集建立，本卡交付的是可复现的测量通道而非准确率数字本身。
- 依赖面：新增直接依赖 `png 0.18.1`、`base64 0.23.1`（均已在 Cargo.lock，非新引入传递闭包）；`reqwest` 复用既有版本与 TLS 特性，无新 HTTP 栈。
- 边界（显式不做）：本卡止于 Rust 定位器与帧编码，不接 specta IPC/前端可视化（无 UI 消费方，避免半接线）；不做多显示器选屏、黑帧检测（GDI 对 DRM/部分全屏可能截黑，Windows.Graphics.Capture 备选，沿用 ADR-0058 移交项）；不实现自动检查更新等运行期 VLM 调度，定位器是被 `UiaActionExecutor` 同级集成层调用的端口实现。
- 与 ADR-0045/0048 一致：视觉通道任何一环失败都显式报错而非静默降级，坐标动作仍受 M1S14 审批闸与 M1S27 沙箱预闸约束；`UnavailableVisualLocator` 保留为未装配真实定位器时的默认失败关闭实现。
