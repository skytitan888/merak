# ADR-0040：检查点 diff 同屏 UI 与纯前端审查态（M1S12，F4 前端）

- 状态：Accepted
- 日期：2026-11-25
- 关联：F4 检查点 diff 与回滚、[ADR-0037](0037-worktree-checkpoint-byte-identical-rollback.md)（worktree 检查点）、[ADR-0038](0038-directory-snapshot-byte-identical-rollback.md)（通用目录快照）、[ADR-0024](0024-timeline-mock-frontend-skeleton.md)（同屏面板 IA）、M1S12、M1S10（主工作区标签）
- 范围：把 M1S17/M1S18 的检查点能力接到主工作区 diff 标签——检查点/快照历史、unified diff 同屏渲染、逐项/整批「接受」审查、一键回滚与字节对拍可视化。纯前端 Story，不改 Rust、不生成 bindings（复用 M1S17/M1S18 已有命令）。

## 背景

M1S17 交付了 worktree 检查点的 `create_checkpoint`/`list_checkpoints`/`diff_checkpoint`/`rollback_checkpoint`，M1S18 交付了非 git 目录的 `create_directory_snapshot`/`list_directory_snapshots`/`rollback_directory_snapshot`。但这些能力此前没有用户入口：M1S10 的主工作区 diff 标签只是 `Coming soon` 占位。F4 的可信承诺要求用户能在动作前建快照、同屏看清改了什么、审查后一键回滚，并看到「回滚后字节一致」的对拍结论。M1S12 补齐这个前端闭环。

安全约束（沿用 E4S4/MessageBubble）：diff 文本来自被操作工作区的文件内容，可能夹带 `<script>` 等注入串；桌面端不引入 `rehype-raw`，任何富文本渲染默认转义。

## 决策

1. **diff 结构化解析与渲染分离，全程不拼 HTML。** 新增纯函数 `parseUnifiedDiff(diff): DiffFile[]`，按 `diff --git` 分文件、`@@` 归 hunk、`+`/`-`（排除 `+++`/`---` 文件头）统计增删行，输出 `{path, lines[{kind,text}], additions, deletions}`。渲染只把 `line.text` 放进 React 文本节点（默认转义），注入串只能以纯文本出现；解析对空串/畸形输入返回空数组走空态，不抛错。
2. **一个 hook 聚合两条后端链路。** `useCheckpoints(sessionId)` 并发拉 `list_checkpoints` 与 `list_directory_snapshots`，统一管理加载/错误/busy；worktree 检查点支持选点拉 `diff_checkpoint`、建检查点、回滚，目录快照支持建快照、回滚（无 diff 命令）。写动作成功后重拉对应列表，检查点回滚额外刷新当前 diff。沿用 useAuditChain 的微任务绕行 effect（不在 effect 同步体 setState）、cancelled 标志、actionSeq 并发守卫与非 Tauri 拦截。
3. **「接受」是纯前端审查态，不落库不打 IPC。** 逐项/整批接受只更新本地 `Set<path>`，用于表达「我已审查这些文件」，不向后端写任何状态（后端没有「接受」概念，回滚与否由用户显式触发）。选择的检查点切换或组件卸载即重置，避免跨检查点串状态。
4. **回滚走 Modal 二次确认，结果可视化字节对拍。** 回滚按钮打开 `dismissible` 默认的确认 Modal（破坏性操作），确认后调对应后端命令；后端（M1S17/M1S18）已保证回滚后逐文件字节对拍，不一致即错误而非假成功。前端只把返回的 `byteIdentical`/`trackedFiles`/`filesRestored` 渲染成成功/警告状态条，不自己重算哈希（离线零依赖，不引哈希 crate 的前端对应物）。
5. **接入 M1S10 标签容器，非活跃不挂载。** WorkspaceTabs 新增可选 `diff` 槽位，diff 标签活跃时才挂载 `CheckpointDiffView`（与 timeline 同构的条件渲染），避免后台空拉 IPC；未传 diff 时回退 EmptyState 而非旧 Coming soon。useChatSlots 以当前 `activeId` 为 sessionId 注入，`key={activeId}` 保证切会话即重置全部审查态。屏幕直播/产物标签仍占位。
6. **零新依赖、零 Rust 改动、零 schema 迁移。** 仅新增 `features/checkpoints/`（diffParser/useCheckpoints/CheckpointDiffView + css + 两测试）与 WorkspaceTabs/useChatSlots/ipc 类型再导出的小改；Rust 命令与 DTO 全部复用，bindings 不重新生成。

## 后果

- F4 的前端闭环成立：用户可在会话内建检查点/快照、同屏审查文件级增删、逐项或整批标记接受、一键回滚并看到字节级对拍结论。E2 表达层 6 张 Story（M1S8–S13）全部交付。
- 「接受」不产生持久化语义，刷新后审查标记丢失——这是有意的：它是审查过程的工作记忆，不是审计记录；真正的动作证据在后端审计链（M1S19）与检查点 payload。若未来需要「已审查」持久化，应另开 ADR 设计后端字段，不在本 Story 预埋。
- diff 解析器面向标准 `git diff` 输出；重命名/权限位/二进制文件 diff 目前按普通行渲染（不报错但不特殊高亮），二进制摘要行（`Binary files differ`）会落在 context/hunk 行，后续可按需要细化分类。
- 目录快照（M1S18）没有逐文件 diff，UI 上只展示元信息（源目录、文件数、时间）与回滚；要做非 git 场景的逐文件差异视图，需要后端先补快照间比较能力，属后续 Story。
- 测试：新增 diffParser 6 例（含注入串只作文本的断言）、useCheckpoints 5 例（双列表/选点拉 diff/建点重拉/两类回滚结果），WorkspaceTabs 测试随 diff 槽位调整；vitest 达 17 文件 81 例，pnpm lint:web 绿。纯前端无 Rust 门禁。
