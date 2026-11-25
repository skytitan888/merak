# ADR-0037：worktree 检查点与字节一致回滚（M1S17，F4 编码场景）

- 状态：Accepted
- 日期：2026-11-25
- 关联：F4 检查点与回滚、M1S17、M1S18（非 git 通用目录快照）、M1S12（检查点 diff 同屏 UI）、ADR-0013（checkpoints 表预留）、ADR-0009（零新依赖）
- 适用面：`core/checkpoint`、`ipc` 检查点命令、应用数据目录 `worktrees/`

## 背景

F4 要求动作前可快照、同屏可 diff、可一键回滚且**文件字节一致**。M0 已在 SCHEMA_V1 预留
`checkpoints` 表（id/session_id/label/created_at/payload + 会话索引，外键 `ON DELETE SET NULL`），
但全仓无任何读写代码；本 Story 首次启用它，不做 schema 迁移（SQLite `user_version` 保持 4）。

编码场景的工作目录是 git 仓库。离线、零新依赖纪律（ADR-0009）下不引入 `git2`，而是驱动系统
git CLI 完成快照与回滚；非 git 的通用目录/卷影快照由后续 M1S18 承担。

## 决策

1. **系统 git CLI，不引入 git2。** 统一经 `run_git(workdir, args)` 调
   `git -C <workdir> <args>`，spawn 失败与非零退出归一为 `CheckpointError::Git`（带 stderr
   摘要）。无网络、无新 Cargo 依赖；git 2.56 在 CI 与本机均可用。
2. **复用既有 checkpoints 表，无迁移。** 快照元数据（提交 sha + blob 清单）序列化进既有
   `payload` 列；表结构 M0 已建好，本 Story 只补读写代码，`user_version` 不动。
3. **固定引用防 gc，commit-tree 不依赖 HEAD。** 快照走 `git add -A` → `write-tree` →
   `commit-tree`（用 `-c user.email/user.name` 内联身份，不依赖全局 git config）→
   `git update-ref refs/merak/<checkpoint_id> <commit>`。detached 提交由 `refs/merak/`
   命名空间固定引用保护，避免被 gc 回收，也不要求工作区处于某个分支或有 HEAD 提交。
4. **强制仓库级 `core.autocrlf=false` + `core.eol=lf` 保证字节一致。** Windows 全局
   `autocrlf=true` 会在 checkout 时把 LF 转 CRLF，首次字节对拍即失败（`"one\r\n"` vs
   `"one\n"`）。`ensure_worktree` 在 `git init` 后显式写仓库级配置覆盖全局，回滚后读回的
   工作树文件与快照逐字节相同。
5. **blob 清单对拍，失败安全。** 回滚执行 `git reset --hard <commit>` + `git clean -fd`
   （清快照后新增的未跟踪文件，保留 .gitignore 命中项），随后用 `git ls-files -s`
   重读 `(mode, blob, path)` 清单，与快照 payload 内清单逐行比对；不一致直接返回
   `CheckpointError::Git`，绝不返回 `byte_identical=true` 的假成功。
6. **会话目录隔离 + id 白名单防穿越。** 每个会话的 worktree 是
   `workspace_root/<session_id>` 独立目录，天然保证并发会话互不串；`session_id` 仅允许
   ASCII 字母数字/`_`/`-` 且非空，违例报 `Invalid`，阻断 `../` 路径穿越。进程级
   `git_lock: Mutex<()>` 串行化同 store 内的 git 写操作。

## 后果

- 正面：编码场景获得可验证（字节对拍）的快照/diff/回滚能力；无新依赖、无 schema 迁移；
  会话级目录隔离满足并发不串；固定引用保证快照长期可回滚。
- 边界（明确移交）：
  - 仅覆盖 **git 跟踪文件**；`.gitignore` 命中文件与非 git 目录不在本机制内，归 M1S18。
  - worktree 根落在应用数据目录 `worktrees/` 下，是托管副本而非用户原仓库路径；与用户
    真实工作区的绑定策略留待 diff UI（M1S12）/后续 Story 细化。
  - IPC 为同步命令（git 子进程在 Tauri 命令线程），超大仓库的耗时与异步化留待性能 Story
    （M1S4）评估。
- IPC 暴露四命令：`create_checkpoint` / `list_checkpoints` / `diff_checkpoint` /
  `rollback_checkpoint`，DTO 为 `CheckpointDetail` / `CheckpointSummary` / `RollbackResult`，
  错误经 `checkpoint.*` 稳定码上抛，前端按码本地化。
