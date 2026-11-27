// SPDX-License-Identifier: MIT

//! 密钥保险库（E3S4）。
//!
//! 分层：
//! - [`store::SecretStore`]：平台无关的读写删 trait，应用只依赖它；
//! - [`keyring_backend::KeyringSecretStore`]：生产后端，接操作系统原生凭据库；
//! - [`memory::InMemorySecretStore`]：测试与降级用内存后端，不持久化；
//! - [`error`]：不含密钥明文的错误类型。
//!
//! 安全不变量：密钥只存在于平台 store 或内存后端内部，不进日志、不进 Debug、不进序列化。

mod error;
mod memory;
mod reconcile;
mod store;

#[cfg(any(target_os = "windows", target_os = "macos", unix))]
mod keyring_backend;

pub use error::{VaultError, VaultResult};
pub use memory::InMemorySecretStore;
pub use reconcile::{
    purge_orphans, reconcile, ListableSecretStore, MissingSecret, OrphanSecret, ReconcileReport,
    ServerSecretDeclaration,
};
pub use store::SecretStore;

#[cfg(any(target_os = "windows", target_os = "macos", unix))]
pub use keyring_backend::KeyringSecretStore;

#[cfg(test)]
mod tests {
    use super::*;

    fn stores() -> Vec<Box<dyn SecretStore>> {
        // M0 单测只用内存后端：不污染真实 Credential Manager，CI 可重复。
        vec![Box::new(InMemorySecretStore::new())]
    }

    #[test]
    fn set_get_roundtrip_and_overwrite() {
        for store in stores() {
            let key = "provider.test";
            assert!(matches!(
                store.get_secret(key),
                Err(VaultError::NotFound(_))
            ));
            assert!(!store.exists(key).expect("exists check"));

            store.set_secret(key, "sk-secret-123").expect("set");
            assert_eq!(store.get_secret(key).expect("get"), "sk-secret-123");
            assert!(store.exists(key).expect("exists after set"));

            // 覆盖写。
            store.set_secret(key, "sk-rotated").expect("overwrite");
            assert_eq!(store.get_secret(key).expect("get rotated"), "sk-rotated");
        }
    }

    #[test]
    fn delete_is_idempotent_and_removes_secret() {
        for store in stores() {
            let key = "mcp.srv.env.TOKEN";
            store.set_secret(key, "tok").expect("set");
            store.delete_secret(key).expect("delete");
            assert!(matches!(
                store.get_secret(key),
                Err(VaultError::NotFound(_))
            ));
            // 再次删除不报错（幂等）。
            store.delete_secret(key).expect("delete again is ok");
        }
    }

    #[test]
    fn error_display_never_contains_secret_value() {
        // 负向安全测试：错误与 Debug 输出只允许出现键名，绝不泄漏密钥值。
        let secret = "sk-MUST-NOT-LEAK-9999";
        let store = InMemorySecretStore::new();
        store.set_secret("provider.leak", secret).expect("set");

        let not_found = store
            .get_secret("missing.key")
            .expect_err("missing key errors");
        let rendered = format!("{not_found}: {:?}", not_found);
        assert!(rendered.contains("missing.key"));
        assert!(!rendered.contains(secret));
        assert!(!rendered.contains("MUST-NOT-LEAK"));

        // 手写 Debug 只允许输出条目数与 redacted 标记，绝不带出键值表/密钥值。
        let dbg = format!("{store:?}");
        assert!(dbg.contains("secret_count"));
        assert!(dbg.contains("redacted"));
        assert!(!dbg.contains(secret));

        // InMemorySecretStore 刻意不实现 Serialize：这是编译期不变量，
        // 由本模块缺少对应 impl 保证（若将来误加 derive，评审需重新评估密钥表泄密面）。
        // Rust 无稳定的负向 trait bound 断言惯用法，该约束由 ADR-0012 与代码审查共同维护。
    }

    #[test]
    fn vault_error_codes_are_stable() {
        assert_eq!(VaultError::NotFound("k".into()).code(), "vault.not_found");
        assert_eq!(
            VaultError::StoreUnavailable("k".into()).code(),
            "vault.store_unavailable"
        );
        assert_eq!(
            VaultError::Backend("k".into()).code(),
            "vault.backend_error"
        );
    }
}
