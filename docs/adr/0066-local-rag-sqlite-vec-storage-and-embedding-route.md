# ADR-0066：本地知识库 RAG 可行性 spike（sqlite-vec 存储 GO、嵌入双轨与 ≤30MB 预算边界）

- 状态：Accepted
- 日期：2026-12-10
- 关联：M2S18（RAG spike 前置门）、research/merak-m2-breakdown.md（M2 Epic E4，功能 F14）、ADR-0043（FTS5 trigram 同属本地检索，本卡为向量检索的并列能力）、ADR-0047（隐私开关 dataEgressEnabled 默认 false，决定嵌入路线默认态）、ADR-0062/0065（M2 spike「先受控实证再选型、试验依赖回滚」范式）、ADR-0002（双许可与第三方组件治理）

## 背景

M2 Epic E4 要落地本地知识库 RAG（F14）。本 spike 不写产品代码，只回答验收问题：①向量存储扩展 sqlite-vec 能否在本机/CI **离线**加载，加载方式与安全边界；②扩展许可与体积；③embedding 路线取舍——本地模型（全离线但占安装体积）vs BYOK embedding API（省体积但受出境开关约束）；④在 **≤30MB 安装预算增量**下的可行组合与降级路径。全部结论以本机受控实证（非文档推测）为准，外部资料仅作机制旁证；不臆造扩展 API，所有 SQL/FFI 用法均经真实运行验证。

现状基线（src-tauri/Cargo.toml:52）：`rusqlite = { version = "0.41.1", features = ["bundled"] }`，即 SQLite 从源码编译进二进制（非系统 DLL），当前**未开** `load_extension` feature；锁内已有 libsqlite3-sys 0.39 / rusqlite 0.41.1，Cargo.lock 567 包，MSRV 1.88。

## 决策

1. **向量存储判定 GO：用 sqlite-vec 的预编译 loadable 扩展（Windows 为 vec0.dll），运行期经 rusqlite `load_extension` 加载，不采用其 alpha 状态的 Rust 绑定 crate。** 选型证据：
   - 上游 `asg017/sqlite-vec`（Apache-2.0，8294 star，活跃）稳定 release **v0.1.9**；crates.io 上的 `sqlite-vec` Rust 绑定仍是 `0.1.10-alpha.4`（alpha），只作 FFI 绑定、不随产品使用。Merak 走「预编译扩展 + rusqlite 原生 load_extension」路线，不引入 alpha crate。
   - 体积实测（GitHub release v0.1.9）：Windows x64 loadable tar.gz 压缩 139.8KB，解压 `vec0.dll` = **289,280 字节（282.5KB）**；其他平台 loadable 包 44–60KB。相对 ≤30MB 预算可忽略。
   - **离线加载实证（决定性）**：隔离探针 crate（gitignored `.toolchain/rag-probe`，独立 `[workspace]` 表不污染主仓 manifest/lock），rusqlite 开 `features=["bundled","load_extension"]`，对本地 vec0.dll 全离线跑通：`LoadExtensionGuard` 启用 → `load_extension(dll, DEFAULT_NAME)` → `vec_version()` 返回 `v0.1.9` → `CREATE VIRTUAL TABLE docs USING vec0(doc_id INTEGER PRIMARY KEY, embedding FLOAT[4])` → 参数化插入两条 f32 向量（小端字节）→ `WHERE embedding MATCH ? ORDER BY distance LIMIT k` KNN 返回 `[(1, 0.0), (2, 1.0954)]`，最近邻 doc_id=1 distance=0 正确。证明 **bundled SQLite 本身支持扩展加载，只差 feature 开关，无系统 SQLite DLL 依赖**，本机/CI 离线可用。
2. **扩展加载的安全范式固定为 RAII `LoadExtensionGuard`，启用窗口内不执行任何其他 SQL，加载后立即 Drop 关闭。** 读 rusqlite 0.41.1 源码（lib.rs:881/894/936）确认：`load_extension_enable` 与 `load_extension` 都是 `unsafe fn`，仅 `load_extension_disable` 安全。官方文档明示关键风险——扩展加载启用期间，精心构造的 SQL 可经 `SELECT load_extension(...)` 把 SQL 注入升级为代码执行（等价 `LoadLibrary`）。因此生产代码不用裸 enable/disable，而用 `LoadExtensionGuard::new`（Drop 自动关闭）把启用窗口压到最小，作用域内只做一次可信扩展加载；扩展路径固定为 Merak 受管数据区/资源目录内的 vendor 钉版文件，不接受外部输入路径。entry point 用 `rusqlite::DEFAULT_NAME` 让 SQLite 自解析入口符号。
3. **持久化判定 GO：vec0 虚表元数据与向量随文件库落盘，重开进程重新加载扩展即可用，无需重建表。** 两阶段实证：进程一写文件库（落盘 57,344 字节/56KB）后关闭；独立进程二重新 `open` 同一文件、重新经 Guard 加载 vec0.dll、**不建表**直接 KNN，针对 β 向量查询返回 `[(2, 0.0), (1, 1.0954)]`，最近邻 doc_id=2 distance=0。向量索引与普通表同在 SQLite 文件内，复用既有备份/检查点（ADR-0037/0038）机制，无独立向量数据库进程或第二存储系统。
4. **嵌入层不进安装包，定义 `EmbeddingProvider` 抽象接缝，双轨运行期可选；默认走 BYOK API，本地模型为显式 opt-in 的运行时下载能力。** 这是 ≤30MB 预算的硬约束推导，实测模型体积（Hugging Face，2026-12）：
   - 全精度模型远超预算：all-MiniLM-L6-v2 ONNX 86.2MB、BAAI/bge-small-en-v1.5 ONNX 126.9MB/safetensors 127.3MB，加 tokenizer.json ~0.68MB。
   - 量化地板仍逼近预算顶：all-MiniLM-L6-v2 的 int8/uint8 量化 ONNX **21.8–21.9MB**（q4f16 28.6MB、fp16 43.2MB、bnb4 51.4MB），bge-small int8 32.2MB。单一个最小量化模型 + tokenizer 即约 22.5MB，已吃掉 30MB 增量的大头，且推理运行时（ort 原生 DLL 或 candle 编译产物）另计——**任何本地模型都不能打进安装包，只能运行期按需下载到受管数据区**（同 M2S3 goose 运行时下载思路），下载后纳入校验与可清理项。
   - 双轨语义：①**BYOK embedding API**（默认可发布、零模型体积）——用户自带兼容 OpenAI 的 embedding endpoint/key，调用受 ADR-0047 `dataEgressEnabled`（默认 false）硬门约束，关闭时不发起任何出境请求；②**本地嵌入**（离线 RAG 的 opt-in 路径）——用户显式下载量化模型后全离线，下载/启用是独立动作。存储（vec0，282KB 随包）与嵌入解耦：即便不配置任何嵌入提供方，向量存储、表结构、KNN 机制仍成立，只是暂无向量可写入。
5. **本地推理后端选型推迟到实现 Story，本 spike 只钉死约束与逃生门，不为之跑重型原生编译。** 三条候选与实测约束：①`fastembed 7.8.2`（Apache-2.0，MSRV 1.88 匹配）默认 onnx feature **精确钉死 `ort =2.0.0-rc.15`，而该版 MSRV 1.92 > 本仓 1.88，当前工具链硬阻塞**；②ort 历史版本 rc.13/rc.12 MSRV 1.88（rc.10 起降到 1.81），是等工具链升级或钉旧 fastembed 的逃生门；③纯 Rust **candle 后端**（fastembed `bert-text`/`qwen3-text` feature，candle-core/nn 0.11，MIT OR Apache-2.0，无 ONNX 原生二进制）但 candle-core 0.11.1 manifest **无 rust-version 字段**（未声明 ≠ 已在 1.88 验证），且 candle-kernels 带原生 C 编译、safetensors 全精度模型体积更大。无论哪条后端，决策 4 的「模型运行时下载、不进包」都不变，故后端 MSRV 解的是「本地轨何时能发布」而非「架构是否成立」，无需在本卡定论。

## 后果

- 前置门通过，E4 后续 Story 解锁：M2S19（rusqlite 开 load_extension + vec0.dll 随包资源/受管目录布局 + LoadExtensionGuard 封装与迁移）、M2S20（EmbeddingProvider 接缝 + BYOK API 适配，接隐私开关与 vault key）、M2S21（本地量化模型运行时下载/校验/清理 + 推理后端落地，含 MSRV 决策）、M2S22（文档摄取分块、入库与 KNN 检索流水线）、M2S23（端到端门 M2-C）。
- 许可治理：sqlite-vec 为 **Apache-2.0**（与 MIT 核心双许可兼容），但它是**手工 vendor 的预编译二进制，不在 Cargo.lock/npm 依赖图内，gen-license-report.mjs 扫不到**；已在 `docs/third-party-licenses.md` 增「手工 vendor 的第三方二进制」小节登记组件/版本/来源/SPDX，发布前随版本复核。模型权重（下载态）的许可需在下载流程内逐模型展示（MiniLM=Apache-2.0、bge=MIT，具体以 HF 卡片为准），不随安装包分发故不进静态许可报告。
- 明确不做（留后续 Story）：任何产品代码（本卡零产品代码，试验探针与下载的 vec0.dll 均在 gitignored `.toolchain`，主仓 Cargo.toml/Cargo.lock 未改、仍 567 包）；rusqlite feature 开启与 Tauri 资源打包（M2S19）；EmbeddingProvider trait 与 API 适配（M2S20）；candle/ort 的 1.88 编译实证（M2S21，升级 MSRV 或钉 rc.13 时定）；分块策略、混合检索（FTS5 关键词 + 向量 KNN 融合，对接 ADR-0043）与重排（M2S22）。
- 降级路径（预算超限或嵌入不可用）：①出境开关关闭且未下载本地模型 → RAG 嵌入功能显式提示「需开启出境配置 BYOK，或下载本地模型」，不静默降级、不产生出境流量；②本地模型下载失败/校验不符 → 保留 BYOK 轨与纯 FTS5 关键词检索（ADR-0043 已交付），向量能力禁用但知识库文本搜索可用；③30MB 安装包硬线不因任何模型突破——模型一律运行时态、可整体清理，安装包只含 282KB vec0 扩展。
- 风险留存：①仅 Windows x64 实测 vec0.dll，macOS/Linux 的 loadable（.dylib/.so，44–60KB）加载与 Tauri 资源路径需 M2S19 在 CI 三平台补冒烟；②rusqlite 开 load_extension 后，所有后续 SQL 都须确保扩展加载窗口已关闭（Guard 作用域纪律 + code review 检查项），防注入升级；③ort 2.0 仍为 rc、fastembed 钉版激进，本地轨存在等上游稳定或升 MSRV 的排期风险，BYOK 轨不依赖它、可独立先发；④量化模型的检索质量 vs 全精度需在 M2S22 用真实语料做召回评估，本卡只证体积与机制。
- 可复核证据留存：隔离探针 `.toolchain/rag-probe/`（main.rs 内存/文件库 KNN + reopen_probe.rs 重开持久化，gitignored，可对 `.toolchain/sqlite-vec-probe/vec0.dll` 重跑）；关键实测——vec0.dll 289,280 字节、vec_version v0.1.9、KNN `[(1,0.0),(2,1.0954)]`、文件库 57,344 字节、重开不建表 KNN 命中 doc_id=2 distance=0、模型量化地板 21.8MB、ort rc.15 MSRV 1.92 阻塞。
- 来源（均可复核）：crates.io API（sqlite-vec/fastembed/ort/candle-core/hf-hub/tokenizers 的版本、MSRV、feature、依赖与许可）；GitHub `asg017/sqlite-vec` release v0.1.9（loadable 资产体积与 Apache-2.0）；Hugging Face Hub API + resolve HEAD（BAAI/bge-small-en-v1.5、Qdrant/all-MiniLM-L6-v2-onnx、Xenova/all-MiniLM-L6-v2、Xenova/bge-small-en-v1.5 的各量化档 Content-Length）；rusqlite 0.41.1 本地缓存源码 lib.rs:862-946（load_extension 安全契约与 LoadExtensionGuard 范式）。
