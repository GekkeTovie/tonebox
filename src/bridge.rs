//! Talks to the official Spotify client through its debugging port (the
//! `spotify_launch_flags` Spicetify sets). Spotify keeps streaming, showing
//! its rules and playing its ads; this side only reads state and presses buttons.

use std::net::TcpStream;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

const HELPER: &str = include_str!("bridge.js");
pub const HELPER_VERSION: u32 = 11;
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

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Collection {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub sub: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub year: String,
    #[serde(default)]
    pub img: String,
    #[serde(default)]
    pub ctx: String,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub related: Vec<Card>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SearchResult {
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    Library,
    Open(String),
    Search(String),
    Play { ctx: String, uri: String, uid: String, idx: i64 },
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
    /// Run the person's own script in the engine (again after every reconnect), or stop it (None).
    UserScript(Option<String>),
    /// A script's menu item or button was used: its id and the song (or nothing).
    UserAction(String, String),
    /// Change the library or a playlist through Spotify's own services: run the helper command
    /// `op` with `arg`, show `done` when it worked, then reload the library and these pages.
    Edit { op: &'static str, arg: Value, done: String, reload: Vec<String> },
    SetPort(u16),
    /// The devices Spotify can play on (its "Connect to a device" list).
    Devices,
    /// Hand playback to that device, the way Spotify's own list does.
    Transfer(String),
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
    Library(Vec<Card>),
    Page(String, Result<Collection, String>),
    Search(String, Result<SearchResult, String>),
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
    Notice(String),
    /// What Spotify answered about the lyrics of the song that plays.
    Lyrics(Result<crate::lyrics::Lyrics, String>),
    /// The devices Spotify can play on, or why they could not be read.
    Devices(Result<Devices, String>),
    /// Spotify's answer to a transfer: Ok when it accepted.
    Transferred(Result<String, String>),
}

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
            .spawn(move || Worker { port, sock: None, next_id: 1, evt: evt_tx, repaint: Box::new(repaint), next_state: Instant::now(), track: String::new(), queue_due: true, last_key: String::new(), last_pos: 0.0, last_at: Instant::now(), user_js: None, user_poll: Instant::now(), user_gen: Value::Null, keep_min: false, min_check: Instant::now(), lyrics_watch: false }.run(cmd_rx))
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

    fn handle(&mut self, c: Cmd) -> Result<(), String> {
        match c {
            Cmd::Refresh => {
                let info: Info = serde_json::from_value(self.call("info()")?).map_err(|e| e.to_string())?;
                self.emit(Evt::Info(info));
                self.handle(Cmd::Library)?;
            }
            Cmd::UserScript(code) => {
                self.user_js = code;
                self.user_gen = Value::Null;
                if self.user_js.is_some() {
                    self.run_user_script();
                } else {
                    self.eval(crate::custom::STOP_EXPR)?;
                    self.emit(Evt::UserUi(json!({"gen": -1, "menu": [], "buttons": [], "colors": {}, "notes": [], "out": []})));
                }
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
                self.emit(Evt::Lyrics(r));
            }
            Cmd::LyricsWatch(on) => {
                self.lyrics_watch = on;
                // Ask now: the line that is lit should be right from the first frame.
                self.next_state = Instant::now();
            }
            Cmd::Library => {
                let lib: Vec<Card> = serde_json::from_value(self.call("library()")?).unwrap_or_default();
                self.emit(Evt::Library(lib));
            }
            Cmd::Open(uri) => {
                let call = if uri == "spotify:collection:tracks" {
                    "liked()".to_string()
                } else if uri.starts_with("spotify:album:") {
                    format!("album({})", js_str(&uri))
                } else if uri.starts_with("spotify:artist:") {
                    format!("artist({})", js_str(&uri))
                } else {
                    format!("playlist({})", js_str(&uri))
                };
                let r = self.call(&call).and_then(|v| serde_json::from_value::<Collection>(v).map_err(|e| e.to_string()));
                self.emit(Evt::Page(uri, r));
            }
            Cmd::Search(q) => {
                let r = self.call(&format!("search({})", js_str(&q))).and_then(|v| serde_json::from_value::<SearchResult>(v).map_err(|e| e.to_string()));
                self.emit(Evt::Search(q, r));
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
                        self.handle(Cmd::Library)?;
                        for uri in reload {
                            self.handle(Cmd::Open(uri))?;
                        }
                    }
                    Err(e) => self.emit(Evt::Notice(format!("Spotify refused: {e}"))),
                }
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
            Cmd::SetPort(p) => {
                self.port = p;
                self.sock = None;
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
        let v = self.call("state()")?;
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
        let key = v.to_string();
        // While playing, the window moves the bar itself; only a jump (a seek made elsewhere) counts.
        let expected = self.last_pos + if st.playing { self.last_at.elapsed().as_secs_f64() * 1000.0 } else { 0.0 };
        let drift = if self.lyrics_watch { LYRICS_DRIFT_MS } else { 1500.0 };
        if key == self.last_key && (st.pos - expected).abs() < drift {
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
        loop {
            if self.sock.is_none() {
                if last_conn.is_none() {
                    self.emit(Evt::Conn(Conn::Searching));
                }
                match self.connect() {
                    Ok(()) => {
                        last_conn = Some(Conn::Connected);
                        self.emit(Evt::Conn(Conn::Connected));
                        need_refresh = true;
                    }
                    Err(c) => {
                        if last_conn.as_ref() != Some(&c) {
                            self.emit(Evt::Conn(c.clone()));
                            last_conn = Some(c);
                        }
                        // Wait, but still honour port changes.
                        // Poll quickly while the engine is starting up (a refused local connection
                        // costs nothing), then calmly.
                        let wait = if started.elapsed() < Duration::from_secs(45) { 100 } else { 1000 };
                        match rx.recv_timeout(Duration::from_millis(wait)) {
                            Ok(Cmd::SetPort(p)) => self.port = p,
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
                        // Spotify's player is still loading (its own code throws until it is):
                        // try again shortly instead of showing the error.
                        quiet_failures += 1;
                        if quiet_failures == 150 {
                            self.emit(Evt::Notice(format!("Spotify's player isn't answering: {e}")));
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
            if result.is_ok() && (need_refresh || Instant::now() >= self.next_state) {
                self.next_state = Instant::now() + Duration::from_millis(if need_refresh { 250 } else { STATE_IDLE_MS });
                // While Spotify is still loading its player its own code can throw; that is not
                // something to show, the next poll picks it up.
                result = self.poll_state().or_else(|e| if is_socket_error(&e) { Err(e) } else { Ok(()) });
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
                let until = self.next_state.saturating_duration_since(Instant::now()).clamp(Duration::from_millis(20), Duration::from_millis(1000));
                match rx.recv_timeout(if need_refresh { Duration::from_millis(20) } else { until }) {
                    Ok(Cmd::SetPort(p)) => {
                        self.port = p;
                        self.sock = None;
                        last_conn = None;
                    }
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
    if matches!(c, Cmd::Refresh | Cmd::Library) {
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
