# ADR-0013：MCP server 配置入库与密钥注入——明文 env 与保险库键名分离

- 状态：Accepted（2026-11-17，E5S2 落地，7 个配置域单测 + 全量 51 测试绿）
- 相关：`src-tauri/src/core/mcp/`、`src-tauri/src/core/storage/migrations.rs`（schema v2）、`src-tauri/src/core/vault/`（ADR-0012）、E5S2/E5S3、`docs/setup.md`

## 背景

E5S2 要管理 stdio MCP server 的增删改查（command/args/env），且部分 env 是密钥（API token 等）。硬约束（brief 安全模型 + ADR-0012）：密钥不能明文进 SQLite、配置文件或日志。需要同时满足"配置可持久化、可检视"与"密钥只在平台凭据库"。

`with_tx/with_conn` 的闭包签名固定返回 `StorageResult`（见 ADR-0006），而配置域有自己的 `McpConfigError`，两类错误不能在存储闭包内混用。

## 决策

1. **schema v2 新增 `mcp_servers` 表**（追加迁移，不改 v1）：列 `id/display_name/command/args_json/env_json/secret_env_keys_json/created_at/updated_at`。`env_json` 只存非密文明文 env；`secret_env_keys_json` 只存需要保险库注入的**变量名数组**，数据库中永不出现密钥值。
2. **密钥值只进 SecretStore**：键约定 `mcp.<server_id>.env.<var>`（复用 ADR-0012）。写路径由 `McpConfigStore` 组合 `Db` + `dyn SecretStore` 完成：先开 SQLite 事务写配置，提交后再逐个写保险库；若写 vault 失败，主动 `delete` 回滚已入库配置，保持两侧一致。
3. **声明集与值集强一致校验**（`check_secret_keys`）：声明的每个 secret key 必须在提交的 `SecretEnvs` 里有值，提交了未声明的键也拒绝；`resolved_env` 启动子进程时从 vault 解析，任一密钥缺失即报 `Vault` 错，**不静默以空值启动**（避免鉴权类工具假成功）。
4. **更新做密钥集合差量同步**：新配置移除的 secret key 从保险库删除，新增的写入，同名覆盖；**删除 server 级联清理其全部 vault 密钥**，杜绝孤儿密钥。
5. **错误分层**：新增 `McpConfigError`（`invalid_config/not_found/storage_error/vault_error/serde_error` + 稳定错误码 `mcp.*`）。存储闭包只返回 `StorageError`——JSON 序列化一律在闭包外完成，业务判定（重复 id、affected==0 的 NotFound）也移到闭包外；`McpConfigError` 提供 `From<StorageError>`、`From<VaultError>`、`From<rusqlite::Error>`、`From<serde_json::Error>`。
6. **core 层纯 Rust、零 tauri/日志依赖**：`core::mcp` 不出现 `println/eprintln/tracing/log`（grep 固定该不变量），密钥值因此无日志泄漏面；时间源可注入（`with_clock`），测试用固定时钟与 `InMemorySecretStore`，不碰真实凭据库与文件系统时间。
7. **时间戳延续 f64 epoch ms**（REAL 列），与 ADR-0005/0006 的 specta bigint-forbidden 约束同源；id 为 TEXT。

## 后果

- 正面：配置可 SQL 检视而密钥零明文；7 个单测覆盖往返持久化、重复/非法拒绝、声明/值集合不匹配、更新差量增删、删除级联、缺失密钥报错、按 id 排序，并含"DB JSON 列不含密钥值"的负向断言；全量 51 lib 测试 + `clippy -D warnings` + `pnpm lint` 全绿。
- 代价/风险：`Db` 与 vault 是两个独立存储，无分布式事务，靠"先库后 vault + 失败补偿删除"维持一致，极端崩溃窗口（库已提交、vault 未写完且补偿也失败）理论上存在残留配置，`resolved_env` 会以显式 Vault 错暴露而非带病运行；M0 接受该边界，M1 若需更强保证可加启动期对账任务。
- 已知边界：本 Story 只交付配置与密钥注入能力，**尚未拉起真实子进程**（E5S3 经 rmcp `TokioChildProcess` 使用 `resolved_env` 的结果）；IPC 命令与前端设置 UI 在 E5S4 接线。
