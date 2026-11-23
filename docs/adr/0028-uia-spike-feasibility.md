# 0028. UIA 驱动可行性 spike：技术路径成立，沙箱跨进程隔离与焦点约束记录在案

- 状态：Accepted
- 日期：2026-11-24
- 关联：[ADR-0003 计算机使用平台顺序 Windows 优先](./0003-computer-use-platform-order-windows-first.md)、M1 拆解 M1S24（UIA spike 前置门）/ M1S25（UIA 动作执行器）、商业 brief F8
- 载体：`src-tauri/examples/uia_spike.rs`（跨进程/沙箱调查）、`src-tauri/examples/uia_selftest.rs`（in-process 技术路径自测），均 `#![cfg(target_os = "windows")]`，非 Windows 平台置空，不进生产代码路径

## 背景

M1S24 是 E5（基础 computer-use）的限时可行性前置门，决定 F8 在 M1 做还是顺延 M2。需要回答：UI Automation 能否在 Windows 上①读目标窗口元素树②后台写入控件值③不抢占用户焦点。spike 在 DSH 沙箱（Job Object 隔离）内进行，调查中暴露出两个独立于 UIA 本身的环境/系统约束，必须与“UIA 技术是否可行”分开归因，否则会误判 go/no-go。

调查分两条互补路径：`uia_spike.rs` 对真实外部应用（Win11 记事本）做跨进程自动化，`uia_selftest.rs` 在本进程内自托管经典 Win32 EDIT 控件，把“UIA API/COM/ValuePattern 机制”与“沙箱跨进程隔离”两个变量干净分离。

## 决策

### 1. 结论：UIA 技术路径 GO，E5 留在 M1，但跨应用最终验收移到非沙箱真机

`uia_selftest.rs` 在 DSH 沙箱内、不依赖任何外部 GUI 应用、不提权的前提下，对本进程自托管窗口实测通过（退出码 0）：

- `CoCreateInstance(CUIAutomation)` + `ElementFromHandle` 成功，根元素名称可读；
- `FindAll(TreeScope_Subtree, TrueCondition)` 枚举到 8 个元素，含经典 `Edit(50004)` 控件；
- `GetCurrentPattern(UIA_ValuePatternId)` + `IUIAutomationValuePattern::SetValue` 后台写入标记串，`CurrentValue` 回读完全一致。

这证明生产 M1S25 依赖的 UIA 核心机制（COM 初始化、元素树读取、模式查询、ValuePattern 写入）在 windows 0.62.2 crate 上技术成立，不依赖 Store/XAML 或提权。E5 不因“UIA 不可用”顺延 M2。

### 2. DSH 沙箱 Job Object 隔离是跨进程调查受限的根因，记为环境前提而非 UIA 缺陷

实测证据链：

- `IsProcessInJob` 显示沙箱内 pwsh 自身及其所有子进程（含 cargo spawn 的测试 exe）均为 IN-JOB；沙箱内 `Get-Process explorer` 直接找不到 Job 外桌面进程。
- 进程完整性级（IL）排查否定了 UIPI 假设：pwsh、记事本、spike 同为 Medium（`S-1-16-8192`），跨进程 `PostMessage(WM_CLOSE)` 仍报 `0x80070005 拒绝访问`，故阻塞来自 Job 边界而非完整性级。
- 跨进程 attach 真实记事本时，`ElementFromHandle`/`FindAll`/`CurrentName` 全部成功，但子树仅返回 `Window(50032)` + `TitleBar(50037)` 两个非客户区元素，客户区 Edit/Document 不可见——Job 隔离下 UIA 能读窗口元数据，读不到跨进程 XAML 岛内容。

因此跨应用（记事本/浏览器）的完整元素树读取与后台写入验收，必须在非沙箱环境进行：GitHub Actions 的 `windows-latest` runner（M1S2/M1S3 已建 CI 矩阵）或用户桌面直跑。CI 不把这两个 example 纳入默认 `cargo test`，它们是手动 `cargo run --example` 的调查工具。

### 3. Win11 Store 记事本是 broker 多实例模型，生产定位不得依赖子进程 pid

`std::process::Command`（CreateProcess 语义）spawn 出的 pid 是无窗口启动器（`MainWindowHandle=0`），真实窗口挂在另一个常驻 broker 宿主进程上；App Execution Alias 还要求 Shell 激活（`ShellExecuteExW`），CreateProcess 路径确定性地不起窗口。生产 M1S25 统一：启动走 Shell 激活，定位按窗口标题/UIA 元素而非 spawn 返回的 pid。此教训已写入 `uia_spike.rs` 模块文档注释。

### 4. 经典 EDIT 的 ValuePattern::SetValue 会激活宿主窗口，“后台不抢焦”需 M1S25 显式缓解

`uia_selftest.rs` 的焦点归因实验（SetValue 前连续 3 次、间隔 100ms 采样前台句柄，期间恒定且均非本窗口）确定性显示：`SetValue` 一返回，前台窗口即变为目标宿主窗口。这是 UIA ValuePattern 对经典 EDIT 控件的系统行为，不是测试抖动。M1S25 的缓解选项（择一或组合，留待该 Story 定夺）：

- 写入前记录原前台 hwnd，写入后 `SetForegroundWindow` 还原（注意前台锁限制，可能需 AttachThreadInput）；
- 对消息型控件改用 `WM_SETTEXT` 等不触发激活的 Win32 消息路径；
- 对支持 `InvokePattern` 的控件优先 Invoke 而非 ValuePattern；
- 离屏/隐藏宿主窗口（本 spike 用坐标 -32000 使窗口物理不可见但保持 `WS_VISIBLE` 以留在 UIA 树内）。

### 5. spike 产物不进生产、不进默认测试门禁

两个 example 仅 `cargo run --example` 手动运行，各自 `#![allow(unsafe_code)]` 最小开口并对每条 unsafe 就近注释 SAFETY（workspace 默认 `deny(unsafe_code)`，纪律同 `ipc/hotkey.rs`）。它们不导出库符号、不被 `src-tauri/src` 引用、不跨 specta 边界。三平台 CI 的 `cargo check --all-targets` 仍绿，因为非 Windows 下整个文件被 cfg 置空。

## 后果

- 正面：F8 的 Windows UIA 路线获得沙箱内可重复的 GO 证据，M1S25 可直接基于 `IUIAutomation`/ValuePattern 动工，无需先做 VLM 截图兜底（VLM 仍是 M1S26 的既定第二路径，不取消）。
- 约束：跨应用真实窗口的内容树读取/后台写入/不抢焦，本沙箱给不了最终证据，M1S25 的验收脚本要能在 `windows-latest` runner 或真机运行，并把第 4 条焦点缓解作为显式验收项。
- 测试纪律：example 退出码语义——`uia_selftest` 读树+写入成立即退出 0（焦点约束作为 finding 文本报告而非失败），真正的 COM/构建错误才非零；避免把系统约束误报成技术失败。
- 待 M1S25 复核：现代 Chromium 系浏览器（WebView2/Edge）与 Store XAML 应用在非沙箱环境下的 UIA 可达性，可能与经典 Win32 EDIT 行为不同，需要各自的元素树 spike。
