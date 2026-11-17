# ADR-0005：IPC 类型契约用 tauri-specta 2.x RC 生成，禁止手写影子类型

- 状态：Accepted（2026-11-17，E3S1 spike 通过后落地）
- 相关：`src-tauri/src/ipc/`、`src/lib/ipc/`、E3S1、`docs/setup.md`

## 背景

M0 要求 Rust 核与 React 前端之间的 IPC 全部强类型：前端不得手写与 Rust DTO 平行的 TypeScript 接口，否则两边漂移只能靠运行时崩溃发现。Tauri 2 的裸 `invoke()` 是字符串命令名 + 无类型参数，需要一层代码生成把 Rust 类型导出为 TS 绑定。

候选只有 specta 生态（tauri-specta）。spike 期（2026-11-17，crates.io 实测）确认版本格局：

- specta 稳定线 1.0.5 只配 tauri-specta 1.x，而 1.x 仅支持 Tauri 1，本项目 Tauri 2.12.6 用不了；
- Tauri 2 的唯一可用组合是 RC 线：`specta = =2.0.0-rc.28`、`tauri-specta = =2.0.0-rc.29`、`specta-typescript = =0.0.15`；
- tauri-specta 近期下载 899,387、specta 2,730,622，是 Tauri 2 类型生成的事实标准；rc.25→rc.29 跨约 5 个月仅 4 个 RC，API 在收敛，rc.29 发布于 2026-11-13（活跃维护）；
- tauri 2.12.6 内置的 `specta` feature 本身就锁 `^2.0.0-rc.16`，生态方向与 RC 线一致；
- specta rc.28 核心非可选依赖几乎为零（只拉 specta-macros），供应链面很小。

## 决策

1. 采用 tauri-specta 2.x RC 线，三个 crate 用 `=` 精确钉死具体 RC 版本；任何 RC 升级走显式评审（RC 之间允许破坏性变更），不接受 caret 范围自动升级。
2. 每个跨边界 DTO 同时 derive `serde::{Serialize, Deserialize}` 与 `specta::Type`，二者不可缺一；每个命令双标注 `#[tauri::command]` + `#[specta::specta]`。
3. 命名约定（serde 与 specta 单一来源，同时生效）：
   - 结构体字段 `#[serde(rename_all = "camelCase")]`，出 JSON/TS 即 JS 惯例 camelCase（`schemaVersion`、`createdAt`）；
   - 枚举变体保留 `#[serde(rename_all = "snake_case")]`，线值如 `"config_update"`、`"strict"`；
   - 命令/事件访问器由 tauri-specta 默认转 camelCase（`get_config` → `getConfig`），无需额外配置。
4. 64 位整数不进 IPC：时间戳（Unix epoch ms）用 `f64` 承载为 JSON number（2873 年前都远低于 2^53，毫秒精度无损，前端 `new Date(ms)`）；流序号用 `u32`。原因是 specta 默认 bigint-forbidden（JS Number 仅 53 位精度），且不启用 BigInt 以贴合 JS 互操作惯例。ID 一律 `String`。
5. 命令必须在定义所在模块（`commands.rs`）内用 `collect_commands!`/`collect_events!` 登记并暴露 `register(builder)`——过程宏生成的 `macro_rules!` 只有定义模块的文本作用域，跨模块 `use` 函数名看不到内部宏（E3S1 实测 40 个 `cannot find macro __cmd__*`）。Builder 装配与导出路径集中在 `ipc/builder.rs`。
6. 暂未被任何命令/事件签名引用、但契约层必须定型的 DTO，用 `Builder::typ::<T>()` 显式登记，否则被 specta 树摇掉、前端拿不到类型（E3S1 的 `MessageRole`/`ChatMessage`/`McpTool`）。
   7 绑定文件 `src/lib/ipc/bindings.ts` 在 debug 构建（`cargo build/test`）时自动生成并**提交入库**；该文件不参与 ESLint/Prettier（生成器固定输出含 type 别名与内部断言），前端只经 `src/lib/ipc/index.ts` 这个唯一入口访问（含 Tauri 运行时探测与类型再导出），不直接 import 生成物、不手写 invoke 字符串。
7. 备选方案（specta RC 若长期不稳定或停更）：手写 `src/lib/ipc/bindings.d.ts` 并配契约测试守护。当前不采用，因为手写类型违背单一来源原则、维护成本随命令数线性上升。

## 后果

- 正面：Rust 改契约 → 重新生成 → TS 编译期即报漂移；`cargo test --lib` 里的 `bindings_export_is_representable` 测试同时保证所有类型可被 TS 表达；前端调用有完整参数/返回值类型推导。
- 代价/风险：依赖尚未发稳定版的 RC 生态，钉版本 + 显式升级评审是主要缓解；生成器调试信息（`_Serialize`/`_Deserialize` 双相类型）让绑定文件偏长，但它是生成物不人工阅读。
- 配套工程：本 ADR 落地时一并解决了测试 harness 的 Common-Controls v6 manifest 问题（见 ADR-0004 第 3 条修订），否则 `cargo test` 在加载期即 0xC0000139，绑定导出测试无法运行。
