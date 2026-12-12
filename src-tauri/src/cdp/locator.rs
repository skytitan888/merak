// SPDX-License-Identifier: MIT

//! 浏览器元素定位（M2S15，平台无关纯逻辑）。
//!
//! 实现 ADR-0065 的寻址决策：**Accessibility 树（AX）优先、DOM 稳定选择器兜底，二者经
//! `backendDOMNodeId` 桥接；纯像素/坐标路线排除。** 本文件只做纯数据建模与纯函数匹配，
//! 不发任何 CDP 命令、不做 I/O，因此三平台都能用录制的真实 Chromium 帧离线单测。
//!
//! 关键稳定性约定：
//! - 前端 `nodeId` 会在导航/重渲染后失效，[`AxNode::backend_dom_node_id`] 跨文档稳定，
//!   定位结果只承载 `backendNodeId`，动作执行器据此经 `DOM.resolveNode` 取运行时对象，
//!   不缓存易失 `nodeId`（防元素漂移）。
//! - 匹配命中多个节点视为歧义、失败关闭，绝不盲点第一个；被 `ignored` 的 AX 节点不参与匹配。
//! - [`BrowserSelector`] 的 AX 语义条件（role/name）与 DOM 兜底 `css_selector` 是**降级关系**：
//!   任一 AX 语义条件给出即走 AX；一个语义条件都没有才允许仅用 CSS 选择器走 DOM 兜底。

use super::error::{CdpError, CdpResult};

/// 浏览器元素定位选择器：AX 语义字段全部给出时按 AND 过滤，CSS 选择器仅作 DOM 兜底。
///
/// 与桌面 UIA 的 `ElementSelector` 同构（中立逻辑名，不泄漏 Win32/CDP 常量），但独立建模，
/// 因为浏览器多一条 DOM 兜底通道且标识集合不同（`name` 对应 AX 可访问名 / `aria-label`）。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSelector {
    /// AX 角色逻辑名（如 `"button"`、`"checkbox"`、`"textField"`），精确匹配 `AXNode.role.value`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// AX 可访问名精确匹配（元素文本 / `aria-label` / 关联 label 解析后的名字）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// DOM 稳定选择器（`#id`、`[data-testid=...]` 等），仅在无 AX 语义条件时作兜底通道。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub css_selector: Option<String>,
}

impl BrowserSelector {
    /// 空选择器（无任何定位条件）。
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// 是否一个定位条件都没有。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.role.is_none() && self.name.is_none() && self.css_selector.is_none()
    }

    /// 是否走 AX 语义寻址（至少给出一个语义字段）。
    #[must_use]
    pub fn uses_ax(&self) -> bool {
        self.role.is_some() || self.name.is_some()
    }

    /// 校验选择器可执行：非空，且空白字符串不构成有效条件。
    ///
    /// # 错误
    /// 全空或所有给出的字段都是空白时返回 [`CdpError::Protocol`]（调用方误用，失败关闭）。
    pub fn validate(&self) -> CdpResult<()> {
        let has_ax = self.role.as_deref().is_some_and(|s| !s.trim().is_empty())
            || self.name.as_deref().is_some_and(|s| !s.trim().is_empty());
        let has_css = self
            .css_selector
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        if has_ax || has_css {
            Ok(())
        } else {
            Err(CdpError::Protocol {
                port: 0,
                detail: "browser selector must specify at least one of role/name/cssSelector"
                    .into(),
            })
        }
    }
}

/// 一个 Accessibility 树节点（只建模 Merak 寻址消费的稳定字段，其余忽略前向兼容）。
///
/// 线字段为 camelCase（`backendDOMNodeId`、`role.value`、`name.value`），`ignored` 缺省 false。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AxNode {
    /// 跨文档稳定的后端 DOM 节点 id；寻址命中后只信任它，不缓存易失前端 `nodeId`。
    /// 显式 rename：CDP 线字段是 `backendDOMNodeId`（大写 DOM），camelCase 规则会错误生成 `backendDomNodeId`。
    #[serde(default, rename = "backendDOMNodeId")]
    pub backend_dom_node_id: Option<i64>,
    /// 角色对象：线格式 `{ "role": { "value": "button" } }`。
    #[serde(default)]
    pub role: Option<AxValue>,
    /// 可访问名对象：线格式 `{ "name": { "value": "Confirm action" } }`。
    #[serde(default)]
    pub name: Option<AxValue>,
    /// 是否被 AX 忽略（装饰性节点）；忽略节点不参与匹配。
    #[serde(default)]
    pub ignored: bool,
    /// 所属 frame（本卡仅记录用于诊断，不做跨 frame 寻址）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_id: Option<String>,
}

impl AxNode {
    /// 角色逻辑名（缺省返回 None）。
    #[must_use]
    pub fn role_value(&self) -> Option<&str> {
        self.role.as_ref().map(|v| v.value.as_str())
    }

    /// 可访问名（缺省返回 None）。
    #[must_use]
    pub fn name_value(&self) -> Option<&str> {
        self.name.as_ref().map(|v| v.value.as_str())
    }
}

/// AX 节点的带类型值（role/name/value 都用 `{ "type": "...", "value": "..." }` 信封）。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AxValue {
    /// 实际字符串值（role 名、可访问名等）。
    #[serde(default)]
    pub value: String,
}

/// 定位命中的稳定元素句柄：只含跨导航稳定的 `backendNodeId` 与诊断用角色/名字。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocatedElement {
    /// 跨文档稳定的后端 DOM 节点 id（动作经 `DOM.resolveNode({backendNodeId})` 解析）。
    pub backend_node_id: i64,
    /// 命中节点的 AX 角色（诊断/审计用，可能缺省）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// 命中节点的可访问名（诊断/审计用，可能缺省）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// 解析 `Accessibility.getFullAXTree` 的 `result`，取出节点数组。
///
/// 线格式 `{ "nodes": [ AXNode, ... ] }`；缺字段或结构不符失败关闭，不返回空集冒充成功。
///
/// # 错误
/// `result` 不是对象或缺 `nodes` 数组时返回 [`CdpError::Protocol`]。
pub fn parse_ax_tree(result: &serde_json::Value) -> CdpResult<Vec<AxNode>> {
    let nodes = result
        .get("nodes")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| CdpError::Protocol {
            port: 0,
            detail: "Accessibility.getFullAXTree result missing 'nodes' array".into(),
        })?;
    nodes
        .iter()
        .map(|node| {
            serde_json::from_value::<AxNode>(node.clone()).map_err(|e| CdpError::Protocol {
                port: 0,
                detail: format!("failed to parse AX node: {e}"),
            })
        })
        .collect()
}

/// 单个 AX 节点是否满足选择器的全部 AX 语义条件（AND），忽略节点直接不匹配。
#[must_use]
fn ax_node_matches(node: &AxNode, selector: &BrowserSelector) -> bool {
    if node.ignored {
        return false;
    }
    if let Some(expected_role) = selector.role.as_deref() {
        if node.role_value() != Some(expected_role) {
            return false;
        }
    }
    if let Some(expected_name) = selector.name.as_deref() {
        if node.name_value() != Some(expected_name) {
            return false;
        }
    }
    true
}

/// 在 AX 树中按语义条件定位，返回唯一稳定元素句柄。
///
/// # 错误
/// - 选择器无 AX 语义条件（误用）→ [`CdpError::Protocol`]；
/// - 零命中 → [`CdpError::ElementNotFound`]（明确报缺失条件，不盲点）；
/// - 多命中（歧义）→ [`CdpError::AmbiguousMatch`]；
/// - 命中节点缺 `backendDOMNodeId`（无法桥接到 DOM）→ [`CdpError::Protocol`]。
pub fn locate_in_ax_tree(
    nodes: &[AxNode],
    selector: &BrowserSelector,
) -> CdpResult<LocatedElement> {
    if !selector.uses_ax() {
        return Err(CdpError::Protocol {
            port: 0,
            detail: "AX locating requires at least one semantic field (role/name)".into(),
        });
    }
    let matches: Vec<&AxNode> = nodes
        .iter()
        .filter(|node| ax_node_matches(node, selector))
        .collect();

    match matches.len() {
        0 => Err(CdpError::ElementNotFound {
            port: 0,
            detail: describe_selector(selector),
        }),
        1 => {
            let node = matches[0];
            let backend = node.backend_dom_node_id.ok_or_else(|| CdpError::Protocol {
                port: 0,
                detail: format!(
                    "matched AX node has no backendDOMNodeId, cannot bridge to DOM: {}",
                    describe_selector(selector)
                ),
            })?;
            Ok(LocatedElement {
                backend_node_id: backend,
                role: node.role_value().map(str::to_string),
                name: node.name_value().map(str::to_string),
            })
        }
        _ => Err(CdpError::AmbiguousMatch {
            port: 0,
            count: matches.len(),
            detail: describe_selector(selector),
        }),
    }
}

/// 把选择器条件渲染成稳定的人类可读描述（错误/审计用，不含运行时敏感值）。
#[must_use]
fn describe_selector(selector: &BrowserSelector) -> String {
    let mut parts = Vec::new();
    if let Some(role) = selector.role.as_deref() {
        parts.push(format!("role={role}"));
    }
    if let Some(name) = selector.name.as_deref() {
        parts.push(format!("name={name}"));
    }
    if let Some(css) = selector.css_selector.as_deref() {
        parts.push(format!("css={css}"));
    }
    parts.join(", ")
}

/// DOM 兜底命中：把 `DOM.querySelector`/`describeNode` 解析出的 `backendNodeId` 包成稳定句柄。
///
/// DOM 兜底路径（选择器无任何 AX 语义字段时）由动作执行器发 `DOM.getDocument` +
/// `DOM.querySelector` + `DOM.describeNode`，再调用本纯函数收口；`node_id == 0` 表示未命中。
///
/// # 错误
/// `backend_node_id` 为 0（Chromium 用 0 表示无节点）时返回 [`CdpError::ElementNotFound`]。
pub fn located_from_dom_backend(
    backend_node_id: i64,
    css_selector: &str,
) -> CdpResult<LocatedElement> {
    if backend_node_id == 0 {
        return Err(CdpError::ElementNotFound {
            port: 0,
            detail: format!("css={css_selector}"),
        });
    }
    Ok(LocatedElement {
        backend_node_id,
        role: None,
        name: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ax_node(backend: i64, role: &str, name: &str, ignored: bool) -> AxNode {
        AxNode {
            backend_dom_node_id: Some(backend),
            role: Some(AxValue {
                value: role.to_string(),
            }),
            name: Some(AxValue {
                value: name.to_string(),
            }),
            ignored,
            frame_id: None,
        }
    }

    #[test]
    fn selector_routing_and_validation() {
        let ax_only = BrowserSelector {
            role: Some("button".into()),
            name: None,
            css_selector: None,
        };
        assert!(ax_only.uses_ax());
        assert!(ax_only.validate().is_ok());

        let css_only = BrowserSelector {
            role: None,
            name: None,
            css_selector: Some("#ok".into()),
        };
        assert!(!css_only.uses_ax());
        assert!(css_only.validate().is_ok());

        assert!(BrowserSelector::empty().is_empty());
        assert!(BrowserSelector::empty().validate().is_err());
        let blank = BrowserSelector {
            role: Some("   ".into()),
            name: Some(String::new()),
            css_selector: None,
        };
        assert!(blank.validate().is_err());
    }

    #[test]
    fn locate_by_role_and_name_returns_stable_backend_id() {
        let nodes = vec![
            ax_node(4, "button", "Confirm action", false),
            ax_node(9, "checkBox", "Agree", false),
        ];
        let selector = BrowserSelector {
            role: Some("button".into()),
            name: Some("Confirm action".into()),
            css_selector: None,
        };
        let located = locate_in_ax_tree(&nodes, &selector).unwrap();
        assert_eq!(located.backend_node_id, 4);
        assert_eq!(located.role.as_deref(), Some("button"));
        assert_eq!(located.name.as_deref(), Some("Confirm action"));
    }

    #[test]
    fn locate_filters_by_role_alone_and_ignores_ignored_nodes() {
        let nodes = vec![
            ax_node(1, "button", "Decorative", true),
            ax_node(2, "button", "Real", false),
        ];
        let selector = BrowserSelector {
            role: Some("button".into()),
            name: None,
            css_selector: None,
        };
        let located = locate_in_ax_tree(&nodes, &selector).unwrap();
        // 唯一非 ignored 的 button 命中，ignored 节点不参与。
        assert_eq!(located.backend_node_id, 2);
    }

    #[test]
    fn no_match_is_element_not_found_not_a_blind_click() {
        let nodes = vec![ax_node(4, "button", "Confirm action", false)];
        let selector = BrowserSelector {
            role: Some("link".into()),
            name: None,
            css_selector: None,
        };
        let err = locate_in_ax_tree(&nodes, &selector).unwrap_err();
        assert_eq!(err.code(), "cdp.element_not_found");
        assert!(err.to_string().contains("role=link"));
    }

    #[test]
    fn multiple_matches_are_ambiguous_fail_closed() {
        let nodes = vec![
            ax_node(1, "button", "Same", false),
            ax_node(2, "button", "Same", false),
        ];
        let selector = BrowserSelector {
            role: Some("button".into()),
            name: Some("Same".into()),
            css_selector: None,
        };
        let err = locate_in_ax_tree(&nodes, &selector).unwrap_err();
        assert_eq!(err.code(), "cdp.ambiguous_match");
    }

    #[test]
    fn matched_node_without_backend_id_is_a_protocol_error() {
        let mut node = ax_node(4, "button", "B", false);
        node.backend_dom_node_id = None;
        let selector = BrowserSelector {
            role: Some("button".into()),
            name: None,
            css_selector: None,
        };
        let err = locate_in_ax_tree(&[node], &selector).unwrap_err();
        assert_eq!(err.code(), "cdp.protocol_error");
    }

    #[test]
    fn ax_locate_requires_semantic_fields() {
        let selector = BrowserSelector {
            role: None,
            name: None,
            css_selector: Some("#ok".into()),
        };
        let err = locate_in_ax_tree(&[], &selector).unwrap_err();
        assert_eq!(err.code(), "cdp.protocol_error");
    }

    #[test]
    fn parse_real_chromium_ax_tree_payload() {
        // 对齐 ADR-0065 探针实测帧：role/name 是带 type/value 的对象，camelCase backendDOMNodeId。
        let result = json!({
            "nodes": [
                {"nodeId": 1, "role": {"type": "role", "value": "WebArea"}, "backendDOMNodeId": 1},
                {"nodeId": 2, "role": {"type": "role", "value": "button"},
                 "name": {"type": "name", "value": "Confirm action"},
                 "ignored": false, "backendDOMNodeId": 4},
                {"nodeId": 3, "role": {"type": "role", "value": "checkBox"},
                 "name": {"type": "name", "value": "Agree"},
                 "ignored": false, "backendDOMNodeId": 7}
            ]
        });
        let nodes = parse_ax_tree(&result).unwrap();
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[1].backend_dom_node_id, Some(4));
        assert_eq!(nodes[1].role_value(), Some("button"));
        assert_eq!(nodes[1].name_value(), Some("Confirm action"));
        assert!(!nodes[1].ignored);

        let selector = BrowserSelector {
            role: Some("checkBox".into()),
            name: Some("Agree".into()),
            css_selector: None,
        };
        assert_eq!(
            locate_in_ax_tree(&nodes, &selector)
                .unwrap()
                .backend_node_id,
            7
        );
    }

    #[test]
    fn parse_ax_tree_rejects_shapeless_payload() {
        assert!(parse_ax_tree(&json!({})).is_err());
        assert!(parse_ax_tree(&json!({"nodes": "not-array"})).is_err());
    }

    #[test]
    fn dom_backend_zero_means_not_found() {
        let ok = located_from_dom_backend(8, "#ok").unwrap();
        assert_eq!(ok.backend_node_id, 8);
        let err = located_from_dom_backend(0, "#missing").unwrap_err();
        assert_eq!(err.code(), "cdp.element_not_found");
    }
}
