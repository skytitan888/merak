# ADR-0039：任务级审计链——按会话因果正序聚合与 JSONL 全链导出（M1S19，F10 补全）

- 状态：Accepted
- 日期：2026-11-25
- 关联：F10 全动作审计链、[ADR-0018](0018-audit-query-export.md)（审计查询与 JSONL 导出底座）、[ADR-0029](0029-approval-gate-hard-block.md)（Deny 拦截）、[ADR-0030](0030-approval-ipc-event-chain.md)（审批 IPC 事件链）、M1S19
- 范围：在 E3S5/M1 已落地的审计查询/导出之上，新增「一次任务（按会话归属）的完整动作链」视图与导出；Rust core + IPC + 设置中心「权限与安全」前端，无 schema 迁移、无新 DTO、无新依赖。

## 背景

E3S5（ADR-0018）交付了 `AuditStore::query`（动态过滤）与 `export_jsonl`，但它是面向**排查**的倒序视图（`ts DESC, id DESC`），且过滤维度是时间窗/动作前缀/会话的自由组合。F10 的可信承诺是「能还原一次任务从触发到收尾的全部动作」——这需要一个面向**任务**的因果正序聚合：固定按会话归属、按发生顺序排列，并把人工审批裁决与执行结果串在同一条链上。M1S19 要补齐这个视图，以及一个用户可操作的导出入口。

审计表 `audit_events` 在 M0 的 SCHEMA_V1 已含全部所需列（`ts`/`action`/`target`/`decision`/`result`/`session_id`/`checkpoint_id`），无需迁移。

## 决策

1. **新增 core 正序方法，不改写既有 `query`。** `AuditStore::task_chain(session_id, action: Option<&str>, limit)` 只返回 `session_id` 精确匹配的记录，固定 `ORDER BY ts ASC, id ASC`（`id` 作同毫秒次序的稳定 tiebreaker），与 `query` 的倒序语义并存、互不影响。`action` 仍是可选前缀（`substr(action,1,?)=?`，与既有同族匹配一致），传 `None` 取该会话全部动作。参数化绑定防注入，沿用 `with_conn` 单 `?` 错误归一。
2. **「审批人/结果」由既有字段承载，不臆造身份列。** 本应用是本地单用户模型，没有独立审批人身份表。一次工具调用在链上的人工裁决由 `decision`（`allow`/`ask`/`deny`；`ask`+`result=pending` 表示待决）表达，执行结果由 `result`（`ok`/`denied`/`error:<code>`/工具文本）表达，`checkpoint_id` 把审批/结果动作关联回同一次请求。这样「谁批的、批了什么、结果如何」在无新列的前提下完整可还原；多用户身份是未来云端协同的事，不在本地可信 MVP 范围。
3. **导出复用同一 JSONL 格式与 DTO，零新类型。** `export_task_chain_jsonl` 复用 `task_chain` 的正序结果，逐行 `serde_json::to_writer` + `\n`，与 ADR-0018 的 `export_jsonl` 同构。IPC 层不新增 DTO：链元素复用 `AuditEvent`、导出结果复用 `AuditExportResult { path, count }`，仅新增两个命令 `query_task_audit_chain` / `export_task_audit_jsonl`，specta 自动导出。
4. **导出路径沿用「前端传 path 字符串」模式，不引入 dialog 插件。** 离线零依赖纪律下不新增 `tauri-plugin-dialog`；前端用文本输入接收绝对路径，空路径在前后端各做一次校验（`audit.invalid_export_path` / `audit.invalid_session`），上限沿用 `limit > 1000` 的 `audit.limit_too_large`。
5. **前端落点是设置中心「权限与安全」层，从占位升级为真实视图。** 新建 `features/security/`：`useAuditChain`（会话列表 + 选中会话动作链 + 导出，首载/切换均异步 effect + cancelled，导出走独立 busy/error 不污染加载态）与 `SecuritySettingsView`（会话 `Select`、动作链 `ol` 时间正序、Badge 表义裁决色+文字双表义、路径输入+导出按钮、五态 loading/error/空/ready）。App 的 `SettingsRoute` 把 `security` 子路由从 `SettingsPlaceholder` 切到真实视图，`appearance`/`privacy` 仍占位。
6. **无 schema 迁移、无新 Cargo/npm 依赖。** `audit_events` 表结构不动（`user_version` 保持 5）；时间仍 f64、计数在 IPC 收窄为 u32（bigint-forbidden）。Rust 侧加 3 个单测（正序+会话隔离+全字段、前缀+limit+未知会话、JSONL 因果序 round-trip），前端加 3 个 hook 测试（默认选最近会话、切换重拉/空会话不打链查询、导出参数与空路径拦截）。

## 后果

- F10 的「一次任务全链可还原」在数据层与 UI 层同时闭环：设置中心可选任一会话查看因果正序动作链并导出 JSONL 归档，配合 ADR-0018 的通用过滤导出，形成「任务视角 + 排查视角」两条审计出口。E3 安全内核 6 张 Story（M1S14/S15/S16/S17/S18/S19）全部交付。
- 边界：链的完整性依赖上游每次敏感动作都落审计（M1S14 的 Deny 先落 `denied` 再返回、M1S16 透传真实决策已保证工具调用链）；非工具类、未接审计埋点的动作不会出现在链上，后续接入新能力时须同步补 `record_audit`。
- `task_chain` 当前不带时间窗参数（任务视角以会话为边界）；若未来需要在长会话内截取时间段，可再叠加 `AuditFilter` 风格的可选时间界，不破坏现有签名。
- 前端导出依赖用户手填绝对路径，体验弱于系统文件选择器；引入 dialog 插件的决策留待有明确离线缓存且通过依赖评审后另开 ADR。
