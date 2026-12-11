//! The window: top bar, Your Library, the main view, the Now Playing view and the player bar.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Frame, Key, Margin, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::custom;
use crate::glyphs;
use crate::engine;
use crate::extensions;
use crate::bridge::{self, Bridge, Card, Cmd, Collection, Conn, Device, Devices, Evt, Info, PlayerState, SearchResult, Track};
use crate::icons::{self, Icon};
use crate::images::Images;
use crate::player_setup::{self, Player};
use crate::spicetify::{Palette, SpicetifySetup, font_file};
use crate::ui_kit::*;
use crate::updater;

/// Volume change per mouse-wheel notch over the volume bar (5%, half the Ctrl+arrow step).
const VOLUME_WHEEL_STEP: f32 = 0.05;

/// Liked Songs, Spotify's own list of saved songs.
const LIKED: &str = "spotify:collection:tracks";

/// What is carried while a song row is dragged (dropped on a sidebar playlist to add it).
#[derive(Clone)]
struct DragSongs {
    uris: Vec<String>,
    label: String,
}

// Layout numbers (see MECHANICS.md for where each comes from).
/// Lean passes that also force a garbage collection (the first ~minute after start-up).
const LEAN_GC_ROUNDS: u32 = 2;
/// Seconds between later lean passes (style and page re-assert plus a trim, no forced GC).
const LEAN_EVERY_S: u64 = 180;
/// The fastest the window redraws for a playing song's clock and progress bar (ms).
const PLAYBACK_REPAINT_MIN_MS: f64 = 250.0;
pub const PANEL_GAP: f32 = 8.0;
pub const PANEL_RADIUS: u8 = 8;
/// Its own title bar, because the OS one is off: the window looks like the app.
pub const TITLE_HEIGHT: f32 = 34.0;
pub const NAV_HEIGHT: f32 = 64.0;
pub const NOW_PLAYING_BAR_HEIGHT: f32 = 72.0;
pub const LEFT_DEFAULT: f32 = 420.0;
pub const RIGHT_DEFAULT: f32 = 400.0;
pub const ROW_HEIGHT: f32 = 56.0;
pub const INDEX_COL: f32 = 36.0;
pub const SEEK_STEP_MS: f64 = 5000.0;
pub const VOLUME_STEP: f64 = 0.1;
/// Alpha = coverage^gamma for glyph edges on a dark background (below 1 is fuller, above 1 thinner).
pub const TEXT_GAMMA: f32 = 0.75;
pub const SPLASH_MIN_S: f32 = 0.55;
pub const SPLASH_FADE_S: f32 = 0.35;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Settings {
    theme: String,
    scheme: String,
    follow_spicetify: bool,
    show_npv: bool,
    show_left: bool,
    cover_glow: bool,
    minimize_spotify: bool,
    right_w: f32,
    /// Start Spotify's engine by itself when Tonebox opens.
    auto_start: bool,
    /// Keep Spotify's own windows hidden (off the screen and the taskbar).
    hide_engine: bool,
    /// Close the engine again when Tonebox closes, if Tonebox started it.
    quit_engine: bool,
    /// Keep the hidden engine lean: lighter launch switches, its page undrawn, idle memory freed.
    lean_engine: bool,
    /// Apply the person's own custom.css.
    custom_css: bool,
    /// Run the person's own custom.js in the engine.
    custom_js: bool,
    /// Automatically check GitHub Releases for newer Tonebox versions on startup.
    auto_check_updates: bool,
    /// Version tag the user chose to skip prompting for on startup.
    skipped_version: String,
    /// The version that last ran. A different one means Tonebox just updated itself.
    last_version: String,
    /// When the last update check finished (seconds since 1970), so a start can skip it.
    update_checked_at: u64,
    /// What that check found, for the line under the Check for updates button.
    update_last_result: String,
    /// The lyrics window was open at the last close.
    lyrics_window: bool,
    /// Where the lyrics window stood: x, y, width, height.
    lyrics_window_rect: [f32; 4],
}
impl Default for Settings {
    fn default() -> Self {
        Settings { theme: String::new(), scheme: String::new(), follow_spicetify: true, show_npv: true, show_left: true, cover_glow: true, minimize_spotify: false, right_w: RIGHT_DEFAULT, auto_start: true, hide_engine: true, quit_engine: true, lean_engine: true, custom_css: true, custom_js: false, auto_check_updates: true, skipped_version: String::new(), last_version: String::new(), update_checked_at: 0, update_last_result: String::new(), lyrics_window: false, lyrics_window_rect: [0.0, 0.0, 520.0, 720.0] }
    }
}
/// TONEBOX_TRACE=1 prints start-up timings (since the process started) for measuring, and every
/// line goes to the log file as well (see logger.rs).
pub fn trace(what: &str) {
    // The frame counter is a measuring aid, not something a person reading the log needs.
    if !what.starts_with("frame ") {
        crate::logger::info(what);
    }
    if std::env::var_os("TONEBOX_TRACE").is_some() {
        eprintln!("[{:6.3} s] {what}", t0().elapsed().as_secs_f64());
    }
}

fn t0() -> Instant {
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *T0.get_or_init(Instant::now)
}


fn settings_path() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("tonebox").join("settings.json")
}

/// True when the person asked Windows for less animation (Settings > Accessibility > Visual
/// effects > Animation effects). The lyrics page then skips the glide and the breathing glow.
#[cfg(target_os = "windows")]
fn system_wants_less_motion() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, pv: *mut core::ffi::c_void, win_ini: u32) -> i32;
    }
    // SPI_GETCLIENTAREAANIMATION answers 0 when animations are switched off.
    let mut on: i32 = 1;
    let ok = unsafe { SystemParametersInfoW(0x1042, 0, &mut on as *mut i32 as *mut core::ffi::c_void, 0) };
    ok != 0 && on == 0
}

#[cfg(not(target_os = "windows"))]
fn system_wants_less_motion() -> bool {
    false
}

/// What Tonebox last showed (account, library, track, queue), so the next start draws it at once
/// while Spotify's engine is still starting.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct SessionCache {
    info: Option<Info>,
    library: Vec<Card>,
    state: Option<PlayerState>,
    queue: Vec<Track>,
}
fn cache_path() -> PathBuf {
    dirs::cache_dir().unwrap_or_default().join("tonebox").join("session.json")
}

/// Starts Spotify's engine before Tonebox's window even exists, so both start up side by side.
/// Returns true when Tonebox started it.
/// The person's Tonebox logo (256 px, taken from the icon by build.rs).
pub const LOGO_PNG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tonebox-256.png"));

fn logo_rgba() -> Option<image::RgbaImage> {
    image::load_from_memory(LOGO_PNG).ok().map(|i| i.to_rgba8())
}

/// The window and taskbar icon.
pub fn logo_icon() -> egui::IconData {
    match logo_rgba() {
        Some(i) => egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() },
        None => egui::IconData::default(),
    }
}

/// Whether Spotify's window should be kept out of sight (read before the window exists).
pub fn hide_engine_setting() -> bool {
    std::fs::read_to_string(settings_path()).ok().and_then(|t| serde_json::from_str::<Settings>(&t).ok()).unwrap_or_default().hide_engine
}

pub fn boot_engine() -> bool {
    let settings: Settings = std::fs::read_to_string(settings_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if !settings.auto_start {
        return false;
    }
    let setup = SpicetifySetup::load();
    let port = bridge::port_from_flags(&setup.launch_flags);
    // An engine an earlier Tonebox left behind runs outside this one: close it and start our own.
    if engine::orphaned_engine().is_some() {
        app_trace_orphan();
        engine::close_orphan(port);
    }
    let open = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(80)).is_ok();
    // Without Spicetify's patch Tonebox cannot read Spotify, so it waits instead of starting it.
    if open || !engine::installed(&setup.spotify_path) || engine::spotify_running() || !Player::detect().patch_current {
        return false;
    }
    let hidden = settings.hide_engine;
    bridge::launch_spotify(&setup.spotify_path, &setup.launch_flags, true, settings.lean_engine, hidden, settings.quit_engine).is_ok()
}

fn app_trace_orphan() {
    trace("closing an engine an earlier Tonebox left behind");
}

#[derive(Clone, PartialEq, Debug)]
enum Route {
    Home,
    Search,
    Open(String),
    Spicetify,
    Extensions,
    Customize,
    Report,
    Lyrics,
}

#[derive(Clone, Copy, PartialEq)]
enum RightMode {
    NowPlaying,
    Queue,
}

enum PageData {
    Loading,
    Ready(Collection),
    Failed(String),
}

pub struct Screenshot {
    pub path: PathBuf,
    pub requested: bool,
    pub done: Arc<AtomicBool>,
}

/// How one lyrics list moves: where it is scrolled to, where it is gliding to, and where the line
/// that plays sits in it. The page and the window each have their own.
struct LyricsScroll {
    /// The line that was lit last frame, so the list follows once per line and not every frame.
    line: Option<usize>,
    scroll: f32,
    target: f32,
    /// The lit line moved: the next frame works out where to glide to.
    follow: bool,
    /// Where the middle of the lit line was on screen, from the frame that drew it.
    line_center: Option<f32>,
    /// Where the middle of the list's window was on screen, from the frame that drew it.
    view_center: f32,
    /// The glide runs until this moment, so a person who scrolls by hand is left alone after it.
    glide_until: Instant,
    /// When the glide last moved, so the step does not depend on the frame rate.
    anim_at: Instant,
}

impl LyricsScroll {
    fn new() -> Self {
        Self {
            line: None,
            scroll: 0.0,
            target: 0.0,
            follow: true,
            line_center: None,
            view_center: 0.0,
            glide_until: Instant::now(),
            anim_at: Instant::now(),
        }
    }
}

/// A lyrics line split into runs of spaces and runs of other characters. The n-th run that is
/// not spaces is word n, which is how a word moment finds its place in the line. The text stays
/// exactly as it is, so the line does not shift when one word is drawn on its own.
fn line_runs(s: &str) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    for ch in s.chars() {
        let space = ch.is_whitespace();
        match out.last_mut() {
            Some((text, was_space)) if *was_space == space => text.push(ch),
            _ => out.push((ch.to_string(), space)),
        }
    }
    out
}

pub struct TonApp {
    setup: SpicetifySetup,
    settings: Settings,
    pal: Palette,
    theme_stamp: Option<SystemTime>,
    theme_checked: Instant,
    bridge: Bridge,
    conn: Conn,
    info: Option<Info>,
    state: PlayerState,
    state_at: Instant,
    have_state: bool,
    library: Vec<Card>,
    library_loaded: bool,
    lib_filter: Option<&'static str>,
    lib_query: String,
    lib_search_open: bool,
    queue: Vec<Track>,
    /// The queue panel shows Spotify's play history instead of what's next.
    recent_tab: bool,
    recent: Vec<Track>,
    /// Waiting for an answer: these songs are already in that playlist (playlist, asked, already there).
    dup_prompt: Option<(String, Vec<String>, Vec<String>)>,
    // The person's own CSS and JavaScript (see custom.rs).
    css_text: String,
    css_saved: String,
    js_text: String,
    js_saved: String,
    js_stamp: Option<SystemTime>,
    css_info: custom::CustomCss,
    custom_tab: u8,
    zoom_set: bool,
    script_menu: Vec<(String, String)>,
    script_buttons: Vec<(String, String)>,
    script_colors: BTreeMap<String, Color32>,
    script_log: Vec<(String, String)>,
    script_status: Option<Result<(), String>>,
    restyle: bool,
    custom_loaded: bool,
    /// Fonts for characters the theme's font lacks, loaded only when a title needs them.
    glyphs: glyphs::Fallbacks,
    ui_font_path: Option<PathBuf>,
    /// The song playing when the history was last read (it's read again after a song change).
    recent_for: Option<String>,
    pages: HashMap<String, PageData>,
    route: Route,
    back: Vec<Route>,
    fwd: Vec<Route>,
    search_q: String,
    search_sent: String,
    search_edit: Instant,
    search_res: Option<Result<SearchResult, String>>,
    focus_search: bool,
    images: Images,
    notice: Option<(String, Instant)>,
    right_mode: RightMode,
    seek_drag: Option<f32>,
    vol_drag: Option<(f32, Instant)>,
    selected: Option<String>,
    cli_out: Arc<Mutex<Option<String>>>,
    cli_busy: Arc<AtomicBool>,
    confirm_apply: Option<String>,
    pub screenshot: Option<Screenshot>,
    frame: u64,
    started: Instant,
    launched_spotify: bool,
    /// The apply after an update asks Spicetify not to start Spotify; Tonebox starts it hidden once
    /// that apply is done.
    start_after_apply: bool,
    /// Tonebox started the engine itself (so it also closes it).
    engine_owned: bool,
    /// Keep hiding Spotify's windows until then (they appear a moment after it starts).
    hide_until: Option<Instant>,
    last_hide: Instant,
    restart_at: Option<Instant>,
    /// The next restart opens Spotify where it can be seen (the person asked to see it).
    restart_visible: bool,
    last_launch: Option<Instant>,
    lean_at: Option<Instant>,
    lean_round: u32,
    cache_dirty: bool,
    live_state: bool,
    cache_at: Instant,
    /// When the start-up animation began to fade out.
    splash_out: Option<Instant>,
    engine_shown: bool,
    /// What Cmd::KeepMinimized last told the bridge.
    keep_min_sent: bool,
    /// The progress bar's width (points), for how often it needs redrawing.
    bar_width: f32,
    /// The Tonebox logo, for the start-up screen.
    logo: Option<egui::TextureHandle>,
    /// (engine processes, engine MB, Tonebox MB), refreshed every few seconds.
    mem: (usize, f32, f32),
    mem_at: Instant,
    installing: Arc<AtomicBool>,
    install_msg: Arc<Mutex<Option<String>>>,
    /// What this computer has for the player: Spotify, Spicetify, its patch, the Marketplace.
    player: Player,
    player_at: Instant,
    /// Which of the player setup's steps runs now.
    install_step: Arc<Mutex<Option<usize>>>,
    /// Why the last player setup stopped, until it is tried again.
    install_error: Arc<Mutex<Option<String>>>,
    port: u16,
    update_check: Option<Arc<Mutex<Option<updater::CheckResult>>>>,
    update_available: Option<updater::ReleaseInfo>,
    update_status: String,
    update_dialog_open: bool,
    update_download: Option<Arc<Mutex<updater::DownloadProgress>>>,
    update_setup_launched: bool,
    /// The built-in log reporter: the one Logs button in the window (see report_ui.rs).
    report: crate::report_ui::ReportState,
    /// What Spotify last said about the lyrics of the song that plays, if anything was asked.
    lyrics: Option<Result<crate::lyrics::Lyrics, String>>,
    /// The song that answer belongs to, so a new song asks again.
    lyrics_for: String,
    /// The glide of the page in the main window, and of the one in its own window.
    lyrics_main: LyricsScroll,
    lyrics_pop: LyricsScroll,
    /// The system asks for less motion: no gliding and no breathing glow.
    less_motion: bool,
    less_motion_at: Instant,
    /// When the window's size and spot were last written down (see lyrics_window).
    lyrics_saved_at: Instant,
    /// When the lyrics were last asked for, so a slow engine is asked at most once a second.
    lyrics_asked_at: Instant,
    /// Word moments from a free lyrics service, for the lines Spotify only times per line.
    /// The fetch runs off the drawing thread: a slow service never stalls a frame.
    word_out: std::sync::mpsc::Sender<(crate::wordlyrics::Request, Vec<crate::lyrics::Line>)>,
    word_back: std::sync::mpsc::Receiver<(String, Option<crate::wordlyrics::WordTimes>)>,
    /// The track whose word moments were already asked for.
    word_asked: String,
    /// The word moments found for the current track, kept so a repeated lyrics answer (Spotify's
    /// answer is read again on a page change) still gets them.
    word_times: Option<(String, crate::wordlyrics::WordTimes)>,
    /// The lyrics window (a second window of the same app) is open.
    lyrics_popout: bool,
    /// Where that window stood: x, y, width, height.
    lyrics_win: [f32; 4],
    /// The bridge was told to read the player's position often.
    lyrics_watch: bool,
    /// The device list above the player bar's device button, while it is open.
    devices_open: bool,
    devices: Option<Result<Devices, String>>,
    /// When the list was last asked for, so it can be refreshed every five seconds.
    devices_at: Instant,
    /// The device a transfer is on its way to (id and name), until Spotify answers.
    devices_busy: Option<(String, String)>,
    /// Spotify's answer to the last transfer, or why the list could not be read.
    devices_msg: Option<(String, bool)>,
    /// Where the device button is, so the panel can sit above it.
    devices_btn: Option<Rect>,
    /// The download links the Marketplace remembers, read from Spotify's own page.
    mp_urls: Arc<Mutex<Option<BTreeMap<String, String>>>>,
    /// Whether that list was asked for since the last change.
    mp_asked: bool,
    /// Installing or removing an extension takes a moment; its button says so.
    ext_busy: Arc<AtomicBool>,
    /// (extension, result) of the last download, for the page to pick up.
    ext_done: Arc<Mutex<Option<(String, Result<(), String>)>>>,
    /// Which extension waits for a second click before its file is deleted.
    ext_confirm_remove: Option<String>,
}

impl TonApp {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>, booted: bool) -> Self {
        let setup = SpicetifySetup::load();
        // A settings file that is already there means the person had Tonebox before this run.
        let had_settings = settings_path().is_file();
        let settings: Settings = std::fs::read_to_string(settings_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let ctx = cc.egui_ctx.clone();
        let port = bridge::port_from_flags(&setup.launch_flags);
        let bridge = Bridge::start(port, move || ctx.request_repaint());
        // One worker for word moments: it waits for a track, asks the services, and hands back
        // the moments already lined up with Spotify's lines.
        let (word_out, word_in) = std::sync::mpsc::channel::<(crate::wordlyrics::Request, Vec<crate::lyrics::Line>)>();
        let (word_tx, word_back) = std::sync::mpsc::channel::<(String, Option<crate::wordlyrics::WordTimes>)>();
        std::thread::spawn(move || {
            while let Ok((req, spot)) = word_in.recv() {
                let done = crate::wordlyrics::resolve(&req, &spot);
                if word_tx.send((req.id, done)).is_err() {
                    break;
                }
            }
        });
        let mut app = TonApp {
            pal: Palette::default_dark(),
            theme_stamp: None,
            theme_checked: Instant::now(),
            setup,
            settings,
            bridge,
            conn: Conn::Searching,
            info: None,
            state: PlayerState::default(),
            state_at: Instant::now(),
            have_state: false,
            library: vec![],
            library_loaded: false,
            lib_filter: None,
            lib_query: String::new(),
            lib_search_open: false,
            queue: vec![],
            recent_tab: false,
            recent: vec![],
            dup_prompt: None,
            css_text: String::new(),
            css_saved: String::new(),
            js_text: String::new(),
            js_saved: String::new(),
            js_stamp: None,
            css_info: custom::CustomCss::default(),
            custom_tab: 0,
            zoom_set: false,
            script_menu: vec![],
            script_buttons: vec![],
            script_colors: BTreeMap::new(),
            script_log: vec![],
            script_status: None,
            restyle: false,
            custom_loaded: false,
            glyphs: glyphs::Fallbacks::default(),
            ui_font_path: None,
            recent_for: None,
            pages: HashMap::new(),
            route: Route::Home,
            back: vec![],
            fwd: vec![],
            search_q: String::new(),
            search_sent: String::new(),
            search_edit: Instant::now(),
            search_res: None,
            focus_search: false,
            images: Images::new(cc.egui_ctx.clone()),
            notice: None,
            right_mode: RightMode::NowPlaying,
            seek_drag: None,
            vol_drag: None,
            selected: None,
            cli_out: Arc::new(Mutex::new(None)),
            cli_busy: Arc::new(AtomicBool::new(false)),
            confirm_apply: None,
            screenshot: screenshot.map(|path| Screenshot { path, requested: false, done: Arc::new(AtomicBool::new(false)) }),
            frame: 0,
            started: Instant::now(),
            launched_spotify: false,
            start_after_apply: false,
            engine_owned: false,
            hide_until: None,
            last_hide: Instant::now(),
            restart_at: None,
            restart_visible: false,
            last_launch: None,
            lean_at: None,
            lean_round: 0,
            cache_dirty: false,
            live_state: false,
            cache_at: Instant::now(),
            splash_out: None,
            engine_shown: false,
            keep_min_sent: false,
            bar_width: 500.0,
            logo: None,
            mem: (0, 0.0, 0.0),
            mem_at: Instant::now() - Duration::from_secs(60),
            installing: Arc::new(AtomicBool::new(false)),
            install_msg: Arc::new(Mutex::new(None)),
            player: Player::detect(),
            player_at: Instant::now(),
            install_step: Arc::new(Mutex::new(None)),
            install_error: Arc::new(Mutex::new(None)),
            port,
            update_check: None,
            update_available: None,
            update_status: format!("Tonebox v{}", updater::CURRENT_VERSION),
            update_dialog_open: false,
            update_download: None,
            update_setup_launched: false,
            report: crate::report_ui::ReportState::new(),
            lyrics: None,
            lyrics_for: String::new(),
            lyrics_main: LyricsScroll::new(),
            lyrics_pop: LyricsScroll::new(),
            less_motion: system_wants_less_motion(),
            less_motion_at: Instant::now(),
            lyrics_saved_at: Instant::now(),
            lyrics_asked_at: Instant::now() - Duration::from_secs(5),
            word_out,
            word_back,
            word_asked: String::new(),
            word_times: None,
            lyrics_popout: false,
            lyrics_win: [0.0, 0.0, 520.0, 720.0],
            lyrics_watch: false,
            devices_open: false,
            devices: None,
            devices_at: Instant::now() - Duration::from_secs(60),
            devices_busy: None,
            devices_msg: None,
            devices_btn: None,
            mp_urls: Arc::new(Mutex::new(None)),
            mp_asked: false,
            ext_busy: Arc::new(AtomicBool::new(false)),
            ext_done: Arc::new(Mutex::new(None)),
            ext_confirm_remove: None,
        };
        // The lyrics window comes back, at the size and spot it had, if it was open at the last
        // close. A --screenshot run opens one window only.
        app.lyrics_popout = app.settings.lyrics_window && app.screenshot.is_none();
        app.lyrics_win = app.settings.lyrics_window_rect;
        if booted {
            app.engine_owned = true;
            app.launched_spotify = true;
            app.last_launch = Some(Instant::now());
            if app.settings.hide_engine {
                app.hide_until = Some(Instant::now() + Duration::from_secs(25));
            }
        }
        app.logo = logo_rgba().map(|i| {
            let img = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw());
            cc.egui_ctx.load_texture("tonebox-logo", img, egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR })
        });
        if app.screenshot.is_none() {
            engine::start_watchdog();
        }
        // Also in a --screenshot run, so the update window can be photographed.
        // A start asks GitHub at most once per six hours: GitHub's pages allow that, and a person
        // who opens Tonebox often then never waits or meets a limit.
        if app.settings.auto_check_updates {
            let now = updater::now_unix();
            if updater::due_for_a_check(app.settings.update_checked_at, now) {
                app.update_status = "Checking GitHub for updates…".into();
                app.update_check = Some(updater::spawn_check(cc.egui_ctx.clone(), false));
            } else {
                let ago = updater::how_long_ago(now.saturating_sub(app.settings.update_checked_at));
                let found = if app.settings.update_last_result.is_empty() {
                    "nothing".to_string()
                } else {
                    app.settings.update_last_result.clone()
                };
                crate::logger::info(&format!(
                    "update check: not due, last one {ago} (found {found}); this start asks nothing"
                ));
                app.update_status = format!("Last checked {ago}");
            }
        }
        // Last session: draw it straight away; the engine's live data replaces it.
        if let Some(c) = std::fs::read_to_string(cache_path()).ok().and_then(|t| serde_json::from_str::<SessionCache>(&t).ok()) {
            if !c.library.is_empty() {
                app.library = c.library;
                app.library_loaded = true;
            }
            app.info = c.info;
            if let Some(mut s) = c.state {
                s.playing = false;
                app.state = s;
                app.have_state = true;
            }
            app.queue = c.queue;
        }
        // Optional start page: --open <spotify uri> or --page spicetify|search|customize|report|lyrics.
        let args: Vec<String> = std::env::args().collect();
        if let Some(u) = args.iter().position(|a| a == "--open").and_then(|i| args.get(i + 1)) {
            app.route = Route::Open(u.clone());
            app.pages.insert(u.clone(), PageData::Loading);
            app.bridge.send(Cmd::Open(u.clone()));
        }
        match args.iter().position(|a| a == "--page").and_then(|i| args.get(i + 1)).map(String::as_str) {
            Some("spicetify") => app.route = Route::Spicetify,
            Some("extensions") => app.route = Route::Extensions,
            Some("search") => app.route = Route::Search,
            Some("customize") => app.route = Route::Customize,
            Some("report") | Some("logs") => app.route = Route::Report,
            Some("lyrics") => app.route = Route::Lyrics,
            _ => {}
        }
        // Tonebox updated itself: apply Spicetify again by ourselves, so Spotify matches it at once.
        let before = app.settings.last_version.clone();
        if before != updater::CURRENT_VERSION {
            app.settings.last_version = updater::CURRENT_VERSION.to_string();
            app.save_settings();
            // An empty version with a settings file means an older Tonebox ran: that is an update too.
            if !before.is_empty() || had_settings {
                crate::logger::info(&format!("Tonebox updated {} -> {}", if before.is_empty() { "an earlier version" } else { &before }, updater::CURRENT_VERSION));
                if app.setup.found && app.setup.cli.is_some() {
                    app.apply_after_update();
                }
            }
        }
        app.apply_theme(&cc.egui_ctx);
        app
    }

    fn save_cache(&self) {
        let c = SessionCache {
            info: self.info.clone(),
            library: self.library.clone(),
            state: self.have_state.then(|| self.state.clone()),
            queue: self.queue.iter().take(20).cloned().collect(),
        };
        let p = cache_path();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, serde_json::to_string(&c).unwrap_or_default());
    }

    fn save_settings(&self) {
        let p = settings_path();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, serde_json::to_string_pretty(&self.settings).unwrap_or_default());
    }

    fn active_theme(&self) -> (String, String) {
        if self.settings.follow_spicetify || self.settings.theme.is_empty() {
            (self.setup.current_theme.clone(), self.setup.color_scheme.clone())
        } else {
            (self.settings.theme.clone(), self.settings.scheme.clone())
        }
    }

    fn theme_files_stamp(&self) -> Option<SystemTime> {
        let (t, _) = self.active_theme();
        let Some(theme) = self.setup.theme(&t) else { return custom::stamp(&custom::css_path()) };
        let a = std::fs::metadata(theme.dir.join("color.ini")).and_then(|m| m.modified()).ok();
        let b = std::fs::metadata(theme.dir.join("user.css")).and_then(|m| m.modified()).ok();
        let c = std::fs::metadata(&self.setup.config_path).and_then(|m| m.modified()).ok();
        let d = custom::stamp(&custom::css_path());
        [a, b, c, d].into_iter().flatten().max()
    }

    /// Colours and fonts from the chosen Spicetify theme.
    fn apply_theme(&mut self, ctx: &egui::Context) {
        let (t, s) = self.active_theme();
        self.pal = self.setup.palette(&t, &s);
        self.theme_stamp = self.theme_files_stamp();
        let theme = self.setup.theme(&t).cloned().unwrap_or_default();
        // The person's own CSS goes over the theme, and their script's colours over that.
        if let Ok(text) = std::fs::read_to_string(custom::css_path()) {
            if self.css_text == self.css_saved {
                self.css_text = text.clone();
            }
            self.css_saved = text;
        }
        self.css_info = if self.settings.custom_css && custom::css_path().exists() { custom::parse_css(&self.css_saved) } else { custom::CustomCss::default() };
        for (k, c) in self.css_info.colors.iter().chain(self.script_colors.iter()) {
            self.pal.colors.insert(k.clone(), *c);
        }
        let mut theme = theme;
        if let Some(f) = self.css_info.font.clone() {
            theme.fonts.insert(0, f);
        }
        if let Some(f) = self.css_info.mono_font.clone() {
            theme.mono_fonts.insert(0, f);
        }
        match self.css_info.zoom {
            Some(z) => {
                ctx.set_zoom_factor(z);
                self.zoom_set = true;
            }
            None if self.zoom_set => {
                ctx.set_zoom_factor(1.0);
                self.zoom_set = false;
            }
            None => {}
        }

        let mut fonts = egui::FontDefinitions::default();
        let mut load = |key: &str, file: Option<PathBuf>| -> bool {
            if let Some(bytes) = file.and_then(|f| glyphs::shared_font(&f)) {
                fonts.font_data.insert(key.to_string(), Arc::new(egui::FontData::from_static(bytes)));
                true
            } else {
                false
            }
        };
        let ui_font = theme.fonts.iter().find_map(|f| font_file(f)).or_else(|| font_file("Segoe UI"));
        let has_ui = load("theme-ui", ui_font.clone());
        let bold_file = ui_font.as_ref().and_then(|f| {
            let name = f.file_name()?.to_string_lossy().to_lowercase();
            if name == "segoeui.ttf" { Some(f.with_file_name("segoeuib.ttf")) } else { Some(f.clone()) }
        });
        let has_bold = load("theme-bold", bold_file);
        let mono_font = theme.mono_fonts.iter().find_map(|f| font_file(f)).or_else(|| font_file("Consolas"));
        let has_mono = load("theme-mono", mono_font);
        if has_ui {
            fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "theme-ui".into());
        }
        if has_mono {
            fonts.families.entry(egui::FontFamily::Monospace).or_default().insert(0, "theme-mono".into());
        }
        // Fallbacks for other scripts go last, so the theme's font is used wherever it can be.
        self.ui_font_path = ui_font.clone();
        for (i, (path, index)) in self.glyphs.extras.iter().enumerate() {
            if let Some(bytes) = glyphs::shared_font(path) {
                let key = format!("fallback-{i}");
                let mut data = egui::FontData::from_static(bytes);
                data.index = *index;
                fonts.font_data.insert(key.clone(), Arc::new(data));
                for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                    fonts.families.entry(fam).or_default().push(key.clone());
                }
            }
        }
        let mut bold_list = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
        if has_bold {
            bold_list.insert(0, "theme-bold".into());
        }
        fonts.families.insert(egui::FontFamily::Name("bold".into()), bold_list);
        ctx.set_fonts(fonts);

        let p = &self.pal;
        let mut v = egui::Visuals::dark();
        v.panel_fill = p.get("main");
        v.window_fill = p.get("card");
        v.extreme_bg_color = p.get("main-elevated");
        v.override_text_color = Some(p.get("text"));
        v.selection.bg_fill = with_alpha(p.get("accent"), 0.45);
        v.selection.stroke = Stroke::new(1.0, p.get("accent"));
        v.hyperlink_color = p.get("accent");
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.get("border-inactive"));
        v.widgets.inactive.weak_bg_fill = p.get("main-elevated");
        v.widgets.hovered.weak_bg_fill = p.get("highlight-elevated");
        v.widgets.active.weak_bg_fill = p.get("highlight-elevated");
        v.window_stroke = Stroke::new(1.0, p.get("border-inactive"));
        // Smooth text like Spotify's: no snapping of glyph outlines to the pixel grid (that made it
        // look hard and pixelated) and a softer coverage curve.
        v.text_options.font_hinting = false;
        v.text_options.subpixel_binning = true;
        v.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Gamma(TEXT_GAMMA);
        v.popup_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: with_alpha(p.get("shadow"), 0.6) };
        ctx.set_visuals(v);
    }

    fn notify(&mut self, s: impl Into<String>) {
        let s = s.into();
        crate::logger::info(&format!("notice: {s}"));
        self.notice = Some((s, Instant::now()));
    }

    fn go(&mut self, r: Route) {
        if self.route != r {
            self.back.push(std::mem::replace(&mut self.route, r.clone()));
            self.fwd.clear();
        }
        if let Route::Open(uri) = &r {
            if !matches!(self.pages.get(uri), Some(PageData::Ready(_))) {
                self.pages.insert(uri.clone(), PageData::Loading);
                self.bridge.send(Cmd::Open(uri.clone()));
            }
        }
        if r == Route::Search {
            self.focus_search = true;
        }
    }

    fn control(&mut self, name: &'static str, arg: serde_json::Value) {
        self.bridge.send(Cmd::Control(name, arg));
    }

    /// Change the library or a playlist; `done` is shown when Spotify accepted it, and the
    /// sidebar plus the pages in `reload` are read again so they show the change.
    fn edit(&mut self, op: &'static str, arg: serde_json::Value, done: impl Into<String>, reload: &[&str]) {
        let reload: Vec<String> = reload.iter().filter(|u| self.pages.contains_key(**u)).map(|u| u.to_string()).collect();
        self.bridge.send(Cmd::Edit { op, arg, done: done.into(), reload });
    }

    /// Playlists songs can be added to (your own and collaborative ones), as the sidebar lists them.
    fn editable_playlists(&self) -> Vec<Card> {
        self.library.iter().filter(|c| c.kind == "playlist" && c.edit).cloned().collect()
    }

    /// Whether a song is in Liked Songs, when that list has been read (None until then).
    fn is_liked(&mut self, uri: &str) -> Option<bool> {
        match self.pages.get(LIKED) {
            Some(PageData::Ready(c)) => Some(c.tracks.iter().any(|t| t.uri == uri)),
            Some(_) => None,
            None => {
                // Read it once in the background so the menu can say Save or Remove next time.
                self.pages.insert(LIKED.into(), PageData::Loading);
                self.bridge.send(Cmd::Open(LIKED.into()));
                None
            }
        }
    }

    fn add_to_playlist(&mut self, playlist: &Card, uris: Vec<String>) {
        self.add_songs(&playlist.uri, &playlist.name, uris, true);
    }

    /// Adds songs to a playlist; with `check`, Spotify is asked first whether any are already in
    /// it, and if so Tonebox asks before adding them twice.
    fn add_songs(&mut self, playlist: &str, name: &str, uris: Vec<String>, check: bool) {
        if uris.is_empty() {
            return;
        }
        let n = uris.len();
        let what = if n == 1 { "song".to_string() } else { format!("{n} songs") };
        self.edit("addTo", json!({"playlist": playlist, "uris": uris, "check": check}), format!("Added {what} to {name}"), &[playlist]);
    }

    fn playlist_name(&self, uri: &str) -> String {
        self.library.iter().find(|c| c.uri == uri).map(|c| c.name.clone()).unwrap_or_else(|| "this playlist".into())
    }

    /// Spotify's "already added" question: add the songs anyway, only the new ones, or none.
    fn dup_dialog(&mut self, ctx: &egui::Context) {
        let Some((playlist, uris, dups)) = self.dup_prompt.clone() else { return };
        let name = self.playlist_name(&playlist);
        let all = dups.len() >= uris.len();
        let fresh: Vec<String> = uris.iter().filter(|u| !dups.contains(u)).cloned().collect();
        let mut choice: Option<Vec<String>> = None;
        let mut close = false;
        let text = self.c("text");
        let sub = self.c("subtext");
        let card = self.c("main-elevated");
        let accent = self.c("button");
        let modal = egui::Modal::new(egui::Id::unique("tonebox-dup"))
            .frame(Frame::new().fill(card).corner_radius(8).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(egui::RichText::new(if all { "Already added" } else { "Some already added" }).font(bold(20.0)).color(text));
                ui.add_space(8.0);
                let line = if all {
                    if uris.len() == 1 { format!("This song is already in your playlist \"{name}\".") } else { format!("These songs are already in your playlist \"{name}\".") }
                } else {
                    format!("{} of these {} songs are already in your playlist \"{name}\".", dups.len(), uris.len())
                };
                ui.label(egui::RichText::new(line).font(regular(14.0)).color(sub));
                ui.add_space(20.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let main = egui::Button::new(egui::RichText::new(if all { "Add anyway" } else { "Add all" }).font(bold(14.0)).color(on(accent))).fill(accent).corner_radius(16).min_size(vec2(0.0, 32.0));
                    if ui.add(main).clicked() {
                        choice = Some(uris.clone());
                    }
                    let second = if all { "Don't add" } else { "Add new ones" };
                    if ui.add(egui::Button::new(egui::RichText::new(second).font(bold(14.0)).color(text)).frame(false).min_size(vec2(0.0, 32.0))).clicked() {
                        if all { close = true } else { choice = Some(fresh.clone()) }
                    }
                });
            });
        if let Some(list) = choice {
            self.add_songs(&playlist, &name, list, false);
            close = true;
        }
        if close || modal.should_close() {
            self.dup_prompt = None;
        }
    }

    /// The "Add to playlist" submenu shared by song rows and the now-playing bar.
    fn add_to_playlist_menu(&mut self, ui: &mut Ui, uri: &str, name: &str) {
        ui.menu_button("Add to playlist", |ui| {
            ui.set_min_width(200.0);
            if ui.button("New playlist").clicked() {
                self.edit("newPlaylist", json!({"name": name, "uris": [uri]}), format!("Created playlist {name}"), &[]);
                ui.close();
            }
            ui.separator();
            let lists = self.editable_playlists();
            if lists.is_empty() {
                ui.label(egui::RichText::new("No playlists you can add to").color(self.c("subtext")));
            }
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for pl in lists {
                    if ui.button(&pl.name).clicked() {
                        self.add_to_playlist(&pl, vec![uri.to_string()]);
                        ui.close();
                    }
                }
            });
        });
    }

    /// Save to or remove from Liked Songs, worded by what Spotify says it is now.
    fn liked_menu_item(&mut self, ui: &mut Ui, uri: &str) {
        if self.is_liked(uri) == Some(true) {
            if ui.button("Remove from your Liked Songs").clicked() {
                self.edit("libRemove", json!(uri), "Removed from Liked Songs", &[LIKED]);
                ui.close();
            }
        } else if ui.button("Save to your Liked Songs").clicked() {
            self.edit("libAdd", json!(uri), "Added to Liked Songs", &[LIKED]);
            ui.close();
        }
    }

    fn play(&mut self, ctx: &str, t: Option<&Track>) {
        let (uri, uid, idx) = t.map(|t| (t.uri.clone(), t.uid.clone(), t.idx)).unwrap_or_default();
        let ctx = if ctx.is_empty() { uri.clone() } else { ctx.to_string() };
        self.bridge.send(Cmd::Play { ctx, uri, uid, idx: if t.is_some() { idx } else { -1 } });
    }

    /// When the playing song's clock or progress bar next visibly changes: at the next whole
    /// second, or when the bar has moved two screen pixels, whichever comes first (at least
    /// PLAYBACK_REPAINT_MIN_MS apart). A three-minute song on a 700-point bar redraws about every
    /// 260 ms; a long podcast once a second instead of four times.
    fn playback_repaint_in(&self, ctx: &egui::Context) -> Duration {
        let pos = self.progress_ms();
        let to_next_second = 1000.0 - pos.rem_euclid(1000.0) + 5.0;
        let px = (self.bar_width as f64 * ctx.pixels_per_point() as f64).max(1.0);
        let two_px = if self.state.dur > 0.0 { self.state.dur / px * 2.0 } else { 1000.0 };
        Duration::from_millis(to_next_second.min(two_px).clamp(PLAYBACK_REPAINT_MIN_MS, 1000.0) as u64)
    }

    fn progress_ms(&self) -> f64 {
        let mut p = self.state.pos;
        if self.state.playing && !self.state.buffering {
            p += self.state_at.elapsed().as_secs_f64() * 1000.0;
        }
        p.min(self.state.dur.max(0.0))
    }

    fn poll_updates(&mut self) {
        let check_res = self
            .update_check
            .as_ref()
            .and_then(|slot| slot.lock().ok().and_then(|mut g| g.take()));
        if let Some(res) = check_res {
            self.update_check = None;
            let mut found = String::new();
            match res.outcome {
                updater::CheckOutcome::UpdateAvailable(rel) => {
                    found = format!("v{} is newer", rel.version);
                    self.update_status = format!("Update v{} available on GitHub", rel.version);
                    let skipped = self.settings.skipped_version == rel.version;
                    if res.manual || !skipped {
                        self.update_dialog_open = true;
                    }
                    self.update_available = Some(rel);
                }
                updater::CheckOutcome::UpToDate { latest } => {
                    found = format!("up to date, v{latest} is the newest");
                    self.update_status = format!("Up to date (v{} · latest v{})", updater::CURRENT_VERSION, latest);
                    if res.manual {
                        self.notice = Some((format!("Tonebox v{} is up to date", updater::CURRENT_VERSION), Instant::now()));
                    }
                }
                updater::CheckOutcome::Error(reason) => {
                    // Never a limit or a status code to the person: only that it did not work.
                    found = "could not check".to_string();
                    self.update_status = "Could not check for updates.".to_string();
                    crate::logger::info(&format!("update check: failed, {reason}"));
                    if res.manual {
                        self.notice = Some(("Could not check for updates. Try again later.".into(), Instant::now()));
                    }
                }
            }
            self.settings.update_checked_at = updater::now_unix();
            self.settings.update_last_result = found;
            self.save_settings();
        }
        let dl_snap = self.update_download.as_ref().and_then(|s| s.lock().ok().map(|g| g.clone()));
        if let Some(dl) = dl_snap {
            if dl.finished && dl.succeeded && !self.update_setup_launched {
                self.update_setup_launched = true;
                if let Some(path) = dl.file_path {
                    match updater::launch_installer(&path) {
                        Ok(()) => {
                            self.update_dialog_open = false;
                            self.notice = Some(("Tonebox Setup started — follow the installer to finish updating.".into(), Instant::now()));
                        }
                        Err(err) => {
                            self.update_download = None;
                            self.update_setup_launched = false;
                            self.notice = Some((err, Instant::now()));
                        }
                    }
                }
            } else if dl.finished && !dl.succeeded {
                self.update_download = None;
                self.update_setup_launched = false;
                if let Some(err) = dl.error {
                    self.notice = Some((err, Instant::now()));
                }
            }
        }
    }

    fn update_dialog(&mut self, ctx: &egui::Context) {
        if !self.update_dialog_open {
            return;
        }
        let Some(rel) = self.update_available.clone() else {
            self.update_dialog_open = false;
            return;
        };
        let dl = self.update_download.as_ref().and_then(|s| s.lock().ok().map(|g| g.clone()));
        let text = self.c("text");
        let sub = self.c("subtext");
        let card = self.c("main-elevated");
        let accent = self.c("button");
        let mut close = false;
        let mut start_dl = false;
        let mut skip_ver = false;
        let mut cancel_dl = false;
        let modal = egui::Modal::new(egui::Id::unique("tonebox-update"))
            .frame(Frame::new().fill(card).corner_radius(8).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(egui::RichText::new(&rel.title).font(bold(20.0)).color(text));
                ui.add_space(4.0);
                let meta = if rel.published_at.is_empty() {
                    format!("Installed v{}  ·  newest v{}", updater::CURRENT_VERSION, rel.version)
                } else {
                    format!("Installed v{}  ·  newest v{}  ·  {}", updater::CURRENT_VERSION, rel.version, rel.published_at)
                };
                ui.label(egui::RichText::new(meta).font(regular(13.0)).color(sub));
                ui.add_space(12.0);
                if !rel.changelog.is_empty() {
                    egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&rel.changelog).font(regular(13.0)).color(text)).wrap());
                    });
                    ui.add_space(12.0);
                } else {
                    ui.add(egui::Label::new(egui::RichText::new("The notes for this release are on the GitHub page.").font(regular(13.0)).color(sub)).wrap());
                    ui.add_space(12.0);
                }
                if let Some(ref d) = dl {
                    ui.label(egui::RichText::new(&d.phase).font(regular(13.0)).color(text));
                    ui.add_space(6.0);
                    ui.add(egui::ProgressBar::new(d.frac()).show_percentage());
                    ui.add_space(14.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if d.running && ui.button("Cancel").clicked() {
                            cancel_dl = true;
                        }
                    });
                } else {
                    ui.add(egui::Label::new(egui::RichText::new("Downloads Tonebox Setup from GitHub, verifies its SHA-256 checksum, and runs the installer.").font(regular(12.0)).color(sub)).wrap());
                    ui.add_space(16.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        #[cfg(target_os = "windows")]
                        {
                            let can_dl = rel.installer_url.is_some();
                            let main = egui::Button::new(egui::RichText::new("Download & Run Setup").font(bold(14.0)).color(on(accent))).fill(accent).corner_radius(16).min_size(vec2(0.0, 32.0));
                            if ui.add_enabled(can_dl, main).clicked() {
                                start_dl = true;
                            }
                        }
                        if ui.button("Later").clicked() {
                            close = true;
                        }
                        if ui.button("Skip version").clicked() {
                            skip_ver = true;
                        }
                        if ui.button("GitHub").clicked() {
                            updater::open_url(&rel.html_url);
                        }
                    });
                }
            });
        if modal.should_close() && dl.as_ref().is_none_or(|d| !d.running) {
            close = true;
        }
        if cancel_dl {
            if let Some(slot) = &self.update_download {
                if let Ok(mut g) = slot.lock() {
                    g.cancelled = true;
                }
            }
        }
        if start_dl {
            self.update_setup_launched = false;
            self.update_download = Some(updater::spawn_download_and_verify(ctx.clone(), rel.clone()));
        }
        if skip_ver {
            self.settings.skipped_version = rel.version;
            self.save_settings();
            self.update_dialog_open = false;
        } else if close {
            self.update_dialog_open = false;
        }
    }

    /// Hands the text an event will show to the fallback fonts, so other scripts get a font.
    fn see_text(&mut self, e: &Evt) {
        let g = &mut self.glyphs;
        let track = |g: &mut glyphs::Fallbacks, t: &Track| {
            g.see(&t.name);
            g.see(&t.album.name);
            for a in &t.artists {
                g.see(&a.name);
            }
        };
        match e {
            Evt::State(s) => {
                g.see(&s.name);
                g.see(&s.album.name);
                for a in &s.artists {
                    g.see(&a.name);
                }
            }
            Evt::Library(l) => {
                for c in l {
                    g.see(&c.name);
                    g.see(&c.sub);
                }
            }
            Evt::Page(_, Ok(c)) => {
                g.see(&c.name);
                g.see(&c.desc);
                g.see(&c.owner);
                for t in &c.tracks {
                    track(g, t);
                }
                for r in &c.related {
                    g.see(&r.name);
                    g.see(&r.sub);
                }
            }
            Evt::Search(_, Ok(r)) => {
                for t in &r.tracks {
                    track(g, t);
                }
                for c in &r.cards {
                    g.see(&c.name);
                    g.see(&c.sub);
                }
            }
            Evt::Queue(q) | Evt::Recent(q) => {
                for t in q {
                    track(g, t);
                }
            }
            Evt::Info(i) => g.see(&i.user),
            Evt::Notice(n) => g.see(n),
            _ => {}
        }
    }

    fn pump(&mut self, ctx: &egui::Context) {
        // The system setting for less animation can change while Tonebox runs.
        if self.less_motion_at.elapsed() >= Duration::from_secs(5) {
            self.less_motion_at = Instant::now();
            self.less_motion = system_wants_less_motion();
        }
        self.poll_updates();
        while let Ok(e) = self.bridge.rx.try_recv() {
            self.see_text(&e);
            match e {
                Evt::Conn(c) => {
                    trace(&format!("engine {c:?}"));
                    if self.screenshot.is_none() {
                        if c == Conn::Connected && self.settings.hide_engine {
                            self.hide_until = Some(Instant::now() + Duration::from_secs(12));
                            self.engine_shown = false;
                        }
                        if c == Conn::Connected && self.settings.lean_engine {
                            self.lean_round = 0;
                            self.lean_at = Some(Instant::now() + Duration::from_secs(3));
                        }
                    }
                    self.conn = c;
                }
                Evt::Info(i) => {
                    self.info = Some(i);
                    self.cache_dirty = true;
                }
                Evt::State(s) => {
                    if !self.live_state {
                        self.live_state = true;
                        trace("player ready");
                    }
                    if s.uri != self.state.uri && self.settings.lean_engine {
                        engine::trim_after_track_change();
                    }
                    self.state = s;
                    self.state_at = Instant::now();
                    self.have_state = true;
                }
                Evt::Library(l) => {
                    trace("live library");
                    self.library = l;
                    self.library_loaded = true;
                    self.cache_dirty = true;
                }
                Evt::Page(uri, r) => {
                    if let Err(e) = &r {
                        crate::logger::error(&format!("page load failed ({uri}): {e}"));
                    }
                    self.pages.insert(uri, match r {
                        Ok(c) => PageData::Ready(c),
                        Err(e) => PageData::Failed(e),
                    });
                }
                Evt::Search(q, r) => {
                    if let Err(e) = &r {
                        crate::logger::error(&format!("search failed: {e}"));
                    }
                    if q == self.search_q.trim() {
                        self.search_res = Some(r);
                    }
                }
                Evt::Queue(q) => self.queue = q,
                Evt::Recent(r) => self.recent = r,
                Evt::AlreadyAdded(p, uris, dups) => self.dup_prompt = Some((p, uris, dups)),
                Evt::UserUi(v) => self.take_script_ui(v),
                Evt::ScriptRan(r) => {
                    if let Err(e) = &r {
                        crate::logger::error(&format!("custom script error: {e}"));
                        self.script_log.push(("error".into(), e.clone()));
                        self.notify("Your script stopped with an error (see Customize)");
                    }
                    self.script_status = Some(r);
                }
                Evt::Notice(n) => self.notify(n),
                Evt::Devices(r) => {
                    if let Err(e) = &r {
                        crate::logger::error(&format!("devices: {e}"));
                    } else if let Ok(d) = &r {
                        crate::logger::info(&format!("devices: {} found ({})", d.devices.len(), d.status));
                    }
                    self.devices = Some(r);
                    self.devices_at = Instant::now();
                }
                Evt::Transferred(r) => {
                    let name = self.devices_busy.take().map(|(_, n)| n).unwrap_or_default();
                    match r {
                        Ok(_) => {
                            crate::logger::info(&format!("devices: Spotify accepted the transfer to {name}"));
                            self.devices_msg = Some((format!("Verbonden met {name}."), true));
                        }
                        Err(e) => {
                            // Spotify's own words, not a generic "failed".
                            crate::logger::error(&format!("devices: transfer to {name} refused: {e}"));
                            self.devices_msg = Some((e, false));
                        }
                    }
                    self.devices_at = Instant::now() - Duration::from_secs(10);
                    self.bridge.send(Cmd::Devices);
                }
                Evt::Lyrics(r) => {
                    match &r {
                        Ok(l) if l.has_lines() => crate::logger::info(&format!("lyrics: {} lines for {}", l.lines.len(), l.name)),
                        Ok(l) => crate::logger::info(&format!("lyrics: none ({}) for {}", l.why, l.name)),
                        Err(e) => crate::logger::error(&format!("lyrics failed: {e}")),
                    }
                    self.lyrics = Some(r);
                    self.keep_word_times();
                    self.ask_word_times();
                }
            }
        }
        self.images.pump(ctx);
        // Word moments that came back: put them on the lines when the song still plays.
        while let Ok((id, w)) = self.word_back.try_recv() {
            let now = self.state.uri.rsplit(':').next().unwrap_or("").to_string();
            if now != id {
                continue;
            }
            let Some(w) = w else { continue };
            if let Some(Ok(l)) = self.lyrics.as_mut() {
                crate::wordlyrics::apply(l, &w);
                crate::logger::info(&format!("word times: on the page for {}", l.name));
            }
            self.word_times = Some((id, w));
        }
        let out = self.cli_out.lock().unwrap().take();
        if let Some(out) = out {
            self.notify(out);
            self.setup = SpicetifySetup::load();
            // After an update: the player was left closed on purpose; start it hidden.
            if std::mem::take(&mut self.start_after_apply) {
                if engine::spotify_running() {
                    // The last of Spotify is still closing: start it in a moment, the same way.
                    self.restart_visible = false;
                    self.restart_at = Some(Instant::now() + Duration::from_millis(1500));
                } else {
                    self.start_spotify(true);
                }
            }
            // Spicetify's own files may have changed with it: read the extension links again.
            self.mp_asked = false;
            self.apply_theme(ctx);
        }
        if !self.custom_loaded {
            self.custom_loaded = true;
            self.load_custom_js(true);
        }
        if self.glyphs.poll(self.ui_font_path.clone()) {
            self.restyle = true;
        }
        if self.glyphs.busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if std::mem::take(&mut self.restyle) {
            self.apply_theme(ctx);
        }
        // Theme hot reload: color.ini / user.css / config edits show up live.
        if self.theme_checked.elapsed() > Duration::from_millis(1500) {
            self.theme_checked = Instant::now();
            if custom::stamp(&custom::js_path()) != self.js_stamp {
                self.load_custom_js(false);
            }
            let stamp = self.theme_files_stamp();
            if stamp != self.theme_stamp {
                self.setup = SpicetifySetup::load();
                self.apply_theme(ctx);
            }
        }
        // Search as you type (after a short pause).
        let q = self.search_q.trim().to_string();
        if q != self.search_sent && self.search_edit.elapsed() > Duration::from_millis(300) {
            self.search_sent = q.clone();
            if q.is_empty() {
                self.search_res = None;
            } else if self.conn == Conn::Connected {
                self.bridge.send(Cmd::Search(q));
            }
        }
    }

    /// Reads custom.js (at start-up, or when another editor saved it) and runs it if it's on.
    fn load_custom_js(&mut self, first: bool) {
        self.js_stamp = custom::stamp(&custom::js_path());
        let text = std::fs::read_to_string(custom::js_path()).ok();
        let editing = self.js_text != self.js_saved;
        match text {
            Some(t) => {
                if !editing {
                    self.js_text = t.clone();
                }
                let changed = t != self.js_saved;
                self.js_saved = t;
                if self.settings.custom_js && (first || changed) {
                    self.start_script();
                }
            }
            None if first => {
                self.js_text = custom::JS_EXAMPLE.to_string();
                self.js_saved = self.js_text.clone();
            }
            None => {}
        }
        if first {
            custom::write_agents_guide();
        }
        if first && !custom::css_path().exists() {
            self.css_text = custom::CSS_EXAMPLE.to_string();
            self.css_saved = self.css_text.clone();
        }
    }

    fn start_script(&mut self) {
        let code = self.js_saved.trim().to_string();
        self.script_status = None;
        self.bridge.send(Cmd::UserScript(if code.is_empty() { None } else { Some(self.js_saved.clone()) }));
    }

    fn stop_script(&mut self) {
        self.bridge.send(Cmd::UserScript(None));
        self.script_status = None;
    }

    fn save_css(&mut self) {
        let _ = std::fs::create_dir_all(custom::dir());
        match std::fs::write(custom::css_path(), &self.css_text) {
            Ok(()) => {
                self.css_saved = self.css_text.clone();
                self.theme_stamp = None;
                self.restyle = true;
                self.notify("CSS saved and applied");
            }
            Err(e) => self.notify(format!("Couldn't save custom.css: {e}")),
        }
    }

    fn save_js(&mut self) {
        let _ = std::fs::create_dir_all(custom::dir());
        match std::fs::write(custom::js_path(), &self.js_text) {
            Ok(()) => {
                self.js_saved = self.js_text.clone();
                self.js_stamp = custom::stamp(&custom::js_path());
                if self.settings.custom_js {
                    self.script_log.push(("info".into(), "Saved; running it again".into()));
                    self.start_script();
                    self.notify("Script saved and running");
                } else {
                    self.notify("Script saved (switch it on to run it)");
                }
            }
            Err(e) => self.notify(format!("Couldn't save custom.js: {e}")),
        }
    }

    /// What the person's script asked of Tonebox.
    fn take_script_ui(&mut self, v: serde_json::Value) {
        let pairs = |x: &serde_json::Value| -> Vec<(String, String)> {
            x.as_array().map(|a| a.iter().map(|i| (i["id"].as_str().unwrap_or("").to_string(), i["label"].as_str().unwrap_or("").to_string())).collect()).unwrap_or_default()
        };
        self.script_menu = pairs(&v["menu"]);
        self.script_buttons = pairs(&v["buttons"]);
        let mut colors = BTreeMap::new();
        if let Some(m) = v["colors"].as_object() {
            for (k, c) in m {
                match c.as_str().and_then(custom::parse_color) {
                    Some(c) => {
                        colors.insert(k.clone(), c);
                    }
                    None => self.script_log.push(("warn".into(), format!("setColor({k}): not a colour Tonebox can read"))),
                }
            }
        }
        if colors != self.script_colors {
            self.script_colors = colors;
            self.restyle = true;
        }
        for n in v["notes"].as_array().into_iter().flatten() {
            if let Some(n) = n.as_str() {
                self.notify(n.to_string());
            }
        }
        for o in v["out"].as_array().into_iter().flatten() {
            self.script_log.push((o["kind"].as_str().unwrap_or("log").to_string(), o["text"].as_str().unwrap_or("").to_string()));
        }
        let over = self.script_log.len().saturating_sub(300);
        self.script_log.drain(..over);
    }

    /// The script's own song-menu items, under the song menu.
    fn script_menu_items(&mut self, ui: &mut Ui, uri: &str) {
        if self.script_menu.is_empty() {
            return;
        }
        ui.separator();
        for (id, label) in self.script_menu.clone() {
            if ui.button(label).clicked() {
                self.bridge.send(Cmd::UserAction(id, uri.to_string()));
                ui.close();
            }
        }
    }

    /// The page's selected song with its page (the selection is "uri#row").
    fn selected_track(&self) -> Option<(String, Track)> {
        let sel = self.selected.as_deref()?;
        let (uri, row) = sel.rsplit_once('#')?;
        let row: usize = row.parse().ok()?;
        let Route::Open(page) = &self.route else { return None };
        let Some(PageData::Ready(c)) = self.pages.get(page) else { return None };
        let t = c.tracks.get(row).filter(|t| t.uri == uri)?;
        Some((c.ctx.clone(), t.clone()))
    }

    fn move_selection(&mut self, by: i64) {
        let Route::Open(page) = &self.route else { return };
        let Some(PageData::Ready(c)) = self.pages.get(page) else { return };
        if c.tracks.is_empty() {
            return;
        }
        let cur = self.selected.as_deref().and_then(|s| s.rsplit_once('#')).and_then(|(_, r)| r.parse::<i64>().ok());
        let next = match cur { Some(r) => (r + by).clamp(0, c.tracks.len() as i64 - 1), None => 0 } as usize;
        self.selected = Some(format!("{}#{}", c.tracks[next].uri, next));
    }

    /// Delete: take the selected song out of this playlist (or out of Liked Songs).
    fn remove_selected(&mut self) {
        let Some((ctx_uri, t)) = self.selected_track() else { return };
        if ctx_uri == LIKED {
            self.edit("libRemove", json!(t.uri), "Removed from Liked Songs", &[LIKED]);
        } else if let Some(pl) = self.library.iter().find(|c| c.uri == ctx_uri && c.edit).cloned() {
            if t.uid.is_empty() {
                return;
            }
            self.edit("removeFrom", json!({"playlist": pl.uri, "uri": t.uri, "uid": t.uid}), format!("Removed from {}", pl.name), &[&pl.uri]);
        } else {
            self.notify("You can only remove songs from your own playlists");
            return;
        }
        self.selected = None;
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let input = ctx.input(|i| i.clone());
        let pressed = |k: Key, m: Modifiers| input.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == k && modifiers.matches_logically(m)));
        let ctrl = Modifiers::COMMAND;
        let alt_shift = Modifiers::ALT | Modifiers::SHIFT;
        if pressed(Key::Space, Modifiers::NONE) {
            self.control("toggle", json!(null));
        }
        if pressed(Key::ArrowRight, ctrl) {
            self.control("next", json!(null));
        }
        if pressed(Key::ArrowLeft, ctrl) {
            self.control("prev", json!(null));
        }
        if pressed(Key::ArrowUp, ctrl) {
            let v = (self.state.vol + VOLUME_STEP).min(1.0);
            self.state.vol = v;
            self.control("volume", json!(v));
        }
        if pressed(Key::ArrowDown, ctrl) {
            let v = (self.state.vol - VOLUME_STEP).max(0.0);
            self.state.vol = v;
            self.control("volume", json!(v));
        }
        if pressed(Key::ArrowRight, Modifiers::SHIFT) {
            let p = (self.progress_ms() + SEEK_STEP_MS).min(self.state.dur);
            self.control("seek", json!(p as i64));
        }
        if pressed(Key::ArrowLeft, Modifiers::SHIFT) {
            let p = (self.progress_ms() - SEEK_STEP_MS).max(0.0);
            self.control("seek", json!(p as i64));
        }
        if pressed(Key::S, ctrl) {
            self.control("shuffle", json!(null));
        }
        if pressed(Key::R, ctrl) {
            self.control("repeat", json!(null));
        }
        if pressed(Key::K, ctrl) || pressed(Key::L, ctrl) {
            self.go(Route::Search);
        }
        if pressed(Key::ArrowLeft, Modifiers::ALT) {
            self.nav_back();
        }
        if pressed(Key::ArrowRight, Modifiers::ALT) {
            self.nav_forward();
        }
        if pressed(Key::B, alt_shift) {
            self.control("heart", json!(null));
        }
        // The selected song on a page, as Spotify's own keys work on it.
        if self.dup_prompt.is_none() {
            if pressed(Key::Delete, Modifiers::NONE) || pressed(Key::Backspace, Modifiers::NONE) {
                self.remove_selected();
            }
            if pressed(Key::Enter, Modifiers::NONE) {
                if let Some((ctx_uri, t)) = self.selected_track() {
                    self.play(&ctx_uri, Some(&t));
                }
            }
            if pressed(Key::C, ctrl) {
                if let Some((_, t)) = self.selected_track() {
                    let id = t.uri.rsplit(':').next().unwrap_or("");
                    ctx.copy_text(format!("https://open.spotify.com/track/{id}"));
                    self.notify("Link copied to clipboard");
                }
            }
            if pressed(Key::ArrowDown, Modifiers::NONE) {
                self.move_selection(1);
            }
            if pressed(Key::ArrowUp, Modifiers::NONE) {
                self.move_selection(-1);
            }
            if pressed(Key::Escape, Modifiers::NONE) {
                self.selected = None;
            }
            if pressed(Key::N, ctrl) {
                let n = self.library.iter().filter(|c| c.kind == "playlist" && c.own).count() + 1;
                let name = format!("My Playlist #{n}");
                self.edit("newPlaylist", json!({"name": name, "uris": []}), format!("Created playlist {name}"), &[]);
            }
        }
        if pressed(Key::H, alt_shift) {
            self.go(Route::Home);
        }
        if pressed(Key::S, alt_shift) {
            self.go(Route::Open("spotify:collection:tracks".into()));
        }
        if pressed(Key::Q, alt_shift) {
            self.settings.show_npv = true;
            self.right_mode = RightMode::Queue;
        }
        if pressed(Key::R, alt_shift) {
            self.settings.show_npv = !self.settings.show_npv;
            self.save_settings();
        }
        if pressed(Key::L, alt_shift) {
            self.settings.show_left = !self.settings.show_left;
            self.save_settings();
        }
    }

    fn nav_back(&mut self) {
        if let Some(r) = self.back.pop() {
            self.fwd.push(std::mem::replace(&mut self.route, r));
        }
    }
    fn nav_forward(&mut self) {
        if let Some(r) = self.fwd.pop() {
            self.back.push(std::mem::replace(&mut self.route, r));
        }
    }

    fn cov(&mut self, p: &egui::Painter, rect: Rect, url: &str, radius: f32, round: bool) -> Option<Color32> {
        let ph = self.c("card");
        let fg = self.c("subtext");
        cover(p, &mut self.images, rect, url, radius, round, ph, fg)
    }

    fn c(&self, k: &str) -> Color32 {
        self.pal.get(k)
    }

    fn panel_fill(&mut self) -> Color32 {
        // With the cover glow on, panels are slightly see-through like the person's
        // TOVIE://PRISM "glass" mode; otherwise solid --spice-main.
        if self.settings.cover_glow && self.glow_color().is_some() { with_alpha(self.c("main"), 0.86) } else { self.c("main") }
    }

    fn glow_color(&mut self) -> Option<Color32> {
        if !self.settings.cover_glow || self.state.ad || self.state.img.is_empty() {
            return None;
        }
        let url = self.state.img.clone();
        self.images.get(&url).map(|(_, c)| c)
    }

    // ------------------------------------------------------------------ title bar
    /// Tonebox draws its own title bar (the OS one is off): the logo and the name on the left and
    /// minimize, maximize or restore and close on the right. The empty part drags the window and a
    /// double click toggles maximize; both go through egui's own viewport commands, so there is no
    /// drag layer of our own.
    fn title_bar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let ctx = ui.ctx().clone();
        let text = self.c("text");
        let sub = self.c("subtext");
        ui.painter().rect_filled(rect, 0.0, self.c("main"));
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

        // The window buttons on the right, in the usual order from the edge: close, maximize or
        // restore, minimize.
        let (bw, bh) = (40.0, 26.0);
        let mut right = rect.right() - 10.0;
        let mut buttons: Vec<(Icon, Rect)> = Vec::with_capacity(3);
        for icon in [Icon::Close, if maximized { Icon::Restore } else { Icon::Square }, Icon::Minus] {
            buttons.push((icon, Rect::from_min_max(pos2(right - bw, rect.center().y - bh / 2.0), pos2(right, rect.center().y + bh / 2.0))));
            right -= bw + 2.0;
        }

        // What is left of the bar drags the window.
        let drag = ui.interact(Rect::from_min_max(rect.min, pos2(right - 6.0, rect.max.y)), ui.scope_id().with("title-drag"), Sense::click_and_drag());
        // Only a real movement starts the window drag: a plain click would put Windows in its own
        // drag loop, which swallows the second click of a double click.
        if drag.drag_started() && !maximized && ctx.input(|i| i.pointer.is_decidedly_dragging()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }
        drag.on_hover_cursor(egui::CursorIcon::Default);

        // The logo and the name, in the app's own type.
        let mut x = rect.left() + 12.0;
        if let Some(logo) = self.logo.clone() {
            let side = 18.0;
            ui.painter().image(logo.id(), Rect::from_min_size(pos2(x, rect.center().y - side / 2.0), Vec2::splat(side)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            x += side + 8.0;
        }
        ui.painter().text(pos2(x, rect.center().y), Align2::LEFT_CENTER, "Tonebox", bold(13.0), mix(text, sub, 0.1));

        // The buttons: the app's rounded chips on hover, light grey for the two window ones and the
        // theme's error red for close.
        for (i, (icon, r)) in buttons.iter().enumerate() {
            let resp = ui.interact(*r, ui.scope_id().with(("window-button", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let close = *icon == Icon::Close;
            if resp.hovered() {
                ui.painter().rect_filled(r.shrink2(vec2(0.0, 2.0)), 6.0, if close { self.c("notification-error") } else { self.c("highlight-elevated") });
            }
            let color = if !resp.hovered() {
                mix(text, sub, 0.3)
            } else if close {
                Color32::WHITE
            } else {
                text
            };
            icons::paint(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(13.0)), *icon, color);
            let tip = match *icon {
                Icon::Minus => "Minimize",
                Icon::Square => "Maximize",
                Icon::Restore => "Restore",
                _ => "Close",
            };
            if resp.on_hover_text(tip).clicked() {
                match *icon {
                    Icon::Minus => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                    Icon::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    _ => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized)),
                }
            }
        }
    }

    /// The OS title bar is off, so the window keeps its resize borders here: four thin edges and
    /// four corners, each of them egui's own `BeginResize`.
    fn resize_grips(&mut self, ctx: &egui::Context, full: Rect) {
        use egui::{CursorIcon, PointerButton, ResizeDirection as Dir, ViewportCommand};
        const B: f32 = 4.0;
        const C: f32 = 12.0;
        let (l, t, r, b) = (full.left(), full.top(), full.right(), full.bottom());
        let grips = [
            (Dir::NorthWest, Rect::from_min_size(pos2(l, t), Vec2::splat(C)), CursorIcon::ResizeNwSe),
            (Dir::NorthEast, Rect::from_min_size(pos2(r - C, t), Vec2::splat(C)), CursorIcon::ResizeNeSw),
            (Dir::SouthWest, Rect::from_min_size(pos2(l, b - C), Vec2::splat(C)), CursorIcon::ResizeNeSw),
            (Dir::SouthEast, Rect::from_min_size(pos2(r - C, b - C), Vec2::splat(C)), CursorIcon::ResizeNwSe),
            (Dir::North, Rect::from_min_max(pos2(l + C, t), pos2(r - C, t + B)), CursorIcon::ResizeVertical),
            (Dir::South, Rect::from_min_max(pos2(l + C, b - B), pos2(r - C, b)), CursorIcon::ResizeVertical),
            (Dir::West, Rect::from_min_max(pos2(l, t + C), pos2(l + B, b - C)), CursorIcon::ResizeHorizontal),
            (Dir::East, Rect::from_min_max(pos2(r - B, t + C), pos2(r, b - C)), CursorIcon::ResizeHorizontal),
        ];
        let Some(p) = ctx.input(|i| i.pointer.latest_pos()) else { return };
        for (dir, rect, cursor) in grips {
            if rect.contains(p) {
                ctx.set_cursor_icon(cursor);
                if ctx.input(|i| i.pointer.button_pressed(PointerButton::Primary)) {
                    ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
                }
                break;
            }
        }
    }

    // ------------------------------------------------------------------ top bar

    fn top_bar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let text = self.c("text");
        let sub = self.c("subtext");
        ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_max(rect.min + vec2(16.0, 0.0), pos2(rect.left() + 220.0, rect.bottom()))), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icon_button(ui, Icon::Back, 32.0, 0.5, if self.back.is_empty() { sub } else { text }, text, !self.back.is_empty()).on_hover_text("Go back").clicked() {
                    self.nav_back();
                }
                if icon_button(ui, Icon::Forward, 32.0, 0.5, if self.fwd.is_empty() { sub } else { text }, text, !self.fwd.is_empty()).on_hover_text("Go forward").clicked() {
                    self.nav_forward();
                }
            });
        });

        // Home button + search box, centred.
        let search_w = (rect.width() * 0.34).clamp(280.0, 474.0);
        let total = 48.0 + 8.0 + search_w;
        let x0 = rect.center().x - total / 2.0;
        let home = Rect::from_center_size(pos2(x0 + 24.0, rect.center().y), Vec2::splat(48.0));
        let home_resp = ui.interact(home, ui.scope_id().with("home"), Sense::click());
        let p = ui.painter();
        p.circle_filled(home.center(), 24.0, if home_resp.hovered() { self.c("highlight-elevated") } else { self.c("main-elevated") });
        icons::paint(p, Rect::from_center_size(home.center(), Vec2::splat(22.0)), if self.route == Route::Home { Icon::HomeFilled } else { Icon::Home }, text);
        if home_resp.on_hover_text("Home").clicked() {
            self.go(Route::Home);
        }
        let sbox = Rect::from_min_size(pos2(home.right() + 8.0, rect.center().y - 24.0), vec2(search_w, 48.0));
        let focused_bg = self.c("highlight-elevated");
        p.rect_filled(sbox, 24.0, if self.route == Route::Search { focused_bg } else { self.c("main-elevated") });
        if self.route == Route::Search {
            p.rect_stroke(sbox, 24.0, Stroke::new(2.0, text), StrokeKind::Inside);
        }
        icons::paint(p, Rect::from_center_size(pos2(sbox.left() + 26.0, sbox.center().y), Vec2::splat(22.0)), Icon::Search, sub);
        let edit_rect = Rect::from_min_max(pos2(sbox.left() + 48.0, sbox.top() + 12.0), pos2(sbox.right() - 20.0, sbox.bottom() - 12.0));
        let resp = ui.put(
            edit_rect,
            egui::TextEdit::singleline(&mut self.search_q).hint_text(egui::RichText::new("What do you want to play?").color(sub)).frame(Frame::NONE).font(regular(16.0)).text_color(text),
        );
        if self.focus_search {
            resp.request_focus();
            self.focus_search = false;
        }
        if resp.changed() {
            self.search_edit = Instant::now();
            if self.route != Route::Search {
                self.go(Route::Search);
            }
        }
        if resp.gained_focus() && self.route != Route::Search {
            self.go(Route::Search);
        }

        // Right side: Spicetify page, Spotify window, account.
        let extra_w = if self.update_available.is_some() { 116.0 } else { 0.0 };
        let right = Rect::from_min_max(pos2(rect.right() - (if self.script_buttons.is_empty() { 260.0 } else { 330.0 }) - extra_w, rect.top()), pos2(rect.right() - 12.0, rect.bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let initial = self.info.as_ref().and_then(|i| i.user.chars().next()).unwrap_or('?').to_uppercase().to_string();
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
            let p = ui.painter();
            p.circle_filled(r.center(), 20.0, self.c("main-elevated"));
            p.circle_filled(r.center(), 15.0, self.c("accent"));
            p.text(r.center(), Align2::CENTER_CENTER, initial, bold(15.0), on(self.c("accent")));
            let who = self.info.as_ref().map(|i| format!("{} · {} plan", i.user, i.product)).unwrap_or_else(|| "Not connected to Spotify".into());
            resp.on_hover_text(who);
            let code_resp = icon_button(ui, Icon::Code, 32.0, 0.6, if self.route == Route::Customize { self.c("accent") } else { sub }, text, true).on_hover_text("Your own CSS and JavaScript");
            if code_resp.clicked() {
                self.go(Route::Customize);
            }
            if !self.script_buttons.is_empty() {
                ui.menu_button(egui::RichText::new("Scripts").font(bold(13.0)).color(sub), |ui| {
                    for (id, label) in self.script_buttons.clone() {
                        if ui.button(label).clicked() {
                            self.bridge.send(Cmd::UserAction(id, String::new()));
                            ui.close();
                        }
                    }
                });
            }
            // The one way in to the logs: the bug icon from Craft Anything's reporter.
            let bug_resp = icon_button(ui, Icon::Bug, 32.0, 0.58, if self.route == Route::Report { self.c("accent") } else { sub }, text, true)
                .on_hover_text("Send logs as a GitHub Issue");
            if bug_resp.clicked() {
                self.go(Route::Report);
            }
            let pal_resp = icon_button(ui, Icon::Palette, 32.0, 0.6, if matches!(self.route, Route::Spicetify | Route::Extensions) { self.c("accent") } else { sub }, text, true).on_hover_text("Spicetify themes and extensions");
            if pal_resp.clicked() {
                self.go(Route::Spicetify);
            }
            if let Some(rel) = self.update_available.clone() {
                let lbl = format!("Update v{}", rel.version);
                let btn = egui::Button::new(egui::RichText::new(lbl).font(bold(12.0)).color(on(self.c("accent"))))
                    .fill(self.c("accent"))
                    .corner_radius(14)
                    .min_size(vec2(0.0, 26.0));
                if ui.add(btn).on_hover_text("New Tonebox release available on GitHub").clicked() {
                    self.update_dialog_open = true;
                }
            }
            // Connection dot.
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
            let col = match self.conn {
                Conn::Connected => self.c("accent"),
                Conn::Searching => self.c("subtext"),
                _ => self.c("notification-error"),
            };
            ui.painter().circle_filled(r.center(), 4.0, col);
            let (n, eng, own) = self.mem;
            let ram = if n > 0 { format!("\nRAM in use: player engine {eng:.0} MB ({n} processes) · Tonebox {own:.0} MB") } else { format!("\nRAM in use: Tonebox {own:.0} MB") };
            resp.on_hover_text(format!("{}{ram}", match self.conn {
                Conn::Connected => "Player engine connected (Spotify, hidden)",
                Conn::Searching => "Looking for the player engine…",
                Conn::NoPort => "The player engine isn't running",
                Conn::NoPage => "The player engine is starting…",
            }));
        });
    }

    // ------------------------------------------------------------- library panel
    fn library_panel(&mut self, ui: &mut Ui) {
        let text = self.c("text");
        let sub = self.c("subtext");
        let card = self.c("main-elevated");
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            let (r, resp) = ui.allocate_exact_size(vec2(180.0, 32.0), Sense::click());
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "Your Library", bold(16.0), if resp.hovered() { text } else { mix(text, sub, 0.15) });
            if resp.on_hover_text("Collapse Your Library").clicked() {
                self.settings.show_left = false;
                self.save_settings();
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            for (label, kind) in [("Playlists", "playlist"), ("Albums", "album"), ("Artists", "artist"), ("Podcasts", "show")] {
                if !self.library.iter().any(|c| c.kind == kind) && kind == "show" {
                    continue;
                }
                let sel = self.lib_filter == Some(kind);
                if chip(ui, label, sel, card, text, text).clicked() {
                    self.lib_filter = if sel { None } else { Some(kind) };
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if self.lib_search_open {
                let r = ui.add(egui::TextEdit::singleline(&mut self.lib_query).hint_text("Search in Your Library").desired_width(ui.available_width() - 110.0));
                if r.lost_focus() && self.lib_query.is_empty() {
                    self.lib_search_open = false;
                }
            } else if icon_button(ui, Icon::Search, 32.0, 0.5, sub, text, true).on_hover_text("Search in Your Library").clicked() {
                self.lib_search_open = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(16.0);
                ui.label(egui::RichText::new("Recents").color(sub).font(regular(14.0)));
            });
        });
        ui.add_space(4.0);

        let q = self.lib_query.to_lowercase();
        let mut rows: Vec<Card> = Vec::new();
        if self.lib_filter.is_none() || self.lib_filter == Some("playlist") {
            rows.push(Card { kind: "collection".into(), uri: LIKED.into(), name: "Liked Songs".into(), sub: "Playlist".into(), img: String::new(), pinned: true, edit: true, own: true });
        }
        rows.extend(self.library.iter().filter(|c| self.lib_filter.is_none_or(|f| c.kind == f)).cloned());
        rows.retain(|c| q.is_empty() || c.name.to_lowercase().contains(&q) || c.sub.to_lowercase().contains(&q));

        egui::ScrollArea::vertical().id_salt("library").auto_shrink([false, false]).show(ui, |ui| {
            if !self.library_loaded && self.conn == Conn::Connected {
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.spinner();
                });
            }
            for c in rows {
                let w = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 64.0), Sense::click());
                let row = rect.shrink2(vec2(8.0, 0.0));
                let p = ui.painter().clone();
                let open = self.route == Route::Open(c.uri.clone());
                // A song dragged over a playlist you can add to lights it up; letting go adds it.
                let drop_target = c.edit && egui::DragAndDrop::has_payload_of_type::<DragSongs>(ui.ctx());
                let drop_hover = drop_target && resp.dnd_hover_payload::<DragSongs>().is_some();
                if drop_hover {
                    p.rect_filled(row, 6.0, self.c("highlight-elevated"));
                    p.rect_stroke(row, 6.0, Stroke::new(2.0, self.c("accent")), egui::StrokeKind::Inside);
                } else if open {
                    p.rect_filled(row, 6.0, self.c("highlight-elevated"));
                } else if resp.hovered() && !drop_target {
                    p.rect_filled(row, 6.0, self.c("highlight"));
                }
                if c.edit {
                    if let Some(d) = resp.dnd_release_payload::<DragSongs>() {
                        if c.uri == LIKED {
                            for u in &d.uris {
                                self.edit("libAdd", json!(u), "Added to Liked Songs", &[LIKED]);
                            }
                        } else {
                            self.add_to_playlist(&c, d.uris.clone());
                        }
                    }
                }
                let img = Rect::from_min_size(row.min + vec2(8.0, 8.0), Vec2::splat(48.0));
                if c.kind == "collection" {
                    liked_cover(&p, img, self.c("accent"), self.c("button-active"));
                } else {
                    self.cov(&p, img, &c.img, 4.0, c.kind == "artist");
                }
                let playing_here = !self.state.ctx.is_empty() && self.state.ctx == c.uri;
                let tx = img.right() + 12.0;
                let maxw = row.right() - tx - 30.0;
                text_clip(&p, pos2(tx, img.top() + 3.0), Align2::LEFT_TOP, &c.name, regular(16.0), if playing_here { self.c("accent") } else { text }, maxw);
                let mut sx = tx;
                if c.pinned {
                    icons::paint(&p, Rect::from_min_size(pos2(sx, img.top() + 29.0), Vec2::splat(13.0)), Icon::Pin, self.c("accent"));
                    sx += 17.0;
                }
                text_clip(&p, pos2(sx, img.top() + 27.0), Align2::LEFT_TOP, &c.sub, regular(14.0), sub, maxw - (sx - tx));
                if playing_here && self.state.playing {
                    icons::paint(&p, Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), Vec2::splat(14.0)), Icon::Bars, self.c("accent"));
                }
                if resp.double_clicked() {
                    self.play(&c.uri, None);
                } else if resp.clicked() {
                    self.go(Route::Open(c.uri.clone()));
                }
                let uri = c.uri.clone();
                resp.context_menu(|ui| {
                    if ui.button("Play").clicked() {
                        self.play(&uri, None);
                        ui.close();
                    }
                    if ui.button("Open").clicked() {
                        self.go(Route::Open(uri.clone()));
                        ui.close();
                    }
                    if c.kind != "collection" {
                        ui.separator();
                        let kind = match c.kind.as_str() { "album" => "album", "artist" => "artist", "show" => "show", _ => "playlist" };
                        let link = format!("https://open.spotify.com/{kind}/{}", uri.rsplit(':').next().unwrap_or(""));
                        if ui.button("Copy link").clicked() {
                            ui.ctx().copy_text(link);
                            ui.close();
                        }
                        // Your own playlists aren't removed here: Spotify deletes them, which needs
                        // its own confirmation. Followed ones can be removed like in Spotify.
                        if !c.own {
                            let label = if c.kind == "artist" { "Unfollow" } else { "Remove from Your Library" };
                            if ui.button(label).clicked() {
                                self.edit("libRemove", json!(uri), format!("Removed {} from Your Library", c.name), &[]);
                                ui.close();
                            }
                        }
                    }
                });
            }
            ui.add_space(12.0);
        });
    }

    // ---------------------------------------------------------------- main view
    /// Opens the lyrics page and asks Spotify for the lyrics of the song that plays right now.
    fn read_lyrics(&mut self) {
        self.ask_lyrics();
        self.go(Route::Lyrics);
    }

    /// Asks Spotify for the lyrics of the song that plays, without changing the page.
    fn ask_lyrics(&mut self) {
        self.lyrics = None;
        self.word_asked.clear();
        self.word_times = None;
        self.lyrics_for = self.state.uri.clone();
        self.lyrics_asked_at = Instant::now();
        if self.conn == Conn::Connected {
            self.bridge.send(Cmd::Lyrics);
        } else {
            self.lyrics = Some(Err("Spotify is not running, so there are no lyrics to read.".into()));
        }
    }

    /// Puts the word moments found for this track back on the lines, for when Spotify's answer is
    /// read a second time (a page change asks again, and the fresh answer has no word moments).
    fn keep_word_times(&mut self) {
        let Some((id, w)) = self.word_times.as_ref() else { return };
        if self.state.uri.is_empty() || !self.state.uri.ends_with(id.as_str()) {
            return;
        }
        if let Some(Ok(l)) = self.lyrics.as_mut() {
            crate::wordlyrics::apply(l, w);
        }
    }

    /// Asks a free lyrics service for word moments when Spotify only times whole lines. A service
    /// that is down, slow or empty leaves the page exactly as it was: only the line lights up.
    fn ask_word_times(&mut self) {
        let Some(Ok(l)) = &self.lyrics else { return };
        // Spotify's own word moments stay the first source; none are asked for when it sends them.
        if !l.timed() || l.lines.iter().any(|line| line.word_timed()) {
            return;
        }
        let id = self.state.uri.rsplit(':').next().unwrap_or("").to_string();
        if id.is_empty() || id == self.word_asked {
            return;
        }
        let req = crate::wordlyrics::Request {
            id: id.clone(),
            title: l.name.clone(),
            artist: l.artist.clone(),
            album: self.state.album.name.clone(),
            // The player reports the length in milliseconds; both services count in seconds.
            secs: (self.state.dur / 1000.0).round().max(0.0) as u64,
        };
        let _ = self.word_out.send((req, l.lines.clone()));
        self.word_asked = id;
    }

    /// Asks again when nothing was asked yet or when the song changed. Nothing is asked while no
    /// song plays, so an empty player does not send a question every frame.
    fn ensure_lyrics(&mut self) {
        if self.conn != Conn::Connected || self.state.uri.is_empty() {
            return;
        }
        // "none" means the player had no song yet when the question was asked, so ask again now
        // that one plays. At most once a second, so a slow engine is not flooded.
        let unanswered = matches!(&self.lyrics, Some(Ok(l)) if l.why == "none");
        if (self.state.uri != self.lyrics_for || unanswered) && self.lyrics_asked_at.elapsed() > Duration::from_secs(1) {
            self.ask_lyrics();
        }
    }

    fn lyrics_page(&mut self, ui: &mut Ui) {
        self.lyrics_backdrop(ui);
        self.lyrics_view(ui, false);
    }

    /// A strongly blurred, dark copy of the cover behind the words, so every song has its own
    /// mood. Without a cover the page keeps its own dark colour.
    fn lyrics_backdrop(&mut self, ui: &Ui) {
        let rect = ui.max_rect();
        let base = self.c("main");
        let p = ui.painter();
        p.rect_filled(rect, 0.0, base);
        if self.state.ad || self.state.img.is_empty() {
            return;
        }
        let url = self.state.img.clone();
        let Some(tex) = self.images.blurred(&url) else { return };
        // The copy is 24 px wide, so stretching it over the page is a soft wash, not a picture.
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let tint = Color32::from_rgba_unmultiplied(255, 255, 255, 150);
        p.add(egui::Shape::Rect(egui::epaint::RectShape::filled(rect, egui::CornerRadius::ZERO, tint).with_texture(tex, uv)));
        // Darken it towards the bottom, so the words always sit on something quiet.
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(rect.left_top(), with_alpha(base, 0.30));
        mesh.colored_vertex(rect.right_top(), with_alpha(base, 0.30));
        mesh.colored_vertex(rect.right_bottom(), with_alpha(base, 0.90));
        mesh.colored_vertex(rect.left_bottom(), with_alpha(base, 0.90));
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(egui::Shape::mesh(mesh));
    }

    /// A thin bar of the song, so the page says where it is without a clock.
    fn lyrics_progress(&self, ui: &mut Ui, width: f32, accent: Color32, sub: Color32) {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
        let bar = Rect::from_center_size(rect.center(), vec2(width, 3.0));
        let p = ui.painter();
        p.rect_filled(bar, 1.5, with_alpha(sub, 0.18));
        let f = (self.progress_ms() / self.state.dur.max(1.0)).clamp(0.0, 1.0) as f32;
        if f > 0.0 {
            let head = pos2(bar.left() + bar.width() * f, bar.center().y);
            p.rect_filled(Rect::from_min_max(bar.min, pos2(head.x, bar.bottom())), 1.5, accent);
            p.circle_filled(head, 2.5, accent);
        }
    }

    /// The words, with the song and its progress above them. `compact` is the small window: no big
    /// heading, a little less air, and the same look.
    fn lyrics_view(&mut self, ui: &mut Ui, compact: bool) {
        self.ensure_lyrics();
        // The state that names the track can arrive a frame after its lyrics; this asks once.
        self.ask_word_times();
        let (text, sub, accent) = (self.c("text"), self.c("subtext"), self.c("accent"));
        // The answer as it was when this frame started, so the page can change it (a jump, the
        // window) while it draws.
        let answer = self.lyrics.clone();
        let width = ui.available_width();
        let pad = (width * 0.07).clamp(14.0, 120.0);
        // The words grow with the window but stay calm: 15 px in a narrow window, 30 px in a wide.
        let base = (width / 30.0).clamp(14.0, 30.0);
        ui.add_space(if compact { 6.0 } else { 26.0 });
        ui.horizontal(|ui| {
            ui.add_space(pad);
            ui.vertical(|ui| {
                if !compact {
                    ui.label(egui::RichText::new("LYRICS").font(bold(12.0)).color(with_alpha(sub, 0.7)));
                    ui.add_space(8.0);
                }
                let (title, who) = match &answer {
                    Some(Ok(l)) if l.has_lines() => (l.name.clone(), l.artist.clone()),
                    _ => (self.state.name.clone(), self.state.artists.first().map(|a| a.name.clone()).unwrap_or_default()),
                };
                if !title.trim().is_empty() {
                    ui.label(egui::RichText::new(title).font(bold(if compact { 17.0 } else { 21.0 })).color(text));
                }
                if !who.trim().is_empty() {
                    ui.label(egui::RichText::new(who).font(regular(13.0)).color(with_alpha(sub, 0.85)));
                }
                // Quietly, where the word moments came from, when Spotify did not send them.
                if let Some(Ok(l)) = &answer {
                    if !l.words_from.is_empty() {
                        ui.label(
                            egui::RichText::new(format!("Word times: {}", l.words_from)).font(regular(11.0)).color(with_alpha(sub, 0.5)),
                        );
                    }
                }
                ui.add_space(12.0);
                let bar_w = (ui.available_width() - pad).max(120.0);
                self.lyrics_progress(ui, bar_w, accent, sub);
            });
            if !compact {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    ui.add_space(pad);
                    // The same page in its own window, so it can go to a second screen.
                    let label = if self.lyrics_popout { "Window is open" } else { "Open in a window" };
                    if pill(ui, label, with_alpha(text, 0.10), text, Some(with_alpha(sub, 0.5))).clicked() && !self.lyrics_popout {
                        self.set_lyrics_window(true);
                    }
                });
            }
        });
        ui.add_space(if compact { 8.0 } else { 16.0 });
        // Each list keeps its own glide, so the page and the window do not pull at each other.
        let mut st = if compact {
            std::mem::replace(&mut self.lyrics_pop, LyricsScroll::new())
        } else {
            std::mem::replace(&mut self.lyrics_main, LyricsScroll::new())
        };
        // Where the line that plays has to sit: the middle of the list. The position comes from the
        // frame before, which is the same list, so one frame of lag is invisible.
        if st.follow {
            if let (Some(mid), true) = (st.line_center, st.view_center.abs() > 1.0) {
                st.target = (st.scroll + (mid - st.view_center)).max(0.0);
                st.follow = false;
                st.glide_until = Instant::now() + Duration::from_millis(700);
            }
        }
        // The list glides to the line that plays, unless the system asks for less motion.
        let gliding = !self.less_motion
            && Instant::now() < st.glide_until
            && (st.scroll - st.target).abs() > 0.5;
        let mut area = egui::ScrollArea::vertical()
            .id_salt(if compact { "lyrics-window" } else { "lyrics" })
            .auto_shrink([false, false]);
        if gliding {
            area = area.vertical_scroll_offset(st.scroll);
        }
        let out = area.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    let inner = (ui.available_width() - pad).max(160.0);
                    ui.set_max_width(inner);
                    match &answer {
                        None if self.state.uri.is_empty() => {
                            ui.label(egui::RichText::new(crate::lyrics::empty_message("none")).font(regular(base * 0.9)).color(with_alpha(sub, 0.9)));
                        }
                        None => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(egui::RichText::new("Looking for the lyrics…").font(regular(base * 0.8)).color(with_alpha(sub, 0.9)));
                            });
                        }
                        Some(Err(e)) => {
                            ui.label(egui::RichText::new(e).font(regular(base * 0.85)).color(with_alpha(sub, 0.9)));
                        }
                        Some(Ok(l)) if l.has_lines() => self.lyrics_lines(ui, base, &mut st),
                        Some(Ok(l)) => {
                            ui.label(egui::RichText::new(crate::lyrics::empty_message(&l.why)).font(regular(base * 0.85)).color(with_alpha(sub, 0.9)));
                        }
                    }
                });
            });
            ui.add_space(28.0);
        });
        st.scroll = out.state.clamped_offset().y;
        st.view_center = out.inner_rect.center().y;
        let dt = st.anim_at.elapsed().as_secs_f32().clamp(0.0, 0.1);
        st.anim_at = Instant::now();
        if gliding {
            // A short, soft move: most of the distance in about a fifth of a second.
            let k = 1.0 - (-dt * 11.0).exp();
            st.scroll += (st.target - st.scroll) * k;
            ui.ctx().request_repaint();
        }
        if compact {
            self.lyrics_pop = st;
        } else {
            self.lyrics_main = st;
        }
    }

    /// The lines: the one that plays is large and warm, with a soft glow that moves with the
    /// music; the others are smaller and quieter. A line with a moment of its own jumps there.
    fn lyrics_lines(&mut self, ui: &mut Ui, base: f32, st: &mut LyricsScroll) {
        let Some(Ok(l)) = self.lyrics.clone() else { return };
        let (text, sub, accent) = (self.c("text"), self.c("subtext"), self.c("accent"));
        // Only Spotify's own line-synced answer has moments; see Lyrics::timed.
        let timed = l.timed();
        // The player's own position, refreshed by the bridge four times a second while this page
        // is open (Cmd::LyricsWatch), so a line is lit when the song really is there.
        let pos = self.progress_ms();
        let cur = l.line_at(pos);
        if cur != st.line {
            st.line = cur;
            st.follow = true;
        }
        st.line_center = None;
        let width = ui.available_width();
        // A slow breath on the glow, so it lives with the music without blinking. Still when the
        // system asks for less motion.
        let pulse = if self.less_motion { 1.0 } else { 0.9 + 0.1 * (self.started.elapsed().as_secs_f32() * 1.3).sin() };
        for (i, line) in l.lines.iter().enumerate() {
            let lit = Some(i) == cur;
            let dist = match cur {
                Some(c) => (i as f32 - c as f32).abs(),
                None => 99.0,
            };
            let size = if lit { base * 1.3 } else { base * 0.95 };
            let font = if lit { bold(size) } else { regular(size) };
            let col = if lit {
                mix(text, accent, 0.22)
            } else if timed {
                with_alpha(sub, 0.32 + 0.45 * (-dist / 3.5).exp())
            } else {
                with_alpha(text, 0.72)
            };
            // A line with word moments glows the word that plays. One moment per word is
            // required: a list that does not line up with the words lights nothing, so the page
            // never colours the wrong word.
            let runs = if lit && line.word_timed() { line_runs(&line.words) } else { Vec::new() };
            let words = runs.iter().filter(|(_, space)| !*space).count();
            let moments = line.syllables.iter().filter(|s| !s.text.trim().is_empty()).count();
            let word = if lit && words > 0 && words == moments { l.word_at(i, pos) } else { None };
            let mut job = egui::text::LayoutJob::default();
            if let Some(w) = word {
                let mut k = 0usize;
                for (part, space) in &runs {
                    let here = !*space && k == w;
                    let color = if here { mix(text, accent, 0.55) } else { col };
                    job.append(part, 0.0, egui::TextFormat { font_id: font.clone(), color, extra_letter_spacing: if lit { 0.25 } else { 0.1 }, ..Default::default() });
                    if !*space {
                        k += 1;
                    }
                }
            } else {
                job = egui::text::LayoutJob::single_section(
                    line.words.clone(),
                    egui::TextFormat { font_id: font, color: col, extra_letter_spacing: if lit { 0.25 } else { 0.1 }, ..Default::default() },
                );
            }
            job.wrap = egui::text::TextWrapping { max_width: (width - 26.0).max(60.0), ..Default::default() };
            let galley = ui.painter().layout_job(job);
            // Where that word sits on screen, read from the laid-out text itself. A word that
            // wraps onto two rows is left alone: its glow would cover the whole line.
            let word_rect = word.and_then(|w| {
                let (mut chars, mut k) = (0usize, 0usize);
                let (mut from, mut to) = (0usize, 0usize);
                for (part, space) in &runs {
                    let n = part.chars().count();
                    if !*space {
                        if k == w {
                            from = chars;
                            to = chars + n;
                        }
                        k += 1;
                    }
                    chars += n;
                }
                let a = galley.pos_from_cursor(egui::text::CCursor::new(from));
                let b = galley.pos_from_cursor(egui::text::CCursor::new(to));
                ((a.top() - b.top()).abs() < 1.0).then(|| Rect::from_min_max(pos2(a.left(), a.top()), pos2(b.left(), b.bottom())))
            });
            let row_h = galley.size().y + if lit { 30.0 } else { 18.0 };
            let sense = if timed { Sense::click() } else { Sense::hover() };
            let (rect, resp) = ui.allocate_exact_size(vec2(width, row_h), sense);
            if lit {
                // A wide, soft glow in the accent colour, and a light band under the words.
                let c = rect.center();
                let rx = (rect.width() * 0.6).max(120.0);
                let ry = (rect.height() * 1.5).max(40.0);
                let mut mesh = egui::Mesh::default();
                // With a word glowing, the line stays lit but softer, so the word stands out.
                let line_glow = if word.is_some() { 0.10 } else { 0.17 };
                mesh.colored_vertex(c, with_alpha(accent, line_glow * pulse));
                let n = 32;
                for k in 0..=n {
                    let a = k as f32 / n as f32 * std::f32::consts::TAU;
                    mesh.colored_vertex(c + vec2(a.cos() * rx, a.sin() * ry), with_alpha(accent, 0.0));
                }
                for k in 1..=n as u32 {
                    mesh.add_triangle(0, k, k + 1);
                }
                ui.painter().add(egui::Shape::mesh(mesh));
                ui.painter().rect_filled(rect.shrink2(vec2(0.0, 3.0)), 12.0, with_alpha(accent, 0.06 * pulse));
                // The word's own glow, in the same colour and with the same slow breath. With
                // less motion it does not breathe: the word is only brighter.
                if let Some(wr) = word_rect {
                    if !self.less_motion {
                        // The rects from the galley are relative to its own corner, so they
                        // are moved to where the words really sit on screen.
                        let at = pos2(rect.left() + 13.0, rect.center().y - galley.size().y / 2.0);
                        let wr = wr.translate(at.to_vec2());
                        let wc = wr.center();
                        let rx = wr.width() * 0.55 + 16.0;
                        let ry = (wr.height() * 0.9).max(12.0);
                        let mut wm = egui::Mesh::default();
                        wm.colored_vertex(wc, with_alpha(accent, 0.30 * pulse));
                        for k in 0..=20 {
                            let a = k as f32 / 20.0 * std::f32::consts::TAU;
                            wm.colored_vertex(wc + vec2(a.cos() * rx, a.sin() * ry), with_alpha(accent, 0.0));
                        }
                        for k in 1..=20u32 {
                            wm.add_triangle(0, k, k + 1);
                        }
                        ui.painter().add(egui::Shape::mesh(wm));
                    }
                }
                st.line_center = Some(rect.center().y);
            } else if timed && resp.hovered() {
                ui.painter().rect_filled(rect, 12.0, with_alpha(text, 0.05));
            }
            ui.painter().galley(pos2(rect.left() + 13.0, rect.center().y - galley.size().y / 2.0), galley, col);
            if timed {
                // A line with a moment shows a hand and says where it goes: one without a moment
                // shows neither, so it does not look like it can be clicked.
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.on_hover_text(format!("Jump to {}", fmt_ms(line.ms as f64))).clicked() {
                    if let Some(ms) = l.jump_ms(i) {
                        self.jump_to(ms);
                    }
                }
            }
            // Without the glide, the lit line is still brought back into view.
            if lit && self.less_motion {
                let view = ui.clip_rect();
                if rect.top() < view.top() + 8.0 || rect.bottom() > view.bottom() - 8.0 {
                    ui.scroll_to_rect(rect, Some(egui::Align::Center));
                }
            }
            ui.add_space(2.0);
        }
    }

    /// Moves playback to a lyric line's own moment. Only a line that has one calls this.
    fn jump_to(&mut self, ms: u64) {
        let from = self.progress_ms();
        self.state.pos = ms as f64;
        self.state_at = Instant::now();
        crate::logger::info(&format!("lyrics: jump from {:.0} ms to {ms} ms", from));
        self.control("seek", json!(ms as i64));
        self.notify(format!("Jumped to {}", fmt_ms(ms as f64)));
    }

    /// Opens or closes the lyrics window, and keeps that choice for the next start.
    fn set_lyrics_window(&mut self, on: bool) {
        if self.lyrics_popout == on {
            return;
        }
        self.lyrics_popout = on;
        self.settings.lyrics_window = on;
        self.settings.lyrics_window_rect = self.lyrics_win;
        self.save_settings();
        crate::logger::info(if on { "lyrics window: opened" } else { "lyrics window: closed" });
    }

    /// The lyrics in a window of their own, next to the main one, so they can go to a second
    /// screen. It has its own title bar and close button, and it comes back where it stood.
    fn lyrics_window(&mut self, ctx: &egui::Context) {
        if !self.lyrics_popout {
            return;
        }
        let id = egui::ViewportId::from_hash_of("tonebox-lyrics-window");
        let [x, y, w, h] = self.lyrics_win;
        let mut builder = egui::ViewportBuilder::default()
            .with_title("Tonebox · Lyrics")
            .with_app_id("tonebox-lyrics")
            .with_inner_size([w.max(340.0), h.max(320.0)])
            .with_min_inner_size([300.0, 260.0])
            .with_resizable(true)
            .with_decorations(true)
            .with_icon(std::sync::Arc::new(logo_icon()));
        // A remembered spot is used only once it means something: (0, 0) is "never moved".
        if x.is_finite() && y.is_finite() && (x.abs() > 1.0 || y.abs() > 1.0) {
            builder = builder.with_position([x, y]);
        }
        let app: &mut TonApp = self;
        ctx.show_viewport_immediate(id, builder, |ctx, _class| {
            let bg = app.c("main");
            egui::CentralPanel::default().frame(Frame::NONE.fill(bg)).show(ctx, |ui| app.lyrics_window_body(ui));
            if ctx.input(|i| i.viewport().close_requested()) {
                app.set_lyrics_window(false);
            }
            // Where it stood, for the next start.
            if let Some(o) = ctx.input(|i| i.viewport().outer_rect) {
                app.lyrics_win[0] = o.left();
                app.lyrics_win[1] = o.top();
            }
            if let Some(r) = ctx.input(|i| i.viewport().inner_rect) {
                app.lyrics_win[2] = r.width();
                app.lyrics_win[3] = r.height();
            }
            // A moved or resized window is written down at most every two seconds, so a drag does
            // not write the file on every frame.
            let moved = app.lyrics_win.iter().zip(app.settings.lyrics_window_rect.iter()).any(|(a, b)| (a - b).abs() > 1.0);
            if moved && app.lyrics_saved_at.elapsed() > Duration::from_secs(2) {
                app.settings.lyrics_window_rect = app.lyrics_win;
                app.save_settings();
                app.lyrics_saved_at = Instant::now();
            }
        });
    }

    /// What the lyrics window shows: the song, a close button and the lines.
    fn lyrics_window_body(&mut self, ui: &mut Ui) {
        // The same look as the page in the main window, with less air and its own close button.
        self.lyrics_backdrop(ui);
        let (text, sub) = (self.c("text"), self.c("subtext"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.label(egui::RichText::new("LYRICS").font(bold(11.0)).color(with_alpha(sub, 0.7)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.0);
                if icon_button(ui, Icon::Close, 28.0, 0.5, sub, text, true).on_hover_text("Close this window").clicked() {
                    self.set_lyrics_window(false);
                }
            });
        });
        self.lyrics_view(ui, true);
    }

    fn main_view(&mut self, ui: &mut Ui) {
        // With the last session cached, the page shows straight away while the engine starts.
        let cached = self.library_loaded && self.engine_starting();
        if self.conn != Conn::Connected && self.route != Route::Spicetify && self.route != Route::Extensions && self.route != Route::Customize && self.route != Route::Report && self.route != Route::Lyrics && !cached {
            self.connect_card(ui);
            return;
        }
        match self.route.clone() {
            Route::Home => self.home(ui),
            Route::Search => self.search_page(ui),
            Route::Open(uri) => self.collection_page(ui, &uri),
            Route::Spicetify => self.spicetify_page(ui),
            Route::Extensions => self.extensions_page(ui),
            Route::Customize => self.customize_page(ui),
            Route::Lyrics => self.lyrics_page(ui),
            Route::Report => {
                let conn_summary = format!("{:?}", self.conn);
                let pal = self.pal.clone();
                if let Some(msg) = self.report.show(ui, &pal, self.port, &conn_summary) {
                    self.notify(msg);
                }
            }
        }
    }

    fn header_gradient(&self, ui: &Ui, base: Color32, height: f32) {
        let rect = ui.max_rect();
        let top = Rect::from_min_size(rect.min, vec2(rect.width(), height));
        let main = with_alpha(self.c("main"), 0.0);
        let mut mesh = egui::Mesh::default();
        let c0 = mix(base, Color32::BLACK, 0.25);
        let c1 = main;
        mesh.colored_vertex(top.left_top(), with_alpha(c0, 0.85));
        mesh.colored_vertex(top.right_top(), with_alpha(c0, 0.85));
        mesh.colored_vertex(top.left_bottom(), c1);
        mesh.colored_vertex(top.right_bottom(), c1);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        ui.painter().with_clip_rect(rect).add(egui::Shape::mesh(mesh));
    }

    fn home(&mut self, ui: &mut Ui) {
        let text = self.c("text");
        let _sub = self.c("subtext");
        let glow = self.glow_color().unwrap_or(self.c("accent"));
        self.header_gradient(ui, mix(glow, self.c("main"), 0.55), 320.0);
        egui::ScrollArea::vertical().id_salt("home").auto_shrink([false, false]).show(ui, |ui| {
            let pad = content_pad(ui.available_width());
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.spacing_mut().item_spacing.x = 8.0;
                for (i, l) in ["All", "Music", "Podcasts"].iter().enumerate() {
                    chip(ui, l, i == 0, with_alpha(self.c("main-elevated"), 0.8), text, text);
                }
            });
            ui.add_space(16.0);
            // Shortcut grid (eight items, like the original's two rows of four).
            let mut quick: Vec<Card> = vec![Card { kind: "collection".into(), uri: "spotify:collection:tracks".into(), name: "Liked Songs".into(), sub: String::new(), img: String::new(), pinned: true, edit: true, own: true }];
            quick.extend(self.library.iter().filter(|c| c.kind != "folder").take(7).cloned());
            let avail = ui.available_width() - pad * 2.0;
            let cols = if avail > 900.0 { 4 } else { 2 };
            let gap = 8.0;
            let tile_w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
            for chunk in quick.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.spacing_mut().item_spacing.x = gap;
                    for c in chunk {
                        let (rect, resp) = ui.allocate_exact_size(vec2(tile_w, 64.0), Sense::click());
                        let p = ui.painter().clone();
                        let base = with_alpha(mix(self.c("main-elevated"), text, if resp.hovered() { 0.1 } else { 0.0 }), 0.85);
                        p.rect_filled(rect, 4.0, base);
                        let img = Rect::from_min_size(rect.min, Vec2::splat(64.0));
                        if c.kind == "collection" {
                            liked_cover(&p, img, self.c("accent"), self.c("button-active"));
                        } else {
                            self.cov(&p, img, &c.img, 4.0, false);
                        }
                        let here = self.state.ctx == c.uri;
                        text_clip(&p, pos2(img.right() + 12.0, rect.center().y), Align2::LEFT_CENTER, &c.name, bold(14.0), text, tile_w - 64.0 - 70.0);
                        let pc = pos2(rect.right() - 30.0, rect.center().y);
                        let over = ui.interact(Rect::from_center_size(pc, Vec2::splat(36.0)), ui.scope_id().with(("qp", &c.uri)), Sense::click());
                        if resp.hovered() || over.hovered() || here {
                            play_circle(&p, pc, 32.0, self.c("button"), here && self.state.playing, over.hovered());
                        }
                        if over.clicked() {
                            if here { self.control("toggle", json!(null)) } else { self.play(&c.uri, None) }
                        } else if resp.clicked() {
                            self.go(Route::Open(c.uri.clone()));
                        }
                    }
                });
                ui.add_space(gap);
            }
            ui.add_space(24.0);
            let made: Vec<Card> = self.library.iter().filter(|c| c.sub.contains("Spotify") || c.sub.to_lowercase().contains("made for")).cloned().collect();
            let mine: Vec<Card> = self.library.iter().filter(|c| c.kind == "playlist" && !made.iter().any(|m| m.uri == c.uri)).cloned().collect();
            let albums: Vec<Card> = self.library.iter().filter(|c| c.kind == "album").cloned().collect();
            let artists: Vec<Card> = self.library.iter().filter(|c| c.kind == "artist").cloned().collect();
            let name = self.info.as_ref().map(|i| i.user.clone()).unwrap_or_default();
            if !made.is_empty() {
                self.shelf(ui, pad, "Made for", &name, &made);
            }
            self.shelf(ui, pad, "", "Your playlists", &mine);
            self.shelf(ui, pad, "", "Albums you saved", &albums);
            self.shelf(ui, pad, "", "Artists you follow", &artists);
            ui.add_space(32.0);
        });
    }

    fn shelf(&mut self, ui: &mut Ui, pad: f32, kicker: &str, title: &str, items: &[Card]) {
        if items.is_empty() {
            return;
        }
        let text = self.c("text");
        let sub = self.c("subtext");
        ui.horizontal(|ui| {
            ui.add_space(pad);
            ui.vertical(|ui| {
                if !kicker.is_empty() {
                    ui.label(egui::RichText::new(kicker).font(regular(13.0)).color(sub));
                }
                ui.label(egui::RichText::new(title).font(bold(24.0)).color(text));
            });
        });
        ui.add_space(8.0);
        let avail = ui.available_width() - pad * 2.0 + 24.0;
        let card_w = 188.0;
        let n = ((avail / card_w).floor() as usize).max(2);
        let w = avail / n as f32;
        ui.horizontal(|ui| {
            ui.add_space(pad - 12.0);
            ui.spacing_mut().item_spacing.x = 0.0;
            for c in items.iter().take(n) {
                self.card(ui, c, w);
            }
        });
        ui.add_space(24.0);
    }

    fn card(&mut self, ui: &mut Ui, c: &Card, w: f32) {
        let text = self.c("text");
        let sub = self.c("subtext");
        let (rect, resp) = ui.allocate_exact_size(vec2(w, w + 64.0), Sense::click());
        let p = ui.painter().clone();
        if resp.hovered() {
            p.rect_filled(rect, 6.0, with_alpha(self.c("highlight-elevated"), 0.9));
        }
        let img = Rect::from_min_size(rect.min + vec2(12.0, 12.0), Vec2::splat(w - 24.0));
        self.cov(&p, img, &c.img, 6.0, c.kind == "artist");
        let here = self.state.ctx == c.uri;
        let pc = img.right_bottom() - vec2(30.0, 30.0);
        let over = ui.interact(Rect::from_center_size(pc, Vec2::splat(48.0)), ui.scope_id().with(("cp", &c.uri)), Sense::click());
        if resp.hovered() || over.hovered() || here {
            play_circle(&p, pc, 48.0, self.c("button"), here && self.state.playing, over.hovered());
        }
        let r = text_wrap(&p, pos2(img.left(), img.bottom() + 8.0), &c.name, regular(15.0), text, img.width(), 1);
        text_wrap(&p, pos2(img.left(), r.bottom() + 2.0), &c.sub, regular(13.0), sub, img.width(), 2);
        if over.clicked() {
            if here { self.control("toggle", json!(null)) } else { self.play(&c.uri, None) }
        } else if resp.clicked() {
            self.go(Route::Open(c.uri.clone()));
        }
    }

    fn collection_page(&mut self, ui: &mut Ui, uri: &str) {
        let text = self.c("text");
        let sub = self.c("subtext");
        let data = match self.pages.get(uri) {
            Some(PageData::Ready(c)) => c.clone(),
            Some(PageData::Failed(e)) => {
                let e = e.clone();
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("Couldn't open this page").font(bold(20.0)));
                    ui.label(egui::RichText::new(e).color(sub));
                    if pill(ui, "Try again", self.c("button"), on(self.c("button")), None).clicked() {
                        self.pages.insert(uri.to_string(), PageData::Loading);
                        self.bridge.send(Cmd::Open(uri.to_string()));
                    }
                });
                return;
            }
            _ => {
                ui.add_space(60.0);
                ui.vertical_centered(|ui| ui.spinner());
                return;
            }
        };
        let liked = uri == "spotify:collection:tracks";
        let avg = data.img.split('|').next().and_then(|u| self.images.get(u)).map(|(_, c)| c);
        let base = if liked { mix(self.c("accent"), Color32::from_rgb(80, 56, 160), 0.5) } else { avg.unwrap_or(self.c("card")) };
        self.header_gradient(ui, base, 420.0);
        egui::ScrollArea::vertical().id_salt(("page", uri)).auto_shrink([false, false]).show(ui, |ui| {
            let pad = content_pad(ui.available_width());
            let width = ui.available_width();
            // Header: cover, type, big title, meta line.
            let (hrect, _) = ui.allocate_exact_size(vec2(width, 280.0), Sense::hover());
            let p = ui.painter().clone();
            let cs = (hrect.height() - 48.0).min(232.0);
            let img = Rect::from_min_size(pos2(hrect.left() + pad, hrect.bottom() - cs - 24.0), Vec2::splat(cs));
            p.rect_filled(img.translate(vec2(0.0, 4.0)).expand(2.0), 6.0, with_alpha(Color32::BLACK, 0.35));
            if liked {
                liked_cover(&p, img, self.c("accent"), self.c("button-active"));
            } else {
                self.cov(&p, img, &data.img, 6.0, uri.starts_with("spotify:artist:"));
            }
            let tx = img.right() + 24.0;
            let tw = hrect.right() - tx - pad;
            text_clip(&p, pos2(tx, img.top() + 40.0), Align2::LEFT_TOP, &data.sub, regular(14.0), text, tw);
            let title_size = if data.name.chars().count() < 14 { 72.0 } else if data.name.chars().count() < 26 { 48.0 } else { 32.0 };
            text_wrap(&p, pos2(tx, img.top() + 62.0), &data.name, bold(title_size), text, tw, 2);
            let total: f64 = data.tracks.iter().map(|t| t.ms).sum();
            let mut meta = vec![];
            if !data.owner.is_empty() {
                meta.push(data.owner.clone());
            }
            if !data.year.is_empty() {
                meta.push(data.year.clone());
            }
            if !uri.starts_with("spotify:artist:") {
                meta.push(format!("{} songs, {}", data.tracks.len(), fmt_total(total)));
            }
            text_clip(&p, pos2(tx, img.bottom() - 4.0), Align2::LEFT_BOTTOM, &meta.join(" • "), regular(14.0), text, tw);

            // Action bar.
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                let here = self.state.ctx == data.ctx;
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::click());
                play_circle(ui.painter(), r.center(), 56.0, self.c("button"), here && self.state.playing, resp.hovered());
                if resp.clicked() {
                    if here { self.control("toggle", json!(null)) } else { self.play(&data.ctx, None) }
                }
                ui.add_space(16.0);
                let sh = self.state.shuffle;
                if icon_button(ui, Icon::Shuffle, 40.0, 0.7, if sh { self.c("accent") } else { sub }, text, true).on_hover_text("Shuffle").clicked() {
                    self.control("shuffle", json!(null));
                }
                if let Some(d) = (!data.desc.is_empty()).then(|| data.desc.clone()) {
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(strip_html(&d)).color(sub).font(regular(13.0)));
                }
            });
            ui.add_space(16.0);
            let is_artist = uri.starts_with("spotify:artist:");
            if is_artist {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.label(egui::RichText::new("Popular").font(bold(24.0)));
                });
                ui.add_space(8.0);
            }
            let show_album = !uri.starts_with("spotify:album:");
            let show_added = !is_artist && !uri.starts_with("spotify:album:");
            self.track_table(ui, pad, &data.tracks, &data.ctx, show_album, show_added, !is_artist);
            if !data.related.is_empty() {
                ui.add_space(24.0);
                self.shelf(ui, pad, "", "Discography", &data.related.clone());
            }
            ui.add_space(32.0);
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn track_table(&mut self, ui: &mut Ui, pad: f32, tracks: &[Track], ctx: &str, show_album: bool, show_added: bool, header: bool) {
        let text = self.c("text");
        let sub = self.c("subtext");
        let width = ui.available_width() - pad * 2.0;
        let album_col = show_album && width > 640.0;
        let added_col = show_added && width > 900.0;
        let dur_w = 72.0;
        let title_w = if album_col { (width - INDEX_COL - dur_w - if added_col { 160.0 } else { 0.0 }) * 0.55 } else { width - INDEX_COL - dur_w - 16.0 };
        let album_x = INDEX_COL + 16.0 + title_w + 16.0;
        let added_x = width - dur_w - 160.0;
        if header {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            let row = Rect::from_min_size(pos2(r.left() + pad, r.top()), vec2(width, 36.0));
            let p = ui.painter();
            p.text(pos2(row.left() + INDEX_COL / 2.0, row.center().y), Align2::CENTER_CENTER, "#", regular(14.0), sub);
            p.text(pos2(row.left() + INDEX_COL + 16.0, row.center().y), Align2::LEFT_CENTER, "Title", regular(14.0), sub);
            if album_col {
                p.text(pos2(row.left() + album_x, row.center().y), Align2::LEFT_CENTER, "Album", regular(14.0), sub);
            }
            if added_col {
                p.text(pos2(row.left() + added_x, row.center().y), Align2::LEFT_CENTER, "Date added", regular(14.0), sub);
            }
            icons::paint(p, Rect::from_center_size(pos2(row.right() - 36.0, row.center().y), Vec2::splat(16.0)), Icon::Clock, sub);
            p.line_segment([pos2(row.left(), row.bottom()), pos2(row.right(), row.bottom())], Stroke::new(1.0, with_alpha(self.c("border-inactive"), 0.6)));
            ui.add_space(8.0);
        }
        for (i, t) in tracks.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click_and_drag());
            let row = Rect::from_min_size(pos2(r.left() + pad, r.top()), vec2(width, ROW_HEIGHT));
            if !t.uri.is_empty() && t.uri.starts_with("spotify:") {
                let artist = t.artists.first().map(|a| a.name.as_str()).unwrap_or("");
                resp.dnd_set_drag_payload(DragSongs {
                    uris: vec![t.uri.clone()],
                    label: if artist.is_empty() { t.name.clone() } else { format!("{} • {artist}", t.name) },
                });
            }
            let p = ui.painter().clone();
            let current = !t.uri.is_empty() && t.uri == self.state.uri;
            let selected = self.selected.as_deref() == Some(&*format!("{}#{}", t.uri, i));
            if selected {
                p.rect_filled(row, 4.0, self.c("highlight-elevated"));
            } else if resp.hovered() {
                p.rect_filled(row, 4.0, self.c("highlight"));
            }
            let ic = pos2(row.left() + INDEX_COL / 2.0, row.center().y);
            let hover_play = ui.interact(Rect::from_center_size(ic, Vec2::splat(28.0)), ui.scope_id().with(("rp", i, &t.uri)), Sense::click());
            if resp.hovered() || hover_play.hovered() {
                icons::paint(&p, Rect::from_center_size(ic, Vec2::splat(14.0)), if current && self.state.playing { Icon::Pause } else { Icon::Play }, text);
            } else if current && self.state.playing {
                icons::paint(&p, Rect::from_center_size(ic, Vec2::splat(14.0)), Icon::Bars, self.c("accent"));
            } else {
                p.text(ic, Align2::CENTER_CENTER, format!("{}", i + 1), regular(15.0), if current { self.c("accent") } else { sub });
            }
            let mut tx = row.left() + INDEX_COL + 16.0;
            if show_album && !t.img.is_empty() {
                let img = Rect::from_min_size(pos2(tx, row.center().y - 20.0), Vec2::splat(40.0));
                self.cov(&p, img, &t.img, 4.0, false);
                tx = img.right() + 12.0;
            }
            let tw = row.left() + INDEX_COL + 16.0 + title_w - tx;
            let fade = if t.playable { 1.0 } else { 0.45 };
            text_clip(&p, pos2(tx, row.center().y - 2.0), Align2::LEFT_BOTTOM, &t.name, regular(16.0), with_alpha(if current { self.c("accent") } else { text }, fade), tw);
            let artists = t.artists.iter().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ");
            let mut ax = tx;
            if t.explicit {
                let e = Rect::from_min_size(pos2(ax, row.center().y + 4.0), vec2(16.0, 16.0));
                p.rect_filled(e, 2.0, with_alpha(sub, 0.7));
                p.text(e.center(), Align2::CENTER_CENTER, "E", bold(10.0), self.c("main"));
                ax += 22.0;
            }
            text_clip(&p, pos2(ax, row.center().y + 4.0), Align2::LEFT_TOP, &artists, regular(14.0), with_alpha(sub, fade), tw - (ax - tx));
            if album_col {
                text_clip(&p, pos2(row.left() + album_x, row.center().y), Align2::LEFT_CENTER, &t.album.name, regular(14.0), sub, (if added_col { added_x } else { width - dur_w }) - album_x - 16.0);
            }
            if added_col {
                p.text(pos2(row.left() + added_x, row.center().y), Align2::LEFT_CENTER, &t.added, regular(14.0), sub);
            }
            p.text(pos2(row.right() - 24.0, row.center().y), Align2::RIGHT_CENTER, fmt_ms(t.ms), regular(14.0), sub);
            if hover_play.clicked() {
                if current { self.control("toggle", json!(null)) } else { self.play(ctx, Some(t)) }
            } else if resp.double_clicked() {
                self.play(ctx, Some(t));
            } else if resp.clicked() {
                self.selected = Some(format!("{}#{}", t.uri, i));
            }
            let t2 = t.clone();
            resp.context_menu(|ui| {
                if ui.button("Play").clicked() {
                    self.play(ctx, Some(&t2));
                    ui.close();
                }
                if ui.button("Add to queue").clicked() {
                    self.control("queue", json!(t2.uri));
                    self.notify("Added to queue");
                    ui.close();
                }
                ui.separator();
                self.add_to_playlist_menu(ui, &t2.uri, &t2.name);
                self.liked_menu_item(ui, &t2.uri);
                if !t2.uid.is_empty() {
                    if let Some(pl) = self.library.iter().find(|c| c.uri == ctx && c.edit).cloned() {
                        if ui.button("Remove from this playlist").clicked() {
                            self.edit("removeFrom", json!({"playlist": pl.uri, "uri": t2.uri, "uid": t2.uid}), format!("Removed from {}", pl.name), &[&pl.uri]);
                            ui.close();
                        }
                    }
                }
                ui.separator();
                if !t2.album.uri.is_empty() && ui.button("Go to album").clicked() {
                    self.go(Route::Open(t2.album.uri.clone()));
                    ui.close();
                }
                if let Some(a) = t2.artists.iter().find(|a| !a.uri.is_empty()) {
                    if ui.button("Go to artist").clicked() {
                        self.go(Route::Open(a.uri.clone()));
                        ui.close();
                    }
                }
                if ui.button("Copy song link").clicked() {
                    let id = t2.uri.rsplit(':').next().unwrap_or("");
                    ui.ctx().copy_text(format!("https://open.spotify.com/track/{id}"));
                    ui.close();
                }
                self.script_menu_items(ui, &t2.uri);
            });
        }
    }

    fn search_page(&mut self, ui: &mut Ui) {
        let sub = self.c("subtext");
        egui::ScrollArea::vertical().id_salt("search").auto_shrink([false, false]).show(ui, |ui| {
            let pad = content_pad(ui.available_width());
            ui.add_space(20.0);
            let res = match &self.search_res {
                None => {
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.label(egui::RichText::new("Start typing to search Spotify").font(bold(24.0)));
                    });
                    ui.add_space(16.0);
                    let lib: Vec<Card> = self.library.iter().take(12).cloned().collect();
                    self.shelf(ui, pad, "", "From Your Library", &lib);
                    return;
                }
                Some(Err(e)) => {
                    let e = e.clone();
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.label(egui::RichText::new(format!("Search failed: {e}")).color(sub));
                    });
                    return;
                }
                Some(Ok(r)) => r.clone(),
            };
            if res.tracks.is_empty() && res.cards.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.label(egui::RichText::new(format!("No results found for \"{}\"", self.search_q.trim())).font(bold(20.0)));
                });
                return;
            }
            // Top result + songs.
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.label(egui::RichText::new("Songs").font(bold(24.0)));
            });
            ui.add_space(8.0);
            let top: Vec<Track> = res.tracks.iter().take(8).cloned().collect();
            self.track_table(ui, pad, &top, "", true, false, false);
            ui.add_space(24.0);
            for (title, kind) in [("Artists", "artist"), ("Albums", "album"), ("Playlists", "playlist")] {
                let items: Vec<Card> = res.cards.iter().filter(|c| c.kind == kind).cloned().collect();
                self.shelf(ui, pad, "", title, &items);
            }
        });
    }

    fn connect_card(&mut self, ui: &mut Ui) {
        let text = self.c("text");
        let sub = self.c("subtext");
        ui.add_space(ui.available_height() * 0.18);
        ui.vertical_centered(|ui| {
            ui.set_max_width(560.0);
            let (r, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 36.0, self.c("main-elevated"));
            icons::paint(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(30.0)), Icon::Play, self.c("accent"));
            ui.add_space(12.0);
            let installing = self.installing.load(Ordering::SeqCst);
            let starting = installing || self.restart_at.is_some() || self.last_launch.is_some_and(|t| t.elapsed() < Duration::from_secs(40));
            let p = self.player.clone();
            let setup_error = self.install_error.lock().unwrap().clone();
            let step_now = *self.install_step.lock().unwrap();
            let (title, body): (String, String) = match self.conn {
                _ if installing => {
                    let step = step_now.map(|i| player_setup::STEPS.get(i).copied().unwrap_or("")).unwrap_or("");
                    ("Setting up the player…".into(), format!("Now: {step}. Tonebox downloads what is missing and patches Spotify. This can take a few minutes; the player runs hidden afterwards."))
                }
                // Nothing can play until Spotify, Spicetify and its patch are in place.
                _ if !p.ready() && cfg!(target_os = "windows") => {
                    let left: Vec<&str> = p.plan().iter().map(|t| player_setup::STEPS[*t as usize]).collect();
                    (
                        if p.store { "Spotify from the Microsoft Store can't be patched".to_string() } else { "Set up the player".to_string() },
                        format!(
                            "{} Still to do: {}. Tonebox sets up the normal Spotify desktop app (not the Microsoft Store one) and everything else that is missing; what is already there is left alone.",
                            p.problem().unwrap_or_else(|| "The player setup isn't finished.".into()),
                            left.join(", ")
                        ),
                    )
                }
                Conn::Searching | Conn::NoPage => ("Starting the player…".into(), "Tonebox is starting Spotify's player engine in the background. Your library appears here in a moment.".into()),
                _ if starting => ("Starting the player…".into(), "Tonebox is starting Spotify's player engine in the background. Your library appears here in a moment.".into()),
                _ if !p.ready() => ("Install Spotify first".into(), engine::LINUX_INSTALL_HINT.into()),
                _ if engine::spotify_running() => (
                    "Spotify is already open on its own".into(),
                    "Tonebox plays through Spotify's own engine, so your account, the free plan's ads and your Spicetify extensions keep working. The Spotify that's open now wasn't started for Tonebox, so Tonebox can't reach it. Restart it as Tonebox's engine; it runs hidden from then on.".into(),
                ),
                _ => (
                    "Start the player".into(),
                    "Tonebox plays through Spotify's own engine, started hidden in the background, so your account, the free plan's ads and your Spicetify extensions keep working. You won't see Spotify's window.".into(),
                ),
            };
            ui.label(egui::RichText::new(title).font(bold(28.0)).color(text));
            ui.add_space(8.0);
            ui.label(egui::RichText::new(body).font(regular(15.0)).color(sub));
            ui.add_space(12.0);
            if pill(ui, "Send logs to GitHub", self.c("main-elevated"), text, None)
                .on_hover_text("Open the built-in log reporter to send an AI-ready GitHub Issue")
                .clicked()
            {
                self.go(Route::Report);
            }
            ui.add_space(20.0);
            // One button for what has to happen now: the setup, a restart, or a start.
            if (!p.ready() || self.conn == Conn::NoPort) && !starting {
                #[derive(Clone, Copy, PartialEq)]
                enum Next {
                    Setup,
                    Restart,
                    Start,
                }
                let next = if !p.ready() && cfg!(target_os = "windows") {
                    Next::Setup
                } else if engine::spotify_running() {
                    Next::Restart
                } else {
                    Next::Start
                };
                let label = match next {
                    Next::Setup if setup_error.is_some() => "Try again",
                    Next::Setup => "Set up the player",
                    Next::Restart => "Restart Spotify as Tonebox's engine",
                    Next::Start => "Start the player",
                };
                let hover = match next {
                    Next::Setup => "Installs Spotify's normal desktop app, Spicetify, its patch and the Marketplace. Nothing that is already there is touched.",
                    Next::Restart => "Closes the Spotify that's open now (it stops playing) and starts it again, hidden.",
                    Next::Start => "Starts Spotify hidden in the background, ready for Tonebox.",
                };
                let w = if label.len() > 20 { 270.0 } else if label.len() > 10 { 170.0 } else { 120.0 };
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - w).max(0.0) / 2.0);
                    if pill(ui, label, self.c("button"), on(self.c("button")), None).on_hover_text(hover).clicked() {
                        match next {
                            Next::Setup => self.install_engine(),
                            Next::Restart => self.restart_as_engine(),
                            Next::Start => self.start_spotify(true),
                        }
                    }
                });
                if let Some(e) = &setup_error {
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new(e).font(regular(13.0)).color(self.c("notification-error")));
                }
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(format!(
                        "Port {} • launch flags from {}",
                        bridge::port_from_flags(&self.setup.launch_flags),
                        if self.setup.found { "your Spicetify config" } else { "Tonebox defaults" }
                    ))
                    .font(regular(12.0))
                    .color(sub),
                );
            } else {
                ui.spinner();
                ctx_repaint(ui);
            }
        });
    }

    fn start_spotify(&mut self, minimized: bool) {
        self.launched_spotify = true;
        self.last_launch = Some(Instant::now());
        let lean = minimized && self.settings.lean_engine;
        let hidden = minimized && self.settings.hide_engine;
        match bridge::launch_spotify(&self.setup.spotify_path, &self.setup.launch_flags, minimized, lean, hidden, minimized && self.settings.quit_engine) {
            Ok(()) => {
                self.engine_owned = true;
                if minimized && self.settings.hide_engine {
                    self.hide_until = Some(Instant::now() + Duration::from_secs(25));
                }
            }
            Err(e) => self.notify(e),
        }
    }

    /// Restarts a Spotify that runs without Tonebox's connection as Tonebox's engine.
    fn restart_as_engine(&mut self) {
        engine::stop_unconnected();
        self.restart_at = Some(Instant::now() + Duration::from_millis(1800));
        self.notify("Restarting Spotify as Tonebox's engine…");
    }

    /// Sets up Spotify, Spicetify, its patch and the Marketplace (the same steps Tonebox Setup
    /// runs), showing which step is busy and keeping a failure for the card's Try again.
    fn install_engine(&mut self) {
        if self.installing.swap(true, Ordering::SeqCst) {
            return;
        }
        let busy = self.installing.clone();
        let msg = self.install_msg.clone();
        let step_slot = self.install_step.clone();
        let err_slot = self.install_error.clone();
        *err_slot.lock().unwrap() = None;
        std::thread::spawn(move || {
            let step = |i: usize| *step_slot.lock().unwrap() = Some(i);
            let r = engine::install(&step);
            *step_slot.lock().unwrap() = None;
            match r {
                Ok(m) => *msg.lock().unwrap() = Some(m),
                Err(e) => {
                    *err_slot.lock().unwrap() = Some(e.clone());
                    *msg.lock().unwrap() = Some(format!("The player setup stopped: {e}"));
                }
            }
            busy.store(false, Ordering::SeqCst);
        });
    }

    fn show_engine(&mut self) {
        self.hide_until = None;
        self.lean_at = None;
        self.engine_shown = true;
        // On its invisible desktop the engine can't be brought over: restart it in plain sight.
        if engine::on_hidden_desktop() {
            engine::quit(self.port);
            self.restart_visible = true;
            self.restart_at = Some(Instant::now() + Duration::from_millis(2500));
            self.notify("Opening Spotify's own window…");
            return;
        }
        self.bridge.send(Cmd::Lean(false));
        engine::show_windows();
        self.bridge.send(Cmd::WindowState("normal"));
    }

    fn hide_engine(&mut self) {
        self.engine_shown = false;
        if self.settings.lean_engine {
            self.lean_at = Some(Instant::now() + Duration::from_secs(2));
        }
        if engine::hide_windows() == 0 {
            self.bridge.send(Cmd::WindowState("minimized"));
        }
    }

    /// Runs every frame: keeps the engine's windows hidden while they keep appearing.
    fn engine_tick(&mut self, ctx: &egui::Context) {
        if self.screenshot.is_some() {
            return;
        }
        let now = Instant::now();
        if self.mem_at.elapsed() >= Duration::from_secs(3) {
            self.mem_at = now;
            self.mem = engine::memory();
        }
        if self.cache_dirty && self.cache_at.elapsed() >= Duration::from_secs(5) {
            self.cache_dirty = false;
            self.cache_at = now;
            self.save_cache();
        }
        // What the computer has for the player, so the card can tell what is missing.
        if self.player_at.elapsed() >= Duration::from_secs(2) {
            self.player_at = now;
            self.player = Player::detect();
        }
        let done = self.install_msg.lock().unwrap().take();
        if let Some(m) = done {
            self.setup = SpicetifySetup::load();
            self.player = Player::detect();
            self.notify(m);
            self.last_launch = None;
        }
        // Standalone: whenever the engine isn't running, start it (every 30 s at most).
        if self.conn == Conn::NoPort
            && self.settings.auto_start
            && self.restart_at.is_none()
            && !self.installing.load(Ordering::SeqCst)
            && self.last_launch.is_none_or(|t| t.elapsed() > Duration::from_secs(30))
            && engine::installed(&self.setup.spotify_path)
            && self.player.patch_current
            && !engine::spotify_running()
        {
            self.start_spotify(true);
        }
        // Lean engine: undraw its page and free its idle memory, then again every two minutes.
        if let Some(t) = self.lean_at {
            if now >= t && self.conn == Conn::Connected && !self.engine_shown {
                self.bridge.send(Cmd::Lean(true));
                // A forced full collection makes V8 copy every live object, which briefly pushed
                // the engine from ~50 MB to 105-123 MB (measured every 120 s). Only do it while
                // the engine is still loading; later passes just re-assert the lean page, and the
                // watchdog's working-set trim handles the rest.
                if self.lean_round < LEAN_GC_ROUNDS {
                    self.bridge.send(Cmd::Collect);
                }
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_secs(2));
                    engine::trim();
                    engine::trim_self();
                });
                // A freshly started engine keeps loading for a minute or two, so check more often then.
                self.lean_round += 1;
                let next = match self.lean_round { 1 => 20, 2 => 40, 3 => 60, _ => LEAN_EVERY_S };
                self.lean_at = Some(now + Duration::from_secs(next));
            }
            // Wake up exactly when the next lean pass is due, not on a timer.
            if let Some(t) = self.lean_at {
                ctx.request_repaint_after(t.saturating_duration_since(Instant::now()).max(Duration::from_millis(100)));
            }
        }
        if let Some(t) = self.restart_at {
            if Instant::now() >= t {
                self.restart_at = None;
                let visible = std::mem::take(&mut self.restart_visible);
                self.start_spotify(!visible);
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
        // The watchdog thread does the hiding and trimming; this only tells it what's wanted. While
        // Tonebox runs, any Spotify is its engine (it connects to whichever one runs), so its window
        // stays hidden from the very first moment, not only once Tonebox has connected.
        let ours = self.engine_owned || self.conn == Conn::Connected;
        engine::KEEP_HIDDEN.store(self.settings.hide_engine && !self.engine_shown, Ordering::SeqCst);
        // A minimized engine draws nothing; keep it so while it's hidden and connected.
        let keep_min = self.settings.hide_engine && !self.engine_shown && self.conn == Conn::Connected && std::env::var_os("TONEBOX_NO_MINIMIZE").is_none();
        if self.keep_min_sent != keep_min {
            self.keep_min_sent = keep_min;
            self.bridge.send(Cmd::KeepMinimized(keep_min));
        }
        engine::KEEP_LEAN.store(ours && self.settings.lean_engine && !self.engine_shown, Ordering::SeqCst);
    }

    /// The apply that follows an update: Spicetify must not start Spotify itself, because that
    /// window would appear on the person's screen. Tonebox starts the player hidden afterwards.
    fn apply_after_update(&mut self) {
        let mut apply = extensions::apply_command();
        apply.insert(0, "-n".to_string());
        self.start_after_apply = true;
        self.run_cli(vec![apply], "spicetify apply");
    }

    fn run_cli(&mut self, args: Vec<Vec<String>>, label: &str) {
        let Some(cli) = self.setup.cli.clone() else {
            self.notify("The spicetify command wasn't found.");
            return;
        };
        if self.cli_busy.swap(true, Ordering::SeqCst) {
            crate::logger::warn(&format!("{label}: skipped, another spicetify command is still running"));
            self.notify(format!("{label}: wait for the running spicetify command"));
            return;
        }
        let out = self.cli_out.clone();
        let busy = self.cli_busy.clone();
        let label = label.to_string();
        self.notify(format!("{label}…"));
        std::thread::spawn(move || {
            let mut log = String::new();
            let mut ok = true;
            for a in args {
                // The apply step is the one a person looks for in the log, so name it as it is.
                let is_apply = a.iter().any(|s| s == "apply");
                let mut c = std::process::Command::new(&cli);
                c.args(&a).arg("-q");
                // No console window: the person sees the page, not a terminal.
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    c.creation_flags(0x0800_0000);
                }
                match c.output() {
                    Ok(o) => {
                        ok &= o.status.success();
                        let out = String::from_utf8_lossy(&o.stdout).to_string();
                        let err = String::from_utf8_lossy(&o.stderr).to_string();
                        let why = err.lines().rev().chain(out.lines().rev()).find(|l| !l.trim().is_empty()).map(|l| l.trim().to_string()).unwrap_or_default();
                        if is_apply {
                            if o.status.success() {
                                crate::logger::info("spicetify apply: done");
                            } else {
                                crate::logger::error(&format!("spicetify apply failed: {why}"));
                            }
                        } else if !o.status.success() {
                            // The step before apply (the config line) has to fail with its reason too.
                            crate::logger::error(&format!("spicetify {} failed: {why}", a.join(" ")));
                        }
                        log.push_str(&out);
                        log.push_str(&err);
                    }
                    Err(e) => {
                        ok = false;
                        if is_apply {
                            crate::logger::error(&format!("spicetify apply failed: {e}"));
                        } else {
                            crate::logger::error(&format!("spicetify {} failed: {e}", a.join(" ")));
                        }
                        log.push_str(&e.to_string());
                    }
                }
            }
            let last = log.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
            *out.lock().unwrap() = Some(if ok { format!("{label}: done") } else { format!("{label} failed: {last}") });
            busy.store(false, Ordering::SeqCst);
        });
    }

    /// Asks Spotify's own page what the Marketplace installed there, so a file that went missing can
    /// be put back from the link the Marketplace used.
    fn ask_marketplace_urls(&mut self, ctx: egui::Context) {
        let port = self.port;
        let slot = self.mp_urls.clone();
        std::thread::spawn(move || {
            let text = engine::eval_page(port, extensions::MARKETPLACE_JS).unwrap_or_default();
            let map = serde_json::from_str::<serde_json::Value>(&text).map(|v| extensions::urls_from_export(&v)).unwrap_or_default();
            if !map.is_empty() {
                *slot.lock().unwrap() = Some(map);
            }
            ctx.request_repaint();
        });
    }

    /// Puts an extension's file back, then adds it to Spicetify. Tonebox's own file wins when it
    /// carries one; otherwise the link the Marketplace used is downloaded.
    fn install_extension(&mut self, file: String, url: Option<String>, ctx: egui::Context) {
        if self.ext_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        self.notify(format!("Installing {file}…"));
        let busy = self.ext_busy.clone();
        let done = self.ext_done.clone();
        std::thread::spawn(move || {
            let res = match extensions::bundled(&file) {
                Some(js) => extensions::install(&extensions::dir(), &file, js).map(|_| ()),
                None => match url {
                    Some(url) => extensions::download(&url).and_then(|js| extensions::install(&extensions::dir(), &file, &js).map(|_| ())),
                    None => Err("Tonebox has no link for this one".to_string()),
                },
            };
            // The reason a file did not arrive belongs in the log, next to the apply that follows it.
            if let Err(e) = &res {
                crate::logger::error(&format!("{file} was not installed: {e}"));
            }
            *done.lock().unwrap() = Some((file, res));
            busy.store(false, Ordering::SeqCst);
            ctx.request_repaint();
        });
    }

    /// Takes an extension out of Spicetify's list, and deletes its file only when Tonebox could put
    /// that file back (its own copy, or the Marketplace's link). A file Tonebox cannot restore stays
    /// where it is, so Remove never throws away an extension for good.
    fn remove_extension(&mut self, file: String, url: Option<String>) {
        let recoverable = extensions::bundled(&file).is_some() || url.is_some();
        if recoverable {
            match extensions::remove(&extensions::dir(), &file) {
                Ok(true) => crate::logger::info(&format!("{file} deleted from {}", extensions::dir().display())),
                Ok(false) => crate::logger::info(&format!("{file} had no file in {}: taking it out of Spicetify's list only", extensions::dir().display())),
                Err(e) => {
                    crate::logger::error(&format!("{file} was not removed: {e}"));
                    self.notify(format!("Could not remove {file}: {e}"));
                    return;
                }
            }
        } else {
            // Stock files live in Spicetify's own install folder, not in the folder Tonebox writes to.
            let p = extensions::dir().join(&file);
            if p.exists() {
                crate::logger::info(&format!("{file} stays at {}: Tonebox has no copy to put it back", p.display()));
            } else {
                crate::logger::info(&format!("{file}: taken out of Spicetify's list, its file is left where Spicetify keeps it"));
            }
        }
        self.notify(format!("Removing {file}…"));
        self.setup = SpicetifySetup::load();
        self.run_cli(extensions::change_steps(&file, false), "Taking it out of Spotify");
    }

    /// The person's own CSS and JavaScript: editors, what was applied, the script's output, and a
    /// reference of what Tonebox understands.
    fn customize_page(&mut self, ui: &mut Ui) {
        let text = self.c("text");
        let sub = self.c("subtext");
        let card = with_alpha(self.c("main-elevated"), 0.9);
        let accent = self.c("accent");
        let err = self.c("notification-error");
        self.header_gradient(ui, accent, 220.0);
        egui::ScrollArea::vertical().id_salt("customize").auto_shrink([false, false]).show(ui, |ui| {
            let pad = content_pad(ui.available_width());
            let w = ui.available_width() - pad * 2.0;
            ui.add_space(28.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Customize").font(bold(48.0)).color(text));
                    ui.label(egui::RichText::new("Your own CSS for Tonebox's look, and your own JavaScript for new menu items, buttons and behaviour. Both are kept as files in Tonebox's settings folder, so any editor works too.").font(regular(14.0)).color(sub));
                    ui.label(egui::RichText::new("Want an AI to make one? Point your AI agent at this folder (Open folder, or Copy folder path): its AGENTS.md explains everything Tonebox supports, with working examples.").font(regular(14.0)).color(sub));
                });
            });
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.spacing_mut().item_spacing.x = 8.0;
                let el = self.c("main-elevated");
                for (i, label) in ["CSS", "JavaScript", "Reference"].iter().enumerate() {
                    if chip(ui, label, self.custom_tab == i as u8, el, text, text).clicked() {
                        self.custom_tab = i as u8;
                    }
                }
                ui.add_space(12.0);
                if ui.add(egui::Button::new(egui::RichText::new("Open folder").font(regular(13.0)).color(text)).frame(false)).clicked() {
                    let _ = std::fs::create_dir_all(custom::dir());
                    let _ = std::process::Command::new(if cfg!(target_os = "windows") { "explorer" } else { "xdg-open" }).arg(custom::dir()).spawn();
                }
                if ui.add(egui::Button::new(egui::RichText::new("Copy folder path").font(regular(13.0)).color(text)).frame(false)).clicked() {
                    custom::write_agents_guide();
                    ui.ctx().copy_text(custom::dir().display().to_string());
                    self.notify("Folder path copied");
                }
            });
            ui.add_space(14.0);
            let editor_font = mono(13.0);
            match self.custom_tab {
                0 => {
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        let mut use_css = self.settings.custom_css;
                        if ui.checkbox(&mut use_css, egui::RichText::new("Use my CSS").font(regular(14.0)).color(text)).changed() {
                            self.settings.custom_css = use_css;
                            self.save_settings();
                            self.restyle = true;
                        }
                        let dirty = self.css_text != self.css_saved || !custom::css_path().exists();
                        if ui.add_enabled(dirty, egui::Button::new(egui::RichText::new("Save and apply  (Ctrl+S)").font(bold(13.0)).color(on(accent))).fill(accent).corner_radius(14)).clicked() {
                            self.save_css();
                        }
                        if ui.add_enabled(self.css_text != self.css_saved, egui::Button::new("Undo changes").frame(false)).clicked() {
                            self.css_text = self.css_saved.clone();
                        }
                        if ui.add(egui::Button::new("Insert example").frame(false)).clicked() {
                            self.css_text = custom::CSS_EXAMPLE.to_string();
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        let r = ui.add(egui::TextEdit::multiline(&mut self.css_text).code_editor().font(editor_font.clone()).desired_rows(22).desired_width(w).background_color(card));
                        if r.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
                            self.save_css();
                        }
                    });
                    ui.add_space(10.0);
                    let info = self.css_info.clone();
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.vertical(|ui| {
                            let applied = if !self.settings.custom_css { "Your CSS is switched off.".to_string() } else if info.applied.is_empty() { "Nothing applied yet.".to_string() } else { format!("Applied: {}.", info.applied.join(", ")) };
                            ui.label(egui::RichText::new(applied).font(regular(13.0)).color(text));
                            for u in info.unsupported.iter().take(30) {
                                ui.label(egui::RichText::new(format!("Not used: {u}")).font(regular(12.0)).color(sub));
                            }
                        });
                    });
                }
                1 => {
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.label(egui::RichText::new("Your script runs inside Spotify's engine with access to your Spotify account, just like a Spicetify extension. Only run code you understand or trust.").font(regular(13.0)).color(sub));
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        let mut run_js = self.settings.custom_js;
                        if ui.checkbox(&mut run_js, egui::RichText::new("Run my script").font(regular(14.0)).color(text)).changed() {
                            self.settings.custom_js = run_js;
                            self.save_settings();
                            if run_js { self.start_script() } else { self.stop_script() }
                        }
                        let dirty = self.js_text != self.js_saved || !custom::js_path().exists();
                        if ui.add_enabled(dirty, egui::Button::new(egui::RichText::new("Save and run  (Ctrl+S)").font(bold(13.0)).color(on(accent))).fill(accent).corner_radius(14)).clicked() {
                            self.save_js();
                        }
                        if ui.add_enabled(self.settings.custom_js, egui::Button::new("Run again").frame(false)).clicked() {
                            self.start_script();
                        }
                        if ui.add_enabled(self.js_text != self.js_saved, egui::Button::new("Undo changes").frame(false)).clicked() {
                            self.js_text = self.js_saved.clone();
                        }
                        if ui.add(egui::Button::new("Insert example").frame(false)).clicked() {
                            self.js_text = custom::JS_EXAMPLE.to_string();
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        let r = ui.add(egui::TextEdit::multiline(&mut self.js_text).code_editor().font(editor_font.clone()).desired_rows(20).desired_width(w).background_color(card));
                        if r.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
                            self.save_js();
                        }
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        let status = match (&self.script_status, self.settings.custom_js) {
                            (_, false) => "Not running.".to_string(),
                            (None, true) => if self.conn == Conn::Connected { "Starting...".into() } else { "Runs once Spotify's engine is connected.".into() },
                            (Some(Ok(())), true) => format!("Running: {} menu item(s), {} button(s).", self.script_menu.len(), self.script_buttons.len()),
                            (Some(Err(e)), true) => format!("Stopped with an error: {e}"),
                        };
                        ui.label(egui::RichText::new(status).font(bold(13.0)).color(text));
                        if ui.add_enabled(!self.script_log.is_empty(), egui::Button::new("Clear output").frame(false)).clicked() {
                            self.script_log.clear();
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        Frame::new().fill(card).corner_radius(6).inner_margin(Margin::same(10)).show(ui, |ui| {
                            ui.set_width(w - 20.0);
                            ui.set_min_height(80.0);
                            if self.script_log.is_empty() {
                                ui.label(egui::RichText::new("Output from Tonebox.log() and console.log() shows up here.").font(editor_font.clone()).color(sub));
                            }
                            for (kind, line) in self.script_log.iter().rev().take(80).collect::<Vec<_>>().into_iter().rev() {
                                let col = match kind.as_str() { "error" => err, "warn" => mix(text, err, 0.4), "info" => sub, _ => text };
                                ui.label(egui::RichText::new(line).font(editor_font.clone()).color(col));
                            }
                        });
                    });
                }
                _ => {
                    let rows: Vec<(String, String)> = vec![
                        (":root { --spice-<name>: <colour>; }".into(), "Any of the colours below. Colours: #rgb, #rrggbb, #rrggbbaa, rgb(), rgba() or a common name.".into()),
                        ("--spice-rgb-<name>: r, g, b".into(), "The same, written the way Spicetify's colors.css does.".into()),
                        ("--tonebox-zoom: 1.2  (or zoom: 120%)".into(), "Makes everything bigger or smaller.".into()),
                        ("body { font-family: \"Name\", ... }".into(), "The first installed font in the list becomes Tonebox's font.".into()),
                        ("--tonebox-mono-font: \"Name\"".into(), "The font for times and code.".into()),
                        ("body { background; color }".into(), "Main background and text colour.".into()),
                        (".Root__main-view, .Root__nav-bar, .Root__right-sidebar { background-color }".into(), "The three panels; they share one colour (--spice-main).".into()),
                        (".Root__top-container, .Root__now-playing-bar { background-color }".into(), "The window behind the panels and the player bar; one colour (--spice-sidebar).".into()),
                        (".main-card-card { background-color }".into(), "Cards and empty covers (--spice-card).".into()),
                        ("Tonebox.addSongMenuItem(label, uri => ...)".into(), "Adds an item to every song's right-click menu.".into()),
                        ("Tonebox.addButton(label, () => ...)".into(), "Adds a button under Scripts in the top bar.".into()),
                        ("Tonebox.notify(text)".into(), "Shows a notice in Tonebox.".into()),
                        ("Tonebox.log(...) / console.log(...)".into(), "Writes to the output on the JavaScript tab.".into()),
                        ("Tonebox.setColor(name, colour) / resetColors()".into(), "Changes a Tonebox colour while the script runs.".into()),
                        ("Tonebox.onUnload(() => ...)".into(), "Runs before the script is stopped or run again; remove your listeners here.".into()),
                        ("Spicetify.Player, Spicetify.Platform, ...".into(), "Everything Spicetify extensions can use.".into()),
                    ];
                    for (k, v) in rows {
                        ui.horizontal(|ui| {
                            ui.add_space(pad);
                            ui.vertical(|ui| {
                                ui.label(egui::RichText::new(k).font(mono(13.0)).color(text));
                                ui.label(egui::RichText::new(v).font(regular(13.0)).color(sub));
                            });
                        });
                        ui.add_space(8.0);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.label(egui::RichText::new("Colour names (now)").font(bold(16.0)).color(text));
                    });
                    ui.add_space(6.0);
                    for (k, _) in crate::spicetify::SPICE_KEYS {
                        let c = self.c(k);
                        ui.horizontal(|ui| {
                            ui.add_space(pad);
                            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                            ui.painter().rect_filled(r, 4.0, c);
                            ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, with_alpha(sub, 0.5)), egui::StrokeKind::Inside);
                            let hex = format!("--spice-{k}: #{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
                            ui.label(egui::RichText::new(hex).font(mono(13.0)).color(text));
                        });
                    }
                }
            }
            ui.add_space(40.0);
        });
    }

    /// The Extensions page: every extension Tonebox knows, grouped by what it needs from the
    /// person, with a Dutch summary, its real state and the one action that helps.
    fn extensions_page(&mut self, ui: &mut Ui) {
        // A download that finished goes into Spicetify's list at once.
        let downloaded = self.ext_done.lock().unwrap().take();
        if let Some((file, res)) = downloaded {
            match res {
                Ok(()) => {
                    crate::logger::info(&format!("{file} installed into {}", extensions::dir().display()));
                    self.setup = SpicetifySetup::load();
                    self.mp_asked = false;
                    self.run_cli(extensions::change_steps(&file, true), &format!("Adding {file} to Spotify"));
                }
                Err(e) => self.notify(format!("{file} was not installed: {e}")),
            }
        }
        let text = self.c("text");
        let sub = self.c("subtext");
        let card = with_alpha(self.c("main-elevated"), 0.55);
        let accent = self.c("accent");
        let error = self.c("notification-error");
        self.header_gradient(ui, accent, 220.0);
        egui::ScrollArea::vertical().id_salt("extensions").auto_shrink([false, false]).show(ui, |ui| {
            let pad = content_pad(ui.available_width());
            let inner_w = (ui.available_width() - pad * 2.0).max(320.0);
            ui.add_space(30.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_max_width(640.0);
                    ui.label(egui::RichText::new("Extensions").font(bold(46.0)).color(text));
                    ui.add(egui::Label::new(egui::RichText::new("Spicetify extensions run inside Spotify's engine, the hidden page Tonebox drives. A row says installed only when its file is really there; Tonebox puts it back or takes it out for you.").font(regular(14.0)).color(sub)).wrap());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill(ui, "Themes", Color32::TRANSPARENT, text, Some(sub)).clicked() {
                        self.go(Route::Spicetify);
                    }
                });
            });
            ui.add_space(18.0);

            let live: Vec<String> = self.info.as_ref().map(|i| i.extensions.clone()).unwrap_or_default();
            let urls = self.mp_urls.lock().unwrap().clone().unwrap_or_default();
            if !self.mp_asked {
                self.mp_asked = true;
                self.ask_marketplace_urls(ui.ctx().clone());
            }
            let rows = extensions::rows(&self.setup, &live, &urls);
            let on_count = rows.iter().filter(|r| r.installed() && r.enabled).count();
            let off = rows.iter().filter(|r| r.installed() && !r.enabled).count();
            let missing = rows.iter().filter(|r| !r.installed()).count();
            ui.horizontal(|ui| {
                ui.add_space(pad);
                for (n, label, colour) in [(on_count, "on in Spotify", accent), (off, "installed, off", text), (missing, "not installed", if missing > 0 { error } else { text })] {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(n.to_string()).font(bold(24.0)).color(colour));
                        ui.label(egui::RichText::new(label).font(regular(12.0)).color(sub));
                    });
                    ui.add_space(28.0);
                }
            });
            ui.add_space(20.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_space(pad);
                let cli = self.setup.cli.is_some();
                if pill(ui, if self.cli_busy.load(Ordering::SeqCst) { "Working…" } else { "Apply changes to Spotify" }, self.c("button"), on(self.c("button")), None)
                    .on_hover_text("Runs `spicetify apply`; Spotify restarts and Tonebox reconnects by itself.")
                    .clicked()
                {
                    self.run_cli(vec![extensions::apply_command()], "spicetify apply");
                }
                if pill(ui, "Show Spotify's engine window", Color32::TRANSPARENT, text, Some(sub)).on_hover_text("For settings that only exist inside Spotify.").clicked() {
                    self.show_engine();
                }
                if pill(ui, "Hide it again", Color32::TRANSPARENT, text, Some(sub)).clicked() {
                    self.hide_engine();
                }
                if !cli {
                    ui.label(egui::RichText::new("Spicetify's command was not found, so extensions cannot be switched.").font(regular(12.0)).color(error));
                }
            });
            ui.add_space(22.0);

            let ext_busy = self.ext_busy.load(Ordering::SeqCst);
            let mut toggles: Vec<(String, bool)> = vec![];
            let mut install: Option<(String, Option<String>)> = None;
            let mut remove: Option<(String, Option<String>)> = None;
            let groups: [(&str, fn(&extensions::Row) -> bool); 4] = [
                ("Needs a file", |r| !r.installed()),
                ("Update available", |r| r.installed() && r.stale),
                ("On in Spotify", |r| r.installed() && !r.stale && r.enabled),
                ("Off", |r| r.installed() && !r.stale && !r.enabled),
            ];
            for (group, keep) in groups {
                let list: Vec<&extensions::Row> = rows.iter().filter(|r| keep(r)).collect();
                if list.is_empty() {
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.label(egui::RichText::new(group).font(bold(16.0)).color(text));
                    ui.label(egui::RichText::new(list.len().to_string()).font(regular(12.0)).color(sub));
                });
                ui.add_space(6.0);
                for r in list {
                    let confirm = self.ext_confirm_remove.as_deref() == Some(r.file.as_str());
                    let (word, colour) = if !r.installed() {
                        ("Not installed", error)
                    } else if r.stale {
                        ("Installed · update ready", accent)
                    } else if r.state() == extensions::State::On {
                        ("Installed · on in Spotify", accent)
                    } else {
                        ("Installed · off in Spotify", sub)
                    };
                    Frame::NONE.inner_margin(Margin { left: pad as i8, right: 0, top: 0, bottom: 0 }).show(ui, |ui| {
                        Frame::new().fill(if !r.installed() { with_alpha(self.c("main-elevated"), 0.85) } else { card }).corner_radius(10).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                            ui.set_width(inner_w - 32.0);
                            ui.horizontal(|ui| {
                                let (dot, _) = ui.allocate_exact_size(vec2(12.0, 38.0), Sense::hover());
                                ui.painter().circle_filled(dot.center(), 3.5, colour);
                                ui.add_space(2.0);
                                ui.vertical(|ui| {
                                    ui.set_max_width((inner_w - 260.0).min(560.0).max(220.0));
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(&r.title).font(bold(15.0)).color(text));
                                        ui.label(egui::RichText::new(r.origin.label()).font(regular(11.0)).color(with_alpha(sub, 0.9)));
                                        ui.label(egui::RichText::new(word).font(regular(11.0)).color(colour));
                                    });
                                    ui.add(egui::Label::new(egui::RichText::new(&r.summary).font(regular(13.0)).color(sub)).wrap());
                                    if let Some(note) = r.notice {
                                        ui.add_space(2.0);
                                        ui.add(egui::Label::new(egui::RichText::new(note).font(regular(12.0)).italics().color(with_alpha(text, 0.75))).wrap());
                                    }
                                    ui.label(egui::RichText::new(&r.file).font(mono(10.0)).color(with_alpha(sub, 0.55)));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if r.stale {
                                        let resp = pill(ui, if ext_busy { "Updating…" } else { "Update" }, accent, on(accent), None)
                                            .on_hover_text("Writes Tonebox's own version over this file and restarts Spotify");
                                        if resp.clicked() && !ext_busy {
                                            install = Some((r.file.clone(), r.url.clone()));
                                        }
                                    }
                                    if r.installed() {
                                        let label = if confirm { "Click again: remove" } else { "Remove" };
                                        let fg = if confirm { error } else { text };
                                        if pill(ui, label, Color32::TRANSPARENT, fg, Some(sub))
                                            .on_hover_text("Takes it out of Spicetify's list and runs spicetify apply. Its file is deleted only when Tonebox or the Marketplace can put it back.")
                                            .clicked()
                                        {
                                            remove = Some((r.file.clone(), r.url.clone()));
                                        }
                                    } else if r.fixable() {
                                        let label = if ext_busy { "Installing…" } else { "Install" };
                                        let resp = pill(ui, label, accent, on(accent), None);
                                        let resp = if r.bundled {
                                            resp.on_hover_text("Writes Tonebox's own file, adds it to Spicetify and runs spicetify apply")
                                        } else {
                                            resp.on_hover_text("Downloads it from the link the Marketplace used, adds it to Spicetify and runs spicetify apply")
                                        };
                                        if resp.clicked() && !ext_busy {
                                            install = Some((r.file.clone(), r.url.clone()));
                                        }
                                    } else {
                                        // Tonebox has neither a file nor a link, so a button that installs
                                        // would do nothing. This one opens where it can be installed.
                                        if pill(ui, "Open Marketplace", Color32::TRANSPARENT, text, Some(sub))
                                            .on_hover_text("Tonebox has no file or link for this one: the Marketplace in Spotify's window can install it")
                                            .clicked()
                                        {
                                            self.show_engine();
                                        }
                                    }
                                    if r.installed() {
                                        let can_toggle = self.setup.cli.is_some();
                                        if let Some(next) = switch(ui, r.enabled, can_toggle, accent, sub) {
                                            toggles.push((r.file.clone(), next));
                                        }
                                    }
                                });
                            });
                        });
                    });
                    ui.add_space(6.0);
                }
                ui.add_space(14.0);
            }

            if !toggles.is_empty() {
                let mut cmds: Vec<Vec<String>> = vec![];
                for (file, is_on) in &toggles {
                    cmds.extend(extensions::change_steps(file, *is_on));
                }
                self.run_cli(cmds, "Updating Spicetify's extension list");
            }
            if let Some((file, url)) = install {
                let can = url.is_some() || extensions::bundled(&file).is_some();
                if can {
                    self.install_extension(file, url, ui.ctx().clone());
                } else {
                    crate::logger::warn(&format!("{file} was not installed: Tonebox has no file or link for it"));
                    self.notify("The Marketplace has this one: open it in Spotify's window and press Install there.");
                    self.show_engine();
                }
            }
            if let Some((file, url)) = remove {
                if self.ext_confirm_remove.as_deref() == Some(file.as_str()) {
                    self.ext_confirm_remove = None;
                    self.remove_extension(file, url);
                } else {
                    self.ext_confirm_remove = Some(file);
                }
            }

            ui.horizontal_wrapped(|ui| {
                ui.add_space(pad);
                let s = &mut self.settings;
                let a = ui.checkbox(&mut s.auto_start, "Start Spotify's engine by itself when Tonebox opens").changed();
                let b = ui.checkbox(&mut s.hide_engine, if cfg!(target_os = "windows") { "Keep Spotify's own window hidden" } else { "Keep Spotify's own window hidden (Windows only)" }).changed();
                let c = ui.checkbox(&mut s.quit_engine, "Close the engine when Tonebox closes").changed();
                let d = ui.checkbox(&mut s.lean_engine, "Lean engine (less RAM; its own window shows blank until you open it here)").changed();
                if a || b || c || d {
                    self.save_settings();
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.label(egui::RichText::new("Tonebox installeert alleen de extensie waarvan je zelf op Install drukt.").font(regular(12.0)).color(with_alpha(sub, 0.8)));
            });
            ui.add_space(40.0);
        });
    }

    fn spicetify_page(&mut self, ui: &mut Ui) {
        // A downloaded extension is on disk: put it in Spicetify's list and apply.
        let downloaded = self.ext_done.lock().unwrap().take();
        if let Some((file, res)) = downloaded {
            match res {
                Ok(()) => {
                    crate::logger::info(&format!("{file} installed into {}", extensions::dir().display()));
                    self.setup = SpicetifySetup::load();
                    self.mp_asked = false;
                    self.run_cli(extensions::change_steps(&file, true), &format!("Adding {file} to Spotify"));
                }
                Err(e) => self.notify(format!("{file} was not installed: {e}")),
            }
        }
        let text = self.c("text");
        let sub = self.c("subtext");
        let card = with_alpha(self.c("main-elevated"), 0.9);
        let accent = self.c("accent");
        self.header_gradient(ui, accent, 260.0);
        egui::ScrollArea::vertical().id_salt("spicetify").auto_shrink([false, false]).show(ui, |ui| {
            let pad = content_pad(ui.available_width());
            ui.add_space(28.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Spicetify").font(bold(56.0)).color(text));
                    let live = self.info.as_ref().map(|i| format!("Spotify {} • Spicetify {} • {} plan", i.spotify, i.spicetify, i.product)).unwrap_or_else(|| {
                        if self.setup.found { format!("Spicetify {} (Spotify not connected)", self.setup.version) } else { "Spicetify config not found".into() }
                    });
                    ui.label(egui::RichText::new(live).font(regular(14.0)).color(text));
                });
            });
            ui.add_space(24.0);
            let inner_w = (ui.available_width() - pad * 2.0).max(300.0);

            // --- Themes
            section(ui, pad, "Themes", "Colours come from each theme's color.ini; user.css adds its fonts and any colours it sets on :root. Edits to those files show up here live.", text, sub);
            let (cur_t, cur_s) = self.active_theme();
            let mut themes = self.setup.themes.clone();
            themes.sort_by_key(|t| (t.name != cur_t, t.name != self.setup.current_theme, t.name.to_lowercase()));
            for t in &themes {
                Frame::NONE.inner_margin(Margin { left: pad as i8, right: 0, top: 0, bottom: 0 }).show(ui, |ui| {
                    Frame::new().fill(card).corner_radius(8).inner_margin(Margin::same(16)).show(ui, |ui| {
                        ui.set_width(inner_w - 32.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&t.name).font(bold(18.0)).color(text));
                            if t.name == self.setup.current_theme {
                                badge(ui, "in Spotify", accent);
                            }
                            if t.has_css {
                                badge(ui, "user.css", sub);
                            }
                            if !t.fonts.is_empty() {
                                badge(ui, &t.fonts[0], sub);
                            }
                        });
                        if !t.note.is_empty() {
                            ui.label(egui::RichText::new(&t.note).font(regular(13.0)).color(sub));
                        }
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for (scheme, _) in &t.schemes {
                                let pal = self.setup.palette(&t.name, scheme);
                                let active = cur_t == t.name && cur_s == *scheme;
                                let (r, resp) = ui.allocate_exact_size(vec2(200.0, 56.0), Sense::click());
                                let p = ui.painter();
                                p.rect_filled(r, 8.0, pal.get("main"));
                                p.rect_stroke(r, 8.0, Stroke::new(if active { 2.0 } else { 1.0 }, if active { accent } else if resp.hovered() { text } else { with_alpha(sub, 0.4) }), StrokeKind::Inside);
                                for (i, k) in ["sidebar", "card", "accent", "button", "text", "subtext"].iter().enumerate() {
                                    p.circle_filled(pos2(r.left() + 16.0 + i as f32 * 14.0, r.top() + 18.0), 6.0, pal.get(k));
                                }
                                text_clip(p, pos2(r.left() + 10.0, r.bottom() - 8.0), Align2::LEFT_BOTTOM, scheme, regular(13.0), pal.get("text"), 180.0);
                                if resp.on_hover_text("Use in Tonebox").clicked() {
                                    self.settings.theme = t.name.clone();
                                    self.settings.scheme = scheme.clone();
                                    self.settings.follow_spicetify = t.name == self.setup.current_theme && *scheme == self.setup.color_scheme;
                                    self.save_settings();
                                    let ctx = ui.ctx().clone();
                                    self.apply_theme(&ctx);
                                }
                            }
                        });
                    });
                });
                ui.add_space(8.0);
            }
            ui.horizontal(|ui| {
                ui.add_space(pad);
                let differs = cur_t != self.setup.current_theme || cur_s != self.setup.color_scheme;
                if differs {
                    let key = format!("{cur_t}/{cur_s}");
                    let label = if self.confirm_apply.as_deref() == Some(&key) { "Click again: Spotify restarts" } else { "Use this theme in Spotify too" };
                    if pill(ui, label, self.c("button"), on(self.c("button")), None).clicked() {
                        if self.confirm_apply.as_deref() == Some(&key) {
                            self.confirm_apply = None;
                            self.run_cli(
                                vec![vec!["config".into(), "current_theme".into(), cur_t.clone(), "color_scheme".into(), cur_s.clone()], vec!["apply".into()]],
                                "Applying the theme to Spotify",
                            );
                        } else {
                            self.confirm_apply = Some(key);
                        }
                    }
                    if pill(ui, "Follow Spotify's theme", Color32::TRANSPARENT, text, Some(sub)).clicked() {
                        self.settings.follow_spicetify = true;
                        self.save_settings();
                        let ctx = ui.ctx().clone();
                        self.apply_theme(&ctx);
                    }
                } else {
                    ui.label(egui::RichText::new("Tonebox follows the theme Spicetify gives Spotify.").color(sub));
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                let mut g = self.settings.cover_glow;
                if ui.checkbox(&mut g, "Cover glow behind the panels (a native take on TOVIE://PRISM's Luminous mode)").changed() {
                    self.settings.cover_glow = g;
                    self.save_settings();
                }
            });
            ui.add_space(28.0);

            // --- Extensions (the full list has its own page; this is the way in)
            let live: Vec<String> = self.info.as_ref().map(|i| i.extensions.clone()).unwrap_or_default();
            let urls = self.mp_urls.lock().unwrap().clone().unwrap_or_default();
            let ext_rows = extensions::rows(&self.setup, &live, &urls);
            let installed = ext_rows.iter().filter(|r| r.installed()).count();
            let on_count = ext_rows.iter().filter(|r| r.installed() && r.enabled).count();
            let attention = ext_rows.iter().filter(|r| r.attention()).count();
            section(ui, pad, "Extensions", "Spicetify extensions run inside Spotify's engine. The Extensions page says which ones are really there, explains each one in Dutch, and installs or removes it.", text, sub);
            Frame::NONE.inner_margin(Margin { left: pad as i8, right: 0, top: 0, bottom: 0 }).show(ui, |ui| {
                Frame::new().fill(card).corner_radius(10).inner_margin(Margin::symmetric(18, 16)).show(ui, |ui| {
                    ui.set_width(inner_w - 36.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(format!("{on_count} of {installed} installed extensions are on")).font(bold(17.0)).color(text));
                            let note = if attention == 0 { "Everything is in place.".to_string() } else if attention == 1 { "1 row needs a look.".to_string() } else { format!("{attention} rows need a look.") };
                            ui.label(egui::RichText::new(note).font(regular(13.0)).color(if attention == 0 { sub } else { self.c("notification-error") }));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if pill(ui, "Open extensions", self.c("button"), on(self.c("button")), None).clicked() {
                                self.go(Route::Extensions);
                            }
                        });
                    });
                });
            });
            ui.add_space(28.0);
            section(ui, pad, "Custom apps", "Custom apps are full pages inside Spotify; open them from Spotify's window.", text, sub);
            ui.horizontal_wrapped(|ui| {
                ui.add_space(pad);
                let apps = self.info.as_ref().map(|i| i.apps.clone()).unwrap_or_else(|| self.setup.custom_apps.clone());
                for a in apps {
                    badge(ui, &a, text);
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                if pill(ui, "Show Spotify's engine window", Color32::TRANSPARENT, text, Some(sub)).on_hover_text("For custom apps and settings that only exist inside Spotify.").clicked() {
                    self.show_engine();
                }
                if pill(ui, "Hide it again", Color32::TRANSPARENT, text, Some(sub)).clicked() {
                    self.hide_engine();
                }
            });
            ui.add_space(28.0);
            section(ui, pad, "Tonebox updates", "Tonebox checks GitHub Releases (GekkeTovie/tonebox), verifies the SHA-256 checksum, and runs Tonebox Setup so your settings stay intact.", text, sub);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                let checking = self.update_check.is_some();
                if pill(ui, if checking { "Checking…" } else { "Check for updates" }, self.c("button"), on(self.c("button")), None).clicked() && !checking {
                    self.update_status = "Checking GitHub for updates…".into();
                    self.update_check = Some(updater::spawn_check(ui.ctx().clone(), true));
                }
                if let Some(rel) = self.update_available.clone() {
                    if pill(ui, &format!("Install v{}", rel.version), self.c("accent"), on(self.c("accent")), None).clicked() {
                        self.update_dialog_open = true;
                    }
                }
                ui.add_space(8.0);
                ui.label(egui::RichText::new(&self.update_status).font(regular(13.0)).color(sub));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                if ui.checkbox(&mut self.settings.auto_check_updates, "Check for Tonebox updates on startup").changed() {
                    self.save_settings();
                }
            });
            ui.add_space(28.0);
            section(ui, pad, "Ads", "On the free plan Spotify plays its ads in its own engine. Tonebox never skips, mutes or hides that audio; during an ad it shows a plain \"Advertisement\" line instead of the ad's pictures.", text, sub);
            ui.add_space(40.0);
        });
    }

    // ------------------------------------------------------------ right panel
    fn right_panel(&mut self, ui: &mut Ui) {
        // Drag the left edge to resize (like Spotify's LayoutResizer).
        let edge = ui.max_rect();
        let handle = Rect::from_min_max(pos2(edge.left() - PANEL_GAP, edge.top()), pos2(edge.left() + 2.0, edge.bottom()));
        let h = ui.interact(handle, ui.scope_id().with("npv-resize"), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if h.dragged() {
            self.settings.right_w = (self.settings.right_w - h.drag_delta().x).clamp(280.0, 520.0);
        }
        if h.drag_stopped() {
            self.save_settings();
        }
        ui.set_clip_rect(edge.expand2(vec2(PANEL_GAP, 0.0)).intersect(ui.clip_rect().expand2(vec2(PANEL_GAP, 0.0))));
        let text = self.c("text");
        let sub = self.c("subtext");
        let card = with_alpha(self.c("main-elevated"), 0.85);
        ui.add_space(14.0);
        let ctx_name = self.context_name();
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            let title = if self.right_mode == RightMode::Queue { "Queue".to_string() } else { ctx_name.clone() };
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 56.0, 28.0), Sense::hover());
            text_clip(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &title, bold(16.0), text, r.width());
            if icon_button(ui, Icon::Close, 28.0, 0.5, sub, text, true).on_hover_text("Hide").clicked() {
                self.settings.show_npv = false;
                self.save_settings();
            }
        });
        ui.add_space(8.0);
        egui::ScrollArea::vertical().id_salt("npv").auto_shrink([false, false]).show(ui, |ui| {
            let w = ui.available_width() - 32.0;
            if self.right_mode == RightMode::Queue {
                self.queue_list(ui, w);
                return;
            }
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(w), Sense::hover());
                let p = ui.painter().clone();
                if self.state.ad {
                    p.rect_filled(r, 8.0, self.c("card"));
                    p.text(r.center(), Align2::CENTER_CENTER, "Advertisement", bold(22.0), sub);
                } else {
                    let url = if self.state.big.is_empty() { self.state.img.clone() } else { self.state.big.clone() };
                    self.cov(&p, r, &url, 8.0, false);
                }
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                let (r, _) = ui.allocate_exact_size(vec2(w - 36.0, 52.0), Sense::hover());
                let p = ui.painter();
                let name = if self.state.ad { "Advertisement".to_string() } else { self.state.name.clone() };
                text_clip(p, r.left_top(), Align2::LEFT_TOP, &name, bold(24.0), text, r.width());
                text_clip(p, r.left_top() + vec2(0.0, 32.0), Align2::LEFT_TOP, &artists_line(&self.state), regular(15.0), sub, r.width());
                if !self.state.ad {
                    let heart = self.state.heart;
                    if icon_button(ui, if heart { Icon::Check } else { Icon::Plus }, 32.0, 0.55, if heart { self.c("accent") } else { sub }, text, self.have_state)
                        .on_hover_text(if heart { "Remove from Liked Songs" } else { "Save to Liked Songs" })
                        .clicked()
                    {
                        self.control("heart", json!(null));
                    }
                }
            });
            ui.add_space(16.0);
            if self.state.ad {
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.label(egui::RichText::new("Spotify is playing an ad. It plays in full; your music continues after it.").color(sub));
                });
                return;
            }
            // Artist card.
            if let Some(a) = self.state.artists.iter().find(|a| !a.uri.is_empty()).cloned() {
                Frame::NONE.inner_margin(Margin { left: 16, right: 0, top: 0, bottom: 0 }).show(ui, |ui| {
                    Frame::new().fill(card).corner_radius(8).inner_margin(Margin::same(16)).show(ui, |ui| {
                        ui.set_width(w - 32.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Credits").font(bold(16.0)));
                        });
                        ui.add_space(8.0);
                        let resp = ui.add(egui::Label::new(egui::RichText::new(&a.name).font(regular(15.0)).color(text)).sense(Sense::click()));
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.go(Route::Open(a.uri.clone()));
                        }
                        ui.label(egui::RichText::new(if self.state.album.name.is_empty() { "Artist".to_string() } else { format!("Artist • {}", self.state.album.name) }).font(regular(13.0)).color(sub));
                    });
                });
                ui.add_space(12.0);
            }
            // Next in queue.
            let next = self.queue.first().cloned();
            if let Some(t) = next {
                Frame::NONE.inner_margin(Margin { left: 16, right: 0, top: 0, bottom: 0 }).show(ui, |ui| {
                    Frame::new().fill(card).corner_radius(8).inner_margin(Margin::same(16)).show(ui, |ui| {
                        ui.set_width(w - 32.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Next in queue").font(bold(16.0)));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let r = ui.add(egui::Label::new(egui::RichText::new("Open queue").font(bold(13.0)).color(sub)).sense(Sense::click()));
                                if r.clicked() {
                                    self.right_mode = RightMode::Queue;
                                }
                            });
                        });
                        ui.add_space(8.0);
                        self.mini_track(ui, &t, w - 32.0);
                    });
                });
            }
        });
    }

    fn mini_track(&mut self, ui: &mut Ui, t: &Track, w: f32) {
        let resp = self.mini_track_row(ui, t, w);
        if resp.double_clicked() {
            self.play(&self.state.ctx.clone(), Some(t));
        }
    }

    /// A song as a small row (queue, history), draggable onto a playlist, with the song menu.
    fn mini_track_row(&mut self, ui: &mut Ui, t: &Track, w: f32) -> egui::Response {
        let (r, resp) = ui.allocate_exact_size(vec2(w, 56.0), Sense::click_and_drag());
        self.drag_song(&resp, t);
        let t2 = t.clone();
        if t2.uri.starts_with("spotify:track:") || t2.uri.starts_with("spotify:episode:") {
            resp.context_menu(|ui| {
                if ui.button("Add to queue").clicked() {
                    self.control("queue", json!(t2.uri));
                    self.notify("Added to queue");
                    ui.close();
                }
                ui.separator();
                self.add_to_playlist_menu(ui, &t2.uri, &t2.name);
                self.liked_menu_item(ui, &t2.uri);
                ui.separator();
                if !t2.album.uri.is_empty() && ui.button("Go to album").clicked() {
                    self.go(Route::Open(t2.album.uri.clone()));
                    ui.close();
                }
                if let Some(a) = t2.artists.iter().find(|a| !a.uri.is_empty()) {
                    if ui.button("Go to artist").clicked() {
                        self.go(Route::Open(a.uri.clone()));
                        ui.close();
                    }
                }
                self.script_menu_items(ui, &t2.uri);
            });
        }
        let p = ui.painter().clone();
        if resp.hovered() {
            p.rect_filled(r, 4.0, self.c("highlight"));
        }
        let img = Rect::from_min_size(r.min + vec2(4.0, 6.0), Vec2::splat(44.0));
        self.cov(&p, img, &t.img, 4.0, false);
        text_clip(&p, pos2(img.right() + 12.0, r.center().y - 1.0), Align2::LEFT_BOTTOM, &t.name, regular(15.0), self.c("text"), w - 70.0);
        let a = t.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
        text_clip(&p, pos2(img.right() + 12.0, r.center().y + 3.0), Align2::LEFT_TOP, &a, regular(13.0), self.c("subtext"), w - 70.0);
        resp
    }

    /// Lets a song be dragged onto a playlist in Your Library (only real songs and episodes).
    fn drag_song(&self, resp: &egui::Response, t: &Track) {
        if t.uri.starts_with("spotify:track:") || t.uri.starts_with("spotify:episode:") {
            let artist = t.artists.first().map(|a| a.name.as_str()).unwrap_or("");
            resp.dnd_set_drag_payload(DragSongs {
                uris: vec![t.uri.clone()],
                label: if artist.is_empty() { t.name.clone() } else { format!("{} • {artist}", t.name) },
            });
        }
    }

    fn queue_list(&mut self, ui: &mut Ui, w: f32) {
        let sub = self.c("subtext");
        // Spotify's queue panel has two tabs: what's next, and what played before.
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            let el = self.c("main-elevated");
            let tx = self.c("text");
            if chip(ui, "Queue", !self.recent_tab, el, tx, tx).clicked() {
                self.recent_tab = false;
            }
            if chip(ui, "Recently played", self.recent_tab, el, tx, tx).clicked() {
                self.recent_tab = true;
                self.recent_for = None;
            }
            if chip(ui, "Now playing view", false, el, tx, tx).clicked() {
                self.right_mode = RightMode::NowPlaying;
            }
        });
        ui.add_space(12.0);
        if self.recent_tab {
            self.recent_list(ui, w);
            return;
        }
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.label(egui::RichText::new("Now playing").font(bold(16.0)));
        });
        if self.have_state {
            let now = Track {
                uri: self.state.uri.clone(),
                name: if self.state.ad { "Advertisement".into() } else { self.state.name.clone() },
                artists: self.state.artists.clone(),
                img: if self.state.ad { String::new() } else { self.state.img.clone() },
                ..Default::default()
            };
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                self.mini_track(ui, &now, w);
            });
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.label(egui::RichText::new("Next up").font(bold(16.0)));
        });
        if self.queue.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(egui::RichText::new("Nothing queued").color(sub));
            });
        }
        for t in self.queue.clone() {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                self.mini_track(ui, &t, w);
            });
        }
    }

    fn recent_list(&mut self, ui: &mut Ui, w: f32) {
        // Read the history when the tab opens and again after each song change.
        if self.conn == Conn::Connected && self.recent_for.as_deref() != Some(self.state.uri.as_str()) {
            self.recent_for = Some(self.state.uri.clone());
            self.bridge.send(Cmd::Recent);
        }
        let sub = self.c("subtext");
        if self.recent.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(egui::RichText::new("Nothing played yet").color(sub));
            });
        }
        for t in self.recent.clone() {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                // A song from the history plays on its own, as in Spotify's own list.
                if self.mini_track_row(ui, &t, w).double_clicked() {
                    let one = Track { uid: String::new(), idx: -1, ..t.clone() };
                    self.play("", Some(&one));
                }
            });
        }
    }

    fn context_name(&self) -> String {
        let ctx = &self.state.ctx;
        if ctx == "spotify:collection:tracks" || ctx.contains(":collection") {
            return "Liked Songs".into();
        }
        if let Some(c) = self.library.iter().find(|c| &c.uri == ctx) {
            return c.name.clone();
        }
        if let Some(PageData::Ready(c)) = self.pages.get(ctx) {
            return c.name.clone();
        }
        if self.state.album.uri == *ctx {
            return self.state.album.name.clone();
        }
        "Now playing".into()
    }

    // ------------------------------------------------------------- player bar
    fn player_bar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let text = self.c("text");
        let sub = self.c("subtext");
        let enabled = self.conn == Conn::Connected && self.have_state;
        let st = self.state.clone();
        let left_w = (rect.width() * 0.3).min(380.0);
        // Left: cover, title, artists, like.
        let left = Rect::from_min_size(rect.min + vec2(8.0, 0.0), vec2(left_w, rect.height()));
        let img = Rect::from_min_size(pos2(left.left(), left.center().y - 28.0), Vec2::splat(56.0));
        let p = ui.painter().clone();
        if self.have_state {
            if st.ad {
                p.rect_filled(img, 4.0, self.c("card"));
                p.text(img.center(), Align2::CENTER_CENTER, "AD", bold(13.0), sub);
            } else {
                self.cov(&p, img, &st.img, 4.0, false);
            }
            let tx = img.right() + 14.0;
            let tw = left.right() - tx - 44.0;
            let title = if st.ad { "Advertisement".to_string() } else { st.name.clone() };
            let tr = text_clip(&p, pos2(tx, left.center().y - 1.0), Align2::LEFT_BOTTOM, &title, regular(14.0), text, tw);
            // The cover and the title can be dragged onto a playlist, as in Spotify.
            let playing = Track { uri: st.uri.clone(), name: st.name.clone(), artists: st.artists.clone(), ..Default::default() };
            let cover_resp = ui.interact(img, ui.scope_id().with("np-cover"), if st.ad { Sense::hover() } else { Sense::click_and_drag() });
            let title_resp = ui.interact(tr, ui.scope_id().with("np-title"), if st.ad { Sense::click() } else { Sense::click_and_drag() });
            if !st.ad {
                self.drag_song(&cover_resp, &playing);
                self.drag_song(&title_resp, &playing);
                if cover_resp.clicked() && !st.album.uri.is_empty() {
                    self.go(Route::Open(st.album.uri.clone()));
                }
            }
            if title_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !st.album.uri.is_empty() && !st.ad {
                self.go(Route::Open(st.album.uri.clone()));
            }
            let line = if st.ad { "Spotify ad – plays in full".to_string() } else { artists_line(&st) };
            let ar = text_clip(&p, pos2(tx, left.center().y + 3.0), Align2::LEFT_TOP, &line, mono(12.0), sub, tw);
            if let Some(a) = st.artists.iter().find(|a| !a.uri.is_empty()) {
                let r = ui.interact(ar, ui.scope_id().with("np-artist"), Sense::click());
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !st.ad {
                    self.go(Route::Open(a.uri.clone()));
                }
            }
            if !st.ad {
                let hx = (tr.right().max(ar.right()) + 12.0).min(left.right() - 32.0);
                let hr = Rect::from_center_size(pos2(hx + 14.0, left.center().y), Vec2::splat(28.0));
                let resp = ui.interact(hr, ui.scope_id().with("np-heart"), Sense::click());
                let col = if st.heart { self.c("accent") } else if resp.hovered() { text } else { sub };
                if st.heart {
                    p.circle_filled(hr.center(), 8.5, col);
                    icons::paint(&p, Rect::from_center_size(hr.center(), Vec2::splat(11.0)), Icon::Check, on(col));
                } else {
                    p.circle_stroke(hr.center(), 8.0, Stroke::new(1.5, col));
                    icons::paint(&p, Rect::from_center_size(hr.center(), Vec2::splat(9.0)), Icon::Plus, col);
                }
                if resp.on_hover_text(if st.heart { "Remove from Liked Songs" } else { "Save to Liked Songs" }).clicked() {
                    self.control("heart", json!(null));
                }
            }
        } else {
            p.rect_filled(img, 4.0, self.c("card"));
            text_clip(&p, pos2(img.right() + 14.0, left.center().y), Align2::LEFT_CENTER, "Nothing playing", regular(14.0), sub, left_w - 80.0);
        }

        // Centre: controls and progress.
        let cw = (rect.width() * 0.4).clamp(320.0, 722.0);
        let center = Rect::from_center_size(rect.center(), vec2(cw, rect.height()));
        // Five transport buttons, then the lyrics and device buttons: 220 px of transport, a
        // 14 px gap, and two 32 px buttons with 8 px between them.
        let controls = Rect::from_center_size(pos2(center.center().x, center.top() + 24.0), vec2(306.0, 32.0));
        ui.scope_builder(UiBuilder::new().max_rect(controls).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let ad = st.ad;
            let sh_col = if st.shuffle { self.c("accent") } else { sub };
            let r = icon_button(ui, Icon::Shuffle, 32.0, 0.5, sh_col, if st.shuffle { self.c("accent-active") } else { text }, enabled && !ad);
            if st.shuffle {
                ui.painter().circle_filled(r.rect.center_bottom() + vec2(0.0, -2.0), 2.0, sh_col);
            }
            if r.on_hover_text(if st.shuffle { "Disable shuffle" } else { "Enable shuffle" }).clicked() {
                self.control("shuffle", json!(null));
            }
            if icon_button(ui, Icon::Prev, 32.0, 0.5, sub, text, enabled && st.can_prev && !ad).on_hover_text("Previous").clicked() {
                self.control("prev", json!(null));
            }
            let (pr, presp) = ui.allocate_exact_size(Vec2::splat(32.0), if enabled { Sense::click() } else { Sense::hover() });
            let fill = if presp.hovered() { mix(text, Color32::WHITE, 0.3) } else { text };
            ui.painter().circle_filled(pr.center(), if presp.hovered() { 16.5 } else { 16.0 }, if enabled { fill } else { with_alpha(text, 0.4) });
            icons::paint(ui.painter(), Rect::from_center_size(pr.center() + vec2(if st.playing { 0.0 } else { 1.0 }, 0.0), Vec2::splat(14.0)), if st.playing { Icon::Pause } else { Icon::Play }, on(text));
            if presp.on_hover_text(if st.playing { "Pause" } else { "Play" }).clicked() {
                self.state.playing = !self.state.playing;
                self.state.pos = self.progress_ms();
                self.state_at = Instant::now();
                self.control("toggle", json!(null));
            }
            if icon_button(ui, Icon::Next, 32.0, 0.5, sub, text, enabled && st.can_next && !ad).on_hover_text("Next").clicked() {
                self.control("next", json!(null));
            }
            let rep_col = if st.repeat > 0 { self.c("accent") } else { sub };
            let r = icon_button(ui, if st.repeat == 2 { Icon::RepeatOne } else { Icon::Repeat }, 32.0, 0.5, rep_col, text, enabled && !ad);
            if st.repeat > 0 {
                ui.painter().circle_filled(r.rect.center_bottom() + vec2(0.0, -2.0), 2.0, rep_col);
            }
            if r.on_hover_text(match st.repeat { 0 => "Enable repeat", 1 => "Enable repeat one", _ => "Disable repeat" }).clicked() {
                self.control("repeat", json!(null));
            }

            // Lyrics and devices sit right after the transport buttons, in the same row, so they are
            // in view next to the play controls instead of at the far right of the bar. The lyrics
            // button only exists while Spotify can show lyrics: an extension is on, or the account
            // is Premium.
            ui.add_space(6.0);
            if crate::lyrics::visible(crate::lyrics::extension_on(&self.setup), self.info.as_ref().is_some_and(|i| crate::lyrics::premium(&i.product))) {
                let mic = icon_button(ui, Icon::Mic, 32.0, 0.58, if self.route == Route::Lyrics { self.c("accent") } else { sub }, text, true)
                    .on_hover_text("Lyrics of the song that plays");
                if mic.clicked() {
                    self.read_lyrics();
                }
            }
            let dev_on = self.devices_open;
            let dev = icon_button(ui, Icon::Device, 32.0, 0.58, if dev_on { self.c("accent") } else { sub }, text, true)
                .on_hover_text("Verbinden met een apparaat");
            if dev.clicked() {
                self.devices_open = !self.devices_open;
                if self.devices_open {
                    self.devices = None;
                    self.devices_msg = None;
                    self.devices_at = Instant::now() - Duration::from_secs(10);
                    self.bridge.send(Cmd::Devices);
                }
            }
            self.devices_btn = Some(dev.rect);
        });
        let prog_y = center.top() + 54.0;
        let pos = self.progress_ms();
        let shown = self.seek_drag.map(|f| f as f64 * st.dur).unwrap_or(pos);
        let p = ui.painter().clone();
        p.text(pos2(center.left() + 36.0, prog_y), Align2::RIGHT_CENTER, fmt_ms(shown), mono(12.0), sub);
        p.text(pos2(center.right() - 36.0, prog_y), Align2::LEFT_CENTER, fmt_ms(st.dur), mono(12.0), sub);
        let bar_rect = Rect::from_center_size(pos2(center.center().x, prog_y), vec2(cw - 96.0, 16.0));
        self.bar_width = bar_rect.width();
        ui.scope_builder(UiBuilder::new().max_rect(bar_rect), |ui| {
            let frac = if st.dur > 0.0 { (shown / st.dur) as f32 } else { 0.0 };
            let (resp, f) = slider_bar(ui, bar_rect.width(), frac, with_alpha(sub, 0.3), text, self.c("accent"), text, enabled && st.can_seek && !st.ad);
            if let Some(f) = f {
                self.seek_drag = Some(f);
            }
            if resp.drag_stopped() || resp.clicked() {
                if let Some(f) = self.seek_drag.take() {
                    let ms = f as f64 * st.dur;
                    self.state.pos = ms;
                    self.state_at = Instant::now();
                    self.control("seek", json!(ms as i64));
                }
            }
        });

        // Right: now playing view, queue, volume. The lyrics and device buttons are in the middle
        // row with the transport buttons, so nothing that a person needs every day sits out here.
        let right = Rect::from_min_max(pos2(rect.right() - 336.0, rect.top()), pos2(rect.right() - 8.0, rect.bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let vol = self.vol_drag.map(|(v, _)| v as f64).unwrap_or(st.vol);
            let (resp, f) = slider_bar(ui, 93.0, vol as f32, with_alpha(sub, 0.3), text, self.c("accent"), text, enabled);
            // Scrolling over the volume bar (or its speaker button) turns it up or down.
            let wheel_zone = resp.rect.expand2(vec2(40.0, 12.0));
            if enabled && self.vol_drag.is_none() && ui.rect_contains_pointer(wheel_zone) {
                // Mouse-wheel notches (lines), or a touchpad's points, upward = louder.
                let dy: f32 = ui.ctx().input(|i| i.raw.events.iter().map(|e| match e {
                    egui::Event::MouseWheel { unit, delta, .. } => match unit {
                        egui::MouseWheelUnit::Line => delta.y,
                        egui::MouseWheelUnit::Point => delta.y / 50.0,
                        egui::MouseWheelUnit::Page => delta.y * 3.0,
                    },
                    _ => 0.0,
                }).sum());
                if dy != 0.0 {
                    let step = dy.clamp(-3.0, 3.0) * VOLUME_WHEEL_STEP;
                    let v = (self.state.vol + step as f64).clamp(0.0, 1.0);
                    self.state.vol = v;
                    self.state_at = Instant::now();
                    self.control("volume", json!(v));
                }
            }
            if let Some(f) = f {
                let send = self.vol_drag.is_none_or(|(_, t)| t.elapsed() > Duration::from_millis(100));
                if send {
                    self.control("volume", json!(f));
                    self.vol_drag = Some((f, Instant::now()));
                } else if let Some(v) = self.vol_drag.as_mut() {
                    v.0 = f;
                }
            }
            if resp.drag_stopped() || resp.clicked() {
                if let Some((v, _)) = self.vol_drag.take() {
                    self.state.vol = v as f64;
                    self.state_at = Instant::now();
                    self.control("volume", json!(v));
                }
            }
            let level = if vol <= 0.0 { 0 } else if vol < 0.34 { 1 } else if vol < 0.67 { 2 } else { 3 };
            if icon_button(ui, Icon::Volume(level), 32.0, 0.5, sub, text, enabled).on_hover_text(if level == 0 { "Unmute" } else { "Mute" }).clicked() {
                let v = if vol > 0.0 { 0.0 } else { 0.5 };
                self.state.vol = v;
                self.control("volume", json!(v));
            }
            let q_on = self.settings.show_npv && self.right_mode == RightMode::Queue;
            let r = icon_button(ui, Icon::Queue, 32.0, 0.5, if q_on { self.c("accent") } else { sub }, text, true);
            if r.on_hover_text("Queue").clicked() {
                if q_on {
                    self.settings.show_npv = false;
                } else {
                    self.settings.show_npv = true;
                    self.right_mode = RightMode::Queue;
                }
                self.save_settings();
            }
            let n_on = self.settings.show_npv && self.right_mode == RightMode::NowPlaying;
            let r = icon_button(ui, Icon::NowPlaying, 32.0, 0.5, if n_on { self.c("accent") } else { sub }, text, true);
            if r.on_hover_text("Now playing view").clicked() {
                if n_on {
                    self.settings.show_npv = false;
                } else {
                    self.settings.show_npv = true;
                    self.right_mode = RightMode::NowPlaying;
                }
                self.save_settings();
            }
        });
    }

    /// Spotify's "Connect to a device" list, above the device button in the player bar.
    fn device_panel(&mut self, ctx: &egui::Context) {
        if !self.devices_open {
            return;
        }
        let Some(btn) = self.devices_btn else {
            self.devices_open = false;
            return;
        };
        // A fresh list every five seconds while it is open, and never during a transfer.
        if self.devices_at.elapsed() >= Duration::from_secs(5) && self.devices_busy.is_none() {
            self.devices_at = Instant::now();
            self.bridge.send(Cmd::Devices);
        }
        ctx.request_repaint_after(Duration::from_millis(500));

        let text = self.c("text");
        let sub = self.c("subtext");
        let card = self.c("main-elevated");
        let accent = self.c("accent");
        let err = self.c("notification-error");
        let hover = self.c("highlight-elevated");
        let green = Color32::from_rgb(30, 215, 96);
        let w = 340.0;

        let rows = match &self.devices {
            Some(Ok(d)) => d.devices.len().max(1),
            _ => 1,
        };
        let h = 52.0 + 2.0 * 24.0 + rows as f32 * 46.0 + if self.devices_msg.is_some() { 40.0 } else { 0.0 };
        let screen = ctx.content_rect();
        let x = (btn.right() - w).clamp(screen.left() + 8.0, (screen.right() - w - 8.0).max(screen.left() + 8.0));
        let y = (btn.top() - 10.0 - h).max(screen.top() + 8.0);

        let mut pick: Option<(String, String)> = None;
        let mut close = false;
        let area = egui::Area::new(egui::Id::unique("tonebox-devices"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(x, y))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(card)
                    .corner_radius(10)
                    .inner_margin(Margin::same(10))
                    .stroke(Stroke::new(1.0, with_alpha(sub, 0.18)))
                    .show(ui, |ui| {
                        ui.set_width(w - 20.0);
                        ui.label(egui::RichText::new("Verbinden").font(bold(16.0)).color(text));
                        match &self.devices {
                            None => {
                                ui.add_space(10.0);
                                ui.label(egui::RichText::new("Apparaten zoeken…").font(regular(13.0)).color(sub));
                                ui.add_space(10.0);
                            }
                            Some(Err(e)) => {
                                ui.add_space(10.0);
                                ui.add(egui::Label::new(egui::RichText::new(e).font(regular(13.0)).color(err)).wrap());
                                ui.add_space(10.0);
                            }
                            Some(Ok(d)) if d.devices.is_empty() => {
                                ui.add_space(10.0);
                                ui.add(egui::Label::new(egui::RichText::new("Geen apparaten gevonden. Zorg dat Spotify ergens speelt en probeer het opnieuw.").font(regular(13.0)).color(sub)).wrap());
                                ui.add_space(10.0);
                            }
                            Some(Ok(d)) => {
                                let here: Vec<&Device> = d.devices.iter().filter(|x| x.local_net || x.local || x.zeroconf).collect();
                                let elsewhere: Vec<&Device> = d.devices.iter().filter(|x| !(x.local_net || x.local || x.zeroconf)).collect();
                                if !here.is_empty() {
                                    device_group(ui, "In dit netwerk", sub);
                                    for dev in here {
                                        let busy = self.devices_busy.as_ref().is_some_and(|(id, _)| *id == dev.id);
                                        if device_row(ui, dev, text, sub, hover, green, accent, busy, self.devices_busy.is_none()) {
                                            pick = Some((dev.id.clone(), dev.name.clone()));
                                        }
                                    }
                                }
                                if !elsewhere.is_empty() {
                                    device_group(ui, "Op andere netwerken", sub);
                                    for dev in elsewhere {
                                        let busy = self.devices_busy.as_ref().is_some_and(|(id, _)| *id == dev.id);
                                        if device_row(ui, dev, text, sub, hover, green, accent, busy, self.devices_busy.is_none()) {
                                            pick = Some((dev.id.clone(), dev.name.clone()));
                                        }
                                    }
                                }
                            }
                        }
                        if let Some((m, ok)) = &self.devices_msg {
                            ui.add_space(8.0);
                            ui.add(egui::Label::new(egui::RichText::new(m).font(regular(12.0)).color(if *ok { green } else { err })).wrap());
                        }
                    });
            });
        let rect = area.response.rect;
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        if ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                if !rect.contains(p) && !btn.contains(p) {
                    close = true;
                }
            }
        }
        if let Some((id, name)) = pick {
            if self.devices_busy.is_none() {
                let active = matches!(&self.devices, Some(Ok(d)) if d.devices.iter().any(|x| x.id == id && x.active));
                if active {
                    self.devices_msg = Some((format!("Spotify speelt hier al: {name}."), true));
                } else {
                    self.devices_busy = Some((id.clone(), name));
                    self.devices_msg = None;
                    self.bridge.send(Cmd::Transfer(id));
                }
            }
        }
        if close {
            self.devices_open = false;
        }
    }

    fn screenshot_ready(&self) -> bool {
        match self.conn {
            Conn::Searching => false,
            Conn::Connected => self.library_loaded && self.have_state && self.images.pending() == 0,
            _ => true,
        }
    }
}

fn content_pad(w: f32) -> f32 {
    // --content-spacing: clamp(16px, 16px + (width - 600px) / 424 * 8, 24px)
    (16.0 + (w - 600.0) / 424.0 * 8.0).clamp(16.0, 24.0)
}

fn artists_line(s: &PlayerState) -> String {
    s.artists.iter().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The icon for a device type, as Spotify names them.
fn device_icon(kind: &str) -> Icon {
    match kind {
        "computer" => Icon::Computer,
        "smartphone" | "tablet" => Icon::Phone,
        "tv" | "castvideo" => Icon::Tv,
        _ => Icon::Speaker,
    }
}

/// The word under a device's name.
fn device_kind(kind: &str) -> &'static str {
    match kind {
        "computer" => "Computer",
        "smartphone" => "Telefoon",
        "tablet" => "Tablet",
        "tv" | "castvideo" => "TV",
        "speaker" | "castaudio" | "avr" => "Speaker",
        "game_console" => "Console",
        "automobile" => "Auto",
        _ => "Apparaat",
    }
}

fn device_group(ui: &mut Ui, label: &str, sub: Color32) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(label).font(bold(11.0)).color(sub));
    ui.add_space(2.0);
}

/// One row of the device list: icon, name, what it is, a Google Cast badge and a green mark on
/// the device that plays now. Returns true when the row was clicked.
fn device_row(ui: &mut Ui, d: &Device, text: Color32, sub: Color32, hover: Color32, green: Color32, accent: Color32, busy: bool, settled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 6.0, hover);
    }
    let ic = Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(20.0));
    icons::paint(p, ic, device_icon(&d.kind), if d.active { green } else { sub });
    let x = rect.left() + 36.0;
    let name_w = (rect.width() - 36.0 - 96.0).max(60.0);
    text_clip(p, pos2(x, rect.center().y - 1.0), Align2::LEFT_BOTTOM, &d.name, regular(14.0), text, name_w);
    let what = if d.model.is_empty() { device_kind(&d.kind).to_string() } else { format!("{} · {}", device_kind(&d.kind), d.model) };
    text_clip(p, pos2(x, rect.center().y + 3.0), Align2::LEFT_TOP, &what, mono(11.0), sub, name_w);
    if d.cast {
        let g = p.layout_no_wrap("Google Cast".to_string(), bold(10.0), accent);
        let br = Rect::from_min_size(pos2(rect.right() - g.size().x - 26.0, rect.center().y - g.size().y / 2.0 - 3.0), g.size() + vec2(12.0, 6.0));
        p.rect_filled(br, 8.0, with_alpha(accent, 0.16));
        p.galley(br.min + vec2(6.0, 3.0), g, accent);
    }
    if busy {
        text_clip(p, pos2(rect.right() - 4.0, rect.center().y), Align2::RIGHT_CENTER, "…", regular(14.0), sub, 24.0);
    } else if d.active && settled {
        // While a transfer is on its way Spotify's own state still names the old device.
        p.circle_filled(pos2(rect.right() - 10.0, rect.center().y), 5.0, green);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn strip_html(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&#x27;", "'").replace("&quot;", "\"")
}

fn liked_cover(p: &egui::Painter, r: Rect, a: Color32, b: Color32) {
    let mut mesh = egui::Mesh::default();
    let dark = mix(a, Color32::from_rgb(60, 40, 140), 0.55);
    mesh.colored_vertex(r.left_top(), dark);
    mesh.colored_vertex(r.right_top(), mix(dark, b, 0.5));
    mesh.colored_vertex(r.left_bottom(), mix(dark, b, 0.5));
    mesh.colored_vertex(r.right_bottom(), b);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    p.rect_filled(r, 4.0, dark);
    p.add(egui::Shape::mesh(mesh));
    icons::paint(p, Rect::from_center_size(r.center(), r.size() * 0.4), Icon::HeartFilled, Color32::WHITE);
}

fn section(ui: &mut Ui, pad: f32, title: &str, body: &str, text: Color32, sub: Color32) {
    ui.horizontal(|ui| {
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(title).font(bold(24.0)).color(text));
            ui.add(egui::Label::new(egui::RichText::new(body).font(regular(13.0)).color(sub)).wrap());
        });
    });
    ui.add_space(10.0);
}

fn badge(ui: &mut Ui, s: &str, c: Color32) {
    let g = ui.painter().layout_no_wrap(s.to_string(), regular(11.0), c);
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 20.0), Sense::hover());
    ui.painter().rect_stroke(r, 10.0, Stroke::new(1.0, with_alpha(c, 0.7)), StrokeKind::Inside);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, s, regular(11.0), c);
}

/// A small on/off switch. It is its own control, so the row does not look like a form.
/// Returns the new value when the person clicked it.
fn switch(ui: &mut Ui, is_on: bool, enabled: bool, accent: Color32, sub: Color32) -> Option<bool> {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 20.0), if enabled { Sense::click() } else { Sense::hover() });
    let next = if resp.clicked() && enabled { Some(!is_on) } else { None };
    let p = ui.painter();
    let track = if !enabled { with_alpha(sub, 0.15) } else if is_on { accent } else { with_alpha(sub, 0.35) };
    p.rect_filled(rect, 10.0, track);
    let knob_x = if is_on { rect.right() - 10.0 } else { rect.left() + 10.0 };
    p.circle_filled(pos2(knob_x, rect.center().y), 7.0, if is_on { on(accent) } else { Color32::WHITE });
    resp.on_hover_text(if is_on { "Turn off in Spicetify's config" } else { "Turn on in Spicetify's config" });
    next
}

impl eframe::App for TonApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame += 1;
        if self.frame == 1 {
            trace("first frame");
        }
        if self.frame % 50 == 0 {
            trace(&format!("frame {}", self.frame));
        }
        self.pump(&ctx);
        self.engine_tick(&ctx);
        self.shortcuts(&ctx);
        if self.state.playing && !ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
            ctx.request_repaint_after(self.playback_repaint_in(&ctx));
        }

        let full = ui.max_rect();
        let root_bg = self.c("sidebar");
        ui.painter().rect_filled(full, 0.0, root_bg);
        // Cover glow: a soft wash of the cover's colour behind the panels.
        if let Some(g) = self.glow_color() {
            let p = ui.painter();
            for (i, (cx, cy, rad, a)) in [(0.35, 0.45, 0.6, 0.34), (0.7, 0.3, 0.5, 0.26), (0.5, 0.85, 0.55, 0.2)].iter().enumerate() {
                let c = pos2(full.left() + full.width() * cx, full.top() + full.height() * cy);
                let r = full.width().max(full.height()) * rad;
                let mut mesh = egui::Mesh::default();
                mesh.colored_vertex(c, with_alpha(mix(g, root_bg, i as f32 * 0.15), *a));
                let n = 48;
                for k in 0..=n {
                    let ang = k as f32 / n as f32 * std::f32::consts::TAU;
                    mesh.colored_vertex(c + vec2(ang.cos(), ang.sin()) * r, with_alpha(g, 0.0));
                }
                for k in 1..=n as u32 {
                    mesh.add_triangle(0, k, k + 1);
                }
                p.add(egui::Shape::mesh(mesh));
            }
        }

        let panel_frame = Frame::new().fill(self.panel_fill()).corner_radius(CornerRadius::same(PANEL_RADIUS));
        let half = (PANEL_GAP / 2.0) as i8;
        let title_fill = self.c("main");
        egui::Panel::top("titlebar").exact_size(TITLE_HEIGHT).frame(Frame::NONE.fill(title_fill)).show(ui, |ui| self.title_bar(ui));
        egui::Panel::top("nav").exact_size(NAV_HEIGHT).frame(Frame::NONE).show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("bar").exact_size(NOW_PLAYING_BAR_HEIGHT + PANEL_GAP).frame(Frame::NONE.inner_margin(Margin { left: half, right: half, top: 0, bottom: half })).show(ui, |ui| {
            if !self.state.ad {
                self.player_bar(ui);
            } else {
                self.player_bar(ui);
            }
        });
        let side_frame = panel_frame.outer_margin(Margin { left: PANEL_GAP as i8, right: half, top: 0, bottom: half });
        if self.settings.show_left {
            egui::Panel::left("library").resizable(true).default_size(LEFT_DEFAULT).size_range(280.0..=640.0).frame(side_frame).show(ui, |ui| self.library_panel(ui));
        } else {
            egui::Panel::left("library-mini").exact_size(72.0 + PANEL_GAP).frame(side_frame).show(ui, |ui| {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    if icon_button(ui, Icon::Library, 40.0, 0.55, self.c("subtext"), self.c("text"), true).on_hover_text("Expand Your Library").clicked() {
                        self.settings.show_left = true;
                        self.save_settings();
                    }
                    let items: Vec<Card> = self.library.iter().take(12).cloned().collect();
                    for c in items {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::click());
                        self.cov(&ui.painter().clone(), r.shrink(4.0), &c.img, 4.0, c.kind == "artist");
                        if resp.on_hover_text(&c.name).clicked() {
                            self.go(Route::Open(c.uri.clone()));
                        }
                    }
                });
            });
        }
        if self.settings.show_npv {
            let rf = panel_frame.outer_margin(Margin { left: half, right: PANEL_GAP as i8, top: 0, bottom: half });
            let rw = self.settings.right_w.clamp(280.0, 520.0);
            let rr = egui::Panel::right("npv").exact_size(rw + (PANEL_GAP * 1.5)).frame(rf).show(ui, |ui| self.right_panel(ui));
            let _ = rr;
        }
        let cf = panel_frame.outer_margin(Margin { left: half, right: if self.settings.show_npv { half } else { PANEL_GAP as i8 }, top: 0, bottom: half });
        egui::CentralPanel::default().frame(cf).show(ui, |ui| {
            ui.shrink_clip_rect(ui.max_rect());
            self.main_view(ui);
        });

        self.resize_grips(&ctx, full);
        self.dup_dialog(&ctx);
        self.update_dialog(&ctx);
        self.device_panel(&ctx);

        // Drag ghost: the song being dragged follows the pointer, like Spotify's own.
        if let Some(d) = egui::DragAndDrop::payload::<DragSongs>(&ctx) {
            if let Some(pos) = ctx.pointer_interact_pos() {
                let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("tonebox-drag")));
                let g = p.layout_no_wrap(d.label.clone(), regular(14.0), Color32::BLACK);
                let w = g.size().x.min(320.0) + 24.0;
                let r = Rect::from_min_size(pos + vec2(14.0, 10.0), vec2(w, 32.0));
                p.rect_filled(r, 4.0, self.c("main-elevated"));
                text_clip(&p, pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, &d.label, regular(14.0), self.c("text"), w - 24.0);
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }

        // Toast.
        if let Some((msg, at)) = self.notice.clone() {
            if at.elapsed() < Duration::from_secs(4) {
                let p = ui.painter();
                let g = p.layout_no_wrap(msg.clone(), regular(14.0), Color32::BLACK);
                let r = Rect::from_center_size(pos2(full.center().x, full.bottom() - NOW_PLAYING_BAR_HEIGHT - 48.0), g.size() + vec2(32.0, 20.0));
                p.rect_filled(r, 8.0, self.c("notification"));
                p.text(r.center(), Align2::CENTER_CENTER, msg, regular(14.0), on(self.c("notification")));
                ctx.request_repaint_after(Duration::from_millis(500));
            } else {
                self.notice = None;
            }
        }

        self.splash(&ctx, full);

        // --screenshot: about 120 frames, wait a little longer for Spotify's data, save, exit.
        if let Some(shot) = &mut self.screenshot {
            ctx.request_repaint();
            if shot.done.load(Ordering::SeqCst) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if !shot.requested {
                let ready = if self.route == Route::Lyrics {
                    self.frame >= 120 && self.splash_gone() && self.lyrics.is_some()
                } else if self.route == Route::Report {
                    self.frame >= 120 && self.splash_gone() && !self.report.is_scanning()
                } else {
                    self.frame >= 120 && self.splash_gone() && (self.conn != Conn::Searching && {
                        let r = match self.conn {
                            Conn::Connected => self.library_loaded && self.have_state && self.images.pending() == 0,
                            _ => true,
                        };
                        r
                    })
                };
                let timed_out = self.started.elapsed() > Duration::from_secs(25) && self.frame >= 120;
                // TONEBOX_SHOT_FRAME=n photographs frame n instead (to check the opening animation).
                let at_frame = std::env::var("TONEBOX_SHOT_FRAME").ok().and_then(|v| v.parse::<u64>().ok());
                let (ready, timed_out) = match at_frame {
                    Some(n) => (self.frame >= n, false),
                    None => (ready, timed_out),
                };
                if ready || timed_out {
                    let shot = self.screenshot.as_mut().unwrap();
                    shot.requested = true;
                    let path = shot.path.clone();
                    let done = shot.done.clone();
                    ctx.request_screenshot(move |img| {
                        let [w, h] = img.resolution();
                        let mut buf = Vec::with_capacity(w * h * 4);
                        for p in img.pixels() {
                            buf.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
                        }
                        if let Some(dir) = path.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        if let Err(e) = image::save_buffer(&path, &buf, w as u32, h as u32, image::ColorType::Rgba8) {
                            eprintln!("screenshot failed: {e}");
                        }
                        done.store(true, Ordering::SeqCst);
                    });
                }
            }
        }
        // The lyrics window is a second viewport of the same app, drawn after the main window.
        if self.screenshot.is_none() {
            self.lyrics_window(&ctx);
        }
        // While a lyrics page is on screen, the bridge reads the player's own position often, so
        // the lit line follows the real song and not a clock of our own.
        let want = self.lyrics_popout || self.route == Route::Lyrics;
        if want != self.lyrics_watch {
            self.lyrics_watch = want;
            self.bridge.send(Cmd::LyricsWatch(want));
        }
        let _ = self.screenshot_ready();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = self.pal.get("sidebar");
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }
}

impl Drop for TonApp {
    fn drop(&mut self) {
        // Stop hiding first, so the window handed back below stays where it is.
        engine::KEEP_HIDDEN.store(false, Ordering::SeqCst);
        if self.screenshot.is_none() && self.library_loaded {
            self.save_cache();
        }
        // Tonebox started the engine, so it closes it too (cleanly, the way Spotify quits).
        if self.engine_owned && self.settings.quit_engine && self.screenshot.is_none() {
            if engine::quit(self.port) {
                return;
            }
        }
        if self.settings.lean_engine && self.screenshot.is_none() {
            engine::unlean(self.port);
        }
        // Spotify keeps running: hand its window back so it can still be found and closed.
        engine::release_windows();
    }
}

fn ctx_repaint(ui: &Ui) {
    ui.ctx().request_repaint_after(Duration::from_millis(500));
}

// ------------------------------------------------------------------ start-up animation
impl TonApp {
    /// True once the start-up animation has fully faded out.
    /// The engine is on its way (being started, installed or restarted).
    fn engine_starting(&self) -> bool {
        matches!(self.conn, Conn::Searching | Conn::NoPage)
            || self.installing.load(Ordering::SeqCst)
            || self.restart_at.is_some()
            || self.last_launch.is_some_and(|t| t.elapsed() < Duration::from_secs(40))
    }

    fn splash_gone(&self) -> bool {
        self.splash_out.is_some_and(|t| t.elapsed().as_secs_f32() >= SPLASH_FADE_S)
    }

    /// Tonebox's own opening: a ring that draws itself around five bouncing level bars, the name
    /// and what's happening. It covers the first moments (the engine starting, the first data)
    /// and fades out as soon as there is something real to show.
    fn splash(&mut self, ctx: &egui::Context, full: Rect) {
        if self.splash_gone() {
            return;
        }
        let t = self.started.elapsed().as_secs_f32();
        let needs_card = self.conn == Conn::NoPort && self.last_launch.is_none_or(|l| l.elapsed() > Duration::from_secs(40));
        let ready = (self.library_loaded && self.have_state) || needs_card || t > 8.0;
        if self.splash_out.is_none() && ready && t >= SPLASH_MIN_S {
            self.splash_out = Some(Instant::now());
        }
        let fade = self.splash_out.map(|o| (o.elapsed().as_secs_f32() / SPLASH_FADE_S).min(1.0)).unwrap_or(0.0);
        let ease = |x: f32| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3);
        let alpha = 1.0 - ease(fade);
        let bg = self.c("sidebar");
        let accent = self.c("accent");
        let text = self.c("text");
        let sub = self.c("subtext");
        let status = if self.conn == Conn::Connected { "Loading your library…" } else { "Starting the player…" };

        // Swallow clicks while it covers the window.
        egui::Area::new(egui::Id::unique("tonebox-splash"))
            .order(egui::Order::Foreground)
            .fixed_pos(full.min)
            .show(ctx, |ui| {
                ui.allocate_exact_size(full.size(), Sense::click_and_drag());
            });
        // Painted on its own top layer, which shows from the very first frame (an area needs a
        // frame to size itself, which let the page flash through).
        {
            {
                let r = full;
                let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("tonebox-splash-paint")));
                let p = &p;
                p.rect_filled(r, 0.0, with_alpha(bg, alpha));
                let c = r.center() - vec2(0.0, 30.0);
                // Soft accent glow that breathes.
                let breathe = 0.5 + 0.5 * (t * 2.2).sin();
                let mut glow = egui::Mesh::default();
                glow.colored_vertex(c, with_alpha(accent, alpha * (0.16 + 0.06 * breathe)));
                let n = 48;
                for i in 0..=n {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU;
                    glow.colored_vertex(c + vec2(a.cos(), a.sin()) * 260.0, Color32::TRANSPARENT);
                    if i > 0 {
                        glow.add_triangle(0, i as u32, i as u32 + 1);
                    }
                }
                p.add(egui::Shape::mesh(glow));
                // Mark: scales in, then grows a touch while fading out.
                let s = (0.82 + 0.18 * ease(t / 0.45)) * (1.0 + 0.08 * ease(fade));
                let radius = 62.0 * s;
                p.circle_filled(c, radius, with_alpha(mix(bg, accent, 0.12), alpha));
                // Ring drawing itself, then turning.
                let sweep = ease(t / 0.6) * std::f32::consts::TAU * 0.78;
                let start = t * 3.4;
                let pts: Vec<egui::Pos2> = (0..=40)
                    .map(|i| {
                        let a = start + sweep * i as f32 / 40.0;
                        c + vec2(a.cos(), a.sin()) * radius
                    })
                    .collect();
                p.add(egui::Shape::line(pts, Stroke::new(3.0 * s, with_alpha(accent, alpha))));
                // The Tonebox logo in the ring, nodding gently to a beat.
                if let Some(logo) = &self.logo {
                    let beat = (t * 4.4).sin().max(0.0).powi(3);
                    let side = radius * 1.72 * (1.0 + 0.035 * beat);
                    let tint = Color32::from_white_alpha((alpha * 255.0) as u8);
                    p.image(logo.id(), Rect::from_center_size(c, vec2(side, side)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
                }
                let rise = 8.0 * (1.0 - ease((t - 0.15) / 0.4));
                let ta = alpha * ease((t - 0.1) / 0.4);
                p.text(pos2(c.x, c.y + radius + 34.0 + rise), Align2::CENTER_CENTER, "Tonebox", bold(30.0), with_alpha(text, ta));
                p.text(pos2(c.x, c.y + radius + 66.0 + rise), Align2::CENTER_CENTER, status, regular(14.0), with_alpha(sub, ta));
            }
        }
        ctx.request_repaint();
    }
}
