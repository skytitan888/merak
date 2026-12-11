# ADR-0073：按 run 隔离的检查点/diff/独立回滚——独立 `run_checkpoints` 表、双条件归属兜底与旁路审计

- 状态：Accepted
- 日期：2026-12-11
- 关联：M2S11（run diff 审查与独立回滚，卡 767d88d7，E2 多 agent 看板关键路径）、ADR-0070（M2S8 per-agent linked worktree 分配，本卡操作的 run 工作树即其 `run_root/<run_id>`）、ADR-0037（M1S17 worktree 检查点字节一致回滚，本卡复用其 git CLI 协议与 manifest 对拍）、ADR-0038（M1S18 目录快照，本卡只复用 `CheckpointPayload`/manifest 类型不另造）、ADR-0040（M1S12 检查点 diff UI 与零 HTML 渲染纪律）、ADR-0071/0072（M2S9/S10 看板，本卡面板折叠挂进 AgentCard）、ADR-0054（零依赖扁平字典 i18n）

## 背景

M2S8 把每个并行 run 分配到独立 linked worktree（`run-worktrees/<run_id>`，分支 `merak-run-<id>`），M2S10 交付了看板 React UI。多 agent 并行下，用户需要在看板上对**单个 run** 做三件事：在动作前给该 run 打检查点、查看该 run 相对某检查点的 diff、把该 run 回滚到检查点而**绝不波及其他并行 run 的工作树**。M1 的检查点体系（ADR-0037 会话 worktree 检查点、ADR-0038 通用目录快照）以 `session_id` 为归属键，无法直接表达 run 维度；且 run 不是会话，没有 sessions 外键。硬约束：①回滚的隔离性必须在后端双条件兜底，不能只信前端传参；②字节一致的回滚保证（沿用 M1S17 manifest 对拍，不一致 fail-closed）；③diff 渲染零 HTML 注入面；④零新生产依赖、零新 SQLite 之外的存储；⑤审计动作但审计故障不得让主操作不可用。

## 决策

1. **新建独立 `run_checkpoints` 表（schema v10），不复用会话检查点表。** DDL：`run_checkpoints(id TEXT PRIMARY KEY, run_id TEXT NOT NULL, label TEXT NOT NULL, created_at REAL NOT NULL, payload TEXT NOT NULL)` + `idx_run_checkpoints_run(run_id, created_at)`。三条理由：①外键拓扑不同——run 不引用 sessions，会话表的 `session_id` 外键约束无法套用到 run；②生命周期/回收策略不同——run worktree 随 run 结束由 ADR-0070 allocator 回收，会话检查点随会话保留；③避免在会话表上加可空 `run_id` 形成 god table，让两类归属的查询与权限边界各自清晰。无 sessions 外键，归属完整性由应用层 `validate_session_id` 白名单 + 双条件 SQL 保证。当前 SQLite `user_version=10`，迁移只在 `migrations()` Vec 末尾追加，禁改既有项（ADR-0006 纪律）。

2. **`RunCheckpointStore` 复用 ADR-0037 的 git 协议与 `CheckpointPayload`，不重定义快照类型。** 新文件 `core/checkpoint/run_review.rs` 与会话检查点同模块（`mod run_review` + `pub use`），直接 `use super::{CheckpointPayload, CheckpointError, now_epoch_ms, validate_session_id}`。检查点仍是 `git add -A` → `write-tree` → 内联身份（`-c user.email=merak@local -c user.name=Merak`）`commit-tree` → `update-ref refs/merak/<id>` → 读 manifest 落 payload；diff 是 `add -A`→`write-tree`→`git diff <commit> <current_tree>`；回滚是 `reset --hard`→`clean -fd`→逐文件 `fs::read` 对拍 manifest，`byte_identical` 恒 true 才返回 Ok。id 前缀用 `rcp-{ms}-{seq}` 区别会话的 `cp-`，ref 仍在 `refs/merak/` 命名空间（固定引用防 gc，不依赖 HEAD）。

3. **run 隔离双条件兜底，缺失 worktree fail-closed。** 所有读/回滚 SQL 都带 `WHERE id=? AND run_id=?`：跨 run 用 A 的 run_id 取 B 的 checkpoint 直接 `checkpoint.not_found`，即使前端被篡改也无法越权操作别的 run。`run_workdir(run_id)` 先过 `validate_session_id`（非空、`ascii_alphanumeric||_||-`，挡 `../escape`、`a/b`、`a b` 等路径穿越，触盘前拦截返 Invalid）再 `run_root.join(run_id)`。`ensure_allocated` 只检查 `.git` 存在（linked worktree 的 `.git` 是文件不是目录，故用 `exists()` 非 `is_dir()`），**缺失即 NotFound，不擅自 `git init`**——worktree 生命周期归 ADR-0070 allocator，检查点存储不越权创建。

4. **IPC 四命令 + 旁路审计，错误统一稳定码 `checkpoint.*`。** `create_run_checkpoint`/`list_run_checkpoints`/`diff_run_checkpoint`/`rollback_run_checkpoint`（specta 导出，camelCase 线值）。列表只读不审计；create/diff/rollback 经自由 fn `record_run_checkpoint_audit` 落 `AuditEntry`（action `run_checkpoint.create|diff|rollback`，target `run:<run_id>`，decision 恒 Allow，checkpoint_id 入审计列）。审计仓储故障只 `tracing::warn!` 不回滚已成功的主操作——与隐私开关/热键命令同一旁路策略（可观测性不能让主操作不可用）。DTO 三型：`RunCheckpointSummary`（列表，无 payload）、`RunCheckpointDetail`（带 commit sha）、`RunRollbackResult`（`tracked_files:u32` + `byte_identical:bool`，usize 过 IPC 收窄 u32 满足 specta bigint-forbidden）。lib.rs 在 data_dir 下 `run-worktrees` 装配，与 allocator 共享同一 run_root 目录约定。

5. **前端折叠面板 + 以 runId 为键的 hook，未展开零 IPC。** `AgentCard` 内加 `useState(reviewOpen)`，只有展开才条件挂载 `RunReviewPanel`（其 `useRunReview(runId)` hook 才实例化、才发 IPC），看板首载不对每个 run 拉检查点。hook 状态/动作全部把 runId 透传到每条 IPC；切换 run 清空 diff 选择与 lastRollback 防串显；创建空 label 前端先拦截（不打 IPC），回滚走 Modal 二次确认且标题带 runId+label 防误操作别的 run。复用 M1S12 的纯函数 `parseUnifiedDiff`/`summarizeDiff`，diff 以 React 文本节点渲染（默认转义），不拼 HTML、不引 rehype-raw。i18n 新增 24 个 `board.review.*` 键，en/zh 双字典键集受编译期 `Record<EnMessageKey,string>` + 运行时 parity 测试约束。

6. **时间戳消费侧处理 specta 的 f64→`number|null` 映射，不手改 bindings。** Rust DTO 的 `created_at:f64` 经 specta 生成 `createdAt:number|null`（全仓 9 处 createdAt 一致：非 NaN 的 f64 可序列化为 null）。初版本地 `formatTs(ts:number)` 因此 tsc 报 TS2345；正确修法是删除重复本地函数、复用同目录 ADR-0072 的 `formatBoardTime(ts:number|null, locale)`（已处理 null/NaN 回空串），组件侧 `formatBoardTime(...) || '—'` 占位。bindings.ts 是 cargo test 自动重生产物，严禁手改（CI `bindings_export_is_representable` 防漂移）。

## 后果

- 后端新增 `core/checkpoint/run_review.rs`（8 单测：create+rollback 字节一致、diff 增删改、parallel_runs 隔离/跨 run NotFound、unknown/invalid/unallocated/空 label、持久化与创建序），改 `migrations.rs`（v10 + 三处 user_version 断言）、`checkpoint/mod.rs`（导出）、`ipc/types.rs`（3 DTO）、`ipc/commands.rs`（4 命令 + 审计 fn + 2 转换）、`lib.rs`（装配）。前端新增 `useRunReview.ts`/`RunReviewPanel.tsx`/`useRunReview.test.tsx`（5 例），改 `AgentCard.tsx`（折叠接线）、`board.css`（`mk-rr__` 命名空间，全 design token）、`en.ts`/`zh-CN.ts`（各 +24 键）、bindings.ts/index.ts（自动重生成）。零新生产依赖。
- 门禁全绿：Rust lib **386 passed**（基线 378 + 8，零回归）、clippy `--all-targets -D warnings` 净、fmt 净、license **231 文件**过；前端 vitest **147 passed/32 文件**（基线 142 + 5）、`lint:web`（tsc+eslint+prettier）净、`check-i18n-hardcode` 78 文件零命中、生产构建过、bundle 预算内（JS 总 gzip 171.01KB/360、主入口 gzip 116.64KB/160、markdown 34.38KB/96、CSS gzip 10.07KB/16）、Playwright E2E **11 passed** 无回归。
- 踩坑：①`formatTs` 重复实现且签名不收 null 触发 tsc，删本地函数复用 `formatBoardTime` 同时去重；②prettier 初跑报 RunReviewPanel 与既有 board-navigation.spec 两文件风格，`--write` 后净；③本卡增量编译未命中 360 扫描锁（复用已放行 exe），无 os error 5。
- 边界与留存：①面板的事件驱动数据仍走 mockTauri/单测验证，真实 run 检查点上板依赖后续 Story 把编排器接到 `BoardRegistry::apply_and_publish`（与 ADR-0072 同一留存项）；②`run_checkpoints` 无外键，run worktree 被 allocator 回收后其检查点行成为孤儿数据，回收级联清理留待 run 生命周期收口 Story（当前 allocator 只回收工作树目录）；③回滚只影响该 run 的工作树与索引，不强制清理未跟踪文件之外的外部状态，`clean -fd` 不删 `.gitignore` 内文件，与 ADR-0037 行为对齐。
