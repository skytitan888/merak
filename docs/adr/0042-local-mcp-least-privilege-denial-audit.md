# ADR-0042：本地 MCP 越权控制、最小权限默认与拒绝审计

- 状态：Accepted
- 日期：2026-11-25
- 关联：[ADR-0041](0041-local-mcp-inprocess-whitelist.md)（in-process 本地 MCP 白名单）、[ADR-0029](0029-approval-gate-hard-block.md)（审批拦截器拒绝风格）、M1S21、F6
- 范围：本地 MCP server（`merak-local`）的越权拦截加固。不新增 IPC 命令、不迁移 schema、不改前端。

## 背景

ADR-0041 落地了「空表全拒 + 白名单 scope 包含」的词法闸门，但留下两条安全债务：

1. 白名单判定只做**词法**路径包含，`scope` 内的符号链接/junction 若指向 scope 外，词法层看不见这种逃逸。
2. 越权拒绝只返回 `mcp.local.not_granted` 错误，**不落审计**——无法事后回答「谁、对哪个对象、因何被拒」。M1S21 卡面要求白名单外访问「拒绝并写审计（含主体/对象/拒绝原因），默认配置无宽授权」，且判定风格与 M1S14 审批拦截器一致（拒绝先落审计再零执行）。

## 决策

### 1. 双闸门：词法白名单 + 物理包含，失败关闭

保留 ADR-0041 的词法归一（`normalize_absolute`，不碰文件系统）作为第一闸门；新增 `is_physically_contained(target, scopes)` 作为第二闸门：对目标与每个已授权 scope 做 `canonicalize` 解析真实路径后再做目录包含判定，堵住 symlink/junction 逃逸。任一侧 `canonicalize` 失败（路径尚不存在/沙箱禁解析）一律返回 `false`——**失败关闭**，宁可拒绝也不绕过物理校验。两层都通过才放行，任一拒绝都走同一条 `NotGranted` 错误路径。

### 2. 拒绝点就地审计，审计缺失不放宽裁决

`LocalToolBackend` 增加可选 `AuditStore`（`with_audit` builder 注入，`new()` 不带审计句柄以保既有测试零回归）。`authorize` 在两个闸门的每个拒绝点调用 `record_denial`：写一条 `action="local_capability.denied"`、`decision=Deny` 的审计，`target="merak-local.<tool>@<原始路径>"` 同时承载主体（内置本地 server）与对象（工具+原始路径），`result="error:mcp.local.not_granted"` 承载稳定拒绝码。审计写入失败只 `tracing::warn`，裁决恒为拒绝——**无审计句柄或审计写失败都不会让调用通过**，与 M1S14「失败关闭」语义一致。拒绝审计 id 用进程内 `AtomicU64` 序列号（`local-deny-N`）防主键冲突。

### 3. 最小权限默认可测、无宽授权

默认空 `local_mcp_grants` 表即「无任何能力」，由单测固定：未授权调用返回 `mcp.local.not_granted` 且（挂审计时）产出 Deny 记录；授权按 `(tool, scope)` 二元组隔离，不跨工具、不跨 scope。不引入任何默认授权或通配 scope。

### 4. 拒绝审计与工具调用审计是两条独立记录

`McpHub::call_tool` 仍对所有工具（含本地）写 `tool_call.approval`/`tool_call.result` 审计（携带会话上下文）；本地后端在**进入 hub 执行后端之前**的白名单拒绝点另写 `local_capability.denied`（不带会话，因本地能力调用本身不归属会话）。两者各司其职、可分别查询，复刻 M1S14「审批态 + 结果态」双记录风格，不合并字段。

### 5. 零新依赖、零 schema/IPC 变更

物理护栏只用标准库 `Path::canonicalize`，审计复用现有 `AuditStore`/`AuditEntry`/`PolicyDecision::Deny`，不新增表、不新增 IPC 命令、不重生成 bindings、不引入前端改动。

## 后果

- 正向：symlink/junction 逃逸在执行前被物理闸门拦截并留痕；默认安装零宽授权；越权事件可经既有审计查询/JSONL 导出（E3S5、M1S19）追溯，拒绝原因是稳定码而非易变文案。
- 边界/取舍：
  - 物理护栏依赖路径真实存在；对「先授权尚不存在的目录、后创建」的场景，创建前的调用会因 `canonicalize` 失败被拒（目录一旦建立即恢复），这是失败关闭的有意代价。
  - 词法层刻意不 `canonicalize`（沙箱/junction 下逻辑路径隔离，见 ADR-0041），物理层是其补充而非替代；两层语义不同、缺一不可。
  - 拒绝审计 `session_id=None`：本地能力不携带会话归属；若未来本地工具纳入会话编排，再评估是否透传会话 id。
  - 白名单管理 UI 仍递延（ADR-0041 已记），当前经 IPC `grant/revoke_local_capability` 管理。
  - 物理逃逸的端到端 symlink 用例用 `#[cfg(unix)]` 门控（Windows junction 需特权创建，留真机/CI 补充），Windows 侧由真实目录正例 + 失败关闭用例覆盖。
