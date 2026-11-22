# ADR-0027：对话从 MockProvider 切换到真实 Provider——ChatBackend 解析接缝与激活配置落地

- 状态：Accepted
- 日期：2026-11-23
- 关联：ADR-0015（会话持久化，记录的"MockProvider 未接 ProviderRegistry"集成债）、ADR-0008（provider 抽象）、ADR-0010（对话运行时与流式）、ADR-0006（本地持久化/ConfigStore）、E4S2 provider 注册表
- 性质：计划外集成（无对应 M0 看板卡），收口 ADR-0015 明确登记的无卡技术债

## 背景

E4S4 落地对话运行时时，`ChatRuntime` 构造期硬编码一个 `MockProvider`；E4S2 落地的 `ProviderRegistry`（读 `provider_configs` 表 + vault 密钥装配真实 OpenAI/Anthropic/兼容 adapter）与对话命令之间从未接线——`send_message` 命令只注入 `ChatRuntime`，真实 provider 对话路径不可达。同时应用配置领域层（`ConfigStore` + `AppConfig.active_provider_id`）早已就绪却从未在 `lib.rs` 实例化，`get_config`/`update_config` 是返回硬编码默认/echo 的 stub，`active_provider_id` 全仓无写入方、无读取方。用户在设置页配置的真实 provider 因此无法驱动对话。本 ADR 记录在不破坏既有 mock 演示路径与全部测试的前提下，把两者接通的设计。

## 决策

1. **抽 `ChatBackend` trait 作为运行时的动态解析接缝，而非让 `ChatRuntime` 直接依赖 `ProviderRegistry`。** 新 trait 单方法 `resolve() -> ProviderResult<Option<ResolvedProvider>>`（`ResolvedProvider = (Arc<dyn ChatProvider>, String)`，类型别名消 clippy type-complexity）。`ChatRuntimeInner` 加 `backend: Option<Arc<dyn ChatBackend>>` 字段与 `with_backend()` builder；构造期 mock provider/model 保留为兜底。这样路由逻辑可用普通单测里的确定性 `StubBackend` 覆盖，无需 HTTP/密钥/窗口，且 `new_mock`/`with_provider` 签名与既有 7 个测试完全不动。

2. **三态解析语义：None 回落 mock，Some 用真实 adapter，Err 显式上抛不静默吞。** `send_message` 改为 async：有 backend 时先 `resolve()`——返回 `None`（未设置激活）回落构造期 mock；返回 `Some((provider, model))` 走真实 adapter；返回 `Err` 直接透传 `ProviderError`，命令层映射成 `AppError` 经 StreamError/命令错误呈现。生产实现 `ActiveProviderBackend`（组合 `Arc<ConfigStore>` + `ProviderRegistry`）的失效分支刻意**不**回落 mock：激活 id 已不在注册表（被删/启动装配失败）报 `ProviderError::Unknown`，激活 provider 缺 `default_model` 报 `bad_request` 提示去设置选模型——静默改走 mock 会让用户以为在用真实模型。

3. **ConfigStore 首次真正实例化落盘，配置命令从 stub 变真实读写。** `lib.rs` setup 在 `data_dir/config.json` 建 `Arc<ConfigStore>` 并 manage；`get_config` 走 `store.load()`（文件不存在返回默认安全值不写盘），`update_config` 走单写入口 `store.update`（读-改-原子 rename）。DTO↔领域枚举显式 match，DTO 转领域时 `schema_version` 强制取 `CURRENT_SCHEMA_VERSION`，拒绝前端伪造版本号。

4. **新增 `set_active_provider` 命令，写入前做存在性校验。** 入参 `Option<String>`，trim + 空串归一为 None（清除激活=显式切回 mock）；非空先经 `ProviderRegistry::get_config`（新增的公开读方法）确认该 provider 配置存在，不存在返回稳定码 `provider.not_found`，拒绝写悬空 id；成功后回读完整配置返回权威视图。命令双标注并登记进 `collect_commands!`，specta 自动重导出 `setActiveProvider` 与 DTO，无需手改 builder。

5. **删除激活 provider 时主动清空激活，与后端显式报错形成双保险。** `delete_provider` 增加 `ConfigStore` 注入，删除成功后若被删 id 等于当前 `active_provider_id` 则置 None。即便漏清，`ActiveProviderBackend` 也会因注册表查不到而显式报错（决策 2），但主动清让 UX 更顺：删完即自然回落 mock 而非下次对话报错。

6. **前端激活态与 provider 列表分源，独立 busy 标记。** `useProviders` 并发读 `listProviders` 与 `getConfig`（后者 catch 降级为无激活，不拖垮列表），新增 `activeProviderId`/`activeSwitching` 与 `setActive(id|null)`。激活切换不复用 `runAction`（其 `isAll` 分支会把 `busyId` 置 null，承载不了独立标记），改用自带 `activeSwitching` boolean 的实现。`ProviderCard` 加"设为当前/切回 Mock"按钮与"当前对话"徽标（颜色+文字双表义，延续 E2S6 纪律）。

## 后果

- 正：配置的真实 provider 现在能真正驱动对话，流式/取消/重试/持久化链路（ADR-0010/0015）对真实 adapter 原样生效；mock 演示路径零改动保留（无激活即回落）；路由三态有 3 个确定性单测（None 回落/Some 注入/Err 透传不起流），前端激活读写有 4 个 Vitest 用例；ConfigStore 落盘后审批档位/主题/遥测等字段也有了真实读写通道。
- 边界：真实 provider 的端到端对话仍需用户配置有效 key 并经连通自测，本机自动化测试不触网（`provider_live_smoke` 缺 `MERAK_PROVIDER_*` 仍 skip）；`ActiveProviderBackend` 因依赖真实 ConfigStore+注册表，未单独建重型集成测，其分支逻辑由 `ChatBackend` trait 级 StubBackend 测试 + 命令存在性校验覆盖；配置文件 `config.json` 不进版本库（运行期数据目录）。
- 不做：不做多 provider 同时激活/按会话选 provider（M0 单激活，`active_provider_id` 单值）；不做激活切换的审计事件（审计接入留待后续）；不改 provider 装配/密钥保险库逻辑；不新增看板卡（计划外集成，在 setup.md 与本 ADR 登记收口 ADR-0015 债务）。

## 验证

- Rust：`cargo test --no-fail-fast` 全绿（lib 143 含新增 3 个 ChatBackend 测试 + 集成 8）；`clippy --all-targets -D warnings` 净（type-complexity 用 `ResolvedProvider` 别名消除）；`cargo fmt --check` 净。
- 前端：`pnpm lint:web`（tsc+eslint+prettier）exit 0；`pnpm test` 5 文件 22 用例全过（新增 `useProviders.test.ts` 4 个）。
- 契约：debug 构建自动重导出 bindings，`setActiveProvider(providerId: string|null)` 与新 AppConfig 读写命令经 specta 入绑定，前端 ipc Proxy 自动获得强类型。
