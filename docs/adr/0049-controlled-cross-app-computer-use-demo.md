# ADR-0049：受控跨应用 computer-use 演示——平台无关编排 + in-process 可执行版（Top7#3）

- 状态：Accepted
- 日期：2026-11-26
- 关联：M1S28（卡 27764e59）、ADR-0028（UIA spike/沙箱边界）、ADR-0045（UIA 失败停机）、ADR-0048（沙箱策略/Job 探测）、ADR-0033（Rust timeline）、ADR-0029/0030（审批链）、商业 brief Top7 场景 #3
- 决策者：lead（按用户「把 M1 全部闭环」授权推进）

## 背景

M1 退出标准要求用 Top7 场景 #3（记事本→浏览器跨应用任务）证明 computer-use 可信：全程后台不抢焦、
高危动作过审批、动作前有检查点可回滚、过程可在 timeline/审计追溯，并产出 GUI 录屏。但 ADR-0028
已实证 DSH Job Object 沙箱内跨进程 UIA 内容树不可见（仅 Window/TitleBar）、跨进程消息被拒，
真机跨应用与录屏无法在当前会话完成。

M1S25 已交付平台无关的 `run_plan`/`UiaActionExecutor`/`ActionObserver`，M1S8 有强类型 timeline、
M1S14/M1S16 有审批与审计、M1S17 有检查点存储、M1S27 有沙箱策略。本 Story 的问题是：如何在不虚构
系统级证据的前提下，把这些端口串成一条可测试、可在真机复用的端到端演示链。

## 决策

1. **平台无关编排层 `computeruse::demo` 为主交付，Windows example 只做装配。** `DemoPlan`/
   `DemoStep`/`DemoReport`、`ApprovalDecider`、`CheckpointRecorder`、`DemoObserver` 与 `run_demo`
   全部不依赖 windows/tauri，三平台可确定性单测（6 例）；`examples/computeruse_demo.rs` 仅负责
   建 Win32 宿主窗口并把真实 `WindowsUiaExecutor` 接到这些端口，平台逻辑零分叉。
2. **`ActionObserver` 单端口桥接 timeline 与审计，不造新通道。** `DemoObserver` 在 start/success/
   failure 三时机复用 M1S8 `TimelineEmitter`（running→done/error 同 id/seq 的节点对）与 M1S14
   `AuditStore`（ask/pending→allow/ok 或 deny/error:稳定码）；审计/timeline 写入失败只
   `tracing::warn`，与 `McpHub` 旁路策略一致，不阻断演示。
3. **审批、检查点、沙箱三端口语义化、默认 fail-closed。** 硬暂停步骤只有 `ApprovalDecider=Allow`
   才放行（Ask/Deny 即 `ApprovalDenied` 停机）；`checkpoint_before` 步骤先记检查点；每步执行前过
   `SandboxPolicy::gate_actions`（M1 演示仅授 UiAutomation、零文件根）。任一环节拒绝即停，
   非 Completed 时把最后检查点 id 回填 `rollbackCheckpoint` 作为回滚兜底。真机分别接
   M1S14 `PolicyApprovalGate` 与 M1S17 `CheckpointStore`，端口签名不变。
4. **in-process 演示用单宿主双控件模拟两个应用，不假装跨进程。** 离屏 (-32000,-32000) +
   `SW_SHOWNOACTIVATE` 的宿主窗口内含 EDIT（模拟记事本，InputText+检查点）与 BUTTON（模拟浏览器，
   Invoke+审批），使一个 `for_window(hwnd)` 执行器子树命中两类逻辑控件；`DemoApp` 仅作元数据。
   真实跨 HWND/进程的路由与录屏明确移交非沙箱 Windows/CI，写入 `docs/demos/computer-use-scenario-3.md`
   的移交清单，不在沙箱内伪造系统证据。
5. **example 用临时文件库，不触测试专用 API。** `Db::open_in_memory` 是 `#[cfg(test)]` 门控，
   example 非测试 target 不可用；`TempDb` 在系统 temp 建一次性 sqlite（`Db::open` 公开 API），
   Drop 删目录，演示数据不污染真实应用目录。
6. **零新依赖、零 IPC/schema/bindings 变更。** 纯 core 模块 + 一个 example，windows features
   复用 M1S24/S25/S27 已启用集合；不新增 Tauri 命令，故 bindings.ts 与前端无改动、无前端门禁。

## 后果与边界

- 证据分层诚实：编排正确性（审批拒绝即停、失败停机、回滚点回填、timeline/审计落库）由 6 个
  三平台单测保证；真实 UIA 端到端由 `cargo run --example computeruse_demo` 在 Windows 实测
  （一次真实运行输出 `succeededSteps:2/2, stopReason:completed`，审计链 ask→allow 成对、
  检查点 cp-demo-0 登记）；真机跨应用与录屏仍是非沙箱/CI 的待办，本 Story 不宣称已完成。
- 新建 example exe 首次运行可能被安全软件即时扫描短暂锁定（os error 5，重试即恢复），与既有
  `uia_selftest.exe` 同环境可正常运行互为对照，非代码缺陷；该现象与历史 ring rlib 被破坏同源，
  记入 setup 踩坑。
- 边界：M1S26 VLM 截图兜底不在本 Story；不做物理键鼠（仅 UIA Invoke/ValuePattern 后台模式）；
  `MemoryCheckpointRecorder` 只登记 id 不做字节快照，真机回滚字节一致性由 M1S17 `CheckpointStore`
  在装配层保证；`DemoObserver` 的 session_id 固定为演示会话，真机接入时由调用方传入。
- 测试规模：cargo test --lib 239→245（demo 编排 6 例），example 额外提供可执行验证但不计入单测；
  clippy --all-targets（含 example）-D warnings 与 fmt 净。
