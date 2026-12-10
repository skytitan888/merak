# ADR-0070：并行 run 的 per-agent git worktree 分配——linked worktree 隔离、git 为唯一事实源与启动对账回收

- 状态：Accepted
- 日期：2026-12-11
- 关联：M2S8（per-agent worktree 分配，卡 5d1e6d56，E2 多 agent 看板关键路径）、ADR-0037（M1S17 worktree 检查点字节一致回滚，本卡复用其 git CLI 纪律与 autocrlf/eol 决策）、ADR-0038（M1S18 通用目录快照，staging→rename 原子发布与启动对账范式参照）、ADR-0069（M2S7 并行编排器，本卡为其每个 run 提供文件系统隔离落点）、ADR-0050（M1S7 启动对账，孤儿资源回收纪律来源）

## 背景

M2S7 的并行编排器能把一个 goal fan-out 成 N 个 run 并发执行，但每个 run 会在工作目录里读写/改文件，若共用同一工作树，并发 run 的产物必然互相踩踏、无法独立审查与回滚。M2S8 要求为每个并行 run 分配**独立的 git 工作目录**：并发 run 的 worktree 字节级互不串，一个 run 的回滚只影响本 run；run id 经白名单校验防路径穿越；有磁盘增长的清理/回收策略，清理后无孤儿 worktree。约束：①沿用 M1S17 的 git CLI 纪律，不引入 git2、零新 Cargo 依赖；②M1S17 的会话 worktree 是每个会话各自 `git init` 的**独立仓库**，而多 agent 场景需要多个 run 共享**同一个 base 仓库**（同一项目的并行任务），二者语义不同，不能塞进 CheckpointStore；③core 层保持 tauri 无关，可在普通 `cargo test`（环境含 git）里端到端验证，不依赖真实 CLI agent 或模型凭据。

## 决策

1. **新建 `core/checkpoint/run_worktree.rs` 独立类型，不改造 CheckpointStore。** M1S17 的 `CheckpointStore` 管的是「每个会话一个独立 git 仓 + 固定引用检查点」，而本卡是「一个 base 仓的多棵 linked working tree」，git 拓扑、目录布局、生命周期都不同。新建 `RunWorktreeAllocator { base_repo, run_root, git_lock, live }`，与 CheckpointStore 并列、复用同模块的错误类型与 id 校验，避免把两种 worktree 语义耦进一个 god struct。

2. **用 `git worktree add -B` 建 linked worktree，分支与目录统一命名 `merak-run-<run_id>`。** 单命令 `git -C <base> worktree add -B merak-run-<id> <run_root>/<id>` 同时完成工作树创建与专属分支检出：`-B` 在分支已存在（崩溃重试残留）时重置到 base 当前 HEAD 而非报错，且新分支只在新 worktree 检出、不移动 base 的 HEAD。分支名即目录名即 run 标识，后续 list/回收都靠此前缀识别，无需额外映射表。每棵 worktree 是独立工作目录，run A 写的文件 run B 的目录里天然不存在（测试 `only_a.txt` 实证字节级隔离）。

3. **git 是 worktree 存活的唯一事实源，不建 SQLite 表、不做 schema 迁移（user_version 维持 9）。** worktree 是 OS/git 管理的资源而非需查询的历史记录，其真相在 `.git/worktrees/` 管理目录与 `git worktree list --porcelain` 里，再建一张表只会引入双写不一致。进程内仅维护一个 `Mutex<HashSet<String>>` 存活登记，用于同进程幂等去重与并发保护；进程重启登记清空，真相仍可从 git 重建。这与 M1S7「孤儿磁盘回收留启动对账」同一纪律，而非持久化一切。

4. **`reclaim_orphans` 启动对账：以 git 登记为准，只回收内存活表不认识的 run。** 解析 `git worktree list --porcelain`，仅认领 `run_root` 之内且分支带 `merak-run-` 前缀的条目（不碰主 worktree 与无关 worktree）；对每个不在当前 `live` 集合里的 run 调 `release` 回收，在 `live` 内的一律保留，绝不误删正在运行的 worktree。先克隆 `live` 再释放借用、由 `release` 内部重新取锁，避免跨调用持锁自死锁。这覆盖进程崩溃后磁盘残留 worktree 的清理，返回被回收 run id 供上层可观测。

5. **release 用 `worktree remove --force` + `branch -D` + `worktree prune` 三段式，全程幂等。** run 可能留未提交改动，故 `--force` 以 run 为单位整体丢弃（细粒度回滚是 M1S17/S11 检查点链的职责，不在本卡）；随后 `branch -D` 删专属分支，分支已不存在的错误降级为 `tracing::warn!` 不致命；再 `worktree prune` 清管理元数据。释放不存在的 run 直接成功（路径不存在则跳过 remove），使重复回收与崩溃重试安全。

6. **路径安全双闸：run id 白名单复用 + run_root 必须在 base 仓之外。** run id 直接复用 `validate_session_id`（非空 `[A-Za-z0-9_-]`），同一字符集即杜绝 `../`、空字节、绝对路径片段等穿越，错误码沿用 `checkpoint.invalid_request`，不新增校验函数（最小 diff）。构造时额外断言 `!run_root.starts_with(&base_repo)`，防止 linked worktree 嵌套进被 git 跟踪的树（会污染 base 状态）；非 UTF-8 路径 fail-closed 为 `CheckpointError::Invalid`。

7. **字节一致配置在 base 初始化时一次性强制，linked worktree 经 common config 继承。** `new` 发现 base 无 `.git` 时 `git init -b main` 并设 `core.autocrlf=false` + `core.eol=lf`（沿用 ADR-0037 决策，覆盖 Windows 全局 autocrlf=true）；linked worktree 共享仓库的 common config，无需逐棵重设。base 已含 `.git` 但 `rev-parse --is-inside-work-tree` 非 true（损坏/裸目录占位）时 fail-closed，不静默重建覆盖用户仓库。

8. **git CLI 全部走模块级自由函数 + 进程内 `git_lock` 串行化。** `run_git(workdir, args)` 照搬 CheckpointStore 的关联函数逻辑（spawn 失败→`Git("spawn git failed")`、非零退出→带首个子命令与 stderr.trim 的稳定错误），因 allocator 是独立类型故提为自由函数。`git_lock: Mutex<()>` 串行化同进程所有 `worktree add/remove`，避免并发 run 同时写 `.git/worktrees` 管理目录产生索引竞争；跨进程隔离由 git 自身的 lockfile 保证。

## 后果

- 新增 `src-tauri/src/core/checkpoint/run_worktree.rs`（约 420 行含测试），在 `checkpoint/mod.rs` 注册 `mod run_worktree` 并 `pub use {RunWorktree, RunWorktreeAllocator}`；不改任何既有表、不动 migrations（user_version 维持 9）、不改 CheckpointStore 公共接口。纯 Rust，零前端/JS 改动，零新 Cargo 依赖。
- 6 个离线单测全部基于 `tempfile` + 真实 git 子进程：`allocate_gives_each_run_isolated_worktree_and_branch`（两 run 目录/分支互异、`only_a.txt` 字节隔离实证、list 恰好两个）、`allocate_is_idempotent_for_same_run_id`（重复分配同路径同分支不重复 add）、`invalid_run_id_is_rejected_without_touching_disk`（空/`../`/`/`/空格/点号/emoji 六类非法 id 全 Invalid 且零磁盘副作用）、`release_removes_worktree_branch_and_is_idempotent`（目录移除、`merak-run-*` 分支删除、双释放 no-op）、`reclaim_orphans_keeps_live_and_reaps_unknown`（drop 模拟进程重启后，重认领 keep、只回收 orphan）、`run_root_inside_base_repo_is_rejected`（嵌套 run_root Invalid）。
- 全量 Rust lib **369 passed**（基线 363 + 本卡 6，零回归）；`clippy --all-targets -D warnings` 净；`cargo fmt --all --check` 净（4 处链式换行由 rustfmt 自动收敛）；license header **220 source files OK**（219 + 新文件）。
- 踩坑：①`RunWorktree` 含 `created_at: f64`，f64 不实现 `Eq`，只能 derive `PartialEq`（同 `DirectorySnapshotRecord` 既有范式，误加 Eq 编译报 E0277）；②license 脚本以仓根为工作目录解析根 LICENSE 文件，在 `src-tauri` 下跑会误报「required license file missing」，须在仓根执行（头检查本身通过）；③子模块测试可直接访问同文件私有字段 `alloc.base_repo`，无需为测试造 trait/访问器（初版多余的 `BaseDbg` trait 已删）。
- 边界与留存：①allocator 只负责 worktree 的分配/回收与隔离，**不接检查点回滚**——run 内的 diff 审查与独立回滚是 M2S11 的职责（复用 M1S17/S18）；②当前未接入 IPC/前端与编排器，M2S7 的 `AgentExecutor` ACP 适配器在后续 Story 把 cwd 指向 `allocate(run_id).path` 即可打通；③`live` 是进程内状态，多进程并发（未来多窗口）场景下 reclaim 的「存活」判定需上层引入 run 租约/心跳，本卡单进程模型足够；④磁盘增长上限/TTL 清理未做（YAGNI），当前仅提供显式 release 与启动孤儿回收，配额策略待真实多 run 负载提出需求。
