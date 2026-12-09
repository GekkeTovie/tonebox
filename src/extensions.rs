//! Spicetify extensions: which ones are really installed (their file is in Spicetify's Extensions
//! folder), which ones are only listed, and putting one back or taking it out again.
//!
//! The Marketplace keeps its own list in Spotify's page, together with the link it downloaded each
//! extension from. Tonebox reads that list over the debugging port, so a file that went missing can
//! be put back from the same link. Tonebox never ships another person's extension itself; the one
//! extension it carries is `extensions/webnowplaying.js`, written for Tonebox under its own MIT
//! licence, because the stock one does not work.
//!
//! Every known file has a title, where it comes from and one or two Dutch sentences that say what it
//! does. A file Tonebox does not know still gets a row, with the description from its own header.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::spicetify::SpicetifySetup;

/// Where an extension comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Origin {
    /// One of the extensions Spicetify ships.
    Spicetify,
    /// Installed from the Spicetify Marketplace.
    Marketplace,
    /// Made by Tovie for this PC (spicetify-tovie).
    Tovie,
    /// Written and carried by Tonebox.
    Tonebox,
}

impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Origin::Spicetify => "Spicetify",
            Origin::Marketplace => "Marketplace",
            Origin::Tovie => "TOVIE",
            Origin::Tonebox => "Tonebox",
        }
    }
}

/// What Tonebox may do with an extension.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Policy {
    /// Install, remove and turn on or off.
    Supported,
    /// It gets around Spotify's ads or the limits of a free account, which Tonebox does not do.
    NoAds,
}

/// One extension Tonebox knows by name.
#[derive(Clone, Copy, Debug)]
pub struct Known {
    pub file: &'static str,
    pub title: &'static str,
    pub origin: Origin,
    pub policy: Policy,
    /// One or two Dutch sentences: what it does, and what Tonebox already does itself.
    pub summary: &'static str,
}

/// The extensions Tonebox can name. Any other file Spicetify or the Marketplace lists still gets a
/// row, from the file's own header, so nothing disappears from the page.
pub const KNOWN: &[Known] = &[
    Known {
        file: "autoSkipExplicit.js",
        title: "Auto Skip Explicit",
        origin: Origin::Spicetify,
        policy: Policy::Supported,
        summary: "Slaat nummers met een expliciet label automatisch over. Je zet het aan of uit in Spotify's profielmenu.",
    },
    Known {
        file: "autoSkipVideo.js",
        title: "Auto Skip Video",
        origin: Origin::Spicetify,
        policy: Policy::Supported,
        summary: "Slaat videonummers en canvas-video's over en gaat meteen door naar het volgende nummer.",
    },
    Known {
        file: "bookmark.js",
        title: "Bookmark",
        origin: Origin::Spicetify,
        policy: Policy::Supported,
        summary: "Bewaart een nummer, album of playlist, of een moment in een nummer, om er later naar terug te gaan.",
    },
    Known {
        file: "fullAppDisplay.js",
        title: "Full App Display",
        origin: Origin::Spicetify,
        policy: Policy::Supported,
        summary: "Toont een groot scherm met hoes en titel in Spotify's eigen venster. Tonebox is zelf al zo'n scherm, dus je hebt hem hier niet nodig.",
    },
    Known {
        file: "keyboardShortcut.js",
        title: "Keyboard Shortcut",
        origin: Origin::Spicetify,
        policy: Policy::Supported,
        summary: "Voegt extra sneltoetsen toe aan Spotify, zoals navigatie en volume. Tonebox heeft zijn eigen sneltoetsen.",
    },
    Known {
        file: "loopyLoop.js",
        title: "Loopy Loop",
        origin: Origin::Spicetify,
        policy: Policy::Supported,
        summary: "Zet twee punten op de voortgangsbalk en herhaalt steeds het stuk ertussen.",
    },
    Known {
        file: "popupLyrics.js",
        title: "Popup Lyrics",
        origin: Origin::Spicetify,
        policy: Policy::Supported,
        summary: "Haalt songteksten op en toont ze in een pop-up in Spotify's venster. Tonebox heeft een eigen songtekstpagina.",
    },
    Known {
        file: "shuffle+.js",
        title: "Shuffle+",
        origin: Origin::Spicetify,
        policy: Policy::Supported,
        summary: "Schudt de wachtrij echt willekeurig door elkaar, zonder de voorkeur die Spotify's shuffle soms heeft.",
    },
    Known {
        file: "trashbin.js",
        title: "Trashbin",
        origin: Origin::Spicetify,
        policy: Policy::Supported,
        summary: "Gooit een nummer definitief weg, zodat je het nooit meer hoort.",
    },
    Known {
        file: "webnowplaying.js",
        title: "WebNowPlaying",
        origin: Origin::Tonebox,
        policy: Policy::Supported,
        summary: "Stuurt wat Spotify speelt naar WebNowPlaying op je bureaublad, zoals een Rainmeter-skin, en laat dat de speler bedienen. Tonebox heeft deze versie zelf geschreven.",
    },
    Known {
        file: "tovie-lean.js",
        title: "TOVIE LEAN",
        origin: Origin::Tovie,
        policy: Policy::Supported,
        summary: "Houdt Spotify's verborgen pagina rustig: minder beeldwerk en minder geheugen. Tonebox heeft zijn eigen Lean-modus, dus dit is vooral voor Spotify's eigen venster.",
    },
    Known {
        file: "tovie-prism.js",
        title: "TOVIE PRISM",
        origin: Origin::Tovie,
        policy: Policy::Supported,
        summary: "Geeft de hoes een kleurige gloed en extra effecten in Spotify's venster. Tonebox heeft de cover glow zelf.",
    },
    Known {
        file: "adblock.js",
        title: "adblockify",
        origin: Origin::Marketplace,
        policy: Policy::NoAds,
        summary: "Blokkeert advertenties en zet je account op premium. Tonebox doet hier niet aan mee: advertenties blijven spelen.",
    },
    Known {
        file: "ai_band_blocker.js",
        title: "AI Band Blocker",
        origin: Origin::Marketplace,
        policy: Policy::Supported,
        summary: "Slaat nummers over van artiesten die als AI-gemaakt te boek staan.",
    },
];

/// Tonebox's own WebNowPlaying adapter, kept next to this source and installed when the person
/// asks for it. Written for Tonebox under its MIT licence; no other adapter is copied.
pub const WEB_NOWPLAYING: &str = include_str!("../extensions/webnowplaying.js");

/// The file Tonebox itself can write, if an extension has no Marketplace link.
pub fn bundled(file: &str) -> Option<&'static str> {
    match file {
        "webnowplaying.js" => Some(WEB_NOWPLAYING),
        _ => None,
    }
}

/// What Tonebox knows about one file.
pub fn known(file: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|k| k.file == file)
}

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

/// One extension in the list on the Extensions page.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub file: String,
    pub path: Option<PathBuf>,
    /// Spicetify's config lists it.
    pub enabled: bool,
    /// Spotify's running page or Spicetify's config knows the name.
    pub listed: bool,
    /// The person's name for it, or the file name without `.js`.
    pub title: String,
    /// One or two Dutch sentences: what it does.
    pub summary: String,
    pub origin: Origin,
    /// Tonebox will not install this one, and says why.
    pub blocked: bool,
    /// Tonebox carries its own file for this one.
    pub bundled: bool,
    /// The file on disk is the stock one, while Tonebox carries a better version.
    pub stale: bool,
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

    /// Whether Tonebox can put the file back itself (the Marketplace's link, or its own file).
    pub fn fixable(&self) -> bool {
        !self.installed() && !self.blocked && (self.url.is_some() || self.bundled)
    }

    /// Rows the person has to look at come first: no file, a file Tonebox can improve, or a policy
    /// Tonebox does not follow.
    pub fn attention(&self) -> bool {
        self.blocked || !self.installed() || self.stale
    }
}

/// The list the page shows: every extension Tonebox knows, with its real state.
pub fn rows(setup: &SpicetifySetup, live: &[String], urls: &BTreeMap<String, String>) -> Vec<Row> {
    fn row(file: &str, path: Option<PathBuf>, enabled: bool, listed: bool, description: &str, url: Option<String>) -> Row {
        let k = known(file);
        let own = bundled(file);
        let stale = match (own, path.as_ref().and_then(|p| std::fs::read_to_string(p).ok())) {
            (Some(want), Some(have)) => have.replace("\r\n", "\n") != want.replace("\r\n", "\n"),
            _ => false,
        };
        Row {
            file: file.to_string(),
            path,
            enabled,
            listed,
            title: k.map(|k| k.title.to_string()).unwrap_or_else(|| file.trim_end_matches(".js").to_string()),
            summary: k.map(|k| k.summary.to_string()).unwrap_or_else(|| description.to_string()),
            origin: k.map(|k| k.origin).unwrap_or(Origin::Marketplace),
            blocked: k.map(|k| k.policy == Policy::NoAds).unwrap_or(false),
            bundled: own.is_some(),
            stale,
            url,
        }
    }
    let mut out: Vec<Row> = setup
        .extensions
        .iter()
        .map(|e| row(&e.file, e.path.clone(), e.enabled_in_config, e.enabled_in_config || live.iter().any(|l| l == &e.file), &e.description, urls.get(&e.file).cloned()))
        .collect();
    for l in live {
        if !out.iter().any(|r| &r.file == l) {
            out.push(row(l, None, false, true, "", urls.get(l).cloned()));
        }
    }
    // The Marketplace keeps its own list: a file that went missing is still a row with Install,
    // even after Spicetify's config stopped naming it.
    for (file, url) in urls {
        if !out.iter().any(|r| &r.file == file) {
            out.push(row(file, None, false, true, "", Some(url.clone())));
        }
    }
    out.sort_by_key(|r| (!r.attention(), !r.installed(), !r.enabled, r.title.to_lowercase()));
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

/// `spicetify apply`: the step that makes Spotify use what the config says.
pub fn apply_command() -> Vec<String> {
    vec!["apply".to_string()]
}

/// The spicetify commands for an extension change: the config line, then apply, so Spotify uses it
/// at once and the person does not have to run anything.
pub fn change_steps(file: &str, add: bool) -> Vec<Vec<String>> {
    vec![config_command(file, add), apply_command()]
}

/// A plain file name inside the Extensions folder, nothing that walks out of it.
fn safe_name(file: &str) -> bool {
    !file.is_empty() && file.ends_with(".js") && !file.contains('/') && !file.contains('\\') && !file.contains("..")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spicetify::Extension;

    #[test]
    fn every_extension_change_applies_spicetify_at_once() {
        for add in [true, false] {
            let steps = super::change_steps("lyrics.js", add);
            assert_eq!(steps.len(), 2, "a change is the config line plus apply");
            assert_eq!(steps[0][0], "config");
            assert_eq!(steps[0][1], "extensions");
            assert!(steps[0][2].starts_with("lyrics.js"), "the config line names the file");
            assert_eq!(steps[1], vec!["apply".to_string()], "the last step is spicetify apply");
        }
    }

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
        urls.insert("extra-tools.js".to_string(), "https://example.invalid/extra-tools.js".to_string());
        let list = rows(&SpicetifySetup::default(), &["extra-tools.js".into()], &urls);
        let row = list.iter().find(|r| r.file == "extra-tools.js").expect("the row is listed");
        assert!(!row.installed(), "no file means not installed");
        assert_eq!(row.state(), State::Missing);
        assert!(row.broken(), "the list said installed, so this row is broken");
        assert!(row.fixable(), "the Marketplace link is known, so Install can work");
        assert_eq!(row.url.as_deref(), Some("https://example.invalid/extra-tools.js"));
    }

    /// Adblocking gets around Spotify's ads and the limits of a free account. Tonebox keeps to the
    /// app's own rule: ads play. Its row explains that and never offers Install.
    #[test]
    fn an_adblocker_is_explained_but_not_offered() {
        let mut urls = BTreeMap::new();
        urls.insert("adblock.js".to_string(), "https://example.invalid/adblock.js".to_string());
        let list = rows(&SpicetifySetup::default(), &[], &urls);
        let row = list.iter().find(|r| r.file == "adblock.js").expect("the adblock row");
        assert!(row.blocked);
        assert!(!row.fixable(), "Tonebox must not put an adblocker back");
        assert!(row.summary.contains("advertenties"), "the row says why in Dutch");
    }

    /// The Marketplace alone can name an extension: its row offers Install even when Spicetify's
    /// config no longer lists it.
    #[test]
    fn a_marketplace_extension_without_a_file_is_listed_with_install() {
        let mut urls = BTreeMap::new();
        urls.insert("extra-tools.js".to_string(), "https://example.invalid/extra-tools.js".to_string());
        let list = rows(&SpicetifySetup::default(), &[], &urls);
        let row = list.iter().find(|r| r.file == "extra-tools.js").expect("the Marketplace row");
        assert_eq!(row.state(), State::Missing);
        assert!(row.fixable(), "Install must be offered");
    }

    /// A row with its file in place shows as installed, and its link (if any) is ignored.
    #[test]
    fn a_file_in_the_folder_shows_as_installed() {
        let list = rows(&setup(&[("tovie-lean.js", true)]), &["tovie-lean.js".into()], &BTreeMap::new());
        let row = list.iter().find(|r| r.file == "tovie-lean.js").expect("row");
        assert!(row.installed());
        assert_eq!(row.state(), State::On);
        assert!(!row.broken());
        assert!(!row.fixable());
        assert!(row.summary.contains("minder geheugen"), "the Dutch summary is on the row");
    }

    /// The Install button writes the file, and the next look at the list says installed.
    #[test]
    fn the_install_button_puts_the_file_back() {
        let dir = tmp("install");
        assert!(!dir.exists());
        let p = install(&dir, "extra-tools.js", "// extra\n").expect("install");
        assert!(p.exists() && p.ends_with("extra-tools.js"));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "// extra\n");
        let list = rows(&setup(&[("extra-tools.js", true)]), &["extra-tools.js".into()], &BTreeMap::new());
        assert_eq!(list[0].state(), State::On);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Remove button deletes the file; the row falls back to Missing so Install comes back.
    #[test]
    fn the_remove_button_takes_the_file_out() {
        let dir = tmp("remove");
        let file = "extra-tools.js";
        install(&dir, file, "// extra\n").expect("install");
        assert_eq!(remove(&dir, file), Ok(true));
        assert!(!dir.join(file).exists());
        assert_eq!(remove(&dir, file), Ok(false), "a second Remove is harmless");
        let list = rows(&SpicetifySetup::default(), &[file.into()], &BTreeMap::new());
        assert_eq!(list[0].state(), State::Missing);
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

    /// Every named extension has a real title and a Dutch summary, and the list covers the stock
    /// set, both TOVIE files, the two Marketplace rows and our own adapter.
    #[test]
    fn every_known_extension_has_a_title_and_a_dutch_summary() {
        for k in KNOWN {
            assert!(k.file.ends_with(".js"), "{} is a file name", k.file);
            assert!(!k.title.is_empty(), "{} has a title", k.file);
            assert!(k.summary.len() > 30, "{} has a real summary", k.file);
            assert!(k.summary.ends_with('.'), "{} ends its summary with a full stop", k.file);
        }
        for file in [
            "autoSkipExplicit.js",
            "autoSkipVideo.js",
            "bookmark.js",
            "fullAppDisplay.js",
            "keyboardShortcut.js",
            "loopyLoop.js",
            "popupLyrics.js",
            "shuffle+.js",
            "trashbin.js",
            "webnowplaying.js",
            "tovie-lean.js",
            "tovie-prism.js",
            "adblock.js",
            "ai_band_blocker.js",
        ] {
            assert!(known(file).is_some(), "{file} is named");
        }
        assert_eq!(known("webnowplaying.js").map(|k| k.origin), Some(Origin::Tonebox));
    }

    /// WebNowPlaying has no Marketplace link on this PC. Tonebox's own file must be enough to put it
    /// back, and the row must say so.
    #[test]
    fn webnowplaying_can_be_put_back_without_a_marketplace_link() {
        let list = rows(&SpicetifySetup::default(), &["webnowplaying.js".into()], &BTreeMap::new());
        let row = list.iter().find(|r| r.file == "webnowplaying.js").expect("the WebNowPlaying row");
        assert!(row.bundled);
        assert!(row.fixable(), "Tonebox carries its own file");
        assert!(row.url.is_none());
    }

    /// A stock WebNowPlaying file differs from the one Tonebox carries, so the row offers an update.
    #[test]
    fn a_stock_webnowplaying_file_is_marked_for_update() {
        let dir = tmp("stale");
        install(&dir, "webnowplaying.js", "// the stock adapter\n").expect("install");
        let mut s = setup(&[("webnowplaying.js", true)]);
        s.extensions[0].path = Some(dir.join("webnowplaying.js"));
        let list = rows(&s, &[], &BTreeMap::new());
        assert!(list[0].stale, "the row knows its file is not Tonebox's version");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Our adapter is small, reconnects with a growing wait, and clears its timer: it must not become
    /// a loop that burns CPU when nothing listens.
    #[test]
    fn the_bundled_adapter_waits_between_tries() {
        assert!(WEB_NOWPLAYING.len() < 16_000, "the adapter stays small");
        assert!(WEB_NOWPLAYING.contains("MAX_WAIT_MS = 30000"));
        assert!(WEB_NOWPLAYING.contains("clearInterval(tick)"));
        assert!(WEB_NOWPLAYING.contains("clearTimeout(retry)"));
        assert!(WEB_NOWPLAYING.contains("window.__toneboxWebNowPlaying"));
        assert!(!WEB_NOWPLAYING.contains("reconnectAttempts +="), "the stock adapter's runaway counter is gone");
    }
}
