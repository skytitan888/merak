# ADR-0047：合规路线图底座——隐私开关与 SOC2/ISO Gap 清单

- 状态：Accepted
- 日期：2026-11-26
- 关联：M1S31（卡 4f79ec40）、ADR-0002（双许可）、ADR-0016（自研日志与 telemetry 默认关）、E2S4（设置中心五层骨架）、商业 brief 路线图（M3 认证）
- 决策者：lead（按用户「把 M1 全部闭环」授权推进）

## 背景

M1 退出标准要求为 SOC 2 Type II / ISO 27001 认证建立「可追踪底座」，但明确不做正式认证（留 M3）。商业 brief 的海外先行策略把合规与隐私视为冷启动门槛。卡面文字写「user_version 3→4」，与 M1S15/M1S22 同类错误：隐私开关属于 `AppConfig` JSON 配置文件，不走 SQLite `user_version`；落地时实际是 AppConfig schema `2→3`，而 SQLite `user_version` 当前为 8（M1S23 的 SCHEMA_V8），两者是独立版本号体系。

E2S4 已把设置中心 privacy 分区做成静态占位；本决策将其接为真实开关，并补齐 gap 清单文档。

## 决策

1. **AppConfig JSON schema 2→3，而非 SQLite 迁移。** 新增 `dataEgressEnabled`/`modelTrainingEnabled` 两布尔字段，均 `#[serde(default)]` 且 `Default` 为 `false`；`migrate` 加 2→3 分支并备份 `config.v2.bak.json`，老配置无字段时安全补默认关。
2. **安全默认值：两开关默认全关。** 与 `telemetry_enabled=false`（ADR-0016）一致，体现本地优先、默认不进训练；打开任一开关是显式知情动作。
3. **窄入参 `PrivacyToggleInput`，禁止整体替换配置。** 前端只提交两个布尔，后端经 `set_privacy_toggles` 单写入口落盘，复用现有原子 tmp+rename；不接受前端回传 `schemaVersion`，防伪造版本号（沿用 dto→domain 强制当前版本的既有约定）。
4. **每次有效变更落 `config_update` 审计。** 仅当值真实变化才写 `AuditEntry`；任一开关打开时 decision=Ask（提示风险），全关时 Allow；审计失败只 `tracing::warn` 不回滚配置（与 McpHub `record_audit` 旁路策略一致，避免审计存储故障阻断设置）。
5. **privacy 分区接真实视图，Toggle 自研零依赖。** 新基础组件用 WAI-ARIA `role="switch"`+`aria-checked`，状态靠圆点位移与 aria 双表义（WCAG 1.4.1 不只靠颜色），全 design token、reduced-motion 关动画；设置中心现 providers/mcp/security/privacy 四层真实，仅 appearance 留占位。
6. **Gap 清单是可追踪文档而非认证。** `docs/compliance/soc2-iso27001-gap.md` 按 SOC 2 CC 与 ISO 27001:2022 附录 A 映射现状/缺口/责任/阶段，明确组织级流程证据（IR 演练、访问评审、供应商管理）无法由单机软件完成，留 M2/M3。

## 后果与边界

- 数据出境开关当前是**策略表达与审计锚点**，出站网络强制拦截层留后续（本 Story 不做防火墙）；模型训练开关约束的是未来接外部训练/遥测管道时的默认行为。
- Gap 文档不是法律/审计意见；正式 SOC 2 Type II 观察期与 ISO SoA 在 M3 由持证审计方启动。
- 无新 Cargo/npm 依赖、无 SQLite 迁移、无 bindings 破坏性变更（仅新增命令与字段，specta 自动导出，`bindings_export_is_representable` 守护）。
- 前端测试在 jsdom 覆盖 ARIA 状态与回退；真实开关的端到端审计联动留 WebView E2E（M1S2）。
- M1S30 的隐私徽章可直接引用本 ADR 的默认安全值作为承诺依据。
