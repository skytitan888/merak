# ADR-0003：computer-use 平台顺序 — Windows 首发

- 状态：Accepted（2026-11-16 产品负责人确认三决策之三）
- 相关：brief §7.4 与路线图、DESIGN.md OQ-5（已关闭）

## 背景

computer-use 有三条技术路线：像素坐标+截图（self-operating-computer 式，脆弱、已降温）、accessibility tree（UIA/AX/AT-SPI，2026 主流）、厂商系统 agent runtime（Win11 25H2 Orchestrator，生态未稳）。Merak 选择 accessibility 路线，需排定三平台顺序。

## 决策

1. **Windows 首发**：UIA（UI Automation）+ Windows Sandbox/AppContainer 隔离；目标用户（开发者/知识工作者）与海外付费市场 Windows 装机量最大；UIA 元数据最完整。
2. 二期 macOS：AX API（需引导用户授辅助功能权限，权限引导 UX 单列设计项）。
3. 三期 Linux：AT-SPI（桌面环境碎片化，最后做）。
4. 桌面壳（窗口/对话/MCP 等非 computer-use 能力）首发即三平台构建，本 ADR 只约束 computer-use 模块。

## 后果

- 正面：首发聚焦单一 accessibility 栈，沙箱原语（Windows Sandbox）成熟；与 P1 开发者 persona 的主力机匹配。
- 风险：Win 沙箱镜像分发体积可能冲击 ≤30MB 约束——沙箱能力设计为按需下载组件，不进基础安装包（brief F8 已按此写验收）。
- 安全基线跟随微软立场：宽权限 PC agent "fundamentally insecure"，故 Merak 默认 Strict 两档权限 + 四动作（付款/发信/删除/提交）硬暂停，任何档位不可关（E3S7 落地）。
