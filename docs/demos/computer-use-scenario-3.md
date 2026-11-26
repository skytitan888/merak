# 受控跨应用 computer-use 演示（Top7 场景 #3）

> 关联：M1S28（卡 27764e59）、ADR-0028（UIA spike）、ADR-0045（动作执行器）、ADR-0048（沙箱策略）、ADR-0049（本演示编排）。
> 状态：平台无关编排与 in-process 可执行演示已落地；真机跨应用与 GUI 录屏在非沙箱 Windows / CI 验收。

## 1. 演示目标

复刻商业 brief 的 Top7 场景 #3：**记事本 → 浏览器的跨应用任务**，要求全程后台不抢焦点、
高危动作经审批、动作前有检查点可回滚、过程进 timeline 与审计。M1 退出标准把它作为
computer-use 可信性的核心证据。

## 2. 分层与环境边界（为什么本沙箱不录真机）

DSH 作业在 Job Object 沙箱内运行。ADR-0028 已实证：沙箱内跨进程 UIA 只能看到外部窗口的
`Window/TitleBar`（50032/50037），看不到内容子树，`PostMessage` 也被拒（0x80070005）。
因此本 Story 沿用 M1S24/S25/S27 的分层范式，不虚构系统级证据：

| 层                      | 交付物                                                                     | 可验证性                                                            |
| ----------------------- | -------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| 平台无关编排            | `core::computeruse::demo`（计划/审批/检查点/沙箱/观察者端口 + `run_demo`） | 三平台确定性单测（6 例），不依赖窗口系统                            |
| Windows in-process 演示 | `examples/computeruse_demo.rs` 自托管 EDIT+BUTTON，真实 UIA 执行           | 本机 `cargo run --example computeruse_demo`，CI Windows runner 复跑 |
| 真机跨应用 + 录屏       | 独立记事本/浏览器进程、GUI 录屏入档 `docs/recordings/`                     | 显式移交非沙箱环境（见 §6）                                         |

in-process 演示把两个逻辑控件（`control_type=edit` 模拟记事本、`control_type=button`
模拟浏览器）放在同一离屏宿主窗口的 UIA 子树内，使单个 `WindowsUiaExecutor::for_window(hwnd)`
能同时命中两者；`DemoApp` 仅作元数据，不参与控件路由。

## 3. 五重安全保险如何串联

`run_demo` 对每个 `DemoStep` 按固定顺序执行，任一环节拒绝即停机、不再调用执行器：

1. **审批闸**：`requires_approval` 步骤经 `ApprovalDecider`，只有 `Allow` 放行，`Ask/Deny`
   一律 fail-closed（真机接 M1S14 的 `PolicyApprovalGate`/`IpcApprovalPrompter`）。
2. **检查点**：`checkpoint_before` 步骤经 `CheckpointRecorder` 登记（真机接 M1S17
   `CheckpointStore` 做 git worktree 字节快照）；演示用内存记录器。
3. **沙箱预闸**：`SandboxPolicy::gate_actions` 在执行器之前校验资源请求，M1 演示只申请
   `UiAutomation`、零文件根（最小权限）。
4. **执行**：复用 M1S25 `run_plan`，逐动作失败停机，无半完成动作。
5. **可观测**：`DemoObserver` 实现 `ActionObserver`，把 start/success/failure 桥到
   M1S8 `TimelineEmitter`（running→done/error 同 id/seq）与 M1S14 `AuditStore`
   （ask/pending→allow/ok 或 deny/error:稳定码）。写入失败只 `tracing::warn`，不阻断主流程。

非 `Completed` 结束时，报告的 `rollbackCheckpoint` 回填最后一个检查点 id 作为回滚兜底。

## 4. 本机运行步骤（Windows）

```powershell
# rc.exe 需在 PATH（tauri-winres/embed-resource 资源编译），用仓库 wrapper 即可：
.\.toolchain\cargo-e2e-rc.bat run --example computeruse_demo
```

期望输出（节选自一次真实运行）：

```text
== 检查点登记（内存） ==
  step[0] 在记事本后台写入任务要点 -> cp-demo-0
== 审计动作链（task_chain 正序） ==
  computer_use.action demo.action[0] decision=ask result=pending
  computer_use.action demo.action[0] decision=allow result=ok
  ...（两动作各一对 ask→allow）
== DemoReport ==
{ "succeededSteps": 2, "totalSteps": 2, "stopReason": "completed",
  "checkpoints": ["cp-demo-0"], "rollbackCheckpoint": null }
[ok] 演示计划完整执行（审批/检查点/沙箱/timeline/审计五保险均生效）
```

宿主窗口建在离屏坐标 (-32000,-32000) 并以 `SW_SHOWNOACTIVATE` 显示：子控件因 `WS_VISIBLE`
进入 UIA 可见子树，但物理上不在任何监视器、不抢前台焦点。临时 sqlite 库落系统 temp 目录，
进程退出由 `TempDb` 删除，不污染真实数据目录。

> 注：新建 exe 首次运行可能被安全软件即时扫描短暂锁定（os error 5），等待数秒重试即可；
> 这与代码正确性无关，既有 `uia_selftest.exe` 在同环境可正常运行可作对照。

## 5. 确定性单测覆盖

`core::computeruse::demo` 的 6 个测试用 `ScriptedExecutor`/`RecordingObserver`/内存 Db
在三平台跑，不依赖真实窗口：线值稳定、Top7 计划结构、全成功（timeline 4 事件 + 审计链
ask/allow + 1 检查点）、审批拒绝（执行器只调一次、回滚点回填）、动作失败（deny/error 审计 +
回滚）、观察者在无 timeline/审计注入时不 panic。

## 6. 真机录屏移交清单（非沙箱/CI）

1. 在普通 Windows 桌面（非 Job Object 受限会话）准备真实记事本与浏览器；
2. 把 `CheckpointRecorder` 换成 M1S17 `CheckpointStore`（接 git worktree 根）、
   `ApprovalDecider` 换成 M1S14 真实审批链；
3. 经多窗口 `WindowsUiaExecutor`（按目标 HWND 路由）跑同一 `DemoPlan::top7_scenario_3`；
4. 录屏归档到 `docs/recordings/`（命名沿用 `merak-computeruse-scenario3-<date>.mp4`），
   并在本文件追加录屏链接与后台不抢焦/审批弹窗/回滚的时间戳证据。
