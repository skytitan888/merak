// SPDX-License-Identifier: MIT

//! 浏览器人工接管与动作闸门（M2S16）。
//!
//! 解决「一键把浏览器控制交还用户、接管期间 agent 动作暂停、恢复后继续」的需求，且不另造
//! 安全通道：本模块只负责**控制权状态机**与**动作前置闸门**，高危动作的策略/人工审批在
//! [`super::approval`] 复用 M1 的 `PolicyEngine` 与共享 `ApprovalRegistry`。
//!
//! 状态机（平台无关、纯同步、可离线穷举单测）：
//! - [`TakeoverState`]：`Idle`（agent 可自动操作）↔ `HumanControl`（人独占浏览器）。
//! - [`BrowserTakeover::begin`] / [`BrowserTakeover::end`] 是仅有的两个迁移点，重复/越序
//!   迁移返回稳定错误，绝不静默成功；每次迁移都落审计（见下文审计链）。
//!
//! 动作暂停保证（无隐藏动作）：
//! - 动作执行经 [`BrowserActionGate::authorize`] 这一接缝。组合实现
//!   （[`super::approval::BrowserControlGate`]）在每个动作前先
//!   [`BrowserTakeover::wait_for_agent_control`]：处于 `HumanControl` 时挂起等待，人点「恢复」
//!   经 `watch` 通道电平翻转唤醒后继续，等待期间**绝不**向浏览器发任何 CDP 命令。
//! - [`BrowserTakeover::ensure_agent_control`] 提供不挂起的立即失败关闭入口：接管中直接返回
//!   `cdp.takeover_active`，供不允许等待的调用点使用。
//!
//! 审计链（可在审计导出中还原一次接管的完整生命周期，不新增审计枚举——`action` 是自由字符串）：
//! - `browser.takeover.begin`（decision=ask，result=pending）：人开始接管，agent 让权；
//! - `browser.takeover.end`（decision=allow，result=ok）：人恢复，控制权交还 agent。
//!   审计写失败只告警、不阻断接管本身（对齐 run 检查点旁路审计：可观测性不能让主操作不可用）。
//!
//! 分层：状态机与闸门是 tauri-free 领域层；等待唤醒用电平触发的 `tokio::sync::watch`
//! （通道值即「是否人工控制」布尔），不引入新依赖（tokio 已是运行时基座）。
//! 选 `watch` 而非边沿触发的 `Notify`：`Notify::notified()` 首次 await 在无存储许可时会立即就绪，
//! 做条件等待必须配合额外状态机，极易写出虚假通过；`watch` 的值即条件，`changed()` 仅在值真正
//! 翻转时就绪，循环复查 `borrow()` 即可同时获得正确挂起与唤醒不丢失。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::watch;

use crate::core::audit::{AuditEntry, AuditStore, PolicyDecision};

use super::action::BrowserAction;
use super::error::{CdpError, CdpResult};

/// 浏览器控制权状态：agent 自动操作，或人正在独占接管。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TakeoverState {
    /// agent 可经动作执行器自动操作浏览器（默认）。
    #[default]
    Idle,
    /// 人正在手动控制浏览器；agent 动作必须暂停，不发出任何隐藏动作。
    HumanControl,
}

/// 接管状态机的迁移错误（稳定码，供调用方/测试按码断言，不依赖 Display）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeoverError {
    /// 未处于人工接管却请求恢复（越序迁移）。
    NotActive,
    /// 已处于人工接管却再次请求接管（重复迁移）。
    AlreadyActive,
}

impl TakeoverError {
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            TakeoverError::NotActive => "cdp.takeover_not_active",
            TakeoverError::AlreadyActive => "cdp.takeover_already_active",
        }
    }
}

impl std::fmt::Display for TakeoverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TakeoverError::NotActive => {
                f.write_str("browser is not under manual control; nothing to resume")
            }
            TakeoverError::AlreadyActive => {
                f.write_str("browser is already under manual human control")
            }
        }
    }
}

impl std::error::Error for TakeoverError {}

/// 浏览器人工接管控制机：持有控制权状态、唤醒通道与审计句柄，以 `Arc` 共享给动作执行路径。
#[derive(Clone)]
pub struct BrowserTakeover {
    port: u16,
    state: Arc<Mutex<TakeoverState>>,
    /// 电平触发的控制权通道：值 `true` = 人工接管中。`begin/end` 翻转值，等待方订阅 `changed()`。
    control_tx: watch::Sender<bool>,
    /// 等待方用的接收端克隆（每次等待克隆一份，避免共享接收端的游标竞争）。
    control_rx: watch::Receiver<bool>,
    audit: Arc<AuditStore>,
    next_seq: Arc<AtomicU64>,
}

impl std::fmt::Debug for BrowserTakeover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserTakeover")
            .field("port", &self.port)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl BrowserTakeover {
    /// 在给定回环端口与共享审计仓储上装配接管控制机（初始 `Idle`，通道值 `false`）。
    #[must_use]
    pub fn new(port: u16, audit: Arc<AuditStore>) -> Self {
        let (control_tx, control_rx) = watch::channel(false);
        Self {
            port,
            state: Arc::new(Mutex::new(TakeoverState::Idle)),
            control_tx,
            control_rx,
            audit,
            next_seq: Arc::new(AtomicU64::new(1)),
        }
    }

    /// 当前控制权状态（快照）。
    #[must_use]
    pub fn state(&self) -> TakeoverState {
        *self
            .state
            .lock()
            .expect("takeover state mutex not poisoned")
    }

    /// 浏览器回环 CDP 端口（供组合闸门构造带端口的 [`CdpError`]）。
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// 是否正处于人工接管。
    #[must_use]
    pub fn is_human_control(&self) -> bool {
        self.state() == TakeoverState::HumanControl
    }

    fn next_audit_id(&self, action: &str) -> String {
        let seq = self.next_seq.fetch_add(1, Ordering::SeqCst);
        format!("cdp-{action}-{seq}")
    }

    /// 旁路落一条接管审计；失败只告警，不改变控制权状态。
    fn record(&self, action: &str, decision: PolicyDecision, result: &str) {
        let entry = AuditEntry {
            id: self.next_audit_id(action),
            action: action.to_string(),
            target: format!("browser:port:{}", self.port),
            decision,
            result: result.to_string(),
            // 浏览器自动化不绑定聊天会话：归属由 target 的端口承载。
            session_id: None,
            checkpoint_id: None,
        };
        if let Err(err) = self.audit.record(entry) {
            tracing::warn!(error = %err, action, port = self.port, "browser takeover audit failed; control state kept");
        }
    }

    /// 进入人工接管：agent 让权，后续动作在闸门处暂停。重复接管返回 `AlreadyActive`。
    pub fn begin(&self) -> Result<(), TakeoverError> {
        let mut guard = self
            .state
            .lock()
            .expect("takeover state mutex not poisoned");
        if *guard == TakeoverState::HumanControl {
            return Err(TakeoverError::AlreadyActive);
        }
        *guard = TakeoverState::HumanControl;
        drop(guard);
        // 电平翻转到「人工控制」；仅在锁内改完状态机后翻转，接收方读到的与状态机一致。
        self.control_tx.send_replace(true);
        // 决策=ask（等待人让回控制权）、result=pending，与工具审批的「待人工」语义对齐。
        self.record("browser.takeover.begin", PolicyDecision::Ask, "pending");
        Ok(())
    }

    /// 恢复 agent 控制：电平翻回 `false`，唤醒所有暂停中的动作任务。未接管时返回 `NotActive`。
    pub fn end(&self) -> Result<(), TakeoverError> {
        let mut guard = self
            .state
            .lock()
            .expect("takeover state mutex not poisoned");
        if *guard == TakeoverState::Idle {
            return Err(TakeoverError::NotActive);
        }
        *guard = TakeoverState::Idle;
        drop(guard);
        // 先改状态机再翻转电平，保证被唤醒者读到的一定是 Idle（watch 携带值，唤醒不丢状态）。
        self.control_tx.send_replace(false);
        self.record("browser.takeover.end", PolicyDecision::Allow, "ok");
        Ok(())
    }

    /// 立即断言当前为 agent 控制；接管中失败关闭（不挂起），返回稳定 `cdp.takeover_active`。
    pub fn ensure_agent_control(&self) -> CdpResult<()> {
        if self.is_human_control() {
            return Err(CdpError::TakeoverActive {
                port: self.port,
                detail: "manual human takeover is active".into(),
            });
        }
        Ok(())
    }

    /// 若处于人工接管则挂起，直到人恢复（[`BrowserTakeover::end`] 翻转电平）；否则立即返回。
    ///
    /// 用电平触发的 `watch` 做条件等待，规避 `Notify` 的边沿陷阱：
    /// - 进入时先 `borrow()` 读当前值，仅在确为「人工控制」时才等待——无虚假通过；
    /// - `changed()` 只在通道值真正翻转时就绪，每次唤醒回到循环复查 `borrow()`，防虚假唤醒；
    /// - 用独立克隆的接收端，多个等待任务各持各的游标，互不抢消息；
    /// - 发送端随 `self` 存活，`changed()` 仅在发送端全部 drop 时报错，此时以「不再等待」收尾
    ///   （保守失败关闭由上层 `authorize` 的后续审批/错误路径兜住，本函数不吞状态语义）。
    pub async fn wait_for_agent_control(&self) {
        let mut rx = self.control_rx.clone();
        while *rx.borrow() {
            if rx.changed().await.is_err() {
                break;
            }
        }
    }
}

/// 浏览器动作前置闸门：每个 [`BrowserAction`] 发出前的统一授权接缝。
///
/// 组合实现 [`super::approval::BrowserControlGate`] 先等人接管结束，再做策略/人工审批；
/// 测试可用 [`AllowAllGate`] 旁路。实现必须 `Send + Sync` 以跨动作任务共享。
#[async_trait::async_trait]
pub trait BrowserActionGate: Send + Sync {
    /// 授权一个动作；返回 `Ok(())` 放行，返回 `Err` 时动作绝不执行（失败关闭、机械停机）。
    async fn authorize(&self, action: &BrowserAction) -> CdpResult<()>;
}

/// 全放行闸门：不接管、不审批，仅供离线单测动作执行器与作为无装配默认。
#[derive(Debug, Clone, Copy, Default)]
pub struct AllowAllGate;

#[async_trait::async_trait]
impl BrowserActionGate for AllowAllGate {
    async fn authorize(&self, _action: &BrowserAction) -> CdpResult<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::audit::AuditFilter;
    use crate::core::storage::Db;

    fn takeover() -> (BrowserTakeover, Arc<Db>) {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let audit = Arc::new(AuditStore::new(Arc::clone(&db)));
        (BrowserTakeover::new(9222, audit), db)
    }

    #[test]
    fn default_state_is_idle_and_lifecycle_transitions_hold() {
        let (takeover, db) = takeover();
        assert_eq!(takeover.state(), TakeoverState::Idle);
        assert!(!takeover.is_human_control());

        takeover.begin().unwrap();
        assert_eq!(takeover.state(), TakeoverState::HumanControl);
        assert!(takeover.is_human_control());
        assert!(takeover.ensure_agent_control().is_err());

        // 重复接管被拒，状态不变。
        let dup = takeover.begin().unwrap_err();
        assert_eq!(dup, TakeoverError::AlreadyActive);
        assert_eq!(dup.code(), "cdp.takeover_already_active");

        takeover.end().unwrap();
        assert_eq!(takeover.state(), TakeoverState::Idle);
        assert!(takeover.ensure_agent_control().is_ok());

        // 未接管时恢复被拒。
        let not_active = takeover.end().unwrap_err();
        assert_eq!(not_active, TakeoverError::NotActive);
        assert_eq!(not_active.code(), "cdp.takeover_not_active");

        // 两次迁移各落一条审计（begin=ask/pending，end=allow/ok）。
        let store = AuditStore::new(db);
        let all = store.query(&AuditFilter::default(), 50).unwrap();
        let begins = all
            .iter()
            .filter(|r| r.action == "browser.takeover.begin")
            .count();
        let ends = all
            .iter()
            .filter(|r| r.action == "browser.takeover.end")
            .count();
        assert_eq!(begins, 1);
        assert_eq!(ends, 1);
        let begin = all
            .iter()
            .find(|r| r.action == "browser.takeover.begin")
            .unwrap();
        assert_eq!(begin.decision, PolicyDecision::Ask);
        assert_eq!(begin.result, "pending");
        assert_eq!(begin.target, "browser:port:9222");
    }

    #[test]
    fn ensure_agent_control_fail_closed_error_code() {
        let (takeover, _db) = takeover();
        takeover.begin().unwrap();
        let err = takeover.ensure_agent_control().unwrap_err();
        assert_eq!(err.code(), "cdp.takeover_active");
        assert_eq!(err.port(), Some(9222));
    }

    #[tokio::test]
    async fn wait_resumes_when_human_ends_takeover() {
        let (takeover, _db) = takeover();
        takeover.begin().unwrap();
        let probe = takeover.clone();
        // 接管中：后台任务在闸门处挂起。
        let waiter = tokio::spawn(async move {
            probe.wait_for_agent_control().await;
            probe.ensure_agent_control()
        });
        // 给挂起一点时间，然后人恢复。
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(takeover.is_human_control());
        takeover.end().unwrap();
        let result = tokio::time::timeout(std::time::Duration::from_secs(2), waiter)
            .await
            .expect("waiter must be woken by end()")
            .expect("spawned task joins");
        assert!(result.is_ok(), "after resume the agent gate passes");
    }

    #[tokio::test]
    async fn wait_returns_immediately_when_idle() {
        let (takeover, _db) = takeover();
        // 未接管：立即返回，不挂起。
        tokio::time::timeout(
            std::time::Duration::from_millis(50),
            takeover.wait_for_agent_control(),
        )
        .await
        .expect("idle wait must resolve immediately");
    }

    #[tokio::test]
    async fn no_lost_wakeup_when_end_races_before_wait() {
        let (takeover, _db) = takeover();
        takeover.begin().unwrap();
        // 模拟动作任务在 await 前就克隆好接收端（注册对翻转的观察），再 end()——电平翻转不得丢失。
        let mut rx = takeover.control_rx.clone();
        assert!(takeover.is_human_control());
        takeover.end().unwrap();
        // 已注册的接收端必须能等到这次 true→false 翻转，而非错过后永久挂起。
        tokio::time::timeout(std::time::Duration::from_secs(2), rx.changed())
            .await
            .expect("watch receiver registered before end() must observe the flip")
            .expect("watch channel stays open while takeover is alive");
        assert!(!*rx.borrow(), "level must flip back to agent control");
        // 状态已是 Idle，下一轮 wait 直接通过。
        takeover.wait_for_agent_control().await;
    }

    #[tokio::test]
    async fn allow_all_gate_always_authorizes() {
        let gate = AllowAllGate;
        let action = BrowserAction::Navigate {
            url: "https://example.test".into(),
        };
        assert!(gate.authorize(&action).await.is_ok());
    }

    #[test]
    fn takeover_error_display_and_code_are_stable() {
        assert_eq!(
            TakeoverError::AlreadyActive.code(),
            "cdp.takeover_already_active"
        );
        assert_eq!(TakeoverError::NotActive.code(), "cdp.takeover_not_active");
        assert!(TakeoverError::AlreadyActive
            .to_string()
            .contains("already under manual"));
    }
}
