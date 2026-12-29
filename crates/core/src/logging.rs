//! Rolling thread-safe file logger with automatic path/token redaction.

use crate::config::LogLevel;
use crate::paths::{self, redact_sensitive_text};
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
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
    let tail = read_tail(&paths::current_paths().log_file_path(), max_bytes as u64);
    redact_sensitive_text(&tail.unwrap_or_default())
}

/// The whole lines in the last `max` bytes. Half a line could hide a token from the redaction.
fn read_tail(path: &Path, max: u64) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(max);
    // One byte earlier: a line that begins exactly at `start` is whole.
    file.seek(SeekFrom::Start(start.saturating_sub(1)))?;
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes)?;
    if start > 0 {
        let line = bytes.iter().position(|b| *b == b'\n');
        bytes.drain(..line.map_or(bytes.len(), |at| at + 1));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_tail_has_only_whole_lines() {
        let path = std::env::temp_dir().join(format!("glass_tail_{}", std::process::id()));
        fs::write(&path, "перший\nдругий\n").unwrap();
        let second = "другий\n".len() as u64;
        assert_eq!(read_tail(&path, 1000).unwrap(), "перший\nдругий\n");
        assert_eq!(read_tail(&path, second).unwrap(), "другий\n");
        assert_eq!(read_tail(&path, second + 3).unwrap(), "другий\n");
        assert_eq!(read_tail(&path, second - 1).unwrap(), "");
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn log_once_skips_repeats_and_does_not_remember_filtered_lines() {
        // Debug is above the default `Warn` level: filtered, so not remembered.
        assert!(!log_once(LogLevel::Debug, "test", "log-once filtered"));
        assert!(log_once(LogLevel::Error, "test", "log-once filtered"));
        assert!(!log_once(LogLevel::Error, "test", "log-once filtered"));
        assert!(log_once(LogLevel::Error, "test", "log-once other"));
    }
}
