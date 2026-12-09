# ADR-0063：外部 agent 注册表——复用 MCP 仓储范式、vault 密钥边界与运行时可切换的 active 选择

- 状态：Accepted
- 日期：2026-12-09
- 关联：M2S3（外部 agent 注册表，卡 9d6b2715）、ADR-0062（ACP stdio 传输与 session 生命周期，本卡产出 `AgentLaunchSpec::from_registered` 适配）、ADR-0024（MCP stdio 传输）、ADR-0029（MCP 本地白名单，外置配置+校验思路）、MCP 配置仓储 `core/mcp/config.rs`（同构模板）

## 背景

M2S2 交付了 ACP 传输与 session 状态机，但其 `AgentLaunchSpec` 只接受调用方当场构造的启动参数，没有持久化来源。M2S3 要建立外部 CLI agent 的注册表：把每个外部 agent 的二进制路径、启动参数、工作目录、环境变量与其中的密钥项持久化，支持注册/更新/删除/列举/多实例与运行时切换，并把注册项映射成 M2S2 的 `AgentLaunchSpec`。约束：密钥不得进明文 SQLite、不得进日志与 `Debug`；运行时可替换当前 active agent 而不重启；三平台 `cargo check` 一致。本卡不含 M2S4 的权限桥、M2S5 的 timeline 映射、M2S6 的真机端到端。

仓库中已有一个高度同构的问题被解决过：MCP server 配置仓储 `core/mcp/config.rs`（`McpConfigStore`）同样持久化 command/args/env 且 env 含密钥。本卡的首要决策是复用而非另造一套。

## 决策

1. **仓储层与 MCP 配置同构，落到 `core/acp/`（而非传输层 `acp/`）。** 领域类型 `ExternalAgentConfig { id, display_name, command, args, cwd: Option<PathBuf>, env: BTreeMap<String,String>, secret_env_keys: Vec<String> }` 与 `McpServerConfig` 字段一一对应；`AgentRegistryStore { db: &Db, vault: &dyn SecretStore, now: Box<dyn Fn()->f64> }` 复刻 `new`/`with_clock`（后者 `#[cfg(test)]`，注入固定时钟测时间戳）、`create`/`update`/`delete`/`get`/`list`/`resolved_env` 的完整形态。放在 `core/acp/` 是因为它是持久化领域逻辑（依赖 Db/vault），与 `acp/` 的传输状态机分层；`core/mod.rs` 新增 `pub mod acp`。这样 MCP 侧已验证的事务边界、密钥补偿、排序、时钟可测性全部平移，评审面最小。

2. **密钥边界：只存非密 env 与密钥键名，值进 vault，键名空间 `acp.<agent_id>.env.<var>`。** 与 MCP 的 `mcp.<server_id>.env.<var>` 平行、前缀隔离。`check_secret_keys` 强制 `secret_env_keys` 与 `env` 中实际键集合一致（多报缺值、少报漏标都拒绝），保证"哪些是密钥"这一事实不漂移。`create` 先在事务外序列化 JSON，再在 `with_tx` 内查重+插入，事务提交后才 `write_secrets`；若 vault 写失败则回滚删除刚插入的行做补偿，不留半注册。`update` 先取旧配置，对比后把消失的密钥键从 vault 删除（回收）。`delete` 级联清理该 agent 的全部 vault 键。`resolved_env` 解析时若某声明密钥在 vault 缺失，返回错误而非静默填空值——fail-closed，杜绝带着空凭据启动 agent。

3. **密钥不入 `Debug`/日志/错误，靠边界保证而非字符串脱敏。** 仓储手写 `Debug`（`finish_non_exhaustive`），不打印 env 值；`vault_key` 只含 id 与变量名（非密）。不扩展 `logging::redact_secrets`：该函数只覆盖 `sk-` token 与 `Authorization: Bearer` 模式，任意 env 变量名无法穷举，正确做法是让密钥值根本不经过日志/DB 文本面（与 MCP 同纪律）。`AgentRegistryError` 的错误信息只带 id/键名，不带值。

4. **SQLite schema 升到 user_version 9：`external_agents` 主表 + 单行 `active_agent` 选择表。** 新增 `SCHEMA_V9`（迁移只追加、`M::up` 不可变，对齐既有迁移纪律）。`external_agents` 八列：`id` PK、`display_name`、`command`、`args_json`、可空 `cwd`、`env_json`、`secret_env_keys_json`、`created_at`/`updated_at`（REAL，f64 毫秒，对齐 rusqlite 不支持 u64 ToSql 的既定事实）；三个集合列用 JSON 文本存（SQLite 无数组类型），带 `DEFAULT '[]'`/`'{}'`。active 选择独立成单行表 `active_agent(id INTEGER PRIMARY KEY CHECK(id=1), agent_id TEXT REFERENCES external_agents(id) ON DELETE SET NULL)`，初始插入 `(1,NULL)`；`set_active` 用 UPSERT 且先 `get` 校验目标存在，`clear_active` 置 NULL，删除被选 agent 时外键 `ON DELETE SET NULL` 自动清空选择，杜绝悬挂引用。迁移测试与 `storage/mod.rs` 的 user_version 断言同步从 8 改到 9，表清单断言加新两表。

5. **rusqlite 不支持 `PathBuf` 的 `ToSql`/`FromSql`：`cwd` 以 `Option<String>` 过 SQL 边界。** 写入侧 `config.cwd.as_ref().map(|p| p.to_string_lossy().into_owned())` 得 `Option<String>` 再进 `params!`；读取侧 `row.get::<Option<String>>(4)?` 后 `.map(PathBuf::from)` 还原领域类型。领域模型仍保持 `Option<PathBuf>` 的强类型，仅在存储边界做字符串转换，错误经 `FromSqlConversionFailure` 归并。

6. **到传输层的映射放在适配器侧，core 不反向依赖 `acp/`。** 在 `acp/spec.rs` 加 `AgentLaunchSpec::from_registered(config: &ExternalAgentConfig, resolved_env: BTreeMap<String,String>) -> Self`，纯数据搬运（command/args/cwd/env + agent_id）。依赖方向保持 `acp`（传输）→ `core::acp`（领域）单向；调用方（后续 IPC/Story）先经仓储 `get` + `resolved_env` 拿到明文 env，再用此构造函数生成启动规格交给 M2S2 的 `TokioAcpHost`。

7. **错误模型独立于传输层：`AgentRegistryError` 用 `acp_config.*` 稳定码。** 变体 Invalid/NotFound/Storage/Vault/Serde，`code()` 产出 `acp_config.invalid_config`/`not_found`/`storage_error`/`vault_error`/`serde_error`，与 ADR-0062 的传输层 `acp.*` 码区分命名空间；`From` 覆盖 StorageError/rusqlite::Error/VaultError/serde_json::Error，重复 id 经 `map_storage_duplicate` 归一为可读错误。

## 后果

- M2S3 交付可持久化、可多实例、运行时可切换且密钥隔离的外部 agent 注册表，为 M2S4（权限桥）、M2S5（timeline）、M2S6（单 CLI 端到端门 M2-A）提供配置来源与 `AgentLaunchSpec` 构造路径。
- 新增 4 个源文件（`core/acp/{mod,config,error}.rs` + schema 迁移改动 + `acp/spec.rs` 适配），全部带 MIT SPDX 头，许可头门禁 211 文件通过；新增 10 个单测（config 8 + error 1 + spec 1），全量 Rust 测试 311 passed（基线 301，只增不减），clippy `--all-targets -D warnings` 净、`fmt --check` 净。
- vault 新增 `acp.*` 键名空间。现有启动对账 `vault/reconcile.rs` 只扫 `mcp.` 前缀，`acp.*` 键不被纳入也不会被误判为孤儿；是否把 acp 键纳入对账留待后续 Story，本卡不扩大范围（YAGNI），已在此记录该接缝。
- 风险留存：①本卡仅 core 仓储与传输适配，尚无 IPC 命令与设置 UI（注册/切换的用户操作面在后续 Story）；②`active_agent` 是全局单选，多 agent 并发编排（F11）所需的多活选择/连接池不在本卡；③真实 CLI 路径校验（存在性/可执行性）当前只做非空等结构性校验，真机启动验证归 M2S6。
