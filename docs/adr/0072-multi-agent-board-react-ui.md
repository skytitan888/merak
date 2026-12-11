# ADR-0072：多 agent 看板 React UI——整包快照 seq 守门、单一 reducer 对账与定高虚拟列表

- 状态：Accepted
- 日期：2026-12-11
- 关联：M2S10（看板 React UI，卡 e83d2efb，E2 多 agent 看板关键路径）、ADR-0071（M2S9 后端事件溯源聚合器，本卡直接消费其 `BoardSnapshot`/`board-status-event`/`get_board_snapshot` 契约）、ADR-0054（M1S6 零依赖扁平字典 i18n，本卡沿用 MessageKey/双字典对称纪律）、ADR-0022（可访问性基线，颜色不单独表义 + axe 零 critical/serious）、ADR-0051（懒分包与 bundle 预算，本卡不新增 chunk 压力）

## 背景

ADR-0071 交付了后端看板：`BoardAggregator` 把 run 生命周期事件折叠成单调 `seq` 的 `BoardSnapshot`，经 `board-status-event` 整包推送，`get_board_snapshot(boardId)` 提供断连后的权威对账命令，板缺如回稳定错误码 `board.not_found`。M2S10 的职责是把这条契约落成可在三档断点（wide≥1200 / medium 860–1200 / narrow<860）下不溢出的 React 面板，并满足硬约束：①事件经 Tauri 传输可能乱序/丢条，前端不能信任每条事件的顺序，必须能检测 seq 缺口并自动对账；②run 规模可能到千级，列表不能全量挂载 DOM 导致掉帧；③沿用零依赖 i18n（不得出现硬编码中文）、自研组件库（不引 Radix/i18next 等新依赖）、react-hooks 严格规则；④颜色不单独承载信息（Badge 必须带本地化文案）；⑤复用 ADR-0071 的 DTO 单一来源，不手造事件字符串或线值。

## 决策

1. **前端只做「整包快照替换 + seq 守门」，不做增量 patch。** 后端每条事件都带完整 `BoardSnapshot`，前端无需 diff 旧快照的 runs 数组。纯函数 `applyBoardSnapshot(state, snapshot)` 集中全部顺序逻辑：只接受 `seq > lastSeq` 的快照，相等/更旧的乱序事件直接丢弃（仅累加 `droppedStale` 观测计数，投影不变）；连续 seq 正常采纳；检测到跳号（`nextSeq !== lastSeq + 1`）仍采纳最新投影但置 `gapDetected=true`。首个快照（哨兵 `lastSeq=-1`）从 0 起不算缺口、从 >0 起跳号算冷启动缺口——两种缺口都触发一次权威对账。纯函数无 React/IPC/DOM，可完全离线单测（8 例）。

2. **单一 `useReducer` 承载全部看板状态，事件与对账落到同一份 state。** 初版曾让 `ReconcileBanner`/`CountsStrip` 子组件各自调用 `useBoard()`，但 React hook 的状态不跨组件共享——每个调用点会得到彼此隔离的 reducer 实例，子组件因此收不到面板的事件。重构为 `BoardPanel` 只调用一次 `useBoard()`，结果（`state`/`reconcileStatus`/`reconcile`）经 props 下传。hook 内部用联合 action（`{kind:'event'|'reconcile'}`）驱动一个 reducer，分别转发 `applyBoardSnapshot`/`reconcileBoardSnapshot`，杜绝双 reducer 快照割裂。

3. **boardId 只取自收到的快照，不臆造 wire 常量。** 后端在没有任何 run 时并不存在看板（`get_board_snapshot` 会回 `board.not_found`），前端在收到首条事件前没有合法 boardId，因此 `useBoard` 用 `boardIdRef` 从事件载荷 `payload.snapshot.boardId` 记录标识，未收到事件前绝不主动发快照命令（避免发明一个必须与 Rust 对齐的默认板 id）。对账函数读 ref 拿最新 boardId，reconcilingRef 防重入。

4. **seq 缺口自动对账 + 可观测可重试的对账状态机。** `reconcileStatus` 四态 `idle|reconciling|reconciled|failed`：`gapDetected` 置位后由 effect 走 `await` 路径（非 effect 内同步 setState，守 react-hooks 规则）调 `ipc.getBoardSnapshot(boardId)`，成功 dispatch `reconcile` action（权威快照无条件采纳并清缺口），失败保留 `gapDetected` 并置 `failed`，由 `ReconcileBanner` 提供「立即重新同步」按钮手动重试。effect 用 `cancelled` 标志防卸载后更新。

5. **千级 run 用定高 `VirtualList`，行高单一常量对齐。** 复用 M1S13 的自研 `VirtualList`（`computeVirtualWindow` 纯函数 + spacer 撑高 + 窗口渲染），固定 `RUN_ROW_HEIGHT=108` 常量与 CSS `.mk-board__virtual-item{height:108px}` 显式对齐（jsdom 下 viewport=0 时 overscan 仍渲染前 4 行，组件测试用 ≤4 个 run 稳定断言）。run 卡片 `AgentCard` 为纯展示组件，状态 Badge 用 `runStatusTone`（颜色）+ `runStatusLabelKey`（本地化文案）双表义，`waitingApproval` 作为与执行状态正交的布尔额外渲染一枚 warning Badge，技术标识符（agentId/runId）不翻译、用等宽字体。

6. **i18n 双字典对称追加 board 段，时间格式化 locale 感知。** en.ts 与 zh-CN.ts 各追加 27 个 `board.*` 键（键集受 `dictionariesHaveParity` 编译/测试约束，缺键即报错）。新增 `formatBoardTime(ts, locale)` 纯函数取当前 i18n locale 调 `toLocaleString(locale,{hour12:false})`，修正了既有时序组件硬编码 `'zh-CN'` 的问题在新代码中不重犯；`ts=null`（run 未开始）回空串由组件显示 `board.run.neverUpdated` 占位。

7. **路由接线沿用 hash 路由表，不新造导航机制。** `router.ts` 已含 `'#/board'` 路由与 `HASH_BY_NAV.board`，本卡只把 `NavRail` 的 board 项从 `disabledReason:'Coming soon'` 改为 `href: HASH_BY_NAV.board`（渲染成 `<a aria-current>` 同 chat/settings 范式），并在 `App.tsx` 增加 `case 'board'` 用 `ShellRoute activeNav="board"` 挂 `BoardPanel`，同时从 `COMING_SOON_LABEL_KEYS` 删除 board。

8. **修复被工具链产物暴露的 lint/format 忽略缺口。** Playwright 启动 Edge 生成的 `.toolchain/edge-headed-*/Extensions/...content.js` 被 eslint 扫出 780 个 `no-undef`（chrome/document 等浏览器扩展全局）——根因是 `eslint.config.js` 的 ignores 与 `.prettierignore` 都漏了 `.toolchain/**`，而 license 门禁（`check-license-headers` 的 EXCLUDE_PARTS）与 `.gitignore`（`.toolchain/*/`）早已排除它。补齐两处忽略面，与既有门禁的排除范围对齐；这是配置修复，随本卡提交。

## 后果

- 新增 `src/features/board/`：`boardReducer.ts`（纯函数状态机）、`useBoard.ts`（单一 reducer + 事件订阅 + 自动/手动对账）、`runStatus.ts`（状态→tone/文案键 + `COUNT_FIELDS` 单一来源）、`formatBoardTime.ts`（locale 感知时间）、`AgentCard.tsx`（run 卡片）、`BoardPanel.tsx`（主面板，props 下传）、`board.css`（全 design token，三档断点），及三个测试文件共 18 例（reducer 8 + hook 5 + 组件 5）。改动 `App.tsx`/`NavRail.tsx`（路由接线）、`en.ts`/`zh-CN.ts`（各 +27 键）、`eslint.config.js`/`.prettierignore`（补 `.toolchain` 忽略）、`e2e/accessibility.spec.ts`（+看板 axe 用例）、新增 `e2e/board-navigation.spec.ts`（2 用例）。零新生产依赖、零 Rust 改动（user_version 维持 9，lib 仍 378 passed）。
- 前端门禁全绿：vitest **142 passed（31 文件）**（基线 124 + 本卡 18，零回归；一次全量并行下 MarkdownContent 懒加载 Suspense 测试出现时序 flaky，隔离与重跑均通过，确认与本卡无关——未触碰 markdown/chunk）；`lint:web`（tsc 类型检查 + eslint + prettier）净；`check-i18n-hardcode` 76 文件零命中；生产构建通过，bundle 预算门禁内（JS 总 gzip 169.1KB/预算 360KB，主入口 gzip 114.72KB/预算 160KB，markdown chunk 34.38KB/预算 96KB，CSS gzip 9.75KB/预算 16KB）；Playwright E2E **11 passed**（新增看板导航 2 + 看板 axe 零 critical/serious，原有 8 例无回归）。
- 踩坑：①`runStatus.ts` 初版误从 `lib/ipc` 导入 `MessageKey`（实际在 `lib/i18n`），落盘即修为类型-only 单一来源；②组件测试 `getByText('Running')` 命中状态 Badge 与计数条 label 多处报「multiple elements」，改 `getAllByText(...).length>0` + 计数用 `[data-field]` 选择器精确定位；③乱序丢弃测试因 droppedStale 仍触发一次 state 更新产生未包裹 act 警告，改 `waitFor` 在 act 内等刷新落定；④E2E 断言 `getByText('Coming soon')` 计数为 0 失败（实测 4 处）——根因是 NavRail 其余四个仍禁用入口的 tooltip 合法保留该文案，改为只断言 BoardPanel 专属空态标题（ComingSoon 占位不会渲染它）。
- 边界与留存：①当前没有生产代码发布真实 `BoardLifecycleEvent`（ADR-0071 已注明），面板经事件驱动的能力由 mockTauri `emitTauriEvent('board-status-event',{snapshot})` 单测/E2E 验证，端到端真实 run 上板待后续 Story 把编排器接到 `BoardRegistry::apply_and_publish`；②虚拟列表定高 108px 是当前卡片内容（状态行 + 两行 meta）的估算，若卡片未来加字段需同步调整常量与 CSS；③看板未做轮询兜底，仅靠事件 + 缺口对账，长期断连后首次事件的 seq 跳号会自动触发一次 `get_board_snapshot` 收敛，已覆盖主要场景；④`.toolchain` 忽略修复让全仓 lint/format 门禁对工具链产物免疫，但该目录本就 gitignored，不影响仓库内容。
