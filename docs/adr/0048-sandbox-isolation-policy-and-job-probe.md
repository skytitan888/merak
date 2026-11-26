# ADR-0048：沙箱衔接——进程内隔离策略层与只读 Job 可行性探测（F18 边界）

- 状态：Accepted
- 日期：2026-11-26
- 关联：M1S27（卡 ffbdf6bd）、ADR-0028（UIA spike/Job 隔离实证）、ADR-0045（UIA 失败停机）、ADR-0042（本地 MCP 最小权限）、商业 brief F18（完整沙箱编排留 M2）
- 决策者：lead（按用户「把 M1 全部闭环」授权推进）

## 背景

brief F18 要求高风险 computer-use 动作在隔离上下文执行、越界被系统级拦截，同时明确「不自造虚拟化」。M1S24 spike 已实证两件事：① DSH 自身用 Windows Job Object 把 agent 子进程收编，沙箱内跨进程 UIA 内容树不可见（环境边界，非技术缺陷）；② in-process UIA 读写机制成立。卡面要求「评估并落地 AppContainer 或 Windows Sandbox 的基础隔离边界，完整 F18 留 M2，本 Story 只做隔离边界与可行性」。

在 DSH Job Object 沙箱内无法真机创建 AppContainer/Windows Sandbox 进程（需要提权与 Job 嵌套，会被宿主策略拦）。因此本 Story 不假装完成 OS 编排，而是交付可在三平台确定性测试的**隔离策略内核** + 只读的环境可行性探测，把真机系统级拦截的验证移到非沙箱/CI。

## 决策

1. **平台无关纯逻辑策略层 `computeruse::sandbox` 为主交付。** `SandboxPolicy`（授予的 `ResourceKind` 集合 + 规范化文件系统根）、`ResourceRequest`、`IsolationLevel` 全部不依赖 windows/tauri，三平台可单测；OS 沙箱创建不进 M1 代码路径。
2. **默认拒绝（fail-closed）贯穿构造与运行。** `SandboxPolicy::strict` 只授 UIA 自动化、零文件根；未授予类别、缺路径、相对/`..` 越界、超出所有授权根的请求一律 `computeruse.sandbox_denied`；非法根让策略构造直接 `sandbox_unavailable`，不静默放行；故障注入测试证明零授权策略连主动作都拒绝。
3. **词法规范化，不 canonicalize。** `normalize_absolute` 拒相对路径与任何 `ParentDir`、压掉 `CurDir`，与 `core::mcp::local_capability`（M1S20/M1S21）取舍一致，规避 junction/沙箱下物理解析副作用；`is_within` 按路径组件判定，避免 `data` 误纳 `data2`。
4. **执行前预闸 `gate_actions` 先于执行器。** 整段 `ComputerAction` 计划逐拍映射资源请求并校验，首个越界动作即带下标返回，发生在任何 UIA 调用之前，与 ADR-0045 `run_plan` 的失败停机衔接且更早（无半动作）。
5. **Windows 只做只读 Job 探测，不创建内核对象。** `sandbox_win` 用 `IsProcessInJob(GetCurrentProcess, NULL)` 查询当前是否已在 Job（新增最小 feature `Win32_System_JobObjects`，零新 crate）；`probe_isolation_support` 据此报 JobObject/InProcess；`require_os_boundary` 在无真实边界时稳定返回 `sandbox_unavailable`，拒绝降级裸跑。非 Windows 由 `sandbox_stub` 提供同 API 表面保三平台编译。
6. **AppContainer/Windows Sandbox 显式标记为 M2。** `IsolationLevel` 保留 AppContainer/WindowsSandbox 枚举与 `has_os_boundary` 判定，但 M1 不实现创建、能力 SID、Job 限制位（UI 限制/剪贴板/网络/文件系统），`require_os_boundary` 是未来装配点。

## 后果与边界

- M1 的「系统级拦截」证据分两层：策略层拦截由 11 个纯逻辑/故障注入单测确定性证明；真实 OS 边界（Job 嵌套、AppContainer 拒绝越界文件/网络）只能在非沙箱 Windows 真机或 CI windows runner 验证，列入 M1S28/M2 验收，本 Story 不虚构该证据。
- 新增稳定错误码 `computeruse.sandbox_denied`/`computeruse.sandbox_unavailable`，前端可按码本地化；本 Story 无 IPC 命令、无 schema 迁移、无 bindings/前端变更（纯 core）。
- 零新 Cargo 依赖，仅给已在树的 windows 0.62.2 加一个 feature；unsafe 仅落在 `sandbox_win` 只读查询，模块级 `#![allow(unsafe_code)]` + 就近 SAFETY 注释，与 `win.rs` 同纪律。
- M2 接入点：在 `require_os_boundary` 处创建 Job/AppContainer 并把 `WindowsUiaExecutor` 放进受限进程；策略层 `SandboxPolicy` 可直接作为该容器能力清单（capability）的来源，无需重写授权逻辑。
- 测试规模：cargo test --lib 226→239（新增 sandbox 策略 8 + Windows 探测 3 + 非 Windows 桩 2 在对应平台 + error 码 2 扩展），clippy/fmt 净。
