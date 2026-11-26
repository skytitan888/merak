# 贡献指南（Contributing to Merak）

感谢参与 Merak——一个本地优先（local-first）的桌面 AI agent 工作台。本文档说明仓库
约定、开发门禁与贡献授权。技术决策背景见 `docs/adr/`，里程碑范围见 `research/`。

## 许可与贡献授权

- 仓库核心（当前全部本地能力）以 **MIT** 许可发布，见根目录 [LICENSE](LICENSE)。
- 企业/协作特性（M2+）将采用 **FSL-1.1-MIT**，条款轨道见 [LICENSE-FSL.md](LICENSE-FSL.md)
  与 [ADR-0002](docs/adr/0002-open-core-dual-licensing.md)。
- 每个自有源文件必须携带 SPDX 许可头（`// SPDX-License-Identifier: MIT`）。
  提交前运行 `pnpm license:check`；缺头时 `pnpm license:fix` 自动补全。CI 会拦截缺头的新文件。
- **CLA 前置条件**：双许可要求维护方有权在 MIT/FSL 两条轨道分发外部贡献。CLA bot 将在
  首个 FSL 模块合入前（M2 之前）启用；在此之前提交 PR 即表示你同意以项目现有许可
  （当前 MIT）授权你的贡献，并在 CLA 流程上线后补签。

## 开发环境

- 工具链版本由 `rust-toolchain.toml`（stable + rustfmt/clippy）与 `package.json#engines`
  （Node ≥22.12、pnpm ≥10，仓库锚定 pnpm 12.14.0）固定。
- 安装依赖：`pnpm install --frozen-lockfile`。Rust 依赖走本地/缓存，离线零新依赖是硬纪律，
  引入新 crate 需在 PR 说明来源与许可。
- Windows 本机的 cargo/pnpm 封装脚本在 `.toolchain/`（MSVC/RC/TMP 重定向），CI 直接调用
  原生 cargo/pnpm，不依赖这些脚本。

## 门禁（提交前自检）

| 检查               | 命令                                            | 说明                     |
| ------------------ | ----------------------------------------------- | ------------------------ |
| 前端类型/lint/格式 | `pnpm lint:web`                                 | tsc + eslint + prettier  |
| 前端单测           | `pnpm test`                                     | Vitest + Testing Library |
| Rust 格式          | `cargo fmt --all -- --check`（在 `src-tauri/`） |                          |
| Rust 静态检查      | `cargo clippy --all-targets -- -D warnings`     | 警告即失败               |
| Rust 测试          | `cargo test --no-fail-fast`（在 `src-tauri/`）  | 缺密钥的 E2E 自动 skip   |
| 许可头             | `pnpm license:check`                            | 见上                     |

提交信息遵循 [Conventional Commits](https://www.conventionalcommits.org/)，由 commitlint
强制（`feat|fix|docs|refactor|test|chore|ci|perf|build|revert`，带 scope 如
`feat(session): ...`）。pre-commit 钩子（husky + lint-staged）会对暂存文件跑
prettier/eslint/cargo fmt，**不要用 `--no-verify` 绕过**。

## 代码约定

- Rust：`unsafe_code = "deny"`（workspace lints）；确需 unsafe 必须模块级最小开口
  （`#![allow(unsafe_code)]`）并逐块写 SAFETY 注释。specta 边界禁用 bigint，时间用 f64/
  数据库 REAL。错误类型走 `thiserror` + 稳定 `code()` 字符串，前端只依赖错误码不解析英文文案。
- 前端：遵守 react-hooks 严格规则（effect 体禁止同步 setState、渲染期禁读 ref、数组首项
  `?.`、非空用 `!` 不用 `as`）；可选属性在 `exactOptionalPropertyTypes` 下用条件展开，
  不传显式 `undefined`。
- 平台特定 API 一律 `cfg(target_os)` 隔离，非 Windows 提供失败关闭的 stub，保证三平台
  `cargo check` 一致。
- ADR：任何非平凡决策新增 `docs/adr/NNNN-*.md`（Accepted + 背景/决策/后果），并在
  `docs/setup.md` 追加落地章节。

## 提交流程

1. 从最新 `main` 切分支，一个 PR 聚焦一个 Story/问题。
2. 补齐测试与 ADR/setup 文档，跑通上表全部门禁。
3. 填写 PR 模板的变更摘要、测试证据与许可确认。
4. 评审通过后由维护者合并；当前仓库为私有仓，分支保护受 GitHub 套餐约束（见 setup 相关章节）。
