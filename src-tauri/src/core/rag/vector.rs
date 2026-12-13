// SPDX-License-Identifier: MIT

//! 本地向量存储（M2S20）：sqlite-vec `vec0` 虚表 + 分块向量 CRUD/KNN。
//!
//! # 为什么虚表不进 schema 迁移
//! `rusqlite_migration` 的每一步只执行静态 SQL 字符串，无法在建 `vec0` 虚表前
//! 先 `load_extension`；而 vec0 DDL 要求扩展已在当前连接加载。因此本模块把
//! 「加载扩展 → 建虚表/触发器」做成**幂等的运行时初始化** [`RagVectorStore::ensure_ready`]，
//! 不提升 `user_version`（普通表仍由 storage 迁移 V11 管理，见 [`crate::core::storage`]）。
//! 虚表与向量随 SQLite 文件落盘，进程重开后重新加载扩展即可继续使用（ADR-0066 决策 3 实证）。
//!
//! # 实证约束（`.toolchain/rag-probe` 一次性探针，vec0 v0.1.9）
//! - 距离度量是**每列选项** `embedding FLOAT[N] distance_metric=cosine`；表级
//!   `distance_metric='cosine'` 会在建表期被拒。
//! - vec0 只接受 INTEGER rowid 主键；业务分块 id（`rchk-...`，TEXT）作为**辅助列**存放，
//!   该辅助列**无唯一约束**——盲 INSERT 会产生同一 chunk_id 的重复行、KNN 同时命中，
//!   故重嵌路径固定为「先 DELETE 后 INSERT」（[`RagVectorStore::upsert_chunk_vector`]）。
//! - vec0 虚表**无真实外键**，删 `rag_chunks` 不会自动清向量；本模块用
//!   `AFTER DELETE ON rag_chunks` 触发器把级联补回来（实证可对虚表生效）。
//! - 虚表写操作与普通表同在一个事务内，回滚对两侧都生效，故复用 [`Db::with_tx`] 原子发布。
//!
//! # 安全
//! 扩展加载固定走 RAII `LoadExtensionGuard`，启用窗口内只做一次受管 vendor 文件加载、
//! 不执行任何其他 SQL（防 `SELECT load_extension` 注入升级为代码执行，ADR-0066 决策 2）。
//! 扩展路径来自装配层解析的受管资源目录，不接受外部输入。

// workspace 默认 `deny(unsafe_code)`；本模块是 RAG 唯一需要 rusqlite
// `LoadExtensionGuard`（unsafe fn）的生产代码，故模块级最小开口；唯一 unsafe 块
// 就近注释安全论证，作用域内只加载一次受管 vendor 扩展、不执行任何其他 SQL。
#![allow(unsafe_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use rusqlite::Connection;

use crate::core::storage::{Db, StorageError, StorageResult};

use super::error::{RagError, RagResult};

/// 固定向量维度（384 = all-MiniLM-L6-v2 输出维度，ADR-0066 的本地量化地板模型）。
///
/// 固定维度而非按文档可变：vec0 一张虚表只能有一个向量列形状；BYOK 适配（S21）须把
/// 任意提供方输出标准化到该维度，超出的在嵌入层拒绝，而不是污染本表。
pub const EMBEDDING_DIMENSIONS: usize = 384;

/// vec0 虚表名（与 `rag_chunks` 分块表并列）。
const VECTOR_TABLE: &str = "rag_chunk_vectors";

/// 级联触发器名：分块删除时同步删除其向量（补 vec0 缺失的外键）。
const CASCADE_TRIGGER: &str = "trg_rag_chunks_vector_ad";

/// 向量查询结果：分块 id + 距离（度量固定为 cosine，越小越近；自身距离≈0）。
#[derive(Debug, Clone, PartialEq)]
pub struct VectorNeighbor {
    /// 命中的分块业务 id（`rag_chunks.id`，`rchk-...`）。
    pub chunk_id: String,
    /// cosine 距离，非负；0 表示方向完全一致。
    pub distance: f64,
}

/// 本地向量存储句柄。
///
/// 持共享 [`Db`]（单连接互斥）与扩展文件路径；[`RagVectorStore::ready`] 记录扩展是否已在
/// 该连接成功加载并建好虚表。所有数据方法先经 [`RagVectorStore::ensure_ready`] 失败关闭。
#[derive(Clone)]
pub struct RagVectorStore {
    db: Arc<Db>,
    extension_path: PathBuf,
    ready: Arc<AtomicBool>,
}

impl std::fmt::Debug for RagVectorStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RagVectorStore")
            .field("extension_path", &self.extension_path)
            .field("ready", &self.ready.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl RagVectorStore {
    /// 构造句柄；不立即加载扩展（首次数据操作或显式 [`Self::ensure_ready`] 时才加载），
    /// 这样扩展缺失不会阻断应用启动，只在真正用到向量能力时失败关闭。
    #[must_use]
    pub fn new(db: Arc<Db>, extension_path: PathBuf) -> Self {
        Self {
            db,
            extension_path,
            ready: Arc::new(AtomicBool::new(false)),
        }
    }

    /// 扩展/虚表是否已就绪。
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Relaxed)
    }

    /// 确保扩展已加载且虚表/触发器存在（幂等）。失败返回稳定码
    /// [`RagError::Extension`]（`rag.extension_unavailable`），不 panic、不静默降级。
    pub fn ensure_ready(&self) -> RagResult<()> {
        if self.ready.load(Ordering::Relaxed) {
            return Ok(());
        }
        // with_conn 闭包只能返回 StorageResult；两个初始化步骤内部把 rusqlite 错误
        // 归一为 StorageError，闭包外再统一映射为 RagError::Extension（稳定码语义不丢）。
        self.db
            .with_conn(|conn| {
                self.load_extension(conn)?;
                self.create_schema(conn)?;
                Ok(())
            })
            .map_err(|e| RagError::Extension(e.to_string()))?;
        self.ready.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// 在最小 Guard 窗口内加载受管 vec0 扩展；窗口内不执行任何其他 SQL。
    ///
    /// 返回 [`StorageError`] 以满足 `with_conn` 闭包约束；调用方
    /// [`RagVectorStore::ensure_ready`] 在外层统一映射为 `RagError::Extension`，
    /// 稳定错误码 `rag.extension_unavailable` 在边界处保留。
    fn load_extension(&self, conn: &Connection) -> StorageResult<()> {
        if !self.extension_path.is_file() {
            return Err(StorageError::Connection(format!(
                "sqlite-vec extension file not found: {}",
                self.extension_path.display()
            )));
        }
        // Safety: Guard 在作用域结束自动关闭扩展加载能力；作用域内仅对受管 vendor
        // 文件调用一次 load_extension，无任何外部可控 SQL，杜绝注入升级代码执行。
        let result = unsafe {
            let _guard = rusqlite::LoadExtensionGuard::new(conn)?;
            conn.load_extension(&self.extension_path, rusqlite::DEFAULT_NAME)
        };
        result?;

        // 加载后用 vec_version() 自检：损坏/非 vec0 扩展会在此或建表期暴露。
        let version: String = conn.query_row("SELECT vec_version()", [], |r| r.get(0))?;
        tracing::info!(vec_version = %version, "sqlite-vec extension loaded");
        Ok(())
    }

    /// 幂等创建虚表与级联触发器（`IF NOT EXISTS`）。虚表 DDL 内嵌固定维度/度量。
    /// 同样返回 [`StorageError`]，由 `ensure_ready` 外层映射 Extension 语义。
    fn create_schema(&self, conn: &Connection) -> StorageResult<()> {
        let ddl = format!(
            "CREATE VIRTUAL TABLE IF NOT EXISTS {VECTOR_TABLE} USING vec0(
                chunk_id TEXT,
                embedding FLOAT[{EMBEDDING_DIMENSIONS}] distance_metric=cosine
            );"
        );
        conn.execute_batch(&ddl)?;

        let trigger = format!(
            "CREATE TRIGGER IF NOT EXISTS {CASCADE_TRIGGER}
                AFTER DELETE ON rag_chunks
                BEGIN
                    DELETE FROM {VECTOR_TABLE} WHERE chunk_id = OLD.id;
                END;"
        );
        conn.execute_batch(&trigger)?;
        Ok(())
    }

    /// 写入/替换某分块的向量（重嵌 = 先 DELETE 后 INSERT，规避辅助列无唯一约束的重复行）。
    ///
    /// 维度必须恰为 [`EMBEDDING_DIMENSIONS`]，否则 [`RagError::Invalid`]；
    /// 空/非有限向量同样拒绝。分块 id 走与 `RagStore` 一致的安全字符校验。
    pub fn upsert_chunk_vector(&self, chunk_id: &str, embedding: &[f32]) -> RagResult<()> {
        validate_chunk_id(chunk_id)?;
        validate_embedding(embedding)?;
        self.ensure_ready()?;
        let bytes = encode_f32_le(embedding);
        self.db.with_tx(|tx| {
            tx.execute(
                &format!("DELETE FROM {VECTOR_TABLE} WHERE chunk_id = ?1"),
                rusqlite::params![chunk_id],
            )?;
            tx.execute(
                &format!("INSERT INTO {VECTOR_TABLE}(chunk_id, embedding) VALUES (?1, ?2)"),
                rusqlite::params![chunk_id, bytes],
            )?;
            Ok(())
        })?;
        Ok(())
    }

    /// 删除某分块向量（幂等；通常由级联触发器在删分块时自动调用，这里供显式清理/重嵌前置）。
    /// 返回是否实际删除了一行。
    pub fn delete_chunk_vector(&self, chunk_id: &str) -> RagResult<bool> {
        validate_chunk_id(chunk_id)?;
        self.ensure_ready()?;
        let affected = self.db.with_conn(|conn| {
            let n = conn.execute(
                &format!("DELETE FROM {VECTOR_TABLE} WHERE chunk_id = ?1"),
                rusqlite::params![chunk_id],
            )?;
            Ok(n)
        })?;
        Ok(affected > 0)
    }

    /// 向量表当前行数（健康检查/测试用）。
    pub fn vector_count(&self) -> RagResult<i64> {
        self.ensure_ready()?;
        let count = self.db.with_conn(|conn| {
            Ok(
                conn.query_row(&format!("SELECT count(*) FROM {VECTOR_TABLE}"), [], |r| {
                    r.get(0)
                })?,
            )
        })?;
        Ok(count)
    }

    /// KNN 近邻检索：返回至多 `k` 个最接近 `query` 的分块 id 与 cosine 距离（近→远）。
    ///
    /// `k` 须在 1..=100；query 维度/有限性同写入校验。空表返回空向量（不报错）。
    pub fn search_nearest(&self, query: &[f32], k: usize) -> RagResult<Vec<VectorNeighbor>> {
        validate_embedding(query)?;
        if !(1..=100).contains(&k) {
            return Err(RagError::Invalid(format!("k must be in 1..=100, got {k}")));
        }
        self.ensure_ready()?;
        let bytes = encode_f32_le(query);
        let neighbors = self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(&format!(
                "SELECT chunk_id, distance FROM {VECTOR_TABLE}
                 WHERE embedding MATCH ?1
                 ORDER BY distance
                 LIMIT ?2"
            ))?;
            let rows = stmt.query_map(rusqlite::params![bytes, k as i64], |r| {
                Ok(VectorNeighbor {
                    chunk_id: r.get(0)?,
                    distance: r.get(1)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        Ok(neighbors)
    }
}

/// 校验分块 id 与 `RagStore::validate_id` 同口径（非空安全字符），防注入/路径穿越。
fn validate_chunk_id(id: &str) -> RagResult<()> {
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(RagError::Invalid(format!(
            "chunk id must be non-empty [A-Za-z0-9_-], got: {id}"
        )));
    }
    Ok(())
}

/// 校验向量：维度固定且全部有限（NaN/Inf 会污染 cosine 距离，显式拒绝）。
fn validate_embedding(embedding: &[f32]) -> RagResult<()> {
    if embedding.len() != EMBEDDING_DIMENSIONS {
        return Err(RagError::Invalid(format!(
            "embedding dimension mismatch: expected {EMBEDDING_DIMENSIONS}, got {}",
            embedding.len()
        )));
    }
    if embedding.iter().any(|v| !v.is_finite()) {
        return Err(RagError::Invalid(
            "embedding contains non-finite value (NaN/Inf)".into(),
        ));
    }
    Ok(())
}

/// f32 切片 → 小端字节（sqlite-vec 要求的紧凑 little-endian 向量编码）。
fn encode_f32_le(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|v| v.to_le_bytes().into_iter())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::rag::store::RagStore;

    /// 解析测试用扩展路径：优先环境变量，其次仓库 vendor 资源目录。
    fn test_extension_path() -> Option<PathBuf> {
        let candidates = [
            std::env::var("MERAK_VEC0_DLL").ok().map(PathBuf::from),
            Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/vec0/vec0.dll")),
        ];
        candidates.into_iter().flatten().find(|p| p.is_file())
    }

    /// 构造内存库 + 已发布若干分块的 RagStore，供级联测试。
    fn seeded_db() -> Arc<Db> {
        // 内存库经 migrations 建好 rag_documents/rag_chunks（V11）。
        Arc::new(Db::open_in_memory().expect("in-memory db"))
    }

    fn insert_chunk(db: &Db, doc_id: &str, chunk_id: &str, index: i64) {
        db.with_tx(|tx| {
            // 文档幂等：同一 doc_id 的多个分块共享一行，贴合真实摄取模型。
            tx.execute(
                "INSERT OR IGNORE INTO rag_documents(id,title,content,content_hash,chunk_count,created_at,updated_at)\
                 VALUES (?1,'t','c','h',1,1.0,1.0)",
                rusqlite::params![doc_id],
            )?;
            tx.execute(
                "INSERT INTO rag_chunks(id,document_id,chunk_index,content,source_json,created_at)\
                 VALUES (?1,?2,?3,'body','{}',1.0)",
                rusqlite::params![chunk_id, doc_id, index],
            )?;
            Ok(())
        })
        .expect("seed chunk");
    }

    fn vec384(seed: f32) -> Vec<f32> {
        (0..EMBEDDING_DIMENSIONS)
            .map(|i| if i == 0 { seed } else { 0.0 })
            .collect()
    }

    #[test]
    fn missing_extension_fails_closed_with_stable_code() {
        let db = seeded_db();
        let store = RagVectorStore::new(db, PathBuf::from("/nonexistent/vec0.dll"));
        let err = store.vector_count().expect_err("must fail closed");
        assert!(matches!(err, RagError::Extension(_)));
        assert_eq!(err.code(), "rag.extension_unavailable");
        assert!(!store.is_ready());
    }

    #[test]
    fn corrupt_extension_fails_closed() {
        // 写一个非 PE/SQLite 扩展的假文件，加载应被拒（Windows 下 load_extension 报错）。
        let dir = std::env::temp_dir().join(format!("merak-vec0-corrupt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("vec0.dll");
        std::fs::write(&fake, b"this is definitely not a loadable extension").unwrap();
        let db = seeded_db();
        let store = RagVectorStore::new(db, fake);
        let err = store.ensure_ready().expect_err("corrupt ext must fail");
        assert!(matches!(err, RagError::Extension(_)));
        assert_eq!(err.code(), "rag.extension_unavailable");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 以下 happy-path 需要真实 vec0 扩展；仅在 Windows + 扩展可达时运行，
    // 其他平台/无扩展环境（离线 CI）自动 skip，不把平台能力当成编译期前提。
    macro_rules! require_extension {
        () => {
            match test_extension_path() {
                Some(path) if cfg!(windows) => path,
                _ => {
                    eprintln!("skip: vec0.dll unavailable or non-windows host");
                    return;
                }
            }
        };
    }

    #[test]
    fn ensure_ready_is_idempotent_and_persists_schema() {
        let path = require_extension!();
        let db = seeded_db();
        let store = RagVectorStore::new(Arc::clone(&db), path);
        store.ensure_ready().expect("first ensure_ready");
        assert!(store.is_ready());
        store
            .ensure_ready()
            .expect("second ensure_ready idempotent");

        // 虚表与触发器确实落在库中。
        db.with_conn(|c| {
            let vt: i64 = c.query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
                rusqlite::params![VECTOR_TABLE],
                |r| r.get(0),
            )?;
            assert_eq!(vt, 1);
            let tg: i64 = c.query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='trigger' AND name=?1",
                rusqlite::params![CASCADE_TRIGGER],
                |r| r.get(0),
            )?;
            assert_eq!(tg, 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn crud_and_knn_roundtrip() {
        let path = require_extension!();
        let db = seeded_db();
        insert_chunk(&db, "rdoc-1", "rchk-1", 0);
        insert_chunk(&db, "rdoc-1", "rchk-2", 1);
        let store = RagVectorStore::new(Arc::clone(&db), path);

        store.upsert_chunk_vector("rchk-1", &vec384(1.0)).unwrap();
        store.upsert_chunk_vector("rchk-2", &vec384(0.2)).unwrap();
        assert_eq!(store.vector_count().unwrap(), 2);

        // 重嵌：DELETE+INSERT 后仍只有一行，不会出现重复 chunk_id。
        store.upsert_chunk_vector("rchk-1", &vec384(0.9)).unwrap();
        assert_eq!(store.vector_count().unwrap(), 2);

        // KNN：查询贴近 rchk-1（首维 0.9），最近邻应为 rchk-1 且距离≈0。
        let hits = store.search_nearest(&vec384(0.9), 2).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].chunk_id, "rchk-1");
        assert!(
            hits[0].distance < 1e-6,
            "self distance ~0, got {}",
            hits[0].distance
        );
        assert_eq!(hits[1].chunk_id, "rchk-2");

        // 显式删除幂等。
        assert!(store.delete_chunk_vector("rchk-2").unwrap());
        assert!(!store.delete_chunk_vector("rchk-2").unwrap());
        assert_eq!(store.vector_count().unwrap(), 1);
    }

    #[test]
    fn chunk_delete_cascades_to_vector_via_trigger() {
        let path = require_extension!();
        let db = seeded_db();
        insert_chunk(&db, "rdoc-1", "rchk-c", 0);
        let store = RagVectorStore::new(Arc::clone(&db), path);
        store.upsert_chunk_vector("rchk-c", &vec384(1.0)).unwrap();
        assert_eq!(store.vector_count().unwrap(), 1);

        // 经 RagStore 删文档 → 外键级联删 rag_chunks → 触发器删向量。
        let rag = RagStore::new(Arc::clone(&db));
        assert!(rag.delete_document("rdoc-1").unwrap());
        assert_eq!(
            store.vector_count().unwrap(),
            0,
            "trigger must remove vector"
        );
    }

    #[test]
    fn invalid_dimension_and_nonfinite_rejected_before_sql() {
        let path = require_extension!();
        let db = seeded_db();
        let store = RagVectorStore::new(db, path);

        let wrong = vec![0.1_f32; EMBEDDING_DIMENSIONS - 1];
        let err = store.upsert_chunk_vector("rchk-x", &wrong).unwrap_err();
        assert!(matches!(err, RagError::Invalid(_)));
        assert_eq!(err.code(), "rag.invalid_request");

        let mut nan_vec = vec384(1.0);
        nan_vec[10] = f32::NAN;
        let err2 = store.upsert_chunk_vector("rchk-x", &nan_vec).unwrap_err();
        assert!(matches!(err2, RagError::Invalid(_)));

        // k 越界。
        let err3 = store.search_nearest(&vec384(1.0), 0).unwrap_err();
        assert!(matches!(err3, RagError::Invalid(_)));
        let err4 = store.search_nearest(&vec384(1.0), 101).unwrap_err();
        assert!(matches!(err4, RagError::Invalid(_)));
    }

    #[test]
    fn search_on_empty_table_returns_empty() {
        let path = require_extension!();
        let db = seeded_db();
        let store = RagVectorStore::new(db, path);
        let hits = store.search_nearest(&vec384(1.0), 5).unwrap();
        assert!(hits.is_empty());
    }
}
