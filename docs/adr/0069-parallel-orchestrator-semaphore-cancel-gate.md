# ADR-0069：并行编排器——信号量并发上限、watch 取消门与单 run 失败隔离的纯逻辑调度层

- 状态：Accepted
- 日期：2026-12-11
- 关联：M2S7（并行编排器，卡 22e36d30，E2 多 CLI 并行的第一张）、ADR-0062（ACP stdio 传输与 session 生命周期，本卡通过 AgentExecutor 端口与其解耦）、ADR-0061（ACP 外部 CLI 接入 spike，多 CLI 并行的需求来源）、ADR-0025（测试底座，离线夹具与纯逻辑测试纪律）、ADR-0016（日志与错误底座，稳定错误码范式）

## 背景

M2 的核心退出标准是「一个目标 fan-out 到多个外部 CLI agent 并行执行」。M2S2/S3/S4/S5/S6 已把单个 ACP agent 的传输、注册表、审批桥、timeline 桥与端到端链路打通，但这些都是**单会话**能力：没有任何一层负责「把 N 个 RunRequest 按可配置并发度调度、隔离单 run 失败、并把超时/取消精确传播到正在运行和排队中的每一个 run」。约束：①本卡只做纯逻辑调度，不直接依赖真实 ACP 子进程或模型凭据，用 mock executor 离线驱动（与传输解耦，未来同一编排器也要能调度 CDP/RAG 等非 ACP 能力）；②零新增生产依赖，只用 tokio 已启用的 `sync`/`time`/`rt` feature；③单 run 失败不得拖垮同批其他 run，聚合报告必须可逐 run 定位；④取消对「正在执行」与「排队等许可」两类 run 都要生效，且取消与超时同时就绪时取消优先；⑤避免共享可变竞争，调度层自身不持有跨 run 的可变状态。

## 决策

1. **新建顶层 `orchestr/` 模块而非挂进 `acp/`，用 `AgentExecutor` 端口倒置依赖。** 编排是跨能力层的关注点（未来 CDP 浏览器、RAG 任务同样要 fan-out），放进 `acp/` 会让上层能力反向依赖 ACP。因此定义 `#[async_trait] trait AgentExecutor: Send + Sync`，编排器只依赖该端口的 `execute(&RunRequest, &CancelGate) -> Result<RunOutput, ExecutorError>`；ACP 侧的真实执行器在后续 Story 实现该 trait，本卡用 `#[cfg(test)]` 内的 `ScriptedExecutor` 离线驱动。依赖方向恒为 `orchestr（抽象）← acp/cdp/rag（适配器）`，orchestr 不引用任何具体传输类型。

2. **并发上限用 `tokio::sync::Semaphore` + `acquire_owned`，许可跨 `.await` 持有、随 run 结束 drop。** `Orchestrator::new(max_concurrency)` 只存一个 `usize` 配置（Copy），每次 `run` 新建 `Arc<Semaphore>`；`run_one` 在真正执行前 `acquire_owned()` 取许可，保证任意时刻在途 run 数不超过配置值，且许可绑定到该 run 的 future，panic 或提前 return 都靠 drop 释放，无手动归还遗漏。信号量关闭（runtime 关停等极端情况）按单 run 失败隔离，落稳定码 `orchestr.semaphore_closed`，不升级为整批失败。

3. **取消门用 `tokio::sync::watch` 自建，不引 tokio-util 的 CancellationToken。** 仓库已有的 tokio-util 0.7 只开 `io` feature（无 `rt`），为守零 feature 变更，用 `watch::channel(bool)` 封装 `CancelGate`（订阅端，`is_cancelled()` 同步快查 + `cancelled().await` 异步等）与 `Canceller`（发送端，`cancel()` 幂等，`let _ = send(true)`）。两者手写 `Debug` 不泄漏内部句柄；`Canceller` drop 等价于取消（接收端 `changed()` 返 Err，按取消处理），不会出现「发送端消失而等待者永久挂起」。一个 gate 可 clone 给同批所有 run，单次 cancel 广播到全部。

4. **排队阶段也可取消：acquire 放进 `select!`，取消与取许可竞争。** 若只在取得许可后检查取消，取消信号到达时 run 仍会占着排队位置、甚至在高并发下迟迟不退出。`run_one` 用 `tokio::pin!` 固定 `acquire_owned` future 后 `select! { biased; gate.cancelled() => 取消, permit => 继续 }`，并在「排队前 / 取得许可后」各做一次同步 `is_cancelled()` 快查覆盖竞态窗口；排队期取消的 run 落 `Cancelled`、elapsed 记 0（从未真正运行）。

5. **`select!` 用 `biased` 让取消确定性优先，三分支收口为完整 RunOutcome。** 执行期 `select!` 三臂按固定优先级：`gate.cancelled()`（取消，码 `orchestr.cancelled`）→ `tokio::time::sleep(timeout)`（单 run 超时，码 `orchestr.timeout`，仅判该 run 失败）→ `execution`（执行结果：`Ok(RunOutput::Ok)` 成功、`Ok(RunOutput::Err)` 与 `Err(ExecutorError)` 都归一为该 run 的 `Failed` 并透传稳定码与不含密钥的 message）。`biased` 保证取消与超时同时就绪时取消语义胜出，消除调度随机性。每臂直接产出完整 `RunOutcome`，不在 select 之后二次回采借用中的字段。

6. **入口直接收 `Arc<E>` 且要求 `E: 'static`，规避跨 spawn 的生命周期与借用冲突。** `tokio::spawn` 要求 `'static`，若入口只收 `&E` 则无法把借用搬进 `'static` future（曾试 `Arc::new` 从 `&E` 构造是不可达的坏设计）。故 `run`/`run_with_cancel` 签名收 `Arc<E>` 并加 `E: AgentExecutor + 'static` 约束，每个 spawn 的 run clone 一份 `Arc`；`run_one` 开头先 `let run_id = request.run_id.clone(); let timeout = request.timeout;` 把 select 后还要 move 的字段取出，避免 `execution` 借用 `request` 期间再 move 其字段触发 E0505。join 时逐 handle `.await`，`JoinError`（panic）回填该 index 的 run_id 落 `Failed`（码 `orchestr.join_error`），不向上 panic。

7. **计划校验前置且 fail-fast，fan-out 级错误与单 run 失败分层。** `OrchestrError`（thiserror）只表达「整批无法启动」的计划缺陷：空计划 `orchestr.empty_plan`、并发度 0 `orchestr.invalid_concurrency`、run_id 重复 `orchestr.duplicate_run_id`（HashSet 检测）、超时为 0 `orchestr.invalid_timeout`。这些在任何 spawn 之前返回 `Err`，不产生半成品批次；而单个 run 的执行失败走 `RunOutcome.status=Failed`，是 `Ok(OrchestrReport)` 的一部分——两层错误不混淆，调用方靠 `OrchestrReport` 的 `all_succeeded()`/`failed_count()`/`outcome_of(run_id)` 聚合，报告顺序严格对齐输入计划。

8. **时间序列化自研毫秒桥，不引 humantime。** `Duration` 不实现 serde 直接序列化，在 `types.rs` 内放私有 `mod duration_millis` 提供 `serialize`/`deserialize`（`as_millis` 经 `try_into`、溢出兜底 `u64::MAX`；反序列化重建 `Duration::from_millis`），`RunRequest.timeout` 与 `RunOutcome.elapsed` 都 `#[serde(with = "duration_millis")]`，守零新依赖。`RunStatus`/`RunOutput` 用 `rename_all = "snake_case"` 与 `tag = "kind"` 内部标签，稳定线上格式。

## 后果

- 新增 `src-tauri/src/orchestr/` 五个文件（`error.rs`/`types.rs`/`executor.rs`/`orchestrator.rs`/`mod.rs`），均带 SPDX 头，`lib.rs` 在 `mcp` 与 `providers` 之间注册 `pub mod orchestr;`。纯逻辑层零外部进程、零网络、零新依赖，全部测试离线可跑。
- 14 个单测覆盖调度语义：`three_runs_one_failure_is_isolated_and_aggregated`（一 run 失败、其余成功，聚合计数与逐 run 定位正确）、`concurrency_limit_is_configurable_and_enforced`（5 run 上限 2，`ScriptedExecutor` 用 AtomicUsize CAS 记录历史峰值，断言 `peak_concurrency()==2`）、`cancellation_propagates_to_running_and_queued_runs`（上限 1 排三个永久 Hang，sleep 30ms 后单次 cancel，断言在跑与排队的 run 全部 `Cancelled`）、`per_run_timeout_marks_only_that_run_failed`、`executor_error_is_caught_as_run_failure_not_batch_failure`（恒错执行器验证错误被收进 RunOutcome 而非炸穿批次）、四个计划校验、CancelGate 广播幂等、serde 蛇形/终态分类/毫秒往返/报告计数等类型测试。
- 全量 Rust lib **363 passed**（基线 349 + 本卡 14，零回归）；`clippy --all-targets -D warnings` 净（过程中删除无测试使用的 `started_order` 死代码与对应字段，只留 peak 并发观测）；`cargo fmt --all --check` 净；license header 检查 **219 source files OK**。本卡纯 Rust，无前端/JS 改动，无需 prettier/lint:web。
- 编排器当前是独立可测的调度内核，尚未接到真实 ACP 执行器与 IPC/前端：后续 Story 需提供实现 `AgentExecutor` 的 ACP 适配器（把 `RunRequest` 映射到 M2S2 的 host prompt 链路、把审批桥/timeline 桥纳入 execute 内部），以及把 `OrchestrReport` 经 specta 出 IPC、在前端呈现并行 run 状态。这是刻意的纵向切片边界，本卡不越界。
- 风险留存：①取消是协作式的——`execute` 实现必须真正 `select!` 监听 `CancelGate` 才能及时停下，若某适配器阻塞在不响应取消的阻塞调用上，编排层只能等其返回或超时兜底（ScriptedExecutor 已示范正确范式，真实适配器需照做）；②本卡不做 run 重试、优先级队列与动态并发调整，YAGNI 留待真实多 CLI 负载提出需求；③超时阈值由 `RunRequest` 逐 run 携带，暂无全局默认与上限钳制，接入 IPC 时需在入参侧补边界校验；④`JoinError` 仅按 index 回填 run_id，panic 的具体原因只进稳定码、不带 backtrace（避免泄漏内部路径），排障依赖 ADR-0016 的日志底座。
