//! Rolling thread-safe file logger with automatic path/token redaction.

use crate::config::LogLevel;
use crate::paths::{self, redact_sensitive_text};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 1024 * 1024; // 1 MiB rotation

static LOG_STATE: OnceLock<Mutex<LogLevel>> = OnceLock::new();

fn level_lock() -> &'static Mutex<LogLevel> {
    LOG_STATE.get_or_init(|| Mutex::new(LogLevel::Warn))
}

pub fn set_log_level(level: LogLevel) {
    if let Ok(mut g) = level_lock().lock() {
        *g = level;
    }
}

pub fn get_log_level() -> LogLevel {
    level_lock().lock().map(|g| *g).unwrap_or(LogLevel::Warn)
}

fn level_rank(l: LogLevel) -> u8 {
    match l {
        LogLevel::Off => 0,
        LogLevel::Error => 1,
        LogLevel::Warn => 2,
        LogLevel::Info => 3,
        LogLevel::Debug => 4,
    }
}

/// Logs a given `(module, msg)` once per process: for conditions hit on every popup open or frame.
/// A line filtered out by the current level is not remembered. Returns `true` if it was new.
pub fn log_once(level: LogLevel, module: &str, msg: &str) -> bool {
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let active = get_log_level();
    if active == LogLevel::Off || level_rank(level) > level_rank(active) {
        return false;
    }
    let key = format!("{module}: {msg}");
    {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if seen.contains(&key) || seen.len() >= MAX_ONCE_KEYS {
            return false;
        }
        seen.push(key);
    }
    log_msg(level, module, msg);
    true
}

const MAX_ONCE_KEYS: usize = 256;

pub fn log_msg(level: LogLevel, module: &str, msg: &str) {
    let active = get_log_level();
    if active == LogLevel::Off || level_rank(level) > level_rank(active) {
        return;
    }
    let p = paths::current_paths().log_file_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(&p) {
        if meta.len() >= MAX_LOG_BYTES {
            let rotated = p.with_extension("log.1");
            let _ = fs::remove_file(&rotated);
            let _ = fs::rename(&p, &rotated);
        }
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let tag = match level {
        LogLevel::Off => "OFF",
        LogLevel::Error => "ERROR",
        LogLevel::Warn => "WARN",
        LogLevel::Info => "INFO",
        LogLevel::Debug => "DEBUG",
    };
    let safe_msg = redact_sensitive_text(msg);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "[{ts}] [{tag}] [{module}] {safe_msg}");
    }
}

pub fn read_recent_logs(max_bytes: usize) -> String {
    let p = paths::current_paths().log_file_path();
    let Ok(text) = fs::read_to_string(&p) else {
        return String::new();
    };
    let redacted = redact_sensitive_text(&text);
    if redacted.len() <= max_bytes {
        redacted
    } else {
        let start = redacted.len() - max_bytes;
        let aligned = redacted
            .char_indices()
            .find(|(idx, _)| *idx >= start)
            .map(|(idx, _)| idx)
            .unwrap_or(start);
        redacted[aligned..].to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_once_skips_repeats_and_does_not_remember_filtered_lines() {
        // Debug is above the default `Warn` level: filtered, so not remembered.
        assert!(!log_once(LogLevel::Debug, "test", "log-once filtered"));
        assert!(log_once(LogLevel::Error, "test", "log-once filtered"));
        assert!(!log_once(LogLevel::Error, "test", "log-once filtered"));
        assert!(log_once(LogLevel::Error, "test", "log-once other"));
    }
}
