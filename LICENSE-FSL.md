# Functional Source License, Version 1.1, MIT Future License (FSL-1.1-MIT)

> **适用范围声明（重要）**
>
> 截至当前里程碑（M1），本仓库**没有任何源码采用 FSL 许可**。Merak 的全部本地能力
> （对话、MCP、审计、保险库、timeline、computer-use 等，见
> [ADR-0002](docs/adr/0002-open-core-dual-licensing.md)）均按根目录 [LICENSE](LICENSE)
> 的 MIT 许可发布。
>
> 本文件是 open-core 双许可模型中 **FSL 轨道的占位与条款约定**：当 M2+ 的企业/协作特性
> （团队策略、集中审计、托管同步等）首次进入仓库时，对应模块目录将携带本许可全文，并在
> 其 `Cargo.toml` / `package.json` 的 `license` 字段与 SPDX 头中标注
> `Functional Source License 1.1 MIT`，与 MIT 核心明确区分。

## 关键条款（摘要，非法律文本）

- **延迟开源（time-delayed open source）**：FSL 模块在发布满 **两（2）年** 后自动转为
  MIT 许可，到期代码自然进入开源世界，无需另行授权。
- **许可期内的限制**：许可期内禁止将该软件用于**竞争性托管**（competing hosted use），
  即不得把 FSL 模块作为对外提供的同类托管服务运营。
- **非托管自由**：个人使用、自托管、内部部署、二次开发与分发（在不构成竞争性托管的
  前提下）均被允许，保障企业内嵌与社区审计/分叉的权利。
- **到期转换**：转换日之后，相关代码以 MIT 许可提供，条款与根目录 [LICENSE](LICENSE) 一致。
- **不采用 AGPL**：FSL 不触发 AGPL 式的网络使用条款，桌面应用与企业采购的许可边界清晰
  （ADR-0002 已记录该取舍）。

## 正式文本

FSL-1.1-MIT 的完整法律文本由 FSL 发布方维护，不在此凭记忆复刻以免产生法律歧义；
企业模块落地前应从官方来源核对并逐字纳入：

- FSL 官方站点：<https://fsl.software/>
- 参考实践：trycua/cua 的 MIT + FSL-1.1-MIT 双许可布局（ADR-0002 对标对象）

## 贡献者协议（CLA）预告

双许可要求所有外部贡献者签署 CLA，使维护方有权在 MIT 与 FSL 两条轨道上分发其贡献。
CLA bot 与 `CONTRIBUTING.md` 中的贡献授权条款须在首个 FSL 模块合入前（M2 之前）落地，
本里程碑先在 [CONTRIBUTING.md](CONTRIBUTING.md) 登记该前置条件。
