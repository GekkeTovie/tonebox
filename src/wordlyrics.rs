//! Word times for the lyrics page, from free lyrics services.
//!
//! Spotify times its lyrics per line and sends the `syllables` list empty, so a word cannot be
//! picked from its answer (see `lyrics.rs`). Two free services do send word or syllable moments:
//! Better Lyrics (TTML) and Karalyr (enhanced LRC). Their moments are measured against Spotify's
//! own line moments and shifted by the median difference, so the word that glows is the word that
//! plays. Everything fetched is kept per track on disk; a second look is a file read.
//!
//! A service that is down, slow or empty is skipped without a word to the person: the page then
//! keeps the look it had, with only the line lit.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::lyrics::{Line, Lyrics, Syllable};

/// What a lookup needs to find the right recording.
#[derive(Clone, Debug, Default)]
pub struct Request {
    /// The Spotify track id: the name of its cache file.
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The track length in whole seconds; both services match on it.
    pub secs: u64,
}

/// Word moments for one song, already lined up with Spotify's lines and shifted to its clock.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct WordTimes {
    /// The service the moments came from, as the page names it.
    pub source: String,
    /// The shift added to every moment, in milliseconds (Spotify's clock minus the service's).
    pub offset_ms: i64,
    /// One entry per Spotify line, in the same order; empty where that line has no word moments.
    pub lines: Vec<Vec<Syllable>>,
}

impl WordTimes {
    pub fn has_words(&self) -> bool {
        self.lines.iter().any(|l| !l.is_empty())
    }
}

/// A line as a service sends it, before it is matched to Spotify's lines.
#[derive(Clone, Debug, Default, PartialEq)]
struct ExtLine {
    ms: u64,
    text: String,
    words: Vec<Syllable>,
}

fn cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("tonebox").join("wordlyrics")
}

fn cache_path(id: &str) -> PathBuf {
    let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    cache_dir().join(format!("{safe}.json"))
}

/// What was kept for this track, if anything. A file that cannot be read is simply a miss.
pub fn load(id: &str) -> Option<WordTimes> {
    let text = std::fs::read_to_string(cache_path(id)).ok()?;
    let w: WordTimes = serde_json::from_str(&text).ok()?;
    w.has_words().then_some(w)
}

fn store(id: &str, w: &WordTimes) {
    let _ = std::fs::create_dir_all(cache_dir());
    if let Ok(text) = serde_json::to_string(w) {
        let _ = std::fs::write(cache_path(id), text);
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        // A 401 or 404 is an answer, not a broken connection: the body says why.
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(6)))
        .timeout_connect(Some(Duration::from_secs(2)))
        .build()
        .into()
}

fn get(url: &str, header: Option<(&str, &str)>) -> Option<String> {
    let a = agent();
    let mut req = a.get(url).header("User-Agent", "Tonebox (https://github.com/GekkeTovie/tonebox)");
    if let Some((k, v)) = header {
        req = req.header(k, v);
    }
    let resp = match req.call() {
        Ok(r) => r,
        Err(e) => {
            crate::logger::info(&format!("word times: request failed ({e}) for {url}"));
            return None;
        }
    };
    let status = resp.status();
    let body = resp.into_body().with_config().limit(2 * 1024 * 1024).read_to_vec().ok()?;
    let text = String::from_utf8(body).ok()?;
    if !status.is_success() {
        crate::logger::info(&format!("word times: {status} for {url}: {}", text.chars().take(140).collect::<String>()));
        return None;
    }
    Some(text)
}

fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The name this client gives itself, as Karalyr asks for in its `X-Karalyr-Client` header.
const KARALYR_CLIENT: &str = "Tonebox/0.1.15 (https://github.com/GekkeTovie/tonebox)";

fn from_better_lyrics(req: &Request) -> Option<Vec<ExtLine>> {
    let url = format!(
        "https://api.betterlyrics.org/getLyrics?s={}&a={}&al={}&d={}",
        enc(&req.title),
        enc(&req.artist),
        enc(&req.album),
        req.secs
    );
    let body = get(&url, None)?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let ttml = v.get("ttml")?.as_str()?;
    let lines = parse_ttml(ttml);
    (!lines.is_empty()).then_some(lines)
}

fn from_karalyr(req: &Request) -> Option<Vec<ExtLine>> {
    let url = format!(
        "https://www.karalyr.com/api/get?artist_name={}&track_name={}&album_name={}&duration={}",
        enc(&req.artist),
        enc(&req.title),
        enc(&req.album),
        req.secs
    );
    let body = get(&url, Some(("X-Karalyr-Client", KARALYR_CLIENT)))?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let lrc = v.get("syncedLyrics")?.as_str()?;
    let lines = parse_enhanced_lrc(lrc);
    (!lines.is_empty()).then_some(lines)
}

/// Looks the word moments up: the file first, then the services in the order the measurements
/// support. Returns moments only when they line up with this song's lines.
pub fn resolve(req: &Request, spot: &[Line]) -> Option<WordTimes> {
    if req.id.is_empty() || spot.is_empty() {
        return None;
    }
    if let Some(w) = load(&req.id) {
        // A cached answer for another cut of the song has a different number of lines.
        if w.lines.len() == spot.len() {
            crate::logger::info(&format!("word times: {} from the cache for {}", w.source, req.title));
            return Some(w);
        }
    }
    for (name, fetch) in [("Better Lyrics", from_better_lyrics as fn(&Request) -> Option<Vec<ExtLine>>), ("Karalyr", from_karalyr)] {
        let Some(ext) = fetch(req) else {
            crate::logger::info(&format!("word times: {name} has nothing for {}", req.title));
            continue;
        };
        match correct(spot, &ext, name) {
            Some(w) => {
                crate::logger::info(&format!(
                    "word times: {} for {} ({} lines, shift {} ms)",
                    name,
                    req.title,
                    w.lines.iter().filter(|l| !l.is_empty()).count(),
                    w.offset_ms
                ));
                store(&req.id, &w);
                return Some(w);
            }
            None => crate::logger::info(&format!("word times: {name} lines do not line up for {}", req.title)),
        }
    }
    None
}

/// Puts the moments on the lyrics the page already shows, and says where they came from.
pub fn apply(l: &mut Lyrics, w: &WordTimes) {
    if w.lines.len() != l.lines.len() {
        return;
    }
    for (line, words) in l.lines.iter_mut().zip(&w.lines) {
        line.syllables = words.clone();
    }
    l.words_from = w.source.clone();
    l.word_offset_ms = w.offset_ms;
}

/// A service moment, seconds or `hh:mm:ss.mmm`, in milliseconds.
fn ms_of(t: &str) -> Option<u64> {
    let t = t.trim();
    let val = |s: &str| s.trim().parse::<f64>().ok();
    if let Some(v) = val(t) {
        return Some((v * 1000.0).round() as u64);
    }
    let mut secs = 0.0;
    for (i, part) in t.split(':').enumerate() {
        let v = val(part)?;
        secs = secs * 60.0 + v;
        if i > 2 {
            return None;
        }
    }
    Some((secs * 1000.0).round() as u64)
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&")
}

/// The first `name="value"` in a tag, for `begin="..."`.
fn attr(tag: &str, name: &str) -> Option<String> {
    let pat = format!("{name}=\"");
    let start = tag.find(&pat)? + pat.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// TTML from Better Lyrics: one `<p>` per line, with a `<span>` per word or syllable. Spans are
/// joined back into words, so a syllable split takes the moment of its first piece.
fn parse_ttml(xml: &str) -> Vec<ExtLine> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(p) = rest.find("<p") {
        let after = &rest[p..];
        let Some(open_end) = after.find('>') else { break };
        let open = &after[..open_end];
        let Some(begin) = attr(open, "begin").and_then(|t| ms_of(&t)) else {
            rest = &after[open_end + 1..];
            continue;
        };
        let Some(close) = after.find("</p>") else { break };
        let body = &after[open_end + 1..close];
        rest = &after[close + 4..];

        // Every character with the moment of the span it sits in.
        let mut chars: Vec<(u64, char)> = Vec::new();
        let mut body_rest = body;
        while let Some(s) = body_rest.find("<span") {
            let lead = &body_rest[..s];
            let last = chars.last().map(|c| c.0).unwrap_or(begin);
            chars.extend(lead.chars().map(|c| (last, c)));
            let after_span = &body_rest[s..];
            let Some(se) = after_span.find('>') else { break };
            let span_open = &after_span[..se];
            let span_ms = attr(span_open, "begin").and_then(|t| ms_of(&t)).unwrap_or(last);
            let Some(sc) = after_span.find("</span>") else { break };
            let text = unescape(&after_span[se + 1..sc]);
            chars.extend(text.chars().map(|c| (span_ms, c)));
            body_rest = &after_span[sc + 7..];
        }
        for c in unescape(body_rest).chars() {
            let last = chars.last().map(|c| c.0).unwrap_or(begin);
            chars.push((last, c));
        }

        let line = build_line(chars);
        if !line.text.is_empty() {
            out.push(line);
        }
    }
    out
}

/// Better Lyrics puts the text of a word in one or more spans; a space ends the word.
fn build_line(chars: Vec<(u64, char)>) -> ExtLine {
    let mut text = String::new();
    let mut words: Vec<Syllable> = Vec::new();
    let mut current: Option<Syllable> = None;
    for (ms, ch) in chars {
        if ch.is_whitespace() {
            if let Some(w) = current.take() {
                if !w.text.is_empty() {
                    words.push(w);
                }
            }
            text.push(' ');
            continue;
        }
        text.push(ch);
        match &mut current {
            Some(w) => w.text.push(ch),
            None => current = Some(Syllable { ms, text: ch.to_string() }),
        }
    }
    if let Some(w) = current {
        if !w.text.is_empty() {
            words.push(w);
        }
    }
    let ms = words.first().map(|w| w.ms).unwrap_or(0);
    ExtLine { ms, text: text.trim().to_string(), words }
}

/// Enhanced LRC from Karalyr: `[mm:ss.mmm]` starts a line, `<mm:ss.mmm>` starts a word.
fn parse_enhanced_lrc(lrc: &str) -> Vec<ExtLine> {
    let mut out = Vec::new();
    for raw in lrc.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let Some((line_ms, body)) = line_ts(line) else { continue };
        let mut pieces: Vec<String> = Vec::new();
        let mut words = Vec::new();
        let mut rest = body;
        loop {
            let Some(lt) = rest.find('<') else {
                pieces.push(rest.trim().to_string());
                break;
            };
            pieces.push(rest[..lt].trim().to_string());
            let Some(gt) = rest[lt..].find('>') else { break };
            let inside = &rest[lt + 1..lt + gt];
            rest = &rest[lt + gt + 1..];
            let Some(t) = ms_of(inside) else { continue };
            // The text of this word runs until the next word marker.
            let end = rest.find('<').unwrap_or(rest.len());
            let w = unescape(rest[..end].trim());
            if !w.is_empty() {
                words.push(Syllable { ms: t, text: w.clone() });
                pieces.push(w);
            }
            rest = &rest[end..];
        }
        let line_text = pieces.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
        if !line_text.is_empty() {
            out.push(ExtLine { ms: line_ms, text: line_text, words });
        }
    }
    out
}

/// The `[mm:ss.mmm]` at the start of a line, and the rest.
fn line_ts(s: &str) -> Option<(u64, &str)> {
    let s = s.trim_start();
    if !s.starts_with('[') {
        return None;
    }
    let end = s.find(']')?;
    let inside = &s[1..end];
    // Tags such as [ti:...] and [ar:...] carry no moment.
    if inside.split(':').count() != 2 || inside.split(':').next()?.parse::<f64>().is_err() {
        return None;
    }
    let ms = ms_of(inside)?;
    Some((ms, s[end + 1..].trim_start()))
}

/// Lowercase words only, so the same line written slightly differently still matches.
fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Spotify's lines and the service's lines, matched by their words in the longest common run.
/// The order is kept, so a chorus lands on its own repeat, and a service that sends extra lines
/// (a translation, a credit) only loses those lines instead of shifting every line after them.
fn align(spot: &[Line], ext: &[ExtLine]) -> Vec<(usize, usize)> {
    let a: Vec<String> = spot.iter().map(|l| norm(&l.words)).collect();
    let b: Vec<String> = ext.iter().map(|e| norm(&e.text)).collect();
    let (n, m) = (a.len(), b.len());
    // run[i][j]: how many lines still match from Spotify's line i and the service's line j on.
    let mut run = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            run[i][j] = if !a[i].is_empty() && a[i] == b[j] {
                run[i + 1][j + 1] + 1
            } else {
                run[i + 1][j].max(run[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0usize, 0usize);
    let mut pairs = Vec::new();
    while i < n && j < m {
        if !a[i].is_empty() && a[i] == b[j] {
            pairs.push((i, j));
            i += 1;
            j += 1;
        } else if run[i + 1][j] >= run[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

/// The moment shift between the service and Spotify: the median of the matched lines. The spread
/// is checked too, because a service that hands back another recording would otherwise light the
/// wrong word all song long.
fn correct(spot: &[Line], ext: &[ExtLine], source: &str) -> Option<WordTimes> {
    let pairs = align(spot, ext);
    if pairs.len() < 4 {
        return None;
    }
    let mut diffs: Vec<i64> = pairs.iter().map(|&(i, k)| spot[i].ms as i64 - ext[k].ms as i64).collect();
    diffs.sort_unstable();
    let offset = diffs[diffs.len() / 2];
    let q1 = diffs[diffs.len() / 4];
    let q3 = diffs[diffs.len() * 3 / 4];
    if q3 - q1 > 2_500 {
        return None;
    }
    let mut lines = vec![Vec::new(); spot.len()];
    for &(i, k) in &pairs {
        if ext[k].words.is_empty() {
            continue;
        }
        let shifted: Vec<Syllable> = ext[k]
            .words
            .iter()
            .filter_map(|w| {
                let ms = w.ms as i64 + offset;
                (ms >= 0).then(|| Syllable { ms: ms as u64, text: w.text.clone() })
            })
            .collect();
        if !shifted.is_empty() {
            lines[i] = shifted;
        }
    }
    let w = WordTimes { source: source.to_string(), offset_ms: offset, lines };
    w.has_words().then_some(w)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(lines: &[(&str, u64)]) -> Vec<Line> {
        lines.iter().map(|(w, ms)| Line { ms: *ms, words: w.to_string(), ..Default::default() }).collect()
    }

    const TTML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
<p begin="00:00:19.733" end="00:00:22.000"><span begin="00:00:19.733" end="00:00:20.000">We&#39;re </span><span begin="00:00:20.095" end="00:00:20.300">no </span><span begin="00:00:20.378" end="00:00:20.800">stran</span><span begin="00:00:20.600" end="00:00:20.900">gers </span><span begin="00:00:20.911" end="00:00:21.200">to </span><span begin="00:00:21.300" end="00:00:21.600">love</span></p>
<p begin="00:00:22.850" end="00:00:25.000"><span begin="00:00:22.850" end="00:00:23.100">You </span><span begin="00:00:23.200" end="00:00:23.500">know </span></p>
</div></body></tt>"#;

    #[test]
    fn ttml_becomes_lines_and_words() {
        let lines = parse_ttml(TTML);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "We're no strangers to love");
        assert_eq!(lines[0].ms, 19_733);
        let words: Vec<&str> = lines[0].words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(words, ["We're", "no", "strangers", "to", "love"], "a split word stays one word and keeps its first moment");
        assert_eq!(lines[0].words[2].ms, 20_378);
        assert_eq!(lines[1].words.len(), 2);
    }

    #[test]
    fn enhanced_lrc_becomes_lines_and_words() {
        let lrc = "[ti:Song]\n[00:18.87] <00:18.87>We're <00:19.20>no <00:19.60>strangers\n[00:22.85] <00:22.85>You <00:23.20>know";
        let lines = parse_enhanced_lrc(lrc);
        assert_eq!(lines.len(), 2, "the [ti:] tag is not a line");
        assert_eq!(lines[0].ms, 18_870);
        assert_eq!(lines[0].text, "We're no strangers");
        assert_eq!(lines[0].words.len(), 3);
        assert_eq!(lines[1].words[1].ms, 23_200);
        // A plain LRC has no word markers: the line is there, no word is made up.
        let plain = parse_enhanced_lrc("[00:18.87]We're no strangers");
        assert_eq!(plain.len(), 1);
        assert!(plain[0].words.is_empty());
    }

    #[test]
    fn the_shift_between_the_service_and_spotify_is_the_middle_line() {
        let s = spot(&[("one", 10_000), ("two", 15_000), ("three", 20_000), ("four", 25_000)]);
        let ext = vec![
            ExtLine { ms: 10_800, text: "one".into(), words: vec![Syllable { ms: 10_800, text: "one".into() }] },
            ExtLine { ms: 15_800, text: "two".into(), words: vec![Syllable { ms: 15_800, text: "two".into() }] },
            ExtLine { ms: 20_800, text: "three".into(), words: vec![Syllable { ms: 20_800, text: "three".into() }] },
            ExtLine { ms: 25_800, text: "four".into(), words: vec![Syllable { ms: 25_800, text: "four".into() }] },
        ];
        let w = correct(&s, &ext, "Test").unwrap();
        assert_eq!(w.offset_ms, -800, "the service runs 800 ms ahead of Spotify");
        assert_eq!(w.lines[0][0].ms, 10_000);
        assert_eq!(w.lines[3][0].ms, 25_000, "the same shift at the end of the song");
        assert_eq!(w.source, "Test");
    }

    #[test]
    fn a_repeated_line_matches_its_own_repeat() {
        let s = spot(&[("chorus", 10_000), ("verse", 20_000), ("chorus", 30_000)]);
        let ext = vec![
            ExtLine { ms: 10_000, text: "chorus".into(), words: vec![Syllable { ms: 10_000, text: "chorus".into() }] },
            ExtLine { ms: 20_000, text: "verse".into(), words: vec![Syllable { ms: 20_000, text: "verse".into() }] },
            ExtLine { ms: 30_000, text: "chorus".into(), words: vec![Syllable { ms: 30_000, text: "chorus".into() }] },
        ];
        let pairs = align(&s, &ext);
        assert_eq!(pairs, vec![(0, 0), (1, 1), (2, 2)]);
    }

    #[test]
    fn an_extra_service_line_keeps_the_rest_in_place() {
        let s = spot(&[("one", 10_000), ("two", 15_000), ("three", 20_000), ("four", 25_000)]);
        let ext = vec![
            ExtLine { ms: 10_000, text: "one".into(), words: vec![Syllable { ms: 10_000, text: "one".into() }] },
            ExtLine { ms: 12_000, text: "een vertaling".into(), words: vec![] },
            ExtLine { ms: 15_000, text: "two".into(), words: vec![Syllable { ms: 15_000, text: "two".into() }] },
            ExtLine { ms: 20_000, text: "three".into(), words: vec![Syllable { ms: 20_000, text: "three".into() }] },
            ExtLine { ms: 25_000, text: "four".into(), words: vec![Syllable { ms: 25_000, text: "four".into() }] },
        ];
        let pairs = align(&s, &ext);
        assert_eq!(pairs, vec![(0, 0), (1, 2), (2, 3), (3, 4)]);
    }

    #[test]
    fn moments_for_another_recording_are_refused() {
        let s = spot(&[("one", 10_000), ("two", 15_000), ("three", 20_000), ("four", 25_000)]);
        let mut ext = Vec::new();
        for (text, ms) in [("one", 10_000), ("two", 60_000), ("three", 20_000), ("four", 90_000)] {
            ext.push(ExtLine { ms, text: text.to_string(), words: vec![Syllable { ms, text: text.to_string() }] });
        }
        assert!(correct(&s, &ext, "Test").is_none(), "too far apart to be the same recording");
        // Fewer than four matched lines is not enough to trust a shift either.
        assert!(correct(&s[..2], &ext[..2], "Test").is_none());
    }

    #[test]
    fn applying_keeps_the_lines_and_names_the_source() {
        let mut l = Lyrics { sync: "LINE_SYNCED".into(), ..Default::default() };
        l.lines = spot(&[("one", 10_000), ("two", 15_000)]);
        let w = WordTimes {
            source: "Better Lyrics".into(),
            offset_ms: -800,
            lines: vec![vec![Syllable { ms: 10_000, text: "one".into() }], Vec::new()],
        };
        apply(&mut l, &w);
        assert_eq!(l.words_from, "Better Lyrics");
        assert_eq!(l.lines[0].syllables.len(), 1);
        assert!(l.lines[1].syllables.is_empty(), "a line without moments stays as it was");
        assert_eq!(l.word_at(0, 10_100.0), Some(0));
        assert_eq!(l.word_at(1, 15_100.0), None);
    }

    #[test]
    fn a_cached_answer_reads_back_without_a_network() {
        let w = WordTimes { source: "Karalyr".into(), offset_ms: 120, lines: vec![vec![Syllable { ms: 5_000, text: "hi".into() }]] };
        let text = serde_json::to_string(&w).unwrap();
        let back: WordTimes = serde_json::from_str(&text).unwrap();
        assert_eq!(back.source, "Karalyr");
        assert_eq!(back.lines[0][0].ms, 5_000);
        assert_eq!(cache_path("abc123").file_name().unwrap(), "abc123.json");
        assert_eq!(cache_path("../x/y").file_name().unwrap(), "xy.json", "an id cannot leave the cache folder");
    }
}
