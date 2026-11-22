# ADR-0021：权限策略引擎骨架——四动作硬规则与纯函数求值

- 状态：Accepted
- 日期：2026-11-22
- 关联：`research/merak-m0-breakdown.md` 第 3 节 E3S7（:88）与 §4 M1 返工项（:216）、ADR-0018（审计查询/导出）、ADR-0014（MCP 工具运行时与审批占位）

## 背景

E3S7 要求交付 `PolicyDecision(allow/ask/deny)` 与四动作硬规则枚举（付款/发信/删除/提交，
任何档位不可关），M0 只建模型与单测、不接执行面。勘察发现相关类型已分散存在：

- `core::audit::PolicyDecision{Allow,Ask,Deny}` 三态，线值 `allow/ask/deny` 与
  `audit_events.decision` 的 CHECK 约束一致，已被审计仓储与 IPC DTO 使用。
- `core::config::ApprovalMode{Strict,Balanced}` 是配置里的审批档位，默认 Strict。
- `mcp::runtime::ApprovalGate` trait 的占位实现 `AskAndAllowGate` 恒返回 `Ask` 但放行，
  注释明确「真实策略拦截在 E3S7/F3 落地」。

若在新模块里再造一份三态枚举或档位枚举，会造成领域内同义类型漂移。

## 决策

1. **复用而非重建三态与档位。** `core::policy` 直接引用 `audit::PolicyDecision` 与
   `config::ApprovalMode`，本模块只新增尚不存在的概念：硬暂停动作枚举、策略请求/裁决模型、
   求值器。三态线值因此继续与审计表 CHECK 约束单一同源。
2. **四动作硬规则枚举 `SensitiveAction{Payment,SendMessage,Delete,Commit}`。** snake_case
   线值（`payment`/`send_message`/`delete`/`commit`）与 `ipc::types::AuditAction` 的四个硬暂停
   变体同形，但 core 不依赖 IPC 枚举（保持 tauri-free）；`ALL` 常量固定四元顺序，供穷举测试与
   未来 UI 列表；`is_hard_gated()` 用编译期穷举 match 锁死，新增变体强制显式处理。
3. **求值器是无状态纯函数。** `PolicyEngine::evaluate(mode, &PolicyRequest) -> PolicyVerdict`
   不持有 Db/配置句柄，`PolicyEngine` 是单元结构体（`Copy`/`Default`）。`PolicyVerdict` 含
   `decision` 与稳定理由码 `VerdictReason`（区分 Strict/Balanced 两档的 ask），理由是码而非
   终端文案，本地化留给 UI 层。
4. **硬规则在任何档位都不自动放行。** 四个动作在 Strict 与 Balanced 下都返回 `Ask`：
   Balanced「低风险自动」的宽松语义对硬暂停动作不生效，用 `(mode, action)` 穷举 match 表达，
   新增档位或动作时编译失败强制更新规则，杜绝被静默绕过。
5. **M0 不产出 `Deny`。** 拒绝是人工在审批 UI 的裁决，策略引擎只负责把硬暂停动作抬到人工确认；
   `Deny` 路径留给 M1 真实拦截器接入用户决定。这与 E5S3「写审计 + ask 占位不真拦截」的边界一致。
6. **不接执行面、不暴露 IPC。** 本 Story 不修改 `ApprovalGate`/运行时链路，也不生成 specta
   bindings；拆解文档:216 要求 E3S7 与 E5S3 钩子按最终 F3 形态设计接口，`PolicyRequest` 保留
   `target` 字段对齐未来拦截器入参，接线是 M1 的独立工作。

## 后果

- 四动作硬规则有了可穷举单测的纯函数归宿：6 个单测覆盖线值/serde 往返、两档位全部动作恒 Ask、
  理由码区分、M0 不 Allow 不 Deny、无状态一致性。
- 全量回归 138 passed（lib 131 含新增 6 + mcp E2E 4 + rmcp 1 + provider 冒烟 2），clippy
  `-D warnings` 与 `fmt --check` 净；纯后端改动，前端与 bindings 零改动。
- 已知边界（留 M1）：未接 `ApprovalGate` 真实拦截、无 IPC 命令/UI、`Balanced` 对非硬暂停动作的
  自动放行规则尚未建模（M0 只有硬暂停一类动作）、策略不持久化（求值实时基于传入档位）。
