# ADR-0038：通用目录快照——非 git 场景的目录级副本与字节一致回滚（M1S18，F4 通用）

- 状态：Accepted
- 日期：2026-11-25
- 关联：F4 检查点与回滚、[ADR-0037](0037-worktree-checkpoint-byte-identical-rollback.md)（git worktree 检查点）、M1S18、M1S7（启动对账）
- 范围：在 M1S17 的 git worktree 检查点之外，为**非 git 目录**提供快照与回滚能力；纯 Rust 后端 + IPC 暴露，不含前端 UI。

## 背景

M1S17 的检查点只覆盖 git 仓库内被跟踪的文件（`refs/merak/` 提交 + blob 清单对拍）。但 F4 的回滚承诺要覆盖 agent 操作的任意工作目录——很多目标目录并非 git 仓库（散落的资料目录、下载目录、应用数据目录等），没有版本库可借用。M1S18 需要一条不依赖 git 的快照/回滚通道，并与 M1S17 共享「动作前快照、失败安全、回滚后字节一致」的同一套检查点抽象。

Windows 上的备选是卷影复制（VSS）：它能做块级一致快照，但走 COM、需要提权/系统服务，且在当前沙箱 + 杀软环境不稳定，违背离线零重依赖纪律。

## 决策

1. **目录复制而非 VSS，零新依赖。** 用 `std::fs` 递归复制（`copy_dir_recursive`，目录递归、文件 `fs::copy`，符号链接跟随并复制目标字节），不引入 VSS COM 封装或快照 crate。字节一致性不依赖哈希库——回滚后用「相对文件集合相等 + 逐文件 `fs::read` 字节比较」对拍，不一致即返回错误而非假成功。
2. **独立表 `directory_snapshots`（SCHEMA_V5），不扰动 M1S17 的 `checkpoints` 表。** 新迁移 `user_version` 4→5，列：`id`/`session_id`（外键 `ON DELETE CASCADE`）/`label`/`source_dir`/`snapshot_dir`/`file_count`/`created_at`（REAL）+ 会话索引。git 检查点与通用快照是两种机制、两套元数据，分表避免 payload 形态互相迁就。
3. **staging + 同卷原子 rename，杜绝半写。** 快照先复制到 `<id>.staging`，复制失败回删 staging 并返回错误、不留行；成功后 `std::fs::rename` 原子发布为正式目录；随后写库，DB 失败再回删正式目录。任何一步失败都不会留下「看似完成」的快照。
4. **回滚 = 覆盖补齐 + 删除增量 + 字节对拍，失败安全。** 先把快照复制回源目录（源被删则重建；复制先不删，失败时源留旧态），再两遍清理快照外增量（先删文件、再自底向上删快照外空目录），最后 `verify_byte_identical` 对拍，不等即 `checkpoint.snapshot_failure`。
5. **复用统一检查点抽象与稳定错误码。** 会话 id 校验（ASCII 字母数字/`_`/`-`，防 `../` 穿越）、时钟 `now_epoch_ms`、错误类型复用 M1S17 的 `CheckpointError`，仅新增 `Snapshot` 变体（码 `checkpoint.snapshot_failure`）；IPC 错误统一走 `checkpoint_to_app_error`，前端按码映射。快照根按会话子目录隔离，保证并发会话互不串目录，`fs_lock` 串行化同一会话的文件操作。
6. **IPC 三命令，specta 自动导出。** `create_directory_snapshot(sessionId, sourceDir, label)`、`list_directory_snapshots(sessionId)`、`rollback_directory_snapshot(sessionId, snapshotId)`；DTO `DirectorySnapshotSummary`/`DirectoryRollbackResult`，文件数在边界收窄为 `u32`（bigint-forbidden 纪律），时间保持 f64。

## 后果

- 非 git 目录获得与 git 检查点同级的回滚保证，F4 的两条通道（编码场景 worktree / 通用目录副本）齐备；M1S12 的同屏 diff/回滚 UI 可在同一交互模型下接两类后端。
- 边界：只处理常规文件与目录，符号链接跟随复制目标字节（不保留链接语义）；硬链接、特殊文件、ACL/属性、超大目录的占用与性能基线尚未量化——大目录当前是整份副本，去重/硬链接优化留后续。
- 孤儿快照副本（进程崩溃在 rename 之后、写库之前，或会话外残留）的回收依赖 M1S7 的启动期对账任务，本 Story 不做后台 GC。
- VSS 路线被显式否决而非永久关闭：若未来需要块级一致或系统级快照（占用敏感场景），可另起 ADR 评估，届时提权与服务依赖需重新过安全评审。
- 纯后端 Story：无前端组件改动，门禁为 Rust 全量（187 lib 测试，含 fs_snapshot 7 例含故障注入）+ clippy `-D warnings` + fmt + specta bindings 防漂移。
