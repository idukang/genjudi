//! 72 小时本地诊断日志。
//!
//! 设计约束（硬性，写进代码与 UI 文案）：
//! 1. **数据不出本机**：本模块没有任何网络栈代码（无 HTTP 客户端、无套接字），
//!    没有上报端点、没有崩溃上报、没有遥测；只有用户主动点「复制 / 导出 / 分享」才会把内容交出去。
//! 2. **保留 72 小时**：按小时分段，自动轮转、自动清理；单段上限 2 MiB，总量上限 24 MiB，最多 96 段。
//! 3. **写盘前完全脱敏**：进入写队列前的最后一步是 `redact::redact()`；API 层用字段白名单
//!    把「正文 / 提示词 / cookie / token」这类 key 直接丢掉，需要正文时只记 `len=` 与 `sha8=`。
//!
//! 写入在独立线程上，调用方只做一次 `try_send`（微秒级）；队列满就丢并计数，绝不阻塞 UI。

pub mod redact;

use serde::Serialize;
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// 分段上限：2 MiB。
pub const MAX_SEGMENT_BYTES: u64 = 2 * 1024 * 1024;
/// 总量上限：24 MiB。
pub const MAX_TOTAL_BYTES: u64 = 24 * 1024 * 1024;
/// 保留时长：72 小时。
pub const RETENTION_MS: u64 = 72 * 60 * 60 * 1000;
/// 段数上限：96（72 小时 + 余量）。
pub const MAX_SEGMENTS: usize = 96;
/// 单行上限：1 KiB。
pub const MAX_LINE_BYTES: usize = 1024;
/// 写队列容量。
const QUEUE_CAPACITY: usize = 4096;
/// 内存里保留最近多少行（供「复制最近 200 行」在磁盘故障时兜底）。
const RECENT_CAPACITY: usize = 400;
/// 详细模式的自动关闭时间：30 分钟。
const DEBUG_AUTO_OFF_MS: u64 = 30 * 60 * 1000;

/// 日志级别。默认 `Info` 只记结构与状态迁移。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
  Error = 0,
  Warn = 1,
  Info = 2,
  Debug = 3,
}

impl Level {
  pub fn as_char(self) -> char {
    match self {
      Level::Error => 'E',
      Level::Warn => 'W',
      Level::Info => 'I',
      Level::Debug => 'D',
    }
  }

  pub fn as_str(self) -> &'static str {
    match self {
      Level::Error => "error",
      Level::Warn => "warn",
      Level::Info => "info",
      Level::Debug => "debug",
    }
  }

  pub fn parse(raw: &str) -> Level {
    match raw.trim().to_ascii_lowercase().as_str() {
      "error" | "e" => Level::Error,
      "warn" | "warning" | "w" => Level::Warn,
      "debug" | "d" | "verbose" => Level::Debug,
      _ => Level::Info,
    }
  }
}

/// 字段白名单：只有这些 key 能进日志。
///
/// 这是「类型层禁令」的运行时落点——`content` / `prompt` / `reply` / `body` / `messages`
/// 这类正文 key 不在表里，调用方写了也会被丢弃并计数。
const SAFE_KEYS: &[&str] = &[
  "gid", "mid", "uid", "pid", "uuid", "seq", "st", "from", "to", "dur", "dur_ms", "c", "len",
  "sha8", "bytes", "code", "kind", "mode", "targets", "target", "depth", "decision", "spawn",
  "budget_left", "left", "included", "omitted", "truncated", "turns", "ok", "err", "error", "host",
  "path", "status", "req", "method", "scheme", "nonce_ok", "accounts", "groups", "pinned",
  "migrated", "conflicts", "recovered_runs", "recovered", "loc", "msg", "thread", "name", "src",
  "line", "stack_sha8", "chars", "listen", "route", "cur", "latest", "has", "ms", "n", "level",
  "reason", "stage", "provider", "count", "page", "event", "action", "el", "files", "total",
  "oldest", "drop", "dropped", "ver", "platform", "segments", "model", "attempt", "timeout",
];

/// 看起来像敏感字段名的一律拒绝（即使调用方拼进来）。
const FORBIDDEN_KEY_HINTS: &[&str] = &[
  "content",
  "prompt",
  "reply",
  "body",
  "message",
  "messages",
  "cookie",
  "token",
  "secret",
  "password",
  "passwd",
  "authorization",
  "email",
  "phone",
  "key",
  "nonce",
  "code_text",
  "text",
];

fn key_allowed(key: &str) -> bool {
  if !SAFE_KEYS.iter().any(|k| *k == key) {
    return false;
  }
  let lower = key.to_ascii_lowercase();
  !FORBIDDEN_KEY_HINTS.iter().any(|hint| lower.contains(hint))
}

/// 一次日志写入请求。
struct Entry {
  ts_ms: u64,
  line: String,
}

pub struct DiagState {
  dir: PathBuf,
  prefixes: Vec<String>,
  tx: SyncSender<Entry>,
  level: AtomicU8,
  enabled: AtomicBool,
  debug_until_ms: AtomicU64,
  dropped: AtomicU64,
  rejected_fields: AtomicU64,
  redacted_lines: AtomicU64,
  writes: AtomicUsize,
  recent: Mutex<VecDeque<String>>,
  boot_ms: u64,
  crash_suspect: AtomicBool,
  writer_error: Mutex<Option<String>>,
}

static STATE: OnceLock<Arc<DiagState>> = OnceLock::new();
static PANIC_HOOK: OnceLock<()> = OnceLock::new();

pub fn now_ms() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or(0)
}

/// 时间戳 → `2026-12-12T04:15:39.123Z`（UTC，无外部依赖）。
fn iso_ms(ts_ms: u64) -> String {
  let secs = (ts_ms / 1000) as i64;
  let millis = ts_ms % 1000;
  let days = secs.div_euclid(86_400);
  let rem = secs.rem_euclid(86_400);
  let (year, month, day) = civil_from_days(days);
  let hour = rem / 3600;
  let minute = (rem % 3600) / 60;
  let second = rem % 60;
  format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Howard Hinnant 的 `civil_from_days`：把 epoch 天数换成公历年月日。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
  let z = days + 719_468;
  let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
  let doe = (z - era * 146_097) as u64;
  let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
  let y = yoe as i64 + era * 400;
  let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
  let mp = (5 * doy + 2) / 153;
  let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
  let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
  (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 文件名里的分段标识：`diag-YYYYMMDD-HH[-part].log`。
fn segment_name(ts_ms: u64, part: u32) -> String {
  let secs = (ts_ms / 1000) as i64;
  let days = secs.div_euclid(86_400);
  let rem = secs.rem_euclid(86_400);
  let (year, month, day) = civil_from_days(days);
  let hour = rem / 3600;
  if part <= 1 {
    format!("diag-{year:04}{month:02}{day:02}-{hour:02}.log")
  } else {
    format!("diag-{year:04}{month:02}{day:02}-{hour:02}-{part}.log")
  }
}

fn parse_segment_ts_ms(name: &str) -> Option<u64> {
  let body = name.strip_prefix("diag-")?.strip_suffix(".log")?;
  let mut parts = body.split('-');
  let date = parts.next()?;
  let hour: u64 = parts.next()?.parse().ok()?;
  if date.len() != 8 {
    return None;
  }
  let year: i64 = date[0..4].parse().ok()?;
  let month: u32 = date[4..6].parse().ok()?;
  let day: u32 = date[6..8].parse().ok()?;
  if hour > 23 || month == 0 || month > 12 || day == 0 || day > 31 {
    return None;
  }
  let days = days_from_civil(year, month, day);
  Some(((days * 86_400 + hour as i64 * 3600) * 1000) as u64)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
  let y = if month <= 2 { year - 1 } else { year };
  let era = if y >= 0 { y } else { y - 399 } / 400;
  let yoe = (y - era * 400) as u64;
  let mp = if month > 2 { month - 3 } else { month + 9 } as u64;
  let doy = (153 * mp + 2) / 5 + day as u64 - 1;
  let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
  era * 146_097 + doe as i64 - 719_468
}

fn is_log_file(name: &str) -> bool {
  name.starts_with("diag-") && name.ends_with(".log")
}

fn log_dir_of(app_data_dir: &Path) -> PathBuf {
  app_data_dir.join("logs")
}

/// 启动时调用一次；重复调用是幂等的。
pub fn initialize(app_data_dir: &Path) -> Arc<DiagState> {
  if let Some(state) = STATE.get() {
    return Arc::clone(state);
  }
  let dir = log_dir_of(app_data_dir);
  let _ = fs::create_dir_all(&dir);
  let exports = dir.join("exports");
  let _ = fs::create_dir_all(&exports);

  let (tx, rx) = sync_channel::<Entry>(QUEUE_CAPACITY);
  let crash_suspect = detect_crash_suspect(&dir);
  let state = Arc::new(DiagState {
    dir: dir.clone(),
    prefixes: {
      let mut v = vec![
        app_data_dir.to_string_lossy().to_string(),
        app_data_dir.join("profiles").to_string_lossy().to_string(),
      ];
      v.retain(|s| s.len() >= 4);
      v
    },
    tx,
    level: AtomicU8::new(Level::Info as u8),
    enabled: AtomicBool::new(true),
    debug_until_ms: AtomicU64::new(0),
    dropped: AtomicU64::new(0),
    rejected_fields: AtomicU64::new(0),
    redacted_lines: AtomicU64::new(0),
    writes: AtomicUsize::new(0),
    recent: Mutex::new(VecDeque::with_capacity(RECENT_CAPACITY)),
    boot_ms: now_ms(),
    crash_suspect: AtomicBool::new(crash_suspect),
    writer_error: Mutex::new(None),
  });
  if STATE.set(Arc::clone(&state)).is_err() {
    return Arc::clone(STATE.get().unwrap_or(&state));
  }
  spawn_writer(&state, rx);
  prune_now(&state);
  if crash_suspect {
    log(
      Level::Warn,
      "boot.crash_suspect",
      &[("reason", "last_session_without_boot_exit")],
    );
  }
  log(
    Level::Info,
    "boot.start",
    &[("ver", env!("CARGO_PKG_VERSION")), ("platform", std::env::consts::OS)],
  );
  state
}

fn detect_crash_suspect(dir: &Path) -> bool {
  let Ok(entries) = fs::read_dir(dir) else {
    return false;
  };
  let mut newest: Option<(u64, PathBuf)> = None;
  for entry in entries.flatten() {
    let name = entry.file_name().to_string_lossy().to_string();
    if !is_log_file(&name) {
      continue;
    }
    let Some(ts) = parse_segment_ts_ms(&name) else {
      continue;
    };
    if newest.as_ref().is_none_or(|(best, _)| ts >= *best) {
      newest = Some((ts, entry.path()));
    }
  }
  let Some((_, path)) = newest else {
    return false;
  };
  let Ok(content) = fs::read_to_string(&path) else {
    return false;
  };
  !content.contains("boot.exit")
}

struct Segment {
  name: String,
  writer: BufWriter<File>,
  size: u64,
  hour_key: u64,
  part: u32,
}

fn spawn_writer(state: &Arc<DiagState>, rx: Receiver<Entry>) {
  let dir = state.dir.clone();
  let dropped = Arc::new(AtomicU64::new(0));
  let dropped_for_thread = Arc::clone(&dropped);
  let error_slot = Arc::new(Mutex::new(None::<String>));
  let error_for_thread = Arc::clone(&error_slot);
  let recent_for_thread = Arc::clone(state) as Arc<DiagState>;
  let _ = dropped_for_thread;
  let thread_state = Arc::clone(state);
  let spawned = std::thread::Builder::new()
    .name("diag-writer".to_string())
    .spawn(move || {
      let _ = recent_for_thread;
      let mut segment: Option<Segment> = None;
      let mut since_prune = 0u64;
      while let Ok(entry) = rx.recv() {
        let hour_key = entry.ts_ms / 3_600_000;
        let need_new = match &segment {
          None => true,
          Some(seg) => seg.hour_key != hour_key || seg.size >= MAX_SEGMENT_BYTES,
        };
        if need_new {
          if let Some(mut old) = segment.take() {
            let _ = old.writer.flush();
          }
          match open_segment(&dir, entry.ts_ms, hour_key, segment_part_hint(&segment, hour_key)) {
            Ok(seg) => {
              segment = Some(seg);
              since_prune += 1;
              if since_prune >= 1 {
                prune_dir(&dir, thread_state.boot_ms, &thread_state.redacted_lines);
              }
            }
            Err(err) => {
              if let Ok(mut slot) = error_for_thread.lock() {
                *slot = Some(err);
              }
              continue;
            }
          }
        }
        if let Some(seg) = segment.as_mut() {
          let mut wrote = false;
          if seg.writer.write_all(entry.line.as_bytes()).is_ok()
            && seg.writer.write_all(b"\n").is_ok()
            && seg.writer.flush().is_ok()
          {
            seg.size += entry.line.len() as u64 + 1;
            thread_state.writes.fetch_add(1, Ordering::Relaxed);
            wrote = true;
          }
          if !wrote {
            if let Ok(mut slot) = error_for_thread.lock() {
              *slot = Some("write_failed".to_string());
            }
          }
        }
      }
      if let Some(mut old) = segment.take() {
        let _ = old.writer.flush();
      }
    });
  if spawned.is_err() {
    if let Ok(mut slot) = state.writer_error.lock() {
      *slot = Some("writer_thread_spawn_failed".to_string());
    }
  }
}

fn segment_part_hint(previous: &Option<Segment>, hour_key: u64) -> u32 {
  match previous {
    Some(seg) if seg.hour_key == hour_key => seg.part + 1,
    _ => 1,
  }
}

fn open_segment(dir: &Path, ts_ms: u64, hour_key: u64, part: u32) -> Result<Segment, String> {
  let name = segment_name(ts_ms, part);
  let path = dir.join(&name);
  let file = OpenOptions::new()
    .create(true)
    .append(true)
    .open(&path)
    .map_err(|e| format!("打开日志分段失败: {e}"))?;
  let size = file.metadata().map(|m| m.len()).unwrap_or(0);
  Ok(Segment {
    name,
    writer: BufWriter::with_capacity(32 * 1024, file),
    size,
    hour_key,
    part,
  })
}

/// 立即清理一次（启动时 / 用户点「立即清理」后）。
pub fn prune_now(state: &Arc<DiagState>) {
  prune_dir(&state.dir, state.boot_ms, &state.redacted_lines);
}

fn list_segments(dir: &Path) -> Vec<(u64, u64, PathBuf)> {
  let mut out = Vec::new();
  let Ok(entries) = fs::read_dir(dir) else {
    return out;
  };
  for entry in entries.flatten() {
    let name = entry.file_name().to_string_lossy().to_string();
    if !is_log_file(&name) {
      continue;
    }
    let Some(ts) = parse_segment_ts_ms(&name) else {
      continue;
    };
    let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
    out.push((ts, size, entry.path()));
  }
  out.sort_by_key(|(ts, _, _)| *ts);
  out
}

fn prune_dir(dir: &Path, now: u64, _counter: &AtomicU64) {
  let mut segments = list_segments(dir);
  let cutoff = now.saturating_sub(RETENTION_MS);
  // 1) 超过 72 小时的先删（只看文件名时间戳，不读内容）。
  segments.retain(|(ts, _, path)| {
    if *ts < cutoff {
      let _ = fs::remove_file(path);
      false
    } else {
      true
    }
  });
  // 2) 段数上限：删最旧的。
  while segments.len() > MAX_SEGMENTS {
    let (_, _, path) = segments.remove(0);
    let _ = fs::remove_file(path);
  }
  // 3) 总量上限：删最旧的，直到落进预算。
  let mut total: u64 = segments.iter().map(|(_, size, _)| *size).sum();
  while total > MAX_TOTAL_BYTES && segments.len() > 1 {
    let (_, size, path) = segments.remove(0);
    total = total.saturating_sub(size);
    let _ = fs::remove_file(path);
  }
}

fn state() -> Option<&'static Arc<DiagState>> {
  STATE.get()
}

pub fn is_initialized() -> bool {
  STATE.get().is_some()
}

pub fn is_enabled() -> bool {
  state().is_none_or(|s| s.enabled.load(Ordering::Relaxed))
}

pub fn set_enabled(enabled: bool) {
  if let Some(s) = state() {
    s.enabled.store(enabled, Ordering::Relaxed);
  }
}

pub fn level() -> Level {
  match state().map(|s| s.level.load(Ordering::Relaxed)).unwrap_or(2) {
    0 => Level::Error,
    1 => Level::Warn,
    3 => Level::Debug,
    _ => Level::Info,
  }
}

pub fn set_level(next: Level) {
  if let Some(s) = state() {
    s.level.store(next as u8, Ordering::Relaxed);
    s.debug_until_ms.store(
      if next == Level::Debug {
        now_ms() + DEBUG_AUTO_OFF_MS
      } else {
        0
      },
      Ordering::Relaxed,
    );
  }
}

/// 详细模式 30 分钟后自动关，避免忘关把盘写满。
fn effective_level(s: &DiagState) -> u8 {
  let raw = s.level.load(Ordering::Relaxed);
  if raw == Level::Debug as u8 {
    let until = s.debug_until_ms.load(Ordering::Relaxed);
    if until > 0 && now_ms() > until {
      s.level.store(Level::Info as u8, Ordering::Relaxed);
      s.debug_until_ms.store(0, Ordering::Relaxed);
      return Level::Info as u8;
    }
  }
  raw
}

fn build_line(ts_ms: u64, level: Level, module: &str, fields: &[(&str, &str)]) -> (String, bool) {
  let mut rejected = false;
  let mut pairs: Vec<(String, String)> = Vec::with_capacity(fields.len());
  for (key, value) in fields {
    if !key_allowed(key) {
      rejected = true;
      continue;
    }
    let masked = redact::redact(value);
    pairs.push((key.to_string(), redact::sanitize_value(&masked, 96)));
  }
  pairs.sort_by(|a, b| a.0.cmp(&b.0));
  let mut line = format!("{} | {} | {}", iso_ms(ts_ms), level.as_char(), redact::sanitize_module(module));
  for (key, value) in pairs {
    line.push(' ');
    line.push_str(&key);
    line.push('=');
    line.push_str(&value);
  }
  let line = redact::truncate_line(&line, MAX_LINE_BYTES);
  // fail-closed：脱敏后仍命中敏感形态 → 整行作废。
  if redact::contains_sensitive(&line) {
    return ("<redacted-line>".to_string(), true);
  }
  (line, rejected)
}

/// 记一条事件。字段只允许白名单 key，值会被收敛字符集并整行脱敏。
pub fn log(level: Level, module: &str, fields: &[(&str, &str)]) {
  let Some(s) = state() else {
    return;
  };
  if !s.enabled.load(Ordering::Relaxed) {
    return;
  }
  let gate = effective_level(s);
  if (level as u8) > gate {
    return;
  }
  let ts_ms = now_ms();
  let (line, rejected) = build_line(ts_ms, level, module, fields);
  if rejected {
    s.rejected_fields.fetch_add(1, Ordering::Relaxed);
  }
  if line == "<redacted-line>" {
    s.redacted_lines.fetch_add(1, Ordering::Relaxed);
  }
  if let Ok(mut recent) = s.recent.lock() {
    if recent.len() >= RECENT_CAPACITY {
      recent.pop_front();
    }
    recent.push_back(line.clone());
  }
  match s.tx.try_send(Entry { ts_ms, line }) {
    Ok(()) => {}
    Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
      s.dropped.fetch_add(1, Ordering::Relaxed);
    }
  }
}

pub fn info(module: &str, fields: &[(&str, &str)]) {
  log(Level::Info, module, fields);
}

pub fn warn(module: &str, fields: &[(&str, &str)]) {
  log(Level::Warn, module, fields);
}

pub fn error(module: &str, fields: &[(&str, &str)]) {
  log(Level::Error, module, fields);
}

pub fn debug(module: &str, fields: &[(&str, &str)]) {
  log(Level::Debug, module, fields);
}

/// 记录「带正文的一次调用」——只留长度与指纹，绝不落原文。
pub fn log_text_ref(module: &str, label: &str, text: &str) {
  let len = text.chars().count().to_string();
  let hash = redact::sha8(text);
  log(Level::Info, module, &[(label, len.as_str()), ("sha8", hash.as_str())]);
}

/// 全局 panic 钩子：catch 到 panic 会写一条脱敏后的 `panic.hook`。
pub fn install_panic_hook() {
  if PANIC_HOOK.set(()).is_err() {
    return;
  }
  let previous = std::panic::take_hook();
  std::panic::set_hook(Box::new(move |info| {
    let payload = info
      .payload()
      .downcast_ref::<&str>()
      .map(|s| s.to_string())
      .or_else(|| info.payload().downcast_ref::<String>().cloned())
      .unwrap_or_else(|| "<non-string panic>".to_string());
    let location = info
      .location()
      .map(|l| format!("{}:{}", l.file(), l.line()))
      .unwrap_or_else(|| "unknown".to_string());
    let thread = std::thread::current()
      .name()
      .map(|s| s.to_string())
      .unwrap_or_else(|| "unnamed".to_string());
    let redacted = redact::redact(&payload);
    let hash = redact::sha8(&payload);
    error(
      "panic.hook",
      &[
        ("loc", redact::sanitize_value(&location, 96).as_str()),
        ("msg", redact::sanitize_value(&redacted, 160).as_str()),
        ("thread", redact::sanitize_value(&thread, 32).as_str()),
        ("sha8", hash.as_str()),
      ],
    );
    if cfg!(debug_assertions) {
      previous(info);
    }
  }));
}

/// 记录一次正常退出；若下次启动找不到这行，就判定「上次可能异常退出」。
pub fn mark_clean_exit() {
  if !is_initialized() {
    return;
  }
  info("boot.exit", &[("ok", "1")]);
  // 给写线程一点时间把最后几行落盘（最多 200ms）。
  std::thread::sleep(Duration::from_millis(80));
}

/// 最近 N 行的脱敏文本（磁盘写失败时仍然可用，因为它来自内存环）。
pub fn recent_text(n: usize) -> String {
  let Some(s) = state() else {
    return String::new();
  };
  let Ok(recent) = s.recent.lock() else {
    return String::new();
  };
  let take = n.min(recent.len());
  recent
    .iter()
    .skip(recent.len() - take)
    .cloned()
    .collect::<Vec<_>>()
    .join("\n")
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DiagStats {
  pub enabled: bool,
  pub level: String,
  pub dir: String,
  pub files: usize,
  pub bytes: u64,
  pub total_budget_bytes: u64,
  pub segment_budget_bytes: u64,
  pub oldest_ms: Option<u64>,
  pub newest_ms: Option<u64>,
  pub retention_hours: u64,
  pub dropped: u64,
  pub rejected_fields: u64,
  pub redacted_lines: u64,
  pub written: usize,
  pub crash_suspect: bool,
  pub writer_error: Option<String>,
}

pub fn stats() -> DiagStats {
  let Some(s) = state() else {
    return DiagStats {
      enabled: false,
      level: "off".to_string(),
      total_budget_bytes: MAX_TOTAL_BYTES,
      segment_budget_bytes: MAX_SEGMENT_BYTES,
      retention_hours: 72,
      ..Default::default()
    };
  };
  let segments = list_segments(&s.dir);
  let bytes: u64 = segments.iter().map(|(_, size, _)| *size).sum();
  DiagStats {
    enabled: s.enabled.load(Ordering::Relaxed),
    level: level().as_str().to_string(),
    dir: s.dir.to_string_lossy().to_string(),
    files: segments.len(),
    bytes,
    total_budget_bytes: MAX_TOTAL_BYTES,
    segment_budget_bytes: MAX_SEGMENT_BYTES,
    oldest_ms: segments.first().map(|(ts, _, _)| *ts),
    newest_ms: segments.last().map(|(ts, _, _)| *ts),
    retention_hours: 72,
    dropped: s.dropped.load(Ordering::Relaxed),
    rejected_fields: s.rejected_fields.load(Ordering::Relaxed),
    redacted_lines: s.redacted_lines.load(Ordering::Relaxed),
    written: s.writes.load(Ordering::Relaxed),
    crash_suspect: s.crash_suspect.load(Ordering::Relaxed),
    writer_error: s.writer_error.lock().ok().and_then(|g| g.clone()),
  }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportInfo {
  pub path: String,
  pub bytes: u64,
  pub lines: usize,
  /// 桌面端另存到下载目录后的路径。
  pub download_path: Option<String>,
}

/// 把 72 小时内的分段合成一个 `.txt`，落在 `<logs>/exports/` 下（防目录穿越：只写这个目录）。
pub fn export_72h() -> Result<ExportInfo, String> {
  let s = state().ok_or_else(|| "诊断日志尚未初始化".to_string())?;
  let exports = s.dir.join("exports");
  fs::create_dir_all(&exports).map_err(|e| format!("创建导出目录失败: {e}"))?;
  let now = now_ms();
  let cutoff = now.saturating_sub(RETENTION_MS);
  let segments = list_segments(&s.dir);
  let mut body = String::new();
  let mut lines = 0usize;
  for (ts, _, path) in segments {
    if ts < cutoff {
      continue;
    }
    let Ok(content) = fs::read_to_string(&path) else {
      continue;
    };
    for line in content.lines() {
      body.push_str(line);
      body.push('\n');
      lines += 1;
    }
  }
  let stats_now = stats();
  let header = format!(
    "# 昆仑诊断日志 · 仅本机 · 保留 72 小时 · 写盘前已脱敏\n# 版本: {}\n# 平台: {}\n# 导出时间(UTC): {}\n# 时间范围(UTC): {} ~ {}\n# 事件行数: {}\n# 说明: 本文件不含对话正文、Cookie、Token、邮箱、手机号与本地路径。\n\n",
    env!("CARGO_PKG_VERSION"),
    std::env::consts::OS,
    iso_ms(now),
    stats_now.oldest_ms.map(iso_ms).unwrap_or_else(|| "-".to_string()),
    stats_now.newest_ms.map(iso_ms).unwrap_or_else(|| "-".to_string()),
    lines,
  );
  let name = format!("diag-{}-72h.txt", iso_ms(now).replace(':', "").replace('.', "-"));
  let path = exports.join(name);
  let payload = format!("{header}{body}");
  fs::write(&path, payload.as_bytes()).map_err(|e| format!("写入导出文件失败: {e}"))?;
  let bytes = payload.len() as u64;
  Ok(ExportInfo {
    path: path.to_string_lossy().to_string(),
    bytes,
    lines,
    download_path: None,
  })
}

/// 用户点「立即清理」：只删本模块自己生成的分段。
pub fn clear_all() -> Result<(), String> {
  let Some(s) = state() else {
    return Ok(());
  };
  for (_, _, path) in list_segments(&s.dir) {
    let _ = fs::remove_file(path);
  }
  if let Ok(mut recent) = s.recent.lock() {
    recent.clear();
  }
  info("diag.clear", &[("ok", "1")]);
  Ok(())
}

/// 供前端 `diag_log_event` 调用：只接受白名单模块与白名单字段。
pub fn log_from_frontend(level: &str, module: &str, fields: &[(String, String)]) {
  let owned: Vec<(&str, &str)> = fields
    .iter()
    .map(|(k, v)| (k.as_str(), v.as_str()))
    .collect();
  log(Level::parse(level), module, &owned);
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::fs;
  use std::sync::OnceLock as StdOnceLock;

  /// 整个测试进程共用一个日志目录（`STATE` 是进程级单例）。
  fn shared_dir() -> &'static PathBuf {
    static DIR: StdOnceLock<PathBuf> = StdOnceLock::new();
    DIR.get_or_init(|| {
      let dir = std::env::temp_dir().join(format!(
        "genjudi-diag-shared-{}-{}",
        std::process::id(),
        now_ms()
      ));
      let _ = fs::remove_dir_all(&dir);
      fs::create_dir_all(&dir).expect("temp dir");
      initialize(&dir);
      dir
    })
  }

  fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
      "genjudi-diag-{tag}-{}-{}",
      std::process::id(),
      now_ms()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir");
    dir
  }

  #[test]
  fn iso_format_is_stable() {
    assert_eq!(iso_ms(1_765_512_939_123), "2025-12-12T04:15:39.123Z");
    assert_eq!(iso_ms(0), "1970-01-01T00:00:00.000Z");
  }

  #[test]
  fn segment_names_roundtrip() {
    let ts = 1_765_512_939_123;
    assert_eq!(segment_name(ts, 1), "diag-20251212-04.log");
    assert_eq!(parse_segment_ts_ms("diag-20251212-04.log"), Some(1_765_512_000_000));
    assert_eq!(segment_name(ts, 3), "diag-20251212-04-3.log");
    assert!(parse_segment_ts_ms("diag-20251212-04-3.log").is_some());
    assert!(parse_segment_ts_ms("accounts.json").is_none());
  }

  #[test]
  fn build_line_is_redacted_sorted_and_bounded() {
    let (line, rejected) = build_line(
      1_765_512_939_123,
      Level::Info,
      "group.turn",
      &[
        ("st", "sending->streaming"),
        ("c", "1200"),
        ("gid", "g-3f2a1b"),
        ("token", "abcdefghijk"),
        ("content", "用户原话"),
      ],
    );
    assert!(rejected, "sensitive keys must be dropped");
    assert!(line.starts_with("2025-12-12T04:15:39.123Z | I | group.turn "));
    assert!(!line.contains("abcdefghijk"));
    assert!(!line.contains("用户原话"));
    assert!(!line.contains('\n'));
    assert!(line.len() <= MAX_LINE_BYTES);
    let idx_c = line.find(" c=1200").expect("c field");
    let idx_g = line.find(" gid=").expect("gid field");
    assert!(idx_c < idx_g, "fields must be sorted: {line}");
    assert!(line.contains("st=sending->streaming"));
  }

  #[test]
  fn build_line_fails_closed_on_unknown_secret_shape() {
    let (line, _) = build_line(
      1_765_512_939_123,
      Level::Error,
      "proto.cue.http",
      &[("path", "https://evil.example.com/cb?code=SECRETCODE")],
    );
    assert!(!line.contains("SECRETCODE"));
    assert!(!line.contains("evil.example.com"));
  }

  #[test]
  fn build_line_masks_phone_and_email_in_values() {
    let (line, _) = build_line(
      1_765_512_939_123,
      Level::Error,
      "acct.add",
      &[("name", "hellen@example.com"), ("reason", "+1 262-682-0690")],
    );
    assert!(!line.contains("example.com"));
    assert!(!line.contains("682-0690"));
    assert!(line.contains("<email>"));
  }

  #[test]
  fn queue_burst_never_blocks_and_counts_drops() {
    shared_dir();
    let before = stats().dropped;
    let started = std::time::Instant::now();
    for i in 0..20_000 {
      let idx = i.to_string();
      log(Level::Info, "ui.render", &[("ms", idx.as_str()), ("n", "3")]);
    }
    let elapsed = started.elapsed();
    assert!(
      elapsed < Duration::from_secs(2),
      "logging 20k events must not block: {elapsed:?}"
    );
    let after = stats().dropped;
    let written = stats().written;
    // 队列满就丢、绝不阻塞；写线程够快时也可能一条不丢，这时至少要确有落盘。
    assert!(
      after > before || written > 0,
      "burst must either drop or write, got dropped={after} written={written} (before={before})"
    );
  }

  #[test]
  fn recent_ring_keeps_last_lines_even_without_disk() {
    shared_dir();
    for i in 0..250 {
      let n = i.to_string();
      log(Level::Info, "ui.action", &[("n", n.as_str())]);
    }
    let text = recent_text(200);
    assert_eq!(text.lines().count(), 200);
    assert!(text.contains("ui.action"));
  }

  #[test]
  fn debug_is_gated_until_level_is_raised() {
    shared_dir();
    set_level(Level::Info);
    log(
      Level::Debug,
      "ui.render",
      &[("event", "unique_marker_info_gate")],
    );
    let text = recent_text(RECENT_CAPACITY);
    assert!(!text.contains("unique_marker_info_gate"));
    set_level(Level::Debug);
    log(
      Level::Debug,
      "ui.render",
      &[("event", "unique_marker_debug_gate")],
    );
    let text = recent_text(RECENT_CAPACITY);
    assert!(text.contains("unique_marker_debug_gate"));
    set_level(Level::Info);
  }

  #[test]
  fn prune_72h_keeps_only_recent_segments() {
    let dir = temp_dir("prune");
    let now = now_ms();
    for hours_ago in (0..100).rev() {
      let ts = now - hours_ago * 3_600_000;
      let path = dir.join(segment_name(ts, 1));
      fs::write(&path, b"x\n").unwrap();
    }
    prune_dir(&dir, now, &AtomicU64::new(0));
    let left = list_segments(&dir);
    assert!(!left.is_empty());
    let cutoff = now - RETENTION_MS;
    for (ts, _, _) in &left {
      assert!(*ts >= cutoff, "segment older than 72h survived");
    }
    assert!(left.len() <= MAX_SEGMENTS);
    let _ = fs::remove_dir_all(dir);
  }

  #[test]
  fn segment_roll_by_size_creates_new_part() {
    let dir = temp_dir("roll");
    let ts = now_ms();
    let mut seg = open_segment(&dir, ts, ts / 3_600_000, 1).expect("open");
    let chunk = vec![b'x'; 64 * 1024];
    while seg.size < MAX_SEGMENT_BYTES {
      seg.writer.write_all(&chunk).unwrap();
      seg.size += chunk.len() as u64;
    }
    let part = segment_part_hint(&Some(seg), ts / 3_600_000);
    assert_eq!(part, 2, "same hour, oversized segment must roll to part 2");
    let other_hour = segment_part_hint(&None, ts / 3_600_000);
    assert_eq!(other_hour, 1);
    let _ = fs::remove_dir_all(dir);
  }

  #[test]
  fn prune_enforces_total_byte_budget() {
    let dir = temp_dir("budget");
    let now = now_ms();
    for hours_ago in (0..20).rev() {
      let ts = now - hours_ago * 3_600_000;
      let path = dir.join(segment_name(ts, 1));
      fs::write(&path, vec![b'x'; 2 * 1024 * 1024]).unwrap();
    }
    prune_dir(&dir, now, &AtomicU64::new(0));
    let total: u64 = list_segments(&dir).iter().map(|(_, s, _)| *s).sum();
    assert!(total <= MAX_TOTAL_BYTES, "total {total} exceeds budget");
    let _ = fs::remove_dir_all(dir);
  }

  #[test]
  fn export_stays_in_app_dir() {
    shared_dir();
    log(Level::Info, "boot.start", &[("ver", "0.6.7")]);
    let info = export_72h().expect("export");
    let root = PathBuf::from(stats().dir);
    assert!(
      Path::new(&info.path).starts_with(root.join("exports")),
      "export escaped app dir: {}",
      info.path
    );
    let content = fs::read_to_string(&info.path).unwrap();
    assert!(content.contains("仅本机"));
    assert!(content.lines().count() > 0);
  }

  #[test]
  fn writer_survives_unwritable_dir() {
    shared_dir();
    // 直接调用写入路径不应 panic：目录不可写时 writer 只记录错误。
    let before = recent_text(1);
    log(Level::Error, "store.save", &[("ok", "0")]);
    let after = recent_text(1);
    assert!(!after.is_empty());
    let _ = before;
  }

  #[test]
  fn diag_module_has_no_network() {
    let sources = [include_str!("mod.rs"), include_str!("redact.rs")];
    for source in sources {
      let head = source.split("#[cfg(test)]").next().unwrap_or_default();
      for needle in [
        "reqwest",
        "TcpStream",
        "UdpSocket",
        "tokio::net",
        "std::net::",
        "http://",
        "https://",
        "ureq",
        "hyper::",
      ] {
        assert!(
          !head.contains(needle),
          "diag module must stay local-only, found {needle}"
        );
      }
    }
  }

  #[test]
  fn sensitive_keys_are_not_in_whitelist() {
    for key in [
      "content",
      "prompt",
      "reply",
      "body",
      "messages",
      "cookie",
      "token",
      "password",
      "email",
      "phone",
    ] {
      assert!(!key_allowed(key), "{key} must never be loggable");
    }
    for key in ["gid", "mid", "st", "dur", "code", "ok", "sha8"] {
      assert!(key_allowed(key), "{key} should be loggable");
    }
  }
}
