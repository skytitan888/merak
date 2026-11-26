// SPDX-License-Identifier: MIT

//! 对话运行时（E4S4/E4S2）：把 [`ChatProvider`] 的流式输出经 [`EventBus`] 桥接成领域事件。
//!
//! 本模块是 IPC 层的**应用服务**：它持有一个 [`ChatProvider`] trait object（离线
//! [`MockProvider`] 或经 [`super::ProviderRegistry`] 装配的真实 adapter）、按会话维护取消令牌，
//! 并把 provider 的 [`StreamEvent`] 翻译为 [`DomainEvent::StreamChunk`] / `StreamDone` /
//! `StreamError`。命令层（commands.rs）只做参数校验与 AppError 映射，不直接触碰 provider，
//! 保持命令签名在替换后端时稳定。
//!
//! 设计约束：
//! - 所有面向前端的推送只走事件总线，`send_message` 本身不返回流式内容（契约见 §4.1）。
//! - 取消是协作式的：命令只翻转 [`CancellationToken`]，正在运行的流在下一个分片前停止。
//! - 取消不是错误：本地取消发 `StreamDone`（前端静默收尾），provider 错误才发 `StreamError`。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::core::eventbus::{DomainEvent, EventBus};
use crate::core::session::{Role as SessionRole, SessionStore};
use crate::providers::cancel::CancellationToken;
use crate::providers::error::{ProviderError, ProviderResult};
use crate::providers::mock::MockProvider;
use crate::providers::provider::ChatProvider;
use crate::providers::types::{ChatMessage, ChatRequest, Role, StreamEvent};

/// 后端解析结果：provider trait object 与其模型 id 的组合。
pub type ResolvedProvider = (Arc<dyn ChatProvider>, String);

/// 对话后端解析接缝：按当前激活配置返回要使用的 provider trait object 与模型 id。
///
/// 生产实现（见 `super::provider_registry`）组合配置存储与运行时注册表：
/// 有激活 provider 且仍已装配时返回真实 adapter（`Some`），未配置激活项时返回 `None`，
/// 由 `ChatRuntime` 回落其构造期内置 mock。抽成 trait 让路由逻辑可在普通单测里用
/// 确定性替身覆盖，无需 HTTP/密钥/窗口。
#[async_trait]
pub trait ChatBackend: Send + Sync {
    /// 解析本次发送应使用的 (provider, model)；无激活 provider 返回 `None`（回落 mock）。
    /// 激活项已失效或缺省模型等不可恢复问题以 [`ProviderError`] 显式上抛，不静默吞掉。
    async fn resolve(&self) -> ProviderResult<Option<ResolvedProvider>>;
}

/// M0 演示用固定模型 id，与 MockProvider 声明的模型一致；真实 provider 从配置取模型。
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
    /// 当前默认 provider（trait object）：mock 或注册表选定的真实 adapter。
    provider: Arc<dyn ChatProvider>,
    /// 默认 provider 的模型 id；mock 固定，真实 provider 来自其配置 default_model。
    model: String,
    bus: Arc<EventBus>,
    /// 按会话登记正在运行的取消令牌；流结束后移除。
    cancels: Mutex<HashMap<String, CancellationToken>>,
    /// 可选会话仓储：装配后，用户消息在命令层落库、assistant 完整回复在流收尾时落库（E4S5）。
    /// None 时运行时退化为 E4S4 的纯事件模式（单测与未接库的装配用）。
    store: Option<Arc<SessionStore>>,
    /// 可选动态后端：装配后按当前激活 provider 解析真实 adapter；None 恒用构造期固定 provider（mock）。
    backend: Option<Arc<dyn ChatBackend>>,
}

impl std::fmt::Debug for ChatRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatRuntime")
            .field("provider", &self.inner.provider.id())
            .field("model", &self.inner.model)
            .field(
                "active_sessions",
                &self.inner.cancels.lock().map(|m| m.len()),
            )
            .finish()
    }
}

impl ChatRuntime {
    /// 用离线 MockProvider 与共享事件总线构造运行时（无配置/测试默认后端）。
    pub fn new_mock(bus: Arc<EventBus>) -> Self {
        Self {
            inner: Arc::new(ChatRuntimeInner {
                provider: Arc::new(MockProvider::new("mock", MOCK_REPLY)),
                model: MOCK_MODEL_ID.to_string(),
                bus,
                cancels: Mutex::new(HashMap::new()),
                store: None,
                backend: None,
            }),
        }
    }

    /// 用指定 provider trait object 与模型 id 构造（真实 adapter 路径）。
    pub fn with_provider(
        bus: Arc<EventBus>,
        provider: Arc<dyn ChatProvider>,
        model: String,
    ) -> Self {
        Self {
            inner: Arc::new(ChatRuntimeInner {
                provider,
                model,
                bus,
                cancels: Mutex::new(HashMap::new()),
                store: None,
                backend: None,
            }),
        }
    }

    /// 注入会话仓储，开启消息持久化（E4S5）。返回新运行时（Arc 内部共享，原引用不受影响）。
    #[must_use]
    pub fn with_store(mut self, store: Arc<SessionStore>) -> Self {
        // inner 是 Arc：这里取可变需要先确保唯一；运行时在装配早期、尚无克隆时调用，
        // 若已被共享则用 get_mut 失败兜底为新建 inner（拷贝轻量句柄）。
        match Arc::get_mut(&mut self.inner) {
            Some(inner) => inner.store = Some(store),
            None => {
                let inner = ChatRuntimeInner {
                    provider: Arc::clone(&self.inner.provider),
                    model: self.inner.model.clone(),
                    bus: Arc::clone(&self.inner.bus),
                    cancels: Mutex::new(HashMap::new()),
                    store: Some(store),
                    backend: self.inner.backend.clone(),
                };
                self.inner = Arc::new(inner);
            }
        }
        self
    }

    /// 注入动态后端解析器，开启「按激活 provider 路由真实 adapter、无激活回落 mock」（M0 集成）。
    /// 与 [`Self::with_store`] 同构：装配早期尚无克隆时直接改，否则兜底新建 inner。
    #[must_use]
    pub fn with_backend(mut self, backend: Arc<dyn ChatBackend>) -> Self {
        match Arc::get_mut(&mut self.inner) {
            Some(inner) => inner.backend = Some(backend),
            None => {
                let inner = ChatRuntimeInner {
                    provider: Arc::clone(&self.inner.provider),
                    model: self.inner.model.clone(),
                    bus: Arc::clone(&self.inner.bus),
                    cancels: Mutex::new(HashMap::new()),
                    store: self.inner.store.clone(),
                    backend: Some(backend),
                };
                self.inner = Arc::new(inner);
            }
        }
        self
    }

    /// 当前默认 provider 的稳定 id（诊断/测试用；装配动态后端后此值是构造期兜底 mock 的 id）。
    pub fn provider_id(&self) -> &str {
        self.inner.provider.id()
    }

    /// 发送一条用户消息并异步流式回复。
    ///
    /// 立即返回（流在 tauri async runtime 的任务内运行）；同一会话已有流在跑时拒绝，
    /// 避免分片交错。空入参由命令层先拦截，这里做防御性校验。装配动态后端时，先按当前
    /// 激活 provider 解析真实 adapter，未激活/未命中则回落构造期的 mock。
    pub async fn send_message(&self, session_id: &str, content: &str) -> ProviderResult<()> {
        let (provider, model) = match &self.inner.backend {
            Some(backend) => match backend.resolve().await? {
                Some(resolved) => resolved,
                None => (self.inner.provider.clone(), self.inner.model.clone()),
            },
            None => (self.inner.provider.clone(), self.inner.model.clone()),
        };
        self.send_message_on(provider, &model, session_id, content)
    }

    /// 在指定 provider 上发送（供多 provider 选择路径；model 为空回落运行时默认模型）。
    pub fn send_message_on(
        &self,
        provider: Arc<dyn ChatProvider>,
        model: &str,
        session_id: &str,
        content: &str,
    ) -> Result<(), ProviderError> {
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
        let model = if model.trim().is_empty() {
            self.inner.model.clone()
        } else {
            model.to_string()
        };

        // tauri 2 自带 tokio runtime；spawn 让命令立即返回，分片经总线推送。
        tauri::async_runtime::spawn(async move {
            inner::run_stream(inner, provider, model, session, user_text, token).await;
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
        provider: Arc<dyn ChatProvider>,
        model: String,
        session_id: String,
        user_text: String,
        token: CancellationToken,
    ) {
        let request = ChatRequest::new(model, vec![ChatMessage::text(Role::User, user_text)]);

        // 分片序号从 0 起，随每个 TextDelta 递增，满足断流重连的 seq 契约。
        let mut seq: u32 = 0;
        let bus = Arc::clone(&runtime.bus);
        let session_for_sink = session_id.clone();
        // 累积 assistant 全文用于落库（事件仍逐片推送，前端不依赖这里的缓冲）。
        let mut assistant_text = String::new();

        let result = provider
            .stream_chat(request, &token, &mut |event| match event {
                StreamEvent::TextDelta { delta } => {
                    assistant_text.push_str(&delta);
                    bus.publish(&DomainEvent::StreamChunk {
                        session_id: session_for_sink.clone(),
                        delta,
                        seq,
                    });
                    seq += 1;
                }
                // ToolCallDelta：M0 对话流暂不渲染工具分片（E5 工具链在 MCP 侧独立承接），
                // 这里忽略但不报错；Done 统一在 result 收尾处理。
                StreamEvent::ToolCallDelta { .. } => {}
                StreamEvent::Done { .. } => {}
            })
            .await;

        // 无论成功失败都先移除取消登记，避免泄漏句柄导致同会话无法再次发送。
        runtime
            .cancels
            .lock()
            .expect("chat cancels mutex poisoned")
            .remove(&session_id);

        match result {
            Ok(()) => {
                persist_assistant(&runtime, &session_id, &assistant_text);
                runtime.bus.publish(&DomainEvent::StreamDone { session_id });
            }
            Err(err) => {
                if err.is_cancelled() {
                    // 本地主动停止：按正常收尾处理，前端不展示错误态；已产出的部分回复仍落库。
                    persist_assistant(&runtime, &session_id, &assistant_text);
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

    /// 把完整（或取消时的部分）assistant 回复落库；无仓储/空文本跳过，存储故障只记录不打断收尾
    /// （事件已推送，持久化失败不应让前端流挂起；E1S6 起经 tracing 落日志文件）。
    fn persist_assistant(runtime: &Arc<ChatRuntimeInner>, session_id: &str, text: &str) {
        if let Some(store) = &runtime.store {
            if !text.is_empty() {
                if let Err(err) = store.append_message(session_id, SessionRole::Assistant, text) {
                    tracing::warn!(session_id = %session_id, error = %err, "chat runtime: persist assistant message failed");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::session::SessionArchiveScope;
    use crate::core::storage::Db;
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

    /// 订阅下一次 StreamDone，返回在该事件派发时完成的 oneshot 接收端。
    ///
    /// spawn 出去的流任务跑在 tauri 的 tokio runtime 上，测试用它做确定性同步
    /// （而不是 yield_now 轮询）；persist_assistant 在发 Done 之前执行，故 Done 到达即可断言落库。
    fn wait_for_stream_done(bus: &Arc<EventBus>) -> tokio::sync::oneshot::Receiver<()> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let done_slot = std::sync::Mutex::new(Some(tx));
        bus.subscribe(move |event| {
            if matches!(event, DomainEvent::StreamDone { .. }) {
                if let Some(tx) = done_slot.lock().unwrap_or_else(|p| p.into_inner()).take() {
                    let _ = tx.send(());
                }
            }
        });
        rx
    }

    #[tokio::test]
    async fn empty_input_is_rejected_without_spawn() {
        let bus = Arc::new(EventBus::new());
        let rt = ChatRuntime::new_mock(bus);
        let err = rt
            .send_message("", "hi")
            .await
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
            .await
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

        let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new("mock", MOCK_REPLY));
        inner::run_stream(
            Arc::clone(&runtime.inner),
            provider,
            MOCK_MODEL_ID.to_string(),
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

        let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new("mock", MOCK_REPLY));
        inner::run_stream(
            Arc::clone(&runtime.inner),
            provider,
            MOCK_MODEL_ID.to_string(),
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

    #[test]
    fn with_provider_exposes_its_id_and_model() {
        let bus = Arc::new(EventBus::new());
        let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new("agnes-mock", "x"));
        let rt = ChatRuntime::with_provider(bus, provider, "agnes-3.0-flash".to_string());
        assert_eq!(rt.provider_id(), "agnes-mock");
        assert_eq!(rt.inner.model, "agnes-3.0-flash");
    }

    #[tokio::test]
    async fn completed_stream_persists_full_assistant_message() {
        let bus = Arc::new(EventBus::new());
        let db = Arc::new(Db::open_in_memory().unwrap());
        let store = Arc::new(SessionStore::new(Arc::clone(&db)));
        let session = store.create_session(None).unwrap();

        let runtime = ChatRuntime::new_mock(bus).with_store(Arc::clone(&store));
        let token = CancellationToken::new();
        let provider: Arc<dyn ChatProvider> = Arc::new(MockProvider::new("mock", MOCK_REPLY));
        inner::run_stream(
            Arc::clone(&runtime.inner),
            provider,
            MOCK_MODEL_ID.to_string(),
            session.id.clone(),
            "hello".to_string(),
            token,
        )
        .await;

        // 重启等价读取：assistant 全文作为一条消息落库（用户消息由命令层负责，不在此测）。
        let msgs = store.list_messages(&session.id).unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].role, SessionRole::Assistant);
        assert_eq!(msgs[0].content, MOCK_REPLY);
        // 落库后摘要消息计数同步为 1。
        assert_eq!(
            store
                .list_sessions(None, SessionArchiveScope::Active)
                .unwrap()[0]
                .message_count,
            1
        );
    }

    /// 确定性 ChatBackend 替身：按预设结果决定回落 mock / 注入真实 provider / 报错。
    struct StubBackend {
        outcome: std::sync::Mutex<ProviderResult<Option<ResolvedProvider>>>,
    }

    impl StubBackend {
        fn new(outcome: ProviderResult<Option<ResolvedProvider>>) -> Self {
            Self {
                outcome: std::sync::Mutex::new(outcome),
            }
        }
    }

    #[async_trait]
    impl ChatBackend for StubBackend {
        async fn resolve(&self) -> ProviderResult<Option<ResolvedProvider>> {
            // 取出预设结果（测试单线程访问，poison 不影响断言意图）。
            let mut guard = self.outcome.lock().unwrap_or_else(|p| p.into_inner());
            // 用一个占位错误把旧值换出来（ProviderError 无 Default，先放一个再替换）。
            let placeholder = Err(ProviderError::Unknown {
                message: "stub consumed".to_string(),
            });
            std::mem::replace(&mut *guard, placeholder)
        }
    }

    #[tokio::test]
    async fn backend_resolving_none_falls_back_to_construction_mock() {
        let bus = Arc::new(EventBus::new());
        let done = wait_for_stream_done(&bus);
        let runtime = ChatRuntime::new_mock(Arc::clone(&bus))
            .with_backend(Arc::new(StubBackend::new(Ok(None))));

        let db = Arc::new(Db::open_in_memory().unwrap());
        let store = Arc::new(SessionStore::new(Arc::clone(&db)));
        let session = store.create_session(None).unwrap();
        let runtime = runtime.with_store(Arc::clone(&store));

        // 无后端命中时不报错：回落到构造期 MockProvider，流正常收尾。
        runtime
            .send_message(&session.id, "hello")
            .await
            .expect("mock fallback sends successfully");
        // 确定性等待 spawn 的流任务收尾（persist_assistant 在发 Done 前完成）。
        done.await.expect("stream done emitted");
        let msgs = store.list_messages(&session.id).unwrap();
        assert!(
            msgs.iter()
                .any(|m| m.role == SessionRole::Assistant && m.content == MOCK_REPLY),
            "fallback mock reply persisted"
        );
    }

    #[tokio::test]
    async fn backend_resolving_some_routes_to_injected_provider() {
        let bus = Arc::new(EventBus::new());
        let done = wait_for_stream_done(&bus);
        // 注入一个回复内容独特的 MockProvider，验证路由确实走到它而非构造期 mock。
        let injected_reply = "INJECTED-PROVIDER-REPLY";
        let injected: Arc<dyn ChatProvider> =
            Arc::new(MockProvider::new("injected", injected_reply));
        let runtime = ChatRuntime::new_mock(Arc::clone(&bus)).with_backend(Arc::new(
            StubBackend::new(Ok(Some((injected, "injected-model".to_string())))),
        ));

        let db = Arc::new(Db::open_in_memory().unwrap());
        let store = Arc::new(SessionStore::new(Arc::clone(&db)));
        let session = store.create_session(None).unwrap();
        let runtime = runtime.with_store(Arc::clone(&store));

        runtime
            .send_message(&session.id, "hello")
            .await
            .expect("injected provider sends successfully");
        done.await.expect("stream done emitted");
        let msgs = store.list_messages(&session.id).unwrap();
        assert!(
            msgs.iter()
                .any(|m| m.role == SessionRole::Assistant && m.content == injected_reply),
            "injected provider reply persisted (not the construction mock)"
        );
        assert!(
            !msgs.iter().any(|m| m.content == MOCK_REPLY),
            "construction mock must not run when backend resolves Some"
        );
    }

    #[tokio::test]
    async fn backend_error_propagates_and_starts_no_stream() {
        let bus = Arc::new(EventBus::new());
        let runtime = ChatRuntime::new_mock(Arc::clone(&bus)).with_backend(Arc::new(
            StubBackend::new(Err(ProviderError::Unknown {
                message: "active provider unavailable".to_string(),
            })),
        ));

        let err = runtime
            .send_message("s1", "hello")
            .await
            .expect_err("backend resolve error must surface");
        assert_eq!(err.code(), "provider.unknown");
        assert_eq!(
            runtime.active_stream_count(),
            0,
            "no cancel registry entry: stream never started"
        );
    }
}
