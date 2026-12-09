//! Persistent, rotating runtime and crash logger for Tonebox.
//!
//! Writes timestamped events into `%APPDATA%\tonebox\tonebox.log` (Windows) or
//! `~/.config/tonebox/tonebox.log` (Linux), keeps an in-memory ring buffer of
//! recent lines for instant inspection, and installs a panic hook so crashes are
//! saved to `tonebox-crash.log` for the next launch.

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_RING_LINES: usize = 400;
const MAX_LOG_BYTES: u64 = 512 * 1024;

static RING: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
static FILE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static INITIALIZED: OnceLock<()> = OnceLock::new();

fn ring() -> &'static Mutex<VecDeque<String>> {
    RING.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_RING_LINES)))
}

fn file_lock() -> &'static Mutex<()> {
    FILE_LOCK.get_or_init(|| Mutex::new(()))
}

pub fn log_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("tonebox")
}

pub fn log_path() -> PathBuf {
    log_dir().join("tonebox.log")
}

pub fn prev_log_path() -> PathBuf {
    log_dir().join("tonebox.prev.log")
}

pub fn crash_log_path() -> PathBuf {
    log_dir().join("tonebox-crash.log")
}

/// Initializes the logger and installs a panic hook that writes crash details to disk.
pub fn init() {
    INITIALIZED.get_or_init(|| {
        let _ = fs::create_dir_all(log_dir());
        rotate_if_large();
        retire_old_format_log();
        log(
            "INFO",
            &format!(
                "=== Tonebox v{} started ({}/{}) ===",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
        );

        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let loc = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown location".into());
            let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "non-string panic payload".into()
            };
            let stamp = now_utc_string();
            let entry = format!(
                "[{stamp}] [PANIC] Tonebox v{} crashed at {loc}: {payload}\n",
                env!("CARGO_PKG_VERSION")
            );
            log("PANIC", &format!("at {loc}: {payload}"));
            let _ = fs::create_dir_all(log_dir());
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(crash_log_path()) {
                let _ = f.write_all(entry.as_bytes());
            }
            prev_hook(info);
        }));
    });
}

/// Records a timestamped log line into both the in-memory ring buffer and `tonebox.log`.
pub fn log(level: &str, message: &str) {
    let clean = message.replace('\r', " ").replace('\n', " | ");
    let line = format!("[{}] [{}] {}", now_utc_string(), level, clean);

    if let Ok(mut q) = ring().lock() {
        if q.len() >= MAX_RING_LINES {
            q.pop_front();
        }
        q.push_back(line.clone());
    }

    if let Ok(_guard) = file_lock().lock() {
        let dir = log_dir();
        if fs::create_dir_all(&dir).is_ok() {
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path()) {
                let _ = writeln!(f, "{line}");
            }
        }
    }
}

pub fn info(msg: &str) {
    log("INFO", msg);
}

pub fn warn(msg: &str) {
    log("WARN", msg);
}

pub fn error(msg: &str) {
    log("ERROR", msg);
}

/// Returns the recent in-memory session log lines as a single string.
pub fn recent_session_log() -> String {
    match ring().lock() {
        Ok(q) => q.iter().cloned().collect::<Vec<_>>().join("\n"),
        Err(_) => String::new(),
    }
}

/// Tonebox 0.1.3 and earlier wrote `[ 12.345 s] ...` lines and a frame counter per frame. A log like
/// that is noise in an issue, so it becomes `tonebox.prev.log` once and the new format starts fresh.
fn retire_old_format_log() {
    if let Ok(_guard) = file_lock().lock() {
        let p = log_path();
        let Ok(text) = fs::read_to_string(&p) else { return };
        let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        if !first.is_empty() && !first.starts_with("[20") {
            let _ = fs::rename(&p, prev_log_path());
        }
    }
}

fn rotate_if_large() {
    if let Ok(_guard) = file_lock().lock() {
        let p = log_path();
        if let Ok(meta) = fs::metadata(&p) {
            if meta.len() >= MAX_LOG_BYTES {
                let _ = fs::rename(&p, prev_log_path());
            }
        }
    }
}

/// Pure-Rust UTC timestamp formatter (`YYYY-MM-DD HH:MM:SS UTC`).
pub fn now_utc_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let hour = sod / 3_600;
    let min = (sod % 3_600) / 60;
    let sec = sod % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02} UTC")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_date_matches_unix_epoch() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }
}
