// SPDX-License-Identifier: MIT

//! 内存密钥存储（E3S4）：仅用于单元测试与无平台凭据库的降级场景。
//!
//! 不持久化、不落盘；进程退出即清空。**不实现 Serialize，且手写只暴露条目数的 Debug**，
//! 避免内部 HashMap 持有的密钥明文被任何格式化或序列化路径带出。

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

use super::error::{VaultError, VaultResult};
use super::store::SecretStore;

/// 进程内密钥存储。字段私有，外部无法读取内部密钥表。
pub struct InMemorySecretStore {
    secrets: Mutex<HashMap<String, String>>,
}

impl InMemorySecretStore {
    /// 创建空的内存存储。
    pub fn new() -> Self {
        Self {
            secrets: Mutex::new(HashMap::new()),
        }
    }
}

impl Default for InMemorySecretStore {
    fn default() -> Self {
        Self::new()
    }
}

// 手写 Debug：只输出条目数，绝不格式化密钥值或键值表（满足 missing_debug_implementations
// 同时守住"密钥不进任何格式化路径"的不变量；默认 derive 会把整个 HashMap 打出来）。
impl fmt::Debug for InMemorySecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.secrets.lock().map(|g| g.len()).unwrap_or(0);
        f.debug_struct("InMemorySecretStore")
            .field("secret_count", &count)
            .field("secrets", &"<redacted>")
            .finish()
    }
}

// 不实现 Serialize：密钥表永不进入序列化结构。
impl SecretStore for InMemorySecretStore {
    fn set_secret(&self, key: &str, value: &str) -> VaultResult<()> {
        let mut guard = self
            .secrets
            .lock()
            .map_err(|_| VaultError::Backend(key.to_string()))?;
        let _ = guard.insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn get_secret(&self, key: &str) -> VaultResult<String> {
        let guard = self
            .secrets
            .lock()
            .map_err(|_| VaultError::Backend(key.to_string()))?;
        guard
            .get(key)
            .cloned()
            .ok_or_else(|| VaultError::NotFound(key.to_string()))
    }

    fn delete_secret(&self, key: &str) -> VaultResult<()> {
        let mut guard = self
            .secrets
            .lock()
            .map_err(|_| VaultError::Backend(key.to_string()))?;
        let _ = guard.remove(key);
        Ok(())
    }
}
