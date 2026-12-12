//! 有界日志缓冲、序号和文件轮转。UI 订阅事件，重连按序号补齐。
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{self, BufRead, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};
use tokio::sync::broadcast;

const LOG_CACHE_LIMIT: usize = 1000;
pub(crate) const DEFAULT_AGENT_LOGS_LIMIT: usize = 30;
pub(crate) const MAX_AGENT_LOGS_LIMIT: usize = 50;
pub(crate) const MAX_AGENT_LOGS_BYTES: usize = 32 * 1024;
const MAX_DIAGNOSTIC_PATH_CHARS: usize = 240;
const MAX_DIAGNOSTIC_MESSAGE_CHARS: usize = 320;
pub(crate) const MAX_AUDIT_ERROR_CHARS: usize = 160;
const MAX_AUDIT_PATH_CHARS: usize = 4096;
const MAX_AUDIT_SHORT_FIELD_CHARS: usize = 256;
const MAX_RUNTIME_MESSAGE_CHARS: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeLogCategory {
    Tunnel,
    Index,
    Health,
    Service,
    Internal,
}

impl RuntimeLogCategory {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Tunnel => "tunnel",
            Self::Index => "index",
            Self::Health => "health",
            Self::Service => "service",
            Self::Internal => "internal",
        }
    }

    pub(crate) fn is_agent_visible(raw: &str) -> bool {
        matches!(raw, "tunnel" | "index" | "health" | "service")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AgentLogKind {
    All,
    Audit,
    Runtime,
}

impl AgentLogKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Audit => "audit",
            Self::Runtime => "runtime",
        }
    }
}

// Bound allocations for oversized files, unusually long lines and very short rows.
const MAX_EXPORT_ROWS_PER_KIND: usize = 200_000;
const MAX_EXPORT_TOTAL_BYTES: usize = 48 * 1024 * 1024;
const MAX_EXPORT_LINE_BYTES: usize = 128 * 1024;
const MAX_HISTORY_BYTES: u64 = 16 * 1024 * 1024;

fn history_tail(file: std::fs::File) -> io::Result<(Vec<u8>, bool)> {
    history_tail_bounded(file, MAX_HISTORY_BYTES)
}

fn history_tail_bounded(mut file: std::fs::File, max_bytes: u64) -> io::Result<(Vec<u8>, bool)> {
    const CHUNK: u64 = 16 * 1024;
    // Cap startup history reads so an existing or crafted log file containing
    // tens of megabytes without newlines cannot inflate startup memory.
    let mut position = file.metadata()?.len();
    let mut chunks = Vec::new();
    let mut breaks = 0;
    let mut read_bytes = 0u64;
    while position > 0 && breaks <= LOG_CACHE_LIMIT && read_bytes < max_bytes {
        let length = position.min(CHUNK).min(max_bytes - read_bytes);
        position -= length;
        let mut bytes = vec![0; length as usize];
        file.seek(SeekFrom::Start(position))?;
        file.read_exact(&mut bytes)?;
        breaks += bytes.iter().filter(|&&b| b == b'\n').count();
        read_bytes += length;
        chunks.push(bytes);
    }
    let hit_byte_cap = position > 0 && breaks <= LOG_CACHE_LIMIT;
    let mut bytes: Vec<_> = chunks.into_iter().rev().flatten().collect();
    if hit_byte_cap {
        // Drop the incomplete leading fragment if we stopped mid-line at the byte cap.
        if let Some(first_nl) = bytes.iter().position(|&b| b == b'\n') {
            bytes.drain(..=first_nl);
        } else {
            bytes.clear();
        }
    }
    // A trailing newline closes the last record and does not add a record.
    let end = bytes.len() - usize::from(bytes.last() == Some(&b'\n'));
    let mut truncated = position > 0;
    if let Some((start, _)) = bytes[..end]
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, byte)| **byte == b'\n')
        .nth(LOG_CACHE_LIMIT - 1)
    {
        bytes.drain(..=start);
        truncated = true;
    }
    Ok((bytes, truncated))
}

/// Truncates an over-long log field in a single UTF-8 pass, keeping a visible
/// marker with the number of dropped characters so a clamped value is never
/// mistaken for the original.
fn clamp_field(value: &str, max_chars: usize) -> std::borrow::Cow<'_, str> {
    let mut iter = value.char_indices();
    let Some((cut_byte, _)) = iter.nth(max_chars) else {
        return std::borrow::Cow::Borrowed(value);
    };
    let dropped = 1 + iter.count();
    std::borrow::Cow::Owned(format!(
        "{}...[truncated {dropped} chars]",
        &value[..cut_byte]
    ))
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditEntry {
    pub ts: String,
    pub client: String,
    pub method: String,
    pub endpoint: Option<String>,
    pub authed: bool,
    pub root: Option<String>,
    pub path: Option<String>,
    pub code: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_backend: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
pub struct LogRecord {
    pub seq: u64,
    pub kind: String,
    pub text: String,
    pub persisted: bool,
}
#[derive(Debug, Serialize)]
pub struct LogBatch {
    pub entries: Vec<LogRecord>,
    pub last_seq: u64,
    pub gap: bool,
    pub truncated: bool,
    pub error: Option<String>,
}
#[derive(Default)]
struct Buffer {
    seq: u64,
    cleared_seq: u64,
    truncated: bool,
    needs_separator: bool,
    entries: VecDeque<LogRecord>,
    error: Option<String>,
}
struct ClearFile {
    path: PathBuf,
    source: std::fs::File,
    original: (u64, std::time::SystemTime),
}

pub(crate) struct ClearPlan<'a> {
    log: &'a Audit,
    state: std::sync::MutexGuard<'a, Buffer>,
    dir: std::fs::File,
    files: Vec<ClearFile>,
}

impl ClearPlan<'_> {
    pub(crate) fn commit(mut self) -> Result<(), String> {
        let mut changed = false;
        let same_parent = || {
            self.log.path.parent().is_some_and(|path| {
                super::handle::open_directory(path)
                    .is_ok_and(|current| same_object(&current, &self.dir))
            })
        };
        let changed_error = || io::Error::other("log files changed");
        let present = |path: &Path| !matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == io::ErrorKind::NotFound);
        let refresh = |state: &mut Buffer, partial| {
            let memory = state
                .entries
                .iter()
                .filter(|r| !r.persisted)
                .cloned()
                .collect();
            self.log.rebuild_after_cleanup(state, memory, partial)
        };
        if !same_parent()
            || self.files.iter().any(|file| {
                !still_at(&file.source, &file.path)
                    || stamp(&file.source).ok() != Some(file.original)
            })
            || self
                .log
                .retained_paths()
                .any(|path| !self.files.iter().any(|file| file.path == path) && present(&path))
        {
            refresh(&mut self.state, false)?;
            return Err(clear_error(changed_error()));
        }
        for file in self.files {
            let remove = || -> io::Result<()> {
                if !same_parent()
                    || !still_at(&file.source, &file.path)
                    || stamp(&file.source)? != file.original
                {
                    return Err(changed_error());
                }
                #[cfg(test)]
                if changed && FAIL_AFTER.with(|f| f.get() == Some(1)) {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                #[cfg(unix)]
                let result = super::handle::unlink_at(&self.dir, file.path.file_name().unwrap());
                #[cfg(windows)]
                let result = super::handle::delete_on_close(&file.source);
                result.map_err(|_| io::Error::other("log removal failed"))
            };
            if let Err(e) = remove() {
                refresh(&mut self.state, changed)?;
                return Err(clear_error(e));
            }
            changed = true;
        }
        // External writers are outside the in-process append lock. Do not
        // advertise an empty cache when an unplanned file has appeared.
        if !same_parent() || self.log.retained_paths().any(|path| present(&path)) {
            refresh(&mut self.state, changed)?;
            return Err(clear_error(changed_error()));
        }
        let next = self.state.seq + 1;
        *self.state = Buffer {
            seq: next,
            cleared_seq: next,
            ..Buffer::default()
        };
        Ok(())
    }
}

fn clear_error(e: io::Error) -> String {
    crate::profile::msgf(
        "清除日志文件失败：{}",
        "Failed to clear the log file: {}",
        "ログファイルの消去に失敗しました: {}",
        "로그 파일을 지우지 못했습니다: {}",
        &[&e.kind()],
    )
}

pub struct Audit {
    path: PathBuf,
    max_bytes: u64,
    keep: u32,
    kind: String,
    state: Mutex<Buffer>,
    tx: broadcast::Sender<String>,
    events: broadcast::Sender<LogRecord>,
    secrets: RwLock<Vec<String>>,
}
impl Audit {
    pub fn new(path: PathBuf, max_bytes: u64, keep: u32) -> (Self, broadcast::Receiver<String>) {
        Self::with_kind(path, max_bytes, keep, "audit")
    }
    pub fn runtime(path: PathBuf) -> Self {
        Self::with_kind(path, 10 * 1024 * 1024, 3, "runtime").0
    }
    fn with_kind(
        path: PathBuf,
        max_bytes: u64,
        keep: u32,
        kind: &str,
    ) -> (Self, broadcast::Receiver<String>) {
        let (tx, rx) = broadcast::channel(LOG_CACHE_LIMIT);
        let (events, _) = broadcast::channel(LOG_CACHE_LIMIT);
        let mut buffer = Buffer::default();
        let history_error = || {
            crate::profile::msg(
                "读取历史日志失败",
                "Failed to read the log history",
                "ログ履歴の読み取りに失敗しました",
                "로그 기록을 읽지 못했습니다",
            )
        };
        match open_log_snapshot(&path).and_then(|(file, _)| history_tail(file)) {
            Ok((bytes, truncated)) => {
                buffer.truncated = truncated;
                buffer.needs_separator = !bytes.is_empty() && !bytes.ends_with(b"\n");
                // Cursors are local to this run and only cover retained history.
                for line in io::Cursor::new(bytes).lines() {
                    let Ok(text) = line else {
                        buffer.error = Some(history_error());
                        buffer.truncated = true;
                        break;
                    };
                    buffer.seq += 1;
                    buffer.entries.push_back(LogRecord {
                        seq: buffer.seq,
                        kind: kind.into(),
                        text,
                        persisted: true,
                    });
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => {
                buffer.error = Some(history_error());
                buffer.truncated = true;
            }
        }
        (
            Self {
                path,
                max_bytes,
                keep: keep.max(1),
                kind: kind.into(),
                state: Mutex::new(buffer),
                tx,
                events,
                secrets: RwLock::new(Vec::new()),
            },
            rx,
        )
    }
    pub fn record(&self, entry: &AuditEntry) {
        // Clamp request-controlled text before it reaches disk or the
        // in-memory cache: an unbounded `path`/`endpoint` (megabytes are
        // accepted in a request body) would otherwise rotate the whole log
        // history away and inflate the cache.
        let mut owned = entry.clone();
        fn clamp(slot: &mut Option<String>, max: usize) {
            if let Some(value) = slot.as_deref()
                && let std::borrow::Cow::Owned(clamped) = clamp_field(value, max)
            {
                *slot = Some(clamped);
            }
        }
        clamp(&mut owned.path, MAX_AUDIT_PATH_CHARS);
        clamp(&mut owned.endpoint, MAX_AUDIT_PATH_CHARS);
        clamp(&mut owned.root, MAX_AUDIT_SHORT_FIELD_CHARS);
        clamp(&mut owned.token_name, MAX_AUDIT_SHORT_FIELD_CHARS);
        clamp(&mut owned.actor, MAX_AUDIT_SHORT_FIELD_CHARS);
        clamp(&mut owned.token_id, MAX_AUDIT_SHORT_FIELD_CHARS);
        clamp(&mut owned.error, MAX_AUDIT_SHORT_FIELD_CHARS);
        if let std::borrow::Cow::Owned(clamped) =
            clamp_field(&owned.client, MAX_AUDIT_SHORT_FIELD_CHARS)
        {
            owned.client = clamped;
        }
        if let std::borrow::Cow::Owned(clamped) =
            clamp_field(&owned.method, MAX_AUDIT_SHORT_FIELD_CHARS)
        {
            owned.method = clamped;
        }
        self.append(serde_json::to_string(&owned).unwrap_or_default());
    }
    pub fn runtime_entry(&self, level: &str, message: &str) {
        let message = clamp_field(message, MAX_RUNTIME_MESSAGE_CHARS);
        self.append(
            serde_json::json!({"ts":now_iso(),"level":level,"message":message}).to_string(),
        );
    }
    pub fn runtime_event(&self, category: RuntimeLogCategory, level: &str, message: &str) {
        let message = clamp_field(message, MAX_RUNTIME_MESSAGE_CHARS);
        self.append(
            serde_json::json!({
                "ts": now_iso(),
                "level": level,
                "category": category.as_str(),
                "message": message,
            })
            .to_string(),
        );
    }
    fn append(&self, line: String) {
        let line = self.redact(&line);
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let result = self.rotate_if_needed().and_then(|_| {
            if let Some(parent) = self.path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            let mut options = std::fs::OpenOptions::new();
            options.create(true).append(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options
                    .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                    .mode(0o600);
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.custom_flags(
                    windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
                );
            }
            let mut f = options.open(&self.path)?;
            let metadata = f.metadata()?;
            if !metadata.is_file() || super::access::is_reparse(&metadata) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if state.needs_separator && metadata.len() > 0 {
                writeln!(f)?;
            }
            let written = writeln!(f, "{line}");
            state.needs_separator = written.is_err();
            written
        });
        state.error = result.as_ref().err().map(|e| {
            let label = if self.kind == "audit" {
                crate::profile::msg("审计", "Audit", "監査", "감사")
            } else {
                crate::profile::msg("运行", "Runtime", "実行", "런타임")
            };
            crate::profile::msgf(
                "{}日志写入失败：{}",
                "{} log write failed: {}",
                "{}ログの書き込みに失敗しました: {}",
                "{} 로그 쓰기에 실패했습니다: {}",
                &[&label, &e.kind()],
            )
        });
        state.seq += 1;
        let record = LogRecord {
            seq: state.seq,
            kind: self.kind.clone(),
            text: line.clone(),
            persisted: result.is_ok(),
        };
        state.entries.push_back(record.clone());
        if state.entries.len() > LOG_CACHE_LIMIT {
            state.entries.pop_front();
            state.truncated = true;
        }
        let _ = self.tx.send(line);
        let _ = self.events.send(record);
    }
    pub fn subscribe(&self) -> broadcast::Receiver<LogRecord> {
        self.events.subscribe()
    }
    pub fn protect_secret(&self, value: &str) {
        if value.is_empty() {
            return;
        }
        {
            let mut secrets = self.secrets.write().unwrap_or_else(|e| e.into_inner());
            if !secrets.iter().any(|s| s == value) {
                secrets.push(value.to_string());
            }
        }
        let mut buffer = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for record in &mut buffer.entries {
            record.text = self.redact(&record.text);
        }
    }
    pub fn error(&self) -> Option<String> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .error
            .clone()
    }
    pub(crate) fn redact_text(&self, value: &str) -> String {
        self.redact(value)
    }
    fn redact(&self, value: &str) -> String {
        let mut result = value.to_string();
        for secret in self
            .secrets
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
        {
            result = result.replace(
                secret,
                &crate::profile::msg(
                    "[已被隐藏令牌]",
                    "[token hidden]",
                    "[トークン非表示]",
                    "[토큰 숨김]",
                ),
            );
        }
        result = redact_agent_tokens(&result);
        let trimmed = result.trim();
        if trimmed.len() == 43 && trimmed.bytes().all(is_token_byte) {
            return crate::profile::msg(
                "[已隐藏令牌]",
                "[token hidden]",
                "[トークン非表示]",
                "[토큰 숨김]",
            );
        }
        result
    }
    pub(crate) fn cleared_seq(&self) -> u64 {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cleared_seq
    }

    pub fn recent(&self, after: Option<u64>, limit: usize) -> LogBatch {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let gap = after.is_some_and(|seq| {
            seq < state.cleared_seq
                || state
                    .entries
                    .front()
                    .is_some_and(|r| seq.saturating_add(1) < r.seq)
                || seq > state.seq
        });
        let mut entries: Vec<_> = state
            .entries
            .iter()
            .filter(|r| limit != 0 && (gap || after.is_none_or(|s| r.seq > s)))
            .cloned()
            .collect();
        let limited = entries.len() > limit.min(LOG_CACHE_LIMIT);
        if limited {
            entries.drain(..entries.len() - limit.min(LOG_CACHE_LIMIT));
        }
        LogBatch {
            entries,
            last_seq: state.seq,
            truncated: state.truncated || limited,
            gap,
            error: state.error.clone(),
        }
    }
    /// An export has its own snapshot. Never replace the live log or advance a subscriber's cursor.
    pub(crate) fn export_snapshot(&self, history: bool) -> LogBatch {
        self.export_cancellable(history, &std::sync::atomic::AtomicBool::new(false))
    }
    pub(crate) fn export_cancellable(
        &self,
        history: bool,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> LogBatch {
        let (files, cached, cleared_seq) = {
            // Pin handles and lengths together with the buffer. Rotation/append may resume
            // while the worker reads, without moving the boundary of this export.
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let oldest = if history { self.keep } else { 0 };
            let files = (0..=oldest)
                .rev()
                .map(|n| {
                    let path = if n == 0 {
                        self.path.clone()
                    } else {
                        suffix(&self.path, n)
                    };
                    open_log_snapshot(&path)
                })
                .collect::<Vec<_>>();
            (files, state.entries.clone(), state.cleared_seq)
        };
        let mut rows = VecDeque::new();
        let mut total_bytes = 0usize;
        let mut incomplete = false;
        let mut truncated = false;
        let limit = if history {
            MAX_EXPORT_ROWS_PER_KIND
        } else {
            LOG_CACHE_LIMIT
        };
        let push_bounded = |rows: &mut VecDeque<LogRecord>,
                            total_bytes: &mut usize,
                            truncated: &mut bool,
                            record: LogRecord| {
            let record_bytes = record.text.len();
            while rows.len() >= limit
                || (!rows.is_empty() && *total_bytes + record_bytes > MAX_EXPORT_TOTAL_BYTES)
            {
                if let Some(evicted) = rows.pop_front() {
                    *total_bytes = total_bytes.saturating_sub(evicted.text.len());
                }
                *truncated = true;
            }
            *total_bytes += record_bytes;
            rows.push_back(record);
        };
        for file in files {
            let (mut file, len) = match file {
                Ok(f) => f,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => {
                    incomplete = true;
                    continue;
                }
            };
            let offset = len.saturating_sub(MAX_HISTORY_BYTES);
            if file.seek(SeekFrom::Start(offset)).is_err() {
                incomplete = true;
                continue;
            }
            let mut input = io::BufReader::with_capacity(64 * 1024, file.take(len - offset));
            if offset > 0 {
                truncated = true;
                if input.skip_until(b'\n').is_err() {
                    incomplete = true;
                    continue;
                }
            }
            let mut raw = Vec::new();
            loop {
                if cancel.load(std::sync::atomic::Ordering::Acquire) {
                    return self.recent(None, 0);
                }
                raw.clear();
                match (&mut input)
                    .take(MAX_EXPORT_LINE_BYTES as u64 + 1)
                    .read_until(b'\n', &mut raw)
                {
                    Ok(0) => {
                        incomplete |= input.get_ref().limit() != 0;
                        break;
                    }
                    Err(_) => {
                        incomplete = true;
                        break;
                    }
                    Ok(n) if n > MAX_EXPORT_LINE_BYTES && !raw.ends_with(b"\n") => {
                        incomplete = true;
                        if input.skip_until(b'\n').is_err() {
                            break;
                        }
                        continue;
                    }
                    _ => (),
                }
                let line = raw.strip_suffix(b"\n").unwrap_or(&raw);
                if line.is_empty() {
                    continue;
                }
                let Ok(text) = std::str::from_utf8(line) else {
                    incomplete = true;
                    continue;
                };
                push_bounded(
                    &mut rows,
                    &mut total_bytes,
                    &mut truncated,
                    LogRecord {
                        seq: 0,
                        kind: self.kind.clone(),
                        text: self.redact(text.trim_end_matches('\r')),
                        persisted: true,
                    },
                );
            }
        }

        // Reconcile occurrences, not a set of strings: two identical events are valid.
        // A memory-only record must survive even when an identical line is on disk.
        let mut remaining = std::collections::HashMap::new();
        let mut cached_seq_by_text: std::collections::HashMap<&str, VecDeque<u64>> =
            std::collections::HashMap::new();
        for row in &cached {
            if row.persisted {
                *remaining.entry(row.text.as_str()).or_insert(0usize) += 1;
                cached_seq_by_text
                    .entry(row.text.as_str())
                    .or_default()
                    .push_back(row.seq);
            }
        }
        for row in &rows {
            if let Some(count) = remaining.get_mut(row.text.as_str()) {
                *count = count.saturating_sub(1);
            }
        }
        let mut extras = Vec::new();
        for row in &cached {
            if row.persisted {
                // A successful fresh read wins over older cached copies.
                if !incomplete && (history || truncated) {
                    continue;
                }
                let count = remaining.get_mut(row.text.as_str()).unwrap();
                if *count == 0 {
                    continue;
                }
                *count -= 1;
            }
            extras.push(row.clone());
        }
        if !extras.is_empty() {
            // 按时间顺序稳定合并磁盘记录与内存补齐记录，避免未落盘或刚轮转记录错位排到末尾。
            let mut disk_rows = std::mem::take(&mut rows);
            let mut extra_rows = VecDeque::from(extras);
            total_bytes = 0;
            while let (Some(disk_front), Some(extra_front)) =
                (disk_rows.front(), extra_rows.front())
            {
                let take_extra = match (
                    extract_log_ts(&extra_front.text),
                    extract_log_ts(&disk_front.text),
                ) {
                    (Some(et), Some(dt)) if et != dt => et < dt,
                    (Some(_), Some(_)) => cached_seq_by_text
                        .get(disk_front.text.as_str())
                        .and_then(|seqs| seqs.front().copied())
                        .is_some_and(|disk_seq| extra_front.seq < disk_seq),
                    (None, Some(_)) => extra_front.persisted,
                    (Some(_), None) => false,
                    (None, None) => extra_front.persisted,
                };
                if take_extra {
                    let row = extra_rows.pop_front().unwrap();
                    push_bounded(&mut rows, &mut total_bytes, &mut truncated, row);
                } else {
                    let row = disk_rows.pop_front().unwrap();
                    if let Some(seqs) = cached_seq_by_text.get_mut(row.text.as_str()) {
                        seqs.pop_front();
                    }
                    push_bounded(&mut rows, &mut total_bytes, &mut truncated, row);
                }
            }
            for row in disk_rows {
                push_bounded(&mut rows, &mut total_bytes, &mut truncated, row);
            }
            for row in extra_rows {
                push_bounded(&mut rows, &mut total_bytes, &mut truncated, row);
            }
        }
        // A concurrent clear invalidates all the handles above, even on Unix.
        if self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cleared_seq
            != cleared_seq
        {
            return self.recent(None, LOG_CACHE_LIMIT);
        }
        for (index, row) in rows.iter_mut().enumerate() {
            row.seq = index as u64 + 1;
        }
        LogBatch {
            last_seq: rows.len() as u64,
            entries: rows.into(),
            gap: false,
            truncated,
            error: incomplete.then(|| {
                crate::profile::msg(
                    "部分本地记录无法读取。",
                    "Some local entries could not be read.",
                    "一部のローカル記録を読み込めませんでした。",
                    "일부 로컬 기록을 읽지 못했습니다.",
                )
            }),
        }
    }

    pub fn disk_bytes(&self) -> u64 {
        let mut total = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        for n in 1..=self.keep {
            total = total.saturating_add(
                std::fs::metadata(suffix(&self.path, n))
                    .map(|m| m.len())
                    .unwrap_or(0),
            );
        }
        total
    }
    pub(crate) fn partial_clear_error() -> String {
        crate::profile::msg(
            "仅清除了部分日志，请检查文件后重试。",
            "Only some logs were cleared. Check the files and retry.",
            "一部のログのみ削除しました。ファイルを確認して再試行してください。",
            "일부 로그만 삭제했습니다. 파일을 확인하고 다시 시도하세요.",
        )
    }

    fn retained_paths(&self) -> impl Iterator<Item = PathBuf> + '_ {
        std::iter::once(self.path.clone()).chain((1..=self.keep).map(|n| suffix(&self.path, n)))
    }

    // All inputs, including those of the other log kind, must be regular
    // files before the first removal. The guard also prevents rotation.
    pub(crate) fn prepare_clear(&self) -> Result<ClearPlan<'_>, String> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let parent = self
            .path
            .parent()
            .ok_or_else(|| clear_error(io::ErrorKind::InvalidInput.into()))?;
        let dir = super::handle::open_directory(parent)
            .map_err(|_| clear_error(io::Error::other("log directory changed")))?;
        let mut files = Vec::new();
        for path in self.retained_paths() {
            let source = match open_log_file(&path, true) {
                Ok((file, _)) => file,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(clear_error(e)),
            };
            let original = stamp(&source).map_err(clear_error)?;
            files.push(ClearFile {
                path,
                source,
                original,
            });
        }
        Ok(ClearPlan {
            dir,
            log: self,
            state,
            files,
        })
    }

    #[cfg(test)]
    pub fn clear(&self) -> Result<(), String> {
        self.prepare_clear()?.commit()
    }

    // Staging does not hold either the token lock or the append lock. Both
    // generations are checked before the first rename, in access -> audit order.
    pub(crate) fn prune_deleted_muse_entries<G>(
        &self,
        ids: &std::collections::HashSet<String>,
        validate: impl FnOnce() -> Result<G, String>,
    ) -> Result<usize, String> {
        let retry = || {
            crate::profile::msg(
                "日志已变化或无法安全读取，请重试。",
                "Logs changed or could not be read safely. Retry.",
                "ログが変更されたか安全に読み取れません。再試行してください。",
                "로그가 변경되었거나 안전하게 읽을 수 없습니다. 다시 시도하세요.",
            )
        };
        if self.kind != "audit" {
            return Err(retry());
        }
        let seq = self.state.lock().unwrap().seq;
        let parent = self.path.parent().ok_or_else(retry)?;
        let dir = super::handle::open_directory(parent).map_err(|_| retry())?;
        let mut staged = Vec::new();
        for n in 0..=self.keep {
            let path = if n == 0 {
                self.path.clone()
            } else {
                suffix(&self.path, n)
            };
            if let Some(item) = Replacement::prepare(&dir, path, ids).map_err(|_| retry())? {
                staged.push(item);
            }
        }
        let _guard = validate()?;
        let mut state = self.state.lock().unwrap();
        if seq != state.seq || staged.iter().any(|r| !r.valid(&dir)) {
            return Err(retry());
        }
        let mut removed = 0;
        let mut failed = false;
        for item in &mut staged {
            #[cfg(test)]
            if FAIL_AFTER.with(|f| f.get() == Some(removed)) {
                failed = true;
                break;
            }
            if !item.valid(&dir) || item.replace(&dir).is_err() {
                failed = true;
                break;
            }
            removed += item.removed;
            if !item.installed(&dir) {
                failed = true;
                break;
            }
        }
        if failed && removed == 0 {
            return Err(retry());
        }
        let mut memory = VecDeque::new();
        for row in state.entries.iter().filter(|e| !e.persisted) {
            if !failed && is_deleted_muse_audit_line(&row.text, ids) {
                removed += 1;
            } else {
                memory.push_back(row.clone());
            }
        }
        if removed == 0 {
            return Ok(0);
        }
        self.rebuild_after_cleanup(&mut state, memory, failed)?;
        Ok(removed)
    }

    fn rebuild_after_cleanup(
        &self,
        state: &mut Buffer,
        memory: VecDeque<LogRecord>,
        mut failed: bool,
    ) -> Result<(), String> {
        // A failure after a disk change is still a new log generation. Never
        // reconcile with stale persisted rows, even if reopening fails.
        state.seq += 1;
        state.cleared_seq = state.seq;
        state.entries.clear();
        state.needs_separator = false;
        state.truncated = false;
        let mut remaining = MAX_HISTORY_BYTES;
        for n in 0..=self.keep {
            if state.entries.len() >= LOG_CACHE_LIMIT || remaining == 0 {
                state.truncated = true;
                break;
            }
            let path = if n == 0 {
                self.path.clone()
            } else {
                suffix(&self.path, n)
            };
            match open_log_snapshot(&path)
                .and_then(|(file, _)| history_tail_bounded(file, remaining))
            {
                Ok((bytes, truncated)) => {
                    remaining = remaining.saturating_sub(bytes.len() as u64);
                    state.truncated |= truncated;
                    if n == 0 {
                        state.needs_separator = !bytes.is_empty() && !bytes.ends_with(b"\n");
                    }
                    for raw in bytes
                        .rsplit(|b| *b == b'\n')
                        .filter(|line| !line.is_empty())
                    {
                        if state.entries.len() >= LOG_CACHE_LIMIT {
                            state.truncated = true;
                            break;
                        }
                        let Ok(text) = std::str::from_utf8(raw) else {
                            failed = true;
                            continue;
                        };
                        state.entries.push_front(LogRecord {
                            seq: 0,
                            kind: self.kind.clone(),
                            text: self.redact(text.trim_end_matches('\r')),
                            persisted: true,
                        });
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(_) => {
                    failed = true;
                    state.truncated = true;
                }
            }
        }
        for mut row in memory {
            if state.entries.len() >= LOG_CACHE_LIMIT {
                state.entries.pop_front();
                state.truncated = true;
            }
            row.text = self.redact(&row.text);
            state.entries.push_back(row);
        }
        let mut next = state.seq;
        for row in &mut state.entries {
            next += 1;
            row.seq = next;
        }
        state.seq = next;
        if failed {
            let error = Self::partial_clear_error();
            state.error = Some(error.clone());
            return Err(error);
        }
        state.error = None;
        Ok(())
    }
    fn rotate_if_needed(&self) -> io::Result<()> {
        match std::fs::symlink_metadata(&self.path) {
            Ok(md) if !md.is_file() || super::access::is_reparse(&md) => {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(md) if md.len() >= self.max_bytes => {}
            Ok(_) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        }
        let oldest = suffix(&self.path, self.keep);
        if oldest.exists() {
            std::fs::remove_file(oldest)?;
        }
        for n in (1..self.keep).rev() {
            let from = suffix(&self.path, n);
            if from.exists() {
                std::fs::rename(from, suffix(&self.path, n + 1))?;
            }
        }
        std::fs::rename(&self.path, suffix(&self.path, 1))
    }
}
fn extract_log_ts(text: &str) -> Option<&str> {
    let rest = text.split_once("\"ts\":\"")?.1;
    let end = rest.find('"')?;
    let ts = &rest[..end];
    (!ts.is_empty()).then_some(ts)
}

fn is_deleted_muse_audit_line(text: &str, ids: &std::collections::HashSet<String>) -> bool {
    // Reject duplicate fields and malformed IDs. A display name never proves ownership.
    #[derive(Deserialize)]
    struct Owner<'a> {
        token_id: &'a str,
        client: Option<&'a str>,
        endpoint: Option<&'a str>,
    }
    serde_json::from_str::<Owner>(text).is_ok_and(|owner| {
        let id = owner.token_id;
        owner.client != Some("system")
            && !owner
                .endpoint
                .is_some_and(|e| e.starts_with("/internal/") || e.starts_with("/approval/"))
            && (1..=64).contains(&id.len())
            && id.bytes().all(is_token_byte)
            && !ids.contains(id)
    })
}

#[cfg(test)]
thread_local! {static FAIL_AFTER:std::cell::Cell<Option<usize>>=const{std::cell::Cell::new(None)};}

struct Replacement {
    path: PathBuf,
    temp: PathBuf,
    source: Option<std::fs::File>,
    output: std::fs::File,
    original: (u64, std::time::SystemTime),
    written: (u64, std::time::SystemTime),
    removed: usize,
}
fn stamp(file: &std::fs::File) -> io::Result<(u64, std::time::SystemTime)> {
    let meta = file.metadata()?;
    Ok((meta.len(), meta.modified()?))
}
fn same_object(a: &std::fs::File, b: &std::fs::File) -> bool {
    matches!((super::handle::identify(a),super::handle::identify(b)),(Ok(x),Ok(y)) if x==y)
}
fn still_at(file: &std::fs::File, path: &Path) -> bool {
    open_log_snapshot(path).is_ok_and(|(other, _)| same_object(file, &other))
}
impl Drop for Replacement {
    fn drop(&mut self) {
        if still_at(&self.output, &self.temp) {
            #[cfg(unix)]
            let _ = std::fs::remove_file(&self.temp);
            #[cfg(windows)]
            let _ = super::handle::delete_on_close(&self.output);
        }
    }
}
impl Replacement {
    fn prepare(
        dir: &std::fs::File,
        path: PathBuf,
        ids: &std::collections::HashSet<String>,
    ) -> io::Result<Option<Self>> {
        let (source, len) = match open_log_snapshot(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        let original = stamp(&source)?;
        let (name, output) = super::handle::private_temp(dir)
            .map_err(|_| io::Error::other("temporary log unavailable"))?;
        let temp = path.with_file_name(name);
        let mut item = Self {
            path,
            temp,
            source: Some(source),
            output,
            original,
            written: original,
            removed: 0,
        };
        {
            if !item.same_parent(dir) || !still_at(&item.output, &item.temp) {
                return Err(io::Error::other("path changed; retry"));
            }
            let mut input = io::BufReader::new(item.source.as_ref().unwrap().take(len));
            let mut out = io::BufWriter::new(&item.output);
            let mut buf = Vec::new();
            let mut read = 0;
            while read < len {
                buf.clear();
                let n = (&mut input)
                    .take(MAX_EXPORT_LINE_BYTES as u64 + 1)
                    .read_until(b'\n', &mut buf)?;
                if n == 0 || n > MAX_EXPORT_LINE_BYTES {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                read += n as u64;
                if std::str::from_utf8(&buf).is_ok_and(|line| is_deleted_muse_audit_line(line, ids))
                {
                    item.removed += 1;
                } else {
                    out.write_all(&buf)?;
                }
            }
            if item.removed == 0 {
                return Ok(None);
            }
            out.flush()?;
        }
        item.output.sync_all()?;
        item.written = stamp(&item.output)?;
        Ok(Some(item))
    }
    fn same_parent(&self, dir: &std::fs::File) -> bool {
        super::handle::open_directory(self.path.parent().unwrap())
            .is_ok_and(|d| same_object(dir, &d))
    }
    fn valid(&self, dir: &std::fs::File) -> bool {
        let Some(source) = self.source.as_ref() else {
            return false;
        };
        self.same_parent(dir)
            && still_at(source, &self.path)
            && still_at(&self.output, &self.temp)
            && stamp(source).ok() == Some(self.original)
            && stamp(&self.output).ok() == Some(self.written)
    }
    fn installed(&self, dir: &std::fs::File) -> bool {
        self.same_parent(dir)
            && still_at(&self.output, &self.path)
            && stamp(&self.output).ok() == Some(self.written)
    }
    #[cfg(unix)]
    fn replace(&self, dir: &std::fs::File) -> io::Result<()> {
        use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
        let name = |p: &Path| std::ffi::CString::new(p.file_name().unwrap().as_bytes());
        let from = name(&self.temp)?;
        let to = name(&self.path)?;
        let fd = dir.as_raw_fd();
        // Both names are single components relative to the pinned directory.
        if unsafe { libc::renameat(fd, from.as_ptr(), fd, to.as_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(windows)]
    fn replace(&mut self, dir: &std::fs::File) -> io::Result<()> {
        // Windows disallows replacing an open destination. Keep the directory
        // and the staged file pinned through the handle-relative rename.
        drop(self.source.take());
        super::handle::rename(&self.output, dir, self.path.file_name().unwrap())
            .map_err(|_| io::Error::other("path changed; retry"))
    }
}

fn open_log_snapshot(path: &Path) -> io::Result<(std::fs::File, u64)> {
    open_log_file(path, false)
}

fn open_log_file(path: &Path, _for_removal: bool) -> io::Result<(std::fs::File, u64)> {
    super::access::reject_reparse_ancestors(path).map_err(io::Error::other)?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::{
            Foundation::GENERIC_READ,
            Storage::FileSystem::{DELETE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ},
        };
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        if _for_removal {
            options
                .access_mode(GENERIC_READ | DELETE)
                .share_mode(FILE_SHARE_READ);
        }
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok((file, metadata.len()))
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

fn redact_agent_tokens(value: &str) -> String {
    let pass1 = redact_prefixed_tokens(value, "mfa_");
    redact_prefixed_tokens(&pass1, "mas_")
}

fn redact_prefixed_tokens(value: &str, prefix: &str) -> String {
    const BODY_LEN: usize = 43;
    let total_len = prefix.len() + BODY_LEN;

    let bytes = value.as_bytes();
    let mut out = String::with_capacity(value.len());
    let mut cursor = 0;
    while let Some(offset) = value[cursor..].find(prefix) {
        let start = cursor + offset;
        let end = start + total_len;
        let valid_before = start == 0 || !is_token_byte(bytes[start - 1]);
        let valid_after = end == bytes.len() || (end < bytes.len() && !is_token_byte(bytes[end]));
        if valid_before
            && end <= bytes.len()
            && valid_after
            && bytes[start + prefix.len()..end]
                .iter()
                .all(|&b| is_token_byte(b))
        {
            out.push_str(&value[cursor..start]);
            out.push_str(&crate::profile::msg(
                "[已隐藏令牌]",
                "[token hidden]",
                "[トークン非表示]",
                "[토큰 숨김]",
            ));
            cursor = end;
        } else {
            let next = start + prefix.len();
            out.push_str(&value[cursor..next]);
            cursor = next;
        }
    }
    out.push_str(&value[cursor..]);
    out
}

fn suffix(path: &Path, n: u32) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(format!(".{n}"));
    PathBuf::from(s)
}
pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, false)
}

fn truncate_chars(text: &str, max_chars: usize) -> (String, bool) {
    if text.chars().count() <= max_chars {
        return (text.to_owned(), false);
    }
    let keep = max_chars.saturating_sub(1);
    let end = text
        .char_indices()
        .nth(keep)
        .map_or(text.len(), |(idx, _)| idx);
    let mut out = String::with_capacity(end + 3);
    out.push_str(&text[..end]);
    out.push('…');
    (out, true)
}

fn is_url_terminator(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '"' | '\''
                | '\\'
                | ')'
                | ']'
                | '}'
                | '>'
                | ','
                | ';'
                | '，'
                | '。'
                | '；'
                | '）'
                | '】'
                | '」'
        )
}

fn redact_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest
        .find("https://")
        .into_iter()
        .chain(rest.find("http://"))
        .min()
    {
        out.push_str(&rest[..pos]);
        out.push_str("[url]");
        let after = &rest[pos..];
        let end = after.find(is_url_terminator).unwrap_or(after.len());
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn redact_local_endpoints(text: &str) -> String {
    let mut current = text.to_owned();
    for prefix in ["127.0.0.1:", "localhost:", "[::1]:"] {
        let mut out = String::with_capacity(current.len());
        let mut rest = current.as_str();
        while let Some(pos) = rest.find(prefix) {
            out.push_str(&rest[..pos]);
            let after_prefix = &rest[pos + prefix.len()..];
            let digits = after_prefix
                .bytes()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digits > 0 {
                out.push_str("[local]");
                rest = &after_prefix[digits..];
            } else {
                out.push_str(prefix);
                rest = after_prefix;
            }
        }
        out.push_str(rest);
        current = out;
    }
    current
}

fn is_path_hard_stop(c: char) -> bool {
    matches!(
        c,
        '"' | '\''
            | ')'
            | ']'
            | '}'
            | ','
            | ';'
            | '\r'
            | '\n'
            | '，'
            | '。'
            | '；'
            | '）'
            | '】'
            | '」'
    )
}

fn trim_json_quote_escape(tail: &str, mut pos: usize) -> usize {
    if tail[pos..].starts_with('"') {
        let trailing_backslashes = tail[..pos]
            .bytes()
            .rev()
            .take_while(|&b| b == b'\\')
            .count();
        if trailing_backslashes % 2 == 1 {
            pos -= 1;
        }
    }
    pos
}

fn scan_host_path_end(tail: &str) -> usize {
    let mut pos = tail
        .find(|c: char| c.is_whitespace() || is_path_hard_stop(c))
        .unwrap_or(tail.len());
    while pos < tail.len() {
        let rest = &tail[pos..];
        let Some(first) = rest.chars().next() else {
            break;
        };
        if first != ' ' {
            break;
        }
        let after_space = &rest[1..];
        let next_end = after_space
            .find(|c: char| c.is_whitespace() || is_path_hard_stop(c))
            .unwrap_or(after_space.len());
        let next_chunk = &after_space[..next_end];
        if !next_chunk.is_empty() && (next_chunk.contains('\\') || next_chunk.contains('/')) {
            pos += 1 + next_end;
        } else {
            break;
        }
    }
    trim_json_quote_escape(tail, pos)
}

fn redact_host_paths(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        // Mask Windows absolute paths like `C:\...`, `\\?\...`, or JSON-escaped `\\\\?\\...`
        let is_win_drive = i + 2 < bytes.len()
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric());
        let is_win_verbatim = text[i..].starts_with(r"\\?\") || text[i..].starts_with(r"\\\\?\\");
        if is_win_drive || is_win_verbatim {
            out.push_str("[path]");
            i += scan_host_path_end(&text[i..]);
            continue;
        }
        // Mask Unix sensitive/system host paths without touching `/agent/v1/...`
        let unix_prefix = [
            "/Users/",
            "/home/",
            "/Applications/",
            "/opt/",
            "/usr/",
            "/var/",
            "/etc/",
            "/private/",
        ]
        .iter()
        .find(|p| text[i..].starts_with(*p) && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()));
        if unix_prefix.is_some() {
            out.push_str("[path]");
            i += scan_host_path_end(&text[i..]);
            continue;
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn sanitize_diagnostic_text(
    raw: &str,
    mask_paths: bool,
    max_chars: usize,
) -> (String, bool) {
    let step1 = redact_agent_tokens(raw);
    let step2 = redact_urls(&step1);
    let step3 = redact_local_endpoints(&step2);
    let step4 = if mask_paths {
        redact_host_paths(&step3)
    } else {
        step3
    };
    truncate_chars(&step4, max_chars)
}

pub(crate) fn sanitize_audit_error(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let single_line: String = trimmed
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = single_line.split_whitespace().collect::<Vec<_>>().join(" ");
    let (clean, _) = sanitize_diagnostic_text(&collapsed, true, MAX_AUDIT_ERROR_CHARS);
    (!clean.is_empty()).then_some(clean)
}

fn is_domain_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_')
}

fn redact_tunnel_domains(text: &str) -> String {
    let mut current = text.to_owned();
    for suffix in [".ts.net", ".trycloudflare.com"] {
        let lower = current.to_ascii_lowercase();
        let mut out = String::with_capacity(current.len());
        let bytes = current.as_bytes();
        let mut cursor = 0;
        while let Some(rel) = lower[cursor..].find(suffix) {
            let suffix_start = cursor + rel;
            let mut host_start = suffix_start;
            while host_start > cursor && is_domain_byte(bytes[host_start - 1]) {
                host_start -= 1;
            }
            let suffix_end = suffix_start + suffix.len();
            let valid_after =
                suffix_end == bytes.len() || !bytes[suffix_end].is_ascii_alphanumeric();
            if host_start < suffix_start && valid_after {
                out.push_str(&current[cursor..host_start]);
                out.push_str("[domain]");
                let mut end = suffix_end;
                if end < bytes.len() && bytes[end] == b':' {
                    let port_len = bytes[end + 1..]
                        .iter()
                        .take_while(|b| b.is_ascii_digit())
                        .count();
                    if port_len > 0 {
                        end += 1 + port_len;
                    }
                }
                cursor = end;
            } else {
                out.push_str(&current[cursor..suffix_end]);
                cursor = suffix_end;
            }
        }
        out.push_str(&current[cursor..]);
        current = out;
    }
    current
}

fn is_host_path_literal(literal: &str) -> bool {
    let bytes = literal.as_bytes();
    literal.starts_with('/')
        || literal.starts_with(r"\\?\")
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/'))
}

fn replace_private_literal(text: &str, needle: &str, is_path: bool, json_escaped: bool) -> String {
    if !is_path {
        return text.replace(needle, "[redacted]");
    }
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    while let Some(rel) = text[cursor..].find(needle) {
        let start = cursor + rel;
        let mut end = start + needle.len();
        let after = &text[end..];
        let continues_path = if json_escaped {
            after.starts_with('/') || after.starts_with(r"\\")
        } else {
            after.starts_with('/') || (after.starts_with('\\') && !after.starts_with(r#"\""#))
        };
        if continues_path {
            end += scan_host_path_end(after);
        }
        out.push_str(&text[cursor..start]);
        out.push_str("[redacted]");
        cursor = end;
    }
    out.push_str(&text[cursor..]);
    out
}

/// Redact private host paths, public URLs, tunnel domains, and configured
/// private identifiers for troubleshooting exports intended for public sharing.
/// Preserves loopback diagnostics (`127.0.0.1:<port>`) and structured error codes.
pub(crate) fn redact_export_private(text: &str, private_literals: &[String]) -> String {
    let step1 = redact_agent_tokens(text);
    let step2 = redact_urls(&step1);
    let mut result = redact_tunnel_domains(&step2);
    let mut literals: Vec<String> = private_literals
        .iter()
        .map(|s| s.trim().trim_end_matches(['\\', '/']).to_owned())
        .filter(|s| s.len() >= 4)
        .collect();
    literals.sort_by_key(|s| std::cmp::Reverse(s.len()));
    literals.dedup();
    for literal in &literals {
        let is_path = is_host_path_literal(literal);
        let json_escaped = literal.replace('\\', r"\\");
        if json_escaped != *literal {
            result = replace_private_literal(&result, &json_escaped, is_path, true);
        }
        result = replace_private_literal(&result, literal, is_path, false);
    }
    redact_host_paths(&result)
}

fn sanitize_actor_kind(raw: &str) -> Option<&'static str> {
    if raw.starts_with("desktop:") {
        Some("desktop")
    } else if raw.starts_with("remote_web:") {
        Some("remote_web")
    } else if raw.starts_with("timed_grant:") {
        Some("timed_grant")
    } else if raw == "expired" {
        Some("expired")
    } else {
        None
    }
}

pub(crate) fn query_agent_logs(
    audit: &Audit,
    runtime: Option<&Audit>,
    token_id: &str,
    kind: AgentLogKind,
    limit: usize,
    errors_only: bool,
) -> Value {
    let effective_limit = limit.clamp(1, MAX_AGENT_LOGS_LIMIT);
    let mut candidates: Vec<(String, u8, u64, Value, bool)> = Vec::new();

    if matches!(kind, AgentLogKind::All | AgentLogKind::Audit) {
        let batch = audit.recent(None, LOG_CACHE_LIMIT);
        for rec in batch.entries {
            let Ok(obj) = serde_json::from_str::<Value>(&rec.text) else {
                continue;
            };
            if obj.get("token_id").and_then(Value::as_str) != Some(token_id) {
                continue;
            }
            let Some(endpoint) = obj.get("endpoint").and_then(Value::as_str) else {
                continue;
            };
            if !(endpoint.starts_with("/agent/v1/") || endpoint == "/internal/approval-expired") {
                continue;
            }
            let code = obj.get("code").and_then(Value::as_u64).unwrap_or(0) as u16;
            if errors_only && code < 400 {
                continue;
            }
            let ts = obj
                .get("ts")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let method = obj
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut item = json!({
                "kind": "audit",
                "ts": ts,
                "method": method,
                "endpoint": endpoint,
                "code": code,
            });
            let mut field_truncated = false;
            if let Some(root) = obj
                .get("root")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                item["root"] = json!(root);
            }
            if let Some(path) = obj
                .get("path")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                let redacted = audit.redact_text(path);
                let (clean, was_trunc) =
                    sanitize_diagnostic_text(&redacted, false, MAX_DIAGNOSTIC_PATH_CHARS);
                field_truncated |= was_trunc;
                item["path"] = json!(clean);
            }
            if let Some(bytes) = obj.get("bytes").and_then(Value::as_u64) {
                item["bytes"] = json!(bytes);
            }
            if let Some(backend) = obj.get("search_backend").and_then(Value::as_str) {
                item["search_backend"] = json!(backend);
            }
            if let Some(ms) = obj.get("search_ms").and_then(Value::as_u64) {
                item["search_ms"] = json!(ms);
            }
            if let Some(actor) = obj.get("actor").and_then(Value::as_str)
                && let Some(actor_kind) = sanitize_actor_kind(actor)
            {
                item["actor_kind"] = json!(actor_kind);
            }
            if let Some(error) = obj
                .get("error")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                let redacted = audit.redact_text(error);
                let (clean, was_trunc) =
                    sanitize_diagnostic_text(&redacted, true, MAX_AUDIT_ERROR_CHARS);
                field_truncated |= was_trunc;
                if !clean.is_empty() {
                    item["error"] = json!(clean);
                }
            }
            candidates.push((ts, 0, rec.seq, item, field_truncated));
        }
    }

    if matches!(kind, AgentLogKind::All | AgentLogKind::Runtime)
        && let Some(runtime_log) = runtime
    {
        let batch = runtime_log.recent(None, LOG_CACHE_LIMIT);
        for rec in batch.entries {
            let Ok(obj) = serde_json::from_str::<Value>(&rec.text) else {
                continue;
            };
            let Some(category) = obj.get("category").and_then(Value::as_str) else {
                continue;
            };
            if !RuntimeLogCategory::is_agent_visible(category) {
                continue;
            }
            let level = obj.get("level").and_then(Value::as_str).unwrap_or("info");
            if errors_only && !matches!(level, "error" | "warning" | "warn") {
                continue;
            }
            let Some(message) = obj.get("message").and_then(Value::as_str) else {
                continue;
            };
            let ts = obj
                .get("ts")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let redacted = runtime_log.redact_text(&audit.redact_text(message));
            let (clean, field_truncated) =
                sanitize_diagnostic_text(&redacted, true, MAX_DIAGNOSTIC_MESSAGE_CHARS);
            let item = json!({
                "kind": "runtime",
                "ts": ts,
                "category": category,
                "level": level,
                "message": clean,
            });
            candidates.push((ts, 1, rec.seq, item, field_truncated));
        }
    }

    candidates.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    let total_matched = candidates.len();
    let envelope = json!({
        "version": "1",
        "kind": kind.as_str(),
        "errors_only": errors_only,
        "limit": effective_limit,
        "max_limit": MAX_AGENT_LOGS_LIMIT,
        "max_bytes": MAX_AGENT_LOGS_BYTES,
        "truncated": true,
        "entries": [],
    });
    let envelope_overhead = serde_json::to_vec(&envelope).map_or(256, |b| b.len()) + 32;
    let mut used_bytes = envelope_overhead;
    let mut selected: Vec<Value> = Vec::new();
    let mut any_field_truncated = false;
    let mut dropped_for_budget = false;

    for (_, _, _, item, field_trunc) in candidates.into_iter().rev() {
        if selected.len() >= effective_limit {
            break;
        }
        let item_bytes = serde_json::to_vec(&item).map_or(0, |b| b.len()) + 1;
        if used_bytes + item_bytes > MAX_AGENT_LOGS_BYTES {
            dropped_for_budget = true;
            break;
        }
        used_bytes += item_bytes;
        any_field_truncated |= field_trunc;
        selected.push(item);
    }

    selected.reverse();
    let truncated = selected.len() < total_matched || dropped_for_budget || any_field_truncated;
    json!({
        "version": "1",
        "kind": kind.as_str(),
        "errors_only": errors_only,
        "limit": effective_limit,
        "max_limit": MAX_AGENT_LOGS_LIMIT,
        "max_bytes": MAX_AGENT_LOGS_BYTES,
        "truncated": truncated,
        "entries": selected,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_reopens_retained_files_and_masks_secrets_without_changing_live_logs() {
        let dir =
            std::env::temp_dir().join(format!("muse-export-{}", crate::core::token::generate()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.log");
        let secret = crate::core::token::generate();
        std::fs::write(suffix(&path, 2), format!("old {secret}\n")).unwrap();
        std::fs::write(suffix(&path, 1), "same\nsame\n").unwrap();
        std::fs::write(&path, "live\n").unwrap();
        let log = Audit::runtime(path.clone());
        log.protect_secret(&secret);
        let first = log.export_snapshot(true);
        assert_eq!(first.entries.len(), 4);
        assert!(!first.entries[0].text.contains(&secret));
        assert!(first.error.is_none());
        assert!(!first.truncated);
        std::fs::write(&path, b"live\n\xff\nmore\n").unwrap();
        let partial = log.export_snapshot(false);
        assert!(partial.error.is_some());
        assert_eq!(partial.entries.len(), 2);
        std::fs::write(&path, "live\nmore\n").unwrap();
        let retry = log.export_snapshot(false);
        assert!(retry.error.is_none());
        assert_eq!(retry.entries.len(), 2);
        assert_eq!(log.recent(None, 1000).entries.len(), 1);
        log.clear().unwrap();
        assert!(log.export_snapshot(true).entries.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn export_keeps_memory_only_records_after_write_failure_and_recovery() {
        let dir =
            std::env::temp_dir().join(format!("muse-export-{}", crate::core::token::generate()));
        let path = dir.join("server.log");
        std::fs::create_dir_all(&path).unwrap();
        let log = Audit::runtime(path.clone());
        log.runtime_entry("error", "unsaved");
        let partial = log.export_snapshot(true);
        assert!(partial.error.is_some());
        assert_eq!(partial.entries.len(), 1);
        assert!(!partial.entries[0].persisted);
        std::fs::remove_dir(&path).unwrap();
        log.runtime_entry("info", "recovered");
        let retry = log.export_snapshot(true);
        assert_eq!(retry.entries.len(), 2);
        assert!(!retry.entries[0].persisted);
        assert!(retry.entries[0].text.contains("unsaved"));
        assert!(retry.entries[1].persisted);
        assert!(retry.entries[1].text.contains("recovered"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn history_does_not_follow_rotated_symlinks() {
        let dir =
            std::env::temp_dir().join(format!("muse-export-{}", crate::core::token::generate()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.log");
        std::fs::write(dir.join("unrelated"), "other").unwrap();
        std::os::unix::fs::symlink(dir.join("unrelated"), suffix(&path, 1)).unwrap();
        let batch = Audit::runtime(path).export_snapshot(true);
        assert!(batch.error.is_some());
        assert!(batch.entries.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reopens_the_last_thousand_utf8_records_and_continues_the_cursor() {
        let dir =
            std::env::temp_dir().join(format!("muse-log-tail-{}", crate::core::token::generate()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("runtime.log");
        let lines: Vec<_> = (0..1900).map(|i| format!("测试历史记录 {i}")).collect();
        for trailing_newline in ["", "\r\n"] {
            std::fs::write(&path, lines.join("\r\n") + trailing_newline).unwrap();
            let log = Audit::runtime(path.clone());
            let batch = log.recent(None, 1000);
            assert!(batch.error.is_none());
            assert_eq!(
                batch
                    .entries
                    .iter()
                    .map(|record| record.text.as_str())
                    .collect::<Vec<_>>(),
                lines[900..]
            );
            assert_eq!(batch.last_seq, 1000);
            assert!(batch.truncated);
            log.runtime_entry("info", "next record");
            let next = log.recent(Some(batch.last_seq), 1000);
            assert!(!next.gap);
            assert_eq!(next.entries.len(), 1);
            assert_eq!(next.last_seq, 1001);
            let export = log.recent(None, 1000);
            let history = log.export_snapshot(true);
            assert!(!history.truncated);
            assert_eq!(history.entries.len(), 1901);
            assert!(export.truncated);
            assert_eq!(export.entries.len(), 1000);
            assert_eq!(export.entries.first().unwrap().seq, 2);
            assert_eq!(export.entries.last().unwrap().seq, 1001);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn buffer_is_bounded_and_rotation_survives_more_than_three_rounds() {
        let dir = std::env::temp_dir().join(format!("muse-log-{}", crate::core::token::generate()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("runtime.log");
        let (log, _) = Audit::new(path.clone(), 128, 3);
        for n in 0..1100 {
            log.runtime_entry("info", &format!("message {n}"));
        }
        let batch = log.recent(Some(1), 1000);
        assert_eq!(batch.entries.len(), 1000);
        assert!(batch.gap);
        assert_eq!(batch.last_seq, 1100);
        assert!(batch.error.is_none());
        for n in 1..=3 {
            assert!(suffix(&path, n).is_file());
        }
        assert!(!suffix(&path, 4).exists());
        assert!(log.recent(Some(1100), 1000).entries.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn disk_failure_is_visible_and_not_reported_as_persisted() {
        let dir =
            std::env::temp_dir().join(format!("muse-log-error-{}", crate::core::token::generate()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = Audit::runtime(dir.clone());
        log.runtime_entry("error", "test");
        let b = log.recent(None, 5);
        assert!(b.error.is_some());
        assert!(!b.entries[0].persisted);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn secrets_are_redacted_from_loaded_and_new_visible_records() {
        let dir = std::env::temp_dir().join(format!(
            "muse-log-secret-{}",
            crate::core::token::generate()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.log");
        let secret = crate::core::token::generate();
        std::fs::write(
            &path,
            format!("{secret}\nprevious error contains {secret}\n"),
        )
        .unwrap();
        let log = Audit::runtime(path.clone());
        log.protect_secret(&secret);
        log.runtime_entry("error", &format!("tool returned {secret}"));
        assert!(
            log.recent(None, 1000)
                .entries
                .iter()
                .all(|e| !e.text.contains(&secret))
        );
        assert!(
            !std::fs::read_to_string(path)
                .unwrap()
                .lines()
                .last()
                .unwrap()
                .contains(&secret)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn rotated_agent_tokens_are_redacted_by_shape_without_touching_normal_text() {
        crate::profile::set_current_language(crate::profile::Language::Chinese);
        let dir =
            std::env::temp_dir().join(format!("muse-log-mfa-{}", crate::core::token::generate()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.log");
        let rotated = format!("mfa_{}", crate::core::token::generate());
        let log = Audit::runtime(path.clone());
        log.runtime_entry(
            "error",
            &format!("header Bearer {rotated} failed; keep mfa_short_name and normal text"),
        );
        let entry = &log.recent(None, 10).entries[0].text;
        assert!(!entry.contains(&rotated));
        assert!(entry.contains("[已隐藏令牌]"));
        assert!(entry.contains("mfa_short_name"));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn clear_preflights_invalid_archives_before_removing_current_log() {
        let dir = std::env::temp_dir().join(super::super::token::generate());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.log");
        let log = Audit::runtime(path.clone());
        log.runtime_entry("info", "retain on failure");
        let seq = log.recent(None, 1).last_seq;
        let archive = suffix(&path, 1);
        std::fs::create_dir(&archive).unwrap();
        assert!(log.clear().is_err());
        let untouched = path.is_file() && !log.recent(Some(seq), 1).gap;
        std::fs::remove_dir(&archive).unwrap();
        log.clear().unwrap();
        assert!(log.recent(Some(seq), 1).gap);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(
            untouched,
            "an invalid archive must not leave the cache ahead of the disk"
        );
    }

    #[test]
    fn full_clear_keeps_a_file_created_after_preflight_and_reports_it() {
        let dir = std::env::temp_dir().join(super::super::token::generate());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.log");
        std::fs::write(&path, "current").unwrap();
        let (log, _) = Audit::new(path.clone(), 1024, 3);
        let cursor = log.recent(None, 1).last_seq;
        let plan = log.prepare_clear().unwrap();
        std::fs::write(suffix(&path, 1), "new file").unwrap();
        assert!(plan.commit().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "current");
        let batch = log.recent(Some(cursor), 100);
        assert!(batch.gap && batch.entries.iter().any(|r| r.text == "new file"));
        assert_eq!(
            std::fs::read_to_string(suffix(&path, 1)).unwrap(),
            "new file"
        );
        log.clear().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn full_clear_mid_commit_failure_reports_gap_and_keeps_only_survivors() {
        let dir = std::env::temp_dir().join(super::super::token::generate());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.log");
        std::fs::write(&path, "current").unwrap();
        std::fs::write(suffix(&path, 1), "archive HIDDEN").unwrap();
        let (log, _) = Audit::new(path.clone(), 1024, 3);
        log.protect_secret("HIDDEN");
        let before = log.recent(None, 1).last_seq;
        FAIL_AFTER.with(|f| f.set(Some(1)));
        let error = log.clear();
        FAIL_AFTER.with(|f| f.set(None));
        assert!(error.is_err());
        let batch = log.recent(Some(before), 100);
        assert!(batch.gap && batch.error.is_some());
        assert_eq!(batch.entries.len(), 1);
        assert!(batch.entries[0].text.starts_with("archive "));
        assert!(!batch.entries[0].text.contains("HIDDEN"));
        assert!(!path.exists());
        log.clear().unwrap();
        assert!(log.export_snapshot(true).entries.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clear_removes_rotated_files_resets_disk_bytes_and_signals_gap() {
        let dir =
            std::env::temp_dir().join(format!("muse-log-clear-{}", crate::core::token::generate()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.log");
        let (log, _rx) = Audit::with_kind(path.clone(), 64, 3, "runtime");
        log.runtime_entry("info", "first line long enough to trigger rotation soon");
        log.runtime_entry("info", "second line long enough to rotate the log file");
        let before = log.recent(None, 100);
        assert!(!before.entries.is_empty());
        assert!(log.disk_bytes() > 0);

        log.clear().unwrap();
        assert_eq!(log.disk_bytes(), 0);
        let after_clear = log.recent(Some(before.last_seq), 100);
        assert!(after_clear.gap);
        assert!(after_clear.entries.is_empty());
        assert!(!after_clear.truncated);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn runtime_log_creates_missing_parent_directory_on_first_write() {
        let root = std::env::temp_dir().join(format!(
            "muse-log-missing-parent-{}",
            crate::core::token::generate()
        ));
        let path = root.join(".muse-bridge").join("server.log");
        assert!(!root.exists());
        let log = Audit::runtime(path.clone());
        log.runtime_event(RuntimeLogCategory::Service, "info", "first boot entry");
        let batch = log.recent(None, 10);
        assert!(batch.error.is_none());
        assert_eq!(batch.entries.len(), 1);
        assert!(batch.entries[0].persisted);
        assert!(path.is_file());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sanitize_audit_error_and_export_redaction_mask_private_details() {
        crate::profile::set_current_language(crate::profile::Language::Chinese);
        let token = format!("mfa_{}", crate::core::token::generate());
        let err = sanitize_audit_error(&format!(
            "failed reading C:\\Users\\Alice\\secret.txt via https://pc.tail123.ts.net/x ({token})\nline2"
        ))
        .unwrap();
        assert!(!err.contains("Alice"));
        assert!(!err.contains("tail123.ts.net"));
        assert!(!err.contains(&token));
        assert!(err.contains("[path]"));
        assert!(err.contains("[url]"));
        assert!(err.contains("[已隐藏令牌]"));
        assert!(!err.contains('\n'));
        assert!(sanitize_audit_error("   ").is_none());

        let payload = serde_json::json!({
            "message": format!(
                "connect 127.0.0.1:18790 failed for \"https://my-box.tail99.ts.net:8443\" and My-Box.TAIL99.TS.NET and \"C:\\Users\\Alice\\Desktop\\secret_sub\\notes.txt\" and \"C:\\Users\\Alice\\My Secret Project\" and \\\\?\\C:\\Users\\Bob\\other.txt and custom.example.com ({token})"
            )
        })
        .to_string();
        let exported = redact_export_private(
            &payload,
            &[
                "custom.example.com".to_string(),
                r"C:\Users\Alice\Desktop\".to_string(),
                r"C:\Users\Alice\My Secret Project".to_string(),
            ],
        );
        // Redaction must never corrupt JSON escaping (e.g. `\"`).
        let parsed: serde_json::Value =
            serde_json::from_str(&exported).expect("redacted JSONL line must stay valid JSON");
        let msg = parsed["message"].as_str().unwrap();
        assert!(msg.contains("127.0.0.1:18790"));
        assert!(!msg.contains("Alice"));
        assert!(!msg.contains("Bob"));
        assert!(!msg.contains("secret_sub"));
        assert!(!msg.contains("notes.txt"));
        assert!(!msg.contains("My Secret Project"));
        assert!(!msg.contains("my-box.tail99.ts.net"));
        assert!(!msg.contains("TAIL99.TS.NET"));
        assert!(!msg.contains("custom.example.com"));
        assert!(!msg.contains(&token));
        assert!(!msg.contains(r"\\?\"));
        assert!(serde_json::from_str::<Value>(&exported).is_ok());
    }

    #[test]
    fn audit_fields_are_clamped_before_they_reach_disk_or_cache() {
        use std::io::Read as _;
        let dir = std::env::temp_dir().join(format!(
            "muse-audit-clamp-{}",
            crate::core::token::generate()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let (log, _rx) = Audit::new(dir.join("audit.log"), 1_000_000, 3);
        let entry = AuditEntry {
            ts: String::new(),
            client: "c".repeat(1_000),
            method: "POST".into(),
            endpoint: Some("/api/write".into()),
            authed: true,
            root: Some("r".into()),
            path: Some("a/".repeat(16 * 1024)),
            code: 400,
            bytes: None,
            search_backend: None,
            search_ms: None,
            token_id: None,
            token_name: None,
            actor: None,
            error: None,
        };
        log.record(&entry);
        log.runtime_entry("info", &"m".repeat(64 * 1024));
        let batch = log.recent(None, 10);
        assert_eq!(batch.entries.len(), 2);
        for record in &batch.entries {
            assert!(
                record.text.len() < 16 * 1024,
                "cached audit line of {} bytes",
                record.text.len()
            );
            assert!(record.text.contains("...[truncated "));
        }
        let mut on_disk = String::new();
        std::fs::File::open(dir.join("audit.log"))
            .unwrap()
            .read_to_string(&mut on_disk)
            .unwrap();
        assert!(
            on_disk.len() < 32 * 1024,
            "audit file of {} bytes",
            on_disk.len()
        );
        assert!(on_disk.contains("...[truncated "));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn history_tail_caps_oversized_single_line_files() {
        let dir = std::env::temp_dir().join(format!(
            "muse-audit-tail-cap-{}",
            crate::core::token::generate()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.log");
        // Write a 256 KiB single-line prefix followed by a normal JSON line,
        // and verify `history_tail_bounded` stops at the cap and drops the
        // partial leading fragment while keeping the complete trailing line.
        let mut payload = vec![b'x'; 256 * 1024];
        payload.extend_from_slice(b"\n{\"ts\":\"2026-12-10T00:00:00Z\",\"msg\":\"tail-ok\"}\n");
        std::fs::write(&path, payload).unwrap();

        let file = std::fs::File::open(&path).unwrap();
        let (bytes, truncated) = history_tail_bounded(file, 64 * 1024).unwrap();
        assert!(truncated);
        let text = String::from_utf8(bytes).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("tail-ok"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn prune_deleted_muse_entries_removes_deleted_across_rotations_and_preserves_active_and_system_logs()
     {
        let dir = std::env::temp_dir().join(format!(
            "muse-audit-prune-deleted-{}",
            crate::core::token::generate()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.log");
        // Keep max_bytes small enough so earlier entries rotate into audit.log.1.
        let (log, _rx) = Audit::new(path.clone(), 280, 8);
        let mk = |token_id: Option<&str>, token_name: Option<&str>, tag: &str| AuditEntry {
            ts: String::new(),
            client: "127.0.0.1".into(),
            method: "GET".into(),
            endpoint: Some("/agent/v1/list".into()),
            authed: true,
            root: Some("work".into()),
            path: Some(tag.into()),
            code: 200,
            bytes: None,
            search_backend: None,
            search_ms: None,
            token_id: token_id.map(Into::into),
            token_name: token_name.map(Into::into),
            actor: None,
            error: None,
        };
        log.record(&mk(Some("tok-deleted"), Some("OldBot"), "deleted-rotated"));
        log.record(&mk(Some("tok-active"), Some("Cursor"), "active-rotated"));
        log.record(&mk(None, Some("LegacyGone"), "legacy-deleted"));
        log.record(&mk(None, Some("Cursor"), "legacy-active-name"));
        log.record(&mk(None, None, "system-event"));
        let mut system = mk(Some("old"), Some("Cursor"), "system-with-id");
        system.client = "system".into();
        log.record(&system);
        system.client = "local".into();
        system.endpoint = Some("/internal/approval-expired".into());
        system.path = Some("expired-audit".into());
        log.record(&system);
        log.record(&mk(Some("tok-deleted"), Some("OldBot"), "deleted-current"));
        assert!(suffix(&path, 1).is_file(), "expected rotated archive");

        let before = log.recent(None, 100);
        let active_ids = std::collections::HashSet::from(["tok-active".to_string()]);

        let removed = log
            .prune_deleted_muse_entries(&active_ids, || Ok(()))
            .unwrap();
        assert_eq!(removed, 2);

        let after_gap = log.recent(Some(before.last_seq), 100);
        assert!(after_gap.gap);
        for row in &after_gap.entries {
            assert!(!row.text.contains("tok-deleted"));
        }
        let next_poll = log.recent(Some(after_gap.last_seq), 100);
        assert!(!next_poll.gap);
        assert!(next_poll.entries.is_empty());

        let exported = log.export_snapshot(true);
        assert!(exported.error.is_none());
        let joined: String = exported
            .entries
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("active-rotated"));
        assert!(joined.contains("legacy-active-name"));
        assert!(joined.contains("system-event"));
        assert!(joined.contains("system-with-id"));
        assert!(joined.contains("expired-audit"));
        assert!(!joined.contains("deleted-rotated"));
        assert!(!joined.contains("deleted-current"));
        assert!(joined.contains("legacy-deleted"));

        // Second pass finds nothing to prune and does not force another gap.
        let removed_again = log
            .prune_deleted_muse_entries(&active_ids, || Ok(()))
            .unwrap();
        assert_eq!(removed_again, 0);
        let stable_poll = log.recent(Some(after_gap.last_seq), 100);
        assert!(!stable_poll.gap);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn prune_preflights_and_recovers_redacted_rows_after_partial_commit() {
        let dir = std::env::temp_dir().join(super::super::token::generate());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.log");
        let data = "{\"token_id\":\"gone\"}\n{\"token_id\":\"live\",\"path\":\"PLACEHOLDER\"}\n{\"token_name\":\"old-2\"}\n";
        std::fs::write(&path, data).unwrap();
        let rotated = suffix(&path, 1);
        std::fs::create_dir(&rotated).unwrap();
        let (log, _) = Audit::new(path.clone(), 1024, 3);
        log.protect_secret("PLACEHOLDER");
        let before = log.recent(None, 100).last_seq;
        let ids = ["live".to_string()].into();
        let clean = || log.prune_deleted_muse_entries(&ids, || Ok(()));
        assert!(clean().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), data);
        assert!(!log.recent(Some(before), 100).gap);
        std::fs::remove_dir(&rotated).unwrap();
        std::fs::write(&rotated, data).unwrap();
        FAIL_AFTER.with(|f| f.set(Some(1)));
        assert!(clean().is_err());
        FAIL_AFTER.with(|f| f.set(None));
        let current = log.recent(Some(before), 100);
        assert!(current.gap && current.error.is_some());
        assert_eq!(current.entries.len(), 5);
        assert!(
            current
                .entries
                .iter()
                .all(|e| !e.text.contains("PLACEHOLDER"))
        );
        assert_eq!(log.export_snapshot(true).entries.len(), 5);
        assert_eq!(clean(), Ok(1));
        assert_eq!(clean(), Ok(0));
        assert_eq!(log.recent(None, 100).entries.len(), 4);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn log_path_swapped_for_symlink_cannot_be_pruned_or_appended() {
        let dir = std::env::temp_dir().join(super::super::token::generate());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.log");
        let other = dir.join("other");
        let (log, _) = Audit::new(path.clone(), 1024, 3);
        let original = r#"{"token_id":"gone"}"#;
        std::fs::write(&other, original).unwrap();
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(
            log.prune_deleted_muse_entries(&Default::default(), || Ok(()))
                .is_err()
        );
        log.append("kept in memory".into());
        assert!(!log.recent(None, 1).entries[0].persisted);
        assert_eq!(std::fs::read_to_string(&other).unwrap(), original);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn prune_rejects_replaced_path_and_concurrent_append() {
        let dir = std::env::temp_dir().join(super::super::token::generate());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.log");
        std::fs::write(&path, r#"{"token_id":"gone"}"#).unwrap();
        let (log, _) = Audit::new(path.clone(), 1024, 3);
        assert!(
            log.prune_deleted_muse_entries(&Default::default(), || {
                log.append("system".into());
                Ok(())
            })
            .is_err()
        );
        assert!(
            log.prune_deleted_muse_entries(&Default::default(), || {
                std::fs::rename(&path, dir.join("old")).unwrap();
                std::fs::write(&path, "new").unwrap();
                Ok(())
            })
            .is_err()
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        #[cfg(unix)]
        {
            let archive = suffix(&path, 1);
            std::os::unix::fs::symlink(dir.join("old"), &archive).unwrap();
            assert!(
                log.prune_deleted_muse_entries(&Default::default(), || Ok(()))
                    .is_err()
            );
            assert!(std::fs::read_to_string(&archive).unwrap().contains("gone"));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(all(test, unix))]
mod pressure_tests {
    use super::*;
    #[test]
    #[ignore = "synthetic I/O and memory benchmark"]
    fn log_pressure() {
        let dir =
            std::env::temp_dir().join(format!("muse-bench-{}", crate::core::token::generate()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut logs = vec![];
        for kind in ["audit", "runtime"] {
            let path = dir.join(kind);
            for n in 0..=3 {
                let mut f = io::BufWriter::new(
                    std::fs::File::create(if n == 0 {
                        path.clone()
                    } else {
                        suffix(&path, n)
                    })
                    .unwrap(),
                );
                for k in 0..12000 {
                    let padding = "x".repeat(if k % 100 == 0 { 3900 } else { 216 });
                    if kind == "audit" {
                        writeln!(f,r#"{{"ts":"2026-12-12T00:00:00Z","token_id":"{}","method":"GET","path":"/{n}/{k}/{padding}","code":200}}"#,if k%2==0 {"gone"} else {"kept"}).unwrap();
                    } else {
                        writeln!(f,r#"{{"ts":"2026-12-12T00:00:00Z","level":"info","message":"{n}/{k}/{padding}"}}"#).unwrap();
                    }
                }
            }
            logs.push(Audit::with_kind(path, 10 * 1024 * 1024, 3, kind).0);
        }
        let start = std::time::Instant::now();
        let history = crate::log_history::History::default();
        let cancel = history.begin("test".into());
        let summary = history.load(cancel, [&logs[0], &logs[1]]).unwrap();
        let filter = crate::log_history::Filter::all_for_test();
        let preview = history.preview(&filter).unwrap();
        assert_eq!(preview.count, 96000);
        let ipc = serde_json::to_vec(&(summary, preview)).unwrap().len();
        let elapsed = start.elapsed();
        let mut usage = unsafe { std::mem::zeroed::<libc::rusage>() };
        unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
        println!(
            "bench ipc={ipc} elapsed={elapsed:?} peak={}",
            usage.ru_maxrss
        );
        let timer = std::time::Instant::now();
        let mut file = std::fs::File::create(dir.join("test.jsonl")).unwrap();
        history
            .get("test")
            .unwrap()
            .write(&filter, "jsonl", &mut file, |chunk| {
                let clean = logs[1].redact_text(&logs[0].redact_text(chunk));
                redact_export_private(&clean, &["synthetic-host".into()])
            })
            .unwrap();
        file.sync_all().unwrap();
        let bytes = file.metadata().unwrap().len();
        assert!((31 * 1024 * 1024..=32 * 1024 * 1024).contains(&bytes));
        unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
        println!(
            "bytes={bytes} write={:?} peak={}",
            timer.elapsed(),
            usage.ru_maxrss
        );
        history.close(None);
        std::thread::scope(|scope| {
            let cancel = history.begin("cancel".into());
            let t = scope.spawn(|| history.load(cancel, [&logs[0], &logs[1]]));
            std::thread::sleep(std::time::Duration::from_millis(25));
            let start = std::time::Instant::now();
            history.close(None);
            assert!(t.join().unwrap().is_err());
            println!("cancel={:?}", start.elapsed());
        });
        let log = &logs[0];
        std::thread::scope(|s| {
            let start = std::time::Instant::now();
            let task =
                s.spawn(|| log.prune_deleted_muse_entries(&["kept".into()].into(), || Ok(())));
            std::thread::sleep(std::time::Duration::from_millis(25));
            let wait = std::time::Instant::now();
            log.append(r#"{"token_id":"kept","path":"write"}"#.into());
            let write = wait.elapsed();
            let result = task.join().unwrap();
            if result.is_err() {
                assert_eq!(
                    log.prune_deleted_muse_entries(&["kept".into()].into(), || Ok(())),
                    Ok(24000)
                );
            }
            println!(
                "prune={result:?} total={:?} writer={write:?}",
                start.elapsed()
            );
        });
        std::fs::remove_dir_all(dir).unwrap();
    }
}
