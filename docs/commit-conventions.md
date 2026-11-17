# 提交规范（Conventional Commits 1.0）

Husky `commit-msg` 钩子强制 commitlint 校验；`pre-commit` 钩子经 lint-staged 只检查暂存区文件。

## 格式

```
<type>(<optional scope>): <subject>

<optional body，解释 why 而不是 what>

<optional footer，BREAKING CHANGE / Refs>
```

- header ≤ 100 字符；body 单行 ≤ 200 字符。
- subject 用祈使句（"add …" 而非 "added …"），结尾不加句号。
- 中文内容允许，但 type 固定英文。

## type 白名单（与 commitlint.config.js 单一事实源）

| type     | 用途                                                          |
| -------- | ------------------------------------------------------------- |
| feat     | 新功能（对应 Story 验收点）                                   |
| fix      | 缺陷修复，body 建议附根因                                     |
| docs     | 仅文档变更（research/、docs/、DESIGN.md、ADR）                |
| style    | 格式调整，不改语义（prettier/rustfmt）                        |
| refactor | 重构，非 feat 非 fix                                          |
| perf     | 性能优化，附基线/复测数据                                     |
| test     | 测试增补或修正                                                |
| build    | 构建系统与依赖（Cargo.toml、pnpm、tauri.conf.json、图标资源） |
| ci       | GitHub Actions 等 CI 配置                                     |
| chore    | 不触及 src/ 与测试的杂项                                      |
| revert   | 回滚，footer 写被回滚 commit hash                             |

## 示例

```
feat(mcp): E5S3 tool invocation chain with approval gate
fix(tauri): replace app.platform() with std::env::consts (Tauri 2 has no platform())
docs(adr): record open-core dual licensing decision
```

## 本地校验命令

```bash
pnpm lint          # 全量门禁（CI 同一条命令）
pnpm lint:web      # tsc + eslint + prettier check
pnpm lint:rust     # cargo fmt check + clippy -D warnings
```
