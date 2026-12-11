// SPDX-License-Identifier: MIT

//! 进程内事件总线（E3S6）。
//!
//! 设计约束：
//! - **不依赖 tauri / async runtime**：core 层用 `std::sync` 手卷，普通 `cargo test`
//!   无窗口即可单测扇出与订阅生命周期；ipc 层负责把领域事件桥接成 tauri-specta Event。
//! - 同步派发：M0 的持久化（rusqlite）与 provider 抽象都走同步模型，回调在发布者线程
//!   内联执行。桥接层的回调只做一次 tauri `emit`（不阻塞、不 await），不会形成重入死锁。
//! - 单订阅者回调 panic 不拖垮其他订阅者与发布者（`catch_unwind` 隔离）。

use std::sync::{Arc, Mutex, MutexGuard};

/// 订阅句柄：drop 即自动退订，防止回调持有已销毁对象（见 [`EventBus::subscribe`]）。
///
/// 句柄本身不持有总线引用，退订由 [`EventBus::unsubscribe`] 按 id 完成；调用方在
/// React 侧 effect cleanup / Rust 侧 drop guard 中显式退订。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SubscriptionId(pub u64);

/// 领域事件：core 层的单一事件词汇表，与 IPC 频道一一对应但不耦合传输层。
///
/// 命名对齐拆解文档 §4.2 的五个命名空间（stream / timeline / approval / audit / mcp）。
/// IPC 桥接层按变体映射到具体 tauri-specta 事件 payload，传输 DTO 不进 core。
#[derive(Debug, Clone, PartialEq)]
pub enum DomainEvent {
    /// `stream:chunk`：流式增量文本。
    StreamChunk {
        session_id: String,
        delta: String,
        seq: u32,
    },
    /// `stream:done`：一次流正常结束。
    StreamDone { session_id: String },
    /// `stream:error`：流异常终止（携带可诊断错误码与消息）。
    StreamError {
        session_id: String,
        code: String,
        message: String,
    },
    /// `timeline:event`：步骤节点（M0 仅 mock，真实事件 M1 接）。payload 为已序列化节点。
    Timeline {
        session_id: String,
        node_json: String,
    },
    /// `approval:request`：审批请求（M0 仅占位频道，M1 接 F3 真实拦截）。
    ApprovalRequest {
        request_id: String,
        action: String,
        target: String,
    },
    /// `audit:event`：审计实时投影。payload 为已序列化的 AuditEvent。
    Audit { event_json: String },
    /// `mcp:status`：MCP server 上下线/崩溃/重连。
    McpStatus {
        server_id: String,
        status: String,
        detail: Option<String>,
    },
    /// `board:status`：多 agent 看板快照（M2S9）。payload 为已序列化的
    /// `orchestr::board::BoardSnapshot`（camelCase JSON 字符串）。
    ///
    /// 与 timeline/audit 同构：core 总线不反向依赖顶层 `orchestr` 模块（否则与
    /// orchestr→core 单向依赖成环），故只携带字符串，强类型 DTO 转换集中在 ipc 层。
    BoardStatus {
        board_id: String,
        snapshot_json: String,
    },
}

/// 订阅回调：共享所有权，使派发快照可廉价克隆（见 [`EventBus::publish`]）。
type Subscriber = Arc<dyn Fn(&DomainEvent) + Send + Sync + 'static>;

struct Slot {
    id: SubscriptionId,
    callback: Subscriber,
}

// 回调是 trait object，只打印订阅 id。
impl std::fmt::Debug for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Slot").field("id", &self.id).finish()
    }
}

/// 进程内同步事件总线。作为 Tauri managed state 共享（内部可变，`Send + Sync`）。
pub struct EventBus {
    slots: Mutex<Vec<Slot>>,
    next_id: Mutex<u64>,
}

// 手写 Debug：订阅回调是 trait object 无 Debug 实现，只暴露可观测的订阅规模。
impl std::fmt::Debug for EventBus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventBus")
            .field("subscriber_count", &self.subscriber_count())
            .finish()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBus {
    /// 新建空总线。
    pub fn new() -> Self {
        Self {
            slots: Mutex::new(Vec::new()),
            next_id: Mutex::new(1),
        }
    }

    fn lock_slots(&self) -> MutexGuard<'_, Vec<Slot>> {
        // 本总线的临界区都极短（Vec 推送/枚举/回调派发），且回调在锁内不重新进总线，
        // 不会发生锁中毒后的合理恢复路径；中毒即视为进程状态损坏，expect 暴露 bug。
        self.slots.lock().expect("eventbus slots mutex poisoned")
    }

    /// 订阅事件。返回的 [`SubscriptionId`] 用于退订。
    ///
    /// 回调要求 `Send + Sync + 'static`，以便总线作为 managed state 跨线程共享。
    pub fn subscribe<F>(&self, callback: F) -> SubscriptionId
    where
        F: Fn(&DomainEvent) + Send + Sync + 'static,
    {
        let mut next = self
            .next_id
            .lock()
            .expect("eventbus next_id mutex poisoned");
        let id = SubscriptionId(*next);
        *next += 1;
        drop(next);

        self.lock_slots().push(Slot {
            id,
            callback: Arc::new(callback),
        });
        id
    }

    /// 按 id 退订。退订不存在的 id 是无害 no-op（cleanup 可重复调用）。
    pub fn unsubscribe(&self, id: SubscriptionId) {
        let mut slots = self.lock_slots();
        if let Some(pos) = slots.iter().position(|slot| slot.id == id) {
            slots.remove(pos);
        }
    }

    /// 当前订阅者数量（主要供测试与诊断）。
    pub fn subscriber_count(&self) -> usize {
        self.lock_slots().len()
    }

    /// 同步派发事件给所有订阅者。
    ///
    /// 先在锁内克隆回调列表再释放锁、随后派发，避免回调内再次 subscribe/unsubscribe
    /// 造成重入死锁。单个回调 panic 被 `catch_unwind` 隔离，不影响其余订阅者。
    pub fn publish(&self, event: &DomainEvent) {
        // Arc 克隆只增引用计数，快照与原总线共享同一回调，派发期间即使回调内
        // subscribe/unsubscribe 改动原 Vec 也不影响本次快照遍历。
        let snapshot: Vec<Slot> = self.lock_slots().iter().map(clone_slot).collect();
        for slot in snapshot {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                (slot.callback)(event);
            }));
            if outcome.is_err() {
                // 不向调用方传播订阅者 panic；E1S6 起接入 tracing 日志底座。
                tracing::error!(slot = ?slot.id, "eventbus subscriber panicked while handling event");
            }
        }
    }
}

/// 克隆一个订阅槽（Arc 共享回调，浅拷贝）。
fn clone_slot(slot: &Slot) -> Slot {
    Slot {
        id: slot.id,
        callback: Arc::clone(&slot.callback),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn publish_fans_out_to_all_subscribers() {
        let bus = EventBus::new();
        let hits = Arc::new(AtomicUsize::new(0));

        for _ in 0..3 {
            let hits = Arc::clone(&hits);
            bus.subscribe(move |_event| {
                hits.fetch_add(1, Ordering::SeqCst);
            });
        }

        bus.publish(&DomainEvent::StreamDone {
            session_id: "s1".to_string(),
        });
        assert_eq!(hits.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn unsubscribe_stops_delivery() {
        let bus = EventBus::new();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_inner = Arc::clone(&hits);
        let id = bus.subscribe(move |_event| {
            hits_inner.fetch_add(1, Ordering::SeqCst);
        });

        bus.publish(&DomainEvent::StreamDone {
            session_id: "s".to_string(),
        });
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        bus.unsubscribe(id);
        assert_eq!(bus.subscriber_count(), 0);
        bus.publish(&DomainEvent::StreamDone {
            session_id: "s".to_string(),
        });
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "unsubscribed callback must not fire again"
        );

        // 重复退订是 no-op，不 panic。
        bus.unsubscribe(id);
    }

    #[test]
    fn subscriber_receives_full_event_payload() {
        let bus = EventBus::new();
        let captured = Arc::new(Mutex::new(None::<DomainEvent>));
        let captured_inner = Arc::clone(&captured);
        bus.subscribe(move |event| {
            *captured_inner.lock().unwrap() = Some(event.clone());
        });

        let event = DomainEvent::StreamChunk {
            session_id: "s-42".to_string(),
            delta: "hello".to_string(),
            seq: 7,
        };
        bus.publish(&event);

        assert_eq!(captured.lock().unwrap().as_ref(), Some(&event));
    }

    #[test]
    fn panicking_subscriber_does_not_block_others() {
        let bus = EventBus::new();
        let survived = Arc::new(AtomicUsize::new(0));

        bus.subscribe(|_event| {
            panic!("subscriber failure must be isolated");
        });
        let survived_inner = Arc::clone(&survived);
        bus.subscribe(move |_event| {
            survived_inner.fetch_add(1, Ordering::SeqCst);
        });

        bus.publish(&DomainEvent::StreamDone {
            session_id: "s".to_string(),
        });
        assert_eq!(
            survived.load(Ordering::SeqCst),
            1,
            "healthy subscriber must still receive the event after a peer panics"
        );
        assert_eq!(
            bus.subscriber_count(),
            2,
            "panicked subscriber stays registered"
        );
    }

    #[test]
    fn reentrant_subscribe_inside_callback_does_not_deadlock() {
        let bus = Arc::new(EventBus::new());
        let bus_inner = Arc::clone(&bus);
        let nested = Arc::new(AtomicUsize::new(0));
        let nested_inner = Arc::clone(&nested);

        // 回调内再次订阅：验证 publish 已在派发前释放锁，不会自死锁。
        bus.subscribe(move |_event| {
            let nested_inner = Arc::clone(&nested_inner);
            bus_inner.subscribe(move |_e| {
                nested_inner.fetch_add(1, Ordering::SeqCst);
            });
        });

        bus.publish(&DomainEvent::StreamDone {
            session_id: "s".to_string(),
        });
        // 第一次派发时新订阅者尚未入列，故还没收到事件。
        assert_eq!(bus.subscriber_count(), 2);
        assert_eq!(nested.load(Ordering::SeqCst), 0);

        // 第二次派发：新订阅者生效。
        bus.publish(&DomainEvent::StreamDone {
            session_id: "s".to_string(),
        });
        assert_eq!(nested.load(Ordering::SeqCst), 1);
    }
}
