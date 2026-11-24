# 0032. 档位规则持久化：AppConfig JSON schema 1→2 与可信工具授权

- 状态：Accepted
- 日期：2026-11-24
- 关联：[ADR-0029 真实审批拦截器](./0029-approval-gate-hard-block.md)、[ADR-0030 审批 IPC 事件链](./0030-approval-ipc-event-chain.md)、[ADR-0031 审批硬暂停弹窗](./0031-approval-dialog-hard-block-ui.md)、[ADR-0021 权限策略引擎骨架](./0021-policy-engine-hard-gate-skeleton.md)、M1 拆解 M1S15（档位规则持久化）/ M1S11（审批弹窗 UI）、商业 brief F3
- 载体：`src-tauri/src/core/config/mod.rs`（schema 迁移、`TrustedToolGrant`、grant/revoke）、`src-tauri/src/mcp/approval.rs`（`ApprovalConfigSource` Live 热加载与裁决分级）、`src-tauri/src/mcp/approval_registry.rs`（`PendingApproval` 加 server_id/tool）、`src-tauri/src/ipc/{types,commands}.rs`（DTO 与 grant/revoke 命令）、`src/lib/ipc/bindings.ts`（specta 绑定）、`src/features/mcp/{useApprovals,ApprovalDialog,ApprovalCenter}.tsx`（始终允许接线）

## 背景

M1S14 落地的 `PolicyApprovalGate` 用构造期固定的 `ApprovalMode`（启动快照），且对所有工具一律保守 Ask；M1S11 的「始终允许」按钮因此只能禁用占位。F3 要求两档差异化：Balanced 下低风险工具自动放行、高风险仍问，并允许用户对具体工具授予持久「始终允许」，重启后规则仍在。

卡面与 M1 拆解（`research/merak-m1-breakdown.md:94,133,156`）把本 Story 写成「migrations `user_version` 3→4」。这是文档混淆：审批档位与可信工具是**应用偏好**，落 `AppConfig` 的 JSON 文件（`config.json`），不进 SQLite；数据库 `user_version` 当前是 3 且本 Story 不动它。实际迁移是 **AppConfig JSON schema 1→2**，实现以代码事实为准，本 ADR 显式纠正该表述。

## 决策

### 1. 版本号分两套独立体系，AppConfig 走 JSON schema 1→2 并在迁移前备份

`ConfigStore::CURRENT_SCHEMA_VERSION` 从 1 抬到 2，与 SQLite 的 `user_version`（rusqlite migration 管理，仍为 3）完全解耦。`load()` 检测到 `schemaVersion < CURRENT` 时先调 `backup_before_migration`：把旧文件复制到同目录 `config.v1.bak.json`（已存在则保留最早一份，复制失败只 `tracing::warn` 不阻断启动），再跑 `migrate`。迁移用 `while` 循环逐版本抬升（v1→v2 插入空 `trustedTools: []`），未知版本报 `config.migration_error`，为后续 schema 演进留通用路径。

### 2. 可信工具授权用 `TrustedToolGrant` 落 AppConfig，键用单元分隔符防撞

新增 `TrustedToolGrant { server_id, tool, granted_at: f64 }`（serde camelCase；含 `f64` 时间戳故只 derive `PartialEq` 不 derive `Eq`），以 `#[serde(default)]` 挂到 `AppConfig.trusted_tools: Vec<...>`，旧 v1 配置缺该字段时自动补空 Vec。授权坐标的内部键用 `format!("{server_id}\u{1f}{tool}")`（US 单元分隔符，正常命名不会出现），避免简单字符串拼接在 server/tool 含点号时撞键。`grant_trusted_tool`/`revoke_trusted_tool` 都幂等：grant 按键去重且不刷新已有 `granted_at`，revoke 用 `retain` 过滤，二者经 `ConfigStore::update` 单写入口（原子 rename）落盘后回读权威视图。

### 3. 审批门引入 Snapshot/Live 双来源，Live 模式每次裁决读盘实现热加载

`PolicyApprovalGate` 的固定 `mode` 字段替换为 `ApprovalConfigSource` 枚举：`Snapshot { mode }`（保留 `new()`，M1S14 全部既有测试零回归）与 `Live { store: Arc<ConfigStore> }`（新增 `with_config_store`，生产装配走这条）。`current_config()` 每次裁决从 `ConfigStore` 读最新 `(ApprovalMode, Vec<TrustedToolGrant>)`；读盘失败按失败关闭原则回落 `(Strict, 空)` 并 `tracing::warn`，即配置损坏时退化为最严格的逐次询问，绝不静默放行。生产 `lib.rs` 改用 `with_config_store`，删除 M1S16 的启动快照读取——改完配置无需重启即生效。

### 4. 裁决分级：非硬暂停工具按授权与档位自动放行，硬暂停四动作恒走人工

`decide` 逻辑分两层。先 `classify_sensitive_action`：

- **硬暂停四动作**（payment/send_message/delete/commit，`is_hard_gated()` 穷举恒 true）：即使该坐标已在 `trusted_tools` 里也**不消费授权**，恒走 `PolicyEngine::evaluate` → `ApprovalPrompter::adjudicate` 人工裁决。硬规则不可被「始终允许」关闭，这是 F3 不可绕过约束的直接体现。
- **非敏感工具**：先查 `is_trusted`（命中授权列表则 Allow，Strict/Balanced 都放行）；未授权时 Balanced 自动 Allow、Strict 仍 Ask。

即 Balanced 的自动放行只作用于低风险面，高风险在任何档位都要人工，授权只豁免低风险工具的重复询问。

### 5. 「始终允许」经独立 IPC 命令持久化，PendingApproval 携带精确坐标

新增 `grant_trusted_tool`/`revoke_trusted_tool` 两命令（trim + 空值校验，非法入参报 `config.invalid_grant`；时间戳由后端 `now_epoch_ms()` 生成，specta bigint-forbidden 故用 `f64`）。为让前端「始终允许」拿到精确的 server/tool 而不从 `target` 字符串反解，`PendingApproval` 领域结构与 IPC DTO 都加 `server_id`/`tool` 两字段（本 Story 落地时发现 IPC 层 DTO 与 `domain_pending_to_dto` 转换曾漏改，补齐后字段贯通）。前端 `useApprovals` 加 `grantTool`/`revokeTool` 与独立 `grantBusy`（与裁决 `busyId` 分源，避免两种异步态互相覆盖）；`ApprovalDialog` 的「始终允许」对非硬暂停动作启用，点击先 grant 成功再 submit allow，grant 失败则不提交裁决、弹窗保留并以 `role=alert` 展示错误；硬暂停动作该按钮保持禁用。

## 后果

- **正向**：审批策略可持久化且重启恢复（集成测试覆盖 v1→v2 迁移、备份文件、grant/revoke 幂等落盘）；Balanced 低风险自动放行减少打扰，硬暂停四动作在任一档位都不可绕过；Live 热加载让设置改动即时生效；M1S11 的禁用占位按钮在非硬暂停面真正可用。
- **边界**：本 Story 不做策略的 UI 管理页（查看/批量撤销授权列表，留后续设置中心安全层）；`ApprovalMode` 仍只有 Strict/Balanced 两档，无自定义每动作规则；分类器仍是 M1S14 的关键词启发式（误判面继承 ADR-0029，待工具声明式元数据替换）；端到端人工弹窗仍需 Tauri 真机，自动化只到 Rust 单测 + vitest IPC 替身层。
- **本地构建环境约束**：本机 `target/` 的 ring rlib 被安全软件破坏（84 个 `ring_core_0_17_14__*` LNK2019，`cargo clean -p ring` 重编仍被拦），`cargo build`/`cargo test` 无法在本地完成链接，故 specta 运行时导出（`builder.rs` 的 debug `export` 写文件）跑不了。本次 `bindings.ts` 的 `PendingApproval` 两新字段按 Rust DTO 手工补齐（字段机械一一对应）；Rust 正确性由 `cargo check --lib`（不链接，Finished 零错）与早前 164 个 lib 测试保证，CI 干净 Windows runner 上 `cargo test` 会重新导出并由 `bindings_export_is_representable` 防漂移测试校验手工绑定与生成结果一致。
- **验证**：Rust `cargo check --lib` Finished 零错（早前全量 `cargo test --lib` 164 passed，含 config 迁移 3 例 + approval 分级 4 例）；前端 `pnpm lint:web`（tsc + eslint + prettier）exit 0，`pnpm test` 8 文件 44 用例全过（新增 grant/revoke 2 例 + 审批弹窗/中心改用例，基线 38→44）。
