// SPDX-License-Identifier: MIT

//! 纯函数文档分块器（M2S19）。
//!
//! 设计（验收：分块边界/重叠策略有单测、来源可回溯到文件行/会话消息、纯函数离线可测）：
//! - **字符级滑动窗口 + 重叠**：按 Unicode 标量值（`char`，不切 UTF-8 字节，中文安全）在文档
//!   字符序列上滑动，每块至多 `max_chars`，相邻块以 `overlap_chars` 重叠，保证跨块语义不被
//!   硬边界截断；重叠严格小于块长，避免零进展。
//! - **行号映射在原始窗口上计算**：每个窗口先据字符偏移映射到原文行区间（1-based，含起止），
//!   再 `trim` 空白做内容边界——行归属永远基于未裁剪窗口，杜绝「trim 后找不到行」的错配。
//! - 分块器**不碰数据库、不碰 tauri、不做嵌入**：只产出携带来源行 span 的 [`DraftChunk`]，
//!   来源定位（文件/会话）与持久化由 [`super::store`] 负责，嵌入留给后续 Story（S21/S22），
//!   因此本层与 embedding 路线（OQ-M2-2）完全解耦。

use serde::{Deserialize, Serialize};

/// 分块配置：块长上限与相邻块重叠（均以 Unicode 标量值计）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkConfig {
    /// 单块最大字符数（含重叠部分），必须 >= 1。
    pub max_chars: usize,
    /// 相邻块之间重复的字符数，必须满足 `overlap_chars < max_chars`。
    pub overlap_chars: usize,
}

impl Default for ChunkConfig {
    /// 经验默认：约 800 字一块、80 字重叠（10%），兼顾召回粒度与跨块上下文。
    fn default() -> Self {
        Self {
            max_chars: 800,
            overlap_chars: 80,
        }
    }
}

impl ChunkConfig {
    /// 构造并校验配置；越界返回可读错误（由仓储层归一为 [`crate::core::rag::RagError::Invalid`]）。
    ///
    /// # Errors
    /// `max_chars == 0` 或 `overlap_chars >= max_chars` 时返回静态说明。
    pub fn validated(max_chars: usize, overlap_chars: usize) -> Result<Self, &'static str> {
        if max_chars == 0 {
            return Err("max_chars must be >= 1");
        }
        if overlap_chars >= max_chars {
            return Err("overlap_chars must be < max_chars to guarantee progress");
        }
        Ok(Self {
            max_chars,
            overlap_chars,
        })
    }
}

/// 分块在原文中的行区间（1-based，闭区间），用于来源回溯。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineSpan {
    /// 起始行号（1-based，含）。
    pub start_line: u32,
    /// 结束行号（1-based，含）。
    pub end_line: u32,
}

/// 分块器产出的草稿块：内容 + 序号 + 原文行 span，尚未落库、不含向量。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftChunk {
    /// 文档内从 0 起的块序号（落库后即 chunk_index）。
    pub ordinal: u32,
    /// 已裁剪首尾空白的块文本。
    pub content: String,
    /// 该块在原文覆盖的行区间（基于未裁剪窗口映射）。
    pub line_span: LineSpan,
}

/// 把文档切分为带行号映射的草稿块。
///
/// 纯函数：相同输入恒得相同输出，无 IO、无随机，可离线毫秒级单测。
/// 全空白/空文档返回空向量（由仓储层在入口拒绝空摄取，这里保持「无内容则无块」的中性语义）。
#[must_use]
pub fn chunk_document(content: &str, config: ChunkConfig) -> Vec<DraftChunk> {
    // 先把行边界（每个 char 的所属行号）算一次，窗口映射按字节/字符偏移查表。
    let chars: Vec<char> = content.chars().collect();
    if chars.is_empty() || content.trim().is_empty() {
        return Vec::new();
    }
    let line_of = build_line_table(content, &chars);

    let total = chars.len();
    let step = config.max_chars - config.overlap_chars; // >= 1，由 validated 保证。
    let mut drafts = Vec::new();
    let mut start = 0usize;
    let mut ordinal: u32 = 0;

    while start < total {
        let end = (start + config.max_chars).min(total);
        let window: String = chars[start..end].iter().collect();
        let trimmed = window.trim();
        // 行 span 基于原始窗口（trim 之前），保证映射到真实原文行。
        let line_span = LineSpan {
            start_line: line_of[start],
            end_line: line_of[end - 1],
        };
        // 极端情况下整个窗口都是空白（理论上步进会跳过，这里防御性跳过空块）。
        if !trimmed.is_empty() {
            drafts.push(DraftChunk {
                ordinal,
                content: trimmed.to_string(),
                line_span,
            });
            ordinal += 1;
        }
        if end == total {
            break;
        }
        start += step;
    }
    drafts
}

/// 构造「字符序号 -> 行号（1-based）」表。换行符本身算它所在行，下一个字符进入新行。
fn build_line_table(_content: &str, chars: &[char]) -> Vec<u32> {
    let mut table = Vec::with_capacity(chars.len());
    let mut line: u32 = 1;
    for ch in chars {
        table.push(line);
        if *ch == '\n' {
            line += 1;
        }
    }
    table
}

/// 计算文档内容的稳定指纹（标准库 DefaultHasher，hex）。
///
/// 仅用于**同进程内增量去重**（内容未变则不重建分块），不承担跨语言/跨版本的一致性契约，
/// 故不引入 sha2 等新依赖；指纹随库版本可能变化的风险由「重新摄取即重建」的幂等语义兜住。
#[must_use]
pub fn content_hash(content: &str) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    content.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(max: usize, overlap: usize) -> ChunkConfig {
        ChunkConfig::validated(max, overlap).expect("valid config")
    }

    #[test]
    fn config_rejects_zero_size_and_non_advancing_overlap() {
        assert!(ChunkConfig::validated(0, 0).is_err());
        assert!(ChunkConfig::validated(10, 10).is_err());
        assert!(ChunkConfig::validated(10, 11).is_err());
        assert!(ChunkConfig::validated(1, 0).is_ok());
    }

    #[test]
    fn empty_and_whitespace_only_produce_no_chunks() {
        assert!(chunk_document("", cfg(10, 2)).is_empty());
        assert!(chunk_document("   \n\t  \n", cfg(10, 2)).is_empty());
    }

    #[test]
    fn short_document_is_a_single_trimmed_chunk_with_full_line_span() {
        let chunks = chunk_document("hello world", cfg(100, 10));
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].content, "hello world");
        assert_eq!(chunks[0].ordinal, 0);
        assert_eq!(
            chunks[0].line_span,
            LineSpan {
                start_line: 1,
                end_line: 1
            }
        );
    }

    #[test]
    fn splits_into_windows_with_overlap_and_monotonic_ordinals() {
        // 30 字符，块长 10、重叠 4 → 步进 6：窗口起点 0,6,12,18,24，即
        // [0,10)[6,16)[12,22)[18,28)[24,30)。起点 24 仍 < total(30)，循环照常发尾部窗口，
        // 仅在 end==total 后收口，共 5 块（保证末尾字符也落在某个块里，不被步进跳过）。
        let doc = "0123456789".repeat(3); // 长度 30
        assert_eq!(doc.chars().count(), 30);
        let chunks = chunk_document(&doc, cfg(10, 4));
        assert_eq!(chunks.len(), 5);
        for (i, c) in chunks.iter().enumerate() {
            assert_eq!(c.ordinal, i as u32, "ordinal must be dense from 0");
            assert!(c.content.chars().count() <= 10);
        }
        // 每个窗口内容与按字符偏移切片的期望完全一致（滑窗位置正确）。
        let starts = [0usize, 6, 12, 18, 24];
        for (i, &start) in starts.iter().enumerate() {
            let end = (start + 10).min(30);
            let expected: String = doc.chars().skip(start).take(end - start).collect();
            assert_eq!(chunks[i].content, expected, "window {i} offset mismatch");
        }
        // 相邻块重叠 4 字符：第二块前缀 == 第一块的后 4 字符。
        assert_eq!(&chunks[1].content[..4], &chunks[0].content[6..]);
        // 尾部窗口直达文档末尾，无字符丢失。
        assert_eq!(
            chunks[4].content.chars().last(),
            doc.chars().last(),
            "final chunk must reach the last char"
        );
        assert_eq!(
            chunks[4].content.chars().count(),
            6,
            "tail window is shorter"
        );
    }

    #[test]
    fn line_span_tracks_multiline_windows() {
        // 每行 5 字符 + 换行；块长 12 覆盖至少两行。
        let doc = "aaaa\nbbbb\ncccc\ndddd\n";
        let chunks = chunk_document(doc, cfg(12, 2));
        assert!(!chunks.is_empty());
        // 首块从第 1 行起；至少有一个块跨多行。
        assert_eq!(chunks[0].line_span.start_line, 1);
        assert!(
            chunks
                .iter()
                .any(|c| c.line_span.end_line > c.line_span.start_line),
            "a 12-char window over 5-char lines must span multiple lines: {chunks:?}"
        );
        // 最后一块的结束行不超过文档实际行数（4 行内容）。
        assert!(chunks.last().unwrap().line_span.end_line <= 4);
    }

    #[test]
    fn chinese_text_is_split_on_char_not_utf8_bytes() {
        // 每个汉字是一个 char（3 字节）；按字符切，绝不能产出非法 UTF-8 或拆坏汉字。
        let doc = "甲乙丙丁戊己庚辛壬癸";
        assert_eq!(doc.chars().count(), 10);
        let chunks = chunk_document(doc, cfg(4, 1));
        assert!(chunks.len() >= 3);
        for c in &chunks {
            for ch in c.content.chars() {
                assert!(doc.contains(ch), "chunk must only contain original chars");
            }
        }
        // 重组去重语义：所有块内容拼接后覆盖全部 10 个汉字（含重叠重复）。
        let joined: String = chunks.iter().map(|c| c.content.clone()).collect();
        for ch in doc.chars() {
            assert!(joined.contains(ch), "char {ch} must appear in some chunk");
        }
    }

    #[test]
    fn line_numbers_are_one_based_and_advance_on_newline() {
        let table = build_line_table("a\nb\nc", &"a\nb\nc".chars().collect::<Vec<_>>());
        assert_eq!(table, vec![1, 1, 2, 2, 3]);
    }

    #[test]
    fn content_hash_is_stable_and_distinguishes_content() {
        assert_eq!(content_hash("same"), content_hash("same"));
        assert_ne!(content_hash("alpha"), content_hash("beta"));
        assert_eq!(content_hash("").len(), 16, "hex u64 => 16 chars");
    }

    #[test]
    fn deterministic_output_across_calls() {
        let doc = "the quick brown fox jumps over the lazy dog. ".repeat(5);
        let config = cfg(40, 5);
        assert_eq!(chunk_document(&doc, config), chunk_document(&doc, config));
    }
}
