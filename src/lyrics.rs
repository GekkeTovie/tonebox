//! Lyrics: whether Tonebox can show them, and what Spotify answers for the song that plays.
//!
//! The button in the top bar only exists when one of two things is true: a lyrics extension is
//! enabled in Spicetify's config with its file really there, or the account is Premium. Both parts
//! are plain values here, so the rule can be tested without Spotify running.

use serde::{Deserialize, Serialize};

use crate::spicetify::SpicetifySetup;

/// One word of a line with a moment of its own, from Spotify's `syllables` list. Spotify sends
/// that list empty for every track we can reach (see the PR that added this), so it is used only
/// when it really has entries: the page never makes a word up.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Syllable {
    /// When this word starts, in milliseconds.
    #[serde(default, alias = "startTimeMs", alias = "startTime")]
    pub ms: u64,
    #[serde(default, alias = "words")]
    pub text: String,
}

/// One line of the lyrics, with when it starts (Spotify sends synced lyrics).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Line {
    #[serde(default)]
    pub ms: u64,
    #[serde(default)]
    pub words: String,
    /// Word moments, one per word, when the source sends them. Empty for every track checked so
    /// far, and then nothing but the line lights up.
    #[serde(default)]
    pub syllables: Vec<Syllable>,
}

impl Line {
    /// True when this line has word moments the page can glow. Lines without them keep the look
    /// they had: only the line is lit.
    pub fn word_timed(&self) -> bool {
        self.syllables.iter().any(|s| !s.text.trim().is_empty())
    }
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
    /// The service the word moments came from, when they did not come from Spotify (see
    /// wordlyrics.rs). Empty when only the lines have moments.
    #[serde(default)]
    pub words_from: String,
    /// The shift added to those word moments to make them agree with Spotify's clock.
    #[serde(default)]
    pub word_offset_ms: i64,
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

    /// The word of line `i` that plays at `pos_ms`: the last one that starts at or before it. None
    /// when the line has no word moments, and none when `pos_ms` is outside the line (before it
    /// starts, or from the moment the next line starts). A word is never guessed.
    pub fn word_at(&self, i: usize, pos_ms: f64) -> Option<usize> {
        if !self.timed() {
            return None;
        }
        let line = self.lines.get(i)?;
        if !line.word_timed() || pos_ms < line.ms as f64 {
            return None;
        }
        if let Some(next) = self.lines.get(i + 1) {
            if pos_ms >= next.ms as f64 {
                return None;
            }
        }
        line.syllables.iter().enumerate().rev().find(|(_, s)| !s.text.trim().is_empty() && s.ms as f64 <= pos_ms).map(|(k, _)| k)
    }

    /// Where a click on line `i` goes, or None when that line has no moment of its own. A line
    /// without one is never given an estimated moment: it simply cannot be clicked.
    pub fn jump_ms(&self, i: usize) -> Option<u64> {
        if !self.timed() {
            return None;
        }
        self.lines.get(i).map(|l| l.ms)
    }

    /// A line that is only a music-note emoji becomes the plain note `♪`, so the lyrics font
    /// fallback draws it in the same colour and style as the words around it.
    pub fn normalize_note_lines(&mut self) {
        for line in &mut self.lines {
            let mut chars = line.words.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\u{FE0E}' | '\u{FE0F}'));
            if let Some(c) = chars.next() {
                if chars.next().is_none() && matches!(c, '🎵' | '🎶') {
                    line.words = "♪".into();
                }
            }
        }
    }

    /// The lyrics as plain text, one line per line.
    #[cfg(test)]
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
        l.lines = (0..40).map(|i| Line { ms: 2_000 + i * 3_000, words: format!("line {i}"), ..Default::default() }).collect();
        assert_eq!(l.line_at(0.0), None, "before the first line nothing is lit");
        assert_eq!(l.line_at(2_000.0), Some(0));
        assert_eq!(l.line_at(4_999.0), Some(0));
        assert_eq!(l.line_at(5_000.0), Some(1));
        assert_eq!(l.line_at(119_000.0), Some(39));
        assert_eq!(l.line_at(600_000.0), Some(39), "after the last line it stays there");
    }

    /// A timed line with one moment per word, the way a word-timed answer would arrive.
    fn word_timed() -> Lyrics {
        let mut l = Lyrics { sync: "LINE_SYNCED".into(), ..Default::default() };
        let mut first = Line { ms: 10_000, words: "When I get older".into(), ..Default::default() };
        first.syllables = vec![
            Syllable { ms: 10_000, text: "When".into() },
            Syllable { ms: 10_400, text: "I".into() },
            Syllable { ms: 10_800, text: "get".into() },
            Syllable { ms: 11_300, text: "older".into() },
        ];
        l.lines = vec![first, Line { ms: 15_000, words: "Losing my mind".into(), ..Default::default() }];
        l
    }

    #[test]
    fn the_word_that_plays_follows_the_word_moments() {
        let l = word_timed();
        assert_eq!(l.word_at(0, 9_999.0), None, "before the line starts there is no word");
        assert_eq!(l.word_at(0, 10_000.0), Some(0), "the first word starts exactly at the line");
        assert_eq!(l.word_at(0, 10_200.0), Some(0), "the middle of the first word is still that word");
        assert_eq!(l.word_at(0, 10_400.0), Some(1), "the next word takes over at its own moment");
        assert_eq!(l.word_at(0, 10_401.0), Some(1), "just after that moment it is the next word");
        assert_eq!(l.word_at(0, 14_999.0), Some(3), "the last word stays until the line ends");
        assert_eq!(l.word_at(0, 15_000.0), None, "outside the line: the next one plays, without words");
        assert_eq!(l.word_at(0, 600_000.0), None, "long after the line nothing is lit");
        assert_eq!(l.word_at(9, 10_200.0), None, "there is no line 9");
    }

    #[test]
    fn without_word_moments_only_the_line_is_lit() {
        let mut l = Lyrics { sync: "LINE_SYNCED".into(), ..Default::default() };
        l.lines = vec![Line { ms: 2_000, words: "line without words times".into(), ..Default::default() }];
        assert!(l.timed(), "the line itself is timed");
        assert!(!l.lines[0].word_timed(), "but it has no word moments");
        assert_eq!(l.word_at(0, 2_500.0), None, "so no word is lit up");
        let mut unsynced = word_timed();
        unsynced.sync = "UNSYNCED".into();
        assert_eq!(unsynced.word_at(0, 10_200.0), None, "without line timing word timing means nothing");
        let mut empty = word_timed();
        empty.lines[0].syllables.clear();
        assert_eq!(empty.word_at(0, 10_200.0), None, "an empty list lights no word");
    }

    #[test]
    fn word_moments_arrive_from_spotify_or_not_at_all() {
        let json = r#"{"sync":"LINE_SYNCED","lines":[{"ms":10000,"words":"When I get older",
            "syllables":[{"ms":10000,"text":"When"},{"ms":10400,"text":"I"}]}]}"#;
        let l: Lyrics = serde_json::from_str(json).unwrap();
        assert_eq!(l.word_at(0, 10_450.0), Some(1));
        // A line without the field (what Spotify sends today) keeps the old look.
        let plain: Lyrics = serde_json::from_str(r#"{"sync":"LINE_SYNCED","lines":[{"ms":10000,"words":"No words times"}]}"#).unwrap();
        assert!(!plain.lines[0].word_timed());
        assert_eq!(plain.word_at(0, 10_450.0), None);
    }

    #[test]
    fn a_click_goes_to_that_lines_own_moment() {
        let mut l = Lyrics { sync: "LINE_SYNCED".into(), ..Default::default() };
        l.lines = (0..40).map(|i| Line { ms: 2_000 + i * 3_000, words: format!("line {i}"), ..Default::default() }).collect();
        assert_eq!(l.jump_ms(0), Some(2_000));
        assert_eq!(l.jump_ms(12), Some(38_000));
        assert_eq!(l.jump_ms(39), Some(119_000));
        assert_eq!(l.jump_ms(40), None, "there is no line 40");
    }

    #[test]
    fn lyrics_without_timestamps_have_no_line_and_no_jump() {
        let mut l = Lyrics { sync: "UNSYNCED".into(), ..Default::default() };
        l.lines = (0..10).map(|i| Line { ms: 0, words: format!("line {i}"), ..Default::default() }).collect();
        assert!(!l.timed(), "unsynced lines carry 0 and are not timed");
        assert_eq!(l.line_at(30_000.0), None);
        assert_eq!(l.jump_ms(3), None, "a line without a moment cannot be clicked");
        assert!(!Lyrics::default().timed(), "an empty answer has nothing to light");
        // A timed answer that says so but has no lines is not timed either.
        assert!(!Lyrics { sync: "LINE_SYNCED".into(), ..Default::default() }.timed());
    }

    #[test]
    fn a_note_only_line_becomes_the_plain_note() {
        let mut l = Lyrics { lines: vec![
            Line { words: "🎵".into(), ..Default::default() },
            Line { words: " 🎶\u{FE0F} ".into(), ..Default::default() },
            Line { words: "♪".into(), ..Default::default() },
            Line { words: "I fall asleep 🎵".into(), ..Default::default() },
        ], ..Default::default() };
        l.normalize_note_lines();
        assert_eq!(l.text(), "♪\n♪\n♪\nI fall asleep 🎵");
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
