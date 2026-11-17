//! 对话运行时（E4S4）：把 [`ChatProvider`] 的流式输出经 [`EventBus`] 桥接成领域事件。
//!
//! 本模块是 IPC 层的**应用服务**：它持有一个具体 provider（M0 为离线 [`MockProvider``]，
//! E4S2 换成真实 adapter 注册表）、按会话维护取消令牌，并把 provider 的 [`StreamEvent`]
//! 翻译为 [`DomainEvent::StreamChunk`] / `StreamDone` / `StreamError`。命令层（commands.rs）
//! 只做参数校验与 AppError 映射，不直接触碰 provider，保持命令签名在替换后端时稳定。
//!
//! 设计约束：
//! - 所有面向前端的推送只走事件总线，`send_message` 本身不返回流式内容（契约见 §4.1）。
//! - 取消是协作式的：命令只翻转 [`CancellationToken`]，正在运行的流在下一个分片前停止。
//! - 取消不是错误：本地取消发 `StreamDone`（前端静默收尾），provider 错误才发 `StreamError`。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::core::eventbus::{DomainEvent, EventBus};
use crate::providers::cancel::CancellationToken;
use crate::providers::error::ProviderError;
use crate::providers::mock::MockProvider;
use crate::providers::provider::ChatProvider;
use crate::providers::types::{ChatMessage, ChatRequest, Role, StreamEvent};

/// M0 演示用固定模型 id，与 MockProvider 声明的模型一致；E4S2 改为从请求/配置取。
const MOCK_MODEL_ID: &str = "mock-model-1";

/// M0 演示用固定回复（含 Markdown，供前端验证基础 Markdown 渲染）。
const MOCK_REPLY: &str = "# Mock stream reply\n\nThis is an **offline** reply from the \
in-memory provider. It supports:\n\n- streaming delta assembly via the event bus\n- *cancellation* between chunks\n- a fenced code block:\n\n```rust\nfn main() {\n    \
println!(\"hello Merak\");\n}\n```\n\n> Retry re-runs the same deterministic request.";

/// 对话运行时，作为 Tauri managed state 共享（内部可变，`Send + Sync`）。
#[derive(Clone)]
pub struct ChatRuntime {
    inner: Arc<ChatRuntimeInner>,
}

struct ChatRuntimeInner {
    provider: MockProvider,
    bus: Arc<EventBus>,
    /// 按会话登记正在运行的取消令牌；流结束后移除。
    cancels: Mutex<HashMap<String, CancellationToken>>,
}

// 手写 Debug：provider 与 bus 都可 Debug，HashMap 也可，直接派生即可，
// 但保留显式实现以便日后替换为 trait-object provider 时不破坏派生。
impl std::fmt::Debug for ChatRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatRuntime")
            .field("provider", &self.inner.provider.id())
            .field(
                "active_sessions",
                &self.inner.cancels.lock().map(|m| m.len()),
            )
            .finish()
    }
}

impl ChatRuntime {
    /// 用离线 MockProvider 与共享事件总线构造运行时（M0 默认后端）。
    pub fn new_mock(bus: Arc<EventBus>) -> Self {
        Self {
            inner: Arc::new(ChatRuntimeInner {
                provider: MockProvider::new("mock", MOCK_REPLY),
                bus,
                cancels: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// 发送一条用户消息并异步流式回复。
    ///
    /// 立即返回（流在 tauri async runtime 的任务内运行）；同一会话已有流在跑时拒绝，
    /// 避免分片交错。空入参由命令层先拦截，这里做防御性校验。
    pub fn send_message(&self, session_id: &str, content: &str) -> Result<(), ProviderError> {
        if session_id.trim().is_empty() || content.trim().is_empty() {
            return Err(ProviderError::bad_request(
                "session_id and content must be non-empty",
            ));
        }

        let mut cancels = self
            .inner
            .cancels
            .lock()
            .expect("chat cancels mutex poisoned");
        if cancels.contains_key(session_id) {
            return Err(ProviderError::bad_request(
                "a stream is already running for this session",
            ));
        }
        let token = CancellationToken::new();
        cancels.insert(session_id.to_string(), token.clone());
        drop(cancels);

        let inner = Arc::clone(&self.inner);
        let session = session_id.to_string();
        let user_text = content.to_string();

        // tauri 2 自带 tokio runtime；spawn 让命令立即返回，分片经总线推送。
        tauri::async_runtime::spawn(async move {
            inner::run_stream(inner, session, user_text, token).await;
        });
        Ok(())
    }

    /// 请求取消某会话的流。令牌不存在视为无流可取消（幂等 no-op，返回 false）。
    pub fn cancel_stream(&self, session_id: &str) -> bool {
        let mut cancels = self
            .inner
            .cancels
            .lock()
            .expect("chat cancels mutex poisoned");
        match cancels.remove(session_id) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    }

    /// 当前登记的活跃流数量（主要供测试与诊断）。
    pub fn active_stream_count(&self) -> usize {
        self.inner
            .cancels
            .lock()
            .map(|m| m.len())
            .unwrap_or_default()
    }
}

/// 实际流式任务逻辑独立成模块内函数，便于在不 spawn 的情况下做确定性单测。
mod inner {
    use super::*;

    /// 跑一次完整流：校验 → 逐分片翻译事件 → 收尾（done/error）并清理取消登记。
    pub async fn run_stream(
        runtime: Arc<ChatRuntimeInner>,
        session_id: String,
        user_text: String,
        token: CancellationToken,
    ) {
        let request = ChatRequest::new(
            MOCK_MODEL_ID,
            vec![ChatMessage::text(Role::User, user_text)],
        );

        // 分片序号从 0 起，随每个 TextDelta 递增，满足断流重连的 seq 契约。
        let mut seq: u32 = 0;
        let bus = Arc::clone(&runtime.bus);
        let session_for_sink = session_id.clone();

        let result = runtime
            .provider
            .stream_chat(request, &token, &mut |event| {
                if let StreamEvent::TextDelta { delta } = event {
                    bus.publish(&DomainEvent::StreamChunk {
                        session_id: session_for_sink.clone(),
                        delta,
                        seq,
                    });
                    seq += 1;
                }
                // ToolCallDelta / Done 不在此处理：M0 无工具流，Done 统一在 result 后发。
            })
            .await;

        // 无论成功失败都先移除取消登记，避免泄漏句柄导致同会话无法再次发送。
        runtime
            .cancels
            .lock()
            .expect("chat cancels mutex poisoned")
            .remove(&session_id);

        match result {
            Ok(()) => runtime.bus.publish(&DomainEvent::StreamDone { session_id }),
            Err(err) => {
                if err.is_cancelled() {
                    // 本地主动停止：按正常收尾处理，前端不展示错误态。
                    runtime.bus.publish(&DomainEvent::StreamDone { session_id });
                } else {
                    runtime.bus.publish(&DomainEvent::StreamError {
                        session_id,
                        code: err.code().to_string(),
                        message: err.to_string(),
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// 收集总线上的 stream 事件，返回 (chunk 数, done 数, error 数)。
    fn install_counter(bus: &Arc<EventBus>) -> Arc<AtomicUsize> {
        let chunks = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&chunks);
        bus.subscribe(move |event| {
            if let DomainEvent::StreamChunk { .. } = event {
                c.fetch_add(1, Ordering::SeqCst);
            }
        });
        chunks
    }

    #[tokio::test]
    async fn empty_input_is_rejected_without_spawn() {
        let bus = Arc::new(EventBus::new());
        let rt = ChatRuntime::new_mock(bus);
        let err = rt
            .send_message("", "hi")
            .expect_err("empty session rejected");
        assert_eq!(err.code(), "provider.bad_request");
        assert_eq!(rt.active_stream_count(), 0);
    }

    #[tokio::test]
    async fn duplicate_session_is_rejected_while_stream_running() {
        let bus = Arc::new(EventBus::new());
        let rt = ChatRuntime::new_mock(bus);
        // 手动登记一个假活跃流，模拟"上一个还没结束"。
        rt.inner
            .cancels
            .lock()
            .unwrap()
            .insert("s-busy".to_string(), CancellationToken::new());

        let err = rt
            .send_message("s-busy", "hello")
            .expect_err("concurrent stream rejected");
        assert_eq!(err.code(), "provider.bad_request");
    }

    #[tokio::test]
    async fn run_stream_emits_chunks_then_done_and_cleans_registry() {
        let bus = Arc::new(EventBus::new());
        let chunks = install_counter(&bus);
        let done = Arc::new(AtomicUsize::new(0));
        let d = Arc::clone(&done);
        bus.subscribe(move |event| {
            if let DomainEvent::StreamDone { .. } = event {
                d.fetch_add(1, Ordering::SeqCst);
            }
        });

        let runtime = ChatRuntime::new_mock(Arc::clone(&bus));
        let token = CancellationToken::new();
        runtime
            .inner
            .cancels
            .lock()
            .unwrap()
            .insert("s1".to_string(), token.clone());

        inner::run_stream(
            Arc::clone(&runtime.inner),
            "s1".to_string(),
            "hello".to_string(),
            token,
        )
        .await;

        // Mock 回复按空格切多个词，至少有若干 chunk；最终恰好一个 done。
        assert!(chunks.load(Ordering::SeqCst) > 1);
        assert_eq!(done.load(Ordering::SeqCst), 1);
        assert_eq!(runtime.active_stream_count(), 0, "cancel registry cleaned");
    }

    #[tokio::test]
    async fn cancelled_stream_ends_with_done_not_error() {
        let bus = Arc::new(EventBus::new());
        let errors = Arc::new(AtomicUsize::new(0));
        let e = Arc::clone(&errors);
        bus.subscribe(move |event| {
            if matches!(event, DomainEvent::StreamError { .. }) {
                e.fetch_add(1, Ordering::SeqCst);
            }
        });

        let runtime = ChatRuntime::new_mock(Arc::clone(&bus));
        let token = CancellationToken::new();
        token.cancel(); // 预取消：mock 在产出任何分片前即停。

        inner::run_stream(
            Arc::clone(&runtime.inner),
            "s2".to_string(),
            "hello".to_string(),
            token,
        )
        .await;

        assert_eq!(errors.load(Ordering::SeqCst), 0, "cancel is not an error");
    }

    #[test]
    fn cancel_stream_is_idempotent_and_reports_presence() {
        let bus = Arc::new(EventBus::new());
        let rt = ChatRuntime::new_mock(bus);
        // 无活跃流：返回 false 且不 panic。
        assert!(!rt.cancel_stream("ghost"));

        rt.inner
            .cancels
            .lock()
            .unwrap()
            .insert("s3".to_string(), CancellationToken::new());
        assert!(rt.cancel_stream("s3"));
        assert!(!rt.cancel_stream("s3"), "second cancel is a no-op");
    }
}
