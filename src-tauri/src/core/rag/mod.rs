// SPDX-License-Identifier: MIT

//! 本地知识库 RAG（M2  epic E4 / F14）。
//!
//! 分层与边界（core 层 tauri-free，可在普通 `cargo test` 离线全测）：
//! - [`chunk`]：纯函数分块器（字符级滑窗 + 重叠 + 1-based 行 span + 内容指纹），不碰存储与嵌入。
//! - [`source`]：分块来源定位（文件行区间 / 会话消息），序列化为 JSON 随分块落库，支持来源回溯。
//! - [`store`]：文档/分块仓储，SQLite 两表 + 外键级联 + 单事务原子发布 + 内容指纹增量去重。
//! - [`error`]：域错误与稳定码（`rag.*`），供 IPC 层映射。
//!
//! 本 Story（M2S19）只到「摄取 + 分块 + 持久化 + 来源」为止：向量列与 sqlite-vec 虚表在 S20
//! 引入，embedding 适配在 S21（OQ-M2-2 的本地/BYOK 取舍在那里落地），检索增强在 S22。
//! 因此本模块当前零新原生依赖、不 `load_extension`，演进时向量表复用 `document_id`/`chunk_id`
//! 外键即可继承同一条级联清理路径。

mod chunk;
mod error;
mod source;
mod store;
mod vector;

pub use chunk::{chunk_document, content_hash, ChunkConfig, DraftChunk, LineSpan};
pub use error::{RagError, RagResult};
pub use source::SourceLocator;
pub use store::{
    IngestOutcome, IngestRequest, RagChunkRecord, RagDocumentRecord, RagStore, SourceResolver,
};
pub use vector::{RagVectorStore, VectorNeighbor, EMBEDDING_DIMENSIONS};
