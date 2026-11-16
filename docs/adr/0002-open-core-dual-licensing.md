# ADR-0002：open-core 双许可（MIT + FSL）

- 状态：Accepted（2026-11-16，写入 brief §8 定价与许可）
- 对标：trycua/cua 的 MIT + FSL-1.1-MIT 双许可实践
- 相关：`research/merak-commercial-project-brief.md` §8、竞品报告许可趋势（AGPL/FSL 抬头）

## 背景

纯 MIT 允许云厂商白嫖分叉，纯 AGPL 吓退企业内嵌与商业客户。Merak 需要同时维持开源社区信任、企业采购合规与 SaaS 自营收入。

## 决策

- 核心（M0/M1 全部本地能力：对话、MCP、审计、保险库、timeline）：**MIT**。
- 企业/协作特性（团队策略、集中审计、托管同步等 M2+ 模块）：**FSL-1.1-MIT**——延迟两年自动转 MIT，期间禁止竞争性托管，到期代码自然开源。
- 定价四档：Community 免费 / Pro $18 月 / Team 按 seat / Enterprise 定制。
- 不采用 AGPL：其网络触发条款对桌面应用边界模糊，企业法务阻力大。

## 后果

- 正面：社区可审计、可分叉；FSL 延迟开放平衡变现与开源承诺；企业拿到明确许可文本。
- 风险：双许可要求所有外部贡献签 CLA（M2 前必须落地 CONTRIBUTING + CLA bot，列入风险登记册）；FSL 是较新许可，需在 README 专节解释。
- 仓库内每个 crate/package 的许可声明必须与本 ADR 一致，E1S3 加 license 检查。
