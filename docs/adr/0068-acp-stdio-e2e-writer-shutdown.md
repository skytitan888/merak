# ADR-0068：ACP stdio 端到端门 M2-A——脚本化假 agent 真实子进程链路、写任务 oneshot 收口与失败关闭

- 状态：Accepted
- 日期：2026-12-10
- 关联：M2S6（门 M2-A 单 CLI 端到端，卡 26efc057）、ADR-0062（ACP stdio 传输与 session 生命周期，本卡修复其写任务关闭缺陷）、ADR-0064（ACP 审批桥，端到端验证其失败关闭路径）、ADR-0067（ACP sessionUpdate→timeline 桥接器，端到端验证其投影与 upsert）、ADR-0045（UIA 动作执行器 fail-safe，同属真实进程演示范式）、ADR-0025（测试底座，仓外临时目录与离线夹具纪律）

## 背景

M2S2/S4/S5 分别用内存传输与录制协议样本离线验证了传输状态机、审批桥与 timeline 桥接器，但三块从未在**真实子进程 + 真实 stdio 字节流**上串起来跑过，也没有任何证据证明 `TokioAcpHost::shutdown` 能优雅回收外部 CLI。门 M2-A 要求在不依赖真实 goose/模型凭据的前提下，给出「对话→工具审批→时间线→优雅退出」的运行时验收证据。约束：①本机离线可跑、不联外网、不需要 API key；②保留真实进程/管道的证据强度，不能退回纯内存假传输；③首发 Windows，非 Windows 的桩平台不得虚构运行证据，三平台 `cargo check` 必须一致绿；④沿用项目零新增重依赖、夹具不进安装包的纪律。

落地过程中暴露一个决定性的产品缺陷：旧 `shutdown` 只 drop host 自己那份 `mpsc::Sender`，但写通道的 sender 在构造时被 clone 了两份（一份进 `ChannelTransport`，随读任务的 `Arc<Mutex<AcpSession>>` 长存活），导致通道永不关闭、写任务永久阻塞、`ChildStdin` 不 drop、子进程 stdin 永远收不到 EOF、`child.wait()` 无限挂起。此前的离线测试在到达 shutdown 前就 panic，靠 `kill_on_drop(true)` 兜底回收才掩盖了这一竞态。

## 决策

1. **夹具放 `src/bin/` 而非 `examples/`，用 `CARGO_BIN_EXE_<name>` 稳健定位。** 新建 `src-tauri/src/bin/acp_fake_agent.rs`：一个脚本化假 ACP agent，真实独立进程、真实 NDJSON 字节流，只用包内已有的 `serde_json` 手写信封，不链接 Tauri/lib、不依赖 SDK 的 async-std 传输（要验证的正是 Merak 自家 tokio 传输）。只有 `[[bin]]` 目标会在集成测试编译期暴露 `CARGO_BIN_EXE_acp_fake_agent`，`examples/` 既不被 `cargo test` 默认构建也没有等价路径变量。Tauri 打包只收主 bin，夹具不进安装包。非 Windows 编译为打印跳过提示的 no-op `main`，保三平台 `cargo check --all-targets` 一致。

2. **夹具按真实流式时序回演一条完整任务轨迹。** 收到 `session/prompt` 后，在写出该请求的 response 前先发四条通知：`tool_call`（硬暂停工具名 `delete_file`）、`plan`（两条结构化条目）、两片同 `messageId` 的 `agent_message_chunk`（验证分片聚合），再发一条带 id 的反向 `session/request_permission`（带 allow-once/reject-once 两选项），阻塞读到 Merak 回写的裁决后才回 prompt 的 result；stdin 读到 EOF（read_line 返 0）即退出码 0。`initialize` 回 `protocolVersion:1`+空能力，`session/new` 回固定 `sessionId fake-sess-001`，未知方法回 -32601 防对端等待，坏行容错 continue。

3. **写任务用 oneshot 显式收口，不依赖 mpsc 自然关闭（修复 shutdown 死锁）。** `TokioAcpHost` 增加 `writer_shutdown: Option<oneshot::Sender<()>>` 与 `writer_handle: Option<JoinHandle<()>>`；`spawn_writer` 改为 `tokio::select!` 两终止路径——`rx.recv()` 返 `None`（所有 sender 关闭的自然收口）或 shutdown oneshot 触发（优雅退出主路径，因为 transport 侧 clone 在 host 存活期间始终存在），任一触发退出即 drop `ChildStdin` 令子进程收 EOF。`shutdown(mut self)` 固定顺序：drop host 侧 `write_tx` → 发 oneshot（接收端已不在的 Err 幂等忽略）→ `writer_handle.await` 确认 stdin 已关 → 才 `child.wait()`，非零退出映射为 `Disconnected`。`kill_on_drop(true)` 保留为 drop 兜底。

4. **握手/会话同步点显式化，杜绝无限等待。** 新增 `wait_until_ready(timeout)` 与 `wait_for_session(timeout)` 两个有界轮询方法（10ms 步进、检查 `HandshakeState::Ready`/`session_id().is_some()`，断连立即失败关闭返 `Disconnected`，超时返 `AcpRuntimeError::Timeout`）。请求方法（`initialize`/`new_session`/`prompt`）只负责发，对端异步响应由后台读任务喂回状态机；调用方必须在进入下一协议阶段前过同步点，把「时序靠运气」变成「超时可观测」。

5. **时间线断言取同一逻辑 id 的最后节点（聚合终态），不用首个 find。** `AcpTimelineBridge` 对同 id 节点 upsert 多次（如 observation 两片各 emit 一次），EventBus 捕获的是全部发射历史；测试对 tool/plan/msg 三处统一用 `.iter().rev().find(|n| n.id == ...)` 取该 id 的最后节点，断言累积后的终态（两片中文聚合为 `任务完成`），避免 `find` 拿到只含首片的中间态。同时断言三逻辑节点全局 seq 排序去重后唯一单调，验证 seq 由 emitter 全局分配而非桥接器自立计数器。

6. **360 HIPS 父链拦截做成环境探针，优雅 skip 而非污染全绿。** 本机安全软件拦截「未签名测试 harness 派生未签名 exe」（CreateProcess 返 `拒绝访问 os error 5`），而可信父进程（pwsh）或派生已签名程序（node.exe）不受影响——这是开发机环境限制，非代码缺陷，CI 无 360 不复现。测试开头 `can_spawn_unsigned_child()` 用与生产一致的 piped stdin 实际 spawn 一次：成功则 kill 回收返 true，失败 eprintln 说明后返 false，测试体直接 return（对齐 MCP e2e「环境不满足即跳过」纪律）。判定环境问题的决定性反证：同一被锁 exe 用 .NET `ProcessStartInfo` 或 pwsh 直接 `&` 运行全部通过。

7. **非 Windows 桩逐方法对齐签名，用 cfg 翻转在本机验证。** `process_stub.rs` 补齐与 Windows 版完全同签名的 9 个实例方法（`is_disconnected`/`wait_until_ready`/`wait_for_session`/`initialize`/`new_session`/`load_session`/`prompt`/`drain_updates`/`shutdown`），方法体恒 `unreachable!`（spawn 恒 `NotSupported`，实例不可构造），各标 `#[allow(clippy::unused_async)]`。本机无 rustup/交叉 target，验证范式：临时对调 `acp/mod.rs` 的 `#[cfg(windows)]`/`#[cfg(not(windows))]` 强制本地编译 stub、排除 process_win 避符号冲突，`cargo check --lib` 通过后立即还原并用 `git diff --stat` 确认无残留。

## 后果

- 新增集成测试 `tests/acp_e2e_stdio.rs`（整体 `#![cfg(windows)]`）两个用例：`fake_agent_full_roundtrip_projects_timeline_and_fails_closed_permission` 跑通 spawn→initialize 握手→session/new→prompt→4 个 timeline 事件投影（tool/plan/observation 三类、分片聚合、全局 seq 唯一）→反向 `delete_file` 权限请求在 Strict+DenyAll 下失败关闭（`reject-once` 回包 + `tool_call.approval`(pending)/`tool_call.result`(denied) 双审计，target 带 `acp.` 前缀、session_id 正确）→stdin EOF 优雅退出；`missing_binary_fails_closed_with_spawn_error` 断言不存在的可执行文件失败关闭为稳定码 `acp.spawn_failed` 且带 agent_id，不 panic 不静默。
- 集成测试走真实文件库（`Db::open` 含全部迁移，集成测试无法用 `cfg(test)` 专属的 `open_in_memory`）与真实 EventBus 订阅捕获 timeline 事件；无公开收口信号的异步投影用有界轮询 `wait_for_nodes`（50ms×200=10s 上限，超时 panic 打印当前节点数，暴露真实卡点而非无限挂起）。
- 全量 Rust lib **349 passed**（基线持平，新 host 方法由集成测试覆盖，未增离线单测）、`tests/acp_e2e_stdio` **2 passed** 连跑 4 次无 flaky 无挂起；`clippy --all-targets -D warnings` 净（含修 `map(|id| id.clone())`→`.cloned()` 的 map_clone）、`cargo fmt --all --check` 净、license header 检查 **214 source files OK**。本卡纯 Rust，无前端/JS 改动。
- 修复了一个潜伏的生产级 shutdown 死锁：任何真实 ACP 子进程在旧实现下优雅关闭都会永久挂起（只能靠 drop 强杀），门 M2-A 的真机证据迫使该路径首次被真正执行并修复；oneshot + JoinHandle 的收口顺序成为后续 CDP/浏览器等所有 tokio 子进程托管的参照范式。
- 风险留存：①假 agent 是脚本化的理想对端，真实 goose 的协议变体（错误帧、通知乱序、长任务背压、重连）仍需后续 Story 在真机上补充；②observation 流期间恒 running、消息 done 判定仍未建模（沿 ADR-0067 留存）；③360 拦截使本机 `cargo test` 的独立 harness target 报 `never executed (os error 5)`，须绕过 cargo 直跑 exe 取证或依赖 CI，已在 setup §77 记录处置；④`wait_until_ready`/`wait_for_session` 的超时阈值（5s）按本机毫秒级时延设定，真机慢启动场景可能需要上层可配置。
