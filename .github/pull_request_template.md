# 变更摘要

<!-- 一句话说明本 PR 做了什么，关联 Story/issue（如 closes #123 / M1Sxx）。 -->

## 变更类型

- [ ] 新功能（feat）
- [ ] 缺陷修复（fix）
- [ ] 重构（refactor）
- [ ] 文档（docs）
- [ ] 测试 / CI（test / ci）
- [ ] 其他（chore/perf/build）

## 实现要点

<!-- 关键设计、契约变更（IPC 命令/事件、SQLite user_version、AppConfig schema）、ADR 编号。 -->

## 测试证据

- [ ] `pnpm lint:web` 通过
- [ ] `pnpm test` 通过（用例数： ）
- [ ] `cargo test --no-fail-fast` 通过（用例数： ）
- [ ] `cargo clippy --all-targets -- -D warnings` 与 `cargo fmt --all -- --check` 通过
- [ ] `pnpm license:check` 通过（新增源文件已带 SPDX 头）
- [ ] 手动/跨平台验证（注明环境；无法本地验证的沙箱/真机项说明移交给 CI 的依据）

## 许可确认

- [ ] 我同意本贡献按仓库现有许可（当前 MIT；企业模块轨道见 LICENSE-FSL.md / ADR-0002）授权，
      且知晓 CLA 流程将在 M2 前上线后补签。
- [ ] 新增第三方依赖的许可与 MIT 兼容，已在下面列明（名称 / 版本 / 许可）：

## 风险与回滚

<!-- 数据迁移、不可逆操作、配置默认值变化；回滚方式（检查点/备份/版本回退）。 -->
