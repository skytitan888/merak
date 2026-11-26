// SPDX-License-Identifier: MIT

//! 密钥存储抽象（E3S4）。
//!
//! Merak 自身只依赖这个 trait，不直接耦合 keyring/平台 API：
//! - 生产用 [`crate::core::vault::keyring_backend::KeyringSecretStore`]，落 Windows Credential Manager /
//!   macOS Keychain / Linux Secret Service；
//! - 测试与无平台 store 的环境用内存实现，保证 CI 可重复、不触碰真实凭据库。
//!
//! 安全约束：trait 方法只接收/返回密钥字符串，**密钥不进日志、不进 Debug 输出、不进序列化结构**。

use super::error::VaultResult;

/// 单一职责的密钥读写删接口。所有实现必须 `Send + Sync` 以便进 Tauri managed state。
///
/// 键命名约定（M0）：`"<域>.<标识>"`，例如 `provider.openai`、`mcp.<server-id>.env.<var>`。
/// 值为敏感字符串，实现方负责平台级加密存储。
pub trait SecretStore: Send + Sync {
    /// 写入或覆盖一个密钥。
    fn set_secret(&self, key: &str, value: &str) -> VaultResult<()>;

    /// 读取一个密钥；键不存在返回 [`crate::core::vault::error::VaultError::NotFound`]。
    fn get_secret(&self, key: &str) -> VaultResult<String>;

    /// 删除一个密钥；键不存在视为成功（删除幂等），存储级失败才报错。
    fn delete_secret(&self, key: &str) -> VaultResult<()>;

    /// 判断键是否已存在（默认基于 get 实现，平台有更高效原语时可覆盖）。
    fn exists(&self, key: &str) -> VaultResult<bool> {
        match self.get_secret(key) {
            Ok(_) => Ok(true),
            Err(crate::core::vault::error::VaultError::NotFound(_)) => Ok(false),
            Err(e) => Err(e),
        }
    }
}
