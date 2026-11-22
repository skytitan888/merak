# ADR-0024：timeline 步骤节点数据骨架与折叠 UI

- 状态：Accepted
- 日期：2026-11-22
- 关联：`research/merak-m0-breakdown.md` §3 E4S6（breakdown:99、:139、:177）、ADR-0007（事件总线桥接）、ADR-0017（应用外壳三栏）、ADR-0022（无障碍基线）

## 背景

E4S6 要求建立长任务「过程可见」的数据骨架（DESIGN.md：长任务以 timeline 建立信任，不做黑盒）：定义步骤节点结构（规划 / 工具 / 观察 / 产物四类，含耗时、状态、来源）与折叠 UI，用 mock 事件驱动验证，真实事件 M1 接。

事件面在 E3S6 已预留占位频道 `timeline-event`，其 payload `TimelineEvent = { sessionId, nodeJson }` 只承载一段已序列化的节点 JSON，真实节点类型刻意留到 M1 由 Rust 侧定型。因此 M0 的工作是：在前端把节点形状固定下来、建一条与真实频道同形的 mock 通路、并提供可折叠的可视化，且不改动 Rust 与生成的 bindings。

## 决策

1. **节点形状在前端定型，解析对脏数据零信任。** `TimelineNode` 含 `id/sessionId/kind('plan'|'tool'|'observation'|'artifact')/status('running'|'done'|'error')/title/seq/startedAt/durationMs/source/detail?`。`parseTimelineNode(nodeJson, expectedSessionId)` 逐字段校验类型、必填与 `sessionId` 交叉核对，任何不符返回 `null` 由订阅侧静默丢弃，绝不抛错打断对话；`source` 缺失归一 `'unknown'`，`detail` 用可选字段 + 条件赋值（满足 `exactOptionalPropertyTypes`）。

2. **mock 与真实事件走同一条 ingest 路径。** `useTimeline` 只暴露一个 `ingest(TimelineEvent)` 入口：真实频道经 `useEvent('timelineEvent')` 进入，mock 经 `emitMockTimeline` 产生**同形** `{ sessionId, nodeJson }` 事件进入，二者都先 parse 再 `upsertTimelineNode`（按 id upsert、按 seq/startedAt/id 全序排序）。M1 接上 Rust 发射点后，`mockTimeline.ts` 可整体删除而组件与 hook 零改动。

3. **会话隔离靠 key 重挂 + sessionId 过滤双保险。** `TimelinePanel` 在 `useChatSlots` 中以 `key={activeId}` 挂载，切换会话即整体重挂、节点天然清空；parse 层再以事件外层 `sessionId` 交叉核对，防止未来真实事件串会话。不在 effect 里做同步清空（规避 react-hooks `set-state-in-effect`）。

4. **两层折叠，全部原生按钮 + ARIA。** 面板级折叠（`aria-expanded` + `aria-controls`，默认展开、可整体收起）与节点级明细折叠（仅在有 `detail` 时出现）；步骤列表用 `role="log"` + `aria-live="polite"`，运行中节点给 `aria-busy`，承接 ADR-0022 的 live region 与键盘可达纪律。状态用 Badge 文案 + 颜色双重表义（颜色不单独承载信息）。

5. **纯前端、零新依赖、零 Rust 改动。** 新建 `src/features/timeline/`（types/mockTimeline/useTimeline/TimelinePanel/timeline.css），复用既有 Button/Badge/EmptyState 与 design token；面板作为主工作区对话面板的一个折叠区（header 与 body 之间），限高 15rem 内部滚动，不挤压对话区，也不提前实现 DESIGN.md 的标签切换形态（那是多视图齐备后的 M1 结构）。

6. **mock 演示是显式用户动作，不自动注入。** 空态提供「播放 mock 步骤」按钮，顺序演示 4 节点 × running→done 状态流转（步进 650ms），定时器在卸载/重放/清空时经组合清理函数全部取消；mock 不伪装成真实数据，空态文案明确标注「M0 无真实发射点、M1 接入」。

## 后果

- 正：节点契约在前端先跑通并有可视化验证，真实事件 M1 接入只缺 Rust 发射点；mock 与真实同形使得接线零迁移；折叠/live region/键盘语义一次到位，符合 WCAG 基线；不动 Rust、bindings 与数据迁移，风险面只在前端。
- 边界：节点类型当前是前端单方定义，M1 Rust 定型时若字段不一致需回头校准 `parseTimelineNode`（容错设计使不匹配的事件被丢弃而非崩溃）；无自动化前端单测（Vitest 属 E1S5，尚未落地），验证靠 `pnpm lint:web` 类型门禁 + 手工 mock 走查；面板是内嵌折叠区而非 DESIGN.md 的标签页，标签形态留待屏幕直播/diff/产物视图齐备后统一重构。
- 不做：不改 `TimelineEvent` bindings 与 Rust 事件总线；不引入 resizable/tab 等新依赖；不做节点跨会话持久化（timeline 是运行期过程视图，会话消息持久化已由 E4S5 承担）。
