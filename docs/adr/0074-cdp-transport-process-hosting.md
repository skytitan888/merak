# ADR-0074：CDP 传输层与系统浏览器进程托管——薄 WebSocket、单 I/O 任务、平台无关状态机与 fail-closed 桩

- 状态：Accepted
- 日期：2026-12-12
- 关联：M2S14（CDP 传输层，卡 c488d1fd，E3 浏览器自动化第一张实现卡）、ADR-0065（M2S13 CDP spike 的 GO 判定与薄 WS 选型，本卡按其决策④落地）、ADR-0062（ACP stdio「借 schema、传输自管」范式，本卡同构）、ADR-0045（UIA 动作执行器 fail-safe，浏览器通道并列的第二执行器）、ADR-0003（Windows 首发平台顺序）

## 背景

ADR-0065 以本机受控实证给出 GO：用 CDP 经回环 WebSocket 接入系统 Chrome/Edge（不捆绑二进制、强制独立 `--user-data-dir`），传输选 `tokio-tungstenite` 薄栈、在预连接 `TcpStream` 上 `client_async` 升级，拒绝高层 `chromiumoxide`。本卡把该结论落地为产品代码，范围只含**传输与进程托管**，不含元素定位/动作（M2S15）、人工接管审批桥（M2S16）。验收硬约束：①浏览器退出/断连有稳定错误码与重连测试；②非 Windows 平台 fail-closed 桩；③传输与上层动作解耦、纯逻辑可离线单测；④新依赖经 spike 核过许可/体积，不破 30MB 预算。

## 决策

1. **新增顶层 `cdp` 模块，平台无关核心与 Windows 宿主分层，依赖单向向下。** `src/cdp/` 八文件：`error.rs`（稳定错误码）、`protocol.rs`（线协议 DTO 与成帧纯函数）、`transport.rs`（连接状态机 + 帧传输端口 trait）、`discovery.rs`（HTTP 发现层）、`process.rs`（启动规格纯数据）、`process_win.rs`（Windows 真实宿主）、`process_stub.rs`（非 Windows fail-closed 桩）、`mod.rs`（cfg 门控 re-export）。`mod.rs` 用 `#[cfg(windows)]`/`#[cfg(not(windows))]` 分别导出 win/stub 的同名 `CdpBrowserHost`，调用方不感知平台。`lib.rs` 加 `pub mod cdp;`，与 `acp`/`orchestr` 平级，不反向依赖它们。

2. **稳定错误码前缀 `cdp.*`，与 `acp.*`（ADR-0062）平级区分，前端按码分支不依赖 Display 文本。** `CdpError` 十变体各有独立 `code()`：`cdp.launch_failed`（进程拉起失败）、`cdp.disconnected`（浏览器退出/WS 关闭/通道断开）、`cdp.protocol_error`（坏帧/信封不合规）、`cdp.rpc_error`（CDP 响应携带 error 对象）、`cdp.timeout`（命令超时）、`cdp.unmatched_response`（响应 id 无在途请求）、`cdp.discovery_failed`（`/json/*` HTTP/解析失败）、`cdp.target_not_found`（标签页 target 缺失）、`cdp.not_supported`（非 Windows 桩）、`cdp.io_error`（TCP/WS IO）。所有变体带 `port: u16` 关联（经 `port()` 暴露供日志关联），`NotSupported` 的 port 返回 None。Display 只含端口/方法/对端错误正文，绝不输出 profile 路径之外的环境值或密钥（本通道无密钥）。

3. **线协议字段严格对齐真实 Chromium 大小写，DTO 只建模消费字段、默认前向兼容。** 实测 `/json/version` 用大写 `Browser`/`Protocol-Version`/`User-Agent`（ADR-0065 原文负载即如此），`BrowserVersion` 的 serde rename 必须是 `"Browser"`/`"Protocol-Version"`/`"User-Agent"`——初版误写成小写 `browser`/`protocol-Version` 导致录制负载解析 `missing field browser`，单测即捕获并修正（这是 DTO bug 不是测试 bug，测试用真实大写负载）。`TargetInfo` 的 target 类型字段 rename `"type"` 映射到 Rust `kind`，非 page target 的 `webSocketDebuggerUrl` 用 `Option` + `default` 容忍缺省。所有 DTO 不设 `deny_unknown_fields`，Chromium 追加字段前向兼容。命令信封 `CdpCommand{id,method,params?}` 的 `params` 用 `skip_serializing_if`；`classify_frame` 按「有整数 id→响应、无 id 有 method→事件、皆非→Protocol 失败关闭」三分类，`extract_result` 把 error 对象映射为 `RpcError`。

4. **连接状态机与帧 I/O 经端口 trait 解耦，纯逻辑零真实网络可离线单测。** `transport.rs` 定义 `trait CdpFrameTransport { fn write_frame(&mut self, &str) -> CdpResult<()>; }`；`CdpSession<T: CdpFrameTransport>` 持有 `ConnectionState{Disconnected|Connected}`、单调 `next_id`、在途表 `HashMap<u64,PendingCommand>`、事件队列。关键语义：断连态下 `send_command` 直接返 `Disconnected` 不写帧；`mark_disconnected` 清空在途表；`reconnect` 经 `replace_transport` 换 I/O 但**不复位 next_id**（避免重连后 id 与迟到响应碰撞，单测 `reconnect_resumes_without_id_collision` 锁定）；事件按到达序入队、`drain_events` 保序取出。状态机不 import 任何 tokio/tungstenite 类型，单测用内存 mock 实现 trait 即可覆盖全部分支（26 个 cdp 测试全部离线、毫秒级）。

5. **Windows 宿主用单 I/O 任务模型，避免读写双任务竞争同一 `WebSocketStream`。** `process_win.rs` 起一个后台 tokio task，`select!` 三臂：出站 `mpsc Receiver<String>`、入站 `ws.next()`、显式 `oneshot` shutdown。上层 `CdpSession` 的 `CdpFrameTransport` 实现是 `ChannelTransport`（持 `mpsc::Sender<String>` + port，`try_send` 失败→Disconnected），所有写都经通道汇聚到唯一 I/O 任务，杜绝共享 `&mut WebSocketStream`。进程托管：`launch(&BrowserLaunchSpec)` 用 `tokio::process::Command` 拉起系统浏览器（`kill_on_drop(true)`、三 stdio 接 null），`attach(port)` 附加已运行实例（不持 Child、shutdown 不杀用户进程）；二者都走 `connect()`——先 `wait_for_discovery`（指数退避 50ms 起封顶 500ms、总超时 15s 轮询 `/json/version`）再 `open_websocket`（`TcpStream::connect(127.0.0.1:port)` 包 5s 超时，再 `tokio_tungstenite::client_async` 升级）。连接关闭时 I/O 任务收口：标记断连并把所有在途 oneshot 以 `Disconnected` 失败关闭，调用方永不永久挂起。

6. **依赖严格按 ADR-0065 决策④最小化，实测锁文件净增 7 crate。** `tokio-tungstenite = { version="0.30.0", default-features=false, features=["handshake"] }` + 同版 `tungstenite` 同 feature；回环 `ws://127.0.0.1` 无 TLS，故不启 connect/url/http/native-tls/rustls/data-encoding 重特性，在预连接 `TcpStream` 上 `client_async` 规避 url/idna 链。tokio 补开 `net` feature（锁内已有 mio/socket2，无新重依赖）。`--offline` 锁定结果与 spike 完全一致：净新增 chacha20 0.10.2、data-encoding 2.11.1、rand 0.10.5、rand_core 0.10.1、sha1 0.11.0、tokio-tungstenite 0.30.0、tungstenite 0.30.0，全部 MIT 或 MIT OR Apache-2.0、纯 Rust、无原生构建、无 TLS provider（不碰 aws-lc-rs/cmake/nasm），兼容双许可治理。API 落点（0.30 实证）：`client_async` 在 `tokio_tungstenite` 根（非 tungstenite 子模块）、`MaybeTlsStream` 被 `stream` feature 门控而本方案纯 TCP 不需要，直接参数化 `WebSocketStream<TcpStream>`。

7. **非 Windows 桩与 Windows 宿主逐方法同签名、全部 fail-closed。** `process_stub.rs` 的 `CdpBrowserHost::launch/attach` 恒返 `CdpError::NotSupported`（码 `cdp.not_supported`），实例方法体为 `unreachable!`（构造即失败、实例不可达）并标 `#[allow(clippy::unused_async)]` 保持 async 签名一致。保证三平台 `cargo check/clippy` 通过，且 macOS/Linux 不会静默走半成品浏览器通道（对齐 ADR-0003 平台顺序与 ADR-0062 的 acp 桩纪律）。

## 后果

- E3 传输地基就绪，解锁 M2S15（AX 优先 + DOM 兜底的元素定位/动作，在本模块的 `CdpBrowserHost::send_command` 之上发 `Accessibility.*`/`DOM.*` 命令）、M2S16（人工接管 + PolicyEngine 审批桥）、M2S17（端到端门 M2-C，真机录档）。本卡零 IPC/前端改动——`cdp` 目前是库内能力，尚未挂 specta 命令（上层动作卡再接 IPC，避免传输层背 UI 契约）。
- 测试与门禁：Rust lib **412 passed**（基线 386 + cdp 26，零回归），26 个 cdp 测试覆盖错误码稳定性、真实 Chromium 大写负载 DTO 解析、成帧三分类、在途/超时/无主响应、断连清 pending、重连 id 不碰撞、transport 替换、启动参数独立 profile 配对、发现端点回环限定、page target 过滤保序；`cargo fmt --check` 净；license **242 文件**过（8 个新 .rs 均带 SPDX 头）；Cargo.lock 净增 7 crate 与 spike 一致。
- 环境踩坑（与代码无关、须留存）：本机 360 实时防护对新生成的 `build_script_build.exe` 与测试 exe 做父进程链拦截，cargo/rustc spawn 报 `os error 5（拒绝访问）`/`14001（SxS）`，但同一 exe 经 PowerShell 直接手动执行可正常运行（触发云扫描放行后 cargo 链也随之放行）。对策=不删 target，先手动预热（遍历 `target/debug/build/**/build_script_build.exe` 执行一次；测试 exe 用 `--list` 预热），再 `-j1` 退避重试；clippy 用独立 build hash（`befe1300…`）需单独预热，云信誉放行有分钟级延迟。测试最终绕过 cargo spawn、直接运行测试二进制（配齐 wrapper 的 `TEST_TMPDIR`/`TMP`/`TEMP`）获得 412 全绿结果。
- 留存风险：①真实浏览器进程的端到端 WS 往返本卡只在 spike（ADR-0065）实证过，产品宿主的 launch/attach/reconnect 真机验证留 M2S17（本卡用录制负载 + 状态机单测保证协议正确性，不伪造真机证据）；②仅 Edge 158 单版本实证，Chrome/其他 Chromium 版本的 CDP 域漂移按 ADR-0065 留 ` /json/protocol` 运行期能力探测（后续卡），本卡不硬编码域存在性；③WS 帧分片/二进制/高频背压：I/O 任务对 Binary 帧 fail-closed 断连、Ping/Pong 交 tungstenite 自动处理，分片由 tungstenite 重组，但大消息背压阈值未做专门基准，留端到端卡按真实流量补；④`reqwest` 发现层复用既有依赖无新增，但未设独立连接超时配置（沿用 client 默认），如真机发现发现轮询超时不合理再在 S17 调 `DISCOVERY_TIMEOUT_MS`。
