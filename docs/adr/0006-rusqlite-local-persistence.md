# ADR-0006：本地持久化用 rusqlite（bundled）+ rusqlite_migration，不引入 sqlx

- 状态：Accepted（2026-11-17，E3S3 spike 通过后落地）
- 相关：`src-tauri/src/core/storage/`、`src-tauri/src/core/config/`、E3S2/E3S3、`docs/setup.md`

## 背景

M0 需要两类本地持久化：① 结构化数据（会话、消息、审计事件、检查点）放本地数据库；② 应用配置放可人工检视的 JSON 文件（`core/config`，不在本 ADR 范围）。数据库是单用户桌面场景的本地单文件，没有并发服务器、没有远程连接。

候选两类（crates.io 实测，2026-11-17）：

- **rusqlite 0.41.1**（feature `bundled`，经 libsqlite3-sys 0.39.1 静态编入 SQLite）+ **rusqlite_migration 2.7.0**：同步 API，单连接配 `Mutex<Connection>` 即可满足桌面串行访问；无 async runtime、无 TLS 栈依赖，体积与编译面可控。
- **sqlx 0.9**：下载量高、编译期 SQL 校验（`query!` 宏）强，但依赖 async runtime 与 TLS 特性、编译重；其 `DATABASE_URL`/编译期宏模式面向远程数据库，对桌面本地库是过度设计，与 brief 风险表"sqlx 慎选 runtime 特性"的约束冲突。

版本兼容的硬约束：rusqlite 0.43.0（2026-11-15 发布，仅两天）已切到 libsqlite3-sys 0.40.0，而 rusqlite_migration 2.7.0（2026-11-10）依赖 `rusqlite ^0.41.0`（libsqlite3-sys 0.39.1）。同一依赖图里出现两个 `links = "sqlite3"` 的 crate 会被 cargo 拒绝（"only one package ... same links value"）。

## 决策

1. 数据库选 **rusqlite 0.41.1（bundled）+ rusqlite_migration 2.7.0**，不引入 sqlx，也不自写迁移框架（YAGNI）。版本在 `Cargo.toml` 用兼容范围锁定、以 `Cargo.lock` 精确钉死，升级走显式评审，不追当天发布的新版本。
2. `bundled` 静态编译 SQLite：不依赖用户机器上的系统 SQLite，Windows/macOS/Linux 行为一致；代价是首次构建编译一次 sqlite3.c（本机实测约 36s，增量构建零成本）。
3. 连接管理：`pub struct Db { conn: Mutex<Connection> }`，`Send + Sync` 可直接作 Tauri State 共享；`Db::open(path)` 与测试用 `open_in_memory()` 都先 `apply_pragmas` 再 `migrations().to_latest()`。
4. PRAGMA 基线：`foreign_keys = ON`（每个连接必开，否则 `ON DELETE CASCADE` 不生效）、`busy_timeout = 5000`、`journal_mode = WAL`（内存库不支持，错误显式忽略）、`synchronous = NORMAL`。
5. 访问入口收敛为两个：`with_conn(|&Connection|)` 单次访问、`with_tx(|&Transaction|)` 事务闭包（闭包 `Err` 自动 rollback、`Ok` 才 commit）。业务层不直接拿 `Connection`。
6. 迁移用 `rusqlite_migration`：`Migrations::new(vec![M::up(SCHEMA_V1)])`，内部靠 `PRAGMA user_version` 记账；schema v1 一次建 4 表（sessions/messages/audit_events/checkpoints）并带索引与外键。加 schema 只追加新迁移，不改历史迁移。
7. 类型约定与 IPC 对齐（见 ADR-0005 第 4 条）：时间戳列用 `REAL` 存 Unix epoch ms（与 IPC `f64` 同源，避免 64 位整数跨 JS 边界），所有 ID 用 `TEXT`。
8. 分层：`core::storage` / `core::config` 是纯 Rust，只 derive `serde`，不依赖 tauri/specta，可在无窗口环境单测；与 `ipc::types` 同形 DTO 的互转留给接线 Story，core 不感知传输层。

## 后果

- 正面：依赖面小、无 async 运行时、同步模型贴合桌面串行负载；静态编入 SQLite 消除环境差异；迁移有成熟库托管，schema 演进可审计；12 个单测（storage 5 + config 6 + ipc 绑定 1）覆盖迁移幂等、事务回滚、外键级联、配置原子写与默认安全值。
- 代价/风险：`bundled` 增加一次 C 编译时间；rusqlite 0.41 非最新（受 migration crate 约束停在 0.41.x），升级到 0.43 需等 rusqlite_migration 发布兼容版本后整体评审，不能单独抬 rusqlite。
- 配套工程：本机 360 主动防御会拦截 cargo 父进程链下 cl.exe 写系统 TEMP（D8050）与 tempfile 建目录，需经 `scripts/setup-temp-junction.ps1` 把 TEMP 重定向到仓库外 junction（见 `docs/setup.md` 踩坑 10–13）；脚本写工作区根 `.cargo/config.toml`（cargo 从进程 CWD 向上发现配置，`--manifest-path` 不改变发现起点，只有根配置覆盖所有调用入口），该文件已 gitignore，仅本机生效，CI(Linux) 不受影响。
