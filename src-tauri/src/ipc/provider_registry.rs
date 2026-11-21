//! Provider 运行时注册表（E4S2）。
//!
//! 把 core 侧的 [`ProviderConfigStore`]（SQLite + vault）装配成可实际发请求的
//! [`ChatProvider`] trait object 注册表，并暴露给 IPC 命令与 [`super::ChatRuntime`]。
//!
//! 分层纪律：
//! - core 层（`core::provider`）只懂配置与密钥，不懂 reqwest/具体厂商协议。
//! - providers 层只懂 wire 协议与 HTTP，不持有持久化句柄。
//! - 本模块是唯一接缝：读配置 → 取 vault 密钥 → 构造对应 adapter，缓存 trait object。
//!
//! 线程安全：内部全 `Arc<RwLock<..>>`，作为 Tauri managed state 跨命令共享；
//! 配置写操作（create/update/delete/set_key）后 [`Self::rebuild`] 全量重建，
//! 保证后续请求拿到的 adapter 与最新配置/密钥一致（M0 配置量小，全量重建足够简单可靠）。

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::core::provider::{
    ProviderConfig, ProviderConfigError, ProviderConfigStore, ProviderKind,
};
use crate::core::vault::SecretStore;
use crate::providers::anthropic::{AnthropicChatProvider, AnthropicProviderConfig};
use crate::providers::error::{ProviderError, ProviderResult};
use crate::providers::openai::{OpenAiChatProvider, OpenAiProviderConfig};
use crate::providers::provider::ChatProvider;

/// 官方 OpenAI 的默认 base URL（配置未显式给定时回落）。
const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
/// 官方 Anthropic 的默认 base URL（Messages API 根，不含 /messages）。
const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com";

/// 运行时 provider 注册表（managed state，`Clone` 廉价，内部共享锁）。
#[derive(Clone)]
pub struct ProviderRegistry {
    inner: Arc<ProviderRegistryInner>,
}

struct ProviderRegistryInner {
    db: Arc<crate::core::storage::Db>,
    vault: Arc<dyn SecretStore>,
    /// 当前已装配的 provider：id → trait object。
    providers: RwLock<HashMap<String, Arc<dyn ChatProvider>>>,
}

impl std::fmt::Debug for ProviderRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ids = self
            .inner
            .providers
            .read()
            .map(|m| m.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        f.debug_struct("ProviderRegistry")
            .field("providers", &ids)
            .finish()
    }
}

impl ProviderRegistry {
    /// 绑定共享数据库与保险库，并立即装配当前已持久化的全部 provider。
    pub fn new(
        db: Arc<crate::core::storage::Db>,
        vault: Arc<dyn SecretStore>,
    ) -> ProviderResult<Self> {
        let registry = Self {
            inner: Arc::new(ProviderRegistryInner {
                db,
                vault,
                providers: RwLock::new(HashMap::new()),
            }),
        };
        registry.rebuild()?;
        Ok(registry)
    }

    /// 临时借用一个仓储句柄（生命周期绑定到 &self）。
    fn store(&self) -> ProviderConfigStore<'_> {
        ProviderConfigStore::new(&self.inner.db, self.inner.vault.as_ref())
    }

    /// 读全部配置（不含密钥），供 list_providers 命令。
    pub fn list_configs(&self) -> Result<Vec<ProviderConfig>, ProviderConfigError> {
        self.store().list()
    }

    /// 某 provider 是否已在保险库存有 key（只回布尔态，绝不回明文）。
    pub fn has_secret(&self, id: &str) -> Result<bool, ProviderConfigError> {
        self.store().has_secret(id)
    }

    /// 新建 provider 配置（不含 key），成功后重建注册表。
    pub fn create_config(&self, config: &ProviderConfig) -> Result<(), ProviderConfigError> {
        self.store().create(config)?;
        self.rebuild().map_err(Self::to_config_error)?;
        Ok(())
    }

    /// 更新 provider 非敏感配置，成功后重建（base_url/kind 变化需重建 adapter）。
    pub fn update_config(&self, config: &ProviderConfig) -> Result<(), ProviderConfigError> {
        self.store().update(config)?;
        self.rebuild().map_err(Self::to_config_error)?;
        Ok(())
    }

    /// 写入/轮换/清除 API key，成功后重建（adapter 构造时读取新密钥）。
    pub fn set_api_key(&self, id: &str, api_key: &str) -> Result<(), ProviderConfigError> {
        self.store().set_api_key(id, api_key)?;
        self.rebuild().map_err(Self::to_config_error)?;
        Ok(())
    }

    /// 删除 provider 并级联清密钥，成功后重建。
    pub fn delete_config(&self, id: &str) -> Result<(), ProviderConfigError> {
        self.store().delete(id)?;
        self.rebuild().map_err(Self::to_config_error)?;
        Ok(())
    }

    /// 按 id 取一个已装配的 ChatProvider；未配置返回 None（上层回落 mock）。
    pub fn get(&self, id: &str) -> Option<Arc<dyn ChatProvider>> {
        self.inner
            .providers
            .read()
            .expect("provider registry lock poisoned")
            .get(id)
            .cloned()
    }

    /// 当前已装配 provider 的 id 列表（排序，便于诊断/测试）。
    pub fn provider_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .inner
            .providers
            .read()
            .expect("provider registry lock poisoned")
            .keys()
            .cloned()
            .collect();
        ids.sort();
        ids
    }

    /// 全量重建：读全部配置 → 逐个取 key 构造 adapter，替换缓存表。
    ///
    /// 单个 provider 构造失败（如 base_url 非法、HTTP 客户端装配失败）不阻断其余 provider，
    /// 而是跳过并记录到 stderr（E1S6 日志底座落地前的过渡），保证故障隔离与 MCP hub 同构。
    pub fn rebuild(&self) -> ProviderResult<()> {
        let configs = self.store().list().map_err(|e| ProviderError::Unknown {
            message: format!("failed to load provider configs: {e}"),
        })?;

        let mut next: HashMap<String, Arc<dyn ChatProvider>> = HashMap::new();
        for config in configs {
            match self.build_provider(&config) {
                Ok(provider) => {
                    next.insert(config.id.clone(), provider);
                }
                Err(err) => {
                    eprintln!(
                        "provider registry: skip {} due to build failure: {err}",
                        config.id
                    );
                }
            }
        }

        let mut guard = self
            .inner
            .providers
            .write()
            .expect("provider registry lock poisoned");
        *guard = next;
        Ok(())
    }

    /// 按厂商类型构造单个 adapter（含 vault 密钥读取与默认 base URL 回落）。
    fn build_provider(&self, config: &ProviderConfig) -> ProviderResult<Arc<dyn ChatProvider>> {
        // 本地无鉴权后端可能没有 key：None → 空串，adapter 据此不发鉴权头。
        let api_key = self
            .store()
            .get_api_key(&config.id)
            .unwrap_or(None)
            .unwrap_or_default();

        let provider: Arc<dyn ChatProvider> = match config.kind {
            ProviderKind::Openai | ProviderKind::OpenaiCompatible => {
                let base_url = config
                    .base_url
                    .clone()
                    .filter(|u| !u.trim().is_empty())
                    .unwrap_or_else(|| DEFAULT_OPENAI_BASE_URL.to_string());
                Arc::new(OpenAiChatProvider::new(OpenAiProviderConfig {
                    id: config.id.clone(),
                    base_url,
                    api_key,
                })?)
            }
            ProviderKind::Anthropic => {
                let base_url = config
                    .base_url
                    .clone()
                    .filter(|u| !u.trim().is_empty())
                    .unwrap_or_else(|| DEFAULT_ANTHROPIC_BASE_URL.to_string());
                Arc::new(AnthropicChatProvider::new(AnthropicProviderConfig {
                    id: config.id.clone(),
                    base_url,
                    api_key,
                })?)
            }
        };
        Ok(provider)
    }

    /// 注册表重建期的运行时错误转配置错误（rebuild 的 ProviderError 不携带持久化语义，
    /// 这里归一到 storage_error 以复用配置域错误通道；消息保留原始诊断）。
    fn to_config_error(err: ProviderError) -> ProviderConfigError {
        ProviderConfigError::Storage(err.to_string())
    }
}
