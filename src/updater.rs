//! Built-in GitHub Releases updater for Tonebox.
//!
//! Checks `GekkeTovie/tonebox` releases in the background, verifies the companion `.sha256`
//! checksum (pure Rust SHA-256), and launches `Tonebox-Setup-<version>.exe` so the official
//! Tonebox installer performs the in-place upgrade while preserving user settings.

use std::cmp::Ordering;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use serde_json::Value;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_REPO: &str = "GekkeTovie/tonebox";

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub title: String,
    pub changelog: String,
    pub published_at: String,
    pub html_url: String,
    pub installer_name: Option<String>,
    pub installer_url: Option<String>,
    pub installer_size: u64,
    pub sha256_url: Option<String>,
}

#[derive(Clone, Debug)]
pub enum CheckOutcome {
    UpdateAvailable(ReleaseInfo),
    UpToDate { latest: String },
    Error(String),
}

#[derive(Clone, Debug)]
pub struct CheckResult {
    pub manual: bool,
    pub outcome: CheckOutcome,
}

#[derive(Clone, Debug)]
pub struct DownloadProgress {
    pub running: bool,
    pub finished: bool,
    pub succeeded: bool,
    pub cancelled: bool,
    pub phase: String,
    pub downloaded: u64,
    pub total: u64,
    pub file_path: Option<PathBuf>,
    pub error: Option<String>,
}

impl DownloadProgress {
    pub fn frac(&self) -> f32 {
        if self.total == 0 {
            if self.succeeded { 1.0 } else { 0.0 }
        } else {
            (self.downloaded as f32 / self.total as f32).clamp(0.0, 1.0)
        }
    }
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64, String)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return None;
    }
    let no_build = trimmed.split('+').next().unwrap_or(trimmed);
    let (core, pre) = match no_build.split_once('-') {
        Some((c, p)) => (c, p.to_lowercase()),
        None => (no_build, String::new()),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch, pre))
}

pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let (Some((a1, a2, a3, ap)), Some((b1, b2, b3, bp))) = (parse_semver(a), parse_semver(b)) else {
        return a.trim().cmp(b.trim());
    };
    match (a1, a2, a3).cmp(&(b1, b2, b3)) {
        Ordering::Equal => match (ap.is_empty(), bp.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => ap.cmp(&bp),
        },
        ord => ord,
    }
}

pub fn is_newer(current: &str, remote: &str) -> bool {
    compare_versions(remote, current) == Ordering::Greater
}

pub fn parse_sha256_file(text: &str) -> Option<String> {
    let token = text.split_whitespace().next()?.trim().to_ascii_lowercase();
    if token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(token)
    } else {
        None
    }
}

/// The release body is Markdown for GitHub; the update window draws plain text.
pub fn plain_changelog(body: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for raw in body.lines() {
        let mut t = raw.trim().to_string();
        while t.starts_with('#') {
            t = t.trim_start_matches('#').trim_start().to_string();
        }
        if t.starts_with("- ") || t.starts_with("* ") {
            t = format!("\u{2022} {}", &t[2..]);
        }
        let line = t.replace("**", "").replace('`', "");
        if line.is_empty() {
            if out.last().is_none_or(|l: &String| l.is_empty()) {
                continue;
            }
        }
        out.push(line);
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

pub fn parse_release_json(v: &Value) -> Option<ReleaseInfo> {
    if v.get("draft").and_then(|b| b.as_bool()) == Some(true) {
        return None;
    }
    let tag_name = v.get("tag_name").and_then(|s| s.as_str())?.trim().to_string();
    if tag_name.is_empty() {
        return None;
    }
    let version = tag_name.trim_start_matches(['v', 'V']).to_string();
    let title = v
        .get("name")
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("Tonebox {version}"));
    let changelog = plain_changelog(v.get("body").and_then(|s| s.as_str()).unwrap_or(""));
    let published_at = v
        .get("published_at")
        .and_then(|s| s.as_str())
        .map(|s| s.split('T').next().unwrap_or(s).to_string())
        .unwrap_or_default();
    let html_url = v
        .get("html_url")
        .and_then(|s| s.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://github.com/{GITHUB_REPO}/releases/tag/{tag_name}"));

    let assets = v.get("assets").and_then(|a| a.as_array()).map(|a| a.as_slice()).unwrap_or(&[]);
    let mut installer_name = None;
    let mut installer_url = None;
    let mut installer_size = 0u64;
    let mut sha256_url = None;

    for asset in assets {
        let name = asset.get("name").and_then(|s| s.as_str()).unwrap_or("");
        let url = asset.get("browser_download_url").and_then(|s| s.as_str()).unwrap_or("");
        if name.is_empty() || url.is_empty() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".exe") && !lower.contains("uninstall") {
            let prefer = lower.contains("setup") || installer_name.is_none();
            if prefer {
                installer_name = Some(name.to_string());
                installer_url = Some(url.to_string());
                installer_size = asset.get("size").and_then(|n| n.as_u64()).unwrap_or(0);
            }
        }
    }

    if let Some(ref exe_name) = installer_name {
        let expected_sha = format!("{}.sha256", exe_name.to_ascii_lowercase());
        for asset in assets {
            let name = asset.get("name").and_then(|s| s.as_str()).unwrap_or("");
            let url = asset.get("browser_download_url").and_then(|s| s.as_str()).unwrap_or("");
            if name.to_ascii_lowercase() == expected_sha && !url.is_empty() {
                sha256_url = Some(url.to_string());
                break;
            }
        }
    }

    Some(ReleaseInfo {
        tag_name,
        version,
        title,
        changelog,
        published_at,
        html_url,
        installer_name,
        installer_url,
        installer_size,
        sha256_url,
    })
}

pub fn spawn_check(ctx: egui::Context, manual: bool) -> Arc<Mutex<Option<CheckResult>>> {
    let slot = Arc::new(Mutex::new(None));
    let bg = Arc::clone(&slot);
    std::thread::Builder::new()
        .name("tonebox-update-check".into())
        .spawn(move || {
            let outcome = check_latest_blocking();
            if let Ok(mut g) = bg.lock() {
                *g = Some(CheckResult { manual, outcome });
            }
            ctx.request_repaint();
        })
        .ok();
    slot
}

/// A start asks GitHub at most this often, so opening Tonebox often never meets a limit.
pub const CHECK_EVERY_SECS: u64 = 6 * 60 * 60;

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Whether a start may ask GitHub, given when the last check finished.
pub fn due_for_a_check(last_unix: u64, now_unix: u64) -> bool {
    now_unix.saturating_sub(last_unix) >= CHECK_EVERY_SECS
}

/// "12 minutes ago", for the line under the Check for updates button.
pub fn how_long_ago(secs: u64) -> String {
    let minutes = secs / 60;
    let plural = |n: u64, one: &str, many: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {many}")
        }
    };
    if minutes < 1 {
        "just now".to_string()
    } else if minutes < 60 {
        format!("{} ago", plural(minutes, "minute", "minutes"))
    } else if minutes < 60 * 24 {
        format!("{} ago", plural(minutes / 60, "hour", "hours"))
    } else {
        format!("{} ago", plural(minutes / (60 * 24), "day", "days"))
    }
}

/// The tag in the address a `/releases/latest` redirect points at.
pub fn tag_from_location(location: &str) -> Option<String> {
    let last = location.trim().trim_end_matches('/').rsplit('/').next()?.trim();
    if last.is_empty() || !last.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(last.to_string())
}

fn user_agent() -> String {
    format!("Tonebox/{CURRENT_VERSION}")
}

/// The redirect itself is the answer, so this agent never follows one.
fn github_agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .max_redirects(0)
            .http_status_as_error(false)
            .build(),
    )
}

/// The newest release tag, from the redirect of `github.com/<repo>/releases/latest`.
fn latest_tag(agent: &ureq::Agent) -> Result<(String, String), String> {
    let url = format!("https://github.com/{GITHUB_REPO}/releases/latest");
    let resp = match agent.get(&url).header("User-Agent", &user_agent()).call() {
        Ok(r) => r,
        Err(e) => {
            logger("GET", &url, 0, &format!("failed: {e}"));
            return Err(format!("could not reach GitHub ({e})"));
        }
    };
    let status = resp.status().as_u16();
    let location = resp
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    logger("GET", &url, status, &location);
    if !(300..400).contains(&status) {
        return Err(format!("GitHub answered HTTP {status} instead of a redirect"));
    }
    let tag = tag_from_location(&location).ok_or_else(|| format!("no version in {location}"))?;
    Ok((tag, location))
}

/// The title, date and notes of one release, from its feed entry.
fn release_notes(agent: &ureq::Agent, tag: &str) -> Option<(String, String, String)> {
    let url = format!("https://github.com/{GITHUB_REPO}/releases.atom");
    let resp = agent.get(&url).header("User-Agent", &user_agent()).call().ok()?;
    let status = resp.status().as_u16();
    let body = resp.into_body().read_to_string().ok()?;
    logger("GET", &url, status, &format!("{} bytes", body.len()));
    if status != 200 {
        return None;
    }
    let mark = format!("/{tag}</id>");
    for entry in body.split("<entry>").skip(1) {
        let entry = entry.split("</entry>").next().unwrap_or(entry);
        if !entry.contains(&mark) {
            continue;
        }
        let title = tag_text(entry, "title").unwrap_or_else(|| format!("Tonebox {tag}"));
        let updated = tag_text(entry, "updated").unwrap_or_default();
        let published_at = updated.split('T').next().unwrap_or("").to_string();
        let notes = entry
            .find("<content")
            .and_then(|i| entry[i..].find('>').map(|j| i + j + 1))
            .and_then(|from| entry[from..].find("</content>").map(|len| &entry[from..from + len]))
            .map(html_to_text)
            .unwrap_or_default();
        return Some((title, published_at, notes));
    }
    None
}

fn tag_text(entry: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let from = entry.find(&open)? + open.len();
    let to = entry[from..].find(&close)? + from;
    Some(unescape_html(entry[from..to].trim()))
}

/// The release notes come as HTML from the feed; the window draws plain text.
pub fn html_to_text(html: &str) -> String {
    // The feed escapes its HTML (`&lt;h2&gt;`), so undo that first: only then are there tags to
    // strip.
    let mut marked = unescape_html(html);
    for (from, to) in [
        ("<br />", "\n"),
        ("<br/>", "\n"),
        ("<br>", "\n"),
        ("</p>", "\n"),
        ("</h1>", "\n"),
        ("</h2>", "\n"),
        ("</h3>", "\n"),
        ("</li>", "\n"),
        ("</ul>", "\n"),
        ("</ol>", "\n"),
        ("<li>", "\u{2022} "),
    ] {
        marked = marked.replace(from, to);
    }
    let mut plain = String::with_capacity(marked.len());
    let mut in_tag = false;
    for ch in marked.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => plain.push(c),
            _ => {}
        }
    }
    let plain = unescape_html(&plain);
    let mut lines: Vec<String> = Vec::new();
    for line in plain.lines() {
        let line = line.trim().to_string();
        if line.is_empty() && lines.last().is_none_or(|l: &String| l.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    // A list arrives with a newline of its own between the items, which would put a blank line
    // between every bullet.
    let mut out: Vec<String> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if line.is_empty()
            && out.last().is_some_and(|l| l.starts_with('\u{2022}'))
            && lines[i + 1..].iter().find(|l| !l.is_empty()).is_some_and(|l| l.starts_with('\u{2022}'))
        {
            continue;
        }
        out.push(line.clone());
    }
    out.join("\n")
}

fn unescape_html(text: &str) -> String {
    let mut out = text
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ");
    out = out.replace("&amp;", "&");
    out
}

fn logger(verb: &str, url: &str, status: u16, detail: &str) {
    if status == 0 {
        crate::logger::info(&format!("update check: {verb} {url} {detail}"));
    } else {
        crate::logger::info(&format!("update check: {verb} {url} -> {status} {detail}"));
    }
}

fn check_latest_blocking() -> CheckOutcome {
    // Two ordinary github.com pages, not the API. The API allows 60 requests per hour per address,
    // and a person who opens Tonebox often (or the launcher, which asks the same thing) reaches that
    // limit; then it answers 403 and nobody can update. The redirect of `/releases/latest` names the
    // newest tag, the feed carries its title and notes, and the file sits at the same address for
    // every release (`releases/download/<tag>/Tonebox-Setup-<version>.exe`, as build-installer.ps1
    // writes it). Only when the redirect fails is there nothing left to read.
    let agent = github_agent();
    let (tag, location) = match latest_tag(&agent) {
        Ok(v) => v,
        Err(reason) => {
            crate::logger::info(&format!("update check: stopped, {reason}"));
            return CheckOutcome::Error("Could not check for updates.".into());
        }
    };
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    let meta = release_notes(&agent, &tag);
    let (title, published_at, changelog) = match meta {
        Some(v) => v,
        None => (format!("Tonebox {version}"), String::new(), String::new()),
    };
    let installer_name = format!("Tonebox-Setup-{version}.exe");
    let installer_url = format!("https://github.com/{GITHUB_REPO}/releases/download/{tag}/{installer_name}");
    let info = ReleaseInfo {
        tag_name: tag,
        version,
        title,
        changelog,
        published_at,
        html_url: location,
        installer_name: Some(installer_name),
        installer_url: Some(installer_url.clone()),
        installer_size: 0,
        sha256_url: Some(format!("{installer_url}.sha256")),
    };
    if is_newer(CURRENT_VERSION, &info.version) {
        CheckOutcome::UpdateAvailable(info)
    } else {
        CheckOutcome::UpToDate { latest: info.version }
    }
}

pub fn spawn_download_and_verify(
    ctx: egui::Context,
    release: ReleaseInfo,
) -> Arc<Mutex<DownloadProgress>> {
    let state = Arc::new(Mutex::new(DownloadProgress {
        running: true,
        finished: false,
        succeeded: false,
        cancelled: false,
        phase: "Connecting to GitHub…".into(),
        downloaded: 0,
        total: release.installer_size,
        file_path: None,
        error: None,
    }));
    let bg = Arc::clone(&state);
    std::thread::Builder::new()
        .name("tonebox-update-dl".into())
        .spawn(move || {
            let res = download_and_verify_blocking(&release, &bg, &ctx);
            if let Ok(mut g) = bg.lock() {
                g.running = false;
                g.finished = true;
                match res {
                    Ok(path) => {
                        g.succeeded = true;
                        g.phase = "Verified — starting Tonebox Setup…".into();
                        g.file_path = Some(path);
                    }
                    Err(e) => {
                        g.succeeded = false;
                        if !g.cancelled {
                            g.error = Some(e);
                        }
                    }
                }
            }
            ctx.request_repaint();
        })
        .ok();
    state
}

fn download_and_verify_blocking(
    release: &ReleaseInfo,
    state: &Arc<Mutex<DownloadProgress>>,
    ctx: &egui::Context,
) -> Result<PathBuf, String> {
    let url = release
        .installer_url
        .as_deref()
        .ok_or_else(|| "No Windows installer is attached to this release.".to_string())?;
    let raw_name = release
        .installer_name
        .as_deref()
        .unwrap_or("Tonebox-Setup.exe");
    let safe_name: String = raw_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();

    let dir = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("tonebox")
        .join("updates")
        .join(format!("v{}", release.version));
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create update folder: {e}"))?;
    let dest = dir.join(&safe_name);
    let part = dir.join(format!("{safe_name}.part"));

    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(12)))
            .timeout_recv_body(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .build(),
    );

    let expected_sha = if let Some(sha_url) = release.sha256_url.as_deref() {
        if let Ok(r) = agent
            .get(sha_url)
            .header("User-Agent", &format!("Tonebox/{CURRENT_VERSION}"))
            .call()
        {
            if r.status().as_u16() == 200 {
                r.into_body().read_to_string().ok().and_then(|s| parse_sha256_file(&s))
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    let resp = agent
        .get(url)
        .header("User-Agent", &format!("Tonebox/{CURRENT_VERSION}"))
        .header("Accept", "application/octet-stream")
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;

    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("Download failed with HTTP {status}."));
    }

    if let Some(cl) = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
    {
        if cl > 0 {
            if let Ok(mut g) = state.lock() {
                g.total = cl;
            }
        }
    }
    if let Ok(mut g) = state.lock() {
        g.phase = format!("Downloading {safe_name}…");
    }
    ctx.request_repaint();

    let mut reader = resp.into_body().into_reader();
    let mut file = File::create(&part).map_err(|e| format!("Could not create temp file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut written = 0u64;

    loop {
        if state.lock().map(|g| g.cancelled).unwrap_or(false) {
            drop(file);
            let _ = fs::remove_file(&part);
            return Err("Update download cancelled.".into());
        }
        let n = reader.read(&mut buf).map_err(|e| {
            let _ = fs::remove_file(&part);
            format!("Network read error: {e}")
        })?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| {
            let _ = fs::remove_file(&part);
            format!("Disk write error: {e}")
        })?;
        hasher.update(&buf[..n]);
        written += n as u64;
        if let Ok(mut g) = state.lock() {
            g.downloaded = written;
        }
        ctx.request_repaint();
    }
    file.flush().ok();
    drop(file);

    if written == 0 {
        let _ = fs::remove_file(&part);
        return Err("Downloaded installer file was empty.".into());
    }
    if release.installer_size > 0 && written != release.installer_size {
        let _ = fs::remove_file(&part);
        return Err(format!(
            "Incomplete download ({written} of {} bytes).",
            release.installer_size
        ));
    }

    if let Some(expected) = expected_sha {
        if let Ok(mut g) = state.lock() {
            g.phase = "Verifying SHA-256 checksum…".into();
        }
        ctx.request_repaint();
        let actual = hasher.finalize_hex();
        if actual != expected {
            let _ = fs::remove_file(&part);
            return Err(format!(
                "SHA-256 mismatch! Expected {}, got {}.",
                &expected[..12],
                &actual[..12]
            ));
        }
    }

    let _ = fs::remove_file(&dest);
    fs::rename(&part, &dest).map_err(|e| format!("Could not finalize installer: {e}"))?;
    Ok(dest)
}

/// Launches the downloaded `Tonebox-Setup-<ver>.exe` so the official Tonebox installer runs.
pub fn launch_installer(installer_path: &Path) -> Result<(), String> {
    Command::new(installer_path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not start Tonebox Setup: {e}"))
}

pub fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(url).spawn();
    }
}

// ---------------------------------------------------------------------------
// Minimal pure-Rust FIPS 180-4 SHA-256 (zero external crate overhead)
// ---------------------------------------------------------------------------

pub struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

impl Sha256 {
    pub fn new() -> Self {
        Self {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_len += data.len() as u64;
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finalize_hex(mut self) -> String {
        let bit_len = self.total_len * 8;
        self.update(&[0x80]);
        if self.buf_len > 56 {
            let pad = [0u8; 64];
            let rem = 64 - self.buf_len;
            self.update(&pad[..rem]);
        }
        let pad_zeros = 56 - self.buf_len;
        if pad_zeros > 0 {
            let pad = [0u8; 56];
            self.update(&pad[..pad_zeros]);
        }
        self.update(&bit_len.to_be_bytes());
        let mut out = String::with_capacity(64);
        for word in self.h {
            out.push_str(&format!("{word:08x}"));
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.h[0] = self.h[0].wrapping_add(a);
        self.h[1] = self.h[1].wrapping_add(b);
        self.h[2] = self.h[2].wrapping_add(c);
        self.h[3] = self.h[3].wrapping_add(d);
        self.h[4] = self.h[4].wrapping_add(e);
        self.h[5] = self.h[5].wrapping_add(f);
        self.h[6] = self.h[6].wrapping_add(g);
        self.h[7] = self.h[7].wrapping_add(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_ordering_works() {
        assert!(is_newer("0.1.0", "v0.1.1"));
        assert!(is_newer("0.1.1", "0.2.0"));
        assert!(is_newer("0.1.0-beta.1", "0.1.0"));
        assert!(!is_newer("0.1.1", "v0.1.1"));
        assert!(!is_newer("0.2.0", "v0.1.9"));
    }

    #[test]
    fn the_tag_comes_out_of_the_redirect() {
        assert_eq!(
            tag_from_location("https://github.com/GekkeTovie/tonebox/releases/tag/v0.1.9"),
            Some("v0.1.9".to_string())
        );
        assert_eq!(
            tag_from_location("https://github.com/GekkeTovie/tonebox/releases/tag/v0.1.9/"),
            Some("v0.1.9".to_string())
        );
        assert_eq!(tag_from_location("https://github.com/GekkeTovie/tonebox/releases"), None);
    }

    #[test]
    fn a_start_waits_six_hours() {
        let start = 1_000_000;
        assert!(due_for_a_check(0, start));
        assert!(!due_for_a_check(start, start));
        assert!(!due_for_a_check(start, start + CHECK_EVERY_SECS - 1));
        assert!(due_for_a_check(start, start + CHECK_EVERY_SECS));
    }

    #[test]
    fn the_doses_are_named_in_words() {
        assert_eq!(how_long_ago(10), "just now");
        assert_eq!(how_long_ago(60), "1 minute ago");
        assert_eq!(how_long_ago(90 * 60), "1 hour ago");
        assert_eq!(how_long_ago(3 * 60 * 60 + 5), "3 hours ago");
        assert_eq!(how_long_ago(2 * 24 * 60 * 60), "2 days ago");
    }

    #[test]
    fn the_feed_notes_become_plain_text() {
        // Exactly how the feed hands them over: the HTML is escaped.
        let feed = "&lt;h2&gt;Wat er nieuw is&lt;/h2&gt;\n&lt;p&gt;&lt;strong&gt;Korter&lt;/strong&gt;&lt;/p&gt;\n&lt;ul&gt;\n&lt;li&gt;Een &amp;amp; twee&lt;/li&gt;\n&lt;li&gt;Drie &amp;#39;x&amp;#39;&lt;/li&gt;\n&lt;/ul&gt;";
        assert_eq!(
            html_to_text(feed),
            "Wat er nieuw is\n\nKorter\n\n\u{2022} Een & twee\n\u{2022} Drie 'x'"
        );
    }

    #[test]
    fn the_changelog_reads_as_plain_text() {
        let body = "## Wat er nieuw is\n\n**Een eigen titelbalk**\n- Een\n- Twee\n\n\n- Drie\n";
        assert_eq!(
            plain_changelog(body),
            "Wat er nieuw is\n\nEen eigen titelbalk\n\u{2022} Een\n\u{2022} Twee\n\n\u{2022} Drie"
        );
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        let h_empty = Sha256::new().finalize_hex();
        assert_eq!(h_empty, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");

        let mut s = Sha256::new();
        s.update(b"abc");
        assert_eq!(s.finalize_hex(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn parse_release_selects_setup_and_sha256() {
        let json = serde_json::json!({
            "tag_name": "v0.1.1",
            "name": "Tonebox 0.1.1",
            "body": "- Built-in GitHub update check",
            "published_at": "2026-12-09T14:00:00Z",
            "html_url": "https://github.com/GekkeTovie/tonebox/releases/tag/v0.1.1",
            "draft": false,
            "assets": [
                {
                    "name": "Tonebox-Setup-0.1.1.exe",
                    "browser_download_url": "https://github.com/GekkeTovie/tonebox/releases/download/v0.1.1/Tonebox-Setup-0.1.1.exe",
                    "size": 16402944
                },
                {
                    "name": "Tonebox-Setup-0.1.1.exe.sha256",
                    "browser_download_url": "https://github.com/GekkeTovie/tonebox/releases/download/v0.1.1/Tonebox-Setup-0.1.1.exe.sha256",
                    "size": 91
                }
            ]
        });
        let info = parse_release_json(&json).unwrap();
        assert_eq!(info.version, "0.1.1");
        assert_eq!(info.installer_name.as_deref(), Some("Tonebox-Setup-0.1.1.exe"));
        assert!(info.sha256_url.is_some());
        assert_eq!(
            parse_sha256_file("D13F91AC2D1CA187312810575F04FBE3110BE5DE283138131ACDB15C105CF5E6  Tonebox-Setup-0.1.0.exe\n").as_deref(),
            Some("d13f91ac2d1ca187312810575f04fbe3110be5de283138131acdb15c105cf5e6")
        );
    }
}
