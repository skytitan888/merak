// SPDX-License-Identifier: MIT

//! 知识库分块的来源定位（M2S19）：每条分块都可回溯到具体文件行区间或会话消息。
//!
//! 分块器（[`super::chunk`]）只产出原文行 span，「这条块来自哪个文件/哪条会话消息」由本枚举
//! 在摄取时注入并随分块持久化，检索增强（S22）据此渲染可点击来源引用。

use serde::{Deserialize, Serialize};

use super::chunk::LineSpan;

/// 分块来源定位：文件（含行区间）或会话消息。
///
/// 序列化为带 `kind` 标签的 JSON 落库（`rag_chunks.source_json`），前向兼容：未知 `kind`
/// 在反序列化时失败关闭，由调用方报可解释错误，不静默丢来源。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceLocator {
    /// 来自本地文件：绝对/相对路径 + 该块覆盖的行区间。
    File {
        /// 摄取时记录的文件路径（正斜杠归一由调用方负责，本层原样存）。
        path: String,
        /// 块在文件内的行区间（1-based 闭区间）。
        line_span: LineSpan,
    },
    /// 来自某会话的一条消息。
    SessionMessage {
        /// 所属会话 id。
        session_id: String,
        /// 消息 id（可空：仅会话级摄取、无具体消息时）。
        message_id: Option<String>,
        /// 消息内的行区间（多行消息时仍可定位）。
        line_span: LineSpan,
    },
}

impl SourceLocator {
    /// 人类可读的来源短标，用于审计/调试，不含分块正文。
    #[must_use]
    pub fn display(&self) -> String {
        match self {
            SourceLocator::File {
                path, line_span, ..
            } => format!("{}:{}–{}", path, line_span.start_line, line_span.end_line),
            SourceLocator::SessionMessage {
                session_id,
                message_id,
                line_span,
            } => match message_id {
                Some(mid) => format!(
                    "session {session_id} msg {mid}:{}–{}",
                    line_span.start_line, line_span.end_line
                ),
                None => format!(
                    "session {session_id}:{}–{}",
                    line_span.start_line, line_span.end_line
                ),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_locator_round_trips_through_json() {
        let locator = SourceLocator::File {
            path: "docs/guide.md".to_string(),
            line_span: LineSpan {
                start_line: 3,
                end_line: 8,
            },
        };
        let json = serde_json::to_string(&locator).unwrap();
        assert!(json.contains("\"kind\":\"file\""), "tagged enum: {json}");
        let back: SourceLocator = serde_json::from_str(&json).unwrap();
        assert_eq!(back, locator);
        assert!(back.display().contains("docs/guide.md:3–8"));
    }

    #[test]
    fn session_message_locator_supports_optional_message_id() {
        let with_msg = SourceLocator::SessionMessage {
            session_id: "s1".into(),
            message_id: Some("m9".into()),
            line_span: LineSpan {
                start_line: 1,
                end_line: 2,
            },
        };
        assert!(with_msg.display().contains("msg m9"));
        let no_msg = SourceLocator::SessionMessage {
            session_id: "s1".into(),
            message_id: None,
            line_span: LineSpan {
                start_line: 1,
                end_line: 1,
            },
        };
        let json = serde_json::to_string(&no_msg).unwrap();
        let back: SourceLocator = serde_json::from_str(&json).unwrap();
        assert_eq!(back, no_msg);
        assert!(back.display().contains("session s1"));
    }
}
