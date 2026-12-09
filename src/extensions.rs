//! Spicetify extensions: which ones are really installed (their file is in Spicetify's Extensions
//! folder), which ones are only listed, and putting one back or taking it out again.
//!
//! The Marketplace keeps its own list in Spotify's page, together with the link it downloaded each
//! extension from. Tonebox reads that list over the debugging port, so a file that went missing can
//! be put back from the same link. Tonebox never ships another person's extension itself.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::spicetify::SpicetifySetup;

/// What a row can be.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// The file is there and Spicetify loads it.
    On,
    /// The file is there, but Spicetify does not load it.
    Off,
    /// Spotify or the Marketplace lists it, yet its file is gone: nothing of it runs.
    Missing,
}

/// One extension in the list on the Spicetify page.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub file: String,
    pub path: Option<PathBuf>,
    /// Spicetify's config lists it.
    pub enabled: bool,
    /// Spotify's running page or Spicetify's config knows the name.
    pub listed: bool,
    pub description: String,
    /// Where the Marketplace took this file from, when it installed it there.
    pub url: Option<String>,
}

impl Row {
    /// The file is in Spicetify's Extensions folder, so the extension can run.
    pub fn installed(&self) -> bool {
        self.path.is_some()
    }

    pub fn state(&self) -> State {
        match (self.installed(), self.enabled) {
            (true, true) => State::On,
            (true, false) => State::Off,
            (false, _) => State::Missing,
        }
    }

    /// A listed extension whose file is gone: it needs Install, not a dead row.
    pub fn broken(&self) -> bool {
        !self.installed() && self.listed
    }

    /// Whether Tonebox can put the file back itself (the Marketplace's link is known).
    pub fn fixable(&self) -> bool {
        !self.installed() && self.url.is_some()
    }
}

/// The list the page shows: every extension Tonebox knows, with its real state.
pub fn rows(setup: &SpicetifySetup, live: &[String], urls: &BTreeMap<String, String>) -> Vec<Row> {
    let mut out: Vec<Row> = setup
        .extensions
        .iter()
        .map(|e| Row {
            file: e.file.clone(),
            path: e.path.clone(),
            enabled: e.enabled_in_config,
            listed: e.enabled_in_config || live.iter().any(|l| l == &e.file),
            description: e.description.clone(),
            url: urls.get(&e.file).cloned(),
        })
        .collect();
    for l in live {
        if !out.iter().any(|r| &r.file == l) {
            out.push(Row { file: l.clone(), path: None, enabled: false, listed: true, description: String::new(), url: urls.get(l).cloned() });
        }
    }
    // The Marketplace keeps its own list: a file that went missing is still a row with Install,
    // even after Spicetify's config stopped naming it.
    for (file, url) in urls {
        if !out.iter().any(|r| &r.file == file) {
            out.push(Row { file: file.clone(), path: None, enabled: false, listed: true, description: String::new(), url: Some(url.clone()) });
        }
    }
    // Rows that need something from the person come first: a file that is missing, then the
    // extensions that are installed and on, then the ones that are installed and off.
    out.sort_by_key(|r| (r.installed(), !r.enabled, r.file.to_lowercase()));
    out
}

/// Spicetify's Extensions folder for this person: the one the CLI reads first and the Marketplace
/// writes to.
pub fn dir() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("spicetify").join("Extensions")
}

/// The JavaScript Tonebox runs in Spotify's page to get what the Marketplace installed there.
/// `window.Marketplace.export()` gives every key the Marketplace saved, as JSON text.
pub const MARKETPLACE_JS: &str = "(async()=>{try{const m=window.Marketplace;if(!m||!m.export)return '{}';const e=await m.export();return JSON.stringify(e);}catch(e){return '{}';}})()";

/// Reads the download links out of the Marketplace's own record, keyed by the file name Spicetify
/// saves the extension as (`adblock.js`).
pub fn urls_from_export(export: &Value) -> BTreeMap<String, String> {
    fn as_json(v: &Value) -> Value {
        match v {
            Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
            other => other.clone(),
        }
    }
    let mut out = BTreeMap::new();
    let list = export.get("marketplace:installed-extensions").map(as_json).unwrap_or(Value::Null);
    let Some(items) = list.as_array() else { return out };
    for key in items {
        let Some(key) = key.as_str() else { continue };
        let Some(rec) = export.get(key).map(as_json) else { continue };
        let Some(url) = rec.get("extensionURL").and_then(Value::as_str) else { continue };
        let main = rec.get("manifest").and_then(|m| m.get("main")).and_then(Value::as_str).unwrap_or(url);
        let name = main.rsplit('/').next().unwrap_or(main).trim().to_string();
        if name.ends_with(".js") {
            out.entry(name).or_insert_with(|| url.to_string());
        }
    }
    out
}

/// Reads an extension's source from the link the Marketplace used.
pub fn download(url: &str) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).build().into();
    let mut resp = agent.get(url).call().map_err(|e| format!("The download did not start: {e}"))?;
    let js = resp.body_mut().read_to_string().map_err(|e| format!("The download stopped: {e}"))?;
    if js.trim_start().starts_with('<') {
        return Err("The link gave a web page, not the extension".into());
    }
    if js.trim().is_empty() {
        return Err("The download was empty".into());
    }
    Ok(js)
}

/// Writes an extension into Spicetify's Extensions folder. Spicetify's config entry is set apart,
/// because the CLI writes it.
pub fn install(dir: &Path, file: &str, js: &str) -> Result<PathBuf, String> {
    if !safe_name(file) {
        return Err(format!("{file} is not an extension file name"));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let p = dir.join(file);
    std::fs::write(&p, js).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(p)
}

/// Takes an extension's file out of Spicetify's Extensions folder. Returns whether it was there.
pub fn remove(dir: &Path, file: &str) -> Result<bool, String> {
    if !safe_name(file) {
        return Err(format!("{file} is not an extension file name"));
    }
    match std::fs::remove_file(dir.join(file)) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", dir.join(file).display())),
    }
}

/// The `spicetify config` command that adds (`true`) or takes out (`false`) one extension. The CLI
/// adds or removes one name per call and leaves the other extensions alone.
pub fn config_command(file: &str, add: bool) -> Vec<String> {
    vec!["config".into(), "extensions".into(), if add { file.to_string() } else { format!("{file}-") }]
}

/// A plain file name inside the Extensions folder, nothing that walks out of it.
fn safe_name(file: &str) -> bool {
    !file.is_empty() && file.ends_with(".js") && !file.contains('/') && !file.contains('\\') && !file.contains("..")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spicetify::Extension;

    fn setup(files: &[(&str, bool)]) -> SpicetifySetup {
        SpicetifySetup {
            extensions: files
                .iter()
                .map(|(f, on)| Extension { file: f.to_string(), path: Some(PathBuf::from(format!("/x/{f}"))), enabled_in_config: *on, description: String::new() })
                .collect(),
            ..Default::default()
        }
    }

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("tonebox-ext-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    const ADBLOCK: &str = r#"{"marketplace:installed-extensions":"[\"marketplace:installed:rxri/spicetify-extensions/adblock/adblock.js\"]","marketplace:installed:rxri/spicetify-extensions/adblock/adblock.js":"{\"manifest\":{\"name\":\"adblockify\",\"main\":\"adblock/adblock.js\"},\"extensionURL\":\"https://raw.githubusercontent.com/rxri/spicetify-extensions/main/adblock/adblock.js\"}"}"#;

    /// The case that started this: the Marketplace calls it installed, the file is gone, and the row
    /// must say Install instead of pretending it is there.
    #[test]
    fn a_listed_extension_without_its_file_is_not_installed() {
        let mut urls = BTreeMap::new();
        urls.insert("adblock.js".to_string(), "https://example.invalid/adblock.js".to_string());
        let rows = rows(&SpicetifySetup::default(), &["adblock.js".into()], &urls);
        let row = rows.iter().find(|r| r.file == "adblock.js").expect("the row is listed");
        assert!(!row.installed(), "no file means not installed");
        assert_eq!(row.state(), State::Missing);
        assert!(row.broken(), "the list said installed, so this row is broken");
        assert!(row.fixable(), "the Marketplace link is known, so Install can work");
        assert_eq!(row.url.as_deref(), Some("https://example.invalid/adblock.js"));
    }

    /// The Marketplace alone can name an extension: its row offers Install even when Spicetify's
    /// config no longer lists it.
    #[test]
    fn a_marketplace_extension_without_a_file_is_listed_with_install() {
        let mut urls = BTreeMap::new();
        urls.insert("adblock.js".to_string(), "https://example.invalid/adblock.js".to_string());
        let rows = rows(&SpicetifySetup::default(), &[], &urls);
        let row = rows.iter().find(|r| r.file == "adblock.js").expect("the Marketplace row");
        assert_eq!(row.state(), State::Missing);
        assert!(row.fixable(), "Install must be offered");
    }

    /// A row with its file in place shows as installed, and its link (if any) is ignored.
    #[test]
    fn a_file_in_the_folder_shows_as_installed() {
        let rows = rows(&setup(&[("tovie-lean.js", true)]), &["tovie-lean.js".into()], &BTreeMap::new());
        let row = rows.iter().find(|r| r.file == "tovie-lean.js").expect("row");
        assert!(row.installed());
        assert_eq!(row.state(), State::On);
        assert!(!row.broken());
        assert!(!row.fixable());
    }

    /// The Install button writes the file, and the next look at the list says installed.
    #[test]
    fn the_install_button_puts_the_file_back() {
        let dir = tmp("install");
        assert!(!dir.exists());
        let p = install(&dir, "adblock.js", "// adblock\n").expect("install");
        assert!(p.exists() && p.ends_with("adblock.js"));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "// adblock\n");
        let rows = rows(&setup(&[("adblock.js", true)]), &["adblock.js".into()], &BTreeMap::new());
        assert_eq!(rows[0].state(), State::On);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Remove button deletes the file; the row falls back to Missing so Install comes back.
    #[test]
    fn the_remove_button_takes_the_file_out() {
        let dir = tmp("remove");
        install(&dir, "adblock.js", "// adblock\n").expect("install");
        assert_eq!(remove(&dir, "adblock.js"), Ok(true));
        assert!(!dir.join("adblock.js").exists());
        assert_eq!(remove(&dir, "adblock.js"), Ok(false), "a second Remove is harmless");
        let rows = rows(&SpicetifySetup::default(), &["adblock.js".into()], &BTreeMap::new());
        assert_eq!(rows[0].state(), State::Missing);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Marketplace export gives the link for the file name Spicetify saves.
    #[test]
    fn the_marketplace_export_gives_the_link_for_each_file() {
        let v: Value = serde_json::from_str(ADBLOCK).unwrap();
        let urls = urls_from_export(&v);
        assert_eq!(urls.get("adblock.js").map(String::as_str), Some("https://raw.githubusercontent.com/rxri/spicetify-extensions/main/adblock/adblock.js"));
    }

    /// The Marketplace sometimes saves `./dist/file.js` as the file: the plain name still matches.
    #[test]
    fn a_main_path_with_a_folder_keeps_only_the_file_name() {
        let v: Value = serde_json::from_str(
            r#"{"marketplace:installed-extensions":["k"],"k":{"manifest":{"main":"./dist/ai_band_blocker.js"},"extensionURL":"https://example.invalid/dist/ai_band_blocker.js"}}"#,
        )
        .unwrap();
        assert_eq!(urls_from_export(&v).get("ai_band_blocker.js").map(String::as_str), Some("https://example.invalid/dist/ai_band_blocker.js"));
    }

    /// Install and Remove only touch a plain file name inside the folder.
    #[test]
    fn a_name_that_walks_out_of_the_folder_is_refused() {
        let dir = tmp("unsafe");
        assert!(install(&dir, "../evil.js", "x").is_err());
        assert!(install(&dir, "C:\\evil.js", "x").is_err());
        assert!(install(&dir, "adblock.txt", "x").is_err());
        assert!(remove(&dir, "sub/adblock.js").is_err());
    }

    /// Install and Remove hand the CLI one name, in the form the CLI reads (`name-` takes it out).
    #[test]
    fn the_install_and_remove_commands_name_one_file() {
        assert_eq!(config_command("adblock.js", true), vec!["config", "extensions", "adblock.js"]);
        assert_eq!(config_command("adblock.js", false), vec!["config", "extensions", "adblock.js-"]);
    }
}
