# ADR-0016：结构化日志底座与统一错误派生（E1S6）

- 状态：Accepted
- 日期：2026-11-22
- 关联：拆解文档 §3 E1S6；ADR-0004（MSVC 工具链与离线约束）、ADR-0012（密钥保险库的脱敏纪律）、ADR-0015（会话持久化）；M0 Story E1S6

## 背景

到 E4S5 为止，全仓有 8 处真实的 `eprintln!`/`println!` 散落各层（启动回退、事件总线 panic、
事务回滚、provider 装配跳过、桥接 emit 失败、对话落库失败等），没有统一日志文件、级别过滤或
结构化字段；9 个错误枚举全部手写 `Display`/`Error`/`From` 样板，storage/config 两处注释已明确
"待 E1S6 统一错误码表再评估 thiserror"。E1S6 要交付四件事：

1. `tracing` 初始化，日志同时写控制台与 app data 目录下按天滚动的文件；
2. 用 `thiserror` 统一错误派生，同时**不破坏**既有稳定错误码（`code()` 输出）与前端映射契约；
3. 遥测开关默认关（只留配置位，不接任何上报）；
4. 密钥脱敏：API key 绝不落日志文件，并有测试断言守住。

硬约束（ADR-0004 延续）：本机 cargo 联网拉新 crate 有 SChannel TLS / 360 主动防御风险，能离线
就不联网。清点本地 registry 缓存与 Cargo.lock：`tracing 0.1.44`、`thiserror 2.0.21`、`time 0.3.55`
已在依赖树/缓存中可离线复用；而 `tracing-subscriber`、`tracing-appender` **不在** lock 也不在缓存，
引入即需联网。

## 决策

### 1. 只引 tracing + thiserror，自研 Subscriber 与滚动 writer，不引 subscriber/appender

新增直接依赖仅 `tracing = "0.1.44"` 与 `thiserror = "2.0.21"`（均锁缓存版本）。在 `core/logging.rs`
内实现：

- `FileSubscriber`：实现 `tracing::Subscriber`，按级别过滤（`MERAK_LOG` 环境变量覆盖，默认 INFO），
  把事件渲染成 `时间戳 LEVEL target: message key=value` 单行，同时写 stderr 与文件。M0 不维护
  span 层级树（`new_span` 返回占位 id、enter/exit 空实现），因为现有日志都是即时事件，span 展示属过度设计。
- `RollingFileWriter`：`Mutex<File>` + 当前 UTC 日历日戳，文件名 `merak.log.YYYY-MM-DD`，
  写入时检测跨天即切新文件，并把超过 7 份的旧文件按文件名（ISO 日期字典序=时间序）清理。
  日期换算用 Howard Hinnant 公版 civil-from-days 算法手写，不引 `time`/`chrono` 到生产路径。

代价是放弃 subscriber 生态的 filter 组合、JSON formatter、多 target 分文件等能力；M0 的日志需求
（控制台+单文件、按天、级别、脱敏）自研约 200 行即可满足且全可单测，换取零联网、零额外依赖面。
未来若需要 JSON 日志/分布式追踪，再正式评审引入 tracing-subscriber。

### 2. 日志初始化在 data_dir 解析之后、全局只设一次

`lib.rs` setup 内先解析可写数据目录（Roaming 优先、LocalLow 回退的既有逻辑不动），随后调
`init_file_logging(&data_dir)`，文件落在 `data_dir/logs/`。用 `OnceLock` 占坑 +
`set_global_default`，重复初始化返回 `SetGlobalDefaultError` 而非 panic。文件 writer 创建失败不阻断
启动——降级为仅 stderr 并在 stderr 留痕。日志模块自身的故障（文件写失败、subscriber 设置失败）
是少数被允许保留 `eprintln!` 的地方：tracing 自己坏了不能再走 tracing，否则递归。

### 3. thiserror 派生统一错误样板，但稳定码与 Display 文案逐字保持

8 个 core/mcp 错误枚举改为 `#[derive(Debug, thiserror::Error)]` + `#[error("...")]`，
`#[from]`/`#[source]` 生成转换与 source 链。迁移是**纯机械等价**：

- 每个 `#[error]` 文案与原手写 `Display` 逐字一致，既有 `to_string()` 断言（如 audit/mcp runtime
  的 starts_with、不含 "sk-" 断言）原样通过；
- 各枚举的 `code()` 方法（vault/mcp/provider/session/runtime）一个不改，前端据码映射的契约不受影响；
- mcp/provider/session 配置域那几个"把底层错误 `to_string()` 归一成 String 变体"的手写 `From`
  保留手写（语义是降级为安全摘要而非透传 source），只替换 Display/Error 样板；
- `providers::ProviderError` 的 `RateLimited` Display 依赖 `retry_after_ms` 是否为 Some 的条件分支，
  无法用单一 `#[error]` 表达，故 Display 保留手写、仅用 thiserror 生成标准 `Error`（source=None，
  与原空实现等价），Clone/PartialEq/Eq 与全部构造/判定方法不变。

### 4. 脱敏在日志落盘的唯一收口，测试断言密钥不落文件

`redact_secrets(input)` 是所有日志文本写出前的必经函数，覆盖两类泄漏：

- `sk-` 开头的 provider API key：按空白/标点界定 token，保留 `sk-` 三字符、其余替换为
  `***REDACTED***`（至少 sk-+1 字符才判定，避免误伤普通前缀）；
- `Authorization: Bearer <token>` 头（大小写不敏感）：整体替换为占位并跳过行尾 token 残片。

扫描按 UTF-8 首字节计算字符宽度，不切断中文等多字节文本。验收测试 `redacted_lines_never_contain_api_key`
构造含伪造 key 的错误日志、经脱敏后写入真实滚动文件，再读回断言原始 key 不存在、掩码存在。
这与 ADR-0012（vault 错误只描述键名不含值）、各 mcp/provider 错误模块"绝不携带密钥值"的纪律形成
双保险：错误类型层不产生密钥，日志收口层即使收到也会抹掉。

### 5. 遥测：确认开关位已存在且默认关，本 Story 不新增上报

`AppConfig.telemetry_enabled`（`core/config/mod.rs`）早已存在且 `Default=false`，有
`defaults_are_safe`（断言 telemetry 必须默认关）与序列化 `\"telemetryEnabled\": false` 测试守护；
全仓 grep 确认该字段除配置读写/默认值/测试外**无任何消费点**——没有任何上报代码读它。因此卡面第
③步"开关默认关、只留开关位不接上报"在 E3S2 已满足，E1S6 不重复造轮子，仅在文档登记现状。

## 后果

- 优点：零联网完成依赖升级（只用缓存 crate）；错误样板大幅收缩且 source 链由 thiserror 统一保证；
  日志有了文件落点、级别控制与 7 天滚动；密钥不落盘有自动化测试守门；全部既有错误码/Display 测试
  零改动通过，证明迁移等价。
- 代价：自研 Subscriber 不具备 tracing-subscriber 的生态能力（span 层级、JSON、复杂 filter）；
  日志行是人类可读文本而非结构化 JSON（M0 排障足够，机器消费留待后续）；保留 3 处刻意的 stderr
  自举兜底。
- 已知边界：滚动按 UTC 日历日而非本地时区（跨时区用户的切日点与本地零点不一致，M0 可接受）；
  `MERAK_LOG` 是进程级环境变量、暂无 GUI 日志级别设置；真实 app data 目录下的文件写入以单测
  （tempdir）为准，打包后的端到端走查留 `tauri:dev` 人工验证。

## 验证

- `cargo test --no-fail-fast`：lib **119**（新增 8 个 `core::logging` 测试：sk- 脱敏、Bearer 脱敏、
  多字节保真、滚动文件追加写、密钥不落文件、旧文件裁剪保留 7 份、civil-date 已知锚点 1970-01-01/
  2026-01-01、ISO 时间戳形状）+ mcp E2E 4 + rmcp spike 1 + 真实端点冒烟 2 = **126 passed / 0 failed**。
  thiserror 迁移后原 audit/mcp/vault/provider 全部错误码与 Display 测试零改动通过。
- `clippy --all-targets -D warnings` 净；`cargo fmt --check` 净；`pnpm lint:web`（tsc strict +
  eslint + prettier）净（前端无改动，确认无连带影响）。
- 首次全量跑时新生成的 lib/bin 测试 exe 被安全软件短暂锁定（os error 14001 SxS / error 5 拒绝访问，
  编译本身 Finished 成功、3 个集成测试 exe 同批正常跑过），缓存后重跑 `cargo test --lib` 即 119 全过，
  证实是瞬时杀软扫描而非代码缺陷。
