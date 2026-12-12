// SPDX-License-Identifier: MIT

//! CDP HTTP 发现层（M2S14，平台无关）。
//!
//! Chromium 系浏览器在远程调试端口上暴露三个 HTTP 端点（见 ADR-0065 实测）：
//! - `GET /json/version`：浏览器级元数据与浏览器级 WebSocket 地址；
//! - `GET /json/list`：当前全部 target（page/worker/…）及各自页面级 WebSocket 地址；
//! - `GET /json/protocol`：本机浏览器实际支持的协议面（能力探测用，本卡不消费）。
//!
//! 全部走回环 `http://127.0.0.1:<port>`（明文，无 TLS），用项目既有 reqwest（rustls-no-provider
//! + ring，不依赖系统证书库）。URL 构造拆成纯函数便于离线单测；只有抓取函数是异步网络 I/O。

use super::error::{CdpError, CdpResult};
use super::protocol::{BrowserVersion, TargetInfo};

/// 回环主机字面量；CDP 调试端口只监听回环，不构造可被远端访问的地址。
pub const LOOPBACK_HOST: &str = "127.0.0.1";

/// 构造 `/json/version` 完整 URL（纯函数，可离线单测）。
#[must_use]
pub fn version_endpoint(port: u16) -> String {
    format!("http://{LOOPBACK_HOST}:{port}/json/version")
}

/// 构造 `/json/list` 完整 URL（纯函数，可离线单测）。
#[must_use]
pub fn list_endpoint(port: u16) -> String {
    format!("http://{LOOPBACK_HOST}:{port}/json/list")
}

/// 从 target 列表筛出可自动化的页面标签页（保持发现顺序）。
#[must_use]
pub fn page_targets(targets: Vec<TargetInfo>) -> Vec<TargetInfo> {
    targets.into_iter().filter(TargetInfo::is_page).collect()
}

/// 抓取 `/json/version`，解析浏览器级元数据。
///
/// # 错误
/// 连接被拒（浏览器未起/端口未监听）、HTTP 非 2xx、JSON 结构不符均映射为
/// [`CdpError::Discovery`]，带稳定码 `cdp.discovery_failed`，不泄漏内部 URL 之外的环境信息。
pub async fn fetch_browser_version(port: u16) -> CdpResult<BrowserVersion> {
    let url = version_endpoint(port);
    let response =
        reqwest::Client::new()
            .get(&url)
            .send()
            .await
            .map_err(|e| CdpError::Discovery {
                port,
                detail: format!("GET /json/version failed: {e}"),
            })?;
    let status = response.status();
    if !status.is_success() {
        return Err(CdpError::Discovery {
            port,
            detail: format!("GET /json/version returned HTTP {status}"),
        });
    }
    let text = response.text().await.map_err(|e| CdpError::Discovery {
        port,
        detail: format!("reading /json/version body failed: {e}"),
    })?;
    serde_json::from_str(&text).map_err(|e| CdpError::Discovery {
        port,
        detail: format!("invalid /json/version payload: {e}"),
    })
}

/// 抓取 `/json/list`，解析全部 target。
///
/// # 错误
/// 同 [`fetch_browser_version`]：网络/HTTP/解析失败统一 [`CdpError::Discovery`]。
pub async fn fetch_targets(port: u16) -> CdpResult<Vec<TargetInfo>> {
    let url = list_endpoint(port);
    let response =
        reqwest::Client::new()
            .get(&url)
            .send()
            .await
            .map_err(|e| CdpError::Discovery {
                port,
                detail: format!("GET /json/list failed: {e}"),
            })?;
    let status = response.status();
    if !status.is_success() {
        return Err(CdpError::Discovery {
            port,
            detail: format!("GET /json/list returned HTTP {status}"),
        });
    }
    let text = response.text().await.map_err(|e| CdpError::Discovery {
        port,
        detail: format!("reading /json/list body failed: {e}"),
    })?;
    serde_json::from_str(&text).map_err(|e| CdpError::Discovery {
        port,
        detail: format!("invalid /json/list payload: {e}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_target_loopback_only() {
        assert_eq!(version_endpoint(9222), "http://127.0.0.1:9222/json/version");
        assert_eq!(list_endpoint(9222), "http://127.0.0.1:9222/json/list");
        // 绝不生成非回环主机。
        assert!(version_endpoint(1234).contains("127.0.0.1"));
        assert!(!version_endpoint(1234).contains("0.0.0.0"));
    }

    #[test]
    fn page_target_filter_keeps_order_and_drops_non_pages() {
        let targets = vec![
            TargetInfo {
                id: "p1".into(),
                kind: "page".into(),
                title: "One".into(),
                url: "https://a.test".into(),
                web_socket_debugger_url: Some("ws://127.0.0.1:9222/devtools/page/p1".into()),
            },
            TargetInfo {
                id: "w1".into(),
                kind: "service_worker".into(),
                title: "sw".into(),
                url: "https://a.test/sw.js".into(),
                web_socket_debugger_url: None,
            },
            TargetInfo {
                id: "p2".into(),
                kind: "page".into(),
                title: "Two".into(),
                url: "about:blank".into(),
                web_socket_debugger_url: Some("ws://127.0.0.1:9222/devtools/page/p2".into()),
            },
        ];
        let pages = page_targets(targets);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].id, "p1");
        assert_eq!(pages[1].id, "p2");
    }
}
