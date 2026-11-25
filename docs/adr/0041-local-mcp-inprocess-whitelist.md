# ADR-0041：本地 MCP server 的 in-process 白名单能力后端（M1S20 / F6）

- 状态：Accepted
- 日期：2026-11-25
- 关联：F6（本地 MCP server）、M1S20/M1S21、ADR-0011（rmcp 选型）、ADR-0013（MCP 配置）、ADR-0029（审批拦截）、ADR-0033（timeline）
- 拆解：research/merak-m1-breakdown.md E4

## 背景

F6 要求把本机能力（文件/应用/剪贴板等）以 MCP 暴露给 agent，并由白名单驱动最小权限。现有 MCP 子系统
（`src/mcp`）全部是 **client 侧**：`rmcp` 生产依赖只开 `client` + `transport-child-process`，
`ToolBackend`/`McpHub` 面向 stdio 子进程。要"本地 server"有两条路：

1. 真起一个 rmcp loopback 子进程：需把 rmcp `server` feature 提到生产依赖、新增一层进程与握手，
   与离线零依赖纪律冲突，且本地能力本就在同进程可直接调用，多一跳只增故障面。
2. in-process 后端：实现应用层 `ToolBackend`，用保留 server id 路由，复用全部既有链路。

## 决策

### 1. 否决 rmcp loopback，采用 in-process `LocalToolBackend`

`rmcp` 的 `server`/`macros`/`transport-async-rw` 保留在 dev-dependencies（内存双端测试用），生产不开。
新增 `mcp::local_backend::LocalToolBackend` 实现既有 `ToolBackend` trait；`McpHub` 按保留 server id
`merak-local` 分流：`list_tools`/`call_tool` 命中即走本地后端，其余仍走 stdio 重连层。本地调用与远程
调用**共用同一套审批门、审计双记录、timeline 节点、IPC 命令**，无旁路（`call_tool` 仅在"执行后端"
这一步分支）。

### 2. 白名单落独立表 `local_mcp_grants`（schema v6），空表全拒

新增迁移 `SCHEMA_V6`（`user_version` 5→6），表结构 `(tool TEXT, scope TEXT, created_at REAL,
PRIMARY KEY(tool,scope))`。复合主键使 `grant` 天然幂等（`ON CONFLICT DO UPDATE`）。默认空表：
任何本地能力调用在 `check_allowed` 处得到 `mcp.local.not_granted`，落实"最小权限默认开"。
该表与 M1S15 的 `AppConfig` JSON schema（trusted_tools）是两套独立机制：前者管本机文件系统能力的
路径授权，后者管 MCP 工具的"始终允许"，不合并。

### 3. 词法路径归一，不 canonicalize

`normalize_absolute` 只接受完全限定的绝对路径：拒绝相对路径、拒绝任何 `..` 段、压掉 `.` 段，
不触碰文件系统。`is_within` 用归一后的路径组件 `starts_with` 判 scope 包含（`C:\data` 不误纳
`C:\data2`）。刻意不 `canonicalize`：DSH 沙箱/junction 环境下解析物理路径会破坏逻辑隔离，
取舍与 `core::paths::is_repo` 一致；代价是符号链接跟随（见后果）。

### 4. 三个只读能力 + 读取上限，写/执行不做

`LOCAL_TOOL_CATALOG` 仅暴露 `read_directory`（一层条目）、`list_applications`（一层子目录）、
`read_text_file`（文本，默认 1 MiB、硬上限 4 MiB，超限 `truncated` 标志，非 UTF-8 lossy 转换）。
全部只读、全部 scope 受限；写文件/执行程序/剪贴板等能力不在 M1 范围，留待后续且须先过 M1S21
越权控制。每次调用现建 `LocalCapabilityStore` 读最新白名单，授权变更热生效无需重启。

### 5. 错误码与 IPC 复用，零新生产依赖

本地能力错误 `LocalCapabilityError` 带稳定码 `mcp.local.{invalid_argument,not_granted,io_error,
storage_error}`，经 `McpRuntimeError::Local` 透传到 `mcp_to_app_error`；白名单管理另开三个 IPC 命令
`list_local_grants`/`grant_local_capability`/`revoke_local_capability`（DTO `LocalGrantView`/
`LocalGrantInput`），用已 manage 的 `State<'_, Arc<Db>>` 内部构造短借用仓储，不新增 managed state。
整个 Story 不引入任何新 Cargo crate。

## 后果

- 正向：本地能力与远程 MCP 工具在审批/审计/timeline/UI 上行为一致，agent 无感知差异；白名单热加载、
  空表安全默认、纯 Rust core 可确定性单测（7 仓储测试 + 6 后端 tokio 测试）。
- 边界与递延：
  - 符号链接：`fs::read`/`read_dir` 跟随链接，词法 scope 拦不住"scope 内链接指向 scope 外"的读取；
    M1 接受此风险（只读、且授权目录由用户显式指定），M1S21 评估是否加链接解析护栏。
  - 白名单管理 UI 不在本 Story（IPC 已就绪），设置页入口随 M1S21 一并交付。
  - 仅定高一层目录列举；递归遍历、glob、写能力均不做。
  - `revoke` 复用配置域 `McpConfigError::NotFound`（码 `mcp.not_found`），不为此单造错误类型。
- 测试基线：lib 190→203（+13）；迁移 `user_version` 断言 5→6，旧库升级路径由 rusqlite_migration 覆盖。
