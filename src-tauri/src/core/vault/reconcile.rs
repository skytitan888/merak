// SPDX-License-Identifier: MIT

//! Db/vault 启动期一致性对账（M1S7，ADR-0013 的 M1 补偿任务）。
//!
//! 背景：MCP server 配置（含 `secret_env_keys` 声明）在 SQLite，密钥值在平台 vault，
//! 两个独立存储无分布式事务。正常写路径靠「先库后 vault + 失败补偿删除」维持一致，
//! 但极端崩溃窗口（库已提交、vault 未写完且补偿也失败）会留下偏差。本模块在启动期
//! 主动扫出两类偏差，供应用决定修复/告警，避免 `resolved_env` 运行时才以 Vault 错暴露。
//!
//! 两类偏差：
//! - **缺失密钥（missing）**：某个 server 声明了 secret key，但 vault 里没有对应值。
//!   这类可在任何 [`SecretStore`] 上检测（只需 `exists`），是对账的核心、跨平台可用。
//! - **孤儿密钥（orphan）**：vault 里存在、但已无任何 server 声明的 `mcp.*.env.*` 键。
//!   枚举 vault 全键需要后端支持，故抽象为可选的 [`ListableSecretStore`]：内存后端实现，
//!   生产 keyring 不实现时跳过孤儿检测（只报缺失），不强行给 trait 加跨平台不支持的方法。
//!
//! 本模块是纯逻辑：只接收「声明集」与 store 引用，不直接读 SQLite/不调 Tauri，
//! 因此可用 [`crate::core::vault::InMemorySecretStore`] 做确定性单测。

use std::collections::BTreeSet;

use super::store::SecretStore;
use super::VaultResult;

/// 单条缺失密钥：server id + 声明的环境变量名 + 应在 vault 中的键。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingSecret {
    /// 所属 MCP server id。
    pub server_id: String,
    /// 声明的环境变量名。
    pub env_key: String,
    /// vault 键（`mcp.<server_id>.env.<env_key>`）。
    pub vault_key: String,
}

/// 单条孤儿密钥：vault 中存在但无任何 server 声明的键（只在可枚举后端检测）。
#[derive(Debug, Clone, PartialEq, Eq, Ord, PartialOrd)]
pub struct OrphanSecret {
    /// 无人引用的 vault 键。
    pub vault_key: String,
}

/// 一次对账的结果。两类偏差分开，便于调用方选择「只告警」或「自动清孤儿」。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    /// 声明了但 vault 缺失的密钥。
    pub missing: Vec<MissingSecret>,
    /// vault 中存在但无声明引用的密钥（仅可枚举后端填充）。
    pub orphan: Vec<OrphanSecret>,
    /// 后端不支持枚举时为 true，表示孤儿项未检测（缺失项仍完整）。
    pub orphan_check_skipped: bool,
}

impl ReconcileReport {
    /// 无任何偏差且孤儿检测已执行→完全一致。
    #[must_use]
    pub fn is_consistent(&self) -> bool {
        self.missing.is_empty() && self.orphan.is_empty() && !self.orphan_check_skipped
    }

    /// 是否存在需要处理的偏差（含「检测被跳过」这种需要知会的情况）。
    #[must_use]
    pub fn has_issues(&self) -> bool {
        !self.missing.is_empty() || !self.orphan.is_empty() || self.orphan_check_skipped
    }
}

/// 可枚举全部键的 vault 后端能力（可选）。内存/测试后端实现；生产 keyring 不实现。
///
/// 用独立 trait 而非给 [`SecretStore`] 加跨平台不支持的枚举方法：基础 trait 保持
/// object-safe 与最小面，可枚举能力由支持它的后端（[`InMemorySecretStore`]）显式实现。
pub trait ListableSecretStore: SecretStore {
    /// 列出当前后端持有的全部键（不含值，避免在对账路径接触密钥明文）。
    ///
    /// # Errors
    /// 后端读取失败时返回 [`crate::core::vault::VaultError`]。
    fn list_keys(&self) -> VaultResult<Vec<String>>;
}

/// 一个 server 的声明快照（对账输入，由调用方从 `mcp_servers` 读出后传入）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerSecretDeclaration {
    /// MCP server id。
    pub server_id: String,
    /// 该 server 声明需要从 vault 注入的环境变量名集合。
    pub secret_env_keys: Vec<String>,
}

/// 计算「声明集引用的全部 vault 键」集合（缺失检测与孤儿检测共用的期望集）。
fn declared_vault_keys(declarations: &[ServerSecretDeclaration]) -> BTreeSet<String> {
    let mut expected = BTreeSet::new();
    for decl in declarations {
        for env_key in &decl.secret_env_keys {
            expected.insert(crate::core::mcp::McpServerConfig::vault_key(
                &decl.server_id,
                env_key,
            ));
        }
    }
    expected
}

/// 执行启动期对账。
///
/// `declarations` 是当前全部 MCP server 的密钥声明快照；`store` 是密钥保险库。
/// 缺失检测对任意 [`SecretStore`] 生效；孤儿检测需要枚举后端全部键，故由调用方显式
/// 传入可选的 `lister`（`Some(&in_memory)` 用于测试/可枚举后端；生产 keyring 传 `None`，
/// 报告 `orphan_check_skipped`）。不做任何 downcast/unsafe，能力在装配点显式接线。
///
/// # Errors
/// 调 vault `exists`/`list_keys` 发生后端错误时透传 [`crate::core::vault::VaultError`]。
pub fn reconcile(
    declarations: &[ServerSecretDeclaration],
    store: &dyn SecretStore,
    lister: Option<&dyn ListableSecretStore>,
) -> VaultResult<ReconcileReport> {
    let expected = declared_vault_keys(declarations);

    // 1) 缺失检测：逐个期望键确认 vault 是否存在（NotFound/其它错误都算不可用）。
    let mut missing = Vec::new();
    for decl in declarations {
        for env_key in &decl.secret_env_keys {
            let vault_key = crate::core::mcp::McpServerConfig::vault_key(&decl.server_id, env_key);
            let present = store.exists(&vault_key)?;
            if !present {
                missing.push(MissingSecret {
                    server_id: decl.server_id.clone(),
                    env_key: env_key.clone(),
                    vault_key,
                });
            }
        }
    }

    // 2) 孤儿检测：仅当装配点显式提供可枚举后端时执行。
    let mut orphan = Vec::new();
    let mut orphan_check_skipped = false;
    if let Some(listable) = lister {
        for vault_key in listable.list_keys()? {
            // 只审视 MCP 命名空间下的键，其它域（provider.* 等）不归本对账管，不算孤儿。
            if vault_key.starts_with("mcp.") && !expected.contains(&vault_key) {
                orphan.push(OrphanSecret { vault_key });
            }
        }
        orphan.sort();
    } else {
        orphan_check_skipped = true;
    }

    Ok(ReconcileReport {
        missing,
        orphan,
        orphan_check_skipped,
    })
}

/// 自动修复孤儿密钥：删除报告中的每个 orphan 键。
///
/// 只处理孤儿（无引用、删除安全）；**缺失项不自动补值**（无法凭空恢复密钥），
/// 应由上层提示用户重新录入。删除幂等，返回实际尝试删除的键数。
/// `lister` 为 `None`（不可枚举后端）时无孤儿可清，返回 0。
///
/// # Errors
/// 任一删除的后端错误透传，已删除的不回滚（删除本就幂等，重试安全）。
pub fn purge_orphans(
    store: &dyn SecretStore,
    report: &ReconcileReport,
    lister: Option<&dyn ListableSecretStore>,
) -> VaultResult<usize> {
    if lister.is_none() {
        return Ok(0);
    }
    let mut removed = 0;
    for orphan in &report.orphan {
        store.delete_secret(&orphan.vault_key)?;
        removed += 1;
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::vault::InMemorySecretStore;

    fn decl(server: &str, keys: &[&str]) -> ServerSecretDeclaration {
        ServerSecretDeclaration {
            server_id: server.to_string(),
            secret_env_keys: keys.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    fn seed(vault: &InMemorySecretStore, server: &str, key: &str) {
        vault
            .set_secret(
                &crate::core::mcp::McpServerConfig::vault_key(server, key),
                "secret-value",
            )
            .expect("seed secret");
    }

    #[test]
    fn consistent_when_all_declared_keys_present() {
        let vault = InMemorySecretStore::new();
        seed(&vault, "fetch", "API_TOKEN");
        seed(&vault, "db", "PASSWORD");
        let decls = vec![decl("fetch", &["API_TOKEN"]), decl("db", &["PASSWORD"])];

        let report = reconcile(&decls, &vault, Some(&vault)).expect("reconcile ok");
        assert!(report.missing.is_empty(), "no missing: {report:?}");
        assert!(report.orphan.is_empty());
        assert!(!report.orphan_check_skipped, "memory backend is listable");
        assert!(report.is_consistent());
        assert!(!report.has_issues());
    }

    #[test]
    fn detects_missing_secret_after_simulated_crash() {
        // 库声明了两个键，但 vault 只写成功一个（模拟崩溃窗口残留）。
        let vault = InMemorySecretStore::new();
        seed(&vault, "fetch", "API_TOKEN");
        let decls = vec![decl("fetch", &["API_TOKEN", "MISSING_ONE"])];

        let report = reconcile(&decls, &vault, Some(&vault)).expect("reconcile ok");
        assert_eq!(report.missing.len(), 1);
        assert_eq!(report.missing[0].server_id, "fetch");
        assert_eq!(report.missing[0].env_key, "MISSING_ONE");
        assert_eq!(
            report.missing[0].vault_key,
            crate::core::mcp::McpServerConfig::vault_key("fetch", "MISSING_ONE")
        );
        assert!(report.has_issues());
        assert!(!report.is_consistent());
    }

    #[test]
    fn detects_orphan_secret_from_deleted_server() {
        // vault 里有旧 server 的密钥，但当前无任何声明引用它。
        let vault = InMemorySecretStore::new();
        seed(&vault, "fetch", "API_TOKEN");
        seed(&vault, "ghost", "LEGACY_TOKEN");
        let decls = vec![decl("fetch", &["API_TOKEN"])];

        let report = reconcile(&decls, &vault, Some(&vault)).expect("reconcile ok");
        assert!(report.missing.is_empty());
        assert_eq!(report.orphan.len(), 1);
        assert_eq!(
            report.orphan[0].vault_key,
            crate::core::mcp::McpServerConfig::vault_key("ghost", "LEGACY_TOKEN")
        );

        // 清孤儿后再次对账即一致。
        let removed = purge_orphans(&vault, &report, Some(&vault)).expect("purge ok");
        assert_eq!(removed, 1);
        let again = reconcile(&decls, &vault, Some(&vault)).expect("re-reconcile ok");
        assert!(again.is_consistent());
    }

    #[test]
    fn non_mcp_namespace_keys_are_not_orphans() {
        // provider.* 等其它域的键即使无 MCP 声明，也不算 MCP 对账的孤儿。
        let vault = InMemorySecretStore::new();
        vault
            .set_secret("provider.openai", "sk-x")
            .expect("seed provider key");
        let report = reconcile(&[], &vault, Some(&vault)).expect("reconcile ok");
        assert!(report.orphan.is_empty(), "provider key ignored: {report:?}");
    }

    #[test]
    fn empty_declarations_with_empty_vault_is_consistent() {
        let vault = InMemorySecretStore::new();
        let report = reconcile(&[], &vault, Some(&vault)).expect("reconcile ok");
        assert!(report.is_consistent());
    }

    #[test]
    fn skipped_orphan_check_when_no_lister_provided() {
        // 生产 keyring 不实现枚举：传 None 时缺失仍检测、孤儿跳过并显式标记。
        let vault = InMemorySecretStore::new();
        seed(&vault, "ghost", "LEGACY_TOKEN");
        let decls: Vec<ServerSecretDeclaration> = vec![];
        let report = reconcile(&decls, &vault, None).expect("reconcile ok");
        assert!(report.orphan.is_empty());
        assert!(report.orphan_check_skipped);
        assert!(report.has_issues());
        // 无 lister 时清孤儿为 no-op。
        assert_eq!(purge_orphans(&vault, &report, None).unwrap(), 0);
        assert!(vault.exists("mcp.ghost.env.LEGACY_TOKEN").unwrap());
    }
}
