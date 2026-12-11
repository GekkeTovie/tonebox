//! Lyrics: whether Tonebox can show them, and what Spotify answers for the song that plays.
//!
//! The button in the top bar only exists when one of two things is true: a lyrics extension is
//! enabled in Spicetify's config with its file really there, or the account is Premium. Both parts
//! are plain values here, so the rule can be tested without Spotify running.

use serde::{Deserialize, Serialize};

use crate::spicetify::SpicetifySetup;

/// One line of the lyrics, with when it starts (Spotify sends synced lyrics).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Line {
    #[serde(default)]
    pub ms: u64,
    #[serde(default)]
    pub words: String,
}

/// Spotify's answer about one song: why it did or did not get lyrics, and the lines themselves.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Lyrics {
    /// "ok" (lines follow), "missing" (Spotify has none for this song) or "none" (nothing plays).
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub artist: String,
    /// "LINE_SYNCED", "UNSYNCED" or empty.
    #[serde(default)]
    pub sync: String,
    #[serde(default)]
    pub lines: Vec<Line>,
}

impl Lyrics {
    pub fn has_lines(&self) -> bool {
        !self.lines.is_empty()
    }

    /// True when Spotify says the lines are timed. An unsynced answer also gives every line a
    /// `startTimeMs` (always 0), so a timestamp alone is no proof that a line has a moment: only
    /// Spotify's own `LINE_SYNCED` counts. The app never guesses a moment for a line.
    pub fn timed(&self) -> bool {
        !self.lines.is_empty() && self.sync.eq_ignore_ascii_case("LINE_SYNCED")
    }

    /// The line that plays at `pos_ms`: the last one that starts at or before it. None before the
    /// first line starts, and none at all while the lines are not timed.
    pub fn line_at(&self, pos_ms: f64) -> Option<usize> {
        if !self.timed() {
            return None;
        }
        self.lines.iter().rposition(|l| l.ms as f64 <= pos_ms)
    }

    /// Where a click on line `i` goes, or None when that line has no moment of its own. A line
    /// without one is never given an estimated moment: it simply cannot be clicked.
    pub fn jump_ms(&self, i: usize) -> Option<u64> {
        if !self.timed() {
            return None;
        }
        self.lines.get(i).map(|l| l.ms)
    }

    /// The lyrics as plain text, one line per line: what a person copies or an AI agent reads.
    pub fn text(&self) -> String {
        self.lines.iter().map(|l| l.words.as_str()).collect::<Vec<_>>().join("\n")
    }
}

/// A Spicetify extension that shows lyrics says so in its file name (`lyrics.js`, `lyrics-plus.js`).
pub fn is_lyrics_extension(file: &str) -> bool {
    file.to_ascii_lowercase().contains("lyric")
}

/// True when the config turns a lyrics extension on and its file is really on disk. A name in the
/// config alone is not enough: without the file the extension does nothing.
pub fn extension_on(setup: &SpicetifySetup) -> bool {
    setup.extensions.iter().any(|e| is_lyrics_extension(&e.file) && e.enabled_in_config && e.path.as_ref().is_some_and(|p| p.exists()))
}

/// Spotify's product state calls a paid account `premium`. Free and open accounts get no lyrics.
pub fn premium(product: &str) -> bool {
    let p = product.trim().to_ascii_lowercase();
    p.starts_with("premium") || p == "paid" || p == "unlimited"
}

/// The button shows when Spotify can show lyrics at all: through an extension, or through Premium.
pub fn visible(extension_on: bool, premium: bool) -> bool {
    extension_on || premium
}

/// The short line the page shows when there is nothing to list.
pub fn empty_message(why: &str) -> &'static str {
    match why {
        "none" => "Nothing is playing right now.",
        "missing" => "Spotify has no lyrics for this song.",
        _ => "Spotify did not send lyrics for this song.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spicetify::Extension;
    use std::path::PathBuf;

    fn setup_with(files: &[(&str, bool, bool)]) -> SpicetifySetup {
        let mut s = SpicetifySetup::default();
        s.extensions = files
            .iter()
            .map(|(file, enabled, on_disk)| Extension {
                file: file.to_string(),
                // The test binary's own file stands in for an extension that is really there.
                path: if *on_disk { Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")) } else { None },
                enabled_in_config: *enabled,
                description: String::new(),
            })
            .collect();
        s
    }

    #[test]
    fn the_button_shows_with_a_lyrics_extension_and_nothing_else() {
        let on = setup_with(&[("lyrics.js", true, true)]);
        assert!(extension_on(&on));
        assert!(!premium("free"));
        assert!(visible(extension_on(&on), premium("free")), "an extension alone is enough");
    }

    #[test]
    fn the_button_shows_with_premium_while_the_extension_is_off() {
        let off = setup_with(&[("lyrics.js", false, true), ("adblock.js", true, true)]);
        assert!(!extension_on(&off));
        assert!(premium("premium"));
        assert!(visible(extension_on(&off), premium("premium")), "Premium alone is enough");
    }

    #[test]
    fn the_button_stays_hidden_when_neither_is_true() {
        let off = setup_with(&[("adblock.js", true, true)]);
        assert!(!extension_on(&off));
        assert!(!premium("free"));
        assert!(!visible(extension_on(&off), premium("free")), "no extension and no Premium hides it");
    }

    #[test]
    fn a_lyrics_name_without_its_file_does_not_count() {
        let gone = setup_with(&[("lyrics.js", true, false)]);
        assert!(!extension_on(&gone), "a config name alone is not an extension that works");
        assert!(!visible(extension_on(&gone), premium("free")));
    }

    #[test]
    fn other_extensions_are_not_lyrics_ones() {
        for file in ["adblock.js", "ai_band_blocker.js", "tovie-prism.js", "tovie-lean.js"] {
            assert!(!is_lyrics_extension(file), "{file} is not a lyrics extension");
        }
        for file in ["lyrics.js", "lyrics-plus.js", "Lyrics.js", "new-lyrics-extension.js"] {
            assert!(is_lyrics_extension(file), "{file} is a lyrics extension");
        }
    }

    #[test]
    fn product_state_names_the_plan() {
        assert!(!premium(""));
        assert!(!premium("free"));
        assert!(!premium("open"));
        assert!(premium("premium"));
        assert!(premium("Premium"));
        assert!(premium("premium_family"));
        assert!(premium("paid"));
    }

    #[test]
    fn the_page_says_what_is_missing_in_short_words() {
        assert_eq!(empty_message("none"), "Nothing is playing right now.");
        assert_eq!(empty_message("missing"), "Spotify has no lyrics for this song.");
        assert!(empty_message("other").starts_with("Spotify did not send"));
    }

    #[test]
    fn the_line_that_plays_follows_the_position() {
        let mut l = Lyrics { sync: "LINE_SYNCED".into(), ..Default::default() };
        // Forty lines, three seconds apart: a long song, the way its lyrics arrive.
        l.lines = (0..40).map(|i| Line { ms: 2_000 + i * 3_000, words: format!("line {i}") }).collect();
        assert_eq!(l.line_at(0.0), None, "before the first line nothing is lit");
        assert_eq!(l.line_at(2_000.0), Some(0));
        assert_eq!(l.line_at(4_999.0), Some(0));
        assert_eq!(l.line_at(5_000.0), Some(1));
        assert_eq!(l.line_at(119_000.0), Some(39));
        assert_eq!(l.line_at(600_000.0), Some(39), "after the last line it stays there");
    }

    #[test]
    fn a_click_goes_to_that_lines_own_moment() {
        let mut l = Lyrics { sync: "LINE_SYNCED".into(), ..Default::default() };
        l.lines = (0..40).map(|i| Line { ms: 2_000 + i * 3_000, words: format!("line {i}") }).collect();
        assert_eq!(l.jump_ms(0), Some(2_000));
        assert_eq!(l.jump_ms(12), Some(38_000));
        assert_eq!(l.jump_ms(39), Some(119_000));
        assert_eq!(l.jump_ms(40), None, "there is no line 40");
    }

    #[test]
    fn lyrics_without_timestamps_have_no_line_and_no_jump() {
        let mut l = Lyrics { sync: "UNSYNCED".into(), ..Default::default() };
        l.lines = (0..10).map(|i| Line { ms: 0, words: format!("line {i}") }).collect();
        assert!(!l.timed(), "unsynced lines carry 0 and are not timed");
        assert_eq!(l.line_at(30_000.0), None);
        assert_eq!(l.jump_ms(3), None, "a line without a moment cannot be clicked");
        assert!(!Lyrics::default().timed(), "an empty answer has nothing to light");
        // A timed answer that says so but has no lines is not timed either.
        assert!(!Lyrics { sync: "LINE_SYNCED".into(), ..Default::default() }.timed());
    }

    #[test]
    fn an_answer_from_spotify_becomes_lines_and_text() {
        let json = r#"{"why":"ok","name":"Never Gonna Give You Up","artist":"Rick Astley","sync":"LINE_SYNCED",
            "lines":[{"ms":18870,"words":"We're no strangers to love"},{"ms":22850,"words":"You know the rules and so do I"}]}"#;
        let l: Lyrics = serde_json::from_str(json).unwrap();
        assert!(l.has_lines());
        assert_eq!(l.lines[1].ms, 22850);
        assert_eq!(l.text(), "We're no strangers to love\nYou know the rules and so do I");
        let none: Lyrics = serde_json::from_str(r#"{"why":"missing","name":"x","artist":"","sync":"","lines":[]}"#).unwrap();
        assert!(!none.has_lines());
    }
}
