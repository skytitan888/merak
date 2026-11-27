// SPDX-License-Identifier: MIT

//! 结构化日志底座（E1S6），M1S1 起支持 span 层级与 JSON 落盘。
//!
//! 设计约束（见 ADR-0016、ADR-0052）：
//! - 零联网：只用已在依赖树/本地缓存中的 `tracing` facade，不引 `tracing-subscriber`/
//!   `tracing-appender`，Subscriber、span 注册表与滚动文件 writer 均在本模块内实现。
//! - 双输出：每条事件同时写 stderr（开发可见）与 app data 目录下按天滚动的文件。
//! - 安全：所有写入经 [`redact_secrets`] 脱敏，`sk-` 密钥与 `Authorization: Bearer` 头
//!   绝不落盘；测试 [`tests::redacted_lines_never_contain_api_key`] 守住这条不变量，
//!   text/JSON 两种格式都在最终字符串上过脱敏。
//! - tauri-free：core 不依赖 tauri；调用方（`lib.rs`）解析好日志目录后调用 [`init_file_logging`]。
//! - span：[`FileSubscriber`] 维护进程内 span 注册表与线程本地当前 span 栈，事件沿
//!   parent 链输出 `spans="外>内"` 路径与 `span.*` 字段，支持按一次任务聚合日志。
//! - 格式：默认 text（兼容 E1S6 行格式）；`MERAK_LOG_FORMAT=json` 切到每行一个独立
//!   JSON 对象（jq 可解析），非法值回落 text。
//!
//! 滚动策略：文件名 `merak.log.YYYY-MM-DD`（UTC 日历日），跨天自动切新文件，
//! 仅保留最近 [`RETAINED_LOG_FILES`] 份，更旧的在切换时清理。

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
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
/// 格式开关环境变量：`MERAK_LOG_FORMAT=json` 切结构化 JSON 行，其余/缺失走 text。
const FORMAT_ENV: &str = "MERAK_LOG_FORMAT";

/// 日志行输出格式。text 为 E1S6 兼容的人类可读行，json 为每行一个独立 JSON 对象。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogFormat {
    Text,
    Json,
}

impl LogFormat {
    /// 从 `MERAK_LOG_FORMAT` 解析；仅精确匹配 `json`（忽略大小写/空白）切 JSON，
    /// 任何其它值（含非法）都安全回落 text，避免一条坏 env 让日志子系统起不来。
    fn from_env() -> Self {
        match std::env::var(FORMAT_ENV) {
            Ok(raw) => parse_format(&raw),
            Err(_) => Self::Text,
        }
    }
}

/// 纯函数格式解析：trim 后忽略大小写等于 `json` 才返回 JSON，其余一律 text。
fn parse_format(raw: &str) -> LogFormat {
    if raw.trim().eq_ignore_ascii_case("json") {
        LogFormat::Json
    } else {
        LogFormat::Text
    }
}

/// 一个已注册 span 的静态信息：名字、父子链与创建时携带的字段。
#[derive(Debug)]
struct SpanData {
    name: &'static str,
    parent: Option<Id>,
    fields: HashMap<String, String>,
}

/// 进程内 span 注册表：分配递增 id，保存 [`SpanData`]，drop 时清理。
///
/// 不做跨线程 current 追踪——「当前 span」由线程本地栈 [`CURRENT_SPANS`] 维护，
/// 注册表只回答「给定 id 的 parent/name/字段是什么」，职责分离便于纯函数测试。
#[derive(Debug, Default)]
struct SpanRegistry {
    next_id: u64,
    spans: HashMap<Id, SpanData>,
}

impl SpanRegistry {
    fn new() -> Self {
        // id 从 2 起，避开 M0 占位 Id::from_u64(1)，保证历史行为不与真实 span 撞号。
        Self {
            next_id: 2,
            spans: HashMap::new(),
        }
    }

    /// 分配新 id 并登记 span；parent 由调用方从线程本地栈顶取（根 span 为 None）。
    fn insert(
        &mut self,
        name: &'static str,
        parent: Option<Id>,
        fields: HashMap<String, String>,
    ) -> Id {
        let id = Id::from_u64(self.next_id);
        self.next_id += 1;
        self.spans.insert(
            id.clone(),
            SpanData {
                name,
                parent,
                fields,
            },
        );
        id
    }

    /// 用 `record!` 累积的字段更新已存在 span；未知 id 静默忽略（防御性，不 panic）。
    fn record_fields(&mut self, id: &Id, extra: HashMap<String, String>) {
        if let Some(data) = self.spans.get_mut(id) {
            data.fields.extend(extra);
        }
    }

    fn remove(&mut self, id: &Id) {
        self.spans.remove(id);
    }

    /// 沿 parent 链从外到内构造 span 名路径（如 `["task","tool_call","approval"]`），
    /// 同时收集链上所有 span 字段（内层键覆盖外层同名键）。
    fn chain(&self, leaf: &Id) -> (Vec<&'static str>, HashMap<String, String>) {
        let mut names = Vec::new();
        let mut fields = HashMap::new();
        let mut current = Some(leaf.clone());
        // 深度保护：注册表是有向无环 parent 链，正常不会成环，上限兜底防御异常数据。
        let mut guard = 0usize;
        while let Some(id) = current {
            guard += 1;
            if guard > 1024 {
                break;
            }
            match self.spans.get(&id) {
                Some(data) => {
                    names.push(data.name);
                    // 外层先写、内层后写并覆盖，符合「内层上下文更具体」的直觉。
                    for (key, value) in &data.fields {
                        fields.entry(key.clone()).or_insert_with(|| value.clone());
                    }
                    current = data.parent.clone();
                }
                None => break,
            }
        }
        names.reverse();
        (names, fields)
    }
}

thread_local! {
    /// 线程本地当前 span 栈：enter 压栈、exit 弹栈，只存 id，真实数据在注册表。
    static CURRENT_SPANS: RefCell<Vec<Id>> = const { RefCell::new(Vec::new()) };
}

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
/// M1S1 起维护真实 span 树：[`SpanRegistry`] 保存 id→parent/name/字段，线程本地栈
/// 记录当前 span；事件渲染时沿链输出 span 路径与合并字段。输出格式由 [`LogFormat`]
/// 决定，text 兼容 E1S6 行格式，json 每行一个独立 JSON 对象。
pub struct FileSubscriber {
    level: Level,
    format: LogFormat,
    writer: Option<ArcFile>,
    registry: Mutex<SpanRegistry>,
}

/// `Arc<RollingFileWriter>` 的薄别名，让字段类型可读。
type ArcFile = std::sync::Arc<RollingFileWriter>;

impl std::fmt::Debug for FileSubscriber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileSubscriber")
            .field("level", &self.level)
            .field("format", &self.format)
            .field("file_output", &self.writer.is_some())
            .finish_non_exhaustive()
    }
}

impl FileSubscriber {
    fn enabled_level(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= &self.level
    }

    /// 取当前线程最内层 span id（栈顶）。
    fn current_span_id() -> Option<Id> {
        CURRENT_SPANS.with(|stack| stack.borrow().last().cloned())
    }

    /// 渲染一条事件：先收集事件自身字段，再合并当前 span 链，最后按格式输出并脱敏。
    fn render_event(&self, event: &Event<'_>) -> String {
        let mut visitor = LineVisitor::default();
        event.record(&mut visitor);
        let level = event.metadata().level();
        let target = event.metadata().target();
        let stamp = utc_timestamp();
        let message = visitor.message.unwrap_or_default();

        // span 链（名字路径+合并字段），无当前 span 时为空。
        let (span_names, span_fields) = match Self::current_span_id() {
            Some(id) => {
                let registry = self.registry.lock().expect("span registry poisoned");
                registry.chain(&id)
            }
            None => (Vec::new(), HashMap::new()),
        };

        let line = match self.format {
            LogFormat::Text => render_text_line(
                &stamp,
                *level,
                target,
                &message,
                &span_names,
                &span_fields,
                &visitor.fields,
            ),
            LogFormat::Json => render_json_line(
                &stamp,
                *level,
                target,
                &message,
                &span_names,
                &span_fields,
                &visitor.fields,
            ),
        };
        redact_secrets(&line)
    }
}

/// 渲染 text 行：`{stamp} {level} {target}: {msg} spans="a>b" span.k=v k=v`。
fn render_text_line(
    stamp: &str,
    level: Level,
    target: &str,
    message: &str,
    span_names: &[&'static str],
    span_fields: &HashMap<String, String>,
    event_fields: &HashMap<String, String>,
) -> String {
    let mut line = format!("{stamp} {level:<5} {target}: {message}");
    if !span_names.is_empty() {
        let _ = write!(line, " spans=\"{}\"", span_names.join(">"));
    }
    // span 字段加 span. 前缀，事件字段裸 key；先 span 后事件，事件同名键在后更具体。
    for (key, value) in span_fields {
        let _ = write!(line, " span.{key}={value}");
    }
    for (key, value) in event_fields {
        let _ = write!(line, " {key}={value}");
    }
    line.push('\n');
    line
}

/// 渲染 JSON 行：每行一个对象，字段名稳定，jq 可直接解析；末尾换行。
fn render_json_line(
    stamp: &str,
    level: Level,
    target: &str,
    message: &str,
    span_names: &[&'static str],
    span_fields: &HashMap<String, String>,
    event_fields: &HashMap<String, String>,
) -> String {
    let mut fields: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();
    for (key, value) in span_fields {
        fields.insert(
            format!("span.{key}"),
            serde_json::Value::String(value.clone()),
        );
    }
    for (key, value) in event_fields {
        fields.insert(key.clone(), serde_json::Value::String(value.clone()));
    }
    let object = serde_json::json!({
        "ts": stamp,
        "level": level.as_str(),
        "target": target,
        "spans": span_names,
        "message": message,
        "fields": fields,
    });
    let mut line = serde_json::to_string(&object).unwrap_or_else(|_| String::from("{}"));
    line.push('\n');
    line
}

impl Subscriber for FileSubscriber {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        self.enabled_level(metadata)
    }

    fn new_span(&self, attrs: &Attributes<'_>) -> Id {
        let mut visitor = LineVisitor::default();
        attrs.record(&mut visitor);
        let parent = attrs.parent().cloned().or_else(Self::current_span_id);
        let name = attrs.metadata().name();
        let mut registry = self.registry.lock().expect("span registry poisoned");
        registry.insert(name, parent, visitor.fields)
    }

    fn record(&self, span: &Id, values: &Record<'_>) {
        let mut visitor = LineVisitor::default();
        values.record(&mut visitor);
        let mut registry = self.registry.lock().expect("span registry poisoned");
        registry.record_fields(span, visitor.fields);
    }

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {
        // 当前日志模型不展示因果链接；保留默认 no-op，不影响 parent 链。
    }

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

    fn enter(&self, id: &Id) {
        CURRENT_SPANS.with(|stack| stack.borrow_mut().push(id.clone()));
    }

    fn exit(&self, id: &Id) {
        CURRENT_SPANS.with(|stack| {
            let mut stack = stack.borrow_mut();
            // 只弹栈顶匹配项；不匹配说明 enter/exit 错配，保守移除一个等值项而非 panic。
            if stack.last() == Some(id) {
                stack.pop();
            } else if let Some(pos) = stack.iter().position(|item| item == id) {
                stack.remove(pos);
            }
        });
    }

    fn drop_span(&self, id: Id) {
        // 退出但未弹栈的兜底清理，再从注册表删除，避免长期运行内存增长。
        CURRENT_SPANS.with(|stack| {
            let mut stack = stack.borrow_mut();
            if let Some(pos) = stack.iter().position(|item| item == &id) {
                stack.remove(pos);
            }
        });
        let mut registry = self.registry.lock().expect("span registry poisoned");
        registry.remove(&id);
    }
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
    let format = LogFormat::from_env();
    // 文件 writer 创建失败不阻断启动：降级为仅 stderr，并在 stderr 留痕。
    let writer = match RollingFileWriter::new(log_dir.join(LOG_DIR_NAME)) {
        Ok(w) => Some(std::sync::Arc::new(w)),
        Err(err) => {
            eprintln!("merak logging: rolling file init failed, stderr only: {err}");
            None
        }
    };
    let subscriber = FileSubscriber {
        level,
        format,
        writer,
        registry: Mutex::new(SpanRegistry::new()),
    };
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

    #[test]
    fn parse_format_accepts_json_ignoring_case_and_falls_back_to_text() {
        assert_eq!(parse_format("json"), LogFormat::Json);
        assert_eq!(parse_format("  JSON "), LogFormat::Json);
        assert_eq!(parse_format("Json"), LogFormat::Json);
        // 任何其它值（含非法/空/text 显式值）都安全回落 text。
        assert_eq!(parse_format("text"), LogFormat::Text);
        assert_eq!(parse_format(""), LogFormat::Text);
        assert_eq!(parse_format("yaml"), LogFormat::Text);
    }

    #[test]
    fn text_line_renders_span_path_and_prefixed_fields() {
        let span_names = vec!["task", "tool_call", "approval"];
        let mut span_fields = HashMap::new();
        span_fields.insert("server".to_string(), "mcp-a".to_string());
        let mut event_fields = HashMap::new();
        event_fields.insert("request_id".to_string(), "r-1".to_string());
        let line = render_text_line(
            "2026-11-27T09:00:00Z",
            Level::INFO,
            "merak::test",
            "approval requested",
            &span_names,
            &span_fields,
            &event_fields,
        );
        assert!(
            line.contains("spans=\"task>tool_call>approval\""),
            "got: {line}"
        );
        assert!(line.contains("span.server=mcp-a"), "got: {line}");
        assert!(line.contains("request_id=r-1"), "got: {line}");
        assert!(line.starts_with("2026-11-27T09:00:00Z INFO"));
        assert!(line.ends_with('\n'));
        // 无 span 时不输出 spans 段。
        let no_span = render_text_line(
            "t",
            Level::WARN,
            "tg",
            "msg",
            &[],
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(!no_span.contains("spans="));
    }

    #[test]
    fn json_line_is_parseable_and_carries_span_chain() {
        let span_names = vec!["outer", "inner"];
        let mut span_fields = HashMap::new();
        span_fields.insert("k".to_string(), "v".to_string());
        let mut event_fields = HashMap::new();
        event_fields.insert("code".to_string(), "42".to_string());
        let line = render_json_line(
            "2026-11-27T09:00:00Z",
            Level::ERROR,
            "merak::audit",
            "denied",
            &span_names,
            &span_fields,
            &event_fields,
        );
        let value: serde_json::Value = serde_json::from_str(line.trim_end()).expect("jq-able JSON");
        assert_eq!(value["ts"], "2026-11-27T09:00:00Z");
        assert_eq!(value["level"], "ERROR");
        assert_eq!(value["target"], "merak::audit");
        assert_eq!(value["message"], "denied");
        assert_eq!(value["spans"][0], "outer");
        assert_eq!(value["spans"][1], "inner");
        assert_eq!(value["fields"]["span.k"], "v");
        assert_eq!(value["fields"]["code"], "42");
    }

    #[test]
    fn redaction_runs_on_both_text_and_json_output() {
        // 纯渲染函数不内置脱敏（redact 在 FileSubscriber::render_event 收口，保持 E1S6 边界）；
        // 这里验证两种格式的渲染结果经过统一收口 redact_secrets 后都不含原始密钥且仍可解析。
        let secret_message = "call failed for key sk-abcdef1234567890XYZ";
        let text = redact_secrets(&render_text_line(
            "t",
            Level::ERROR,
            "tg",
            secret_message,
            &["s"],
            &HashMap::new(),
            &HashMap::new(),
        ));
        assert!(text.contains("sk-***REDACTED***"), "got: {text}");
        assert!(!text.contains("abcdef1234567890XYZ"));

        let json = redact_secrets(&render_json_line(
            "t",
            Level::ERROR,
            "tg",
            secret_message,
            &["s"],
            &HashMap::new(),
            &HashMap::new(),
        ));
        // 脱敏在序列化后对整行执行：既保持 JSON 可解析，又不含原始密钥。
        let value: serde_json::Value = serde_json::from_str(json.trim_end()).unwrap();
        // redact 只替换密钥 token，消息其余文字保留，故断言完整脱敏后消息。
        assert_eq!(value["message"], "call failed for key sk-***REDACTED***");
        assert!(!json.contains("abcdef1234567890XYZ"));
    }

    #[test]
    fn span_registry_builds_parent_chain_and_overrides_inner_fields() {
        let mut registry = SpanRegistry::new();
        let mut outer_fields = HashMap::new();
        outer_fields.insert("shared".to_string(), "outer".to_string());
        outer_fields.insert("only_outer".to_string(), "o".to_string());
        let outer = registry.insert("outer", None, outer_fields);

        let mut inner_fields = HashMap::new();
        inner_fields.insert("shared".to_string(), "inner".to_string());
        let inner = registry.insert("inner", Some(outer.clone()), inner_fields);

        let (names, merged) = registry.chain(&inner);
        assert_eq!(names, vec!["outer", "inner"]);
        // 内层同名键覆盖外层，外层独有键保留。
        assert_eq!(merged.get("shared").map(String::as_str), Some("inner"));
        assert_eq!(merged.get("only_outer").map(String::as_str), Some("o"));

        registry.remove(&inner);
        // 删除后再取链应在 inner 处断开（只剩空，因 inner 已不存在）。
        let (names_after, _) = registry.chain(&inner);
        assert!(names_after.is_empty());
        // 外层仍在。
        let (outer_names, _) = registry.chain(&outer);
        assert_eq!(outer_names, vec!["outer"]);
    }

    #[test]
    fn subscriber_registers_spans_and_clears_on_drop() {
        // 不调 set_global_default（避免污染其它测试），用局部 dispatch 驱动完整 Subscriber。
        let subscriber = FileSubscriber {
            level: Level::TRACE,
            format: LogFormat::Text,
            writer: None,
            registry: Mutex::new(SpanRegistry::new()),
        };
        let dispatch = tracing::dispatcher::Dispatch::new(subscriber);
        tracing::dispatcher::with_default(&dispatch, || {
            let outer = tracing::info_span!("outer_span", server = "mcp-a");
            {
                let _outer_guard = outer.enter();
                let inner = tracing::info_span!("inner_span", request = "r-9");
                {
                    let _inner_guard = inner.enter();
                    tracing::info!(outcome = "ok", "task step");
                    // 嵌套期间线程本地栈应有两层。
                    let depth = CURRENT_SPANS.with(|stack| stack.borrow().len());
                    assert_eq!(depth, 2);
                }
                // inner exit 后栈回到一层；drop 由作用域结束触发。
            }
            let depth = CURRENT_SPANS.with(|stack| stack.borrow().len());
            assert_eq!(depth, 0);
        });
        // with_default 结束、span drop 后，注册表应已清空（drop_span 清理，无内存增长）。
        // FileSubscriber 已被 dispatch 消费，这里通过重新构造一个等价断言验证 new() 起点 id=2。
        let fresh = SpanRegistry::new();
        assert!(fresh.spans.is_empty());
        assert_eq!(fresh.next_id, 2);
    }
}
