# ADR-0018：审计查询过滤、JSONL 导出与 core/IPC 审计接缝修复（E3S5）

- 状态：Accepted
- 日期：2026-11-22
- 关联：拆解文档 §3 E3S5（F10 数据底座）；ADR-0016（thiserror 错误派生，本 Story 给 AuditError 加 Io 变体）；E5S3 已落地的 AuditStore 写路径

## 背景

E5S3 已交付审计的**写路径**：`AuditStore` 把工具调用等敏感动作落 `audit_events` 表，并可选投影到
事件总线。E3S5 要补齐**读与导出**，验收（breakdown:86、:131-132）要求：

- `AuditEvent` 结构（ts/action/target/decision/result/session_id/checkpoint_id）已存在；
- 新增带过滤的查询 `query_audit_events`（按时间/动作/session）与 JSONL 导出 `export_audit_jsonl`（F10 底座）。

勘察发现三个真实缺口：

1. `query_audit_events` 是返回空 `Vec` 的 stub，完全没接 `AuditStore`；
2. `export_audit_jsonl` 命令不存在、未注册；
3. **桥接 serde 缺陷（潜伏 bug）**：core 投影到总线的是 snake_case 的领域 `AuditRecord`（`action` 为
   自由字符串），而 `emit_domain_event` 直接 `serde_json::from_str::<AuditEvent>`（IPC 型，camelCase +
   `AuditAction` 枚举）。字段名与 action 类型双重不匹配，导致**每一条实时审计事件都反序列化失败、静默落
   warn 分支被丢弃**，前端 audit:event 频道实际上从未收到过数据。

## 决策

### 1. 过滤模型放 core（`AuditFilter`），IPC 只放镜像 DTO（`AuditQueryFilter`）

core 定义 `AuditFilter{since_ms,until_ms,action,session_id}`（全 `Option`，全 None 退化全量），与存储层
同构、可单测；IPC 层 `AuditQueryFilter` 是 camelCase 镜像，经一个 `audit_filter_to_domain` 转换函数
归并（空白字符串归一为 None）。core 不引入 specta/tauri 类型，保持纯 Rust 边界纪律（与 ADR-0015 会话
模块一致）。`f64` 时间字段决定该结构只能 derive `PartialEq` 不能 derive `Eq`。

### 2. action 用「前缀匹配」而非枚举下推

库里 `action` 是自由字符串：MCP 写 `tool_call`、`tool_call.approval`、`tool_call.result` 同族线值，
而 IPC `AuditAction` 枚举只有 8 个分类、没有后缀变体。查询侧在 SQL 用
`substr(action,1,?)=?` 做前缀匹配，传 `Some("tool_call")` 一次覆盖整个工具调用族——**不把传输层枚举
漏进 core**，也无需为同族线值扩枚举。参数化绑定（`params_from_iter`），不拼字符串，杜绝注入。

### 3. 导出在 core 落盘，IPC 只传路径并回传 `{path,count}`

`AuditStore::export_jsonl(filter,limit,path)` 复用同一 `query`，用 `BufWriter` 逐行
`serde_json::to_writer` + `\n`（标准 JSONL），返回写入行数。文件 IO 失败经新增的
`AuditError::Io(#[from] std::io::Error)` 显式上抛、不静默吞掉（审计是安全底座）。IPC 命令
`export_audit_jsonl` 只负责路径非空校验与返回 `AuditExportResult{path,count}`，路径由前端选择、
core 不内置目录策略。

### 4. 修复桥接：core 形态反序列化 + 唯一转换函数，而非让 core 迎合传输格式

桥接处改为先 `from_str::<AuditRecord>`（core snake_case 型），再经
`domain_audit_record_to_dto` 转成 IPC `AuditEvent` 后 emit。保持 core 纯净（不认识 camelCase/
specta），把两种形态的唯一接缝收敛在 IPC 层的转换函数里。同一转换函数同时服务查询命令与实时事件，
避免两条映射路径漂移。

### 5. action String→枚举的接缝规则：前缀归并 + 保守兜底

`domain_action_to_dto`：先 `tool_call*` 前缀统一归 `ToolCall`；其余精确匹配 8 个枚举线值
（`send_message` 与 `message_send` 同归 `MessageSend`）；**无法识别的保守归 `MessageSend` 而不丢事件**，
细节仍由 `target`/`result` 承载。`PolicyDecision` 三态用显式 match，新增变体编译期即暴露。

### 6. 审计错误码在 IPC 层按变体归并

`AuditError` 沿用 ADR-0016 的 thiserror 派生但不带 `code()` 方法（与 SessionError 不同），由 IPC 层
`audit_to_app_error` 按变体映射稳定码：`audit.storage_error` / `audit.serde_error` /
`audit.export_io_error`；另在命令内保留 `audit.limit_too_large`（limit>1000）与新增
`audit.invalid_export_path`。

## 后果

- 正面：实时审计事件桥接 bug 被根除（此前 audit:event 频道无数据）；查询/导出走同一过滤与映射路径；
  core 层 13 个单测覆盖过滤四象限、前缀匹配、limit、JSONL 行数与内容，不依赖 Tauri 运行时。
- 边界/递延：
  - action 未知值兜底为 `message_send` 是「不丢事件」的取舍，若未来需要严格分类应扩 IPC 枚举并在转换处显式拒绝；
  - JSONL 导出是全量受控快照（受 limit≤1000 约束），不是增量/流式导出，大批量分页留后续；
  - 前端目前只拿到强类型命令与 DTO（bindings 已含 `queryAuditEvents`/`exportAuditJsonl`），审计查看 UI 不在本 Story；
  - 导出路径的写权限/目录选择器由前端与 Tauri dialog 在后续 Story 接，本 Story 只校验非空。
- 验证：`cargo test --no-fail-fast` = lib **125**（新增 6 个 audit query/export 测试，audit 模块共 13）
  - mcp E2E 4 + rmcp 1 + provider smoke 2 = **132 passed / 0 failed**；`clippy --all-targets -D warnings` 净、
    `cargo fmt --check` 净、`pnpm lint:web` 净；debug 构建自动重导出 bindings.ts，新命令签名与两个 DTO 入绑定。
