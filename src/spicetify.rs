//! Reads the person's Spicetify setup: config-xpui.ini, themes (color.ini + user.css)
//! and extensions, the same folders the spicetify CLI uses.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::Color32;

/// Every colour key Spicetify writes into colors.css, with the fallback it uses
/// when a scheme leaves the key out (see mechanics sheet: "colors.css defaults").
pub const SPICE_KEYS: &[(&str, &str)] = &[
    ("text", "ffffff"),
    ("subtext", "b3b3b3"),
    ("main", "121212"),
    ("main-elevated", "242424"),
    ("highlight", "1a1a1a"),
    ("highlight-elevated", "2a2a2a"),
    ("sidebar", "000000"),
    ("player", "181818"),
    ("card", "282828"),
    ("shadow", "000000"),
    ("selected-row", "ffffff"),
    ("button", "1ed760"),
    ("button-active", "1ed760"),
    ("button-disabled", "535353"),
    ("tab-active", "333333"),
    ("notification", "4687d6"),
    ("notification-error", "e22134"),
    ("misc", "7f7f7f"),
    ("accent", "1ed760"),
    ("accent-active", "1ed760"),
    ("accent-inactive", "121212"),
    ("banner", "1ed760"),
    ("border-active", "ffffff"),
    ("border-inactive", "535353"),
    ("header", "535353"),
];

#[derive(Clone, Debug)]
pub struct Palette {
    pub colors: BTreeMap<String, Color32>,
}

impl Palette {
    pub fn default_dark() -> Self {
        let mut colors = BTreeMap::new();
        for (k, v) in SPICE_KEYS {
            colors.insert((*k).to_string(), parse_hex(v).unwrap_or(Color32::GRAY));
        }
        Palette { colors }
    }
    pub fn get(&self, key: &str) -> Color32 {
        self.colors.get(key).copied().unwrap_or(Color32::from_rgb(255, 0, 255))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Theme {
    pub name: String,
    pub dir: PathBuf,
    pub schemes: Vec<(String, BTreeMap<String, String>)>,
    pub has_css: bool,
    /// --spice-* values the theme's user.css sets on :root (after var() is resolved).
    pub css_overrides: BTreeMap<String, String>,
    /// Font names user.css asks for, in order of preference.
    pub fonts: Vec<String>,
    pub mono_fonts: Vec<String>,
    pub note: String,
}

#[derive(Clone, Debug)]
pub struct Extension {
    pub file: String,
    pub path: Option<PathBuf>,
    pub enabled_in_config: bool,
    pub description: String,
}

#[derive(Clone, Debug, Default)]
pub struct SpicetifySetup {
    pub found: bool,
    pub config_path: PathBuf,
    pub current_theme: String,
    pub color_scheme: String,
    pub inject_css: bool,
    pub replace_colors: bool,
    pub spotify_path: PathBuf,
    pub launch_flags: Vec<String>,
    pub extensions: Vec<Extension>,
    pub custom_apps: Vec<String>,
    pub themes: Vec<Theme>,
    pub cli: Option<PathBuf>,
    pub version: String,
}

fn user_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("spicetify")
}
/// Where Spicetify's own program, themes and extensions are installed: %LOCALAPPDATA%\spicetify on
/// Windows, ~/.spicetify on Linux.
fn install_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        dirs::data_local_dir().unwrap_or_default().join("spicetify")
    }
    #[cfg(not(target_os = "windows"))]
    {
        dirs::home_dir().unwrap_or_default().join(".spicetify")
    }
}

/// Spicetify's command: in its install folder, or (Linux) on the PATH.
fn cli_path() -> Option<PathBuf> {
    let name = if cfg!(target_os = "windows") { "spicetify.exe" } else { "spicetify" };
    let cli = install_dir().join(name);
    if cli.exists() {
        return Some(cli);
    }
    #[cfg(not(target_os = "windows"))]
    if let Some(p) = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|c| c.is_file())) {
        return Some(p);
    }
    None
}

pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    let s = s.split(|c: char| c.is_whitespace() || c == ';').next()?;
    let v = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
    match s.len() {
        6 => Some(Color32::from_rgb(v(0)?, v(2)?, v(4)?)),
        8 => Some(Color32::from_rgba_unmultiplied(v(0)?, v(2)?, v(4)?, v(6)?)),
        3 => {
            let d = |i: usize| u8::from_str_radix(&s[i..i + 1].repeat(2), 16).ok();
            Some(Color32::from_rgb(d(0)?, d(1)?, d(2)?))
        }
        _ => None,
    }
}

/// Parses `rgb(r, g, b)` / `rgba(r, g, b, a)` / `#hex` CSS colour text.
fn parse_css_color(s: &str) -> Option<Color32> {
    let s = s.trim().trim_end_matches("!important").trim();
    if s.starts_with('#') {
        return parse_hex(s);
    }
    let inner = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb("))?.trim_end_matches(')');
    let parts: Vec<f32> = inner
        .split([',', ' ', '/'])
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.trim().trim_end_matches('%').parse().ok())
        .collect();
    if parts.len() < 3 {
        return None;
    }
    let a = parts.get(3).map(|a| if *a <= 1.0 { a * 255.0 } else { *a }).unwrap_or(255.0);
    Some(Color32::from_rgba_unmultiplied(parts[0] as u8, parts[1] as u8, parts[2] as u8, a as u8))
}

fn read_ini(path: &Path) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(path) else { return out };
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            out.entry(section.clone()).or_default();
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let v = v.split(" ;").next().unwrap_or(v);
            out.entry(section.clone()).or_default().insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    out
}

fn first_comment_line(path: &Path) -> String {
    let Ok(text) = std::fs::read_to_string(path) else { return String::new() };
    for line in text.lines().take(20) {
        let l = line.trim().trim_start_matches("//").trim_start_matches("/*").trim_start_matches('*').trim();
        if l.len() > 8 && !l.starts_with("@") && !l.starts_with("eslint") && !l.contains("use strict") {
            if line.trim_start().starts_with("//") || line.trim_start().starts_with("/*") || line.trim_start().starts_with('*') {
                return l.chars().take(140).collect();
            }
        }
    }
    String::new()
}

/// Reads the :root block(s) of user.css: custom properties, resolving var(--x).
fn read_user_css(path: &Path, theme: &mut Theme) {
    let Ok(css) = std::fs::read_to_string(path) else { return };
    theme.has_css = true;
    // Strip comments.
    let mut clean = String::with_capacity(css.len());
    let mut rest = css.as_str();
    while let Some(i) = rest.find("/*") {
        clean.push_str(&rest[..i]);
        match rest[i..].find("*/") {
            Some(j) => rest = &rest[i + j + 2..],
            None => {
                rest = "";
            }
        }
    }
    clean.push_str(rest);
    if let Some(first) = clean.lines().find(|l| !l.trim().is_empty()) {
        let _ = first;
    }
    let mut vars: BTreeMap<String, String> = BTreeMap::new();
    let mut search = clean.as_str();
    while let Some(i) = search.find(":root") {
        let after = &search[i..];
        let Some(open) = after.find('{') else { break };
        let Some(close) = after[open..].find('}') else { break };
        let block = &after[open + 1..open + close];
        for decl in block.split(';') {
            if let Some((k, v)) = decl.split_once(':') {
                let k = k.trim();
                if k.starts_with("--") {
                    vars.insert(k.to_string(), v.split_whitespace().collect::<Vec<_>>().join(" "));
                }
            }
        }
        search = &after[open + close..];
    }
    let resolve = |v: &str, vars: &BTreeMap<String, String>| -> String {
        let mut cur = v.to_string();
        for _ in 0..6 {
            let Some(s) = cur.find("var(") else { break };
            let Some(e) = cur[s..].find(')') else { break };
            let inner = &cur[s + 4..s + e];
            let (name, fallback) = inner.split_once(',').map(|(a, b)| (a.trim(), Some(b.trim()))).unwrap_or((inner.trim(), None));
            let rep = vars.get(name).cloned().or(fallback.map(str::to_string)).unwrap_or_default();
            cur = format!("{}{}{}", &cur[..s], rep, &cur[s + e + 1..]);
        }
        cur
    };
    for (k, v) in &vars {
        if let Some(key) = k.strip_prefix("--spice-") {
            if key.starts_with("rgb-") {
                continue;
            }
            let val = resolve(v, &vars);
            if parse_css_color(&val).is_some() {
                theme.css_overrides.insert(key.to_string(), val);
            }
        }
    }
    // Fonts: properties whose value lists font families.
    let font_list = |v: &str| -> Vec<String> {
        v.split(',').map(|f| f.trim().trim_matches('"').trim_matches('\'').to_string()).filter(|f| !f.is_empty()).collect()
    };
    for (k, v) in &vars {
        let lk = k.to_lowercase();
        let val = resolve(v, &vars);
        if lk.contains("mono") && theme.mono_fonts.is_empty() {
            theme.mono_fonts = font_list(&val);
        } else if (lk.contains("font") || lk.contains("display") || lk.contains("family")) && theme.fonts.is_empty() && val.contains(',') {
            theme.fonts = font_list(&val);
        }
    }
    if theme.fonts.is_empty() {
        if let Some(i) = clean.find("font-family:") {
            let v = clean[i + 12..].split([';', '}']).next().unwrap_or("");
            let v = resolve(v, &vars);
            theme.fonts = font_list(&v);
        }
    }
}

fn read_theme(dir: &Path) -> Theme {
    let mut t = Theme { name: dir.file_name().unwrap_or_default().to_string_lossy().to_string(), dir: dir.to_path_buf(), ..Default::default() };
    let ini = read_ini(&dir.join("color.ini"));
    for (section, map) in ini {
        if section.is_empty() {
            continue;
        }
        t.schemes.push((section, map));
    }
    read_user_css(&dir.join("user.css"), &mut t);
    if let Ok(text) = std::fs::read_to_string(dir.join("color.ini")) {
        let note: Vec<String> = text.lines().take_while(|l| l.trim_start().starts_with(';')).take(3).map(|l| l.trim_start_matches(';').trim().to_string()).filter(|l| !l.is_empty()).collect();
        t.note = note.join(" ").chars().take(180).collect();
    }
    t
}

impl SpicetifySetup {
    pub fn load() -> Self {
        let mut s = SpicetifySetup { config_path: user_dir().join("config-xpui.ini"), ..Default::default() };
        let ini = read_ini(&s.config_path);
        s.found = !ini.is_empty();
        let get = |sec: &str, key: &str| ini.get(sec).and_then(|m| m.get(key)).cloned().unwrap_or_default();
        s.current_theme = get("Setting", "current_theme");
        s.color_scheme = get("Setting", "color_scheme");
        s.inject_css = get("Setting", "inject_css") != "0";
        s.replace_colors = get("Setting", "replace_colors") != "0";
        let sp = get("Setting", "spotify_path");
        s.spotify_path = if !sp.is_empty() {
            PathBuf::from(sp)
        } else if cfg!(target_os = "windows") {
            dirs::config_dir().unwrap_or_default().join("Spotify")
        } else {
            crate::engine::spotify_exe(std::path::Path::new("/opt/spotify")).and_then(|e| e.parent().map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("/opt/spotify"))
        };
        s.launch_flags = get("Setting", "spotify_launch_flags").split('|').map(str::trim).filter(|f| !f.is_empty()).map(str::to_string).collect();
        s.version = get("Backup", "with");
        let enabled: Vec<String> = get("AdditionalOptions", "extensions").split('|').map(str::trim).filter(|e| !e.is_empty()).map(str::to_string).collect();
        s.custom_apps = get("AdditionalOptions", "custom_apps").split('|').map(str::trim).filter(|e| !e.is_empty()).map(str::to_string).collect();

        // Extensions: the user folder wins over the install folder, as in the CLI.
        let mut ext: BTreeMap<String, Extension> = BTreeMap::new();
        for base in [install_dir().join("Extensions"), user_dir().join("Extensions")] {
            if let Ok(rd) = std::fs::read_dir(&base) {
                for e in rd.flatten() {
                    let p = e.path();
                    let name = e.file_name().to_string_lossy().to_string();
                    if p.extension().and_then(|x| x.to_str()) == Some("js") {
                        ext.insert(name.clone(), Extension { description: first_comment_line(&p), file: name, path: Some(p), enabled_in_config: false });
                    }
                }
            }
        }
        for e in &enabled {
            ext.entry(e.clone()).or_insert(Extension { file: e.clone(), path: None, enabled_in_config: true, description: String::new() }).enabled_in_config = true;
        }
        let mut list: Vec<Extension> = ext.into_values().collect();
        list.sort_by_key(|e| (!e.enabled_in_config, e.file.to_lowercase()));
        s.extensions = list;

        let mut themes: BTreeMap<String, Theme> = BTreeMap::new();
        for base in [install_dir().join("Themes"), user_dir().join("Themes")] {
            if let Ok(rd) = std::fs::read_dir(&base) {
                for e in rd.flatten() {
                    if e.path().is_dir() {
                        let t = read_theme(&e.path());
                        if !t.schemes.is_empty() || t.has_css {
                            themes.insert(t.name.clone(), t);
                        }
                    }
                }
            }
        }
        s.themes = themes.into_values().collect();
        s.cli = cli_path();
        s
    }

    pub fn theme(&self, name: &str) -> Option<&Theme> {
        self.themes.iter().find(|t| t.name == name)
    }

    /// The colours Spotify ends up with for a theme + scheme: Spicetify's defaults,
    /// then color.ini, then the theme's own :root --spice-* overrides in user.css.
    pub fn palette(&self, theme: &str, scheme: &str) -> Palette {
        let mut p = Palette::default_dark();
        let Some(t) = self.theme(theme) else { return p };
        let section = t.schemes.iter().find(|(n, _)| n == scheme).or_else(|| t.schemes.first());
        if let Some((_, map)) = section {
            for (k, v) in map {
                if let Some(c) = parse_hex(v) {
                    p.colors.insert(k.clone(), c);
                }
            }
        }
        // user.css restating colours wins only for keys color.ini didn't set
        // (it loads after colors.css, but restating the same value is the norm).
        for (k, v) in &t.css_overrides {
            let set_by_ini = section.map(|(_, m)| m.contains_key(k)).unwrap_or(false);
            if !set_by_ini {
                if let Some(c) = parse_css_color(v) {
                    p.colors.insert(k.clone(), c);
                }
            }
        }
        p
    }
}

/// Font files for the names themes ask for most: Windows' own fonts on Windows, whatever the
/// system has under that name on Linux.
pub fn font_file(name: &str) -> Option<PathBuf> {
    #[cfg(not(target_os = "windows"))]
    {
        linux_font_file(name)
    }
    #[cfg(target_os = "windows")]
    {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let fonts = PathBuf::from(windir).join("Fonts");
    let local = dirs::data_local_dir().unwrap_or_default().join("Microsoft\\Windows\\Fonts");
    let n = name.to_lowercase();
    let candidates: &[&str] = match n.as_str() {
        "bahnschrift" => &["bahnschrift.ttf"],
        "segoe ui" | "segoe ui variable display" | "segoe ui variable" | "system-ui" | "sans-serif" => &["segoeui.ttf"],
        "cascadia mono" => &["CascadiaMono.ttf", "CascadiaMonoRegular.ttf"],
        "cascadia code" => &["CascadiaCode.ttf"],
        "consolas" | "monospace" | "ui-monospace" => &["consola.ttf"],
        "arial" => &["arial.ttf"],
        "verdana" => &["verdana.ttf"],
        "tahoma" => &["tahoma.ttf"],
        "calibri" => &["calibri.ttf"],
        "georgia" => &["georgia.ttf"],
        _ => &[],
    };
    for c in candidates {
        for dir in [&fonts, &local] {
            let p = dir.join(c);
            if p.exists() {
                return Some(p);
            }
        }
    }
    // Last resort: a file named like the font.
    let guess = name.replace(' ', "");
    for dir in [&fonts, &local] {
        for ext in ["ttf", "otf"] {
            let p = dir.join(format!("{guess}.{ext}"));
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
    }
}

/// On Linux the system decides which file a font name means (Segoe UI becomes DejaVu Sans, Cascadia
/// Mono becomes DejaVu Sans Mono and so on), so fontconfig is asked instead of guessing file names.
#[cfg(not(target_os = "windows"))]
fn linux_font_file(name: &str) -> Option<PathBuf> {
    if let Ok(out) = std::process::Command::new("fc-match").args(["-f", "%{file}", name]).output() {
        if out.status.success() {
            let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim().to_string());
            if p.is_file() {
                return Some(p);
            }
        }
    }
    // Without fontconfig: the usual folders, by file name.
    let guess: String = name.chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    let mut roots = vec![PathBuf::from("/usr/share/fonts"), PathBuf::from("/usr/local/share/fonts")];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        roots.push(home.join(".local/share/fonts"));
        roots.push(home.join(".fonts"));
    }
    roots.iter().find_map(|r| linux_font_in(r, &guess, 0))
}

#[cfg(not(target_os = "windows"))]
fn linux_font_in(dir: &Path, guess: &str, depth: u32) -> Option<PathBuf> {
    if depth > 4 || guess.is_empty() {
        return None;
    }
    let entry = std::fs::read_dir(dir).ok()?;
    let mut dirs = vec![];
    for e in entry.flatten() {
        let p = e.path();
        if p.is_dir() {
            dirs.push(p);
            continue;
        }
        let name: String = p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let name: String = name.chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
        let font = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("otf"));
        if font && (name == guess || name.contains(guess) || guess.contains(&name)) {
            return Some(p);
        }
    }
    dirs.iter().find_map(|d| linux_font_in(d, guess, depth + 1))
}
