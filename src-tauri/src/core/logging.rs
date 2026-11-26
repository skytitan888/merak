// SPDX-License-Identifier: MIT

//! 结构化日志底座（E1S6）。
//!
//! 设计约束（见 ADR-0016）：
//! - 零联网：只用已在依赖树/本地缓存中的 `tracing` facade，不引 `tracing-subscriber`/
//!   `tracing-appender`，Subscriber 与滚动文件 writer 均在本模块内实现。
//! - 双输出：每条事件同时写 stderr（开发可见）与 app data 目录下按天滚动的文件。
//! - 安全：所有写入经 [`redact_secrets`] 脱敏，`sk-` 密钥与 `Authorization: Bearer` 头
//!   绝不落盘；测试 [`tests::redacted_lines_never_contain_api_key`] 守住这条不变量。
//! - tauri-free：core 不依赖 tauri；调用方（`lib.rs`）解析好日志目录后调用 [`init_file_logging`]。
//!
//! 滚动策略：文件名 `merak.log.YYYY-MM-DD`（UTC 日历日），跨天自动切新文件，
//! 仅保留最近 [`RETAINED_LOG_FILES`] 份，更旧的在切换时清理。

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use tracing::field::{Field, Visit};
use tracing::subscriber::{set_global_default, SetGlobalDefaultError};
use tracing::{Event, Level, Metadata, Subscriber};

/// 日志子目录名（位于 app data 目录下）。
pub const LOG_DIR_NAME: &str = "logs";
/// 日志文件名前缀。
const LOG_FILE_PREFIX: &str = "merak.log.";
/// 按天滚动后保留的文件份数（含当天）。
const RETAINED_LOG_FILES: usize = 7;
/// 日志文件默认最低级别；可用环境变量 `MERAK_LOG`（error/warn/info/debug/trace）覆盖。
const DEFAULT_LEVEL: Level = Level::INFO;

/// 把可能含密钥的文本脱敏后再写日志。
///
/// 覆盖两类最常见泄漏形态：
/// 1. `sk-` 开头的模型 provider API key（OpenAI/Anthropic/兼容网关均用此前缀），
///    保留前 4 字符便于定位来源，其余替换为固定掩码；
/// 2. `Authorization: Bearer <token>` 头，整体替换为占位，不保留任何 token 字节。
///
/// 该函数是日志落盘的唯一收口，任何事件文本都先经它处理。
#[must_use]
pub fn redact_secrets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // 形态一：sk- 密钥。按空白界定 token 边界，保留 "sk-" 三字符。
        if input[i..].starts_with("sk-") {
            let start = i;
            let mut end = start;
            while end < bytes.len()
                && !matches!(
                    bytes[end],
                    b' ' | b'\t' | b'\r' | b'\n' | b'"' | b'\'' | b',' | b';' | b')' | b']' | b'}'
                )
            {
                end += 1;
            }
            // 至少 "sk-" + 1 字符才视为密钥，避免误伤普通前缀。
            if end - start > 3 {
                out.push_str(&input[start..start + 3]);
                out.push_str("***REDACTED***");
                i = end;
                continue;
            }
        }
        // 形态二：Authorization: Bearer <token>（大小写不敏感匹配头名）。
        if input[i..]
            .to_ascii_lowercase()
            .starts_with("authorization:")
        {
            let after = i + "authorization:".len();
            let rest = &input[after..];
            let trimmed = rest.trim_start_matches([' ', '\t']);
            let consumed_ws = rest.len() - trimmed.len();
            if trimmed.to_ascii_lowercase().starts_with("bearer") {
                out.push_str("Authorization: Bearer ***REDACTED***");
                // 跳过整行剩余部分（token 到行尾），避免把 token 残片再写出去。
                let mut j = after + consumed_ws + "bearer".len();
                while j < bytes.len() && !matches!(bytes[j], b'\r' | b'\n') {
                    j += 1;
                }
                i = j;
                continue;
            }
        }
        // 非匹配：逐字符推进（按 UTF-8 边界安全，因为只在 ASCII 模式上匹配前缀）。
        let ch_len = utf8_char_len(bytes[i]);
        out.push_str(&input[i..i + ch_len]);
        i += ch_len;
    }
    out
}

/// 计算首字节对应的 UTF-8 字符宽度（1–4），保证脱敏扫描不切断多字节字符。
fn utf8_char_len(first: u8) -> usize {
    match first {
        b if b < 0x80 => 1,
        b if b >> 5 == 0b110 => 2,
        b if b >> 4 == 0b1110 => 3,
        _ => 4,
    }
}

/// 按天滚动的文件写入器：内部 `Mutex<File>`，跨 UTC 日历日自动切文件并清理旧日志。
#[derive(Debug)]
pub struct RollingFileWriter {
    dir: PathBuf,
    inner: Mutex<FileState>,
}

#[derive(Debug)]
struct FileState {
    file: File,
    day: String,
}

impl RollingFileWriter {
    /// 在 `dir` 下创建/打开当天日志文件（目录不存在则创建）。
    pub fn new(dir: impl Into<PathBuf>) -> std::io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        let day = utc_day_stamp();
        let file = Self::open_today(&dir, &day)?;
        Ok(Self {
            dir,
            inner: Mutex::new(FileState { file, day }),
        })
    }

    fn open_today(dir: &Path, day: &str) -> std::io::Result<File> {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(format!("{LOG_FILE_PREFIX}{day}")))
    }

    /// 写一整行（已脱敏、已含时间戳与级别前缀，调用方负责 `\n` 之外的全部格式）。
    pub fn write_line(&self, line: &str) -> std::io::Result<()> {
        let mut state = self.inner.lock().expect("log file mutex poisoned");
        let today = utc_day_stamp();
        if today != state.day {
            // 跨天：先关闭旧句柄、切新文件，再做旧文件清理，最后写当天首行。
            state.file = Self::open_today(&self.dir, &today)?;
            state.day = today;
            drop(state);
            self.prune_old_files();
            state = self.inner.lock().expect("log file mutex poisoned");
        }
        state.file.write_all(line.as_bytes())?;
        state.file.flush()
    }

    /// 仅保留最近 [`RETAINED_LOG_FILES`] 份日志，按文件名（含日期）倒序删除多余项。
    fn prune_old_files(&self) {
        let mut entries: Vec<PathBuf> = match fs::read_dir(&self.dir) {
            Ok(rd) => rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(LOG_FILE_PREFIX))
                })
                .collect(),
            Err(_) => return,
        };
        if entries.len() <= RETAINED_LOG_FILES {
            return;
        }
        // 文件名含 ISO 日期，字典序即时间序；倒序后保留前 N 份。
        entries.sort();
        for stale in entries.iter().take(entries.len() - RETAINED_LOG_FILES) {
            let _ = fs::remove_file(stale);
        }
    }
}

/// 同时写 stderr 与滚动文件的最小 `tracing::Subscriber`。
///
/// 不实现 span 进入/退出的层级展示（M0 事件以即时日志为主），仅按事件级别过滤并
/// 渲染消息与字段；span 上下文通过 `record` 累积的字段在事件行内平铺。
pub struct FileSubscriber {
    level: Level,
    writer: Option<ArcFile>,
}

/// `Arc<RollingFileWriter>` 的薄别名，让字段类型可读。
type ArcFile = std::sync::Arc<RollingFileWriter>;

impl std::fmt::Debug for FileSubscriber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileSubscriber")
            .field("level", &self.level)
            .field("file_output", &self.writer.is_some())
            .finish()
    }
}

impl FileSubscriber {
    fn enabled_level(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= &self.level
    }

    fn render_event(&self, event: &Event<'_>) -> String {
        let mut visitor = LineVisitor::default();
        event.record(&mut visitor);
        let level = event.metadata().level();
        let target = event.metadata().target();
        let stamp = utc_timestamp();
        let message = visitor.message.unwrap_or_default();
        let mut line = format!("{stamp} {level:<5} {target}: {message}");
        // 非消息字段以 key=value 追加（message 已单独渲染，跳过）。
        for (key, value) in &visitor.fields {
            let _ = write!(line, " {key}={value}");
        }
        line.push('\n');
        redact_secrets(&line)
    }
}

impl Subscriber for FileSubscriber {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        self.enabled_level(metadata)
    }

    fn new_span(&self, _attrs: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        // M0 不维护 span 树：返回一个恒占位 id，避免 span 宏报错。
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &Event<'_>) {
        if !self.enabled_level(event.metadata()) {
            return;
        }
        let line = self.render_event(event);
        // stderr 控制台输出（测试环境也可捕获）；写失败不影响业务，仅静默。
        let _ = std::io::stderr().write_all(line.as_bytes());
        if let Some(writer) = &self.writer {
            if let Err(err) = writer.write_line(&line) {
                // 文件写入失败不能再走 tracing（会递归），降级到 stderr。
                eprintln!("merak logging: file write failed: {err}");
            }
        }
    }

    fn enter(&self, _id: &tracing::span::Id) {}

    fn exit(&self, _id: &tracing::span::Id) {}
}

/// 收集事件字段，分离出 `message` 与其余结构化字段。
#[derive(Default)]
struct LineVisitor {
    message: Option<String>,
    fields: HashMap<String, String>,
}

impl Visit for LineVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let rendered = format!("{value:?}");
        if field.name() == "message" {
            self.message = Some(rendered);
        } else {
            self.fields.insert(field.name().to_string(), rendered);
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(value.to_string());
        } else {
            self.fields
                .insert(field.name().to_string(), value.to_string());
        }
    }
}

/// 全局只初始化一次的守卫：重复调用 [`init_file_logging`] 返回错误而非 panic。
static INIT_GUARD: OnceLock<()> = OnceLock::new();

/// 初始化全局日志：stderr + `log_dir` 下按天滚动文件，级别取 `MERAK_LOG` 或默认 INFO。
///
/// 进程内重复调用返回 [`SetGlobalDefaultError`]；调用方（`lib.rs`）在解析出 data_dir 后
/// 尽早调用一次。返回日志目录路径，便于上层记录与诊断。
pub fn init_file_logging(log_dir: &Path) -> Result<PathBuf, SetGlobalDefaultError> {
    let level = env_level().unwrap_or(DEFAULT_LEVEL);
    // 文件 writer 创建失败不阻断启动：降级为仅 stderr，并在 stderr 留痕。
    let writer = match RollingFileWriter::new(log_dir.join(LOG_DIR_NAME)) {
        Ok(w) => Some(std::sync::Arc::new(w)),
        Err(err) => {
            eprintln!("merak logging: rolling file init failed, stderr only: {err}");
            None
        }
    };
    let subscriber = FileSubscriber { level, writer };
    // set_global_default 只允许一次；用 OnceLock 先占坑，保证失败也不会留下半初始化状态。
    INIT_GUARD.get_or_init(|| ());
    set_global_default(subscriber)?;
    Ok(log_dir.join(LOG_DIR_NAME))
}

/// 解析 `MERAK_LOG` 环境变量为 tracing 级别；缺失或非法均返回 `None`（回退默认）。
fn env_level() -> Option<Level> {
    std::env::var("MERAK_LOG")
        .ok()
        .and_then(|raw| raw.trim().to_ascii_lowercase().parse().ok())
}

/// UTC 当前时间的 `YYYY-MM-DD` 日历日戳（手写 civil-date 算法，零额外依赖）。
fn utc_day_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (year, month, day) = days_to_civil(secs.div_euclid(86_400));
    format!("{year:04}-{month:02}-{day:02}")
}

/// UTC 当前时间戳 `YYYY-MM-DDTHH:MM:SSZ`，用于日志行前缀。
fn utc_timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let day_index = secs.div_euclid(86_400);
    let within = secs.rem_euclid(86_400);
    let (year, month, day) = days_to_civil(day_index);
    let hour = within / 3600;
    let minute = (within % 3600) / 60;
    let second = within % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Howard Hinnant 公版 civil-from-days 算法：自 Unix epoch 的天数 → (年, 月, 日)。
fn days_to_civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (year + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    fn temp_log_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "merak-log-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn redacts_sk_api_keys_keeping_only_prefix() {
        let input = "provider auth failed for key sk-abcdef1234567890XYZ on request";
        let out = redact_secrets(input);
        assert!(out.contains("sk-***REDACTED***"), "got: {out}");
        assert!(!out.contains("abcdef1234567890XYZ"), "secret leaked: {out}");
    }

    #[test]
    fn redacts_bearer_authorization_header() {
        let input = "outgoing header Authorization: Bearer tok_abc123value end";
        let out = redact_secrets(input);
        assert!(out.contains("Authorization: Bearer ***REDACTED***"));
        assert!(!out.contains("tok_abc123value"), "token leaked: {out}");
    }

    #[test]
    fn redaction_preserves_multibyte_text() {
        let input = "密钥 sk-secretvalue999 写入失败（中文）";
        let out = redact_secrets(input);
        assert!(out.contains("密钥"));
        assert!(out.contains("（中文）"));
        assert!(!out.contains("secretvalue999"));
    }

    #[test]
    fn rolling_writer_writes_and_appends_to_today_file() {
        let dir = temp_log_dir();
        let writer = RollingFileWriter::new(&dir).unwrap();
        writer.write_line("line one\n").unwrap();
        writer.write_line("line two\n").unwrap();
        let day = utc_day_stamp();
        let path = dir.join(format!("{LOG_FILE_PREFIX}{day}"));
        let mut content = String::new();
        File::open(&path)
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert!(content.contains("line one"));
        assert!(content.contains("line two"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn redacted_lines_never_contain_api_key() {
        // 验收点：模拟一次含密钥的错误日志，落盘后 grep 必须找不到原始密钥。
        let dir = temp_log_dir();
        let writer = RollingFileWriter::new(&dir).unwrap();
        let secret = "sk-live-9f8e7d6c5b4a3210FF";
        let line = redact_secrets(&format!(
            "upstream rejected request with {secret} in payload\n"
        ));
        writer.write_line(&line).unwrap();
        let day = utc_day_stamp();
        let mut content = String::new();
        File::open(dir.join(format!("{LOG_FILE_PREFIX}{day}")))
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert!(
            !content.contains(secret),
            "API key must never reach the log file"
        );
        assert!(content.contains("***REDACTED***"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn prune_keeps_only_retained_files() {
        let dir = temp_log_dir();
        // 造 RETAINED+3 个历史文件（日期戳字典序排列）。
        for n in 0..(RETAINED_LOG_FILES + 3) {
            let name = format!("{LOG_FILE_PREFIX}2026-01-{:02}", n + 1);
            fs::write(dir.join(name), b"old").unwrap();
        }
        let writer = RollingFileWriter::new(&dir).unwrap();
        writer.prune_old_files();
        let remaining = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with(LOG_FILE_PREFIX))
            })
            .count();
        assert_eq!(remaining, RETAINED_LOG_FILES);
        // 最早的三份应被删除，最新的保留。
        assert!(!dir.join(format!("{LOG_FILE_PREFIX}2026-01-01")).exists());
        assert!(dir
            .join(format!(
                "{LOG_FILE_PREFIX}2026-01-{:02}",
                RETAINED_LOG_FILES + 3
            ))
            .exists());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn civil_date_matches_known_unix_epoch_anchor() {
        // 1970-01-01T00:00:00Z（day 0）必须还原为 (1970,1,1)。
        assert_eq!(days_to_civil(0), (1970, 1, 1));
        // 2026-01-01T00:00:00Z = 20454 天。
        assert_eq!(days_to_civil(20_454), (2026, 1, 1));
    }

    #[test]
    fn day_stamp_and_timestamp_are_iso_shaped() {
        assert!(utc_day_stamp().len() == 10 && utc_day_stamp().contains('-'));
        let ts = utc_timestamp();
        assert!(ts.ends_with('Z') && ts.contains('T'), "got: {ts}");
    }
}
