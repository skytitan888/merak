// SPDX-License-Identifier: MIT

//! 流式请求取消令牌（E4S1）。
//!
//! 设计为可廉价 Clone 的共享句柄（内部 Arc<AtomicBool>）：命令层每个会话持有一份，
//! `cancel_stream` IPC 命令从另一句柄触发取消，adapter 在 SSE 帧之间检查。
//! 不绑定任何 async runtime，纯原子量，可在同步/异步上下文通用。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::providers::error::ProviderError;

/// 可跨任务共享的取消信号。Clone 出来的所有句柄观察同一原子状态。
#[derive(Clone, Debug)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl Default for CancellationToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancellationToken {
    /// 创建未触发的令牌。
    pub fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// 触发取消；幂等，重复调用与晚于流结束的调用均无副作用。
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// 当前是否已取消。
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// 流处理循环内的检查点：已取消则返回 `ProviderError::Cancelled`，提前退出。
    pub fn check(&self) -> Result<(), ProviderError> {
        if self.is_cancelled() {
            Err(ProviderError::cancelled())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clone_shares_cancellation_state() {
        let token = CancellationToken::new();
        let cloned = token.clone();
        assert!(!token.is_cancelled());
        assert!(!cloned.is_cancelled());

        cloned.cancel();
        assert!(token.is_cancelled());
        assert!(token.check().is_err_and(|e| e.is_cancelled()));

        // 幂等：重复触发不 panic、状态不变。
        token.cancel();
        assert!(cloned.is_cancelled());
    }

    #[test]
    fn fresh_token_check_passes() {
        let token = CancellationToken::new();
        assert!(token.check().is_ok());
    }
}
