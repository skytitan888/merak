// SPDX-License-Identifier: MIT

//! 权限策略引擎骨架（E3S7）。
//!
//! 职责（M0 只建模型与纯函数求值，不接执行面、不做 IPC 暴露）：
//! - 定义四个**硬暂停动作**枚举：付款 / 发信 / 删除 / 提交，任何审批档位都不可关闭。
//! - 基于审批档位（[`ApprovalMode`]）对动作求值，产出三态 [`PolicyDecision`]。
//! - 求值是无副作用纯函数，便于单测穷举；真实拦截器（F3）在 M1 把本求值器接进
//!   `mcp::runtime::ApprovalGate`，本 Story 不改动执行链路。
//!
//! 分层：本模块是 tauri-free 领域层，决策三态直接复用 `core::audit::PolicyDecision`
//! （与 `audit_events.decision` CHECK 约束同线值），不另造一份枚举；审批档位复用
//! `core::config::ApprovalMode`，避免策略模型与配置默认值漂移。

use serde::{Deserialize, Serialize};

use crate::core::audit::PolicyDecision;
use crate::core::config::ApprovalMode;

/// 四个硬暂停动作（拆解文档 E3S7：付款/发信/删除/提交，任何档位不可关）。
///
/// 线值 snake_case 与 `ipc::types::AuditAction` 的四个硬暂停变体同形，后续接执行面时
/// 可在传输层无损互转；core 不依赖 IPC 枚举，保持领域纯净。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensitiveAction {
    /// 付款/资金类动作。
    Payment,
    /// 对外发信/发送消息类动作。
    SendMessage,
    /// 删除数据类动作。
    Delete,
    /// 提交/写入外部系统类动作。
    Commit,
}

impl SensitiveAction {
    /// 全部硬暂停动作，固定顺序，供穷举测试与未来 UI 列表复用。
    pub const ALL: [SensitiveAction; 4] = [
        SensitiveAction::Payment,
        SensitiveAction::SendMessage,
        SensitiveAction::Delete,
        SensitiveAction::Commit,
    ];

    /// 稳定线值（与 IPC `AuditAction` snake_case 对齐）。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            SensitiveAction::Payment => "payment",
            SensitiveAction::SendMessage => "send_message",
            SensitiveAction::Delete => "delete",
            SensitiveAction::Commit => "commit",
        }
    }

    /// 是否硬暂停动作——本枚举的全部变体恒为 `true`。
    ///
    /// 保留该方法是为未来可能出现的「非敏感动作」扩展点留同形接口，并在当前版本用
    /// 编译期穷举 match 锁死四动作，新增变体时此处强制显式处理。
    #[must_use]
    pub fn is_hard_gated(self) -> bool {
        match self {
            SensitiveAction::Payment
            | SensitiveAction::SendMessage
            | SensitiveAction::Delete
            | SensitiveAction::Commit => true,
        }
    }
}

/// 策略求值请求：一个待裁决的敏感动作及其作用对象。
///
/// `target` 仅用于未来审计/UI 展示与更细粒度规则，M0 求值不依赖它，但保留在模型里
/// 使接口对齐 F3 最终形态（拆解文档:216：E3S7 与 E5S3 钩子按 F3 形态设计）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyRequest {
    pub action: SensitiveAction,
    pub target: String,
}

impl PolicyRequest {
    #[must_use]
    pub fn new(action: SensitiveAction, target: impl Into<String>) -> Self {
        Self {
            action,
            target: target.into(),
        }
    }
}

/// 策略求值结果：决策 + 产生该决策的理由（稳定码，供审计与 UI 说明，不面向终端用户文案）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyVerdict {
    pub decision: PolicyDecision,
    pub reason: VerdictReason,
}

/// 决策理由的稳定码（不是展示文案；前端本地化在传输/UI 层做）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerdictReason {
    /// 硬暂停动作在 Strict 档位必须人工确认。
    HardGateStrictAsk,
    /// 硬暂停动作在 Balanced 档位仍强制人工确认（档位不可关闭硬规则）。
    HardGateBalancedAsk,
}

/// 策略引擎骨架：无状态求值器。M0 只含纯函数，不持有 Db/配置句柄。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PolicyEngine;

impl PolicyEngine {
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// 按审批档位对一次请求求值。
    ///
    /// 硬规则（不可被任何档位关闭）：四个 [`SensitiveAction`] 永远不返回 `Allow` 自动放行——
    /// - [`ApprovalMode::Strict`]：硬暂停动作 → `Ask`（理由 `HardGateStrictAsk`）。
    /// - [`ApprovalMode::Balanced`]：硬暂停动作仍 → `Ask`（理由 `HardGateBalancedAsk`），
    ///   即低风险自动放行的宽松档位对这四个动作不生效，体现「任何档位不可关」。
    ///
    /// M0 不产出 `Deny`：拒绝是人工在审批 UI 上的决定，策略引擎只负责把硬暂停动作抬到
    /// 人工确认；`Deny` 路径留给 M1 真实拦截器接入用户裁决。
    #[must_use]
    pub fn evaluate(&self, mode: ApprovalMode, request: &PolicyRequest) -> PolicyVerdict {
        // 编译期穷举：新增动作或档位时 match 强制更新，避免硬规则被静默绕过。
        let reason = match (mode, request.action) {
            (ApprovalMode::Strict, _) => VerdictReason::HardGateStrictAsk,
            (ApprovalMode::Balanced, _) => VerdictReason::HardGateBalancedAsk,
        };
        PolicyVerdict {
            decision: PolicyDecision::Ask,
            reason,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_action_has_four_variants_with_stable_wire_values() {
        assert_eq!(SensitiveAction::ALL.len(), 4);
        let wires: Vec<&str> = SensitiveAction::ALL.iter().map(|a| a.as_str()).collect();
        assert_eq!(wires, ["payment", "send_message", "delete", "commit"]);
        // 线值与 serde 序列化一致。
        assert_eq!(
            serde_json::to_string(&SensitiveAction::SendMessage).unwrap(),
            "\"send_message\""
        );
    }

    #[test]
    fn every_sensitive_action_is_hard_gated_in_any_mode() {
        let engine = PolicyEngine::new();
        for action in SensitiveAction::ALL {
            for mode in [ApprovalMode::Strict, ApprovalMode::Balanced] {
                let verdict = engine.evaluate(mode, &PolicyRequest::new(action, "test-target"));
                // 硬规则：任何档位都不自动放行。
                assert_eq!(verdict.decision, PolicyDecision::Ask);
                assert!(action.is_hard_gated());
            }
        }
    }

    #[test]
    fn strict_mode_reasons_are_distinct_from_balanced() {
        let engine = PolicyEngine::new();
        let request = PolicyRequest::new(SensitiveAction::Payment, "invoice-1");
        let strict = engine.evaluate(ApprovalMode::Strict, &request);
        let balanced = engine.evaluate(ApprovalMode::Balanced, &request);
        assert_eq!(strict.reason, VerdictReason::HardGateStrictAsk);
        assert_eq!(balanced.reason, VerdictReason::HardGateBalancedAsk);
        // 两档位决策相同（都 Ask），但理由码区分档位，供审计追溯。
        assert_ne!(
            serde_json::to_string(&strict.reason).unwrap(),
            serde_json::to_string(&balanced.reason).unwrap()
        );
    }

    #[test]
    fn verdict_never_allows_and_never_denies_in_m0() {
        let engine = PolicyEngine::new();
        for action in SensitiveAction::ALL {
            let verdict = engine.evaluate(ApprovalMode::Balanced, &PolicyRequest::new(action, "t"));
            assert_ne!(verdict.decision, PolicyDecision::Allow);
            assert_ne!(verdict.decision, PolicyDecision::Deny);
        }
    }

    #[test]
    fn policy_request_and_verdict_round_trip_through_serde() {
        let request = PolicyRequest::new(SensitiveAction::Delete, "session-42");
        let json = serde_json::to_string(&request).unwrap();
        let back: PolicyRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(request, back);

        let verdict = PolicyVerdict {
            decision: PolicyDecision::Deny,
            reason: VerdictReason::HardGateStrictAsk,
        };
        let vjson = serde_json::to_string(&verdict).unwrap();
        let vback: PolicyVerdict = serde_json::from_str(&vjson).unwrap();
        assert_eq!(verdict, vback);
        // 三态决策线值与 audit 表 CHECK 约束同形。
        assert!(vjson.contains("\"deny\""));
    }

    #[test]
    fn engine_is_default_and_stateless() {
        // 无状态求值器：两个实例对同一输入产出相同结果。
        let a = PolicyEngine::new();
        let b = PolicyEngine;
        let request = PolicyRequest::new(SensitiveAction::Commit, "repo-x");
        assert_eq!(
            a.evaluate(ApprovalMode::Strict, &request),
            b.evaluate(ApprovalMode::Strict, &request)
        );
    }
}
