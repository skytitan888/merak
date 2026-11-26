// SPDX-License-Identifier: MIT

//! 可重连后端与故障隔离包装（E5S4）。
//!
//! 设计：
//! - [`ReconnectableBackend`] 在 [`ToolBackend`](super::ToolBackend) 之上补连接生命周期
//!   （connect/disconnect/status），生产实现是 [`super::StdioToolBackend`]。
//! - [`ReconnectingToolBackend`] 是通用装饰器：把连接状态维护在进程内 registry，
//!   调用失败且判定为"连接已失效"时先尝试有限次重连再重试，单 server 的失败被收敛为
//!   `Err` 并投影 `mcp:status` 事件，绝不 panic、不波及其他 server。
//! - 重连次数/退避是常量，M0 不做配置化（YAGNI）；测试用零延迟退避保持确定性。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::RwLock;

use super::backend::{RawToolOutput, ToolBackend};
use super::error::{McpRuntimeError, McpRuntimeResult};
use super::stdio::StdioToolBackend;
use super::types::{McpConnectionStatus, McpToolInfo};
use crate::core::eventbus::{DomainEvent, EventBus};
use crate::core::mcp::McpServerConfig;

/// 失败后最多自动重连次数（不含首次连接）。
pub const MAX_RECONNECT_ATTEMPTS: u32 = 2;
/// 重连退避基数；第 n 次等待 `BACKOFF_BASE * 2^(n-1)`。
pub const BACKOFF_BASE: Duration = Duration::from_millis(200);

/// 带连接生命周期的工具后端。
///
/// 与 [`ToolBackend`] 分离是因为内存测试后端/离线场景不需要进程连接；
/// 生产 stdio 后端同时实现两者。
#[async_trait]
pub trait ReconnectableBackend: Send + Sync {
    /// 按配置与已解析环境变量建立连接；已连接应幂等返回 Ok。
    async fn connect(
        &self,
        config: &McpServerConfig,
        env: &std::collections::BTreeMap<String, String>,
    ) -> McpRuntimeResult<()>;

    /// 优雅断开；未连接是 no-op。
    async fn disconnect(&self, server_id: &str) -> McpRuntimeResult<()>;

    /// 查询连接表内的瞬时状态（不发起网络/进程探测）。
    async fn status(&self, server_id: &str) -> McpConnectionStatus;
}

#[async_trait]
impl ReconnectableBackend for StdioToolBackend {
    async fn connect(
        &self,
        config: &McpServerConfig,
        env: &std::collections::BTreeMap<String, String>,
    ) -> McpRuntimeResult<()> {
        StdioToolBackend::connect(self, config, env).await
    }

    async fn disconnect(&self, server_id: &str) -> McpRuntimeResult<()> {
        StdioToolBackend::disconnect(self, server_id).await
    }

    async fn status(&self, server_id: &str) -> McpConnectionStatus {
        if StdioToolBackend::is_connected(self, server_id).await {
            McpConnectionStatus::Connected
        } else {
            McpConnectionStatus::Disconnected
        }
    }
}

/// 判断一个错误是否意味着"连接已失效、值得重连"。
///
/// 协议级工具错误（ToolError/NoTextContent）与参数错误不应触发重连；
/// 只有未连接/生成/协议通信失败/超时这类传输层错误才重连。
fn is_connection_failure(err: &McpRuntimeError) -> bool {
    matches!(
        err,
        McpRuntimeError::NotConnected(_)
            | McpRuntimeError::Spawn(_)
            | McpRuntimeError::Protocol(_)
            | McpRuntimeError::Timeout { .. }
    )
}

/// 带自动重连与故障隔离的后端装饰器。
pub struct ReconnectingToolBackend<B: ReconnectableBackend + 'static> {
    inner: Arc<B>,
    /// 应用层连接状态（与底层连接表可能短暂不一致，重连期间为 Connecting/Failed）。
    registry: RwLock<HashMap<String, McpConnectionStatus>>,
    bus: Arc<EventBus>,
    backoff_base: Duration,
}

impl<B: ReconnectableBackend + 'static> std::fmt::Debug for ReconnectingToolBackend<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReconnectingToolBackend")
            .finish_non_exhaustive()
    }
}

impl ReconnectingToolBackend<StdioToolBackend> {
    /// 生产构造：包装 stdio 后端。
    #[must_use]
    pub fn new_stdio(inner: Arc<StdioToolBackend>, bus: Arc<EventBus>) -> Arc<Self> {
        Arc::new(Self::with_backoff(inner, bus, BACKOFF_BASE))
    }
}

impl<B: ReconnectableBackend + 'static> ReconnectingToolBackend<B> {
    /// 通用构造（测试可注入零退避与内存后端）。
    #[must_use]
    pub fn new(inner: Arc<B>, bus: Arc<EventBus>) -> Arc<Self> {
        Arc::new(Self::with_backoff(inner, bus, BACKOFF_BASE))
    }

    fn with_backoff(inner: Arc<B>, bus: Arc<EventBus>, backoff_base: Duration) -> Self {
        Self {
            inner,
            registry: RwLock::new(HashMap::new()),
            bus,
            backoff_base,
        }
    }

    /// 当前应用层状态快照（未登记的 server 返回 Configured，语义=已配置未连接）。
    pub async fn snapshot(&self) -> HashMap<String, McpConnectionStatus> {
        self.registry.read().await.clone()
    }

    async fn set_status(&self, server_id: &str, status: McpConnectionStatus) {
        self.registry
            .write()
            .await
            .insert(server_id.to_string(), status);
        self.bus.publish(&DomainEvent::McpStatus {
            server_id: server_id.to_string(),
            status: status.as_str().to_string(),
            detail: None,
        });
    }

    async fn set_failed(&self, server_id: &str, detail: String) {
        self.registry
            .write()
            .await
            .insert(server_id.to_string(), McpConnectionStatus::Failed);
        self.bus.publish(&DomainEvent::McpStatus {
            server_id: server_id.to_string(),
            status: McpConnectionStatus::Failed.as_str().to_string(),
            detail: Some(detail),
        });
    }

    /// 显式连接（用户在设置页点"连接"或应用启动预热）。
    pub async fn connect(
        &self,
        config: &McpServerConfig,
        env: &std::collections::BTreeMap<String, String>,
    ) -> McpRuntimeResult<()> {
        self.set_status(&config.id, McpConnectionStatus::Connecting)
            .await;
        match self.inner.connect(config, env).await {
            Ok(()) => {
                self.set_status(&config.id, McpConnectionStatus::Connected)
                    .await;
                Ok(())
            }
            Err(err) => {
                self.set_failed(&config.id, err.to_string()).await;
                Err(err)
            }
        }
    }

    /// 显式断开。
    pub async fn disconnect(&self, server_id: &str) -> McpRuntimeResult<()> {
        self.inner.disconnect(server_id).await?;
        self.set_status(server_id, McpConnectionStatus::Disconnected)
            .await;
        Ok(())
    }

    /// 连接失效后的有限次重连；每次都先发 Connecting 状态。
    ///
    /// 重连需要重新解析 env，故由调用方（McpHub）提供闭包，避免本层依赖配置仓储。
    async fn reconnect<F>(&self, server_id: &str, establish: F) -> McpRuntimeResult<()>
    where
        F: Fn()
            -> std::pin::Pin<Box<dyn std::future::Future<Output = McpRuntimeResult<()>> + Send>>,
    {
        let mut last_err: Option<McpRuntimeError> = None;
        for attempt in 1..=MAX_RECONNECT_ATTEMPTS {
            self.set_status(server_id, McpConnectionStatus::Connecting)
                .await;
            // 指数退避（attempt 1 → base，attempt 2 → 2*base）。
            tokio::time::sleep(self.backoff_base * 2u32.pow(attempt - 1)).await;
            match establish().await {
                Ok(()) => {
                    self.set_status(server_id, McpConnectionStatus::Connected)
                        .await;
                    return Ok(());
                }
                Err(err) => last_err = Some(err),
            }
        }
        let detail = last_err
            .as_ref()
            .map_or("reconnect exhausted".to_string(), ToString::to_string);
        self.set_failed(server_id, detail.clone()).await;
        Err(last_err.unwrap_or_else(|| {
            McpRuntimeError::Protocol("reconnect exhausted without an error".to_string())
        }))
    }
}

#[async_trait]
impl<B: ReconnectableBackend + ToolBackend + 'static> ToolBackend for ReconnectingToolBackend<B> {
    async fn list_tools(&self, server_id: &str) -> McpRuntimeResult<Vec<McpToolInfo>> {
        // 泛型 Trait 层拿不到 env 闭包：仅做"首次失败 → 幂等 connect 重试"。
        // 需要真实 env 重连的生产路径走 McpHub::invoke_with_reconnect。
        let owned_id = server_id.to_string();
        self.with_reconnect(&owned_id.clone(), move |backend| {
            let backend = Arc::clone(&backend);
            let sid = owned_id.clone();
            Box::pin(async move { backend.list_tools(&sid).await })
        })
        .await
    }

    async fn call_tool(
        &self,
        server_id: &str,
        tool: &str,
        arguments: &serde_json::Map<String, serde_json::Value>,
    ) -> McpRuntimeResult<RawToolOutput> {
        let owned_id = server_id.to_string();
        let owned_tool = tool.to_string();
        let owned_args = arguments.clone();
        self.with_reconnect(&owned_id.clone(), move |backend| {
            let backend = Arc::clone(&backend);
            let sid = owned_id.clone();
            let tool = owned_tool.clone();
            let arguments = owned_args.clone();
            Box::pin(async move { backend.call_tool(&sid, &tool, &arguments).await })
        })
        .await
    }
}

/// 重连重试的共享骨架：首次调用失败且为连接类错误时，用 `establish` 闭包重连后再试一次。
///
/// 闭包由上层（McpHub）提供，内部重新从配置仓储解析 env（含 vault 密钥），
/// 因此即使底层连接表已丢也能完整重建子进程；重连次数受 [`MAX_RECONNECT_ATTEMPTS`] 限制。
/// 非连接类错误（ToolError/NoTextContent 等）原样返回，不触发重连。
impl<B: ReconnectableBackend + ToolBackend + 'static> ReconnectingToolBackend<B> {
    pub async fn invoke_with_reconnect<T, F, E>(
        &self,
        server_id: &str,
        establish: E,
        call: F,
    ) -> McpRuntimeResult<T>
    where
        T: Send,
        F: Fn(
            Arc<B>,
        )
            -> std::pin::Pin<Box<dyn std::future::Future<Output = McpRuntimeResult<T>> + Send>>,
        E: Fn()
                -> std::pin::Pin<Box<dyn std::future::Future<Output = McpRuntimeResult<()>> + Send>>
            + Send
            + Sync,
    {
        let first = call(Arc::clone(&self.inner)).await;
        match first {
            Ok(value) => Ok(value),
            Err(err) if is_connection_failure(&err) => {
                self.set_failed(server_id, err.to_string()).await;
                self.reconnect(server_id, &establish).await?;
                // 重连成功后重试一次原始调用；仍失败则交还调用方（不再二次重连）。
                match call(Arc::clone(&self.inner)).await {
                    Ok(value) => Ok(value),
                    Err(retry) if is_connection_failure(&retry) => {
                        // 重连后调用依旧连不上：状态收敛为 Failed，保留稳定错误码。
                        self.set_failed(server_id, retry.to_string()).await;
                        Err(retry)
                    }
                    Err(retry) => Err(retry),
                }
            }
            Err(err) => Err(err),
        }
    }

    /// 泛型 Trait 委托路径：无 env 上下文，用空配置触发后端幂等 connect
    /// （stdio 后端对连接表仍在的 server 直接复用；表已丢时应由 McpHub 走 invoke_with_reconnect）。
    async fn with_reconnect<T, F>(&self, server_id: &str, call: F) -> McpRuntimeResult<T>
    where
        T: Send,
        F: Fn(
            Arc<B>,
        )
            -> std::pin::Pin<Box<dyn std::future::Future<Output = McpRuntimeResult<T>> + Send>>,
    {
        let inner = Arc::clone(&self.inner);
        let config = McpServerConfig {
            id: server_id.to_string(),
            display_name: server_id.to_string(),
            command: String::new(),
            args: Vec::new(),
            env: std::collections::BTreeMap::new(),
            secret_env_keys: Vec::new(),
        };
        self.invoke_with_reconnect(
            server_id,
            move || {
                let inner = Arc::clone(&inner);
                let config = config.clone();
                Box::pin(async move {
                    let empty = std::collections::BTreeMap::new();
                    inner.connect(&config, &empty).await
                })
            },
            call,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// 可编排失败次数的内存可重连后端：前 `fail_times` 次工具调用报 NotConnected，
    /// 之后恢复；前 `connect_fail_times` 次 connect 报 Spawn，之后成功。
    /// connect_count 用于断言重连确实发生。
    struct FlakyBackend {
        fail_times: AtomicU32,
        connect_fail_times: AtomicU32,
        connect_count: AtomicU32,
        connected: RwLock<bool>,
    }

    impl FlakyBackend {
        fn new(fail_times: u32) -> Self {
            Self::with_connect_failures(fail_times, 0)
        }

        fn with_connect_failures(fail_times: u32, connect_fail_times: u32) -> Self {
            Self {
                fail_times: AtomicU32::new(fail_times),
                connect_fail_times: AtomicU32::new(connect_fail_times),
                connect_count: AtomicU32::new(0),
                connected: RwLock::new(false),
            }
        }
    }

    #[async_trait]
    impl ReconnectableBackend for FlakyBackend {
        async fn connect(
            &self,
            _config: &McpServerConfig,
            _env: &std::collections::BTreeMap<String, String>,
        ) -> McpRuntimeResult<()> {
            self.connect_count.fetch_add(1, Ordering::SeqCst);
            // 前 connect_fail_times 次连接失败（模拟子进程起不来），之后恢复。
            if self.connect_fail_times.load(Ordering::SeqCst) > 0 {
                self.connect_fail_times.fetch_sub(1, Ordering::SeqCst);
                return Err(McpRuntimeError::Spawn("flaky connect".into()));
            }
            *self.connected.write().await = true;
            Ok(())
        }

        async fn disconnect(&self, server_id: &str) -> McpRuntimeResult<()> {
            *self.connected.write().await = false;
            let _ = server_id;
            Ok(())
        }

        async fn status(&self, _server_id: &str) -> McpConnectionStatus {
            if *self.connected.read().await {
                McpConnectionStatus::Connected
            } else {
                McpConnectionStatus::Disconnected
            }
        }
    }

    #[async_trait]
    impl ToolBackend for FlakyBackend {
        async fn list_tools(&self, _server_id: &str) -> McpRuntimeResult<Vec<McpToolInfo>> {
            let remaining = self.fail_times.load(Ordering::SeqCst);
            if remaining > 0 {
                self.fail_times.fetch_sub(1, Ordering::SeqCst);
                return Err(McpRuntimeError::NotConnected("flaky".into()));
            }
            Ok(vec![McpToolInfo {
                server_id: "flaky".into(),
                name: "echo".into(),
                description: None,
                input_schema_json: "{}".into(),
            }])
        }

        async fn call_tool(
            &self,
            _server_id: &str,
            _tool: &str,
            _arguments: &serde_json::Map<String, serde_json::Value>,
        ) -> McpRuntimeResult<RawToolOutput> {
            Ok(RawToolOutput {
                text: "ok".into(),
                is_tool_error: false,
            })
        }
    }

    fn zero_backoff<B: ReconnectableBackend>(
        inner: Arc<B>,
        bus: Arc<EventBus>,
    ) -> Arc<ReconnectingToolBackend<B>> {
        Arc::new(ReconnectingToolBackend::with_backoff(
            inner,
            bus,
            Duration::from_millis(0),
        ))
    }

    #[tokio::test]
    async fn reconnects_after_transient_failure_and_succeeds() {
        let flaky = Arc::new(FlakyBackend::new(1));
        let bus = Arc::new(EventBus::new());
        let backend = zero_backoff(flaky.clone(), bus);

        let tools = backend.list_tools("flaky").await.expect("recovers");
        assert_eq!(tools.len(), 1);
        assert_eq!(
            flaky.connect_count.load(Ordering::SeqCst),
            1,
            "one reconnect"
        );
        assert_eq!(
            backend.snapshot().await.get("flaky"),
            Some(&McpConnectionStatus::Connected)
        );
    }

    #[tokio::test]
    async fn exhausts_reconnect_budget_and_returns_error_without_panicking() {
        // 每次调用与每次 connect 都失败：reconnect 循环跑满 MAX_RECONNECT_ATTEMPTS
        // 次 connect 仍无法建立连接，invoke_with_reconnect 把 reconnect 的错误原样返回。
        let flaky = Arc::new(FlakyBackend::with_connect_failures(100, 100));
        let bus = Arc::new(EventBus::new());
        let backend = zero_backoff(flaky.clone(), bus);

        let err = backend.list_tools("flaky").await.expect_err("stays failed");
        assert!(
            matches!(err, McpRuntimeError::Spawn(_)),
            "reconnect exhausted returns the last connect error: {err:?}"
        );
        // 重连尝试达到上限（with_reconnect 内一次 reconnect 调用，内含 MAX 次 connect）。
        assert_eq!(
            flaky.connect_count.load(Ordering::SeqCst),
            MAX_RECONNECT_ATTEMPTS
        );
        assert_eq!(
            backend.snapshot().await.get("flaky"),
            Some(&McpConnectionStatus::Failed)
        );
    }

    #[tokio::test]
    async fn non_connection_error_does_not_trigger_reconnect() {
        // 工具语义错误不该重连：用一个总是返回 ToolError 的后端。
        struct AlwaysToolError;
        #[async_trait]
        impl ReconnectableBackend for AlwaysToolError {
            async fn connect(
                &self,
                _c: &McpServerConfig,
                _e: &std::collections::BTreeMap<String, String>,
            ) -> McpRuntimeResult<()> {
                Ok(())
            }
            async fn disconnect(&self, _s: &str) -> McpRuntimeResult<()> {
                Ok(())
            }
            async fn status(&self, _s: &str) -> McpConnectionStatus {
                McpConnectionStatus::Connected
            }
        }
        #[async_trait]
        impl ToolBackend for AlwaysToolError {
            async fn list_tools(&self, _s: &str) -> McpRuntimeResult<Vec<McpToolInfo>> {
                Err(McpRuntimeError::ToolError {
                    server_id: "s".into(),
                    tool: "t".into(),
                    message: "boom".into(),
                })
            }
            async fn call_tool(
                &self,
                _s: &str,
                _t: &str,
                _a: &serde_json::Map<String, serde_json::Value>,
            ) -> McpRuntimeResult<RawToolOutput> {
                unreachable!()
            }
        }

        let bus = Arc::new(EventBus::new());
        let backend = zero_backoff(Arc::new(AlwaysToolError), bus);
        let err = backend.list_tools("s").await.expect_err("propagated");
        assert!(matches!(err, McpRuntimeError::ToolError { .. }));
        // 没有连接类失败 → registry 不应出现 Failed/Connecting 记录。
        assert!(backend.snapshot().await.is_empty());
    }

    #[tokio::test]
    async fn one_server_failure_is_isolated_from_another() {
        let bus = Arc::new(EventBus::new());
        // 两个独立后端各自包装在同一 registry 语义下：用两个 ReconnectingToolBackend
        // 共享一条总线，验证一个 Failed 事件不影响另一个的 Connected 状态。
        let good = zero_backoff(Arc::new(FlakyBackend::new(0)), Arc::clone(&bus));
        good.connect(
            &McpServerConfig {
                id: "good".into(),
                display_name: "good".into(),
                command: "x".into(),
                args: vec![],
                env: std::collections::BTreeMap::new(),
                secret_env_keys: vec![],
            },
            &std::collections::BTreeMap::new(),
        )
        .await
        .unwrap();
        let bad = zero_backoff(Arc::new(FlakyBackend::new(100)), Arc::clone(&bus));

        let _ = bad.list_tools("bad").await;
        assert_eq!(
            good.snapshot().await.get("good"),
            Some(&McpConnectionStatus::Connected),
            "healthy server keeps serving while peer fails"
        );
        assert_eq!(
            bad.snapshot().await.get("bad"),
            Some(&McpConnectionStatus::Failed)
        );
    }
}
