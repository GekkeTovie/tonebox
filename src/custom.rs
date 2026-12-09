//! The person's own CSS and JavaScript for Tonebox.
//!
//! Tonebox draws its window itself (no web page), so CSS can't reach page elements. Instead
//! Tonebox reads the parts of CSS that describe a look: Spicetify's colour variables
//! (`--spice-main`, `--spice-accent`...), fonts, a zoom, and the background and text colour of the
//! main areas under the class names Spicetify themes use for them. Everything else is listed back
//! as not supported, so nothing is silently ignored.
//!
//! JavaScript runs where Spicetify extensions run: inside Spotify's own engine, with the
//! `Spicetify` object and a small `Tonebox` object for adding song-menu items and buttons to
//! Tonebox, showing notices and setting colours.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::Color32;

use crate::spicetify::SPICE_KEYS;

pub fn dir() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("tonebox")
}
pub fn css_path() -> PathBuf {
    dir().join("custom.css")
}
pub fn js_path() -> PathBuf {
    dir().join("custom.js")
}

/// The guide for AI agents (AGENTS.md), copied next to custom.css and custom.js so an agent
/// pointed at that folder finds it.
pub const AGENTS_MD: &str = include_str!("../AGENTS.md");

pub fn agents_path() -> PathBuf {
    dir().join("AGENTS.md")
}

/// Writes the guide into the settings folder when it's missing or from an older Tonebox.
pub fn write_agents_guide() {
    let p = agents_path();
    if std::fs::read_to_string(&p).ok().as_deref() != Some(AGENTS_MD) {
        let _ = std::fs::create_dir_all(dir());
        let _ = std::fs::write(&p, AGENTS_MD);
    }
}

pub fn stamp(p: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

pub const CSS_EXAMPLE: &str = r#"/* Your own Tonebox style. Save to apply it; the file is custom.css in Tonebox's settings folder,
   so you can also edit it in any editor (Tonebox picks up changes by itself).

   Colours use Spicetify's names, so snippets from Spicetify themes work here too. */
:root {
  --spice-accent: #1ed760;
  --spice-button: #1ed760;
  /* --spice-main: #121212; */
  /* --spice-sidebar: #000000; */
  /* --spice-text: #ffffff; */
  /* --tonebox-zoom: 1.1; */
}

/* body { font-family: "Bahnschrift", sans-serif; } */
/* .Root__now-playing-bar { background-color: #181818; } */
"#;

pub const JS_EXAMPLE: &str = r#"// Your own Tonebox script. It runs inside Spotify's engine, like a Spicetify extension, with
// `Spicetify` and `Tonebox` available. Save to run it again (the previous run is stopped first).

// A song-menu item: right-click any song in Tonebox.
Tonebox.addSongMenuItem("Show song link", (uri) => {
  Tonebox.notify("https://open.spotify.com/track/" + uri.split(":").pop());
});

// A button: it shows up under Scripts in Tonebox's top bar.
Tonebox.addButton("Pause in 10 seconds", () => {
  setTimeout(() => Spicetify.Player.pause(), 10000);
  Tonebox.notify("Pausing in 10 seconds");
});

// React to song changes, and clean up when the script is stopped or saved again.
const onSong = () => Tonebox.log("Now playing:", Spicetify.Player.data?.item?.name ?? "");
Spicetify.Player.addEventListener("songchange", onSong);
Tonebox.onUnload(() => Spicetify.Player.removeEventListener("songchange", onSong));
"#;

/// What Tonebox took from the CSS.
#[derive(Clone, Debug, Default)]
pub struct CustomCss {
    /// Palette overrides by Spicetify key (`main`, `accent`...).
    pub colors: BTreeMap<String, Color32>,
    pub font: Option<String>,
    pub mono_font: Option<String>,
    pub zoom: Option<f32>,
    /// What was applied, in plain words.
    pub applied: Vec<String>,
    /// What Tonebox can't do, with the line it's on.
    pub unsupported: Vec<String>,
}

/// Areas Spicetify themes style by class name, and the Tonebox colour that paints each one.
/// Tonebox paints its window background (the gaps between panels and the player bar) with
/// `sidebar`, and all three panels (Your Library, the main view, the right panel) with `main`,
/// so areas that share a colour change together.
const AREAS: &[(&[&str], &str)] = &[
    (&[".Root__top-container", ".Root__now-playing-bar", ".player-bar", "footer"], "sidebar"),
    (&[".Root__main-view", ".main-view", "main", ".Root__nav-bar", ".sidebar", "nav", ".Root__right-sidebar"], "main"),
    (&[".main-card-card", ".card"], "card"),
    (&[".main-trackList-trackListRow:hover", ".row:hover"], "highlight"),
];

pub fn parse_css(src: &str) -> CustomCss {
    let mut out = CustomCss::default();
    // Strip comments, keeping line numbers.
    let mut text = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(i) = rest.find("/*") {
        text.push_str(&rest[..i]);
        match rest[i + 2..].find("*/") {
            Some(j) => {
                let skipped = &rest[i..i + 2 + j + 2];
                text.extend(skipped.chars().filter(|c| *c == '\n'));
                rest = &rest[i + 2 + j + 2..];
            }
            None => {
                rest = "";
            }
        }
    }
    text.push_str(rest);

    let line_of = |pos: usize| text[..pos].matches('\n').count() + 1;
    let mut pos = 0;
    while let Some(open) = text[pos..].find('{').map(|o| pos + o) {
        let Some(close) = text[open..].find('}').map(|c| open + c) else {
            out.unsupported.push(format!("line {}: a block isn't closed with }}", line_of(open)));
            break;
        };
        let selector = text[pos..open].trim().to_string();
        let body = &text[open + 1..close];
        let line = line_of(open);
        if selector.starts_with('@') {
            out.unsupported.push(format!("line {line}: {} rules (Tonebox has one fixed layout)", selector.split_whitespace().next().unwrap_or("@")));
            pos = close + 1;
            continue;
        }
        let sels: Vec<String> = selector.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        let global = sels.iter().any(|s| matches!(s.as_str(), ":root" | "html" | "body" | "*" | ".tonebox" | ".Root" | "#main"));
        let area = AREAS.iter().find(|(names, _)| sels.iter().any(|s| names.contains(&s.as_str()))).map(|(_, key)| *key);
        if !global && area.is_none() {
            out.unsupported.push(format!("line {line}: {selector} (Tonebox draws its window itself; style it with the variables instead)"));
            pos = close + 1;
            continue;
        }
        for decl in body.split(';') {
            let Some((k, v)) = decl.split_once(':') else { continue };
            let k = k.trim().to_lowercase();
            let v = v.trim().trim_end_matches("!important").trim();
            if k.is_empty() || v.is_empty() {
                continue;
            }
            let mut ok = true;
            if let Some(key) = k.strip_prefix("--spice-rgb-") {
                match v.split(',').map(|n| n.trim().parse::<u8>()).collect::<Result<Vec<_>, _>>() {
                    Ok(c) if c.len() == 3 => {
                        out.colors.insert(key.to_string(), Color32::from_rgb(c[0], c[1], c[2]));
                    }
                    _ => ok = false,
                }
            } else if let Some(key) = k.strip_prefix("--spice-") {
                match parse_color(v) {
                    Some(c) => {
                        out.colors.insert(key.to_string(), c);
                    }
                    None => ok = false,
                }
            } else if k == "--tonebox-zoom" || (global && k == "zoom") {
                match v.trim_end_matches('%').parse::<f32>() {
                    Ok(z) => out.zoom = Some(if v.ends_with('%') { z / 100.0 } else { z }.clamp(0.5, 3.0)),
                    Err(_) => ok = false,
                }
            } else if k == "font-family" || k == "--tonebox-font" {
                out.font = first_font(v);
            } else if k == "--tonebox-mono-font" {
                out.mono_font = first_font(v);
            } else if k == "background" || k == "background-color" {
                match parse_color(v) {
                    Some(c) => {
                        out.colors.insert(area.unwrap_or("main").to_string(), c);
                    }
                    None => ok = false,
                }
            } else if k == "color" {
                match parse_color(v) {
                    Some(c) => {
                        // Text colour only makes sense for the whole window.
                        out.colors.insert("text".into(), c);
                    }
                    None => ok = false,
                }
            } else {
                ok = false;
            }
            if !ok {
                out.unsupported.push(format!("line {line}: {k}: {v}"));
            }
        }
        pos = close + 1;
    }
    let known: Vec<&str> = SPICE_KEYS.iter().map(|(k, _)| *k).collect();
    for k in out.colors.keys() {
        if !known.contains(&k.as_str()) {
            out.unsupported.push(format!("--spice-{k}: Tonebox doesn't use this colour"));
        }
    }
    if !out.colors.is_empty() {
        out.applied.push(format!("{} colour{}", out.colors.len(), if out.colors.len() == 1 { "" } else { "s" }));
    }
    if let Some(f) = &out.font {
        out.applied.push(format!("font {f}"));
    }
    if let Some(f) = &out.mono_font {
        out.applied.push(format!("monospace font {f}"));
    }
    if let Some(z) = out.zoom {
        out.applied.push(format!("zoom {z}"));
    }
    out
}

fn first_font(v: &str) -> Option<String> {
    v.split(',').map(|f| f.trim().trim_matches(|c| c == '"' || c == '\'').to_string()).find(|f| !f.is_empty() && crate::spicetify::font_file(f).is_some())
}

/// CSS colours: #rgb, #rgba, #rrggbb, #rrggbbaa, rgb()/rgba(), and a few names.
pub fn parse_color(v: &str) -> Option<Color32> {
    let v = v.trim().to_lowercase();
    if let Some(h) = v.strip_prefix('#') {
        let x = |s: &str| u8::from_str_radix(s, 16).ok();
        let d = |c: char| x(&format!("{c}{c}"));
        let ch: Vec<char> = h.chars().collect();
        return match ch.len() {
            3 => Some(Color32::from_rgb(d(ch[0])?, d(ch[1])?, d(ch[2])?)),
            4 => Some(Color32::from_rgba_unmultiplied(d(ch[0])?, d(ch[1])?, d(ch[2])?, d(ch[3])?)),
            6 => Some(Color32::from_rgb(x(&h[0..2])?, x(&h[2..4])?, x(&h[4..6])?)),
            8 => Some(Color32::from_rgba_unmultiplied(x(&h[0..2])?, x(&h[2..4])?, x(&h[4..6])?, x(&h[6..8])?)),
            _ => None,
        };
    }
    if let Some(inner) = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb(")).and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split([',', ' ', '/']).map(str::trim).filter(|s| !s.is_empty()).collect();
        if parts.len() < 3 {
            return None;
        }
        let n = |s: &str| -> Option<u8> {
            if let Some(p) = s.strip_suffix('%') { Some((p.parse::<f32>().ok()? * 2.55).round().clamp(0.0, 255.0) as u8) } else { Some(s.parse::<f32>().ok()?.round().clamp(0.0, 255.0) as u8) }
        };
        let a = match parts.get(3) {
            Some(s) => {
                let f = if let Some(p) = s.strip_suffix('%') { p.parse::<f32>().ok()? / 100.0 } else { s.parse::<f32>().ok()? };
                (f.clamp(0.0, 1.0) * 255.0).round() as u8
            }
            None => 255,
        };
        return Some(Color32::from_rgba_unmultiplied(n(parts[0])?, n(parts[1])?, n(parts[2])?, a));
    }
    let named = match v.as_str() {
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "lime" => (0, 255, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "orange" => (255, 165, 0),
        "purple" => (128, 0, 128),
        "pink" => (255, 192, 203),
        "hotpink" => (255, 105, 180),
        "gray" | "grey" => (128, 128, 128),
        "silver" => (192, 192, 192),
        "navy" => (0, 0, 128),
        "teal" => (0, 128, 128),
        "cyan" | "aqua" => (0, 255, 255),
        "magenta" | "fuchsia" => (255, 0, 255),
        "transparent" => return Some(Color32::TRANSPARENT),
        _ => return None,
    };
    Some(Color32::from_rgb(named.0, named.1, named.2))
}

/// The `Tonebox` object scripts get, installed into Spotify's page. Running a script again first
/// calls the previous run's onUnload functions and forgets its menu items and buttons.
pub const USER_API_JS: &str = r#"(() => {
  const old = window.__toneboxUser;
  if (old) for (const f of old.unload) { try { f(); } catch (e) {} }
  const st = { menu: [], buttons: [], colors: {}, out: [], notes: [], unload: [], fns: {}, n: 0, gen: (old?.gen || 0) + 1 };
  const show = (x) => { if (typeof x === "string") return x; if (x instanceof Error) return String(x.stack || x); try { return JSON.stringify(x); } catch (e) { return String(x); } };
  const log = (kind, args) => { st.out.push({ kind, text: args.map(show).join(" ").slice(0, 4000) }); if (st.out.length > 200) st.out.shift(); };
  const reg = (fn) => { const id = "f" + (++st.n); st.fns[id] = fn; return id; };
  const api = Object.freeze({
    version: 1,
    notify: (text) => { st.notes.push(String(text)); },
    log: (...a) => log("log", a),
    warn: (...a) => log("warn", a),
    error: (...a) => log("error", a),
    setColor: (name, value) => { st.colors[String(name).replace(/^--spice-/, "")] = String(value); st.gen++; },
    resetColors: () => { st.colors = {}; st.gen++; },
    addSongMenuItem: (label, fn) => { if (typeof fn !== "function") throw new Error("addSongMenuItem needs a function"); st.menu.push({ id: reg(fn), label: String(label) }); st.gen++; },
    addButton: (label, fn) => { if (typeof fn !== "function") throw new Error("addButton needs a function"); st.buttons.push({ id: reg(fn), label: String(label) }); st.gen++; },
    onUnload: (fn) => { st.unload.push(fn); },
  });
  st.api = api;
  st.console = { log: api.log, info: api.log, debug: api.log, warn: api.warn, error: api.error };
  st.run = async (id, arg) => { const f = st.fns[id]; if (!f) return; try { await f(arg); } catch (e) { log("error", [e]); } };
  st.take = () => { const r = { gen: st.gen, menu: st.menu, buttons: st.buttons, colors: st.colors, notes: st.notes, out: st.out }; st.notes = []; st.out = []; return r; };
  st.stop = () => { for (const f of st.unload) { try { f(); } catch (e) {} } delete window.__toneboxUser; };
  window.__toneboxUser = st;
  return st;
})()"#;

/// The expression that runs the person's script (as a JSON string literal) in the engine.
pub fn run_expr(code_literal: &str) -> String {
    format!(
        "(async()=>{{if(!window.Spicetify||!Spicetify.Player||!Spicetify.Platform)return JSON.stringify({{wait:true}});const st={USER_API_JS};try{{const F=Object.getPrototypeOf(async function(){{}}).constructor;await new F('Tonebox','Spicetify','console',{code_literal})(st.api,window.Spicetify,st.console);return JSON.stringify({{ok:true}})}}catch(e){{st.out.push({{kind:'error',text:String(e&&e.stack||e)}});return JSON.stringify({{err:String(e&&e.message||e)}})}}}})()"
    )
}

pub const TAKE_EXPR: &str = "(()=>{if(!window.Spicetify||!Spicetify.Player)return JSON.stringify({wait:true});if(!window.__toneboxUser)return JSON.stringify({missing:true});return JSON.stringify(window.__toneboxUser.take())})()";
pub const STOP_EXPR: &str = "(()=>{try{window.__toneboxUser?.stop()}catch(e){};return 'ok'})()";

pub fn action_expr(id: &str, arg: &str) -> String {
    format!("(()=>{{window.__toneboxUser?.run({},{});return 'ok'}})()", serde_json::Value::from(id), serde_json::Value::from(arg))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every CSS example in AGENTS.md is fully understood by Tonebox.
    #[test]
    fn agents_guide_css_examples_work() {
        let mut n = 0;
        for block in AGENTS_MD.split("```css").skip(1) {
            let css = block.split("```").next().unwrap();
            let c = parse_css(css);
            assert!(c.unsupported.is_empty(), "example {n}: {:?}", c.unsupported);
            assert!(!c.applied.is_empty(), "example {n} applies nothing");
            n += 1;
        }
        assert!(n >= 3);
    }

    #[test]
    fn reads_variables_and_areas() {
        let c = parse_css(":root{--spice-accent:#ff0080;--spice-rgb-main: 10,20,30;--tonebox-zoom:120%}\n/* x */\n.Root__now-playing-bar{background-color:rgb(1 2 3)}\n.foo{color:red}\n@media (x){}");
        assert_eq!(c.colors["accent"], Color32::from_rgb(255, 0, 128));
        assert_eq!(c.colors["main"], Color32::from_rgb(10, 20, 30));
        assert_eq!(c.colors["sidebar"], Color32::from_rgb(1, 2, 3));
        assert_eq!(c.zoom, Some(1.2));
        assert_eq!(c.unsupported.len(), 2, "{:?}", c.unsupported);
        assert!(c.unsupported[0].starts_with("line 4"));
    }
}
