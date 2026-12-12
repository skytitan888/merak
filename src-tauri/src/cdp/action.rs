// SPDX-License-Identifier: MIT

//! 浏览器动作执行器（M2S15，平台无关）。
//!
//! 在 [`super::locator`] 的定位纯函数之上，把受控动作落到 CDP 命令序列上。本模块不直接依赖
//! WebSocket/TCP：所有命令经 [`BrowserActionChannel`] 端口发出，Windows 宿主
//! （[`super::CdpBrowserHost`]）与离线脚本通道各自实现该端口，因此三平台都能用录制的真实
//! Chromium 响应离线单测，无需真实浏览器或网络。
//!
//! 设计边界（ADR-0065）：
//! - 寻址 AX 优先、DOM 兜底，二者在 [`super::locator`] 收口为跨文档稳定的 `backendNodeId`；
//!   动作只用 `backendNodeId` 经 `DOM.resolveNode` 解析运行时对象，不缓存易失前端 `nodeId`，
//!   导航/重渲染后重新定位即可恢复（防漂移）。
//! - 不用纯像素/坐标：点击走 `Runtime.callFunctionOn` 在元素对象上调用 `click()`，输入走
//!   `DOM.focus` + `Input.insertText`，不合成鼠标/键盘事件，也不开放任意 `Runtime.evaluate`。
//! - 失败机械停机（对齐 ADR-0045 的 `run_plan`）：[`run_browser_plan`] 第 N 个动作 Err 即返回，
//!   第 N+1 个绝不执行，成功前缀经 [`BrowserActionObserver`] 上报，无半完成无记录状态。

use std::time::Instant;

use serde_json::{json, Value};

use super::error::{CdpError, CdpResult};
use super::locator::{
    locate_in_ax_tree, located_from_dom_backend, parse_ax_tree, AxNode, BrowserSelector,
    LocatedElement,
};

/// 命令往返端口：发一条 CDP 方法并取回 `result`（错误已映射为 [`CdpError`]）。
///
/// 由 Windows 的 `CdpBrowserHost`（真实 WebSocket）与测试脚本通道实现；执行器只依赖该抽象。
/// 用 `async-trait`（对齐 `ChatProvider`）生成 Send future，满足 Tauri managed state 的线程约束。
#[async_trait::async_trait]
pub trait BrowserActionChannel: Send + Sync {
    /// 发送 CDP 命令并等待响应 result。
    async fn command(
        &self,
        method: &str,
        params: Option<serde_json::Value>,
    ) -> CdpResult<serde_json::Value>;
}

/// 受控浏览器动作枚举：覆盖 M2S15 验收的点击、输入、导航三类。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BrowserAction {
    /// 在定位到的元素上执行语义点击（元素对象 `click()`，非坐标点击）。
    Click { selector: BrowserSelector },
    /// 聚焦元素并插入文本（`DOM.focus` + `Input.insertText`）。
    InputText {
        selector: BrowserSelector,
        text: String,
    },
    /// 导航到给定 URL（`Page.navigate`）；高危域审批在 M2S16 接线，本卡只发命令。
    Navigate { url: String },
}

impl BrowserAction {
    /// 动作携带的元素选择器（导航无元素定位，返回 None）。
    #[must_use]
    pub fn selector(&self) -> Option<&BrowserSelector> {
        match self {
            BrowserAction::Click { selector } | BrowserAction::InputText { selector, .. } => {
                Some(selector)
            }
            BrowserAction::Navigate { .. } => None,
        }
    }
}

/// 单个浏览器动作的执行结果（成功路径）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserActionOutcome {
    /// 动作在计划中的下标（从 0 起），与 timeline/审计对齐。
    pub action_index: u32,
    /// 人类/机器可读细节（命中 backendNodeId、写入回读、导航 frameId 等），不含密钥。
    pub detail: String,
    /// 动作耗时（毫秒），由运行器统一测量。
    pub duration_ms: u64,
}

/// 观察者端口：动作开始/成功/失败三个时机的副作用出口（timeline、审计由集成层实现）。
pub trait BrowserActionObserver: Send + Sync {
    /// 动作即将执行。
    fn on_action_start(&self, _action_index: u32, _action: &BrowserAction) {}
    /// 动作成功完成。
    fn on_action_success(&self, _outcome: &BrowserActionOutcome) {}
    /// 动作失败（运行器在此之后停机，不再执行后续动作）。
    fn on_action_failure(&self, _action_index: u32, _error: &CdpError) {}
}

/// 空观察者（测试与暂不接 timeline 的场景）。
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopBrowserObserver;

impl BrowserActionObserver for NoopBrowserObserver {}

/// 元素对象上的语义点击函数体（仅调用元素自身 `click()`，不触碰任意 JS 执行面）。
const CLICK_FUNCTION: &str = "function() { this.click(); }";

/// 浏览器动作执行器：泛型于命令端口，纯逻辑可离线驱动。
pub struct BrowserActionExecutor<P: BrowserActionChannel> {
    port: u16,
    channel: P,
}

impl<P: BrowserActionChannel> std::fmt::Debug for BrowserActionExecutor<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserActionExecutor")
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl<P: BrowserActionChannel> BrowserActionExecutor<P> {
    /// 在给定回环端口与命令通道上装配执行器。
    #[must_use]
    pub fn new(port: u16, channel: P) -> Self {
        Self { port, channel }
    }

    /// 执行单个动作；任一步失败即返回 Err，由 [`run_browser_plan`] 决定停机，不自行跳过。
    pub async fn execute_action(&self, action: &BrowserAction) -> CdpResult<BrowserActionOutcome> {
        match action {
            BrowserAction::Click { selector } => {
                let element = self.locate(selector).await?;
                self.click_element(&element).await?;
                Ok(BrowserActionOutcome {
                    action_index: 0,
                    detail: format!(
                        "clicked backendNodeId={} (role={:?}, name={:?})",
                        element.backend_node_id, element.role, element.name
                    ),
                    duration_ms: 0,
                })
            }
            BrowserAction::InputText { selector, text } => {
                let element = self.locate(selector).await?;
                self.input_text(&element, text).await?;
                Ok(BrowserActionOutcome {
                    action_index: 0,
                    detail: format!(
                        "input {} char(s) into backendNodeId={}",
                        text.chars().count(),
                        element.backend_node_id
                    ),
                    duration_ms: 0,
                })
            }
            BrowserAction::Navigate { url } => {
                let result = self
                    .channel
                    .command("Page.navigate", Some(json!({ "url": url })))
                    .await?;
                let frame_id = result
                    .get("frameId")
                    .and_then(Value::as_str)
                    .unwrap_or("<unknown>");
                Ok(BrowserActionOutcome {
                    action_index: 0,
                    detail: format!("navigated to {url} (frameId={frame_id})"),
                    duration_ms: 0,
                })
            }
        }
    }

    /// 定位元素：有 AX 语义条件走 Accessibility 树，否则走 DOM 稳定选择器兜底。
    async fn locate(&self, selector: &BrowserSelector) -> CdpResult<LocatedElement> {
        selector.validate().map_err(|e| rebase_port(e, self.port))?;
        let located = if selector.uses_ax() {
            self.locate_via_ax(selector).await
        } else {
            self.locate_via_dom(selector).await
        };
        located.map_err(|e| rebase_port(e, self.port))
    }

    /// AX 主路线：拉全量 AX 树后离线匹配，命中只保留稳定 backendNodeId。
    async fn locate_via_ax(&self, selector: &BrowserSelector) -> CdpResult<LocatedElement> {
        let result = self
            .channel
            .command("Accessibility.getFullAXTree", None)
            .await?;
        let nodes: Vec<AxNode> = parse_ax_tree(&result)?;
        locate_in_ax_tree(&nodes, selector)
    }

    /// DOM 兜底路线：getDocument → querySelector → describeNode，收口为 backendNodeId。
    async fn locate_via_dom(&self, selector: &BrowserSelector) -> CdpResult<LocatedElement> {
        let css = selector
            .css_selector
            .as_deref()
            .ok_or_else(|| CdpError::Protocol {
                port: self.port,
                detail: "DOM fallback requires a cssSelector".into(),
            })?;

        let document = self
            .channel
            .command("DOM.getDocument", Some(json!({})))
            .await?;
        let root_node_id = document
            .pointer("/root/nodeId")
            .and_then(Value::as_i64)
            .ok_or_else(|| CdpError::Protocol {
                port: self.port,
                detail: "DOM.getDocument result missing root.nodeId".into(),
            })?;

        let query = self
            .channel
            .command(
                "DOM.querySelector",
                Some(json!({ "nodeId": root_node_id, "selector": css })),
            )
            .await?;
        let front_node_id =
            query
                .get("nodeId")
                .and_then(Value::as_i64)
                .ok_or_else(|| CdpError::Protocol {
                    port: self.port,
                    detail: "DOM.querySelector result missing nodeId".into(),
                })?;
        // Chromium 用 0 表示未命中；不继续 describeNode，直接失败关闭。
        if front_node_id == 0 {
            return located_from_dom_backend(0, css);
        }

        let described = self
            .channel
            .command("DOM.describeNode", Some(json!({ "nodeId": front_node_id })))
            .await?;
        let backend = described
            .pointer("/node/backendNodeId")
            .and_then(Value::as_i64)
            .ok_or_else(|| CdpError::Protocol {
                port: self.port,
                detail: "DOM.describeNode result missing node.backendNodeId".into(),
            })?;
        located_from_dom_backend(backend, css)
    }

    /// 把稳定 backendNodeId 解析为运行时对象并语义点击。
    async fn click_element(&self, element: &LocatedElement) -> CdpResult<()> {
        let object_id = self.resolve_object_id(element.backend_node_id).await?;
        self.channel
            .command(
                "Runtime.callFunctionOn",
                Some(json!({
                    "objectId": object_id,
                    "functionDeclaration": CLICK_FUNCTION,
                    "returnByValue": true,
                })),
            )
            .await?;
        Ok(())
    }

    /// 聚焦元素并插入文本（不合成物理键盘事件）。
    async fn input_text(&self, element: &LocatedElement, text: &str) -> CdpResult<()> {
        // 先解析确认对象存在（元素已脱离文档时这里失败关闭），再聚焦、插入。
        let _object_id = self.resolve_object_id(element.backend_node_id).await?;
        self.channel
            .command(
                "DOM.focus",
                Some(json!({ "backendNodeId": element.backend_node_id })),
            )
            .await?;
        self.channel
            .command("Input.insertText", Some(json!({ "text": text })))
            .await?;
        Ok(())
    }

    /// 经 backendNodeId 取运行时对象 objectId（跨导航重定位后的统一入口）。
    async fn resolve_object_id(&self, backend_node_id: i64) -> CdpResult<String> {
        let result = self
            .channel
            .command(
                "DOM.resolveNode",
                Some(json!({ "backendNodeId": backend_node_id })),
            )
            .await?;
        result
            .pointer("/object/objectId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| CdpError::Protocol {
                port: self.port,
                detail: "DOM.resolveNode result missing object.objectId".into(),
            })
    }
}

/// 把纯定位函数产生的端口 0 错误重绑定到执行器实际端口（传输类错误已带端口，原样返回）。
fn rebase_port(err: CdpError, port: u16) -> CdpError {
    match err {
        CdpError::Protocol { port: 0, detail } => CdpError::Protocol { port, detail },
        CdpError::ElementNotFound { port: 0, detail } => CdpError::ElementNotFound { port, detail },
        CdpError::AmbiguousMatch {
            port: 0,
            count,
            detail,
        } => CdpError::AmbiguousMatch {
            port,
            count,
            detail,
        },
        other => other,
    }
}

/// 顺序执行浏览器动作计划，任一动作失败即安全停机（对齐桌面 `run_plan` 语义）。
///
/// - 第 N 个动作 Err 时立即返回，第 N+1 及之后绝不执行；
/// - 前 N-1 个成功结果已通过 observer 上报，错误路径下仍可从 observer 取回成功前缀；
/// - 全部成功时返回与输入等长、下标一一对应的结果序列，耗时由本运行器统一测量。
pub async fn run_browser_plan<P, O>(
    executor: &BrowserActionExecutor<P>,
    observer: &O,
    actions: &[BrowserAction],
) -> CdpResult<Vec<BrowserActionOutcome>>
where
    P: BrowserActionChannel,
    O: BrowserActionObserver + ?Sized,
{
    let mut outcomes = Vec::with_capacity(actions.len());
    for (index, action) in actions.iter().enumerate() {
        let action_index = u32::try_from(index).unwrap_or(u32::MAX);
        observer.on_action_start(action_index, action);
        let started = Instant::now();
        match executor.execute_action(action).await {
            Ok(mut outcome) => {
                outcome.action_index = action_index;
                outcome.duration_ms = started.elapsed().as_millis() as u64;
                observer.on_action_success(&outcome);
                outcomes.push(outcome);
            }
            Err(err) => {
                observer.on_action_failure(action_index, &err);
                return Err(err);
            }
        }
    }
    Ok(outcomes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    /// 记录调用并按 FIFO 返回预置响应的脚本通道（离线驱动，无 WebSocket）。
    #[derive(Default)]
    struct ScriptedChannel {
        calls: Mutex<Vec<(String, Option<Value>)>>,
        replies: Mutex<VecDeque<CdpResult<Value>>>,
    }

    impl ScriptedChannel {
        fn new(replies: Vec<CdpResult<Value>>) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                replies: Mutex::new(replies.into_iter().collect()),
            }
        }

        fn calls(&self) -> Vec<(String, Option<Value>)> {
            self.calls.lock().unwrap().clone()
        }

        fn methods(&self) -> Vec<String> {
            self.calls().into_iter().map(|(m, _)| m).collect()
        }
    }

    #[async_trait::async_trait]
    impl BrowserActionChannel for ScriptedChannel {
        async fn command(&self, method: &str, params: Option<Value>) -> CdpResult<Value> {
            self.calls
                .lock()
                .unwrap()
                .push((method.to_string(), params));
            self.replies.lock().unwrap().pop_front().unwrap_or_else(|| {
                Err(CdpError::Protocol {
                    port: 0,
                    detail: "scripted channel exhausted".into(),
                })
            })
        }
    }

    fn ax_tree_json() -> Value {
        json!({
            "nodes": [
                {"role": {"value": "WebArea"}, "backendDOMNodeId": 1},
                {"role": {"value": "button"}, "name": {"value": "Confirm action"},
                 "ignored": false, "backendDOMNodeId": 4},
                {"role": {"value": "checkBox"}, "name": {"value": "Agree"},
                 "ignored": false, "backendDOMNodeId": 7}
            ]
        })
    }

    fn click_selector() -> BrowserSelector {
        BrowserSelector {
            role: Some("button".into()),
            name: Some("Confirm action".into()),
            css_selector: None,
        }
    }

    #[tokio::test]
    async fn click_uses_ax_then_resolve_and_call_function_on() {
        let channel = ScriptedChannel::new(vec![
            Ok(ax_tree_json()),
            Ok(json!({"object": {"objectId": "obj-4"}})),
            Ok(json!({"result": {"value": null}})),
        ]);
        let executor = BrowserActionExecutor::new(9222, channel);
        let outcome = executor
            .execute_action(&BrowserAction::Click {
                selector: click_selector(),
            })
            .await
            .unwrap();

        let calls = executor.channel.calls();
        assert_eq!(
            executor.channel.methods(),
            vec![
                "Accessibility.getFullAXTree",
                "DOM.resolveNode",
                "Runtime.callFunctionOn",
            ]
        );
        // 定位只通过稳定 backendNodeId 桥接，不携带易失 nodeId。
        assert_eq!(calls[1].1.as_ref().unwrap()["backendNodeId"], json!(4));
        assert_eq!(calls[2].1.as_ref().unwrap()["objectId"], json!("obj-4"));
        assert_eq!(
            calls[2].1.as_ref().unwrap()["functionDeclaration"],
            json!(CLICK_FUNCTION)
        );
        assert!(outcome.detail.contains("backendNodeId=4"));
    }

    #[tokio::test]
    async fn element_not_found_fails_closed_without_blind_actions() {
        let channel = ScriptedChannel::new(vec![
            // AX 树里没有 link 角色。
            Ok(json!({"nodes": [{"role": {"value": "button"}, "backendDOMNodeId": 4}]})),
        ]);
        let executor = BrowserActionExecutor::new(9222, channel);
        let err = executor
            .execute_action(&BrowserAction::Click {
                selector: BrowserSelector {
                    role: Some("link".into()),
                    name: None,
                    css_selector: None,
                },
            })
            .await
            .unwrap_err();
        assert_eq!(err.code(), "cdp.element_not_found");
        assert_eq!(err.port(), Some(9222), "port rebased onto executor port");
        // 仅发了 AX 拉取，未发任何点击/解析命令——绝不盲点。
        assert_eq!(
            executor.channel.methods(),
            vec!["Accessibility.getFullAXTree"]
        );
    }

    #[tokio::test]
    async fn ambiguous_match_surfaces_stable_code() {
        let channel = ScriptedChannel::new(vec![Ok(json!({
            "nodes": [
                {"role": {"value": "button"}, "name": {"value": "Same"}, "backendDOMNodeId": 1},
                {"role": {"value": "button"}, "name": {"value": "Same"}, "backendDOMNodeId": 2}
            ]
        }))]);
        let executor = BrowserActionExecutor::new(9222, channel);
        let err = executor
            .execute_action(&BrowserAction::Click {
                selector: BrowserSelector {
                    role: Some("button".into()),
                    name: Some("Same".into()),
                    css_selector: None,
                },
            })
            .await
            .unwrap_err();
        assert_eq!(err.code(), "cdp.ambiguous_match");
    }

    #[tokio::test]
    async fn dom_fallback_uses_css_selector_chain() {
        let channel = ScriptedChannel::new(vec![
            Ok(json!({"root": {"nodeId": 1}})),
            Ok(json!({"nodeId": 8})),
            Ok(json!({"node": {"nodeName": "BUTTON", "backendNodeId": 4}})),
            Ok(json!({"object": {"objectId": "obj-4"}})),
            Ok(json!({"result": {}})),
        ]);
        let executor = BrowserActionExecutor::new(9222, channel);
        executor
            .execute_action(&BrowserAction::Click {
                selector: BrowserSelector {
                    role: None,
                    name: None,
                    css_selector: Some("#ok".into()),
                },
            })
            .await
            .unwrap();

        let calls = executor.channel.calls();
        assert_eq!(
            executor.channel.methods(),
            vec![
                "DOM.getDocument",
                "DOM.querySelector",
                "DOM.describeNode",
                "DOM.resolveNode",
                "Runtime.callFunctionOn",
            ]
        );
        assert_eq!(calls[1].1.as_ref().unwrap()["selector"], json!("#ok"));
        assert_eq!(calls[2].1.as_ref().unwrap()["nodeId"], json!(8));
        assert_eq!(calls[3].1.as_ref().unwrap()["backendNodeId"], json!(4));
    }

    #[tokio::test]
    async fn dom_query_zero_node_is_element_not_found() {
        let channel = ScriptedChannel::new(vec![
            Ok(json!({"root": {"nodeId": 1}})),
            Ok(json!({"nodeId": 0})),
        ]);
        let executor = BrowserActionExecutor::new(9222, channel);
        let err = executor
            .execute_action(&BrowserAction::Click {
                selector: BrowserSelector {
                    role: None,
                    name: None,
                    css_selector: Some("#missing".into()),
                },
            })
            .await
            .unwrap_err();
        assert_eq!(err.code(), "cdp.element_not_found");
        // 未命中后不再 describeNode。
        assert_eq!(
            executor.channel.methods(),
            vec!["DOM.getDocument", "DOM.querySelector"]
        );
    }

    #[tokio::test]
    async fn input_text_focuses_then_inserts_text() {
        let channel = ScriptedChannel::new(vec![
            Ok(ax_tree_json()),
            Ok(json!({"object": {"objectId": "obj-7"}})),
            Ok(json!({})),
            Ok(json!({})),
        ]);
        let executor = BrowserActionExecutor::new(9222, channel);
        executor
            .execute_action(&BrowserAction::InputText {
                selector: BrowserSelector {
                    role: Some("checkBox".into()),
                    name: Some("Agree".into()),
                    css_selector: None,
                },
                text: "hello".into(),
            })
            .await
            .unwrap();

        let calls = executor.channel.calls();
        assert_eq!(
            executor.channel.methods(),
            vec![
                "Accessibility.getFullAXTree",
                "DOM.resolveNode",
                "DOM.focus",
                "Input.insertText",
            ]
        );
        assert_eq!(calls[2].1.as_ref().unwrap()["backendNodeId"], json!(7));
        assert_eq!(calls[3].1.as_ref().unwrap()["text"], json!("hello"));
    }

    #[tokio::test]
    async fn navigate_sends_page_navigate_and_reports_frame() {
        let channel = ScriptedChannel::new(vec![Ok(json!({
            "frameId": "frame-1",
            "loaderId": "loader-1"
        }))]);
        let executor = BrowserActionExecutor::new(9222, channel);
        let outcome = executor
            .execute_action(&BrowserAction::Navigate {
                url: "https://example.test".into(),
            })
            .await
            .unwrap();
        assert_eq!(executor.channel.methods(), vec!["Page.navigate"]);
        assert!(outcome.detail.contains("frame-1"));
        assert!(outcome.detail.contains("https://example.test"));
    }

    #[tokio::test]
    async fn empty_selector_is_rejected_before_any_command() {
        let channel = ScriptedChannel::new(vec![]);
        let executor = BrowserActionExecutor::new(9222, channel);
        let err = executor
            .execute_action(&BrowserAction::Click {
                selector: BrowserSelector::empty(),
            })
            .await
            .unwrap_err();
        assert_eq!(err.code(), "cdp.protocol_error");
        assert!(executor.channel.calls().is_empty());
    }

    #[tokio::test]
    async fn run_plan_fail_stops_and_reports_success_prefix() {
        #[derive(Default)]
        struct RecordingObserver {
            started: Mutex<Vec<u32>>,
            failed: Mutex<Option<u32>>,
        }
        impl BrowserActionObserver for RecordingObserver {
            fn on_action_start(&self, idx: u32, _action: &BrowserAction) {
                self.started.lock().unwrap().push(idx);
            }
            fn on_action_failure(&self, idx: u32, _error: &CdpError) {
                *self.failed.lock().unwrap() = Some(idx);
            }
        }

        let channel = ScriptedChannel::new(vec![
            // 动作 0：导航成功。
            Ok(json!({"frameId": "f"})),
            // 动作 1：AX 定位零命中 → 失败。
            Ok(json!({"nodes": []})),
        ]);
        let executor = BrowserActionExecutor::new(9222, channel);
        let observer = RecordingObserver::default();
        let actions = vec![
            BrowserAction::Navigate {
                url: "https://a.test".into(),
            },
            BrowserAction::Click {
                selector: BrowserSelector {
                    role: Some("button".into()),
                    name: None,
                    css_selector: None,
                },
            },
            // 动作 2：绝不应执行。
            BrowserAction::Navigate {
                url: "https://never.test".into(),
            },
        ];

        let err = run_browser_plan(&executor, &observer, &actions)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "cdp.element_not_found");
        assert_eq!(*observer.started.lock().unwrap(), vec![0, 1]);
        assert_eq!(*observer.failed.lock().unwrap(), Some(1));
        // 只执行了动作 0 的 Page.navigate；动作 2 的导航绝不能发出。
        let navigate_count = executor
            .channel
            .methods()
            .iter()
            .filter(|m| m.as_str() == "Page.navigate")
            .count();
        assert_eq!(navigate_count, 1, "third action must not execute");
    }

    #[tokio::test]
    async fn transport_error_propagates_without_rebinding() {
        let channel = ScriptedChannel::new(vec![Err(CdpError::Disconnected {
            port: 9222,
            detail: "ws closed".into(),
        })]);
        let executor = BrowserActionExecutor::new(9222, channel);
        let err = executor
            .execute_action(&BrowserAction::Navigate {
                url: "https://x.test".into(),
            })
            .await
            .unwrap_err();
        assert_eq!(err.code(), "cdp.disconnected");
    }
}
