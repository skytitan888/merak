# 0046 · 双许可治理与 SPDX 仓库治理

- 状态：Accepted
- 日期：2026-11-26
- 关联：ADR-0002（open-core 双许可）、ADR-0026（CI 流水线）、M1S29、F16（隐私徽章/合规）

## 背景

ADR-0002 确立 open-core 双许可：核心（M0/M1 全部本地能力）走 MIT，企业/协作特性
（M2+ 团队策略、集中审计、托管同步）走 FSL-1.1-MIT 延迟两年转 MIT，不用 AGPL，并要求
「每个 crate/package 许可声明一致」「外部贡献签 CLA」。M1 末要开源发布，但仓库当时没有
LICENSE 文件、没有贡献/Issue/PR 模板、没有 SPDX 头、没有依赖许可汇总，CI 也不拦截缺头文件。

## 决策

1. **双许可物料，FSL 仅占位不凭记忆复刻法律文本。** 根 `LICENSE` 放标准 MIT 全文（Merak
   contributors）；`LICENSE-FSL.md` 只写 FSL-1.1-MIT 轨道说明（2 年延迟转 MIT、禁竞争性
   托管、非托管自由、到期 MIT、不用 AGPL）与权威链接（fsl.software、trycua/cua）。当前
   仓库没有任何 FSL 代码，FSL 模块落地时才启用对应条款，避免现在凭记忆写法律全文产生歧义。
2. **SPDX 头用零依赖 Node 检查器，CI 强拦截。** `scripts/check-license-headers.mjs` 扫描
   `src-tauri/src`/`src`/`scripts` 的自有源（.rs/.ts/.tsx/.js/.mjs/.cjs），排除
   node_modules/target/dist/.toolchain/gen 与生成物 `bindings.ts`；缺头或缺 LICENSE 文件即
   exit 1，`--fix` 自动补 `// SPDX-License-Identifier: MIT`（shebang 插其后）。CI 在
   Windows full-gate 加 `pnpm license:check` 步骤，不引入第三方 license action。
3. **存量一次性补头，尊重 Rust 内层属性顺序。** 162 个自有源一次性补齐；Rust 的 `#![...]`
   内层属性必须位于 item 前，SPDX 是普通 `//` 注释放在属性之前合法（cargo check 验证）。
4. **依赖许可报告诚实标注，不臆造。** `scripts/gen-license-report.mjs` 离线解析 Cargo.lock
   与 pnpm store 的 package.json：前端按真实 license 字段统计（MIT/ISC/Apache/BSD 等，
   缺省 NOASSERTION）；Rust 因 Cargo.lock 不带 license 字段，547 个 crate 统一标
   NOASSERTION 并注明发布前用 `cargo deny`/crates.io 元数据复核——宁可留待复核也不凭记忆填。
5. **治理模板前置，CLA 为 M2 外部贡献门槛。** CONTRIBUTING.md 写清双许可轨道、SPDX 纪律、
   门禁表与 conventional commit；Issue 模板（bug/feat，blank_issues_enabled=false）与 PR
   模板（测试证据+许可确认+新依赖兼容勾选）就位。CLA bot 留到真正接受外部贡献（M2）前启用，
   现在内部贡献者按 CONTRIBUTING 的 MIT 授权声明即可，不提前引入第三方 CLA 服务。
6. **零新依赖。** 两个脚本均为 Node 内置模块 ESM，不进 package.json dependencies；CI 复用
   已装的 pnpm 环境。

## 后果

- 正向：开源发布的法律/治理物料齐全；任何缺 SPDX 头的新文件在本地 `pnpm license:check` 与
  CI 双重拦截；依赖许可有可重复生成的基线（rust 547 / js 401）。
- 边界/递延：
  - Rust crate 的具体 SPDX 仍是 NOASSERTION，`cargo deny` 接管线是发布前必做项（可挂 M1S4
    体积/依赖治理或独立合规任务）。
  - FSL 条款没有法律全文，FSL 特性启动时需补正式文本与 CLA bot。
  - 检查器按扩展名与目录约定工作，新增源码目录或语言时要更新 SCAN_ROOTS/INCLUDE_EXT。
  - 第三方依赖报告是生成产物，依赖升级后需重跑脚本刷新，不做自动 PR。
