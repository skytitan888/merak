// SPDX-License-Identifier: MIT

//! 共享 TLS/HTTP 装配（E4S2）。
//!
//! # 为什么不用 reqwest 默认 TLS
//!
//! 本 crate 给 reqwest 选的是 `rustls-no-provider` feature：它只引入 rustls 连接器，
//! **不绑定任何密码学 provider**（reqwest 0.13 默认的 `rustls` feature 会拉 aws-lc-rs，
//! 该后端在本机需要 cmake/nasm/clang，工具链不具备）。因此这里在进程内显式装配
//! `ring`（只依赖 cc + MSVC 即可编译），并用 `webpki-roots` 自带的 Mozilla 根证书集，
//! 完全不读操作系统证书库——既规避安全软件对 SChannel/机器证书库的拦截，也让 TLS 行为
//! 跨平台一致。
//!
//! 装配路径：
//! 1. 进程级安装一次 [`ring::default_provider`]（幂等：重复安装返回已存在的 Arc）。
//! 2. 用 [`webpki_roots::TLS_SERVER_ROOTS`] 构造 [`rustls::ClientConfig`]。
//! 3. 经 [`reqwest::ClientBuilder::use_preconfigured_tls`] 注入，reqwest 识别为
//!    `TlsBackend::BuiltRustls` 并复用其 hyper-rustls 连接器（含 HTTP/2）。

use std::time::Duration;

use rustls::RootCertStore;

use crate::providers::error::{ProviderError, ProviderResult};

/// 进程级安装 ring 密码学 provider。
///
/// `CryptoProvider::install_default` 在已安装时返回 `Err(已安装的 Arc)`，两种结果都说明
/// ring 已成为当前进程的默认 provider，因此统一折叠成 `Ok(())`。在构造任何 rustls
/// [`ClientConfig`][rustls::ClientConfig] 之前必须先调用一次。
pub fn install_crypto_provider() -> ProviderResult<()> {
    match rustls::crypto::ring::default_provider().install_default() {
        Ok(()) => Ok(()),
        Err(_already_installed) => Ok(()),
    }
}

/// 构造一个只信任 webpki 自带根证书、使用 ring provider 的 rustls 客户端配置。
pub fn build_rustls_config() -> ProviderResult<rustls::ClientConfig> {
    install_crypto_provider()?;

    let mut root_store = RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

    Ok(rustls::ClientConfig::builder()
        .with_root_certificates(root_store)
        .with_no_client_auth())
}

/// 构造统一配置的 reqwest 客户端：预装配 rustls(ring + webpki-roots)，禁用系统代理，
/// 带连接与总超时。
///
/// 禁用系统代理是有意的：开发机环境变量里残留指向已失效本地端口（如 7890）的
/// `HTTP_PROXY/HTTPS_PROXY` 会让所有出站直接 ECONNREFUSED；桌面端用户的代理需求放到
/// 后续 Story 以显式配置项承接，M0 不走隐式环境代理。
pub fn build_http_client() -> ProviderResult<reqwest::Client> {
    let tls_config = build_rustls_config()?;
    let client = reqwest::Client::builder()
        .use_preconfigured_tls(tls_config)
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .user_agent(concat!("merak/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| ProviderError::Network {
            message: format!("failed to build HTTP client: {e}"),
        })?;
    Ok(client)
}
