//! Built-in one-click GitHub Issue log reporter for Tonebox.
//!
//! Automatically collects Tonebox runtime/crash logs, settings, Spicetify setup,
//! and bridge status, redacts private data (usernames, tokens, emails, IPs),
//! formats a structured AI-agent-ready issue (`tonebox-issue-v1`), and submits
//! it to `GekkeTovie/tonebox` via GitHub API token, Relay webhook, `gh` CLI, or
//! pre-filled browser fallback.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::logger;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const DEFAULT_REPO: &str = "GekkeTovie/tonebox";

/// Optional build-time default relay endpoint (e.g. `TONEBOX_LOG_RELAY_URL=https://...`).
pub const BUILTIN_RELAY_URL: Option<&str> = option_env!("TONEBOX_LOG_RELAY_URL");
pub const BUILTIN_RELAY_KEY: Option<&str> = option_env!("TONEBOX_LOG_RELAY_KEY");

// ------------------------------------------------------------------ Redaction

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RedactionOptions {
    pub mask_usernames: bool,
    pub mask_tokens: bool,
    pub mask_emails: bool,
    pub mask_ips: bool,
}

impl Default for RedactionOptions {
    fn default() -> Self {
        Self {
            mask_usernames: true,
            mask_tokens: true,
            mask_emails: true,
            mask_ips: true,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RedactionStats {
    pub usernames: usize,
    pub tokens: usize,
    pub emails: usize,
    pub ips: usize,
}

impl RedactionStats {
    pub fn total(&self) -> usize {
        self.usernames + self.tokens + self.emails + self.ips
    }

    pub fn merge(&mut self, other: &RedactionStats) {
        self.usernames += other.usernames;
        self.tokens += other.tokens;
        self.emails += other.emails;
        self.ips += other.ips;
    }
}

pub fn redact_text(input: &str, opts: &RedactionOptions) -> (String, RedactionStats) {
    let mut stats = RedactionStats::default();
    let mut text = input.to_string();

    if opts.mask_tokens {
        text = redact_tokens(&text, &mut stats.tokens);
    }
    if opts.mask_usernames {
        text = redact_paths_and_usernames(&text, &mut stats.usernames);
    }
    if opts.mask_emails {
        text = redact_emails(&text, &mut stats.emails);
    }
    if opts.mask_ips {
        text = redact_ips(&text, &mut stats.ips);
    }

    (text, stats)
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+' | b'/' | b'=')
}

fn redact_tokens(input: &str, count: &mut usize) -> String {
    let prefixes = [
        "github_pat_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "sk-proj-",
        "sk-ant-",
        "sk-",
        "eyJhbGci",
    ];
    let kv_keys = [
        "sp_dc=",
        "access_token=",
        "refresh_token=",
        "client_secret=",
        "api_key=",
        "apikey=",
    ];

    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let rest = &input[i..];

        if starts_with_ignore_ascii_case(rest, "bearer ") {
            let after = &rest[7..];
            let tok_len = after.bytes().take_while(|&b| is_token_char(b)).count();
            if tok_len >= 10 {
                out.push_str(&rest[..7]);
                out.push_str("<TOKEN>");
                *count += 1;
                i += 7 + tok_len;
                continue;
            }
        }

        let mut matched_kv = false;
        for key in kv_keys {
            if starts_with_ignore_ascii_case(rest, key) {
                let after = &rest[key.len()..];
                let tok_len = after.bytes().take_while(|&b| is_token_char(b)).count();
                if tok_len >= 6 {
                    out.push_str(&rest[..key.len()]);
                    out.push_str("<SECRET>");
                    *count += 1;
                    i += key.len() + tok_len;
                    matched_kv = true;
                    break;
                }
            }
        }
        if matched_kv {
            continue;
        }

        let mut matched_pref = false;
        for pref in prefixes {
            if rest.starts_with(pref) {
                let tok_len = rest.bytes().take_while(|&b| is_token_char(b)).count();
                if tok_len >= pref.len() + 8 {
                    out.push_str("<TOKEN>");
                    *count += 1;
                    i += tok_len;
                    matched_pref = true;
                    break;
                }
            }
        }
        if matched_pref {
            continue;
        }

        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_paths_and_usernames(input: &str, count: &mut usize) -> String {
    let mut text = redact_path_segment(input, "\\Users\\", '\\', count);
    text = redact_path_segment(&text, "/Users/", '/', count);
    text = redact_path_segment(&text, "/home/", '/', count);

    if let Some(user) = std::env::var("USERNAME")
        .ok()
        .or_else(|| std::env::var("USER").ok())
        .filter(|u| u.len() >= 3)
    {
        text = replace_word_case_insensitive(&text, &user, "<USER>", count);
    }
    text
}

fn redact_path_segment(input: &str, marker: &str, sep: char, count: &mut usize) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let marker_lower = marker.to_ascii_lowercase();

    while let Some(pos) = find_ignore_ascii_case(rest, &marker_lower) {
        out.push_str(&rest[..pos + marker.len()]);
        let after = &rest[pos + marker.len()..];
        let seg_len = after
            .find(|c: char| {
                c == sep
                    || c == '/'
                    || c == '\\'
                    || c.is_whitespace()
                    || matches!(c, '"' | '\'' | ')' | ']' | ',' | ';')
            })
            .unwrap_or(after.len());
        let seg = &after[..seg_len];
        let seg_lower = seg.to_ascii_lowercase();
        let skip = seg.is_empty()
            || seg == "<USER>"
            || matches!(seg_lower.as_str(), "public" | "default" | "all users" | "shared");
        if skip {
            out.push_str(seg);
        } else {
            out.push_str("<USER>");
            *count += 1;
        }
        rest = &after[seg_len..];
    }
    out.push_str(rest);
    out
}

fn replace_word_case_insensitive(input: &str, needle: &str, replacement: &str, count: &mut usize) -> String {
    let needle_lower = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut idx = 0;

    while idx < input.len() {
        let rest = &input[idx..];
        if starts_with_ignore_ascii_case(rest, &needle_lower) {
            let prev_ok = idx == 0
                || !input[..idx]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric());
            let after_idx = idx + needle.len();
            let next_ok = after_idx >= input.len()
                || !input[after_idx..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric());
            if prev_ok && next_ok {
                out.push_str(replacement);
                *count += 1;
                idx = after_idx;
                continue;
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        idx += ch.len_utf8();
    }
    out
}

fn redact_emails(input: &str, count: &mut usize) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_end = 0;
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'@' {
            let mut start = i;
            while start > last_end && is_email_local(bytes[start - 1]) {
                start -= 1;
            }
            let mut end = i + 1;
            while end < bytes.len() && is_email_domain(bytes[end]) {
                end += 1;
            }
            let local = &input[start..i];
            let domain = input[i + 1..end].trim_end_matches('.');
            let real_end = i + 1 + domain.len();

            if !local.is_empty()
                && domain.contains('.')
                && domain.len() >= 4
                && domain
                    .rsplit_once('.')
                    .is_some_and(|(_, tld)| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()))
            {
                out.push_str(&input[last_end..start]);
                out.push_str("<EMAIL>");
                *count += 1;
                last_end = real_end;
                i = real_end;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&input[last_end..]);
    out
}

fn is_email_local(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-')
}

fn is_email_domain(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')
}

fn redact_ips(input: &str, count: &mut usize) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let prev_is_ident = i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'.');
            if !prev_is_ident {
                if let Some((ip_len, ip_str)) = parse_ipv4(&input[i..]) {
                    let after_ok = i + ip_len >= bytes.len()
                        || !(bytes[i + ip_len].is_ascii_alphanumeric() || bytes[i + ip_len] == b'.');
                    if after_ok && ip_str != "127.0.0.1" && ip_str != "0.0.0.0" {
                        out.push_str("<IP>");
                        *count += 1;
                        i += ip_len;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_ipv4(s: &str) -> Option<(usize, &str)> {
    let mut idx = 0;
    let bytes = s.as_bytes();
    for part in 0..4 {
        let start = idx;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() && idx - start < 3 {
            idx += 1;
        }
        if idx == start {
            return None;
        }
        let num: u16 = s[start..idx].parse().ok()?;
        if num > 255 {
            return None;
        }
        if part < 3 {
            if idx >= bytes.len() || bytes[idx] != b'.' {
                return None;
            }
            idx += 1;
        }
    }
    Some((idx, &s[..idx]))
}

fn starts_with_ignore_ascii_case(haystack: &str, needle_lower: &str) -> bool {
    haystack.len() >= needle_lower.len()
        && haystack.as_bytes()[..needle_lower.len()]
            .iter()
            .zip(needle_lower.as_bytes())
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
}

fn find_ignore_ascii_case(haystack: &str, needle_lower: &str) -> Option<usize> {
    if needle_lower.is_empty() || haystack.len() < needle_lower.len() {
        return None;
    }
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    for i in 0..=(h.len() - n.len()) {
        if h[i..i + n.len()]
            .iter()
            .zip(n)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
        {
            return Some(i);
        }
    }
    None
}

// ------------------------------------------------------------------ Collector

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionStatus {
    Ok,
    Warning,
    Missing,
}

#[derive(Clone, Debug)]
pub struct LogSection {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub status: SectionStatus,
    pub included: bool,
    pub raw_content: String,
    pub source_path: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DiagnosticsBundle {
    pub collected_at_utc: String,
    pub os_name: String,
    pub arch: String,
    pub tonebox_version: String,
    pub spicetify_theme: String,
    pub spicetify_scheme: String,
    pub bridge_port: u16,
    pub bridge_reachable: bool,
    pub sections: Vec<LogSection>,
}

impl Default for DiagnosticsBundle {
    fn default() -> Self {
        Self {
            collected_at_utc: logger::now_utc_string(),
            os_name: os_display_name(),
            arch: std::env::consts::ARCH.into(),
            tonebox_version: env!("CARGO_PKG_VERSION").into(),
            spicetify_theme: "default".into(),
            spicetify_scheme: "default".into(),
            bridge_port: 9222,
            bridge_reachable: false,
            sections: Vec::new(),
        }
    }
}

pub fn collect_diagnostics(bridge_port: u16, conn_summary: &str) -> DiagnosticsBundle {
    let config_dir = logger::log_dir();
    let cache_dir = dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("tonebox");
    let spicetify_cfg = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("spicetify")
        .join("config-xpui.ini");

    let mut bundle = DiagnosticsBundle {
        collected_at_utc: logger::now_utc_string(),
        os_name: os_display_name(),
        arch: std::env::consts::ARCH.into(),
        tonebox_version: env!("CARGO_PKG_VERSION").into(),
        bridge_port,
        ..Default::default()
    };

    // 1. Live Tonebox runtime & crash logs
    let runtime_log_sec = collect_tonebox_runtime_logs();

    // 2. Tonebox settings & custom CSS/JS
    let (s_theme, s_scheme, settings_sec) = collect_tonebox_settings(&config_dir, &cache_dir);

    // 3. Spicetify config & extensions
    let (sp_theme, sp_scheme, sp_sec) = collect_spicetify(&spicetify_cfg);
    bundle.spicetify_theme = if !sp_theme.is_empty() {
        sp_theme
    } else if !s_theme.is_empty() {
        s_theme
    } else {
        "default".into()
    };
    bundle.spicetify_scheme = if !sp_scheme.is_empty() {
        sp_scheme
    } else if !s_scheme.is_empty() {
        s_scheme
    } else {
        "default".into()
    };

    // 4. Environment & Spotify bridge diagnostics
    let addr = SocketAddr::from(([127, 0, 0, 1], bridge_port));
    let bridge_ok = TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok();
    bundle.bridge_reachable = bridge_ok;
    let env_sec = collect_environment_section(&bundle, conn_summary);

    // 5. OS Crash / Application Event logs (Windows)
    let os_sec = collect_os_crash_logs();

    bundle.sections = vec![runtime_log_sec, env_sec, settings_sec, sp_sec, os_sec];
    bundle
}

fn collect_tonebox_runtime_logs() -> LogSection {
    let mut parts = Vec::new();
    let mut has_crash = false;

    let crash_path = logger::crash_log_path();
    if let Ok(crash) = fs::read_to_string(&crash_path) {
        if !crash.trim().is_empty() {
            has_crash = true;
            parts.push(format!(
                "=== tonebox-crash.log ===\n{}",
                tail_lines(&crash, 120, 10_000)
            ));
        }
    }

    let log_path = logger::log_path();
    if let Ok(disk_log) = fs::read_to_string(&log_path) {
        if !disk_log.trim().is_empty() {
            parts.push(format!(
                "=== tonebox.log (recent) ===\n{}",
                tail_lines(&disk_log, 220, 18_000)
            ));
        }
    } else {
        let mem = logger::recent_session_log();
        if !mem.trim().is_empty() {
            parts.push(format!("=== Active session log ===\n{mem}"));
        }
    }

    if parts.is_empty() {
        return LogSection {
            id: "tonebox_log".into(),
            title: "Tonebox Runtime & Crash Logs".into(),
            subtitle: "Session active (no errors recorded yet)".into(),
            status: SectionStatus::Ok,
            included: true,
            raw_content: "No log lines written yet in this session.".into(),
            source_path: Some(log_path.display().to_string()),
        };
    }

    let body = parts.join("\n\n");
    let line_count = body.lines().count();
    LogSection {
        id: "tonebox_log".into(),
        title: "Tonebox Runtime & Crash Logs".into(),
        subtitle: if has_crash {
            format!("Crash log found · {line_count} lines")
        } else {
            format!("{line_count} recent runtime lines")
        },
        status: if has_crash { SectionStatus::Warning } else { SectionStatus::Ok },
        included: true,
        raw_content: body,
        source_path: Some(log_path.display().to_string()),
    }
}

fn collect_environment_section(bundle: &DiagnosticsBundle, conn_summary: &str) -> LogSection {
    let mut lines = vec![
        format!("Tonebox version: {}", bundle.tonebox_version),
        format!("OS: {} ({})", bundle.os_name, bundle.arch),
        format!("Collected (UTC): {}", bundle.collected_at_utc),
        format!("Bridge state: {conn_summary}"),
        format!(
            "Spotify CDP bridge (127.0.0.1:{}): {}",
            bundle.bridge_port,
            if bundle.bridge_reachable { "reachable" } else { "unreachable" }
        ),
        format!("Theme: {} ({})", bundle.spicetify_theme, bundle.spicetify_scheme),
    ];

    #[cfg(target_os = "windows")]
    if let Ok(out) = silent_command("tasklist").args(["/FO", "CSV", "/NH"]).output() {
        let text = String::from_utf8_lossy(&out.stdout);
        let matching: Vec<String> = text
            .lines()
            .filter(|l| {
                let low = l.to_ascii_lowercase();
                low.contains("tonebox.exe") || low.contains("spotify.exe")
            })
            .take(12)
            .map(|l| l.trim().to_string())
            .collect();
        if !matching.is_empty() {
            lines.push("\n--- Active processes ---".into());
            lines.extend(matching);
        }
    }

    LogSection {
        id: "environment".into(),
        title: "System & Spotify Bridge".into(),
        subtitle: format!(
            "{} · v{} · Bridge {}",
            bundle.os_name,
            bundle.tonebox_version,
            if bundle.bridge_reachable { "online" } else { "offline" }
        ),
        status: if bundle.bridge_reachable {
            SectionStatus::Ok
        } else {
            SectionStatus::Warning
        },
        included: true,
        raw_content: lines.join("\n"),
        source_path: None,
    }
}

fn collect_tonebox_settings(config_dir: &Path, cache_dir: &Path) -> (String, String, LogSection) {
    let settings_path = config_dir.join("settings.json");
    let mut theme = String::new();
    let mut scheme = String::new();
    let mut lines = Vec::new();
    let mut status = SectionStatus::Ok;

    match fs::read_to_string(&settings_path) {
        Ok(content) => {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(t) = val.get("theme").and_then(|v| v.as_str()) {
                    theme = t.to_string();
                }
                if let Some(s) = val.get("scheme").and_then(|v| v.as_str()) {
                    scheme = s.to_string();
                }
                lines.push("--- settings.json ---".into());
                lines.push(serde_json::to_string_pretty(&val).unwrap_or(content));
            } else {
                status = SectionStatus::Warning;
                lines.push("--- settings.json (invalid JSON) ---".into());
                lines.push(tail_lines(&content, 60, 6_000));
            }
        }
        Err(_) => {
            status = SectionStatus::Missing;
            lines.push("settings.json not found yet (using defaults).".into());
        }
    }

    for custom_file in ["custom.css", "custom.js"] {
        let p = config_dir.join(custom_file);
        if let Ok(meta) = fs::metadata(&p) {
            lines.push(format!("\n{custom_file}: present ({} bytes)", meta.len()));
            if let Ok(body) = fs::read_to_string(&p) {
                if !body.trim().is_empty() {
                    lines.push(tail_lines(&body, 30, 2_500));
                }
            }
        }
    }

    let session_path = cache_dir.join("session.json");
    if let Ok(meta) = fs::metadata(&session_path) {
        lines.push(format!("\nsession.json cache: {:.1} KB", meta.len() as f64 / 1024.0));
    }

    let subtitle = if !theme.is_empty() {
        format!("Theme: {theme} ({})", if scheme.is_empty() { "default" } else { &scheme })
    } else if status == SectionStatus::Missing {
        "Default settings".into()
    } else {
        "Loaded settings.json".into()
    };

    let section = LogSection {
        id: "settings".into(),
        title: "Tonebox Settings & Custom CSS/JS".into(),
        subtitle,
        status,
        included: true,
        raw_content: lines.join("\n"),
        source_path: Some(settings_path.display().to_string()),
    };
    (theme, scheme, section)
}

fn collect_spicetify(config_path: &Path) -> (String, String, LogSection) {
    let mut theme = String::new();
    let mut scheme = String::new();
    let mut lines = Vec::new();
    let mut status = SectionStatus::Ok;

    if let Ok(out) = silent_command("spicetify").arg("-v").output() {
        if out.status.success() {
            let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !ver.is_empty() {
                lines.push(format!("Spicetify CLI version: {ver}"));
            }
        }
    }

    match fs::read_to_string(config_path) {
        Ok(content) => {
            let mut kv = BTreeMap::new();
            for line in content.lines() {
                let l = line.trim();
                if l.is_empty() || l.starts_with(';') || l.starts_with('#') || l.starts_with('[') {
                    continue;
                }
                if let Some((k, v)) = l.split_once('=') {
                    kv.insert(k.trim().to_string(), v.trim().to_string());
                }
            }
            if let Some(t) = kv.get("current_theme") {
                theme = t.clone();
            }
            if let Some(s) = kv.get("color_scheme") {
                scheme = s.clone();
            }
            lines.push("--- config-xpui.ini ---".into());
            lines.push(tail_lines(&content, 100, 10_000));
        }
        Err(_) => {
            status = SectionStatus::Warning;
            lines.push("Spicetify config-xpui.ini not found.".into());
        }
    }

    let subtitle = if status == SectionStatus::Ok {
        format!("Theme: {}", if theme.is_empty() { "default" } else { &theme })
    } else {
        "Spicetify config not found".into()
    };

    let sec = LogSection {
        id: "spicetify".into(),
        title: "Spicetify Config & Extensions".into(),
        subtitle,
        status,
        included: true,
        raw_content: lines.join("\n"),
        source_path: Some(config_path.display().to_string()),
    };
    (theme, scheme, sec)
}

fn collect_os_crash_logs() -> LogSection {
    #[cfg(target_os = "windows")]
    {
        if let Ok(output) = silent_command("wevtutil")
            .args([
                "qe",
                "Application",
                "/q:*[System[(Level=1 or Level=2)]]",
                "/c:30",
                "/rd:true",
                "/f:text",
            ])
            .output()
        {
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout);
                let mut matched = Vec::new();
                for block in raw.split("Event[") {
                    let lower = block.to_ascii_lowercase();
                    if lower.contains("tonebox") || lower.contains("spotify") || lower.contains("spicetify") {
                        matched.push(format!("Event[{}", block.trim()));
                        if matched.len() >= 5 {
                            break;
                        }
                    }
                }
                if !matched.is_empty() {
                    return LogSection {
                        id: "os_events".into(),
                        title: "Windows Crash & Error Events".into(),
                        subtitle: format!("{} Tonebox/Spotify event(s) found", matched.len()),
                        status: SectionStatus::Warning,
                        included: true,
                        raw_content: tail_lines(&matched.join("\n\n---\n\n"), 150, 12_000),
                        source_path: Some("Windows Event Viewer -> Application".into()),
                    };
                }
            }
        }
    }

    LogSection {
        id: "os_events".into(),
        title: "OS Crash Logs".into(),
        subtitle: "No recent Tonebox/Spotify OS crashes found".into(),
        status: SectionStatus::Ok,
        included: false,
        raw_content: "No recent Tonebox or Spotify application crashes found in OS event logs.".into(),
        source_path: None,
    }
}

fn tail_lines(text: &str, max_lines: usize, max_bytes: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    let mut joined = lines[start..].join("\n");
    if joined.len() > max_bytes {
        let mut cut = joined.len() - max_bytes;
        while !joined.is_char_boundary(cut) && cut < joined.len() {
            cut += 1;
        }
        joined = format!("...(truncated)...\n{}", &joined[cut..]);
    }
    joined
}

fn os_display_name() -> String {
    match std::env::consts::OS {
        "windows" => "Windows".into(),
        "linux" => "Linux".into(),
        "macos" => "macOS".into(),
        other => other.into(),
    }
}

// ------------------------------------------------------------------ Issue Formatting

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssueCategory {
    Crash,
    Playback,
    Spicetify,
    Updater,
    Performance,
    Other,
}

impl IssueCategory {
    pub const ALL: [Self; 6] = [
        Self::Crash,
        Self::Playback,
        Self::Spicetify,
        Self::Updater,
        Self::Performance,
        Self::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Crash => "Crash / Freeze",
            Self::Playback => "Playback / Bridge",
            Self::Spicetify => "Theme / Spicetify",
            Self::Updater => "Updater / Install",
            Self::Performance => "CPU / Memory",
            Self::Other => "Other",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::Crash => "crash",
            Self::Playback => "playback",
            Self::Spicetify => "spicetify",
            Self::Updater => "updater",
            Self::Performance => "performance",
            Self::Other => "other",
        }
    }

    pub fn suspected_files(self) -> &'static [&'static str] {
        match self {
            Self::Crash => &["src/main.rs", "src/app.rs", "src/engine.rs"],
            Self::Playback => &["src/bridge.rs", "src/bridge.js", "src/engine.rs"],
            Self::Spicetify => &["src/spicetify.rs", "src/custom.rs"],
            Self::Updater => &["src/updater.rs", "installer/src/main.rs"],
            Self::Performance => &["src/engine.rs", "src/app.rs", "src/images.rs"],
            Self::Other => &["src/app.rs", "src/main.rs"],
        }
    }

    pub fn default_summary(self) -> &'static str {
        match self {
            Self::Crash => "Tonebox crashed or froze unexpectedly",
            Self::Playback => "Spotify bridge or playback stopped responding",
            Self::Spicetify => "Spicetify theme or extension issue",
            Self::Updater => "Tonebox update or installer issue",
            Self::Performance => "High CPU or memory usage in Tonebox",
            Self::Other => "Automatic Tonebox log report",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Blocker,
    Major,
    Minor,
}

impl Severity {
    pub const ALL: [Self; 3] = [Self::Blocker, Self::Major, Self::Minor];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blocker => "High (unusable)",
            Self::Major => "Normal",
            Self::Minor => "Low",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::Blocker => "blocker",
            Self::Major => "major",
            Self::Minor => "minor",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ReportDraft {
    pub category: IssueCategory,
    pub severity: Severity,
    pub title: String,
    pub description: String,
    pub steps: String,
}

impl Default for ReportDraft {
    fn default() -> Self {
        Self {
            category: IssueCategory::Playback,
            severity: Severity::Major,
            title: String::new(),
            description: String::new(),
            steps: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct BuiltIssue {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    pub redaction_stats: RedactionStats,
    pub included_sections: usize,
}

pub fn build_issue(
    cfg: &ReporterConfig,
    draft: &ReportDraft,
    bundle: &DiagnosticsBundle,
) -> BuiltIssue {
    let mut total_stats = RedactionStats::default();

    let raw_summary = if draft.title.trim().is_empty() {
        draft.category.default_summary().to_string()
    } else {
        draft.title.trim().to_string()
    };
    let (clean_summary, s_stats) = redact_text(&raw_summary, &cfg.redaction);
    total_stats.merge(&s_stats);

    let full_title = format!("[Auto-Log][{}] {}", draft.category.tag(), clean_summary);

    let (clean_desc, d_stats) = redact_text(draft.description.trim(), &cfg.redaction);
    total_stats.merge(&d_stats);

    let (clean_steps, st_stats) = redact_text(draft.steps.trim(), &cfg.redaction);
    total_stats.merge(&st_stats);

    let mut sanitized_sections = Vec::new();
    for sec in &bundle.sections {
        if !sec.included {
            continue;
        }
        let (clean_body, sec_stats) = redact_text(&sec.raw_content, &cfg.redaction);
        total_stats.merge(&sec_stats);
        let clean_sub = redact_text(&sec.subtitle, &cfg.redaction).0;
        sanitized_sections.push((sec.title.clone(), clean_sub, clean_body));
    }

    let suspected = draft.category.suspected_files();
    let meta_json = json!({
        "schema": "tonebox-issue-v1",
        "repo": cfg.repo,
        "category": draft.category.tag(),
        "severity": draft.severity.tag(),
        "collected_at_utc": bundle.collected_at_utc,
        "environment": {
            "os": bundle.os_name,
            "arch": bundle.arch,
            "tonebox_version": bundle.tonebox_version,
            "spicetify_theme": bundle.spicetify_theme,
            "spicetify_scheme": bundle.spicetify_scheme,
            "bridge_port": bundle.bridge_port,
            "bridge_reachable": bundle.bridge_reachable
        },
        "suspected_files": suspected,
        "privacy": {
            "redacted_items": total_stats.total(),
            "usernames": total_stats.usernames,
            "tokens": total_stats.tokens,
            "emails": total_stats.emails,
            "ips": total_stats.ips
        }
    });

    let mut md = String::with_capacity(4096);
    md.push_str("## Summary\n\n");
    if clean_desc.is_empty() {
        md.push_str("_Submitted with 1 click from Tonebox built-in Log Reporter._\n\n");
    } else {
        md.push_str(&clean_desc);
        md.push_str("\n\n");
    }

    if !clean_steps.is_empty() {
        md.push_str("### Steps to reproduce\n\n");
        md.push_str(&clean_steps);
        md.push_str("\n\n");
    }

    md.push_str("## AI-Agent Context (`tonebox-issue-v1`)\n\n");
    md.push_str("```json\n");
    md.push_str(&serde_json::to_string_pretty(&meta_json).unwrap_or_default());
    md.push_str("\n```\n\n");

    md.push_str("## Collected Logs\n\n");
    for (title, subtitle, content) in &sanitized_sections {
        md.push_str(&format!(
            "<details>\n<summary><strong>{}</strong> — {}</summary>\n\n```text\n{}\n```\n\n</details>\n\n",
            escape_html(title),
            escape_html(subtitle),
            content.trim()
        ));
    }

    if cfg.include_ai_hints {
        md.push_str("## AI-Agent Fix Checklist\n\n");
        md.push_str(&format!(
            "- **Suspected source files:** {}\n",
            suspected.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(", ")
        ));
        md.push_str("- Inspect the `tonebox-issue-v1` metadata and log sections above to identify the root cause.\n");
        md.push_str("- Add or update a targeted unit test covering the failure mode.\n");
        md.push_str("- Implement the smallest safe fix and open a PR referencing this issue.\n");
    }

    if md.len() > 60_000 {
        let mut cut = 59_500;
        while !md.is_char_boundary(cut) && cut > 0 {
            cut -= 1;
        }
        md.truncate(cut);
        md.push_str("\n\n...(truncated for GitHub issue length limit)...\n");
    }

    let mut labels = cfg.parsed_labels();
    if labels.is_empty() {
        labels.push("bug".into());
    }

    BuiltIssue {
        title: full_title,
        body: md,
        labels,
        redaction_stats: total_stats,
        included_sections: sanitized_sections.len(),
    }
}

pub fn build_browser_issue_url(repo: &str, issue: &BuiltIssue) -> (String, bool) {
    let clean_repo = repo.trim().trim_matches('/');
    let labels_joined = issue.labels.join(",");
    let mut body_for_url = issue.body.clone();
    let mut truncated = false;
    if body_for_url.len() > 3_200 {
        let mut cut = 3_000;
        while !body_for_url.is_char_boundary(cut) && cut > 0 {
            cut -= 1;
        }
        body_for_url.truncate(cut);
        body_for_url.push_str(
            "\n\n---\n> Full logs were copied to your clipboard — paste them here (Ctrl+V) if any lines were trimmed.\n",
        );
        truncated = true;
    }

    let url = format!(
        "https://github.com/{clean_repo}/issues/new?title={}&labels={}&body={}",
        percent_encode(&issue.title),
        percent_encode(&labels_joined),
        percent_encode(&body_for_url)
    );
    (url, truncated)
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// ------------------------------------------------------------------ Submission & Config

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubmitMode {
    Auto,
    GitHubCli,
    GitHubToken,
    RelayWebhook,
    Browser,
}

impl SubmitMode {
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::GitHubCli,
        Self::GitHubToken,
        Self::RelayWebhook,
        Self::Browser,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic (best available)",
            Self::GitHubCli => "GitHub CLI (gh)",
            Self::GitHubToken => "GitHub Token (direct API)",
            Self::RelayWebhook => "Relay server (no GitHub login needed)",
            Self::Browser => "Open in browser (GitHub form)",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::GitHubCli => "GitHub CLI",
            Self::GitHubToken => "GitHub API",
            Self::RelayWebhook => "Relay",
            Self::Browser => "Browser",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ReporterConfig {
    pub repo: String,
    pub mode: SubmitMode,
    pub github_token: String,
    pub relay_url: String,
    pub relay_secret: String,
    pub labels_csv: String,
    pub include_ai_hints: bool,
    pub redaction: RedactionOptions,
    pub history: Vec<HistoryEntry>,
}

impl Default for ReporterConfig {
    fn default() -> Self {
        Self {
            repo: DEFAULT_REPO.into(),
            mode: SubmitMode::Auto,
            github_token: String::new(),
            relay_url: BUILTIN_RELAY_URL.unwrap_or("").into(),
            relay_secret: BUILTIN_RELAY_KEY.unwrap_or("").into(),
            labels_csv: "bug".into(),
            include_ai_hints: true,
            redaction: RedactionOptions::default(),
            history: Vec::new(),
        }
    }
}

impl ReporterConfig {
    pub fn parsed_labels(&self) -> Vec<String> {
        self.labels_csv
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }
}

#[derive(Clone, Debug, Default)]
pub struct AuthStatus {
    pub gh_available: bool,
    pub gh_account: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub timestamp_utc: String,
    pub repo: String,
    pub title: String,
    pub method: String,
    pub issue_number: Option<u64>,
    pub issue_url: Option<String>,
    pub success: bool,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct SubmitOutcome {
    pub success: bool,
    pub method_used: SubmitMode,
    pub issue_number: Option<u64>,
    pub issue_url: Option<String>,
    pub message: String,
    pub copy_body_to_clipboard: Option<String>,
}

fn config_path() -> PathBuf {
    logger::log_dir().join("log-reporter.json")
}

pub fn load_config() -> ReporterConfig {
    let mut cfg: ReporterConfig = fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if cfg.relay_url.trim().is_empty() {
        if let Some(u) = BUILTIN_RELAY_URL {
            cfg.relay_url = u.to_string();
        }
    }
    if cfg.relay_secret.trim().is_empty() {
        if let Some(k) = BUILTIN_RELAY_KEY {
            cfg.relay_secret = k.to_string();
        }
    }
    cfg
}

pub fn save_config(cfg: &ReporterConfig) -> Result<(), String> {
    let dir = logger::log_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create config directory: {e}"))?;
    let json = serde_json::to_string_pretty(cfg).map_err(|e| format!("JSON error: {e}"))?;
    fs::write(config_path(), json).map_err(|e| format!("Cannot save reporter config: {e}"))
}

pub fn detect_gh_auth() -> AuthStatus {
    let out = silent_command("gh").args(["auth", "status"]).output();
    match out {
        Ok(o) if o.status.success() => {
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            );
            let account = combined.lines().find_map(|line| {
                line.find("account ").and_then(|pos| {
                    line[pos + 8..]
                        .split_whitespace()
                        .next()
                        .map(|s| s.trim_matches(|c| c == '(' || c == ')').to_string())
                })
            });
            AuthStatus {
                gh_available: true,
                gh_account: account,
            }
        }
        _ => AuthStatus::default(),
    }
}

pub fn resolve_mode(cfg: &ReporterConfig, auth: &AuthStatus) -> SubmitMode {
    match cfg.mode {
        SubmitMode::Auto => {
            if !cfg.github_token.trim().is_empty() {
                SubmitMode::GitHubToken
            } else if !cfg.relay_url.trim().is_empty() {
                SubmitMode::RelayWebhook
            } else if auth.gh_available {
                SubmitMode::GitHubCli
            } else {
                SubmitMode::Browser
            }
        }
        other => other,
    }
}

pub fn submit_issue(cfg: &ReporterConfig, auth: &AuthStatus, issue: &BuiltIssue) -> SubmitOutcome {
    let repo = match validate_repo(&cfg.repo) {
        Ok(r) => r,
        Err(e) => {
            return SubmitOutcome {
                success: false,
                method_used: cfg.mode,
                issue_number: None,
                issue_url: None,
                message: e,
                copy_body_to_clipboard: None,
            };
        }
    };

    let effective = resolve_mode(cfg, auth);
    logger::info(&format!(
        "Submitting log issue to {repo} via {:?}",
        effective
    ));

    let outcome = match effective {
        SubmitMode::GitHubToken => submit_via_token(&repo, cfg.github_token.trim(), issue),
        SubmitMode::GitHubCli => submit_via_gh_cli(&repo, issue),
        SubmitMode::RelayWebhook => {
            submit_via_relay(&repo, cfg.relay_url.trim(), cfg.relay_secret.trim(), issue)
        }
        SubmitMode::Browser | SubmitMode::Auto => submit_via_browser(&repo, issue),
    };

    if outcome.success {
        logger::info(&format!("Log report submitted: {}", outcome.message));
    } else {
        logger::warn(&format!("Log report submission failed: {}", outcome.message));
    }
    outcome
}

fn submit_via_token(repo: &str, token: &str, issue: &BuiltIssue) -> SubmitOutcome {
    if token.is_empty() {
        return SubmitOutcome {
            success: false,
            method_used: SubmitMode::GitHubToken,
            issue_number: None,
            issue_url: None,
            message: "No GitHub Token configured in Settings.".into(),
            copy_body_to_clipboard: None,
        };
    }

    let url = format!("https://api.github.com/repos/{repo}/issues");
    let payload = json!({
        "title": issue.title,
        "body": issue.body,
        "labels": issue.labels,
    });
    let payload_str = serde_json::to_string(&payload).unwrap_or_default();

    let call = ureq::post(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("Content-Type", "application/json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("User-Agent", concat!("Tonebox/", env!("CARGO_PKG_VERSION")))
        .send(&payload_str);

    match call {
        Ok(mut resp) => {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            let parsed: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let num = parsed["number"].as_u64();
            let html_url = parsed["html_url"].as_str().map(|s| s.to_string());
            SubmitOutcome {
                success: true,
                method_used: SubmitMode::GitHubToken,
                issue_number: num,
                issue_url: html_url,
                message: match num {
                    Some(n) => format!("Issue #{n} created automatically on {repo}!"),
                    None => format!("Issue created automatically on {repo}!"),
                },
                copy_body_to_clipboard: None,
            }
        }
        Err(e) => SubmitOutcome {
            success: false,
            method_used: SubmitMode::GitHubToken,
            issue_number: None,
            issue_url: None,
            message: format!("GitHub API request failed: {e}"),
            copy_body_to_clipboard: None,
        },
    }
}

fn submit_via_gh_cli(repo: &str, issue: &BuiltIssue) -> SubmitOutcome {
    let payload = json!({
        "title": issue.title,
        "body": issue.body,
        "labels": issue.labels,
    });
    match run_gh_issue_api(repo, &payload) {
        Ok((num, url)) => SubmitOutcome {
            success: true,
            method_used: SubmitMode::GitHubCli,
            issue_number: num,
            issue_url: url,
            message: match num {
                Some(n) => format!("Issue #{n} created on {repo} via GitHub CLI!"),
                None => format!("Issue created on {repo} via GitHub CLI!"),
            },
            copy_body_to_clipboard: None,
        },
        Err(err) => {
            if !issue.labels.is_empty() && err.contains("422") {
                let fallback = json!({ "title": issue.title, "body": issue.body });
                if let Ok((num, url)) = run_gh_issue_api(repo, &fallback) {
                    return SubmitOutcome {
                        success: true,
                        method_used: SubmitMode::GitHubCli,
                        issue_number: num,
                        issue_url: url,
                        message: match num {
                            Some(n) => format!("Issue #{n} created on {repo} (without custom labels)."),
                            None => format!("Issue created on {repo}."),
                        },
                        copy_body_to_clipboard: None,
                    };
                }
            }
            SubmitOutcome {
                success: false,
                method_used: SubmitMode::GitHubCli,
                issue_number: None,
                issue_url: None,
                message: format!("GitHub CLI failed: {err}"),
                copy_body_to_clipboard: None,
            }
        }
    }
}

fn run_gh_issue_api(repo: &str, payload: &serde_json::Value) -> Result<(Option<u64>, Option<String>), String> {
    let mut child = silent_command("gh")
        .args(["api", "-X", "POST", &format!("repos/{repo}/issues"), "--input", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot launch gh CLI: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let bytes = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
        stdin.write_all(&bytes).map_err(|e| e.to_string())?;
    }

    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    Ok((
        parsed["number"].as_u64(),
        parsed["html_url"].as_str().map(|s| s.to_string()),
    ))
}

fn submit_via_relay(repo: &str, relay_url: &str, secret: &str, issue: &BuiltIssue) -> SubmitOutcome {
    if !(relay_url.starts_with("https://") || relay_url.starts_with("http://")) {
        return SubmitOutcome {
            success: false,
            method_used: SubmitMode::RelayWebhook,
            issue_number: None,
            issue_url: None,
            message: "Invalid Relay URL in Settings.".into(),
            copy_body_to_clipboard: None,
        };
    }

    let payload = json!({
        "schema": "tonebox-issue-v1",
        "repo": repo,
        "title": issue.title,
        "body": issue.body,
        "labels": issue.labels,
    });
    let payload_str = serde_json::to_string(&payload).unwrap_or_default();

    let mut req = ureq::post(relay_url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("User-Agent", concat!("Tonebox/", env!("CARGO_PKG_VERSION")));
    if !secret.is_empty() {
        req = req.header("X-Tonebox-Key", secret);
    }

    match req.send(&payload_str) {
        Ok(mut resp) => {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            let parsed: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let num = parsed["number"].as_u64();
            let url = parsed["html_url"]
                .as_str()
                .or_else(|| parsed["url"].as_str())
                .map(|s| s.to_string());
            SubmitOutcome {
                success: true,
                method_used: SubmitMode::RelayWebhook,
                issue_number: num,
                issue_url: url,
                message: match num {
                    Some(n) => format!("Issue #{n} sent via Relay server!"),
                    None => "Logs sent to Relay server!".into(),
                },
                copy_body_to_clipboard: None,
            }
        }
        Err(e) => SubmitOutcome {
            success: false,
            method_used: SubmitMode::RelayWebhook,
            issue_number: None,
            issue_url: None,
            message: format!("Relay request failed: {e}"),
            copy_body_to_clipboard: None,
        },
    }
}

fn submit_via_browser(repo: &str, issue: &BuiltIssue) -> SubmitOutcome {
    let (url, truncated) = build_browser_issue_url(repo, issue);
    match open_url(&url) {
        Ok(()) => SubmitOutcome {
            success: true,
            method_used: SubmitMode::Browser,
            issue_number: None,
            issue_url: Some(url),
            message: if truncated {
                "Opened GitHub in your browser — full logs were copied to your clipboard.".into()
            } else {
                "Opened pre-filled GitHub Issue in your browser — click 'Create' to submit!".into()
            },
            copy_body_to_clipboard: Some(issue.body.clone()),
        },
        Err(e) => SubmitOutcome {
            success: false,
            method_used: SubmitMode::Browser,
            issue_number: None,
            issue_url: Some(url),
            message: format!("Could not open browser ({e}); full report copied to clipboard."),
            copy_body_to_clipboard: Some(issue.body.clone()),
        },
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        silent_command("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(url).spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open").arg(url).spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Opens Tonebox's log & config folder (`%APPDATA%\tonebox` or `~/.config/tonebox`) in the OS file manager.
pub fn open_logs_folder() -> Result<(), String> {
    let dir = logger::log_dir();
    let _ = fs::create_dir_all(&dir);
    #[cfg(target_os = "windows")]
    {
        silent_command("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(&dir).spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open").arg(&dir).spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
}

pub fn validate_repo(repo: &str) -> Result<String, String> {
    let trimmed = repo.trim().trim_matches('/');
    let Some((owner, name)) = trimmed.split_once('/') else {
        return Err("Repository must be in owner/repo format (e.g. GekkeTovie/tonebox).".into());
    };
    let ok = |s: &str| {
        !s.is_empty()
            && !s.contains('/')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    if !ok(owner) || !ok(name) {
        return Err("Invalid repository name (expected e.g. GekkeTovie/tonebox).".into());
    }
    Ok(format!("{owner}/{name}"))
}

pub fn history_from_outcome(repo: &str, title: &str, outcome: &SubmitOutcome) -> HistoryEntry {
    HistoryEntry {
        timestamp_utc: logger::now_utc_string(),
        repo: repo.to_string(),
        title: title.to_string(),
        method: outcome.method_used.short().to_string(),
        issue_number: outcome.issue_number,
        issue_url: outcome.issue_url.clone(),
        success: outcome.success,
        message: outcome.message.clone(),
    }
}

pub const RELAY_WORKER_TEMPLATE: &str = r#"// Cloudflare Worker: Tonebox Log Relay -> GitHub Issues
// Secrets: GITHUB_TOKEN (fine-grained: Issues Read & Write on GekkeTovie/tonebox)
// Optional: RELAY_KEY (shared header X-Tonebox-Key)
export default {
  async fetch(request, env) {
    if (request.method !== "POST") return new Response("Method Not Allowed", { status: 405 });
    if (env.RELAY_KEY && request.headers.get("X-Tonebox-Key") !== env.RELAY_KEY) {
      return new Response("Unauthorized", { status: 401 });
    }
    const data = await request.json();
    const repo = "GekkeTovie/tonebox";
    const resp = await fetch(`https://api.github.com/repos/${repo}/issues`, {
      method: "POST",
      headers: {
        "Authorization": `Bearer ${env.GITHUB_TOKEN}`,
        "Accept": "application/vnd.github+json",
        "User-Agent": "Tonebox-Log-Relay/1.0",
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        title: String(data.title || "[Auto-Log] Tonebox report").slice(0, 200),
        body: String(data.body || "").slice(0, 60000),
        labels: Array.isArray(data.labels) ? data.labels.slice(0, 5) : ["bug"],
      }),
    });
    const out = await resp.json();
    return new Response(JSON.stringify({ number: out.number, html_url: out.html_url }), {
      status: resp.status,
      headers: { "Content-Type": "application/json" },
    });
  },
};"#;

fn silent_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_paths_tokens_emails_and_public_ips() {
        let sample = r#"
Path: C:\Users\JanJansen\AppData\Roaming\tonebox\tonebox.log
Auth: Bearer ghp_1234567890abcdefghijklmnop
Contact: jan@example.com
Bridge: 127.0.0.1:9222
Remote: 192.168.1.45
"#;
        let (clean, stats) = redact_text(sample, &RedactionOptions::default());
        assert!(clean.contains(r"C:\Users\<USER>\AppData"));
        assert!(clean.contains("Bearer <TOKEN>"));
        assert!(clean.contains("<EMAIL>"));
        assert!(clean.contains("127.0.0.1:9222"));
        assert!(clean.contains("<IP>"));
        assert!(!clean.contains("JanJansen"));
        assert!(!clean.contains("ghp_123456"));
        assert!(stats.total() >= 4);
    }

    #[test]
    fn builds_ai_ready_issue_with_suspected_files() {
        let cfg = ReporterConfig::default();
        let bundle = DiagnosticsBundle {
            tonebox_version: "0.1.2".into(),
            spicetify_theme: "TOVIE-Prism".into(),
            sections: vec![LogSection {
                id: "tonebox_log".into(),
                title: "Tonebox Runtime & Crash Logs".into(),
                subtitle: "2 lines".into(),
                status: SectionStatus::Ok,
                included: true,
                raw_content: r"Loaded C:\Users\Alice\AppData\Roaming\tonebox\settings.json".into(),
                source_path: None,
            }],
            ..Default::default()
        };
        let draft = ReportDraft {
            category: IssueCategory::Playback,
            severity: Severity::Blocker,
            title: "Play button stays stuck".into(),
            description: "Clicked play and nothing happened.".into(),
            steps: "1. Launch Tonebox\n2. Click Play".into(),
        };
        let built = build_issue(&cfg, &draft, &bundle);
        assert_eq!(built.title, "[Auto-Log][playback] Play button stays stuck");
        assert!(built.body.contains("tonebox-issue-v1"));
        assert!(built.body.contains("src/bridge.rs"));
        assert!(built.body.contains("<USER>"));
        assert!(!built.body.contains("Alice"));
    }

    #[test]
    fn validates_repo_slug() {
        assert_eq!(validate_repo("GekkeTovie/tonebox").unwrap(), "GekkeTovie/tonebox");
        assert!(validate_repo("bad-repo").is_err());
    }
}
