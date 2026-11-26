// SPDX-License-Identifier: MIT

//! Provider 抽象 trait（E4S1）。
//!
//! 这是 M0 所有模型接入的接缝：E4S2 的 OpenAI / Anthropic / OpenAI-compatible adapter
//! 各自实现本 trait，命令层只依赖 trait object，不依赖具体厂商。trait 放在 tauri-free 层，
//! 因此可以用内存 mock 在普通 `cargo test` 里测流式、取消与错误路径，无需真实 API 与窗口。

use async_trait::async_trait;

use crate::providers::cancel::CancellationToken;
use crate::providers::error::ProviderResult;
use crate::providers::types::{ChatRequest, ModelInfo, StreamEvent};

/// 流式输出回调。adapter 每产出一个 [`StreamEvent`] 就调用一次；
/// 命令层实现里把它转成事件总线的 DomainEvent（E3S6）。用 `FnMut` 而非返回 channel，
/// 让本层不绑定具体 async runtime（M0 未引入自有 runtime）。
///
/// 必须 `Send`：`#[async_trait]` 默认生成 Send 的 future，跨 await 持有的回调引用
/// 若不是 Send 会导致整个 future 不满足 Send（编译期 "future cannot be sent"）。
pub type StreamSink<'a> = &'a mut (dyn FnMut(StreamEvent) + Send);

/// 一个可对话的模型后端。实现必须是 `Send + Sync` 以便放进 Tauri managed state。
#[async_trait]
pub trait ChatProvider: Send + Sync {
    /// 配置里的稳定 provider id（用于日志、审计与路由）。
    fn id(&self) -> &str;

    /// 拉取该 provider 可用模型。失败返回带稳定码的 [`crate::providers::error::ProviderError`]。
    async fn list_models(&self) -> ProviderResult<Vec<ModelInfo>>;

    /// 发起一次流式 chat。
    ///
    /// - 通过 `sink` 逐帧回传 [`StreamEvent`]，正常路径以 `StreamEvent::Done` 收尾；
    /// - 在每个可取消检查点观察 `cancel`，一旦触发尽快返回 `ProviderError::Cancelled`；
    /// - 任何错误都以 `Err(ProviderError)` 返回，命令层据此发 `stream:error` 事件。
    async fn stream_chat(
        &self,
        request: ChatRequest,
        cancel: &CancellationToken,
        sink: StreamSink<'_>,
    ) -> ProviderResult<()>;
}
