# ADR-0078：本地向量存储落地——受管 sqlite-vec 虚表、RAII Guard 窗口加载、固定 384 维与运行时幂等初始化

- 状态：Accepted
- 日期：2026-12-13
- 关联：M2S20（本地向量存储，卡 947ec104，E4 本地 RAG 第二张实现卡）、ADR-0066（M2S18 RAG spike GO：sqlite-vec 离线加载可行、嵌入双轨、≤30MB 预算，本卡落地其存储侧）、ADR-0077（M2S19 摄取/分块/原子发布，本卡向量表复用其 `rag_chunks` 级联与单事务范式）、拆解 §M2S20（验收：向量 CRUD/KNN 单测、扩展缺失失败关闭、零新 Rust crate 依赖）、踩坑 38/41/48（embed-resource rc.exe 与 360 父链拦截的构建对策）

## 背景

M2S18 spike（ADR-0066）已实证 sqlite-vec 能在离线环境作为 SQLite 可加载扩展工作，并定下三条边界：①扩展走受管 vendor 文件、运行期 `load_extension`，不引入会拖入新原生工具链的 Rust crate；②嵌入双轨（本地量化地板模型 / BYOK OpenAI 兼容 API），路线由 OQ-M2-2 在 S21 拍板；③随包二进制预算 ≤30MB。M2S19（ADR-0077）交付了与模型无关的摄取/分块库 `core/rag/`（普通表 `rag_documents`/`rag_chunks`，schema v11），并刻意不建向量列。M2S20 的职责是补上「向量怎么存、怎么就近检索」这一层，硬约束：不提前绑定 embedding 提供方（S21 才定）、不做 IPC/UI、扩展缺失时失败关闭而不是静默降级、不新增 Cargo 依赖图中的 crate。

一个结构性约束决定了初始化方式：`rusqlite_migration` 的每一步只能执行静态 SQL 字符串，无法在建 `vec0` 虚表前先 `load_extension`，而 vec0 的 DDL 又要求扩展已在当前连接加载。因此向量 schema 不能进 V11 迁移，必须做成运行时初始化。

## 决策

1. **零新 Rust crate：只开启既有 rusqlite 的 `load_extension` feature，sqlite-vec 以预编译 DLL 手工 vendor。** `Cargo.toml` 把 `rusqlite = { version = "0.41.1", features = ["bundled", "load_extension"] }` 加一个 feature，`Cargo.lock` 依赖图不变（无新条目）。sqlite-vec v0.1.9 的 Windows x86_64 `vec0.dll`（289,280 字节，SHA-256 `fcf98662a7ad9dce394b96a88f91032047823831b951c76636787c312a6476e6`，Apache-2.0）放入 `src-tauri/resources/vec0/` 并由 `tauri.conf.json` 的 `bundle.resources`（`resources/vec0/*` → `resources/vec0/`）随包分发；来源/版本/哈希登记于 `resources/vec0/README.md` 与 `docs/third-party-licenses.md`「手工 vendor 的第三方二进制」。mac `.dylib`/linux `.so` 在三平台 CI 冒烟补齐前不放入。这同时满足 ADR-0066 的零新原生工具链与 ≤30MB 预算（单 DLL ≈0.28MB）。

2. **扩展加载固定走 RAII `LoadExtensionGuard` 最小窗口，窗口内只加载一次受管文件、不执行任何其他 SQL。** `load_extension()` 在 `unsafe { let _guard = LoadExtensionGuard::new(conn)?; conn.load_extension(path, DEFAULT_NAME) }` 内完成，Guard 离开作用域即自动关闭连接的扩展加载能力——杜绝 `SELECT load_extension(...)` 这类注入把 SQL 能力升级为任意代码执行（ADR-0066 决策 2）。扩展路径来自装配层解析的受管资源目录、不接受外部输入；workspace 默认 `deny(unsafe_code)`，本模块是 RAG 唯一需要 unsafe 的生产代码，故文件顶部模块级 `#![allow(unsafe_code)]` 最小开口，唯一 unsafe 块就近写 SAFETY 论证。加载后立即 `SELECT vec_version()` 自检，损坏/非 vec0 文件在此或建表期暴露。

3. **向量 schema 做运行时幂等初始化，不提升 `user_version`、不进迁移。** 新建 `core/rag/vector.rs` 的 `RagVectorStore` 持共享 `Arc<Db>`、扩展路径与 `Arc<AtomicBool> ready`；`ensure_ready()` 用 ready 标志短路，首次调用在一个 `with_conn` 闭包内顺序执行 `load_extension` → `create_schema`（均 `IF NOT EXISTS`），成功后置 ready。普通表仍由 storage 迁移 V11 管理，虚表与向量随同一 SQLite 文件落盘，进程重开后重新加载扩展即可继续用（ADR-0066 实证）。构造不立即加载，使扩展缺失不阻断应用启动，只在真正用到向量能力时失败关闭。

4. **虚表形状按 spike 实证约束固化：固定 384 维、cosine 每列度量、TEXT 辅助列无唯一约束。** `CREATE VIRTUAL TABLE rag_chunk_vectors USING vec0(chunk_id TEXT, embedding FLOAT[384] distance_metric=cosine)`：①维度用常量 `EMBEDDING_DIMENSIONS=384`（all-MiniLM-L6-v2 输出维度，ADR-0066 本地量化地板模型），一张 vec0 虚表只能有一个向量列形状，故 BYOK 适配（S21）必须把任意提供方输出标准化到 384 维，超出的在嵌入层拒绝而不是污染本表；②`distance_metric=cosine` 是**每列选项**，表级写法会在建表期被拒（spike 实证）；③vec0 只接受 INTEGER rowid 主键，业务分块 id（`rchk-...`，TEXT）只能作辅助列且**无唯一约束**，盲 INSERT 会产生同一 chunk_id 的重复行、KNN 同时命中。

5. **重嵌固定「先 DELETE 后 INSERT」，并用 `AFTER DELETE ON rag_chunks` 触发器补 vec0 缺失的外键级联。** `upsert_chunk_vector()` 在一个 `Db::with_tx` 内先 `DELETE ... WHERE chunk_id=?` 再 `INSERT`，复用 ADR-0077 的单事务原子发布（虚表写与普通表写同事务，回滚对两侧都生效）。vec0 虚表无真实外键，删 `rag_chunks` 不会自动清向量，故建 `trg_rag_chunks_vector_ad` 触发器在分块删除时同步删向量（实证可对虚表生效）；删文档经 `rag_chunks` 外键 `ON DELETE CASCADE` → 触发器 → 向量，整条级联链闭合。

6. **KNN 用参数化 MATCH 语句，近→远返回 id+cosine 距离，空表不报错。** `search_nearest(query,k)` 走 `WHERE embedding MATCH ?1 ORDER BY distance LIMIT ?2`，向量以 `encode_f32_le()` 编成 sqlite-vec 要求的紧凑小端字节、经绑定参数传入（永不字符串拼接，杜绝注入）；`k` 夹在 1..=100，越界返回 `RagError::Invalid`。返回 `VectorNeighbor{chunk_id,distance:f64}`，自身距离≈0。

7. **新增 `RagError::Extension` 稳定码 `rag.extension_unavailable`，入口全部 fail-closed、不静默降级。** 错误枚举加 `Extension(String)` 变体并在 `code()` 映射稳定码供 IPC/前端分支；扩展文件缺失、加载失败、`vec_version` 自检失败、建表失败统一归此码。`with_conn`/`with_tx` 闭包只能返回 `StorageResult`，故两个初始化 helper 内部把 rusqlite 错误归一为 `StorageError`，`ensure_ready` 在闭包外再 `.map_err(|e| RagError::Extension(e.to_string()))` 保住稳定码语义。所有写/读入口先 `ensure_ready()?`；分块 id 走与 `RagStore` 同口径的 `[A-Za-z0-9_-]` 白名单校验，向量在触库前校验维度恰为 384 且全部有限（NaN/Inf 会污染 cosine，显式 `Invalid` 拒绝）。语义上向量能力不可用时文本/FTS5 等不依赖扩展的检索仍独立可用。

## 后果

- E4 RAG 的向量存储地基就绪：S21 接 embedding 提供方时只需产出 384 维有限向量并调 `upsert_chunk_vector`，S22 做检索增强时用 `search_nearest` 取近邻再回连 `rag_chunks`/`rag_documents`，两者都不用改本卡的虚表 schema 与级联语义；OQ-M2-2 的本地 vs BYOK 取舍仍不阻塞当前进度。
- 测试与门禁：Rust lib **479 passed**（基线 472 + 本卡 7，零回归），全离线。7 个 vector 测分两类——无 DLL 也跑的失败关闭 2 个（`missing_extension_fails_closed_with_stable_code` 断言稳定码、`corrupt_extension_fails_closed`），需真实 `vec0.dll` 的 5 个（`ensure_ready_is_idempotent_and_persists_schema` 幂等、`crud_and_knn_roundtrip` 重嵌不产生重复行+KNN 自身距离≈0+删除幂等、`chunk_delete_cascades_to_vector_via_trigger` 经 RagStore 删文档触发级联、`invalid_dimension_and_nonfinite_rejected_before_sql` 维度/NaN/k 越界触库前拒绝、`search_on_empty_table_returns_empty`）。扩展路径经 `MERAK_VEC0_DLL` 环境变量或 `CARGO_MANIFEST_DIR/resources/vec0/vec0.dll` 解析，缺失时 `require_extension!` 宏优雅 skip 而非失败，保证无 DLL 的 CI 环境不红。`clippy --all-targets --offline -D warnings` 净、`cargo fmt --check` 净（rustfmt 规整导入序与单行函数签名）、license **252 文件**过（新 `vector.rs` 带 MIT SPDX 头）。
- 编译期教训（须留存）：①`with_conn`/`with_tx` 闭包签名锁定 `StorageResult<R>`，helper 若返回域错误 `RagResult` 会类型不符——正解是 helper 内部只冒泡 rusqlite 错误（经 `From` 入 `StorageError`），域语义在闭包外统一 `map_err` 映射，不要试图让 `StorageError` 实现它没有的 `From<RagError>`；②闭包末尾若是裸 rusqlite 表达式（如 `query_row(...)` 或 `rows.collect()`），其错误类型是 `rusqlite::Error` 而非 `StorageError`，必须包成 `Ok(expr?)` 才能匹配闭包返回类型；③引入 `StorageResult` 时若用到 `StorageError::Connection` 构造器，要同时 `use` `StorageError` 本身，只引别名会 E0433。
- 测试夹具教训：`insert_chunk` 辅助函数向 `rag_documents` 插同一 `doc_id` 的多个分块时，普通 `INSERT` 第二次撞 `UNIQUE constraint failed: rag_documents.id (extended_code 1555)`；正解是文档行用 `INSERT OR IGNORE` 幂等、分块行正常 `INSERT`，贴合「多分块共享一文档」的真实摄取模型（这是夹具 bug，非产品代码问题）。
- 构建环境实战（详见 setup §87，复用踩坑 38/41/48）：tauri-winres 0.3.7 的 `compile()` 直接委托 `embed_resource::compile`，后者在 `windows_msvc.rs` 把 `Command::status()` 的任何 spawn 错误都 `.map_err(|_| ...)` 吞成同一句 "Are you sure you have RC.EXE..."，该报错不证明找不到 rc.exe；`env_target_and_rc` 解析序为连字符 `RC_<target>` → 下划线 `RC_<target>` → `RC`。即便用户在 360 GUI 关闭主动防御（`ZhuDongFangYu` STOPPED），clippy 因独立 profile 指纹生成**新哈希 build script exe**（本卡 `befe1300…`，与 test 的 `49dfe653…` 不同）仍会撞残余实时扫描锁；对策不变——可信 shell 直跑老化该 exe（build script 直跑预期在 tauri-build lib.rs:670 因缺 cargo env panic，老化才是目的）+ `cargo clippy -j1` 退避重试。
- 留存风险：①本卡仍无 IPC/UI，向量库只能经 Rust API 触达，知识管理界面与 embedding 接线留 S21/S22 及后续 Story；②固定 384 维是当前地板模型的形状，若未来换用非 384 维模型需在嵌入层做投影或在专门的迁移 Story 重建虚表（vec0 不支持改向量列形状）；③仅 vendor 了 Windows DLL，macOS/Linux 构建在对应产物补齐并经三平台 CI 冒烟前，向量能力在那些平台会按设计失败关闭；④`vec0.dll` 是手工 pin 的第三方二进制，升级须替换文件、更新 README/许可表的版本/大小/SHA-256 并复核许可，无包管理器自动告警。
