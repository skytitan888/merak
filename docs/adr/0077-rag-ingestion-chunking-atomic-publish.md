# ADR-0077：本地知识库文档摄取与纯函数分块——滑窗+重叠、来源 span 回溯、单事务原子发布与内容指纹增量

- 状态：Accepted
- 日期：2026-12-12
- 关联：M2S19（文档摄取与分块，卡 52e21a3c，E4 本地 RAG 第一张实现卡）、ADR-0066（M2S18 RAG spike GO：sqlite-vec 离线加载可行、嵌入双轨、≤30MB 预算，本卡只做与嵌入无关的摄取/分块/持久化）、拆解 §M2S19（验收：分块/增量单测覆盖、重复导入不产生脏数据）、ADR-0037/0073（git/run 检查点的单事务与失败安全纪律，本卡原子发布沿用同一范式）、M1S18（目录快照 staging→原子发布、失败不留半写）、M1S22（FTS5 trigram 纯离线检索，本卡同样零新原生依赖）

## 背景

RAG epic（F14）要把本地文件与会话内容变成可检索的知识。M2S18 spike 已确认存储底座（sqlite-vec 可离线加载）与 embedding 双轨方向，但 OQ-M2-2（本地模型 vs BYOK API 的嵌入路线）要到 S21 才拍板。M2S19 的职责因此被刻意切在「与模型无关」的一层：把文档读入、切成带定位的块、可增量更新且删除能干净级联，验收硬约束（拆解 §M2S19）：①分块边界/重叠策略有离线单测；②来源可回溯到文件行/会话消息；③摄取失败不留半写；④内容未变不重建、重复导入无脏数据。本卡仍是 core 领域层，**零 IPC/前端/specta/bindings、零新原生依赖、不 `load_extension`、不建向量列**——向量存储是 S20、embedding 是 S21、检索增强是 S22，提前绑定任何一条都会让本卡被 OQ-M2-2 或 sqlite-vec 加载细节阻塞。

## 决策

1. **新建独立 `core/rag/` 模块四文件，全部 tauri-free，与嵌入路线解耦。** `chunk.rs`（纯函数分块器 + 内容指纹）、`source.rs`（来源定位枚举 + JSON 标签序列化）、`store.rs`（文档/分块仓储）、`error.rs`（域错误 + 稳定码）；`mod.rs` 只 re-export 公开符号并在头注释划清 S19/S20/S21/S22 的边界。`core/mod.rs` 按字母序在 `provider` 与 `session` 之间挂 `pub mod rag;`。零新 Cargo 依赖：分块只用标准库（`char`/`DefaultHasher`），持久化只复用既有 rusqlite/rusqlite_migration/serde。

2. **分块用字符级滑动窗口 + 重叠，按 Unicode 标量值切（中文安全），行 span 在裁剪前的原始窗口上计算。** `ChunkConfig{ max_chars, overlap_chars }`，`validated()` 强制 `max_chars>=1` 且 `overlap_chars < max_chars`（步进 `step=max-overlap >=1`，杜绝零进展死循环）；默认 800 字/80 重叠（约 10%）。`chunk_document()` 先把全文 `collect::<Vec<char>>()`，在字符序列上以 `step` 滑动、每窗取至多 `max_chars`，对窗口 `trim()` 后作为块内容；**行号表 `build_line_table()` 按字符序号映射 1-based 行号（遇 `\n` 递增），行 span 取未 trim 窗口的 `[line_of[start], line_of[end-1]]`**——这保证 trim 掉首尾空白后行归属仍指向真实原文行，不会出现「裁剪后找不到行」的错配。全空白/空文档返回空向量（仓储入口另拒空摄取）。按 `char` 而非 UTF-8 字节切，单测用 10 个汉字验证永不拆坏字符、所有原字都被某块覆盖。

3. **来源定位用带 tag 的枚举随分块落 JSON，来源真实由上层注入、仓储不臆造。** `SourceLocator::{ File{path,line_span}, SessionMessage{session_id,message_id:Option,line_span} }`，`#[serde(tag="kind", rename_all="snake_case")]` 序列化成 `source_json` 存 `rag_chunks`；未知 kind 反序列化失败关闭（`row_to_chunk` 转 `FromSqlConversionFailure`），不静默丢来源。仓储定义 `SourceResolver` trait（`resolve(&DraftChunk)->SourceLocator`），并对 `Fn(&DraftChunk)->SourceLocator + Send+Sync` 做空白实现，让文件摄取传闭包生成 `File`、会话摄取生成 `SessionMessage`；路径/会话归属来自调用方，分块器只提供行 span，保证每条来源可回溯且不伪造。

4. **两表分治 + schema v11，向量列刻意缺席，级联路径预先留好。** `rag_documents(id,title,content,content_hash,chunk_count,created_at,updated_at)` 与 `rag_chunks(id,document_id,chunk_index,content,source_json,created_at)`，后者 `document_id TEXT NOT NULL REFERENCES rag_documents(id) ON DELETE CASCADE`，连接层既有 `PRAGMA foreign_keys=ON` 使删文档自动清块；两索引分别支撑「按更新时间列文档」与「按文档+序号取块」。迁移只在 `migrations()` 末尾追加 `SCHEMA_V11`（不改既有 V1–V10），时间列沿用全仓 REAL epoch-ms、计数 INTEGER（过 IPC 收窄 u32）、id TEXT 应用层生成。S20 的 sqlite-vec 虚表将复用同一 `document_id`/`id` 外键，继承这条级联清理，故本卡不预留空向量列（避免对未定型的扩展 schema 做猜测）。

5. **摄取走 staging→publish 单事务原子发布，失败整体回滚、库内永不出现半写。** 一次 `ingest_document()` 在一个 `Db::with_tx` 闭包内完成「upsert 文档 → 删该文档旧块 → 插全部新块」，闭包返回 Err 自动回滚（复用 M1S18/检查点同一 `with_tx` 范式）。分块、来源解析、`source_json` 序列化全部在事务**外**先算好（纯计算失败不触库，serde 错误归 `RagError::Serde` 而非混进 `StorageError` 通道——这是初版把 `serde_json::to_string()?` 放在事务闭包里导致 `From<serde_json::Error> for StorageError` 编译错后修正的边界）。块/文档 id 用无 uuid 的 `rchk-/rdoc-{epoch_ms}-{seq}`（与 `cp-/rcp-` 同策略），调用方也可传稳定文档键（文件路径/会话 id），传则过 `[A-Za-z0-9_-]` 白名单校验防路径穿越。

6. **内容指纹做增量去重，重复导入零写入、不产生重复块。** `content_hash()` 用标准库 `DefaultHasher` 产 16 位 hex，明确只承担**同进程内增量判定**、不承诺跨语言/跨版本一致性（重新摄取即重建的幂等语义兜住 hasher 版本漂移），故不引 sha2 新依赖。摄取前若用调用方给定 id 命中现存文档且 `content_hash` 相同，直接返回 `IngestOutcome::Unchanged`，不碰 `updated_at`、不重建块（单测断言块 id 与时间戳均不变）；指纹不同则在同一事务内重建，旧块 id 全部清除无残留（单测逐个断言旧 id 不在新结果里）。

7. **域错误稳定码 + 入口 fail-closed，与既有域错误同构。** `RagError::{Invalid,NotFound,Storage,Serde}`，`code()` 产出 `rag.invalid_request/rag.not_found/rag.storage_error/rag.serde_error` 供 IPC 层映射、前端按码分支；`From<StorageError>`/`From<rusqlite::Error>`/`From<serde_json::Error>` 归一。空 title、空 content、非法 id、分块器产出零块、块数超 u32 都在触库/事务前拒；`list_chunks` 先确认文档存在，未知 id 返回 `NotFound` 而非静默空列表（避免掩盖调用方笔误）；`delete_document` 幂等，重复删返回 `false` 不报错。

## 后果

- E4 RAG 的「摄取与分块」地基就绪：上层（后续 Story/IPC）只需读好文件或会话内容、提供 `SourceResolver`，即可获得可增量、可级联、来源可回溯的分块库；S20 挂向量虚表、S21 接 embedding、S22 做检索增强时都不用改分块与摄取语义，OQ-M2-2 的取舍不再阻塞当前进度。
- 测试与门禁：Rust lib **472 passed**（基线 452 + 本卡 20：chunk 9 + source 2 + store 9，零回归），全离线毫秒级、不触网络不加载扩展。chunk 覆盖配置校验、空/空白文档、单块 trim 与行 span、滑窗位置与重叠（逐窗口按字符偏移对拍）、多行 span、中文按字符切、行号表、指纹稳定/区分、确定性；store 覆盖首摄发布与有序块+来源、未变跳过（时间戳与块 id 不变）、变更原子重建（旧块零残留）、删除级联（直接查 `rag_chunks` 计数为 0）、非法请求触库前拒绝且库内零行、文档/块计数自洽、文档按更新时间倒序与跨文档隔离、缺省 id 生成、稳定错误码。`clippy --all-targets --offline -D warnings` 净（移除一个仅测试用的 dead-code helper trait，改为内联模式匹配）、`fmt --check` 净、license **251 文件**过（246 + 5 个带 SPDX 头的新 .rs：mod/chunk/source/store/error）。
- 编译期教训（须留存）：①含 `f64` 时间戳的领域记录**不能 derive `Eq`**（`f64: !Eq`），只 derive `PartialEq`——全仓既有时间戳记录同此约定；②`map_err(RagError::Invalid)` 在错误构造器收 `String` 而被映射错误是 `&'static str` 时类型不符，须 `map_err(|m| RagError::Invalid(m.to_string()))`；③`#[cfg(test)] with_clock` 这类链式配置方法必须尾表达式返回 `self`，否则隐式返回 `()`；④事务闭包的 `?` 只能回闭包错误类型，serde 等异源错误要在事务外预处理或显式映射，不能指望 `StorageError` 实现它没有的 `From`。
- 测试设计教训：滑窗末块行为以**真实循环语义**为准而非手算想当然——30 字符/块长10/重叠4（步进6）的窗口是起点 0,6,12,18,24 共 **5** 块（起点 24 仍 < total 30，循环照常发尾部窗口 [24,30)，仅在 `end==total` 后收口），尾部窗口保证末尾字符不被步进跳过；初版误判为 4 块，改为逐窗口 `skip(start).take(len)` 对拍 + 断言末块直达最后字符后才稳定。
- 留存风险：①本卡无 IPC/UI，分块库当前只能经 Rust API 触达，文件遍历导入与会话摄取的上层接线、前端知识管理界面留后续 Story；②`content_hash` 用 `DefaultHasher` 不保证跨 Rust 版本一致，仅靠「重摄即重建」幂等兜住，若未来需要跨进程/跨语言内容寻址（如去重同步），应换显式 sha2 并在该 Story 记录迁移；③默认块长 800/重叠 80 是经验值，真实召回质量要等 S22 检索评测后按数据回调，本卡不假装已最优；④`SourceLocator` 当前两变体，未来若加网页/截图等来源需扩枚举并补反序列化失败关闭的测试。
