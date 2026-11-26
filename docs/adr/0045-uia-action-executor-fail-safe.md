# ADR-0045：UIA 动作执行器与失败安全停机

- 状态：Accepted
- 日期：2026-11-26
- 关联：F8 基础 computer-use、ADR-0028（M1S24 UIA spike）、M1S25、M1S8（timeline）、M1S14（审批拦截）、E2S7（unsafe 最小开口纪律）

## 背景

ADR-0028 的 in-process 自测确认 UIA 读树（ElementFromHandle/FindAll）与
ValuePattern 后台写入在 DSH 沙箱内成立，并移交两个工程项：经典 EDIT 的
SetValue 会激活宿主窗口（需焦点缓解）、跨应用 Store/XAML 内容树在 Job Object
隔离下不可见（跨应用验收移非沙箱真机/CI）。本 Story 把 spike 验证代码产品化为
受控动作执行器，覆盖点击（Invoke）、文本输入（InputText）两类后台动作，
满足“任一动作失败即安全停机、不留半完成状态”，并预留 timeline/审计接缝。

## 决策

### 1. 平台无关核心与平台执行器分离，core 零 Win32 依赖

新增 `core::computeruse`：平台无关层定义 `ComputerAction`（Invoke/InputText 的
serde 标签枚举）、`ElementSelector`（name/control_type/automation_id 逻辑字段）、
`ActionOutcome`、`ComputerUseError`（稳定码 `computeruse.*`）、
`UiaActionExecutor` trait 与 `run_plan` 计划运行器；Windows 实现放 `win.rs`，
非 Windows 用 `stub.rs` 显式返回 `NotSupported` 失败关闭。三平台
`cargo check` 一致，纯逻辑测试不依赖窗口/COM。

### 2. 失败停机由 run_plan 机械保证，观察者端口承接副作用

`run_plan` 顺序执行动作，某动作返回 Err 立即返回且后续动作绝不调用执行器；
开始/成功/失败三时机经 `ActionObserver` 端口上报（默认 `NoopObserver`）。
这样已完成动作都有事件、失败点可定位，不存在“无记录的半完成”。timeline
（M1S8）与审计（M1S14 审批链）由 M1S28 集成层实现该端口接入，核心不反向依赖。

### 3. UIA 仅用后台模式，焦点缓解内聚在执行器

Invoke 走 InvokePattern、文本走 ValuePattern，均不合成物理鼠标键盘、不抢前台；
InputText 记录写入前后 `GetForegroundWindow`，若 SetValue 激活宿主则
best-effort `SetForegroundWindow` 还原（系统焦点规则可能拒绝，不影响已回读
验证的写入结果）。写入后强制 CurrentValue 回读比对，不一致按 Uia 错误失败
关闭，绝不假成功。

### 4. unsafe 最小开口 + 跨线程句柄包装

沿用 E2S7/M1S24 纪律：仅 `win.rs` 模块级 `#![allow(unsafe_code)]`，每个 unsafe
块就近 SAFETY 注释，不接收裸指针入参、不 panic。windows crate 的 HWND 含裸
指针不实现 Send，用 newtype `SendHwnd(isize)` 显式承载“窗口句柄可跨线程
传递”的事实（unsafe impl Send/Sync 各带 SAFETY），满足执行器 `Send + Sync`。

### 5. 测试确定性：纯逻辑全平台 + Windows in-process 集成串行

平台无关层用脚本化执行器/记录观察者单测 run_plan 的成功前缀与失败停机；
Windows 集成测试复刻 ADR-0028 的离屏自托管 EDIT/BUTTON 窗口验证真实
ValuePattern/InvokePattern。UIA Client 的 STA 亲和使并行创建 CUIAutomation
间歇返回 E_FAIL，用进程内 `UIA_TEST_LOCK` 让集成测试串行（纯逻辑测试不持锁）；
固定窗口类重复注册按 ERROR_CLASS_ALREADY_EXISTS(1410) 复用而非断言失败。

## 后果

- 已交付：受控动作可执行、失败即停、错误码稳定、真实 UIA 读写有 in-process 证据。
- 边界（移交后续 Story）：M1S28 做跨应用演示（非沙箱/CI runner，接 observer
  落 timeline+审计、高危动作接 M1S14 审批）；M1S26 VLM 兜底无 UIA 树场景；
  物理键鼠合成、元素选择器的更丰富匹配（AutomationId 之外的关系查询）不在本卡。
- SendHwnd 的安全性依赖构造方保证句柄存活，集成层须管理宿主窗口生命周期。
