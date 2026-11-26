// SPDX-License-Identifier: MIT

//! 纯 SSE（Server-Sent Events）帧解码器（E4S1）。
//!
//! 只负责把任意切分的字节流还原成 SSE 事件，不做任何 IO、不绑定具体厂商 JSON。
//! E4S2 的 OpenAI/Anthropic adapter 负责 HTTP 读取后把 body 字节喂给本解码器，
//! 再各自解析 `data` 负载里的厂商 JSON。遵循 WHATWG HTML §9.2.6 的事件流解析约定，
//! 但做了桌面场景的务实裁剪：仅处理 `data`/`event`/`id`/`retry` 与注释行，重试用时不持久化。

/// 一个完整 SSE 事件（以空行分发）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SseEvent {
    /// `event:` 行指定的事件类型；未给出时为 None（调用方按默认 message 处理）。
    pub event: Option<String>,
    /// 所有 `data:` 行，按出现顺序用 `\n` 连接（不含末尾换行）。
    pub data: String,
    /// 最后一个 `id:` 行；本解码器只透传，不维护 Last-Event-ID。
    pub id: Option<String>,
}

/// 有状态的 SSE 解码器。跨 chunk 保留半行/半事件缓冲，逐次 `push` 取已完整的事件。
#[derive(Debug, Clone, Default)]
pub struct SseDecoder {
    /// 尚未遇到行分隔符的半行。
    pending_line: String,
    /// 当前事件累积的 data 行。
    data_lines: Vec<String>,
    /// 当前事件的 event 行（块内只记最后一个）。
    event_line: Option<String>,
    /// 当前事件的 id 行。
    id_line: Option<String>,
}

impl SseDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// 喂入一段可能在任意位置截断的 UTF-8 文本，返回本次新完整的事件（保持顺序）。
    /// 末尾不完整的行留存在缓冲里，等下一次 push。
    pub fn push(&mut self, chunk: &str) -> Vec<SseEvent> {
        let mut events = Vec::new();
        self.pending_line.push_str(chunk);

        // 按换行切分；最后一段若没有结尾换行则是半行，留到下次。
        let raw = std::mem::take(&mut self.pending_line);
        let mut lines = raw.split('\n');
        let last = lines.next_back().unwrap_or("");
        // split('\n') 在以 \n 结尾时末尾会产生一个空串 ""，该空串代表一次正常分发，
        // 不能无条件当半行留存；用 ends_with 判断它是否真的是未完成内容。
        for line in lines {
            self.process_line(strip_cr(line), &mut events);
        }
        if raw.ends_with('\n') {
            // 末段空串是分隔符的一部分：把它作为空行触发分发。
            self.process_line("", &mut events);
        } else {
            self.pending_line.push_str(strip_cr(last));
        }
        events
    }

    /// 流结束时调用：刷新仍在缓冲、但没有尾随空行的事件（容错，部分服务端不严格发空行）。
    pub fn finish(&mut self) -> Option<SseEvent> {
        // 先处理可能残留的最后一行。
        if !self.pending_line.is_empty() {
            let line = std::mem::take(&mut self.pending_line);
            let mut events = Vec::new();
            self.process_line(strip_cr(&line), &mut events);
            debug_assert!(events.is_empty(), "a single line must not dispatch");
        }
        self.take_event_if_any()
    }

    fn process_line(&mut self, line: &str, events: &mut Vec<SseEvent>) {
        if line.is_empty() {
            // 空行 = 事件分发边界。
            if let Some(ev) = self.take_event_if_any() {
                events.push(ev);
            }
            return;
        }
        if line.starts_with(':') {
            // 注释/心跳行，忽略。
            return;
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            // 无冒号的行：字段名即整行，值为空。
            None => (line, ""),
        };
        match field {
            "data" => self.data_lines.push(value.to_string()),
            "event" => self.event_line = Some(value.to_string()),
            "id" => self.id_line = Some(value.to_string()),
            "retry" => {
                // 重连间隔由更上层（E4S2 传输层）决定，M0 解析但不持久化。
            }
            _ => {
                // 未知字段按规范忽略。
            }
        }
    }

    /// 若当前事件块有任何内容则取出并重置块状态；纯注释/空块返回 None。
    fn take_event_if_any(&mut self) -> Option<SseEvent> {
        if self.data_lines.is_empty() && self.event_line.is_none() && self.id_line.is_none() {
            // 空块（连续空行）不分发，但仍要清理状态。
            self.reset_block();
            return None;
        }
        let event = SseEvent {
            event: self.event_line.take(),
            data: self.data_lines.join("\n"),
            id: self.id_line.take(),
        };
        self.data_lines.clear();
        self.reset_block();
        Some(event)
    }

    fn reset_block(&mut self) {
        self.data_lines.clear();
        self.event_line = None;
        self.id_line = None;
    }
}

/// 去掉 CRLF 行尾的 `\r`（解码器统一按 `\n` 分行）。
fn strip_cr(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_single_complete_event() {
        let mut dec = SseDecoder::new();
        let events = dec.push("data: hello\n\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "hello");
        assert_eq!(events[0].event, None);
    }

    #[test]
    fn handles_crlf_line_endings() {
        let mut dec = SseDecoder::new();
        let events = dec.push("data: a\r\ndata: b\r\n\r\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "a\nb");
    }

    #[test]
    fn joins_multiple_data_lines_with_newline() {
        let mut dec = SseDecoder::new();
        let events = dec.push("data: line1\ndata:line2\ndata: line3\n\n");
        assert_eq!(events[0].data, "line1\nline2\nline3");
    }

    #[test]
    fn splits_across_arbitrary_chunk_boundaries() {
        let mut dec = SseDecoder::new();
        // 在 UTF-8/行中间任意切分，重组结果必须与一次性输入一致。
        let full = "event: update\ndata: {\"x\":1}\n\n: heartbeat\n\ndata: second\n\n";
        let mut collected = Vec::new();
        let bytes = full.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let step = (i % 3) + 1; // 1..3 的非均匀步长
            let end = (i + step).min(bytes.len());
            // 保证切在合法 char 边界（本测试全 ASCII，安全）。
            let piece = std::str::from_utf8(&bytes[i..end]).unwrap();
            collected.extend(dec.push(piece));
            i = end;
        }
        assert_eq!(collected.len(), 2);
        assert_eq!(collected[0].event.as_deref(), Some("update"));
        assert_eq!(collected[0].data, "{\"x\":1}");
        assert_eq!(collected[1].data, "second");
    }

    #[test]
    fn ignores_comments_heartbeats_and_unknown_fields() {
        let mut dec = SseDecoder::new();
        let events = dec.push(": ping\nretry: 1000\nfoo: bar\ndata: kept\n\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "kept");
    }

    #[test]
    fn blank_blocks_do_not_dispatch() {
        let mut dec = SseDecoder::new();
        let events = dec.push("\n\n\n");
        assert!(events.is_empty());
    }

    #[test]
    fn finish_flushes_event_without_trailing_blank_line() {
        let mut dec = SseDecoder::new();
        // 容错：服务端没发结尾空行。
        let events = dec.push("data: no-trail");
        assert!(events.is_empty());
        let flushed = dec.finish().expect("pending event should flush");
        assert_eq!(flushed.data, "no-trail");
        // 再次 finish 不应重复产出。
        assert!(dec.finish().is_none());
    }

    #[test]
    fn parses_openai_shaped_sentinel_sequence() {
        let mut dec = SseDecoder::new();
        let stream = "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n\
                       data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\n\
                       data: [DONE]\n\n";
        let events = dec.push(stream);
        assert_eq!(events.len(), 3);
        assert!(events[0].data.contains("Hel"));
        assert!(events[1].data.contains("lo"));
        assert_eq!(events[2].data, "[DONE]");
    }
}
