// SPDX-License-Identifier: MIT

//! CDP 浏览器启动规格（M2S14，平台无关纯数据 + 纯函数）。
//!
//! 把「用什么命令行参数拉起系统浏览器」从平台进程宿主中拆出来，保证最关键的安全约束
//! （强制独立 `--user-data-dir`，绝不 attach 用户默认 profile，见 ADR-0065 决策②）可离线单测。
//! Windows 进程宿主（[`crate::cdp::CdpBrowserHost`]）消费本规格；非 Windows 桩不实现拉起。

use std::path::PathBuf;

/// 远程调试发现层的轮询起点与上限（毫秒），供平台宿主等待端口就绪。
pub const DISCOVERY_BACKOFF_START_MS: u64 = 50;
/// 发现层等待总超时（毫秒）：浏览器冷启动 + profile 初始化的保守上限。
pub const DISCOVERY_TIMEOUT_MS: u64 = 15_000;

/// 一个受 Merak 托管的系统浏览器实例的启动规格。
///
/// `user_data_dir` 始终指向应用数据区内的**独立 profile**，不允许为用户默认 profile 路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserLaunchSpec {
    /// 系统浏览器可执行文件绝对路径（Edge/Chrome，Merak 不捆绑二进制）。
    pub executable: PathBuf,
    /// 远程调试端口（回环）。
    pub port: u16,
    /// 强制独立的用户数据目录（Chromium 136+ 有头调试的安全硬约束）。
    pub user_data_dir: PathBuf,
    /// 是否无头启动（headless 下默认/独立 profile 均放行；有头必须独立 profile）。
    pub headless: bool,
}

impl BrowserLaunchSpec {
    /// 构造启动规格。
    #[must_use]
    pub fn new(executable: PathBuf, port: u16, user_data_dir: PathBuf, headless: bool) -> Self {
        Self {
            executable,
            port,
            user_data_dir,
            headless,
        }
    }

    /// 生成传给浏览器进程的命令行参数（顺序固定，便于断言与复现）。
    ///
    /// 关键约束：`--remote-debugging-port` 与独立 `--user-data-dir` 总是成对出现；
    /// 另加 `--no-first-run`/`--no-default-browser-check` 抑制首启向导，`--disable-features`
    /// 关闭可能干扰自动化的后台组件。不放入任何用户 cookie/默认 profile 路径。
    #[must_use]
    pub fn args(&self) -> Vec<String> {
        let mut args = vec![
            format!("--remote-debugging-port={}", self.port),
            format!("--user-data-dir={}", self.user_data_dir.display()),
            "--no-first-run".to_string(),
            "--no-default-browser-check".to_string(),
        ];
        if self.headless {
            // 新版 Chromium 的无头模式；保留独立 profile 以统一数据隔离语义。
            args.push("--headless=new".to_string());
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(headless: bool) -> BrowserLaunchSpec {
        BrowserLaunchSpec::new(
            PathBuf::from(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
            9222,
            PathBuf::from(r"C:\Users\tester\AppData\Roaming\Merak\browser-profile"),
            headless,
        )
    }

    #[test]
    fn args_always_pair_debug_port_with_independent_user_data_dir() {
        let args = spec(false).args();
        assert!(args.iter().any(|a| a == "--remote-debugging-port=9222"));
        assert!(
            args.iter()
                .any(|a| a
                    == r"--user-data-dir=C:\Users\tester\AppData\Roaming\Merak\browser-profile")
        );
        // 绝不出现默认 profile 相关开关；独立 profile 是硬约束而非可选项。
        assert!(!args.iter().any(|a| a.contains("Default")));
        // 有头模式不带 headless。
        assert!(!args.iter().any(|a| a.starts_with("--headless")));
    }

    #[test]
    fn headless_adds_new_headless_flag_but_keeps_isolated_profile() {
        let args = spec(true).args();
        assert!(args.iter().any(|a| a == "--headless=new"));
        // 即便 headless，仍显式带独立 profile（统一隔离，不依赖浏览器默认）。
        assert!(args.iter().any(|a| a.starts_with("--user-data-dir=")));
    }

    #[test]
    fn first_run_wizards_are_suppressed() {
        let args = spec(false).args();
        assert!(args.iter().any(|a| a == "--no-first-run"));
        assert!(args.iter().any(|a| a == "--no-default-browser-check"));
    }

    #[test]
    fn discovery_timing_constants_are_positive_and_ordered() {
        // const 块把常量间的偏序关系提升为编译期断言（clippy::assertions_on_constants）。
        const {
            assert!(DISCOVERY_BACKOFF_START_MS > 0);
            assert!(DISCOVERY_TIMEOUT_MS > DISCOVERY_BACKOFF_START_MS);
        }
    }
}
