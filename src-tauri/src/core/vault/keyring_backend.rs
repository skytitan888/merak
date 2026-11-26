// SPDX-License-Identifier: MIT

//! keyring 生产后端（E3S4）：把 [`SecretStore`] 接到操作系统原生凭据库。
//!
//! - Windows：Credential Manager（windows-native-keyring-store）
//! - macOS：Keychain（apple-native-keyring-store）
//! - Linux：Secret Service（zbus-secret-service-keyring-store）
//!
//! 各平台 store crate 在 Cargo.toml 的 `[target.'cfg(...)'.dependencies]` 按目标启用，
//! 因此单个平台构建只链接一个原生后端，不拖入其他操作系统的依赖。
//!
//! 初始化在应用启动时执行一次（[`KeyringSecretStore::new`] 内 `set_default_store`），
//! 之后经 keyring v1 兼容 `Entry` API 读写。错误统一映射到 [`VaultError`]，
//! 且映射过程只保留键名，绝不把密钥值放进错误或日志。

use super::error::{VaultError, VaultResult};
use super::store::SecretStore;

/// 所有条目共享的服务命名空间；username 段承载业务键，保证不同应用不串库。
const SERVICE_NAME: &str = "dev.merak.desktop";

/// 基于操作系统凭据库的密钥存储。
///
/// 无内部可泄漏字段，故可安全派生 Debug（不持有任何密钥副本，密钥只存在于平台 store）。
#[derive(Debug, Default)]
pub struct KeyringSecretStore;

impl KeyringSecretStore {
    /// 初始化平台默认 store 并返回后端。
    ///
    /// 平台 store 不可用时返回 [`VaultError::StoreUnavailable`]，调用方可降级到
    /// [`super::memory::InMemorySecretStore`]（仅当前会话有效，M0 选择显式报错而非静默降级，
    /// 避免用户误以为密钥已持久化——降级策略在 E5S2 接线时按产品决策处理）。
    pub fn new() -> VaultResult<Self> {
        Self::install_default_store()?;
        Ok(Self)
    }

    /// 按编译目标注册唯一原生 store 为 keyring 默认后端。
    #[cfg(target_os = "windows")]
    fn install_default_store() -> VaultResult<()> {
        let store = windows_native_keyring_store::Store::new()
            .map_err(|_| VaultError::StoreUnavailable("windows-credential-manager".into()))?;
        keyring_core::set_default_store(store);
        Ok(())
    }

    /// macOS：Keychain。
    #[cfg(target_os = "macos")]
    fn install_default_store() -> VaultResult<()> {
        let store = apple_native_keyring_store::keychain::Store::new()
            .map_err(|_| VaultError::StoreUnavailable("macos-keychain".into()))?;
        keyring_core::set_default_store(store);
        Ok(())
    }

    /// Linux：DBus Secret Service（需桌面环境提供 secret service 守护进程）。
    #[cfg(all(unix, not(target_os = "macos")))]
    fn install_default_store() -> VaultResult<()> {
        let store = zbus_secret_service_keyring_store::Store::new()
            .map_err(|_| VaultError::StoreUnavailable("linux-secret-service".into()))?;
        keyring_core::set_default_store(store);
        Ok(())
    }

    /// 打开一个条目（service 固定，username=业务键）。
    fn entry(key: &str) -> VaultResult<keyring::v1::Entry> {
        keyring::v1::Entry::new(SERVICE_NAME, key).map_err(|err| map_keyring_error(key, &err))
    }
}

/// 把 keyring 错误映射为稳定的保险库错误（只保留键，不透传底层可能含上下文的文本）。
fn map_keyring_error(key: &str, err: &keyring_core::Error) -> VaultError {
    match err {
        keyring_core::Error::NoEntry => VaultError::NotFound(key.to_string()),
        keyring_core::Error::NoDefaultStore => VaultError::StoreUnavailable(key.to_string()),
        _ => VaultError::Backend(key.to_string()),
    }
}

impl SecretStore for KeyringSecretStore {
    fn set_secret(&self, key: &str, value: &str) -> VaultResult<()> {
        let entry = Self::entry(key)?;
        entry
            .set_password(value)
            .map_err(|err| map_keyring_error(key, &err))
    }

    fn get_secret(&self, key: &str) -> VaultResult<String> {
        let entry = Self::entry(key)?;
        entry
            .get_password()
            .map_err(|err| map_keyring_error(key, &err))
    }

    fn delete_secret(&self, key: &str) -> VaultResult<()> {
        let entry = Self::entry(key)?;
        match entry.delete_credential() {
            Ok(()) => Ok(()),
            // 删除幂等：不存在即视为已删除。
            Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(err) => Err(map_keyring_error(key, &err)),
        }
    }
}
