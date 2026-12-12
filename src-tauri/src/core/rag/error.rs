// SPDX-License-Identifier: MIT

//! 本地知识库 RAG 域错误（M2S19 文档摄取与分块）。
//!
//! 与 `core::checkpoint::error`、`core::session::error` 同一纪律：底层存储/序列化错误
//! 归一为稳定字符串，不透传平台文本；稳定错误码由 IPC 层映射为 `AppError`，
//! 前端只按码分支、不解析文案。

/// 文档摄取/分块/检索前置存储操作失败。
#[derive(Debug, thiserror::Error)]
pub enum RagError {
    /// 输入不合法（空文档/分块配置越界/非法 id 或来源等），附带可读原因。
    #[error("invalid rag request: {0}")]
    Invalid(String),
    /// 指定文档或分块不存在。
    #[error("rag record not found: {0}")]
    NotFound(String),
    /// 持久化层失败（SQLite）。
    #[error("rag storage failure: {0}")]
    Storage(String),
    /// 分块/来源元数据序列化或反序列化失败。
    #[error("rag serialization failure: {0}")]
    Serde(#[from] serde_json::Error),
}

/// RAG 域结果别名。
pub type RagResult<T> = Result<T, RagError>;

impl RagError {
    /// 稳定错误码，供 IPC 层映射与前端分支判断（不随文案变化）。
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            RagError::Invalid(_) => "rag.invalid_request",
            RagError::NotFound(_) => "rag.not_found",
            RagError::Storage(_) => "rag.storage_error",
            RagError::Serde(_) => "rag.serde_error",
        }
    }
}

impl From<crate::core::storage::StorageError> for RagError {
    fn from(err: crate::core::storage::StorageError) -> Self {
        RagError::Storage(err.to_string())
    }
}

impl From<rusqlite::Error> for RagError {
    fn from(err: rusqlite::Error) -> Self {
        RagError::Storage(err.to_string())
    }
}
