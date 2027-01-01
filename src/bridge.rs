//! Talks to the official Spotify client through its debugging port (the
//! `spotify_launch_flags` Spicetify sets). Spotify keeps streaming, showing
//! its rules and playing its ads; this side only reads state and presses buttons.

use std::collections::HashMap;
use std::net::TcpStream;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

const HELPER: &str = include_str!("bridge.js");
pub const HELPER_VERSION: u32 = 26;
pub const DEFAULT_PORT: u16 = 9222;
/// The player is read when something is due, not on a fast timer: right after a command, just
/// after the playing track (or ad) should end, and otherwise every STATE_IDLE_MS (to catch changes
/// made elsewhere, like Spotify Connect). Tonebox moves the progress bar itself in between.
pub const STATE_IDLE_MS: u64 = 3000;
/// Read again this long after the track should have ended (ms).
pub const STATE_END_SLACK_MS: u64 = 200;
/// A follow-up read after a command, for changes Spotify applies a moment later (ms).
pub const STATE_FOLLOW_UP_MS: u64 = 450;
/// How often the queue is read (ms); also whenever the track changes.
pub const QUEUE_POLL_MS: u64 = 15000;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Named {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub uri: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct PlayerState {
    #[serde(default, skip_serializing)]
    pub live_account: Option<String>,
    // Never persist Discord-specific personal data in Tonebox's startup cache.
    #[serde(default, skip_serializing)]
    pub private_session: Option<bool>,
    #[serde(default, skip_serializing)]
    pub profile_image: String,
    pub playing: bool,
    pub pos: f64,
    pub dur: f64,
    pub vol: f64,
    pub shuffle: bool,
    pub repeat: u8,
    pub heart: bool,
    pub ad: bool,
    pub uri: String,
    pub name: String,
    #[serde(default)]
    pub artists: Vec<Named>,
    #[serde(default)]
    pub album: Named,
    #[serde(default)]
    pub img: String,
    #[serde(default)]
    pub big: String,
    #[serde(default)]
    pub ctx: String,
    #[serde(default = "yes")]
    pub can_next: bool,
    #[serde(default = "yes")]
    pub can_prev: bool,
    #[serde(default = "yes")]
    pub can_seek: bool,
    #[serde(default)]
    pub buffering: bool,
}
fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Info {
    #[serde(default, skip_serializing)]
    pub account: String,
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub product: String,
    #[serde(default)]
    pub spotify: String,
    #[serde(default)]
    pub spicetify: String,
    #[serde(default)]
    pub theme: String,
    #[serde(default)]
    pub scheme: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub apps: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Card {
    #[serde(rename = "type", default)]
    pub kind: String,
    pub uri: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub sub: String,
    #[serde(default)]
    pub img: String,
    #[serde(default)]
    pub pinned: bool,
    /// Tracks can be added to it (a playlist you own or collaborate on).
    #[serde(default)]
    pub edit: bool,
    /// You made it.
    #[serde(default)]
    pub own: bool,
    /// The playlist metadata may be changed by the signed-in person.
    #[serde(default)]
    pub editable: bool,
    /// An own playlist with an uploaded cover instead of Spotify's default collage.
    #[serde(default)]
    pub custom_img: bool,
}

/// One playlist's answer about a song: whether it is in it, and the row uid to remove it.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct PlaylistHit {
    #[serde(rename = "in", default)]
    pub present: bool,
    #[serde(default)]
    pub uid: String,
    #[serde(default)]
    pub error: bool,
    /// The window is waiting for a fresh answer after an edit; never sent by the page.
    #[serde(skip)]
    pub pending: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Track {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub uid: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub artists: Vec<Named>,
    #[serde(default)]
    pub album: Named,
    #[serde(default)]
    pub ms: f64,
    #[serde(default)]
    pub img: String,
    #[serde(default)]
    pub added: String,
    #[serde(default)]
    pub idx: i64,
    #[serde(default = "yes")]
    pub playable: bool,
    #[serde(default)]
    pub explicit: bool,
}

impl Track {
    /// The playing song as a track for the song menu and drag: the album and the artists come
    /// along, so the menu offers the same actions as a row in a list.
    pub fn playing(s: &PlayerState) -> Track {
        Track {
            uri: s.uri.clone(),
            name: if s.ad { "Advertisement".into() } else { s.name.clone() },
            artists: s.artists.clone(),
            album: s.album.clone(),
            img: if s.ad { String::new() } else { s.img.clone() },
            ..Default::default()
        }
    }
}

/// The public Spotify link for a track or an episode, as the song menu and Ctrl+C copy it.
pub fn song_link(uri: &str) -> String {
    let kind = if uri.starts_with("spotify:episode:") { "episode" } else { "track" };
    let id = uri.rsplit(':').next().unwrap_or("");
    format!("https://open.spotify.com/{kind}/{id}")
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Collection {
    #[serde(default, skip_serializing)]
    pub source_account: String,
    #[serde(default)]
    pub items_status: String,
    #[serde(default)]
    pub retry_seconds: u32,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub partial: bool,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub sub: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default, alias = "year")]
    pub released: String,
    #[serde(default)]
    pub img: String,
    #[serde(default)]
    pub ctx: String,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub related: Vec<Card>,
    /// The signed-in person owns this playlist.
    #[serde(default)]
    pub own: bool,
    /// The signed-in person may change this playlist's details, including its cover.
    #[serde(default)]
    pub editable: bool,
    /// An own playlist with an uploaded cover instead of Spotify's default collage.
    #[serde(default)]
    pub custom_img: bool,
    /// The playlist is public (visible to everyone), not private.
    #[serde(default)]
    pub published: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SearchResult {
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub cards: Vec<Card>,
}

#[derive(Debug, Default, Deserialize)]
pub struct LibraryPage {
    pub account: String,
    pub cards: Vec<Card>,
    pub spotify: Vec<String>,
    pub personalized: Vec<String>,
    pub next: Option<usize>,
    pub status: String,
    pub retry: u32,
    #[serde(default)]
    pub truncated: bool,
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    Library,
    MixPage(usize, String),
    MixHistory { account: String, ticket: u64 },
    Weekly { account: String, uri: String, ticket: u64 },
    Open(String),
    /// Resync an open playlist and refresh its metadata and track list.
    PlaylistRefresh(String),
    Search(String),
    /// Read suggested songs for a playlist from Spotify's playlist service. The ticket ties
    /// the reply to one request, so a late reply for an older track list is ignored.
    Recommendations { uri: String, ticket: u64, samples: Vec<String>, artists: Vec<String> },
    Play { ctx: String, uri: String, uid: String, idx: i64 },
    SharedPlay(crate::shared_link::Track, Instant, crate::shared_link::Ticket),
    Control(&'static str, Value),
    WindowState(&'static str),
    /// Keep (true) the engine window minimized while it is hidden, or leave it be (false).
    /// Chromium only stops drawing a minimized window: a hidden one on the engine desktop still
    /// painted its full-size page (measured: renderer 25% of a core and 56 MB -> 0.5% and 29 MB).
    KeepMinimized(bool),
    /// Lighten (true) or restore (false) the hidden engine page.
    Lean(bool),
    /// Ask V8 and Chromium to drop their garbage and caches now. This briefly raises the working
    /// set (the collector copies live objects), so it only runs while the engine is starting.
    Collect,
    /// Read Spotify's play history (the queue panel's "Recently played").
    Recent,
    /// The lyrics of the song that plays, from Spotify's own lyrics service.
    Lyrics,
    /// The lyrics page is open (true) or closed (false). While it is open the player's own
    /// position is read LYRICS_POLL_MS apart, so the line that lights up follows the song.
    LyricsWatch(bool),
    PresenceWatch(bool, bool),
    /// Run the person's own script in the engine (again after every reconnect), or stop it (None).
    UserScript(Option<String>),
    /// A script's menu item or button was used: its id and the song (or nothing).
    UserAction(String, String),
    /// Change the library or a playlist through Spotify's own services: run the helper command
    /// `op` with `arg`, show `done` when it worked, then reload the library and these pages.
    Edit { op: &'static str, arg: Value, done: String, reload: Vec<String> },
    /// Read what Spotify's page runs now: its extensions and custom apps. The list can change while
    /// Tonebox looks at it (the Marketplace installs or removes one), so it is read again now and
    /// then, not only when the connection comes up.
    Live,
    /// The devices Spotify can play on (its "Connect to a device" list).
    Devices,
    /// Hand playback to that device, the way Spotify's own list does.
    Transfer(String),
    /// Check which of these editable playlists already hold this song.
    PlaylistMembership { uri: String, playlists: Vec<String> },
}

/// One device Spotify can play on, as its own "Connect to a device" list shows it.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Device {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// computer, smartphone, tablet, tv, speaker, castaudio, castvideo, ...
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub local: bool,
    /// A Google Cast device (Spotify calls it zeroconf).
    #[serde(default)]
    pub zeroconf: bool,
    /// Spotify can reach this device over Google Cast (`incarnation.available` has "cast").
    #[serde(default)]
    pub cast: bool,
    #[serde(rename = "localNet", default)]
    pub local_net: bool,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub brand: String,
    #[serde(default)]
    pub model: String,
}

/// What Spotify says about the devices it can play on.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Devices {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub devices: Vec<Device>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Conn {
    Searching,
    NoPort,
    NoPage,
    Connected,
}

#[derive(Debug)]
pub enum Evt {
    Conn(Conn),
    Info(Info),
    State(PlayerState),
    Library(Vec<Card>, String),
    MixPage(usize, LibraryPage),
    MixHistory(u64, LibraryPage),
    /// Spotify refused a library save (true) or remove for this URI; the window rolls back.
    LibraryEditFailed(bool, String),
    Page(String, Result<Collection, String>),
    PlaylistRefresh(String, Result<Collection, String>),
    Weekly(String, String, u64, Result<Collection, String>),
    Search(String, Result<SearchResult, String>),
    /// Suggested songs for a playlist: the raw candidates from the engine, to be ranked by
    /// `recommend::build_recommendations`.
    Recommendations(String, u64, Result<crate::recommend::RecPayload, String>),
    Queue(Vec<Track>),
    Recent(Vec<Track>),
    /// What the person's script asked of Tonebox since the last look (menu items, buttons,
    /// colours, notices, log lines).
    UserUi(Value),
    /// The person's script ran (or threw this error).
    ScriptRan(Result<(), String>),
    /// Adding to a playlist stopped because some songs are already in it (playlist, all songs
    /// asked for, the ones already there).
    AlreadyAdded(String, Vec<String>, Vec<String>),
    SharedPlay(crate::shared_link::Ticket, crate::shared_link::Outcome),
    Notice(String),
    /// The engine answers, but the part Tonebox talks to did not load (Some, with Spotify's own
    /// words), or it works again (None).
    Broken(Option<String>),
    /// What Spotify answered about the lyrics of the song that plays.
    Lyrics(Result<crate::lyrics::Lyrics, String>),
    /// The devices Spotify can play on, or why they could not be read.
    Devices(Result<Devices, String>),
    /// Spotify's answer to a transfer: Ok when it accepted.
    Transferred(Result<String, String>),
    /// The answer for Cmd::PlaylistMembership: song uri, playlists asked, map by playlist uri.
    PlaylistMembership {
        uri: String,
        playlists: Vec<String>,
        result: Result<HashMap<String, PlaylistHit>, String>,
    },
}

/// How many failed reads in a row mean the engine is not loading at all (about twenty seconds).
/// Spotify's own player throws for a moment while it starts or reloads its page; a cold start can
/// take ten seconds or more, so that is not a broken engine yet.
pub const BROKEN_AFTER: u32 = 200;

/// Whether a run of failed reads means the engine is not loading at all.
pub fn engine_is_broken(failures: u32) -> bool {
    failures >= BROKEN_AFTER
}

/// How many failed state reads mean an engine that answered before stopped answering. The window
/// looks again every second, so twenty misses cover a slow page start or a page Spotify reloads.
pub const BROKEN_AFTER_STATE: u32 = 20;

pub struct Bridge {
    pub tx: Sender<Cmd>,
    pub rx: Receiver<Evt>,
}

impl Bridge {
    pub fn start(port: u16, repaint: impl Fn() + Send + 'static) -> Bridge {
        let (tx, cmd_rx) = channel::<Cmd>();
        let (evt_tx, rx) = channel::<Evt>();
        std::thread::Builder::new()
            .name("spotify-bridge".into())
            .spawn(move || Worker { port, sock: None, next_id: 1, evt: evt_tx, repaint: Box::new(repaint), next_state: Instant::now(), track: String::new(), queue_due: true, last_key: String::new(), last_pos: 0.0, last_at: Instant::now(), user_js: None, user_poll: Instant::now(), user_gen: Value::Null, keep_min: false, min_check: Instant::now(), lyrics_watch: false, presence_watch: (false,false), library_recovery: LibraryRecovery::default() }.run(cmd_rx))
            .expect("bridge thread");
        Bridge { tx, rx }
    }
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
}

struct Worker {
    port: u16,
    sock: Option<WebSocket<TcpStream>>,
    next_id: u64,
    evt: Sender<Evt>,
    repaint: Box<dyn Fn() + Send>,
    next_state: Instant,
    track: String,
    queue_due: bool,
    last_key: String,
    last_pos: f64,
    last_at: Instant,
    /// The person's own script, kept to run it again after Spotify restarts.
    user_js: Option<String>,
    user_poll: Instant,
    /// The script's change counter last passed on.
    user_gen: Value,
    /// Keep the engine window minimized (see Cmd::KeepMinimized), checked every MIN_CHECK_MS.
    keep_min: bool,
    min_check: Instant,
    /// The lyrics page is open: read the position often, so a line lights up on time.
    lyrics_watch: bool,
    presence_watch: (bool,bool),
    library_recovery: LibraryRecovery,
}

/// First-page recovery belongs to the existing bridge thread, not a process or shell.
/// At most six automatic follow-ups per connection/account (1+2+4+8+15+30 s).
/// The player and search stay available during this backoff. Never retry a denial or
/// a rate limit automatically; the manual refresh still respects Spotify's Retry-After.
const LIBRARY_RETRY_SECONDS: [u64; 6] = [1, 2, 4, 8, 15, 30];

#[derive(Default)]
struct LibraryRecovery {
    account: String,
    attempts: usize,
    due: Option<Instant>,
}

impl LibraryRecovery {
    fn observe(&mut self, account: &str) -> bool {
        if self.account == account { return false; }
        self.account = account.into();
        self.reset_budget();
        true
    }

    fn reset_budget(&mut self) {
        self.attempts = 0;
        self.due = None;
    }

    /// Return whether another automatic attempt was scheduled.
    fn finish(&mut self, status: &str, now: Instant) -> bool {
        self.due = None;
        if !matches!(status, "failed" | "changed") {
            if status == "ok" { self.attempts = 0; }
            return false;
        }
        let Some(delay) = LIBRARY_RETRY_SECONDS.get(self.attempts) else { return false; };
        self.attempts += 1;
        self.due = Some(now + Duration::from_secs(*delay));
        true
    }

    fn take_due(&mut self, now: Instant) -> bool {
        if self.due.is_some_and(|due| now >= due) {
            self.due = None;
            true
        } else { false }
    }
}

/// How often the worker checks the engine window is still minimized (ms).
const MIN_CHECK_MS: u64 = 10_000;

/// How often the player's own position is read while the lyrics page is open (ms). One lyric line
/// lasts a few seconds, so a quarter of a second is enough and still cheap: the call stays inside
/// the hidden page and touches no network.
const LYRICS_POLL_MS: u64 = 250;

/// How far the player's position may run from what the window expected before it is passed on
/// while the lyrics page is open (ms). A wider gap while it is closed, where 1.5 s never shows.
const LYRICS_DRIFT_MS: f64 = 120.0;

/// How often the person's script is asked what it wants shown (ms).
const USER_POLL_MS: u64 = 700;

fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

impl Worker {
    fn emit(&self, e: Evt) {
        let _ = self.evt.send(e);
        (self.repaint)();
    }

    fn connect(&mut self) -> Result<(), Conn> {
        // Windows takes about 2 s to refuse a local port that isn't open yet; a quick check first
        // keeps the start-up poll fast.
        TcpStream::connect_timeout(&([127, 0, 0, 1], self.port).into(), Duration::from_millis(150)).map_err(|_| Conn::NoPort)?;
        let list_url = format!("http://127.0.0.1:{}/json", self.port);
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(2))).timeout_connect(Some(Duration::from_millis(300))).build().into();
        let text = agent.get(&list_url).call().map_err(|_| Conn::NoPort)?.body_mut().read_to_string().map_err(|_| Conn::NoPort)?;
        let targets: Vec<Value> = serde_json::from_str(&text).map_err(|_| Conn::NoPort)?;
        let page = targets
            .iter()
            .find(|t| t["type"] == "page" && t["url"].as_str().unwrap_or("").contains("xpui"))
            .ok_or(Conn::NoPage)?;
        let ws_url = page["webSocketDebuggerUrl"].as_str().ok_or(Conn::NoPage)?.to_string();
        let stream = TcpStream::connect(("127.0.0.1", self.port)).map_err(|_| Conn::NoPort)?;
        stream.set_read_timeout(Some(Duration::from_secs(20))).ok();
        stream.set_nodelay(true).ok();
        // No Origin header is sent, which Chromium's --remote-allow-origins accepts.
        let (sock, _) = tungstenite::client(ws_url.as_str(), stream).map_err(|_| Conn::NoPage)?;
        self.sock = Some(sock);
        Ok(())
    }

    /// Runtime.evaluate, awaiting the promise; returns the string value.
    fn eval(&mut self, expression: &str) -> Result<String, String> {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({"id": id, "method": "Runtime.evaluate", "params": {"expression": expression, "awaitPromise": true, "returnByValue": true}});
        let sock = self.sock.as_mut().ok_or("not connected")?;
        sock.send(Message::Text(msg.to_string().into())).map_err(|e| e.to_string())?;
        loop {
            let m = sock.read().map_err(|e| e.to_string())?;
            let Message::Text(t) = m else { continue };
            let v: Value = serde_json::from_str(t.as_str()).map_err(|e| e.to_string())?;
            if v["id"].as_u64() == Some(id) {
                if let Some(err) = v.get("error") {
                    return Err(err.to_string());
                }
                let r = &v["result"]["result"];
                return Ok(r["value"].as_str().map(str::to_string).unwrap_or_else(|| r.to_string()));
            }
        }
    }

    fn raw(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let sock = self.sock.as_mut().ok_or("not connected")?;
        sock.send(Message::Text(json!({"id": id, "method": method, "params": params}).to_string().into())).map_err(|e| e.to_string())?;
        loop {
            let m = sock.read().map_err(|e| e.to_string())?;
            let Message::Text(t) = m else { continue };
            let v: Value = serde_json::from_str(t.as_str()).map_err(|e| e.to_string())?;
            if v["id"].as_u64() == Some(id) {
                if let Some(err) = v.get("error") {
                    return Err(err["message"].as_str().unwrap_or("error").to_string());
                }
                return Ok(v["result"].clone());
            }
        }
    }

    /// Calls `window.__tonebox.<call>`, installing the helper first if the page lost it.
    fn call(&mut self, call: &str) -> Result<Value, String> {
        let expr = format!(
            "(async()=>{{if(!window.Spicetify||!Spicetify.Player||!Spicetify.Platform)return '{{\"wait\":true}}';if(!window.__tonebox||window.__tonebox.v!=={HELPER_VERSION})return '{{\"missing\":true}}';try{{return JSON.stringify({{ok:await window.__tonebox.{call}}})}}catch(e){{return JSON.stringify({{err:String(e&&e.message||e)}})}}}})()"
        );
        for _ in 0..2 {
            let text = self.eval(&expr)?;
            let v: Value = serde_json::from_str(&text).map_err(|e| format!("{e}: {text}"))?;
            if v.get("missing").is_some() {
                self.eval(&format!("{HELPER};'ok'"))?;
                continue;
            }
            if v.get("wait").is_some() {
                return Err("Spotify is still starting".into());
            }
            if let Some(e) = v.get("err") {
                return Err(e.as_str().unwrap_or("error").to_string());
            }
            return Ok(v["ok"].clone());
        }
        Err("helper could not be installed".into())
    }

    /// Update the UI identity before emitting any library rows for that listener.
    fn read_info(&mut self) -> Result<bool, String> {
        let info: Info = serde_json::from_value(self.call("info()")?).map_err(|e| e.to_string())?;
        let changed = self.library_recovery.observe(&info.account);
        self.emit(Evt::Info(info));
        Ok(changed)
    }

    fn first_library(&mut self) -> Result<(), String> {
        let expected = self.library_recovery.account.clone();
        if expected.is_empty() {
            // No verified identity yet. Poll identity again later; never read unscoped rows.
            self.library_recovery.finish("changed", Instant::now());
            return Ok(());
        }
        self.read_library(0, &expected)
    }

    fn read_library(&mut self, offset: usize, expected: &str) -> Result<(), String> {
        // Explicit requests from a previous listener must not reset or query the current account.
        if expected.is_empty() || expected != self.library_recovery.account { return Ok(()); }
        let result = self.call(&format!("library({offset},{})", js_str(expected)));
        let failure = || LibraryPage {account:expected.into(),status:"failed".into(),..Default::default()};
        let mut page: LibraryPage = match result {
            Ok(v) => serde_json::from_value(v).unwrap_or_else(|_| failure()),
            Err(e) if is_socket_error(&e) => return Err(e),
            Err(_) => failure(),
        };
        // Do not hand a mismatched reply to the app (even a successful-looking one).
        if page.account != expected {
            page = LibraryPage {account:expected.into(),status:"changed".into(),..Default::default()};
        }
        if offset == 0 {
            let status = page.status.clone();
            let recovering = self.library_recovery.finish(&status, Instant::now());
            if status == "ok" {
                self.emit(Evt::Library(page.cards.clone(), page.account.clone()));
            } else if recovering {
                // In-line loading state; no Evt::Notice, no popup, no external process.
                page.status = "recovering".into();
                crate::logger::info("library: retry scheduled in background");
            } else {
                crate::logger::warn(&format!("library: first page {status}; manual refresh available"));
            }
            page.cards.clear();
        }
        self.emit(Evt::MixPage(offset, page));
        Ok(())
    }

    fn recover_library(&mut self) -> Result<(), String> {
        match self.read_info() {
            Ok(_) => self.first_library(),
            Err(e) if is_socket_error(&e) => Err(e),
            Err(_) => {
                let recovering = self.library_recovery.finish("failed", Instant::now());
                if !recovering && !self.library_recovery.account.is_empty() {
                    self.emit(Evt::MixPage(0, LibraryPage {
                        account: self.library_recovery.account.clone(),
                        status: "failed".into(), ..Default::default()
                    }));
                }
                Ok(())
            }
        }
    }

    fn handle(&mut self, c: Cmd) -> Result<(), String> {
        match c {
            Cmd::Refresh => {
                self.read_info()?;
                self.library_recovery.reset_budget();
                self.first_library()?;
            }
            Cmd::UserScript(code) => {
                self.user_js = code;
                self.user_gen = Value::Null;
                if self.user_js.is_some() {
                    self.run_user_script();
                } else {
                    // A page that is gone, or half loaded, can refuse this call. The window still has
                    // to drop the script's menu and buttons, so the empty state goes out either way.
                    if let Err(e) = self.eval(crate::custom::STOP_EXPR) {
                        crate::logger::warn(&format!("custom.js could not stop in the page: {e}"));
                    }
                    self.emit(Evt::UserUi(json!({"gen": -1, "menu": [], "buttons": [], "colors": {}, "notes": [], "out": []})));
                }
            }
            Cmd::Live => {
                // An identity becoming available after the initial startup window still loads.
                if self.read_info()? { self.first_library()?; }
            }
            Cmd::UserAction(id, arg) => {
                self.eval(&crate::custom::action_expr(&id, &arg))?;
                self.user_poll = Instant::now() - Duration::from_secs(1);
            }
            Cmd::Recent => {
                let list: Vec<Track> = serde_json::from_value(self.call("recent()")?).unwrap_or_default();
                self.emit(Evt::Recent(list));
            }
            Cmd::Lyrics => {
                let r = self.call("lyrics()").and_then(|v| serde_json::from_value::<crate::lyrics::Lyrics>(v).map_err(|e| e.to_string()));
                let r = r.map(|mut l| { l.normalize_note_lines(); l });
                self.emit(Evt::Lyrics(r));
            }
            Cmd::PresenceWatch(on, portrait) => {
                self.presence_watch=(on,portrait);
                self.last_key.clear(); self.next_state=Instant::now();
            }
            Cmd::LyricsWatch(on) => {
                self.lyrics_watch = on;
                // Ask now: the line that is lit should be right from the first frame.
                self.next_state = Instant::now();
            }
            Cmd::Library => {
                self.library_recovery.reset_budget();
                self.first_library()?;
            }
            Cmd::MixPage(offset, expected) => {
                if offset == 0 && !expected.is_empty() && expected == self.library_recovery.account {
                    self.library_recovery.reset_budget();
                }
                self.read_library(offset, &expected)?;
            }
            Cmd::MixHistory { account, ticket } => {
                let result = self.call(&format!("historyPlaylists({})", js_str(&account)));
                let page: LibraryPage = match result {
                    Ok(v) => serde_json::from_value(v).map_err(|e| e.to_string())?,
                    Err(e) if is_socket_error(&e) => return Err(e),
                    Err(_) => LibraryPage {account,status:"failed".into(),..Default::default()},
                };
                self.emit(Evt::MixHistory(ticket, page));
            }
            Cmd::Weekly { account, uri, ticket } => {
                let call = format!("weekly({}, {})", js_str(&uri), js_str(&account));
                let r = self.call(&call).and_then(|v| serde_json::from_value::<Collection>(v).map_err(|e| e.to_string()));
                self.emit(Evt::Weekly(account, uri, ticket, r));
            }
            Cmd::Open(uri) => {
                let call = if uri == "spotify:collection:tracks" {
                    "liked()".to_string()
                } else if uri.starts_with("spotify:album:") {
                    format!("album({})", js_str(&uri))
                } else if uri.starts_with("spotify:artist:") {
                    format!("artist({})", js_str(&uri))
                } else {
                    format!("playlist({}, 1000, true)", js_str(&uri))
                };
                let r = self.call(&call).and_then(|v| serde_json::from_value::<Collection>(v).map_err(|e| e.to_string()));
                self.emit(Evt::Page(uri, r));
            }
            Cmd::PlaylistRefresh(uri) => {
                let call = format!("playlistRefresh({})", js_str(&uri));
                let r = self.call(&call)
                    .and_then(|v| serde_json::from_value::<Collection>(v).map_err(|e| e.to_string()));
                self.emit(Evt::PlaylistRefresh(uri, r));
            }
            Cmd::Search(q) => {
                let r = self.call(&format!("search({})", js_str(&q))).and_then(|v| serde_json::from_value::<SearchResult>(v).map_err(|e| e.to_string()));
                self.emit(Evt::Search(q, r));
            }
            Cmd::Recommendations { uri, ticket, samples, artists } => {
                let samples_js = serde_json::to_string(&samples).unwrap_or_else(|_| "[]".into());
                let artists_js = serde_json::to_string(&artists).unwrap_or_else(|_| "[]".into());
                let call = format!("recommendations({},{},{})", js_str(&uri), samples_js, artists_js);
                let r = self.call(&call).and_then(|v| serde_json::from_value::<crate::recommend::RecPayload>(v).map_err(|e| e.to_string()));
                self.emit(Evt::Recommendations(uri, ticket, r));
            }
            Cmd::SharedPlay(track, until, ticket) => {
                if !ticket.current() || Instant::now() >= until { return Ok(()); } // never play a stale request after reconnection
                use crate::shared_link::Outcome;
                let outcome = match self.call(&format!("playShared({})", js_str(track.id()))) {
                    Ok(v) if v.as_str()==Some("accepted") => Outcome::Accepted,
                    Ok(v) if v.as_str()==Some("ad") => Outcome::Ad,
                    _ => Outcome::Unavailable,
                };
                self.emit(Evt::SharedPlay(ticket,outcome));
                if outcome==Outcome::Accepted { self.last_key.clear();self.poll_state()?;self.follow_up(); }
            }
            Cmd::Play { ctx, uri, uid, idx } => {
                if let Err(e) = self.call(&format!("play({},{},{},{})", js_str(&ctx), js_str(&uri), js_str(&uid), idx)) {
                    self.emit(Evt::Notice(format!("Spotify couldn't play that: {e}")));
                }
                self.poll_state()?;
                self.follow_up();
            }
            Cmd::Control(name, arg) => {
                if let Err(e) = self.call(&format!("cmd({},{})", js_str(name), arg)) {
                    self.emit(Evt::Notice(format!("Spotify refused: {e}")));
                }
                self.poll_state()?;
                self.follow_up();
            }
            Cmd::Edit { op, arg, done, reload } => {
                match self.call(&format!("cmd({},{})", js_str(op), arg)) {
                    Ok(v) if v.get("dup").is_some() => {
                        let list = |x: &Value| x.as_array().map(|a| a.iter().filter_map(|u| u.as_str().map(String::from)).collect::<Vec<_>>()).unwrap_or_default();
                        let playlist = arg["playlist"].as_str().unwrap_or("").to_string();
                        self.emit(Evt::AlreadyAdded(playlist, list(&arg["uris"]), list(&v["dup"])));
                    }
                    Ok(_) => {
                        self.emit(Evt::Notice(done));
                        // Spotify's services need a moment before reads show the change.
                        std::thread::sleep(Duration::from_millis(400));
                        if op == "uploadPlaylistImage" || op == "removePlaylistImage" || op == "editPlaylistDetails" {
                            // Refresh only this playlist so the page and sidebar follow;
                            // the rest of Your Library stays as it is.
                            if let Some(uri) = arg.get("uri").and_then(|v| v.as_str()) {
                                self.handle(Cmd::PlaylistRefresh(uri.to_string()))?;
                            }
                        } else {
                            self.handle(Cmd::Library)?;
                            for uri in reload {
                                self.handle(Cmd::Open(uri))?;
                            }
                        }
                    }
                    Err(e) => {
                        if op == "libAdd" || op == "libRemove" {
                            self.emit(Evt::LibraryEditFailed(op == "libAdd", arg.as_str().unwrap_or("").to_string()));
                            self.emit(Evt::Notice(format!("Spotify refused: {e}. Your Library is unchanged.")));
                        } else if op == "uploadPlaylistImage" {
                            self.emit(Evt::Notice(format!("Couldn't change the playlist image: {e}")));
                        } else if op == "removePlaylistImage" {
                            self.emit(Evt::Notice(format!("Couldn't remove the playlist photo: {e}")));
                        } else if op == "editPlaylistDetails" {
                            self.emit(Evt::Notice(format!("Couldn't save playlist details: {e}")));
                            // Name/description may already be saved when visibility fails; resync page and sidebar.
                            if let Some(uri) = arg.get("uri").and_then(|v| v.as_str()) {
                                self.handle(Cmd::PlaylistRefresh(uri.to_string()))?;
                            }
                        } else {
                            self.emit(Evt::Notice(format!("Spotify refused: {e}")));
                        }
                    }
                }
            }
            Cmd::PlaylistMembership { uri, playlists } => {
                let lists_js = serde_json::to_string(&playlists).unwrap_or_else(|_| "[]".into());
                let result = self
                    .call(&format!("playlistMembership({},{})", js_str(&uri), lists_js))
                    .and_then(|v| serde_json::from_value::<HashMap<String, PlaylistHit>>(v).map_err(|e| e.to_string()));
                self.emit(Evt::PlaylistMembership { uri, playlists, result });
            }
            Cmd::WindowState(state) => {
                self.keep_min &= state == "minimized";
                let r = self.raw("Browser.getWindowForTarget", json!({})).and_then(|w| {
                    let id = w["windowId"].clone();
                    if state == "normal" {
                        // Leaving minimized needs its own call before bounds change.
                        self.raw("Browser.setWindowBounds", json!({"windowId": id, "bounds": {"windowState": "normal"}}))?;
                        self.eval("(()=>{try{Spicetify.Platform.FocusMainWindowAPI?.focus?.()}catch(e){};return 'ok'})()").ok();
                        Ok(Value::Null)
                    } else {
                        self.raw("Browser.setWindowBounds", json!({"windowId": id, "bounds": {"windowState": state}}))
                    }
                });
                match r {
                    Ok(_) => self.emit(Evt::Notice(if state == "minimized" { "Spotify's window is minimized; it keeps playing.".into() } else { "Spotify's window is shown.".into() })),
                    Err(e) => self.emit(Evt::Notice(format!("Couldn't change Spotify's window: {e}"))),
                }
            }
            Cmd::KeepMinimized(on) => {
                self.keep_min = on;
                if on {
                    self.minimize_quietly();
                }
            }
            Cmd::Lean(on) => {
                // The page isn't drawn while hidden: drop its layout and images, stop animations, park
                // it on the nearly empty search screen (measured: JS heap 105 -> 83 MB, page
                // elements 12700 -> 8080, music kept playing),
                // and let V8 and Chromium free caches. The player, account and ads run in script,
                // so they keep working; the engine window is restored before it is shown.
                let js = if on {
                    "(()=>{if(!document.getElementById('tonebox-lean')){const s=document.createElement('style');s.id='tonebox-lean';s.textContent='body>*{display:none!important}*{animation:none!important;transition:none!important}';document.head.appendChild(s)}try{const H=Spicetify.Platform.History;if(H.location.pathname!=='/search')H.push('/search')}catch(e){}return 'ok'})()"
                } else {
                    "(()=>{document.getElementById('tonebox-lean')?.remove();try{const H=Spicetify.Platform.History;if(H.location.pathname==='/search')H.push('/')}catch(e){}return 'ok'})()"
                };
                self.eval(js)?;
            }
            Cmd::Collect => {
                let _ = self.raw("Memory.simulatePressureNotification", json!({"level": "critical"}));
                let _ = self.raw("HeapProfiler.collectGarbage", json!({}));
            }
            Cmd::Devices => {
                let r = self.call("devices()").and_then(|v| serde_json::from_value::<Devices>(v).map_err(|e| e.to_string()));
                self.emit(Evt::Devices(r));
            }
            Cmd::Transfer(id) => {
                // Spotify's own answer (a free account can refuse a device) goes back as it came.
                let r = self.call(&format!("transfer({})", js_str(&id)));
                self.emit(Evt::Transferred(r.map(|_| String::new())));
                self.poll_state()?;
            }
        }
        Ok(())
    }

    fn run_user_script(&mut self) {
        let Some(code) = self.user_js.clone() else { return };
        let r = self.eval(&crate::custom::run_expr(&js_str(&code)));
        let v: Value = r.as_deref().ok().and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null);
        if v.get("wait").is_some() {
            return;
        }
        self.emit(Evt::ScriptRan(match (&r, v.get("err")) {
            (Err(e), _) => Err(e.clone()),
            (_, Some(e)) => Err(e.as_str().unwrap_or("error").to_string()),
            _ => Ok(()),
        }));
        self.user_poll = Instant::now() - Duration::from_secs(1);
    }

    /// Collects what the script asked for; runs it again when Spotify's page lost it.
    fn poll_user_script(&mut self) {
        if self.user_js.is_none() || self.user_poll.elapsed() < Duration::from_millis(USER_POLL_MS) {
            return;
        }
        self.user_poll = Instant::now();
        let Ok(t) = self.eval(crate::custom::TAKE_EXPR) else { return };
        let Ok(v) = serde_json::from_str::<Value>(&t) else { return };
        if v.get("missing").is_some() {
            self.run_user_script();
        } else if v.get("wait").is_none() {
            let quiet = v["notes"].as_array().is_none_or(|a| a.is_empty()) && v["out"].as_array().is_none_or(|a| a.is_empty());
            // Only send it on when something new came in (the window doesn't wake up otherwise).
            if !quiet || v["gen"] != self.user_gen {
                self.user_gen = v["gen"].clone();
                self.emit(Evt::UserUi(v));
            }
        }
    }

    /// Minimizes the engine window when it isn't already (no notice: the person never sees it).
    fn minimize_quietly(&mut self) {
        self.min_check = Instant::now();
        if let Ok(w) = self.raw("Browser.getWindowForTarget", json!({})) {
            if w["bounds"]["windowState"] != "minimized" {
                let _ = self.raw("Browser.setWindowBounds", json!({"windowId": w["windowId"].clone(), "bounds": {"windowState": "minimized"}}));
            }
        }
    }

    fn follow_up(&mut self) {
        self.next_state = self.next_state.min(Instant::now() + Duration::from_millis(STATE_FOLLOW_UP_MS));
        self.queue_due = true;
    }

    fn poll_state(&mut self) -> Result<(), String> {
        let (watch, portrait)=self.presence_watch;
        let v = self.call(if watch { if portrait {"state(true,true)"} else {"state(true,false)"} } else {"state()"})?;
        let mut v = v;
        // camelCase restriction flags -> snake_case fields.
        if let Some(o) = v.as_object_mut() {
            for (from, to) in [("canNext", "can_next"), ("canPrev", "can_prev"), ("canSeek", "can_seek")] {
                if let Some(x) = o.remove(from) {
                    o.insert(to.into(), x);
                }
            }
        }
        let st: PlayerState = serde_json::from_value(v).map_err(|e| e.to_string())?;
        // The lyrics page wants the real position four times a second, playing or paused.
        let idle = if self.lyrics_watch { LYRICS_POLL_MS } else { STATE_IDLE_MS };
        let wait = if st.playing && st.dur > 0.0 {
            let left = (st.dur - st.pos).max(0.0) as u64;
            if left + STATE_END_SLACK_MS < idle { left + STATE_END_SLACK_MS } else { idle }
        } else {
            idle
        };
        self.next_state = Instant::now() + Duration::from_millis(wait.max(150));
        if st.uri != self.track {
            self.track = st.uri.clone();
            self.queue_due = true;
        }
        // Nothing changed (paused, same track): don't wake the window up for it.
        let mut v = serde_json::to_value(&st).unwrap_or_default();
        v["pos"] = Value::Null;
        v["live_account"] = json!(st.live_account); // dedup locally, never written to session cache
        if self.presence_watch.0 {v["private_session"]=json!(st.private_session);v["profile_image"]=json!(st.profile_image);}
        let key = v.to_string();
        // While playing, the window moves the bar itself; only a jump (a seek made elsewhere) counts.
        let expected = self.last_pos + if st.playing { self.last_at.elapsed().as_secs_f64() * 1000.0 } else { 0.0 };
        let drift = if self.lyrics_watch { LYRICS_DRIFT_MS } else { 1500.0 };
        if key == self.last_key && (st.pos - expected).abs() < drift && (!self.presence_watch.0 || self.last_at.elapsed() < Duration::from_secs(8)) {
            return Ok(());
        }
        self.last_key = key;
        self.last_pos = st.pos;
        self.last_at = Instant::now();
        self.emit(Evt::State(st));
        Ok(())
    }

    fn run(mut self, rx: Receiver<Cmd>) {
        let mut last_queue = Instant::now() - Duration::from_secs(10);
        let mut need_refresh = true;
        let mut last_conn: Option<Conn> = None;
        let started = Instant::now();
        // Commands given before the engine is ready (play, pause...) run as soon as it is.
        let mut pending: Vec<Cmd> = Vec::new();
        let mut quiet_failures = 0u32;
        // The reason the engine gave when it stopped loading, while it stays that way.
        let mut broken: Option<String> = None;
        // Failed reads of the player's state, after the engine answered at least once.
        let mut state_failures = 0u32;
        loop {
            if self.sock.is_none() {
                if last_conn.is_none() {
                    self.emit(Evt::Conn(Conn::Searching));
                }
                match self.connect() {
                    Ok(()) => {
                        last_conn = Some(Conn::Connected);
                        self.emit(Evt::Conn(Conn::Connected));
                        self.library_recovery = LibraryRecovery::default();
                        need_refresh = true;
                        // A fresh page starts its player from scratch: its first throws are not a
                        // broken engine.
                        quiet_failures = 0;
                        state_failures = 0;
                    }
                    Err(c) => {
                        if last_conn.as_ref() != Some(&c) {
                            self.emit(Evt::Conn(c.clone()));
                            last_conn = Some(c);
                        }
                        // Poll quickly while the engine is starting up (a refused local connection
                        // costs nothing), then calmly.
                        let wait = if started.elapsed() < Duration::from_secs(45) { 100 } else { 1000 };
                        match rx.recv_timeout(Duration::from_millis(wait)) {
                            Ok(c) => keep(&mut pending, c),
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                            Err(_) => {}
                        }
                        continue;
                    }
                }
            }
            let mut result: Result<(), String> = Ok(());
            if need_refresh {
                match self.handle(Cmd::Refresh) {
                    Ok(()) => {
                        need_refresh = false;
                        quiet_failures = 0;
                        // The engine answers again: the message about it goes away.
                        if broken.take().is_some() {
                            crate::logger::info("engine: answering again");
                            self.emit(Evt::Broken(None));
                        }
                        for c in std::mem::take(&mut pending) {
                            if let Err(e) = self.handle(c) {
                                if is_socket_error(&e) {
                                    result = Err(e);
                                    break;
                                }
                            }
                        }
                    }
                    Err(e) if is_socket_error(&e) => result = Err(e),
                    Err(e) => {
                        // Spotify's player is still loading (its own code throws until it is): try
                        // again shortly instead of showing the error. When it keeps failing, the
                        // engine is not loading at all: say so once, in Spotify's own words, so the
                        // window can explain it instead of spinning. The tries go on, calmly, so
                        // the window recovers by itself when the engine comes back.
                        quiet_failures += 1;
                        if engine_is_broken(quiet_failures) && broken.as_deref() != Some(e.as_str()) {
                            crate::logger::error(&format!("engine: {e}"));
                            broken = Some(e.clone());
                            self.emit(Evt::Broken(Some(e)));
                        }
                        std::thread::sleep(Duration::from_millis(if engine_is_broken(quiet_failures) { 1000 } else { 100 }));
                    }
                }
            }
            if result.is_ok() && (need_refresh || Instant::now() >= self.next_state) {
                self.next_state = Instant::now() + Duration::from_millis(if need_refresh { 250 } else { STATE_IDLE_MS });
                // While Spotify is still loading its player its own code can throw; that is not
                // something to show, the next poll picks it up. An engine that answered before and
                // stops answering is different: the window says so, and looks again every second.
                match self.poll_state() {
                    Ok(()) => {
                        state_failures = 0;
                        if broken.take().is_some() {
                            crate::logger::info("engine: answering again");
                            self.emit(Evt::Broken(None));
                        }
                    }
                    Err(e) if is_socket_error(&e) => result = Err(e),
                    Err(e) => {
                        // While the page itself is still loading, `need_refresh` retries quickly and
                        // `quiet_failures` decides when it is really broken. Only count state misses
                        // after the page answered once, so a slow start is never flagged in a second.
                        if !need_refresh {
                            state_failures += 1;
                            if state_failures >= BROKEN_AFTER_STATE && broken.as_deref() != Some(e.as_str()) {
                                crate::logger::error(&format!("engine: {e}"));
                                broken = Some(e.clone());
                                self.emit(Evt::Broken(Some(e)));
                            }
                        }
                        self.next_state = Instant::now() + Duration::from_secs(1);
                    }
                }
            }
            // Independent from player readiness: one bounded first-page recovery when due.
            // No sleep loop, commands and state polls continue between attempts.
            if result.is_ok() && !need_refresh && self.library_recovery.take_due(Instant::now()) {
                result = self.recover_library();
            }
            if result.is_ok() && !need_refresh && (self.queue_due || last_queue.elapsed() >= Duration::from_millis(QUEUE_POLL_MS)) {
                last_queue = Instant::now();
                self.queue_due = false;
                if let Ok(v) = self.call("queue()") {
                    let q: Vec<Track> = serde_json::from_value(v).unwrap_or_default();
                    self.emit(Evt::Queue(q));
                }
            }
            if result.is_ok() && !need_refresh {
                self.poll_user_script();
                // Spotify can restore its own window (a new track, an ad); put it back down.
                if self.keep_min && self.min_check.elapsed() >= Duration::from_millis(MIN_CHECK_MS) {
                    self.minimize_quietly();
                }
            }
            if result.is_ok() {
                // Sleep until the next read is due or a command arrives.
                let now = Instant::now();
                let until = self.next_state.min(self.library_recovery.due.unwrap_or(self.next_state))
                    .saturating_duration_since(now).clamp(Duration::from_millis(20), Duration::from_millis(1000));
                match rx.recv_timeout(if need_refresh { Duration::from_millis(20) } else { until }) {
                    Ok(c) if need_refresh => keep(&mut pending, c),
                    Ok(c) => result = self.handle(c),
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(_) => {}
                }
            }
            if let Err(e) = result {
                if e.contains("starting") {
                    continue;
                }
                // A socket error means Spotify closed or reloaded; reconnect.
                if is_socket_error(&e) {
                    self.sock = None;
                    last_conn = None;
                } else {
                    self.emit(Evt::Notice(e));
                }
            }
        }
    }
}

/// Starts the official Spotify with the debugging flags from Spicetify's config.
fn is_socket_error(e: &str) -> bool {
    e.contains("Connection") || e.contains("closed") || e.contains("os error") || e.contains("not connected") || e.contains("Io") || e.contains("Protocol")
}

/// Keeps a command for when the engine is ready. Polls and refreshes are dropped (they happen
/// anyway); only the last 32 commands are kept.
fn keep(pending: &mut Vec<Cmd>, c: Cmd) {
    if matches!(c, Cmd::Refresh | Cmd::Library | Cmd::MixPage(_, _) | Cmd::MixHistory { .. } | Cmd::Weekly { .. }) {
        return;
    }
    if pending.len() >= 32 {
        pending.remove(0);
    }
    pending.push(c);
}

/// Spotify's program as a command. A Snap and a Flatpak copy only run through their own runner
/// (`snap run spotify`, `flatpak run com.spotify.Client`): the file inside their sandbox folder
/// cannot be started on its own and would miss its sandbox.
fn spotify_command(exe: &std::path::Path) -> std::process::Command {
    #[cfg(not(target_os = "windows"))]
    {
        let path = exe.to_string_lossy();
        if path.starts_with("/snap/") {
            let mut c = std::process::Command::new("snap");
            c.args(["run", "spotify"]);
            return c;
        }
        if path.contains("/flatpak/") {
            let mut c = std::process::Command::new("flatpak");
            c.args(["run", "com.spotify.Client"]);
            return c;
        }
    }
    std::process::Command::new(exe)
}

/// `hidden` starts it with its first window already hidden (no flash on screen, measured as fast
/// as a normal start); `minimized` starts it in the taskbar instead.
/// Starts Spotify as Tonebox's engine, as Tonebox's own child process. With `tie` it closes
/// together with Tonebox, even when Tonebox is ended by force.
pub fn launch_spotify(spotify_dir: &std::path::Path, flags: &[String], minimized: bool, lean: bool, hidden: bool, tie: bool) -> Result<(), String> {
    let Some(exe) = crate::engine::spotify_exe(spotify_dir) else {
        return Err(format!("Spotify wasn't found in {}", spotify_dir.display()));
    };
    let mut cmd = spotify_command(&exe);
    let mut flags = flags.to_vec();
    if !flags.iter().any(|f| f.starts_with("--remote-debugging-port")) {
        flags.push(format!("--remote-debugging-port={DEFAULT_PORT}"));
        flags.push(format!("--remote-allow-origins=http://127.0.0.1:{DEFAULT_PORT}"));
    }
    if lean {
        // TONEBOX_OLD_FLAGS=1 leaves out the memory flags (for measuring them against the old set).
        let old = std::env::var_os("TONEBOX_OLD_FLAGS").is_some();
        for f in crate::engine::LEAN_FLAGS.iter().take(if old { 4 } else { 6 }) {
            if !flags.iter().any(|x| x == f) {
                flags.push(f.to_string());
            }
        }
    }
    // Hidden: on Tonebox's own invisible desktop, so not one frame of it reaches the screen.
    #[cfg(target_os = "windows")]
    if hidden {
        return crate::engine::spawn_hidden(&exe, &flags, tie);
    }
    cmd.args(&flags);
    if hidden {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.show_window(0); // SW_HIDE
        }
    } else if minimized {
        cmd.arg("--minimized");
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::engine::START_PAUSED);
        let child = cmd.spawn().map_err(|e| e.to_string())?;
        crate::engine::tie_and_run(&child, tie);
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = tie;
        cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

pub fn port_from_flags(flags: &[String]) -> u16 {
    flags
        .iter()
        .find_map(|f| f.strip_prefix("--remote-debugging-port=").and_then(|p| p.parse().ok()))
        .unwrap_or(DEFAULT_PORT)
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn library_recovery_backoff_is_bounded_and_only_for_transient_failures() {
        let now = Instant::now();
        for status in ["unavailable", "limited", "ok"] {
            let mut r = LibraryRecovery::default();
            r.observe("listener");
            assert!(r.finish("failed", now));
            assert!(!r.finish(status, now));
            assert!(!r.take_due(now + Duration::from_secs(999)));
        }
        let mut r = LibraryRecovery::default();
        for delay in LIBRARY_RETRY_SECONDS {
            assert!(r.finish("failed", now));
            assert!(!r.take_due(now + Duration::from_secs(delay) - Duration::from_millis(1)));
            assert!(r.take_due(now + Duration::from_secs(delay)));
            assert!(!r.take_due(now + Duration::from_secs(delay)));
        }
        assert!(!r.finish("changed", now));
        assert!(r.observe("new-account"));
        assert!(r.finish("changed", now));
        assert_eq!(r.attempts, 1);
    }

    /// The actual bridge command and event path against a synthetic loopback CDP socket.
    /// No Spotify process, network service, protected music, credentials, or GUI is involved.
    fn library_worker_fixture(replies: Vec<(&'static str, Value)>) -> (Worker, Receiver<Evt>, std::thread::JoinHandle<Vec<String>>) {
        use std::net::TcpListener;
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut socket = tungstenite::accept(stream).unwrap();
            let mut calls = Vec::new();
            for (method, reply) in replies {
                let message = socket.read().unwrap();
                let req: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
                let expression = req["params"]["expression"].as_str().unwrap();
                assert!(expression.contains(method), "expected {method}, got {expression}");
                calls.push(method.to_string());
                let value = if reply.get("err").is_some() { reply } else { json!({"ok":reply}) };
                socket.send(Message::Text(json!({
                    "id":req["id"], "result":{"result":{"value":value.to_string()}}
                }).to_string().into())).unwrap();
            }
            calls
        });
        let stream = TcpStream::connect(addr).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let (socket, _) = tungstenite::client(format!("ws://{addr}/"), stream).unwrap();
        let (evt, rx) = channel();
        let worker = Worker {
            port:addr.port(), sock:Some(socket), next_id:1, evt, repaint:Box::new(||{}),
            next_state:Instant::now(), track:String::new(), queue_due:true, last_key:String::new(),
            last_pos:0., last_at:Instant::now(), user_js:None, user_poll:Instant::now(),
            user_gen:Value::Null, keep_min:false, min_check:Instant::now(), lyrics_watch:false,
            presence_watch:(false,false), library_recovery:LibraryRecovery::default(),
        };
        (worker, rx, server)
    }

    fn library_fixture_page(account: &str, status: &str) -> Value {
        json!({"account":account, "cards": if status=="ok" {json!([{"type":"playlist","uri":"spotify:playlist:0000000000000000000001","name":"Fixture"}])}else{json!([])},
            "spotify":[], "personalized":[], "next":null,"status":status,"retry":if status=="limited"{120}else{0}})
    }

    #[test]
    fn playlist_membership_reads_each_playlist_and_reports_the_uid() {
        let (mut w, rx, server) = library_worker_fixture(vec![(
            "playlistMembership(\"spotify:track:abc\",[\"spotify:playlist:p1\"])",
            json!({"spotify:playlist:p1":{"in":true,"uid":"uid-1"}}),
        )]);
        w.handle(Cmd::PlaylistMembership { uri: "spotify:track:abc".into(), playlists: vec!["spotify:playlist:p1".into()] }).unwrap();
        let events: Vec<_> = rx.try_iter().collect();
        assert!(
            matches!(
                &events[..],
                [Evt::PlaylistMembership { uri, playlists, result: Ok(hits) }]
                    if uri == "spotify:track:abc"
                        && playlists == &vec!["spotify:playlist:p1".to_string()]
                        && hits["spotify:playlist:p1"].present
                        && hits["spotify:playlist:p1"].uid == "uid-1"
                        && !hits["spotify:playlist:p1"].pending
            ),
            "unexpected events: {events:?}"
        );
        assert_eq!(server.join().unwrap().len(), 1);
    }

    #[test]
    fn image_edits_refresh_only_the_playlist_without_reloading_the_library() {
        let uri = "spotify:playlist:0000000000000000000001";
        for (op, reply) in [("uploadPlaylistImage", "updated"), ("removePlaylistImage", "removed"), ("editPlaylistDetails", "updated")] {
            let page = json!({"source_account":"a","name":"Fresh","img":"https://new.example/cover.jpg","own":true,"editable":true,"custom_img":false,"published":true});
            let (mut w, rx, server) = library_worker_fixture(vec![
                ("cmd(", json!(reply)),
                ("playlistRefresh(", page),
            ]);
            w.handle(Cmd::Edit { op, arg: json!({"uri":uri}), done: "done".into(), reload: vec![uri.into()] }).unwrap();
            let events: Vec<_> = rx.try_iter().collect();
            assert!(matches!(&events[..], [Evt::Notice(d), Evt::PlaylistRefresh(u, Ok(c))] if d=="done" && u==uri && c.img=="https://new.example/cover.jpg" && c.editable && !c.custom_img && c.published), "{op}: {events:?}");
            assert_eq!(server.join().unwrap(), vec!["cmd(", "playlistRefresh("], "{op} must not reload the library");
        }
    }

    #[test]
    fn failed_details_edit_shows_a_clear_error_and_resyncs_the_playlist() {
        let uri = "spotify:playlist:0000000000000000000001";
        let page = json!({"source_account":"a","name":"Fresh name","own":true,"editable":true,"published":false});
        let (mut w, rx, server) = library_worker_fixture(vec![
            ("cmd(", json!({"err":"Spotify did not allow this change"})),
            ("playlistRefresh(", page),
        ]);
        w.handle(Cmd::Edit { op: "editPlaylistDetails", arg: json!({"uri":uri,"name":"Fresh name","published":false}), done: "done".into(), reload: vec![uri.into()] }).unwrap();
        let events: Vec<_> = rx.try_iter().collect();
        assert!(matches!(&events[..], [Evt::Notice(n), Evt::PlaylistRefresh(u, Ok(c))]
            if n == "Couldn't save playlist details: Spotify did not allow this change" && u == uri && c.name == "Fresh name" && !c.published), "{events:?}");
        assert_eq!(server.join().unwrap(), vec!["cmd(", "playlistRefresh("], "failure must resync without reloading the library");
    }

    #[test]
    fn issue16_actual_bridge_recovers_first_page_without_notice_or_extra_process() {
        let (mut w, rx, server) = library_worker_fixture(vec![
            ("info()", json!({"account":"a"})),
            ("library(0,\"a\")", library_fixture_page("a","failed")),
            ("info()", json!({"account":"a"})),
            ("library(0,\"a\")", library_fixture_page("a","ok")),
        ]);
        w.handle(Cmd::Refresh).unwrap();
        let first:Vec<_> = rx.try_iter().collect();
        assert!(matches!(&first[..], [Evt::Info(_), Evt::MixPage(0,p)] if p.status=="recovering"));
        assert!(w.library_recovery.take_due(Instant::now()+Duration::from_secs(2)));
        w.recover_library().unwrap();
        let next:Vec<_> = rx.try_iter().collect();
        assert!(matches!(&next[..], [Evt::Info(_), Evt::Library(rows,a), Evt::MixPage(0,p)] if a=="a" && rows.len()==1 && p.status=="ok"));
        assert!(w.library_recovery.due.is_none());
        assert_eq!(server.join().unwrap().len(),4);
    }

    #[test]
    fn issue16_delayed_identity_loads_without_restart_or_unscoped_read() {
        let (mut w, rx, server) = library_worker_fixture(vec![
            ("info()", json!({"account":""})),
            ("info()", json!({"account":"a"})),
            ("library(0,\"a\")", library_fixture_page("a","ok")),
        ]);
        w.handle(Cmd::Refresh).unwrap();
        assert!(matches!(&rx.try_iter().collect::<Vec<_>>()[..], [Evt::Info(i)] if i.account.is_empty()));
        assert!(w.library_recovery.take_due(Instant::now()+Duration::from_secs(2)));
        w.recover_library().unwrap();
        assert!(matches!(&rx.try_iter().collect::<Vec<_>>()[..], [Evt::Info(i),Evt::Library(rows,a),Evt::MixPage(0,p)] if i.account=="a" && a=="a" && rows.len()==1 && p.status=="ok"));
        assert_eq!(server.join().unwrap().len(),3);
    }

    #[test]
    fn issue16_rejects_stale_response_and_identity_change_reloads_known_account() {
        let (mut w, rx, server) = library_worker_fixture(vec![
            ("info()", json!({"account":"a"})),
            ("library(0,\"a\")", library_fixture_page("b","ok")),
            ("info()", json!({"account":"b"})),
            ("library(0,\"b\")", library_fixture_page("b","ok")),
        ]);
        w.handle(Cmd::Refresh).unwrap();
        assert!(matches!(&rx.try_iter().collect::<Vec<_>>()[..], [Evt::Info(_),Evt::MixPage(0,p)] if p.account=="a" && p.status=="recovering" && p.cards.is_empty()));
        w.handle(Cmd::Live).unwrap();
        assert!(matches!(&rx.try_iter().collect::<Vec<_>>()[..], [Evt::Info(i),Evt::Library(rows,a),Evt::MixPage(0,p)] if i.account=="b" && a=="b" && rows.len()==1 && p.status=="ok"));
        assert!(!w.library_recovery.take_due(Instant::now()+Duration::from_secs(999)));
        assert_eq!(server.join().unwrap().len(),4);
    }

    #[test]
    fn issue16_denials_and_ratelimits_are_terminal_without_popups() {
        for status in ["unavailable","limited"] {
            let (mut w, rx, server) = library_worker_fixture(vec![
                ("info()",json!({"account":"a"})),
                ("library(0,\"a\")",library_fixture_page("a",status)),
                ("info()",json!({"account":"a"})),
            ]);
            w.handle(Cmd::Refresh).unwrap();
            assert!(matches!(&rx.try_iter().collect::<Vec<_>>()[..],[Evt::Info(_),Evt::MixPage(0,p)] if p.status==status));
            assert!(!w.library_recovery.take_due(Instant::now()+Duration::from_secs(999)));
            w.handle(Cmd::Live).unwrap();
            assert!(matches!(&rx.try_iter().collect::<Vec<_>>()[..],[Evt::Info(_)]));
            assert_eq!(server.join().unwrap().len(),3);
        }
    }

    #[test]
    fn issue16_malformed_first_page_is_a_recoverable_library_error_not_player_failure() {
        let (mut w, rx, server) = library_worker_fixture(vec![
            ("info()",json!({"account":"a"})), ("library(0,\"a\")", json!({"bad":"shape"})),
            ("info()",json!({"account":"a"})), ("library(0,\"a\")",library_fixture_page("a","ok")),
        ]);
        w.handle(Cmd::Refresh).unwrap();
        assert!(matches!(&rx.try_iter().collect::<Vec<_>>()[..],[Evt::Info(_),Evt::MixPage(0,p)] if p.status=="recovering"));
        w.recover_library().unwrap();
        assert!(matches!(&rx.try_iter().collect::<Vec<_>>()[..],[Evt::Info(_),Evt::Library(rows,_),Evt::MixPage(0,p)] if rows.len()==1 && p.status=="ok"));
        assert_eq!(server.join().unwrap().len(),4);
    }


    #[test]
    fn issue16_worker_loop_recovers_while_player_and_search_stay_responsive() {
        let state = serde_json::to_value(PlayerState::default()).unwrap();
        let (w, events, server) = library_worker_fixture(vec![
            ("info()",json!({"account":"a"})),
            ("library(0,\"a\")",library_fixture_page("a","failed")),
            ("state()",state),
            ("queue()",json!([])),
            ("search(",json!({"tracks":[],"cards":[]})),
            ("info()",json!({"account":"a"})),
            ("library(0,\"a\")",library_fixture_page("a","ok")),
        ]);
        let (commands, rx) = channel();
        let worker = std::thread::spawn(move || w.run(rx));
        let start = Instant::now();
        let mut saw_state = false;
        let mut saw_search = false;
        let mut saw_loading = false;
        let mut requested_search = false;
        loop {
            let evt = events.recv_timeout(Duration::from_secs(5)).expect("worker progress");
            match evt {
                Evt::State(_) => {
                    saw_state = true;
                    if !requested_search {
                        commands.send(Cmd::Search("fixture".into())).unwrap();
                        requested_search = true;
                    }
                }
                Evt::Search(_, Ok(_)) => saw_search = true,
                Evt::MixPage(0,p) if p.status=="recovering" => saw_loading = true,
                Evt::Library(rows,a) => {
                    assert!(saw_loading && saw_state && saw_search);
                    assert_eq!(a,"a");
                    assert_eq!(rows.len(),1);
                    assert!(start.elapsed() >= Duration::from_secs(1));
                    break;
                }
                Evt::Notice(n) => panic!("unexpected popup notice: {n}"),
                _ => {}
            }
            assert!(start.elapsed() < Duration::from_secs(8));
        }
        drop(commands);
        worker.join().unwrap();
        assert_eq!(server.join().unwrap().len(),7);
    }

    #[test]
    fn the_bundled_helper_version_matches_the_rust_const() {
        let line = HELPER.lines().find(|l| l.trim_start().starts_with("const V =")).expect("helper version line");
        assert_eq!(line.trim(), format!("const V = {HELPER_VERSION};"));
    }

    /// A player that is still starting throws for a moment; that is not a broken engine. A player
    /// that keeps throwing is, and the window says so instead of spinning.
    #[test]
    fn a_few_failed_reads_are_still_a_starting_engine() {
        assert!(!engine_is_broken(0));
        assert!(!engine_is_broken(1));
        assert!(!engine_is_broken(BROKEN_AFTER - 1), "a slow start is not a broken engine");
        assert!(engine_is_broken(BROKEN_AFTER));
        assert!(engine_is_broken(BROKEN_AFTER + 500));
        // An engine that answered before is noticed sooner: it answers every read.
        assert!(BROKEN_AFTER_STATE < BROKEN_AFTER);
    }

    #[test]
    fn a_song_link_names_tracks_and_episodes() {
        assert_eq!(
            song_link("spotify:track:0e5YM3VWkSrEy0Jz6AN0X3"),
            "https://open.spotify.com/track/0e5YM3VWkSrEy0Jz6AN0X3"
        );
        assert_eq!(
            song_link("spotify:episode:512ojhOuo1ktJprKbVcKyQ"),
            "https://open.spotify.com/episode/512ojhOuo1ktJprKbVcKyQ"
        );
    }

    #[test]
    fn the_playing_track_carries_its_album_for_the_song_menu() {
        let state = PlayerState {
            uri: "spotify:track:0e5YM3VWkSrEy0Jz6AN0X3".into(),
            name: "Yume wo Oikakete".into(),
            artists: vec![Named { name: "Yoshihisa Hirano".into(), uri: "spotify:artist:1".into() }],
            album: Named { name: "HUNTER x HUNTER".into(), uri: "spotify:album:9".into() },
            img: "cover".into(),
            ..Default::default()
        };
        let t = Track::playing(&state);
        assert_eq!(t.album.uri, "spotify:album:9");
        assert_eq!(t.artists.len(), 1);
        let ad = PlayerState { ad: true, uri: "spotify:ad:1".into(), ..Default::default() };
        let t = Track::playing(&ad);
        assert_eq!(t.name, "Advertisement");
        assert!(t.img.is_empty());
    }
}
