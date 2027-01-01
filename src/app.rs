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
use crate::fullscreen;
use crate::bridge::{self, Bridge, Card, Cmd, Collection, Conn, Device, Devices, Evt, Info, PlayerState, PlaylistHit, SearchResult, Track};
use crate::icons::{self, Icon};
use crate::images::Images;
use crate::player_setup::{self, Player};
use crate::spicetify::{Palette, SpicetifySetup, font_file};
use crate::ui_kit::*;
use crate::updater;

// The panel behind the sliders button, Spotify's settings page and its equaliser.
mod album_dynamic;
mod external;
mod extras_visual;
mod audio;
mod equalizer;
mod panel;
mod collection;
mod customize;
mod dialogs;
mod drastic;
mod mcloud;
#[path = "app/extensions.rs"]
mod extension_page;
mod home;
mod made_for_you;
mod expressive;
mod library;
mod lyrics;
mod player_bar;
mod spicetify_page;
mod marketplace_browser;
#[cfg(test)]
mod queue_tests;
#[cfg(test)]
mod context_menu_tests;
#[cfg(test)]
mod marketplace_capture;
#[cfg(test)]
mod theme_centering_tests;
#[cfg(test)]
mod native_window_tests;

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

/// Which queue row is being dragged, for reordering inside the queue. The drag payload itself
/// stays `DragSongs`, so dropping a queue row on a sidebar playlist keeps working.
#[derive(Clone, Default)]
struct QueueDrag {
    from: usize,
    uri: String,
}

/// One Save/Saved click on a collection page, shown before Spotify confirmed it. The library list
/// from before the click is kept here so a refused write can put everything back.
struct LibraryToggle {
    uri: String,
    save: bool,
    before: Vec<Card>,
}

impl LibraryToggle {
    /// Show the membership change at once. `card` is added when an item is saved and not yet in
    /// the list. Returns None when the list already has the wanted state, so nothing is sent.
    /// Only the library list changes: a playlist and its songs are never touched.
    fn start(library: &mut Vec<Card>, uri: &str, save: bool, card: Option<Card>) -> Option<Self> {
        let has = library.iter().any(|c| c.uri == uri);
        if save == has {
            return None;
        }
        let before = library.clone();
        if save {
            library.push(card?);
        } else {
            library.retain(|c| c.uri != uri);
        }
        Some(LibraryToggle { uri: uri.to_string(), save, before })
    }

    /// Put the library back as Spotify still has it, after a refused write.
    fn rollback(self, library: &mut Vec<Card>) {
        *library = self.before;
    }

    fn matches(&self, save: bool, uri: &str) -> bool {
        self.save == save && self.uri == uri
    }
}

/// The bridge op for a library toggle. Both only change Your Library membership; neither deletes
/// a playlist nor changes its songs.
fn library_edit_op(save: bool) -> &'static str {
    if save {
        "libAdd"
    } else {
        "libRemove"
    }
}

/// The player bar's Liked check menu: which editable playlists already hold the playing song.
#[derive(Clone, Debug)]
struct PlaylistCheck {
    uri: String,
    playlists: Vec<String>,
    state: PlaylistCheckState,
}

#[derive(Clone, Debug)]
enum PlaylistCheckState {
    Loading,
    Ready(HashMap<String, PlaylistHit>),
    Failed,
}

/// The public Spotify page kind for a card, or None for collections and folders.
fn card_spotify_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "album" => Some("album"),
        "artist" => Some("artist"),
        "playlist" => Some("playlist"),
        "show" => Some("show"),
        "audiobook" => Some("audiobook"),
        _ => None,
    }
}

fn spotify_id(uri: &str) -> Option<&str> {
    uri.rsplit(':').next().filter(|id| !id.is_empty())
}

/// The open.spotify.com link for a card, when it names a real Spotify item.
fn card_link(c: &Card) -> Option<String> {
    let kind = card_spotify_kind(&c.kind)?;
    let id = spotify_id(&c.uri)?;
    Some(format!("https://open.spotify.com/{kind}/{id}"))
}

/// The Spotify embed iframe for a card, for pasting into a page.
fn card_embed(c: &Card) -> Option<String> {
    let kind = card_spotify_kind(&c.kind)?;
    let id = spotify_id(&c.uri)?;
    Some(format!("<iframe src=\"https://open.spotify.com/embed/{kind}/{id}\" width=\"100%\" height=\"352\" frameborder=\"0\" allow=\"autoplay; clipboard-write; encrypted-media; fullscreen; picture-in-picture\" loading=\"lazy\"></iframe>"))
}

/// The Spotify embed iframe for a song or episode.
fn song_embed(uri: &str) -> Option<String> {
    let kind = if uri.starts_with("spotify:track:") {
        "track"
    } else if uri.starts_with("spotify:episode:") {
        "episode"
    } else {
        return None;
    };
    let id = spotify_id(uri)?;
    Some(format!("<iframe src=\"https://open.spotify.com/embed/{kind}/{id}\" width=\"100%\" height=\"152\" frameborder=\"0\" allow=\"autoplay; clipboard-write; encrypted-media; fullscreen; picture-in-picture\" loading=\"lazy\"></iframe>"))
}

/// Which library items a Home chip shows: 0 All, 1 Music, 2 Podcasts.
fn home_kind_visible(kind: &str, chip: u8) -> bool {
    match chip {
        1 => kind != "show" && kind != "audiobook",
        2 => kind == "show" || kind == "audiobook",
        _ => true,
    }
}

// Layout numbers for the native views.
/// Lean passes that also force a garbage collection (the first ~minute after start-up).
const LEAN_GC_ROUNDS: u32 = 2;
/// Seconds between later lean passes (style and page re-assert plus a trim, no forced GC).
const LEAN_EVERY_S: u64 = 180;

/// How often Spotify's live list (the extensions and custom apps its page runs) is read again. The
/// Marketplace can change that list while Tonebox runs, so the rows follow without a restart.
const LIVE_LIST_S: u64 = 20;
/// The fastest the window redraws for a playing song's clock and progress bar (ms).
const PLAYBACK_REPAINT_MIN_MS: f64 = 250.0;
pub const PANEL_GAP: f32 = 8.0;
/// One Spotify-like top bar, because the OS title bar is off: the toolbar and the window
/// buttons share a single row.
pub const TOPBAR_HEIGHT: f32 = 64.0;
/// Room kept free on the right of the top bar for minimize, maximize or restore and close.
const TOPBAR_WIN_W: f32 = 140.0;
pub const NOW_PLAYING_BAR_HEIGHT: f32 = 72.0;
pub const LEFT_DEFAULT: f32 = 420.0;
pub const RIGHT_DEFAULT: f32 = 400.0;

/// Panel widths for a window this wide. Below 1000 px the right panel is hidden so the centre
/// keeps room; the left panel shares the width instead of keeping its wide default.
fn panel_sizes(window_w: f32, show_npv: bool, right_setting: f32) -> (f32, Option<f32>) {
    let left = LEFT_DEFAULT.min((window_w * 0.30).max(280.0));
    let right = (show_npv && window_w >= 1000.0).then(|| right_setting.clamp(280.0, 520.0).min(window_w * 0.28));
    (left, right)
}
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
    discord: crate::rich_presence::Preferences,
    drastic: drastic::Preferences,
    mcloud_still: bool,
    mcloud_full_controls:bool,
    theme: String,
    scheme: String,
    /// The built-in Tonebox theme in use; empty means a Spicetify theme is in use.
    builtin: String,
    follow_spicetify: bool,
    show_npv: bool,
    show_left: bool,
    /// Your Library order: empty/"recents" keeps Spotify's order, plus name, creator or type.
    lib_sort: String,
    /// Local pins for Your Library items, so pinning works without a Spotify write.
    lib_pinned: Vec<String>,
    /// Explicit local playlist bookmarks, namespaced by Spotify account, never sent to Spotify.
    mix_pins: made_for_you::Pins,
    cover_glow: bool,
    still_sky: bool,
    sky_full_controls: bool,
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
    /// The mini player window was open at the last close.
    mini_player: bool,
    /// Where that window stood: x, y, width, height.
    mini_rect: [f32; 4],
}
impl Default for Settings {
    fn default() -> Self {
        Settings { mcloud_still:false, mcloud_full_controls:false, drastic: Default::default(), discord: Default::default(), theme: String::new(), scheme: String::new(), builtin: String::new(), follow_spicetify: true, show_npv: true, show_left: true, lib_sort: String::new(), lib_pinned: vec![], mix_pins: Default::default(), cover_glow: true, still_sky: false, sky_full_controls: false, right_w: RIGHT_DEFAULT, auto_start: true, hide_engine: true, quit_engine: true, lean_engine: true, custom_css: true, custom_js: false, auto_check_updates: true, skipped_version: String::new(), last_version: String::new(), update_checked_at: 0, update_last_result: String::new(), lyrics_window: false, lyrics_window_rect: [0.0, 0.0, 520.0, 720.0], mini_player: false, mini_rect: [0.0, 0.0, 368.0, 132.0] }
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
    let raw = std::fs::read_to_string(settings_path()).ok();
    let settings: Settings = raw.as_deref().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    if !settings.auto_start {
        return false;
    }
    // An update still has to apply Spicetify first: starting Spotify now loads a page Spicetify is
    // rewriting, which leaves the engine without Spicetify. Tonebox starts it once the apply ends.
    if updater::update_apply_pending(raw.is_some(), &settings.last_version, updater::CURRENT_VERSION) {
        trace("engine waits for Spicetify apply after update");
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

/// How long a freshly started engine gets to answer with live player state before one automatic
/// recovery (refresh Spicetify or restart the engine) runs.
const ENGINE_READY_GRACE: Duration = Duration::from_secs(18);
/// How long the "Updating Tonebox" notice stays readable before the silent installer runs.
const UPDATE_NOTICE_DELAY: Duration = Duration::from_millis(900);

#[derive(Clone, PartialEq, Debug)]
enum Route {
    Home,
    Weekly,
    Search,
    Open(String),
    Spicetify,
    Extensions,
    Customize,
    Report,
    Lyrics,
    /// Listening figures: what was saved, and what was played lately.
    Stats,
    /// Spotify's own settings: quality, normalisation, crossfade and the equaliser.
    Settings,
}

/// What happens after the unsaved-changes question about the CSS editor.
#[derive(Clone, PartialEq, Debug)]
enum CssAction {
    Navigate(Route),
    SwitchTab(u8),
    LoadSnippet { name: String, text: String },
    DeleteSnippet(String),
    ReplaceText(String),
    CloseWindow,
}

/// An open question about the CSS editor: unsaved changes, overwriting a snippet, or deleting one.
#[derive(Clone, PartialEq, Debug)]
enum CssPrompt {
    Unsaved(CssAction),
    Overwrite(String),
    Delete(String),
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

#[derive(Clone)]
enum RecState {
    Loading,
    Ready(crate::recommend::RecommendationSet),
    Failed(String),
}

#[derive(Clone)]
struct RecCacheEntry {
    fingerprint: String,
    ticket: u64,
    state: RecState,
}

pub struct Screenshot {
    pub path: PathBuf,
    pub requested: bool,
    pub done: Arc<AtomicBool>,
}

/// Measures the time the lyrics page spends per frame while `TONEBOX_FRAME_LOG` names a file.
/// Nothing is written while the variable is unset.
struct FrameProbe {
    path: PathBuf,
    last_start: Option<Instant>,
    intervals: Vec<f32>,
    works: Vec<f32>,
}

impl FrameProbe {
    fn from_env() -> Option<Self> {
        let path = std::env::var_os("TONEBOX_FRAME_LOG")?;
        Some(FrameProbe { path: PathBuf::from(path), last_start: None, intervals: Vec::new(), works: Vec::new() })
    }

    fn finish(&self) {
        let stats = |mut v: Vec<f32>| -> (usize, f32, f32, f32) {
            if v.is_empty() {
                return (0, 0.0, 0.0, 0.0);
            }
            v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let n = v.len();
            let avg = v.iter().sum::<f32>() / n as f32;
            let p95 = v[((n - 1) as f32 * 0.95).round() as usize];
            (n, avg, p95, v[n - 1])
        };
        let (n, wavg, wp95, wmax) = stats(self.works.clone());
        let (_, iavg, ip95, imax) = stats(self.intervals.clone());
        let over = self.intervals.iter().filter(|x| **x > 20.0).count();
        let over_work = self.works.iter().filter(|x| **x > 20.0).count();
        let text = format!(
            "frames {n}\nwork_ms avg {wavg:.2} p95 {wp95:.2} max {wmax:.2} over_20ms {over_work}\ninterval_ms avg {iavg:.2} p95 {ip95:.2} max {imax:.2} over_20ms {over}\nintervals_over_20ms {over}\n"
        );
        let _ = std::fs::write(&self.path, text);
    }
}

#[derive(Clone, Debug)]
pub(super) struct EditDetailsDraft {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub published: bool,
    pub original_name: String,
    pub original_description: String,
    pub original_published: bool,
    pub img: String,
    pub custom_img: bool,
}

pub struct TonApp {
    #[cfg(test)]
    offline_fixture: bool,
    setup: SpicetifySetup,
    settings: Settings,
    shared_receiver: Option<crate::shared_link::Receiver>,
    shared_pending: Option<crate::shared_link::Pending>,
    presence: crate::rich_presence::Service,
    pal: Palette,
    theme_stamp: Option<SystemTime>,
    album_sample: Option<Option<[Color32; 3]>>,
    theme_checked: Instant,
    bridge: Bridge,
    conn: Conn,
    info: Option<Info>,
    state: PlayerState,
    state_at: Instant,
    have_state: bool,
    mixes: made_for_you::Mixes,
    library: Vec<Card>,
    library_loaded: bool,
    lib_filter: Option<&'static str>,
    lib_query: String,
    lib_search_open: bool,
    /// Home feed chip: 0 All, 1 Music, 2 Podcasts.
    home_chip: u8,
    /// Text filter inside a playlist or album track list.
    collection_filter: String,
    /// Sort key for collection track lists: empty (original order), title, artist, album, added, duration.
    collection_sort: String,
    /// The track list sort runs Z to A when true.
    collection_desc: bool,
    /// A new playlist being named: (draft name, songs to add after it is made).
    new_playlist: Option<(String, Vec<String>)>,
    queue: Vec<Track>,
    /// The queue panel shows Spotify's play history instead of what's next.
    recent_tab: bool,
    recent: Vec<Track>,
    /// Waiting for an answer: these songs are already in that playlist (playlist, asked, already there).
    dup_prompt: Option<(String, Vec<String>, Vec<String>)>,
    // The person's own CSS and JavaScript (see custom.rs).
    css_text: String,
    css_saved: String,
    /// What the editor's text is compared with to tell whether there are unsaved changes: the
    /// last loaded/saved snippet, or the active custom.css.
    css_baseline: String,
    /// The saved snippet the editor was last loaded from or saved to, if any.
    css_snippet: Option<String>,
    /// Draft name for saving the editor's CSS as a snippet.
    css_name: String,
    css_snippets: Vec<String>,
    css_snippets_stamp: Option<SystemTime>,
    /// Last snippet error, shown under the editor until the next successful action.
    css_error: Option<String>,
    /// An open confirmation about the CSS editor (unsaved changes, overwrite, delete).
    css_prompt: Option<CssPrompt>,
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
    /// Playlist covers waiting to load before they replace the visible cover.
    pending_playlist_images: HashMap<String, (String, Instant)>,
    /// Playlist suggestions, kept per playlist until its track list changes.
    recs: HashMap<String, RecCacheEntry>,
    /// Last ticket given to a playlist suggestion request; replies for older tickets are ignored.
    rec_ticket: u64,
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
    /// A Save/Saved click shown before Spotify confirmed it, so a failed library write rolls back.
    library_toggle: Option<LibraryToggle>,
    /// The playing song's playlist membership while the Liked check menu is open.
    playlist_check: Option<PlaylistCheck>,
    /// `(ok, line)`: whether every step of the last Spicetify command worked, and the line to show.
    cli_out: Arc<Mutex<Option<(bool, String)>>>,

    cli_busy: Arc<AtomicBool>,
    /// The last spicetify command included `apply`, so its result gets a page check.
    cli_apply: Arc<AtomicBool>,
    confirm_apply: Option<String>,
    pub screenshot: Option<Screenshot>,
    /// --screenshot with TONEBOX_SHOT_POPOUT=WxH photographs the small lyrics window instead.
    shot_popout: bool,
    frame: u64,
    /// Windows: the main window's handle, for native title-bar dragging and resizing.
    #[cfg(target_os = "windows")]
    hwnd: isize,
    /// Windows: the last title-bar press (time, position), to spot a double click on the press
    /// frame. The native move loop takes the button release, so egui never sees the two clicks.
    #[cfg(target_os = "windows")]
    title_press: Option<(Instant, egui::Pos2)>,
    started: Instant,
    launched_spotify: bool,
    /// The apply after an update asks Spicetify not to start Spotify; Tonebox starts it hidden once
    /// that apply is done.
    start_after_apply: bool,
    /// Tonebox started the engine itself (so it also closes it).
    engine_owned: bool,
    /// After an update or automatic engine start: deadline for the first live player state.
    engine_deadline: Option<Instant>,
    /// Automatic engine recoveries used since the last working player state (at most one).
    engine_recoveries: u8,
    /// The player has answered with live state since this engine start.
    engine_ready: bool,
    /// Start the engine hidden once a background player setup has finished.
    start_after_setup: bool,
    /// This launch follows a Tonebox update: show a clear "Finishing the update" status.
    just_updated: bool,
    /// Keep hiding Spotify's windows until then (they appear a moment after it starts).
    hide_until: Option<Instant>,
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
    /// The verified update is about to install: keep the short restart notice on screen.
    update_installing: Option<Instant>,
    /// Why the last update download or start did not work, shown in the update dialog.
    update_error: Option<String>,
    /// The built-in log reporter: the bug icon in the top bar opens it (see report/ui.rs).
    report: crate::report::ReportState,
    /// What Spotify last said about the lyrics of the song that plays, if anything was asked.
    lyrics: Option<Result<crate::lyrics::Lyrics, String>>,
    /// The song that answer belongs to, so a new song asks again.
    lyrics_for: String,
    /// The glide of the page in the main window, and of the one in its own window.
    lyrics_main: crate::lyrics_view::Scroll,
    lyrics_pop: crate::lyrics_view::Scroll,
    /// Bumped when the lyrics text or the theme's fonts change, so the line layout is rebuilt.
    lyrics_epoch: u64,
    /// Optional per-frame timing of the lyrics page (TONEBOX_FRAME_LOG).
    frame_probe: Option<FrameProbe>,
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
    /// When Spicetify's extension list and files were last read, so a change made anywhere (this
    /// page, Spotify's Marketplace, the CLI, a file) shows at once instead of after a restart.
    ext_stamp: Option<SystemTime>,
    ext_checked: Instant,
    /// When Spotify's live list (the extensions and custom apps its page runs) was last read.
    live_at: Instant,
    /// The Edit details dialog for an own playlist, with the draft fields.
    edit_details: Option<EditDetailsDraft>,
    /// Sidebar Edit details waits for fresh metadata before opening the dialog.
    pending_edit_details: Option<String>,
    /// A playlist delete the person asked for: (uri, name).
    delete_playlist: Option<(String, String)>,
    /// Search results shown: 0 All, 1 Songs, 2 Albums, 3 Artists, 4 Playlists.
    search_tab: u8,
    /// The "Make it yours" panel is open (see app/panel.rs).
    panel_open: bool,
    /// The sleep timer and the song reminders (see timers.rs).
    timers: crate::timers::Timers,
    /// The A–B loop over part of a song (see abloop.rs).
    ab: crate::abloop::AbLoop,
    /// When the loop last jumped back, so it seeks once and not on every frame.
    loop_at: Instant,
    /// The figures on the Stats page, and the lists they were made from.
    stats: Option<crate::stats::Stats>,
    stats_key: String,
    stats_asked: bool,
    /// The small window with only the player (see mini.rs).
    mini: crate::mini::Mini,
    /// When the mini window's spot was last written down.
    mini_saved_at: Instant,
    /// The screen-filling view of the song is open (see fullscreen.rs). It is not kept between
    /// starts: it belongs to the extension, and the extension decides whether its button exists.
    fullscreen_open: bool,
    /// The engine answers, but Spicetify's part of it did not load: Spotify's own words, while it
    /// stays that way. The window says so instead of spinning (see engine_broken_card).
    engine_broken: Option<String>,
    /// The song the A–B loop was marked on: a new song ends it.
    loop_song: String,
    /// The one-minute warning for a timer or reminder was given.
    timer_warned: bool,
}

impl TonApp {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>, booted: bool) -> Self {
        let setup = SpicetifySetup::load();
        let ext_stamp = extensions::watch(&setup.config_path);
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
        #[cfg(target_os = "windows")]
        let hwnd = {
            use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
            match cc.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
                _ => 0,
            }
        };
        let mut app = TonApp {
            #[cfg(test)] offline_fixture: false,
            shared_receiver:None,shared_pending:None,
            presence: Default::default(),
            pal: Palette::default_dark(),
            theme_stamp: None,
            album_sample: None,
            theme_checked: Instant::now(),
            setup,
            settings,
            bridge,
            conn: Conn::Searching,
            info: None,
            state: PlayerState::default(),
            state_at: Instant::now(),
            have_state: false,
            mixes: Default::default(),
            library: vec![],
            library_loaded: false,
            lib_filter: None,
            lib_query: String::new(),
            lib_search_open: false,
            home_chip: 0,
            collection_filter: String::new(),
            collection_sort: String::new(),
            collection_desc: false,
            new_playlist: None,
            queue: vec![],
            recent_tab: false,
            recent: vec![],
            dup_prompt: None,
            css_text: String::new(),
            css_saved: String::new(),
            css_baseline: String::new(),
            css_snippet: None,
            css_name: String::new(),
            css_snippets: Vec::new(),
            css_snippets_stamp: None,
            css_error: None,
            css_prompt: None,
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
            pending_playlist_images: HashMap::new(),
            recs: HashMap::new(),
            rec_ticket: 0,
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
            library_toggle: None,
            playlist_check: None,
            cli_out: Arc::new(Mutex::new(None)),
            cli_busy: Arc::new(AtomicBool::new(false)),
            cli_apply: Arc::new(AtomicBool::new(false)),
            confirm_apply: None,
            screenshot: screenshot.map(|path| Screenshot { path, requested: false, done: Arc::new(AtomicBool::new(false)) }),
            shot_popout: false,
            frame: 0,
            #[cfg(target_os = "windows")]
            hwnd,
            #[cfg(target_os = "windows")]
            title_press: None,
            started: Instant::now(),
            launched_spotify: false,
            start_after_apply: false,
            engine_owned: false,
            engine_deadline: None,
            engine_recoveries: 0,
            engine_ready: false,
            start_after_setup: false,
            just_updated: false,
            hide_until: None,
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
            update_installing: None,
            update_error: None,
            report: crate::report::ReportState::new(),
            lyrics: None,
            lyrics_for: String::new(),
            lyrics_main: crate::lyrics_view::Scroll::new(),
            lyrics_pop: crate::lyrics_view::Scroll::new(),
            lyrics_epoch: 0,
            frame_probe: FrameProbe::from_env(),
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
            ext_stamp,
            ext_checked: Instant::now(),
            live_at: Instant::now(),
            edit_details: None,
            pending_edit_details: None,
            delete_playlist: None,
            search_tab: 0,
            panel_open: false,
            timers: crate::timers::Timers::default(),
            ab: crate::abloop::AbLoop::default(),
            loop_at: Instant::now(),
            stats: None,
            stats_key: String::new(),
            stats_asked: false,
            mini: crate::mini::Mini { open: false, rect: [0.0, 0.0, 368.0, 132.0] },
            mini_saved_at: Instant::now(),
            fullscreen_open: false,
            engine_broken: None,
            loop_song: String::new(),
            timer_warned: false,
        };
        // The lyrics window comes back, at the size and spot it had, if it was open at the last
        // close. A --screenshot run opens one window only.
        app.lyrics_popout = app.settings.lyrics_window && app.screenshot.is_none();
        app.lyrics_win = app.settings.lyrics_window_rect;
        if app.screenshot.is_some() {
            if let Ok(v) = std::env::var("TONEBOX_SHOT_POPOUT") {
                let mut parts = v.split(['x', 'X']);
                let w = parts.next().and_then(|s| s.parse::<f32>().ok());
                let h = parts.next().and_then(|s| s.parse::<f32>().ok());
                if w.is_some() && h.is_some() {
                    // The small window's body is drawn in the main viewport for this picture.
                    app.shot_popout = true;
                }
            }
        }
        if booted {
            app.engine_owned = true;
            app.launched_spotify = true;
            app.last_launch = Some(Instant::now());
            app.engine_deadline = Some(Instant::now() + ENGINE_READY_GRACE);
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
            // Cached titles are shown before any live event arrives, so their characters need a
            // fallback font too (emoji included).
            if let Some(i) = &c.info {
                app.glyphs.see(&i.user);
            }
            if let Some(s) = &c.state {
                app.glyphs.see(&s.name);
                app.glyphs.see(&s.album.name);
                for a in &s.artists {
                    app.glyphs.see(&a.name);
                }
            }
            for t in &c.queue {
                app.glyphs.see(&t.name);
                app.glyphs.see(&t.album.name);
                for a in &t.artists {
                    app.glyphs.see(&a.name);
                }
            }
            // Do not display the previous listener's library before the live account is known.
            // Its first page arrives asynchronously; only account-scoped pins/explicit links persist.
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
            Some("stats") => app.route = Route::Stats,
            Some("settings") => app.route = Route::Settings,
            // A Spotify URI opens that page, so a screenshot can show a playlist.
            Some(p) if p.starts_with("spotify:") => {
                app.pages.insert(p.to_string(), PageData::Loading);
                app.bridge.send(Cmd::Open(p.to_string()));
                app.route = Route::Open(p.to_string());
            }
            Some("queue") => {
                app.settings.show_npv = true;
                app.right_mode = RightMode::Queue;
            }
            _ => {}
        }
        // --search "text" starts on the search page with that question already asked.
        if let Some(q) = args.iter().position(|a| a == "--search").and_then(|i| args.get(i + 1)) {
            app.search_q = q.clone();
            app.route = Route::Search;
        }
        // Tonebox updated itself: start the player at once when Spicetify's patch is current and
        // clean. Only refresh Spicetify (and start the player afterwards) when Spotify changed or
        // the patch is not clean, so an ordinary Tonebox update does not wait for a full apply.
        let before = app.settings.last_version.clone();
        if before != updater::CURRENT_VERSION {
            app.settings.last_version = updater::CURRENT_VERSION.to_string();
            app.save_settings();
            // An empty version with a settings file means an older Tonebox ran: that is an update too.
            if !before.is_empty() || had_settings {
                crate::logger::info(&format!("Tonebox updated {} -> {}", if before.is_empty() { "an earlier version" } else { &before }, updater::CURRENT_VERSION));
                app.just_updated = true;
                if app.setup.found && app.setup.cli.is_some() {
                    let player = Player::detect();
                    let clean = crate::spicetify::patch_problems(&app.setup.spotify_path).is_empty();
                    if update_needs_spicetify_apply(player.patch_current, clean) {
                        crate::logger::info("update: refreshing Spicetify before the player starts");
                        app.repair_engine();
                    } else {
                        crate::logger::info("update: Spicetify patch is current; starting the player");
                        app.begin_engine_start();
                    }
                }
            }
        }
        // --panel opens the "Make it yours" panel at start, so a screenshot can show it.
        if std::env::args().any(|a| a == "--panel") {
            app.panel_open = true;
        }
        // TONEBOX_THEME draws one theme without saving it, so a screenshot can show any theme.
        if let Ok(t) = std::env::var("TONEBOX_THEME") {
            if crate::themes::find(&t).is_some() {
                app.settings.builtin = t;
            }
        }
        app.apply_theme(&cc.egui_ctx);
        app
    }

    pub fn listen_for_shared_tracks(
        &mut self,
        ctx: &egui::Context,
        cold: Option<crate::shared_link::Track>,
    ) {
        if self.screenshot.is_some() {
            return;
        }
        let wake = ctx.clone();
        self.shared_receiver =
            crate::shared_link::Receiver::start(move || wake.request_repaint()).ok();
        self.shared_pending = cold.map(crate::shared_link::Pending::new);
    }
    fn receive_shared_links(&mut self, ctx: &egui::Context) {
        if let Some(track) = self
            .shared_receiver
            .as_ref()
            .and_then(|r| r.inbox.try_iter().last())
        {
            self.shared_pending = Some(crate::shared_link::Pending::new(track));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }
    fn pump_shared_links(&mut self, ctx: &egui::Context) {
        let Some(p) = self.shared_pending.as_mut() else {
            return;
        };
        if Instant::now() >= p.until {
            let url = p.track.spotify_url();
            self.shared_pending = None;
            ctx.open_url(egui::OpenUrl::new_tab(url));
            self.notify("ToneBox's player didn't answer. Opening this track in Spotify.");
        } else {
            if !p.sent && self.conn == Conn::Connected && self.engine_ready {
                p.sent = true;
                self.bridge
                    .send(Cmd::SharedPlay(p.track.clone(), p.until, p.ticket.clone()));
            } else if !p.attempted_boot && !p.sent && self.conn != Conn::Connected {
                p.attempted_boot = true;
                // A clicked play link may start a missing local engine, but must never kill or repatch an existing Spotify.
                if !self.launched_spotify
                    && !self.cli_busy.load(Ordering::SeqCst)
                    && self.setup.found
                    && crate::engine::installed(&self.setup.spotify_path)
                    && !crate::engine::spotify_running()
                {
                    self.start_spotify(true);
                }
            }
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn shared_play_result(
        &mut self,
        ctx: &egui::Context,
        ticket: crate::shared_link::Ticket,
        outcome: crate::shared_link::Outcome,
    ) {
        // A successful API invocation is not playback: only a live, exact-URI State confirms it.
        if outcome == crate::shared_link::Outcome::Accepted
            || !self
                .shared_pending
                .as_ref()
                .is_some_and(|p| p.ticket.same(&ticket) && p.sent)
        {
            return;
        }
        let pending = self.shared_pending.take().unwrap();
        match outcome {
            crate::shared_link::Outcome::Unavailable => {
                ctx.open_url(egui::OpenUrl::new_tab(pending.track.spotify_url()));
                self.notify("ToneBox couldn't play this track. Opening Spotify.");
            }
            crate::shared_link::Outcome::Ad => {
                self.notify("Spotify is playing an ad. Open the link again after it finishes.")
            }
            crate::shared_link::Outcome::Accepted => {}
        }
    }
    fn observe_shared_play(&mut self, s: &PlayerState) {
        if s.playing
            && !s.ad
            && !s.buffering
            && self
                .shared_pending
                .as_ref()
                .is_some_and(|p| p.sent && p.track.spotify_uri() == s.uri)
        {
            self.shared_pending = None;
        }
    }

    fn set_presence_options(&mut self) {
        let on=self.settings.discord.enabled && self.settings.discord.id().is_some() && self.screenshot.is_none();
        self.bridge.send(Cmd::PresenceWatch(on,on && self.settings.discord.avatar));
        // Wait for a new live snapshot; never reuse cached account or song data.
        self.presence.sync(&self.settings.discord,None);
    }

    fn save_cache(&self) {
        let c = SessionCache {
            info: self.info.clone(),
            library: vec![], // never persist provider-discovered library rows or history metadata
            state: self.have_state.then(|| self.state.clone()),
            queue: self.queue.iter().take(20).cloned().collect(),
        };
        let p = cache_path();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, serde_json::to_string(&c).unwrap_or_default());
    }

    fn save_settings(&self) {
        // Offline fixtures must never touch the user's real configuration.
        #[cfg(test)]
        if self.offline_fixture { return; }
        let p = settings_path();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, serde_json::to_string_pretty(&self.settings).unwrap_or_default());
    }

    /// The built-in theme the person picked, if any.
    fn render_profile(&self) -> &str {
        crate::themes::catalog::selected(&self.settings.builtin).map(|e| e.profile).unwrap_or(&self.settings.builtin)
    }
    fn active_builtin(&self) -> Option<&'static crate::themes::BuiltinTheme> {
        crate::themes::find(self.render_profile())
    }

    /// The shape the active theme gives the window (scale, corners, gap, row height).
    fn shape(&self) -> crate::themes::Shape {
        match self.catalog_family() {
            "Blossom" => crate::themes::Shape {gap:0.,..Default::default()},
            "SharkBlue" => crate::themes::Shape {gap:8.,radius:8,..Default::default()},
            _=>self.active_builtin().map(|b| crate::themes::shape(b.name)).unwrap_or_default(),
        }
    }

    /// Corner rounding for cards, read from the active theme.
    fn card_radius(&self) -> CornerRadius {
        CornerRadius::same(self.shape().radius)
    }

    fn active_theme(&self) -> (String, String) {
        if let Some(e)=crate::themes::catalog::selected(&self.settings.builtin) { return (e.name.into(),self.settings.scheme.clone()); }
        if let Some(b) = self.active_builtin() {
            return (b.name.to_string(), String::new());
        }
        if self.settings.follow_spicetify || self.settings.theme.is_empty() {
            (self.setup.current_theme.clone(), self.setup.color_scheme.clone())
        } else {
            (self.settings.theme.clone(), self.settings.scheme.clone())
        }
    }

    fn theme_files_stamp(&self) -> Option<SystemTime> {
        let (t, _) = self.active_theme();
        // The config is watched even when a Tonebox theme is in use: it also says which extensions
        // run, and that must not wait for a restart.
        let config = std::fs::metadata(&self.setup.config_path).and_then(|m| m.modified()).ok();
        let css = custom::stamp(&custom::css_path());
        let Some(theme) = self.setup.theme(&t) else { return [config, css].into_iter().flatten().max() };
        let a = std::fs::metadata(theme.dir.join("color.ini")).and_then(|m| m.modified()).ok();
        let b = std::fs::metadata(theme.dir.join("user.css")).and_then(|m| m.modified()).ok();
        [a, b, config, css].into_iter().flatten().max()
    }

    /// Colours and fonts from the chosen Spicetify theme.
    fn apply_theme(&mut self, ctx: &egui::Context) {
        self.album_sample = None;
        let (t, s) = self.active_theme();
        let builtin = self.active_builtin();
        self.pal = match builtin {
            Some(b) => b.palette(),
            None => self.setup.palette(&t, &s),
        };
        if let Some(e)=crate::themes::catalog::selected(&self.settings.builtin) { e.apply(&self.settings.scheme,&mut self.pal); }
        self.normalize_flow_palette();
        self.theme_stamp = self.theme_files_stamp();
        let theme = match builtin {
            Some(b) => crate::spicetify::Theme { name: b.name.to_string(), fonts: b.font.map(|f| vec![f.to_string()]).unwrap_or_default(), ..Default::default() },
            None => self.setup.theme(&t).cloned().unwrap_or_default(),
        };
        // The person's own CSS goes over the theme, and their script's colours over that.
        if let Ok(text) = std::fs::read_to_string(custom::css_path()) {
            // Follow an outside edit only when the editor shows the active CSS, not a loaded snippet.
            if self.css_text == self.css_saved && self.css_snippet.is_none() {
                self.css_text = text.clone();
                self.css_baseline = text.clone();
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
        self.install_style(ctx, theme);
    }

    fn install_style(&mut self, ctx: &egui::Context, theme: crate::spicetify::Theme) {
        // The theme's own shape (how large the window draws) unless the person's CSS sets a zoom.
        let shape_zoom = self.active_builtin().map(|b| crate::themes::shape(b.name).zoom).unwrap_or(1.0);
        match self.css_info.zoom {
            Some(z) => {
                ctx.set_zoom_factor(z);
                self.zoom_set = true;
            }
            None => {
                ctx.set_zoom_factor(shape_zoom);
                self.zoom_set = shape_zoom != 1.0;
            }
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
        // BurntSienna explicitly requests Montserrat. Bundle the upstream OFL font: no
        // network request or OS installation. A personal custom font always takes precedence.
        let bundled_ui = self.port_sienna() && self.css_info.font.is_none();
        if bundled_ui {
            let bytes = include_bytes!("../themes/marketplace/BurntSienna/font/Montserrat.ttf");
            for (key, weight) in [("theme-ui",400.0),("theme-bold",700.0)] {
                let mut data = egui::FontData::from_static(bytes);
                data.tweak.coords.push(b"wght", weight);
                fonts.font_data.insert(key.into(), Arc::new(data));
            }
        }
        if has_ui || bundled_ui {
            fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "theme-ui".into());
        }
        if has_mono {
            fonts.families.entry(egui::FontFamily::Monospace).or_default().insert(0, "theme-mono".into());
        }
        let expressive_mono=matches!(self.expressive_kind(),Some(crate::themes::expressive::Kind::Text|crate::themes::expressive::Kind::Terminal)) && self.css_info.font.is_none();
        if expressive_mono {let mut mono=fonts.families.get(&egui::FontFamily::Monospace).cloned().unwrap_or_default();let prop=fonts.families.entry(egui::FontFamily::Proportional).or_default();mono.extend(prop.iter().cloned());mono.dedup();*prop=mono;}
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
        if (has_bold || bundled_ui) && !expressive_mono {
            bold_list.insert(0, "theme-bold".into());
        }
        fonts.families.insert(egui::FontFamily::Name("bold".into()), bold_list);
        ctx.set_fonts(fonts);
        self.lyrics_epoch = self.lyrics_epoch.wrapping_add(1);
        self.set_palette_visuals(ctx);
    }

    fn set_palette_visuals(&self,ctx:&egui::Context) {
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
        // Leaving the CSS editor with unsaved text asks first; the route change waits for the answer.
        if self.route == Route::Customize && r != Route::Customize && self.css_unsaved() {
            if self.css_prompt.is_none() {
                self.css_prompt = Some(CssPrompt::Unsaved(CssAction::Navigate(r)));
            }
            return;
        }
        self.go_now(r);
    }

    fn go_now(&mut self, r: Route) {
        self.pending_edit_details = None;
        if self.route != r {
            self.back.push(std::mem::replace(&mut self.route, r.clone()));
            self.fwd.clear();
            audio::disarm_clear();
        }
        if let Route::Open(uri) = &r {
            match self.pages.get(uri) {
                Some(PageData::Loading) => {}
                Some(PageData::Ready(_)) if uri.starts_with("spotify:playlist:") => {
                    // Keep the open page visible while metadata and tracks are resynced.
                    self.bridge.send(Cmd::PlaylistRefresh(uri.clone()));
                }
                Some(PageData::Ready(_)) => {
                    if self.mixes.revisit_due(uri) {
                        self.pages.insert(uri.clone(), PageData::Loading);
                        self.bridge.send(Cmd::Open(uri.clone()));
                    }
                }
                _ => {
                    self.pages.insert(uri.clone(), PageData::Loading);
                    self.bridge.send(Cmd::Open(uri.clone()));
                }
            }
        }
        if r == Route::Search {
            self.focus_search = true;
        }
    }

    /// Keep a sidebar playlist card in step with refreshed metadata without reloading the library.
    fn sync_sidebar_playlist(&mut self, uri: &str, name: &str, img: &str, custom_img: bool, editable: bool) {
        let mut changed = false;
        for c in &mut self.library {
            if c.uri == uri && (c.custom_img != custom_img || c.editable != editable || (!name.is_empty() && c.name != name) || (!img.is_empty() && c.img != img)) {
                if !name.is_empty() { c.name = name.to_string(); }
                if !img.is_empty() { c.img = img.to_string(); }
                c.custom_img = custom_img;
                c.editable = editable;
                changed = true;
            }
        }
        if changed { self.cache_dirty = true; }
    }

    /// Merge freshly resynced playlist metadata and changed tracks into an open page.
    fn apply_playlist_refresh(&mut self, uri: &str, r: Result<Collection, String>) {
        match r {
            Ok(meta) => {
                if meta.source_account.is_empty() || meta.source_account != self.mixes.account {
                    return;
                }
                if !meta.name.is_empty() {
                    self.sync_sidebar_playlist(uri, &meta.name, &meta.img, meta.custom_img, meta.editable);
                }
                if self.pending_edit_details.as_deref() == Some(uri) {
                    self.pending_edit_details = None;
                    if self.edit_details.is_none() && meta.own && meta.editable {
                        self.open_edit_details(uri, &meta);
                    }
                }
                let img_ready = self.images.prepare(&meta.img);
                let mut title = None;
                let mut pending_img = None;
                let mut clear_pending = false;
                let mut tracks_changed = false;
                if let Some(PageData::Ready(c)) = self.pages.get_mut(uri) {
                    let mut changed = false;
                    if c.img != meta.img {
                        if img_ready {
                            c.img = meta.img.clone();
                            changed = true;
                            clear_pending = true;
                        } else {
                            pending_img = Some(meta.img.clone());
                        }
                    } else {
                        clear_pending = true;
                    }
                    if c.name != meta.name && !meta.name.is_empty() { c.name = meta.name.clone(); changed = true; }
                    if c.sub != meta.sub && !meta.sub.is_empty() { c.sub = meta.sub.clone(); changed = true; }
                    if c.desc != meta.desc { c.desc = meta.desc.clone(); changed = true; }
                    if c.owner != meta.owner { c.owner = meta.owner.clone(); changed = true; }
                    if c.own != meta.own { c.own = meta.own; changed = true; }
                    if c.editable != meta.editable { c.editable = meta.editable; changed = true; }
                    if c.custom_img != meta.custom_img { c.custom_img = meta.custom_img; changed = true; }
                    if c.published != meta.published { c.published = meta.published; changed = true; }
                    if meta.items_status.is_empty() {
                        let old = crate::recommend::playlist_fingerprint(&c.tracks);
                        let new = crate::recommend::playlist_fingerprint(&meta.tracks);
                        if old != new || c.truncated != meta.truncated || c.partial != meta.partial || !c.items_status.is_empty() {
                            c.tracks = meta.tracks.clone();
                            c.truncated = meta.truncated;
                            c.partial = meta.partial;
                            c.items_status.clear();
                            tracks_changed = true;
                            changed = true;
                        }
                    }
                    if changed { title = Some(c.name.clone()); }
                }
                if let Some(img) = pending_img {
                    self.pending_playlist_images.insert(uri.to_string(), (img, Instant::now()));
                } else if clear_pending {
                    self.pending_playlist_images.remove(uri);
                }
                if let Some(name) = title {
                    self.playlist_metadata_update(uri, &name);
                }
                if tracks_changed {
                    self.request_recommendations(uri);
                }
            }
            Err(e) => {
                crate::logger::warn(&format!("playlist refresh failed ({uri}): {e}"));
                if self.pending_edit_details.as_deref() == Some(uri) {
                    self.pending_edit_details = None;
                    self.notify(format!("Couldn't open playlist details: {e}"));
                } else {
                    self.notify(format!("Couldn't refresh the playlist: {e}"));
                }
            }
        }
    }

    /// Swap in a resynced cover once its image is ready; keep the old cover visible until then.
    fn apply_pending_playlist_images(&mut self) {
        if self.pending_playlist_images.is_empty() {
            return;
        }
        let pending: Vec<(String, String, Instant)> = self
            .pending_playlist_images
            .iter()
            .map(|(uri, (img, at))| (uri.clone(), img.clone(), *at))
            .collect();
        for (uri, img, at) in pending {
            if self.images.prepare(&img) {
                if let Some(PageData::Ready(c)) = self.pages.get_mut(&uri) {
                    c.img = img;
                }
                self.pending_playlist_images.remove(&uri);
            } else if at.elapsed() > Duration::from_secs(10) {
                crate::logger::warn(&format!("cover refresh timed out ({uri})"));
                self.pending_playlist_images.remove(&uri);
            }
        }
    }

    fn control(&mut self, name: &'static str, arg: serde_json::Value) {
        self.bridge.send(Cmd::Control(name, arg));
    }

    fn seed_tracks(&self, uri: &str) -> Vec<Track> {
        match self.pages.get(uri) {
            Some(PageData::Ready(c)) => c.tracks.clone(),
            _ => Vec::new(),
        }
    }

    /// Ask the engine for suggested songs when this playlist's track list changed since the last
    /// request. The rest of the suggestions stay cached until the fingerprint changes.
    fn request_recommendations(&mut self, uri: &str) {
        if !uri.starts_with("spotify:playlist:") || self.can_open_without_playlist_action(uri) {
            return;
        }
        let tracks = self.seed_tracks(uri);
        if tracks.is_empty() {
            return;
        }
        let fingerprint = crate::recommend::playlist_fingerprint(&tracks);
        // A failure is never kept as an answer: the page or the Try again button may ask again.
        if let Some(e) = self.recs.get(uri) {
            if e.fingerprint == fingerprint && !matches!(e.state, RecState::Failed(_)) {
                return;
            }
        }
        if self.recs.len() >= 24 {
            self.recs.clear();
        }
        self.rec_ticket = self.rec_ticket.wrapping_add(1);
        let ticket = self.rec_ticket;
        self.recs.insert(uri.to_string(), RecCacheEntry { fingerprint, ticket, state: RecState::Loading });
        // Keep the engine work small: four evenly spread songs for audio analysis and the top
        // three artists in the playlist for the fallback candidate source.
        let n = tracks.len();
        let mut samples: Vec<String> = Vec::new();
        for i in 0..4 {
            let idx = if n <= 4 { i } else { i * (n - 1) / 3 };
            if let Some(t) = tracks.get(idx) {
                if t.uri.starts_with("spotify:track:") && !samples.contains(&t.uri) {
                    samples.push(t.uri.clone());
                }
            }
        }
        let mut counts: HashMap<&str, (usize, &str)> = HashMap::new();
        for t in &tracks {
            if let Some(a) = t.artists.first() {
                if a.uri.starts_with("spotify:artist:") {
                    counts.entry(a.uri.as_str()).or_insert((0, a.name.as_str())).0 += 1;
                }
            }
        }
        let mut artists: Vec<(usize, &str, &str)> = counts.into_iter().map(|(uri, (n, name))| (n, uri, name)).collect();
        artists.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(b.2)));
        let artists: Vec<String> = artists.into_iter().take(3).map(|(_, uri, _)| uri.to_string()).collect();
        self.bridge.send(Cmd::Recommendations { uri: uri.to_string(), ticket, samples, artists });
    }

    fn apply_recommendations(&mut self, uri: &str, ticket: u64, r: Result<crate::recommend::RecPayload, String>) {
        let seed = self.seed_tracks(uri);
        let Some(entry) = self.recs.get_mut(uri) else { return; };
        if entry.ticket != ticket {
            // A late reply for an older track list must not replace newer suggestions.
            return;
        }
        entry.state = match r {
            Ok(p) => RecState::Ready(crate::recommend::build_recommendations(&seed, &p)),
            Err(e) => {
                crate::logger::warn(&format!("recommendations failed ({uri}): {e}"));
                RecState::Failed(e)
            }
        };
    }

    /// Change the library or a playlist; `done` is shown when Spotify accepted it, and the
    /// sidebar plus the pages in `reload` are read again so they show the change.
    fn edit(&mut self, op: &'static str, arg: serde_json::Value, done: impl Into<String>, reload: &[&str]) {
        let reload: Vec<String> = reload.iter().filter(|u| self.pages.contains_key(**u)).map(|u| u.to_string()).collect();
        self.bridge.send(Cmd::Edit { op, arg, done: done.into(), reload });
    }

    /// Pick an image for one of the person's own playlists, prepare it and upload it through
    /// Spotify's own playlist endpoint. Refusals and invalid files stay a notice and change nothing.
    fn change_playlist_image(&mut self, uri: &str) {
        #[cfg(test)]
        if self.offline_fixture {
            self.notify(format!("Choose photo: {uri}"));
            return;
        }
        if self.conn != Conn::Connected {
            self.notify("Connect to Spotify before changing a playlist image.");
            return;
        }
        #[cfg(target_os = "windows")]
        let owner = self.hwnd;
        #[cfg(not(target_os = "windows"))]
        let owner = 0;
        let Some(path) = crate::playlist_image::pick_image(owner) else { return };
        if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > crate::playlist_image::MAX_INPUT_BYTES {
            self.notify("That image is too large to use as a playlist cover.");
            return;
        }
        let bytes = match std::fs::read(&path) {
            Ok(b) if b.len() as u64 <= crate::playlist_image::MAX_INPUT_BYTES => b,
            Ok(_) => {
                self.notify("That image is too large to use as a playlist cover.");
                return;
            }
            Err(_) => {
                self.notify("Couldn't read that image file.");
                return;
            }
        };
        match crate::playlist_image::prepare(&bytes) {
            Ok(jpeg) => {
                let arg = crate::playlist_image::upload_arg(uri, &jpeg);
                let reload = uri.to_string();
                self.edit("uploadPlaylistImage", arg, "Playlist image updated", &[reload.as_str()]);
            }
            Err(e) => self.notify(format!("Couldn't use that image: {e}.")),
        }
    }

    /// Open Edit details for a playlist that is already loaded in the page cache.
    fn open_edit_details_from_page(&mut self, uri: &str) {
        let Some(PageData::Ready(data)) = self.pages.get(uri) else { return };
        let data = data.clone();
        self.open_edit_details(uri, &data);
    }

    /// Open Edit details from a sidebar card; fetch fresh metadata when the page is not loaded.
    fn open_edit_details_from_card(&mut self, uri: &str, card: &Card) {
        if !uri.starts_with("spotify:playlist:") || !card.own || !card.editable { return; }
        if let Some(PageData::Ready(data)) = self.pages.get(uri) {
            if data.own && data.editable {
                let data = data.clone();
                self.open_edit_details(uri, &data);
                return;
            }
        }
        self.pending_edit_details = Some(uri.to_string());
        self.bridge.send(Cmd::PlaylistRefresh(uri.to_string()));
    }

    /// Open the Edit details dialog with the playlist's current name, description and visibility.
    fn open_edit_details(&mut self, uri: &str, data: &Collection) {
        if !uri.starts_with("spotify:playlist:") || !data.own || !data.editable {
            return;
        }
        self.pending_edit_details = None;
        self.edit_details = Some(EditDetailsDraft {
            uri: uri.to_string(),
            name: data.name.clone(),
            description: data.desc.clone(),
            published: data.published,
            original_name: data.name.clone(),
            original_description: data.desc.clone(),
            original_published: data.published,
            img: data.img.clone(),
            custom_img: data.custom_img,
        });
    }

    /// Clear a custom cover on one of the person's own editable playlists and refresh the page
    /// and sidebar thumbnail through the normal playlist resync.
    fn remove_playlist_image(&mut self, uri: &str) {
        #[cfg(test)]
        if self.offline_fixture {
            self.notify(format!("Remove photo: {uri}"));
            return;
        }
        if self.conn != Conn::Connected {
            self.notify("Connect to Spotify before changing a playlist image.");
            return;
        }
        self.edit("removePlaylistImage", json!({"uri": uri}), "Playlist photo removed", &[]);
    }

    /// Save or remove an item from Your Library. The pill and the sidebar change at once, and
    /// roll back when Spotify refuses the write. Only membership changes; a playlist and its
    /// songs stay in Spotify, so removing an own playlist can be undone by saving it again.
    fn toggle_library_saved(&mut self, uri: &str, save: bool, card: Option<Card>) {
        if self.library_toggle.is_some() {
            return;
        }
        let Some(toggle) = LibraryToggle::start(&mut self.library, uri, save, card) else {
            return;
        };
        let done = if save { "Saved to Your Library" } else { "Removed from Your Library" };
        self.library_toggle = Some(toggle);
        self.edit(library_edit_op(save), json!(uri), done, &[]);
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


    /// The "Add to playlist" submenu shared by song rows and the now-playing bar.
    fn add_to_playlist_menu(&mut self, ui: &mut Ui, uri: &str, name: &str) {
        ui.menu_button(menu_atoms(Icon::Library, "Add to playlist"), |ui| {
            ui.set_min_width(200.0);
            if menu_action(ui, Icon::Plus, "New playlist", None, true).clicked() {
                self.new_playlist = Some((name.to_string(), vec![uri.to_string()]));
                ui.close();
            }
            ui.separator();
            let lists = self.editable_playlists();
            if lists.is_empty() {
                ui.label(egui::RichText::new("No playlists you can add to").color(self.c("subtext")));
            }
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for pl in lists {
                    if menu_action(ui, Icon::Library, &pl.name, None, true).clicked() {
                        self.add_to_playlist(&pl, vec![uri.to_string()]);
                        ui.close();
                    }
                }
            });
        });
    }

    /// Save to or remove from Liked Songs, worded by what Spotify says it is now.
    fn liked_menu_item(&mut self, ui: &mut Ui, uri: &str) {
        match self.is_liked(uri) {
            Some(true) => {
                if menu_action(ui, Icon::HeartFilled, "Remove from your Liked Songs", None, true).clicked() {
                    self.edit("libRemove", json!(uri), "Removed from Liked Songs", &[LIKED]);
                    ui.close();
                }
            }
            Some(false) => {
                if menu_action(ui, Icon::Heart, "Save to your Liked Songs", None, true).clicked() {
                    self.edit("libAdd", json!(uri), "Added to Liked Songs", &[LIKED]);
                    ui.close();
                }
            }
            // The list is still being read: never claim Save or Remove before it is known.
            None => {
                ui.add_enabled(false, egui::Button::new("Checking Liked Songs…"));
            }
        }
    }

    /// Check which editable playlists hold the playing song. Runs once when the player bar's
    /// menu opens, and again only if the playlist list itself changed while it stays open.
    fn ensure_playlist_check(&mut self, uri: &str, lists: &[Card]) {
        let uris: Vec<String> = lists.iter().map(|p| p.uri.clone()).collect();
        if self.playlist_check.as_ref().is_some_and(|c| c.uri == uri && c.playlists == uris) {
            return;
        }
        let state = if uris.is_empty() {
            PlaylistCheckState::Ready(HashMap::new())
        } else if self.conn == Conn::Connected {
            self.bridge.send(Cmd::PlaylistMembership { uri: uri.to_string(), playlists: uris.clone() });
            PlaylistCheckState::Loading
        } else {
            PlaylistCheckState::Failed
        };
        self.playlist_check = Some(PlaylistCheck { uri: uri.to_string(), playlists: uris, state });
    }

    /// Read one playlist again after an add or remove, after that edit has reached Spotify.
    fn refresh_playlist_check(&mut self, uri: &str, playlist: &str) {
        if self.conn != Conn::Connected {
            return;
        }
        self.bridge.send(Cmd::PlaylistMembership { uri: uri.to_string(), playlists: vec![playlist.to_string()] });
    }

    fn apply_playlist_membership(&mut self, uri: String, playlists: Vec<String>, result: Result<HashMap<String, PlaylistHit>, String>) {
        let Some(check) = self.playlist_check.as_mut() else {
            return;
        };
        if check.uri != uri {
            return;
        }
        match result {
            Ok(hits) => match &mut check.state {
                PlaylistCheckState::Ready(have) => {
                    for (playlist, mut hit) in hits {
                        if check.playlists.contains(&playlist) {
                            hit.pending = false;
                            have.insert(playlist, hit);
                        }
                    }
                }
                _ if playlists == check.playlists => {
                    check.state = PlaylistCheckState::Ready(hits);
                }
                _ => {}
            },
            Err(e) => {
                crate::logger::warn(&format!("playlist membership failed ({uri}): {e}"));
                if playlists == check.playlists {
                    check.state = PlaylistCheckState::Failed;
                }
            }
        }
    }

    fn playlist_hit(&self, uri: &str, playlist: &str) -> Option<PlaylistHit> {
        let check = self.playlist_check.as_ref()?;
        if check.uri != uri {
            return None;
        }
        let PlaylistCheckState::Ready(hits) = &check.state else {
            return None;
        };
        hits.get(playlist).cloned()
    }

    /// Add the song to a playlist, or take it out again. Keeps the menu open so several
    /// playlists can be picked in one go; the row waits for the fresh answer after the edit.
    fn toggle_playlist_song(&mut self, uri: &str, playlist: &Card, remove: bool) {
        let Some(hit) = self.playlist_hit(uri, &playlist.uri) else {
            return;
        };
        if hit.pending || hit.error {
            return;
        }
        if remove {
            if hit.uid.is_empty() {
                return;
            }
            self.edit("removeFrom", json!({"playlist": playlist.uri, "uri": uri, "uid": hit.uid}), format!("Removed from {}", playlist.name), &[&playlist.uri]);
        } else {
            self.add_songs(&playlist.uri, &playlist.name, vec![uri.to_string()], true);
        }
        if let Some(check) = self.playlist_check.as_mut()
            && check.uri == uri
            && let PlaylistCheckState::Ready(hits) = &mut check.state
            && let Some(entry) = hits.get_mut(&playlist.uri)
        {
            entry.present = !remove;
            entry.uid.clear();
            entry.error = false;
            entry.pending = true;
        }
        self.refresh_playlist_check(uri, &playlist.uri);
    }

    /// The menu behind the check in the player bar: add or remove the playing song from the
    /// person's playlists, start a new playlist, or take it out of Liked Songs.
    fn playlist_check_menu(&mut self, ui: &mut Ui, uri: &str, name: &str) {
        ui.set_min_width(230.0);
        let lists = self.editable_playlists();
        self.ensure_playlist_check(uri, &lists);
        if menu_action(ui, Icon::Plus, "New playlist", None, true).clicked() {
            self.new_playlist = Some((name.to_string(), vec![uri.to_string()]));
            ui.close();
            return;
        }
        ui.separator();
        let state = self.playlist_check.as_ref().map(|c| c.state.clone());
        match state {
            Some(PlaylistCheckState::Loading) => {
                let _ = menu_action(ui, Icon::Clock, "Checking playlists…", None, false);
            }
            Some(PlaylistCheckState::Failed) | None => {
                ui.label(egui::RichText::new("Couldn't check your playlists.").color(self.c("subtext")));
                if menu_action(ui, Icon::Forward, "Try again", None, true).clicked() {
                    self.playlist_check = None;
                }
            }
            Some(PlaylistCheckState::Ready(hits)) => {
                if lists.is_empty() {
                    ui.label(egui::RichText::new("No playlists you can add to").color(self.c("subtext")));
                }
                let mut toggled: Option<(Card, bool)> = None;
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for pl in &lists {
                        let hit = hits.get(&pl.uri);
                        let present = hit.is_some_and(|h| h.present);
                        let pending = hit.is_some_and(|h| h.pending);
                        let error = hit.is_some_and(|h| h.error);
                        let no_uid = present && hit.is_some_and(|h| h.uid.is_empty());
                        let status = if pending { Some(Icon::Clock) } else if present { Some(Icon::Check) } else { None };
                        let enabled = !pending && !error && !no_uid;
                        // The cover comes from the library card, as one image or a 2x2 collage. It
                        // loads in the background and keeps a neutral mark until it arrives or
                        // when there is none.
                        let cover = MenuCover::load(&mut self.images, &pl.img);
                        let activation =
                            menu_picture_action(ui, cover, status, &pl.name, enabled);
                        let tip = if error {
                            "Spotify did not answer for this playlist".to_string()
                        } else if pending {
                            "Checking this playlist…".to_string()
                        } else if no_uid {
                            "Spotify gave no row id to remove this song".to_string()
                        } else if present {
                            format!("Remove from {}", pl.name)
                        } else {
                            format!("Add to {}", pl.name)
                        };
                        if activation.on_hover_text(&tip).clicked() {
                            toggled = Some((pl.clone(), present));
                        }
                    }
                });
                if let Some((pl, remove)) = toggled {
                    self.toggle_playlist_song(uri, &pl, remove);
                }
            }
        }
        ui.separator();
        if menu_action(ui, Icon::HeartFilled, "Remove from your Liked Songs", None, true).clicked() {
            self.edit("libRemove", json!(uri), "Removed from Liked Songs", &[LIKED]);
            self.playlist_check = None;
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

    fn poll_updates(&mut self, ctx: &egui::Context) {
        let check_res = self
            .update_check
            .as_ref()
            .and_then(|slot| slot.lock().ok().and_then(|mut g| g.take()));
        if let Some(res) = check_res {
            self.update_check = None;
            let found = match res.outcome {
                updater::CheckOutcome::UpdateAvailable(rel) => {
                    let found = format!("v{} is newer", rel.version);
                    self.update_status = format!("Update v{} available on GitHub", rel.version);
                    let skipped = self.settings.skipped_version == rel.version;
                    if res.manual || !skipped {
                        self.update_dialog_open = true;
                    }
                    self.update_available = Some(rel);
                    self.update_error = None;
                    found
                }
                updater::CheckOutcome::UpToDate { latest } => {
                    let found = format!("up to date, v{latest} is the newest");
                    self.update_status = format!("Up to date (v{} · latest v{})", updater::CURRENT_VERSION, latest);
                    if res.manual {
                        self.notice = Some((format!("Tonebox v{} is up to date", updater::CURRENT_VERSION), Instant::now()));
                    }
                    found
                }
                updater::CheckOutcome::Error(reason) => {
                    // Never a limit or a status code to the person: only that it did not work.
                    self.update_status = "Could not check for updates.".to_string();
                    crate::logger::info(&format!("update check: failed, {reason}"));
                    if res.manual {
                        self.notice = Some(("Could not check for updates. Try again later.".into(), Instant::now()));
                    }
                    "could not check".to_string()
                }
            };
            self.settings.update_checked_at = updater::now_unix();
            self.settings.update_last_result = found;
            self.save_settings();
        }
        // Hold the "Updating Tonebox" notice for a moment, then start the silent installer. The
        // installer closes this window, finishes the copy, and opens the new version by itself.
        if let Some(since) = self.update_installing {
            if since.elapsed() > Duration::from_secs(30) {
                self.update_installing = None;
                self.update_download = None;
                self.update_setup_launched = false;
                let msg = "Tonebox Setup did not finish. Restart Tonebox to try again.".to_string();
                self.update_error = Some(msg.clone());
                self.notice = Some((msg, Instant::now()));
            } else if !self.update_setup_launched && since.elapsed() >= UPDATE_NOTICE_DELAY {
                let path = self
                    .update_download
                    .as_ref()
                    .and_then(|s| s.lock().ok().and_then(|g| g.file_path.clone()));
                match path {
                    Some(path) => match updater::launch_installer(&path) {
                        Ok(()) => {
                            self.update_setup_launched = true;
                            self.update_download = None;
                            crate::logger::info("update: silent installer started");
                        }
                        Err(err) => {
                            self.update_installing = None;
                            self.update_download = None;
                            self.update_setup_launched = false;
                            self.update_error = Some(err.clone());
                            self.notice = Some((err, Instant::now()));
                        }
                    },
                    None => {
                        self.update_installing = None;
                        self.update_download = None;
                        self.update_setup_launched = false;
                    }
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            return;
        }
        let dl_snap = self.update_download.as_ref().and_then(|s| s.lock().ok().map(|g| g.clone()));
        if let Some(dl) = dl_snap {
            match update_finish(&dl, self.update_setup_launched) {
                UpdateFinish::Started => {
                    self.update_installing = Some(Instant::now());
                    self.update_setup_launched = false;
                    self.update_error = None;
                    self.update_dialog_open = true;
                    crate::logger::info("update: showing restart notice before silent install");
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
                UpdateFinish::Failed(err) => {
                    self.update_download = None;
                    self.update_setup_launched = false;
                    self.update_error = Some(err.clone());
                    self.notice = Some((err, Instant::now()));
                }
                UpdateFinish::Cleared => {
                    self.update_download = None;
                    self.update_setup_launched = false;
                }
                UpdateFinish::Nothing => {}
            }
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
            Evt::Library(l, _) => {
                for c in l {
                    g.see(&c.name);
                    g.see(&c.sub);
                }
            }
            Evt::Weekly(account, uri, _, Ok(c)) if self.conn == Conn::Connected && account == &self.mixes.account
                && self.settings.mix_pins.weekly_uri(account) == Some(uri.as_str()) && c.source_account == *account
                && c.ctx == *uri && c.items_status.is_empty() && c.tracks.len() <= 100 => {
                g.see(&c.name);
                for t in &c.tracks {track(g,t);}
            }
            Evt::PlaylistRefresh(_, Ok(c)) => {
                g.see(&c.name);
                g.see(&c.desc);
                g.see(&c.owner);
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
            Evt::Recommendations(_, _, Ok(p)) => {
                for c in &p.candidates {
                    track(g, &c.track);
                }
            }
            Evt::Queue(q) | Evt::Recent(q) => {
                for t in q {
                    track(g, t);
                }
            }
            Evt::Info(i) => g.see(&i.user),
            Evt::Lyrics(Ok(l)) => {
                for line in &l.lines {
                    g.see(&line.words);
                }
            }
            Evt::Notice(n) => g.see(n),
            _ => {}
        }
    }

    fn pump(&mut self, ctx: &egui::Context) {
        // A spicetify command runs on its own thread and reports back without waking the window;
        // keep frames coming while it runs so its result (and the start after an apply) is handled
        // at once instead of on the next mouse move.
        if self.cli_busy.load(Ordering::SeqCst) {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        // The system setting for less animation can change while Tonebox runs.
        if self.less_motion_at.elapsed() >= Duration::from_secs(5) {
            self.less_motion_at = Instant::now();
            self.less_motion = system_wants_less_motion();
        }
        self.mixes.weekly.expire(Instant::now());
        self.mixes.expire_history(Instant::now());
        self.receive_shared_links(ctx);
        self.poll_updates(ctx);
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
                    if c != Conn::Connected {
                        self.library.clear();
                        self.library_loaded=false;
                        self.pages.clear();
                        self.pending_playlist_images.clear();
                        self.pending_edit_details = None;
                        self.recs.clear();
                        self.playlist_check = None;
                        self.mixes = Default::default();
                        self.engine_ready = false;
                    }
                    self.conn = c;
                    self.set_presence_options();
                }
                Evt::Info(i) => {
                    let previous=self.info.as_ref().map(|p|p.account.as_str()).unwrap_or("");
                    let known=!previous.is_empty();
                    // The first live identity that matches the cached one is not an account switch:
                    // keep a startup `--open`/`--page` route and its loading page.
                    let changed=previous!=i.account;
                    self.mixes.identify(&i.account);
                    if changed {
                        // Never carry links, old track results or previous-account pages across logins.
                        if known {self.pages.clear();} else {self.pages.retain(|_,p|matches!(p,PageData::Loading));}
                        self.pending_playlist_images.clear();
                        self.pending_edit_details = None;
                        self.recs.clear();
                        self.library.clear();
                        self.library_loaded=false;
                        self.search_res=None;
                        self.library_toggle=None;
                        self.back.clear();
                        self.fwd.clear();
                        if known && matches!(self.route,Route::Open(_)){self.route=Route::Home;}
                        // The bridge owns first-page recovery after identity changes.
                    }
                    if self.settings.mix_pins.migrate(&i.account,&mut self.settings.lib_pinned){self.save_settings();}
                    self.info = Some(i);
                    self.cache_dirty = true;
                }
                Evt::State(s) => {
                    // A logged-out or switched identity can arrive on the local state poll before
                    // the longer info interval. Drop cached weekly rows rather than displaying them.
                    if let Some(live) = &s.live_account && !self.mixes.account.is_empty() && *live != self.mixes.account {
                        self.mixes.identify("");
                        self.library.clear();
                        self.library_loaded=false;
                        self.pages.clear();
                        self.pending_playlist_images.clear();
                        self.pending_edit_details = None;
                        self.recs.clear();
                        self.library_toggle=None;
                        self.back.clear(); self.fwd.clear();
                        if matches!(self.route, Route::Open(_)) {self.route=Route::Home;}
                        self.bridge.send(Cmd::Refresh);
                    }
                    self.observe_shared_play(&s);
                    if !self.live_state {
                        self.live_state = true;
                        trace("player ready");
                    }
                    self.engine_ready = true;
                    if self.screenshot.is_none() && self.conn == Conn::Connected {
                        self.presence.sync(&self.settings.discord,Some((&s,s.pos)));
                    }
                    self.engine_deadline = None;
                    self.engine_recoveries = 0;
                    self.just_updated = false;
                    if s.uri != self.state.uri && self.settings.lean_engine {
                        engine::trim_after_track_change();
                    }
                    self.state = s;
                    self.state_at = Instant::now();
                    self.have_state = true;
                    // A working player clears an earlier broken-engine notice. A repeated patch on
                    // disk stays reported until a check or a repair says the files are clean:
                    // the running page may still be the one from before `spicetify apply`.
                    if self.engine_broken.is_some() && !self.engine_broken.as_deref().is_some_and(|r| r.starts_with("Spotify's page has a repeated Spicetify patch")) {
                        self.engine_broken = None;
                        crate::logger::info("engine: answering again");
                    }
                }
                Evt::Library(l, account) => {
                    if account.is_empty() || account != self.mixes.account || self.conn!=Conn::Connected {continue;}
                    trace("live library");
                    if let Some(t) = self.library_toggle.take() {
                        let has = l.iter().any(|c| c.uri == t.uri);
                        if has != t.save {
                            // Spotify accepted the call but its own list says otherwise: keep that
                            // list and drop the pending toggle so the pill tells the truth.
                            self.notify("Spotify did not change Your Library");
                        }
                    }
                    self.library = l;
                    self.library_loaded = true;
                    self.cache_dirty = true;
                }
                Evt::MixPage(offset, page) => {
                    if self.conn==Conn::Connected && !self.mixes.account.is_empty() && page.account==self.mixes.account {
                        for card in &page.cards { self.glyphs.see(&card.name); self.glyphs.see(&card.sub); }
                        self.mixes.accept(offset, page);
                    }
                }
                Evt::MixHistory(ticket, page) => {
                    if self.conn==Conn::Connected && !self.mixes.account.is_empty() && page.account==self.mixes.account {
                        for card in &page.cards { self.glyphs.see(&card.name); self.glyphs.see(&card.sub); }
                        self.mixes.accept_history(ticket,page,Instant::now());
                    }
                }
                Evt::LibraryEditFailed(save, uri) => {
                    if let Some(t) = self.library_toggle.take() {
                        if t.matches(save, &uri) {
                            t.rollback(&mut self.library);
                            self.cache_dirty = true;
                        } else {
                            self.library_toggle = Some(t);
                        }
                    }
                }
                Evt::Weekly(account, uri, ticket, r) => {
                    let linked = self.settings.mix_pins.weekly_uri(&self.mixes.account);
                    if self.conn == Conn::Connected && account == self.mixes.account && linked == Some(uri.as_str()) {
                        self.mixes.weekly.accept(ticket, &account, &uri, r, Instant::now());
                    }
                }
                Evt::PlaylistRefresh(uri, r) => self.apply_playlist_refresh(&uri, r),
                Evt::Page(uri, r) => {
                    if let Err(e) = &r {
                        crate::logger::error(&format!("page load failed ({uri}): {e}"));
                    }
                    match r {
                        Ok(mut c) => {
                            if uri.starts_with("spotify:playlist:") && (self.mixes.account.is_empty() || c.source_account != self.mixes.account) {
                                self.pages.remove(&uri);
                                continue;
                            }
                            if uri.starts_with("spotify:playlist:") && c.name.is_empty() {
                                c.name = self.library.iter().find(|x| x.uri == uri).map(|x|x.name.clone()).unwrap_or_default();
                            }
                            if uri.starts_with("spotify:playlist:") {self.playlist_metadata_update(&uri,&c.name);}
                            if uri.starts_with("spotify:playlist:") && !c.name.is_empty() {
                                self.sync_sidebar_playlist(&uri, &c.name, &c.img, c.custom_img, c.editable);
                            }
                            let items_readable = c.items_status.is_empty();
                            if uri.starts_with("spotify:playlist:") {
                                self.mixes.page_read(&uri, c.retry_seconds);
                            }
                            self.pages.insert(uri.clone(), PageData::Ready(c));
                            if items_readable && uri.starts_with("spotify:playlist:") {
                                self.request_recommendations(&uri);
                            }
                        }
                        Err(e) => {
                            self.pages.insert(uri, PageData::Failed(e));
                        }
                    }
                }
                Evt::Recommendations(uri, ticket, r) => self.apply_recommendations(&uri, ticket, r),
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
                Evt::PlaylistMembership { uri, playlists, result } => self.apply_playlist_membership(uri, playlists, result),
                Evt::UserUi(v) => self.take_script_ui(v),
                Evt::ScriptRan(r) => {
                    if let Err(e) = &r {
                        crate::logger::error(&format!("custom script error: {e}"));
                        self.script_log.push(("error".into(), e.clone()));
                        self.notify("Your script stopped with an error (see Customize)");
                    }
                    self.script_status = Some(r);
                }
                Evt::SharedPlay(ticket,outcome) => self.shared_play_result(ctx,ticket,outcome),
                Evt::Notice(n) => self.notify(n),
                Evt::Broken(r) => {
                    if r.is_some() {self.presence.sync(&self.settings.discord,None);}
                    // The engine answers but its Spicetify part did not load, or it works again.
                    // Either way the window says it at once, with one button that repairs it.
                    match r {
                        Some(why) => {
                            let mut reason = why;
                            // A broken page is often caused by a repeated custom-app patch from an
                            // apply. Name the exact declarations on disk next to Spotify's words.
                            if self.setup.found {
                                let problems = crate::spicetify::patch_problems(&self.setup.spotify_path);
                                if !problems.is_empty() {
                                    let detail = problems.join("; ");
                                    crate::logger::error(&format!("engine: Spotify's page has a repeated Spicetify patch: {detail}"));
                                    if !reason.contains("repeated Spicetify patch") {
                                        reason = format!("{reason} Spotify's page has a repeated Spicetify patch: {detail}.");
                                    }
                                }
                            }
                            if reason.contains("still starting") && self.engine_deadline.is_some() {
                                crate::logger::info("engine: still starting; waiting for the automatic recovery");
                            } else {
                                crate::logger::error(&format!("engine is not answering: {reason}"));
                                self.engine_broken = Some(reason);
                            }
                        }
                        None => {
                            // Keep a repeated patch on disk reported until the files are shown to
                            // be clean again; the page can work from before the bad apply.
                            if !self.engine_broken.as_deref().is_some_and(|r| r.starts_with("Spotify's page has a repeated Spicetify patch")) {
                                self.engine_broken = None;
                            }
                        }
                    }
                }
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
                            self.devices_msg = Some((format!("Connected to {name}."), true));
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
                    self.lyrics_epoch = self.lyrics_epoch.wrapping_add(1);
                    self.keep_word_times();
                    self.ask_word_times();
                }
            }
        }
        // First page is visible immediately. In the background, at most one discovery read at a
        // time: the existing visible history, then incremental saved library pages. No playback.
        if self.conn==Conn::Connected && !self.mixes.account.is_empty(){
            if let Some(ticket)=self.mixes.take_history(){
                self.bridge.send(Cmd::MixHistory{account:self.mixes.account.clone(),ticket});
            } else if let Some(offset)=self.mixes.take_auto_page(Instant::now()) {
                self.bridge.send(Cmd::MixPage(offset,self.mixes.account.clone()));
            }
            if let Some(delay)=self.mixes.next_discovery_wake(Instant::now()){ctx.request_repaint_after(delay);}
        }
        // A matching live-state event already in the queue wins over the timeout.
        self.pump_shared_links(ctx);
        self.images.pump(ctx);
        self.apply_pending_playlist_images();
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
        if let Some((ok, out)) = out {
            let applied = self.cli_apply.swap(false, Ordering::SeqCst);
            self.notify(out);
            self.reload_setup();
            self.check_spicetify_page(applied);
            // After an update or a repair: the player was left closed on purpose. Start it hidden
            // once the commands worked; a failed run drops the flag and leaves the engine closed.
            if std::mem::take(&mut self.start_after_apply) && ok {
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
                self.reload_setup();
                self.apply_theme(ctx);
            }
        }
        self.update_album_dynamic(ctx);
        // Extensions: a change to Spicetify's config or to a file in either Extensions folder is
        // read again within a second, so a row and the buttons that belong to an extension follow
        // at once. This also covers a change made in Spotify's Marketplace or by the CLI, not only
        // the switches on the Extensions page.
        if self.ext_checked.elapsed() > Duration::from_millis(1000) {
            self.ext_checked = Instant::now();
            let now = extensions::watch(&self.setup.config_path);
            if extensions::needs_reload(self.ext_stamp, now) {
                self.reload_setup();
                self.mp_asked = false;
                crate::logger::info("extensions: the list changed, so the rows and their buttons were read again");
            }
        }
        // The live list comes from Spotify's page, and the Marketplace can change it while Tonebox
        // runs. Read it again now and then, so a row says installed when its file is really there.
        if self.conn == Conn::Connected && self.live_at.elapsed() > Duration::from_secs(LIVE_LIST_S) {
            self.live_at = Instant::now();
            self.bridge.send(Cmd::Live);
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

    /// Reads Spicetify's setup again and remembers what was watched, so one change is not read
    /// twice and the extension rows and their buttons follow at once.
    fn reload_setup(&mut self) {
        self.setup = SpicetifySetup::load();
        self.ext_stamp = extensions::watch(&self.setup.config_path);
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
        if ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx) {
            return; // Foreground menus own navigation; do not act on a different selected row.
        }
        let input = ctx.input(|i| i.clone());
        let pressed = |k: Key, m: Modifiers| input.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == k && modifiers.matches_logically(m)));
        // Escape leaves the full screen first, before it clears a selected song.
        if self.fullscreen_open && pressed(Key::Escape, Modifiers::NONE) {
            self.fullscreen_open = false;
            crate::logger::info("full screen: closed with Escape");
            return;
        }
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
                    ctx.copy_text(bridge::song_link(&t.uri));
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
                self.new_playlist = Some((String::new(), vec![]));
            }
        }
        // A–B loop: mark where the part starts and ends, or clear it.
        if pressed(Key::A, Modifiers::ALT) {
            self.loop_song = self.state.uri.clone();
            let msg = self.ab.set_a(self.progress_ms());
            crate::logger::info(&format!("loop: {msg}"));
            self.notify(msg);
        }
        if pressed(Key::B, Modifiers::ALT) {
            match self.ab.set_b(self.progress_ms()) {
                Ok(msg) => {
                    crate::logger::info(&format!("loop: {msg}"));
                    self.notify(msg);
                }
                Err(e) => self.notify(e),
            }
        }
        if pressed(Key::X, Modifiers::ALT) {
            let had = self.ab.clear();
            crate::logger::info("loop: cleared");
            self.notify(if had { "Loop cleared" } else { "No loop was set" });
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
        if self.expressive_cover(p,rect,url){return url.split('|').next().and_then(|u|self.images.get(u)).map(|(_,c)|c)}
        let ph = self.c("card");
        let fg = self.c("subtext");
        let radius=if self.catalog_family()=="Blossom" && !round {rect.width().min(rect.height())*0.075} else {radius};
        cover(p, &mut self.images, rect, url, radius, round, ph, fg)
    }

    fn c(&self, k: &str) -> Color32 {
        self.pal.get(k)
    }

    fn catalog_family(&self) -> &str { crate::themes::catalog::selected(&self.settings.builtin).map(|e|e.name).unwrap_or("") }
    fn theme_role(&self, key:&str, fallback:&str) -> Color32 { self.pal.colors.get(key).copied().unwrap_or_else(||self.c(fallback)) }
    fn broad_transport_type(&self) -> bool { self.port_sienna() || self.catalog_family()=="SharkBlue" }
    fn port_sky(&self) -> bool { self.render_profile() == crate::themes::marketplace::STARRY }
    fn port_sienna(&self) -> bool { self.render_profile() == crate::themes::marketplace::SIENNA }
    fn panel_fill(&mut self) -> Color32 {
        // A person's explicit --spice-main wins even on transparent StarryNight panes.
        if self.port_sky() && !self.css_info.colors.contains_key("main") && !self.script_colors.contains_key("main") {
            return Color32::TRANSPARENT;
        }
        // With the cover glow on, panels are slightly see-through like the person's
        // TOVIE://PRISM "glass" mode; otherwise solid --spice-main.
        if self.expressive_kind().is_some() {return self.c("main")}
        if self.settings.cover_glow && self.glow_color().is_some() { with_alpha(self.c("main"), 0.86) } else { self.c("main") }
    }

    fn glow_color(&mut self) -> Option<Color32> {
        if self.expressive_kind().is_some() || !self.settings.cover_glow || self.state.ad || self.state.img.is_empty() {
            return None;
        }
        let url = self.state.img.clone();
        self.images.get(&url).map(|(_, c)| c)
    }

    /// Starts Windows' own move or resize loop for the main window from a hit-test code (HTCAPTION
    /// for the title bar, HTLEFT and the like for the resize grips). winit's drag_window and
    /// begin_resize set a gate that is only cleared on WM_EXITSIZEMOVE; when a posted message does
    /// not start a real loop, that gate stays on and silently drops every later drag and resize.
    /// Posting the message here skips that gate: the window follows the mouse from the first
    /// press, focused or not. A plain click returns from the loop on the button release.
    #[cfg(target_os = "windows")]
    fn native_drag(&self, hit: u32) {
        if self.hwnd == 0 {
            return;
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn ReleaseCapture() -> i32;
            fn PostMessageW(hwnd: *mut core::ffi::c_void, msg: u32, wparam: usize, lparam: isize) -> i32;
            fn GetCursorPos(p: *mut [i32; 2]) -> i32;
        }
        let mut p = [0i32; 2];
        unsafe {
            GetCursorPos(&mut p);
            let lparam = (((p[1] as i16 as u16) as isize) << 16) | ((p[0] as i16 as u16) as isize);
            ReleaseCapture();
            // WM_NCLBUTTONDOWN: Windows runs the move or resize loop in its window procedure.
            PostMessageW(self.hwnd as *mut core::ffi::c_void, 0x00A1, hit as usize, lparam);
        }
    }

    /// The OS title bar is off, so the window keeps its resize borders here: four thin edges and
    /// four corners. On Windows each starts Windows' native resize loop; elsewhere it is egui's
    /// own `BeginResize`.
    fn resize_grips(&mut self, ctx: &egui::Context, full: Rect) {
        use egui::{CursorIcon, PointerButton, ResizeDirection as Dir};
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
                    #[cfg(target_os = "windows")]
                    {
                        let hit = match dir {
                            Dir::NorthWest => 13,
                            Dir::North => 12,
                            Dir::NorthEast => 14,
                            Dir::West => 10,
                            Dir::East => 11,
                            Dir::SouthWest => 16,
                            Dir::South => 15,
                            Dir::SouthEast => 17,
                        };
                        self.native_drag(hit);
                    }
                    #[cfg(not(target_os = "windows"))]
                    ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
                }
                break;
            }
        }
    }

    // ------------------------------------------------------------------ top bar

    /// The left end of the top bar: (logo x, logo side, where the back/forward controls start),
    /// all proportional to the bar height: 14 px margin, 28 px logo and 10 px gap at 64 px.
    fn topbar_left(rect: Rect) -> (f32, f32, f32) {
        let h = rect.height();
        let side = h * 7.0 / 16.0;
        let x = rect.left() + h * 7.0 / 32.0;
        (x, side, x + side + h * 5.0 / 32.0)
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let ctx = ui.ctx().clone();
        let text = self.c("text");
        let sub = self.c("subtext");
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

        // The window buttons share the row with the toolbar, like Spotify's own top bar: close,
        // maximize or restore and minimize from the right edge in. The hit area is the full bar
        // height; the icon sits in a rounded chip on hover.
        let (bw, bh) = (40.0, 28.0);
        let mut right = rect.right() - 10.0;
        let mut buttons: Vec<(Icon, Rect)> = Vec::with_capacity(3);
        for icon in [Icon::Close, if maximized { Icon::Restore } else { Icon::Square }, Icon::Minus] {
            buttons.push((icon, Rect::from_min_max(pos2(right - bw, rect.top()), pos2(right, rect.bottom()))));
            right -= bw + 2.0;
        }

        // Left: the Tonebox logo, then back and forward. The logo scales with the bar height (see
        // topbar_left), so it stays centered and balanced with the 32 px controls.
        let (logo_x, logo_side, logo_end) = Self::topbar_left(rect);
        let mut x = logo_x;
        if let Some(logo) = self.logo.clone() {
            ui.painter().image(logo.id(), Rect::from_min_size(pos2(logo_x, rect.center().y - logo_side / 2.0), Vec2::splat(logo_side)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            x = logo_end;
        }
        let left_controls = x;
        ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_max(pos2(left_controls, rect.top()), pos2(rect.left() + 260.0, rect.bottom()))), |ui| {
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

        // Measure the real accessory widgets this frame. Optional Scripts/Update labels
        // change both with content and font; a fixed reserved width silently overlays Search.
        let accessories_left = self.nav_accessories(ui, rect, text, sub);
        let desired = 56.0 + (rect.width() * 0.34).clamp(280.0, 474.0);
        let left_end = left_controls + 32.0 * 2.0 + 4.0;
        let left_limit = left_end + 8.0;
        let right_limit = accessories_left - 8.0;
        let mid = rect.center().x;
        let symmetrical = 2.0 * (mid - left_limit).min(right_limit - mid);
        // Keep Home + Search on the window axis when they fit. In a crowded toolbar,
        // shorten Search before shifting the group the minimum necessary distance.
        let total = desired.min(symmetrical.max(216.0)).min((right_limit-left_limit).max(57.0));
        let search_w = total - 56.0;
        let x0 = (mid-total/2.0).min(right_limit-total).max(left_limit);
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

        // The empty parts of the bar drag the window: the gaps between the left controls,
        // Home + Search and the right icons. The drag starts on the press frame itself, like a
        // native title bar: egui's own drag_started waits for movement, and a late start can miss
        // Windows' move loop. On Windows the move loop is started directly (see native_drag).
        let drag_rects = [
            Rect::from_min_max(pos2(left_end + 6.0, rect.top()), pos2(home.left() - 4.0, rect.bottom())),
            Rect::from_min_max(pos2(sbox.right() + 4.0, rect.top()), pos2(accessories_left - 4.0, rect.bottom())),
        ];
        let mut dragging = false;
        let mut doubled = false;
        for (i, dr) in drag_rects.iter().enumerate() {
            if dr.width() <= 0.0 { continue; }
            let r = ui.interact(*dr, ui.scope_id().with(("top-drag", i)), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Default);
            dragging |= r.drag_started();
            doubled |= r.double_clicked();
        }
        #[cfg(target_os = "windows")]
        let _ = (dragging, doubled);
        #[cfg(target_os = "windows")]
        {
            let pressed = ctx.input(|i| i.pointer.primary_pressed());
            let press_pos = ctx.input(|i| i.pointer.press_origin());
            if pressed && press_pos.is_some_and(|q| drag_rects.iter().any(|r| r.contains(q))) {
                let q = press_pos.unwrap_or_default();
                // A press on a resize grip belongs to resize_grips, not to the top bar.
                let full = ctx.content_rect();
                let on_grip = q.x < full.left() + 4.0 || q.y < full.top() + 4.0 || (q.x < full.left() + 12.0 && q.y < full.top() + 12.0);
                if !on_grip {
                    let dbl = self.title_press.is_some_and(|(t, o)| t.elapsed() <= std::time::Duration::from_millis(500) && (o - q).length() <= 6.0);
                    if dbl {
                        self.title_press = None;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                    } else {
                        self.title_press = Some((Instant::now(), q));
                        self.native_drag(2); // HTCAPTION
                    }
                }
            }
        }
        // The native move loop fixes Windows only; retain the previous portable
        // motion-gated drag on other platforms (including their double-click behavior).
        #[cfg(not(target_os = "windows"))]
        {
            if dragging && !maximized && ctx.input(|i| i.pointer.is_decidedly_dragging()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if doubled {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            }
        }

        // The buttons: the app's rounded chips on hover, light grey for the two window ones and the
        // theme's error red for close.
        for (i, (icon, r)) in buttons.iter().enumerate() {
            let resp = ui.interact(*r, ui.scope_id().with(("window-button", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let close = *icon == Icon::Close;
            if resp.hovered() {
                ui.painter().rect_filled(Rect::from_center_size(r.center(), vec2(bw, bh)).shrink2(vec2(0.0, 2.0)), 8.0, if close { self.c("notification-error") } else { self.c("highlight-elevated") });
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

    /// Paint from the right and return the actual leftmost hit area for this frame.
    fn nav_accessories(&mut self, ui: &mut Ui, rect: Rect, text: Color32, sub: Color32) -> f32 {
        // Right side: Spicetify page, Spotify window, account.
        let extra_w = if self.update_available.is_some() { 116.0 } else { 0.0 };
        let right = Rect::from_min_max(pos2(rect.right() - TOPBAR_WIN_W - (if self.script_buttons.is_empty() { 320.0 } else { 390.0 }) - extra_w, rect.top()), pos2(rect.right() - TOPBAR_WIN_W, rect.bottom()));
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
            // The one way in to the reporter: the bug icon from Craft Anything's reporter. In a
            // narrow window the bar keeps room for Home + Search and leaves this icon out.
            if rect.width() >= 900.0 {
                let bug_resp = icon_button(ui, Icon::Bug, 32.0, 0.58, if self.route == Route::Report { self.c("accent") } else { sub }, text, true)
                    .on_hover_text("Send logs as a GitHub Issue");
                if bug_resp.clicked() {
                    self.go(Route::Report);
                }
            }
            // One way in to the settings and extra tools: "Make it yours". Its rows open the
            // Spicetify themes, the Extensions page, Spotify's own window and Extras, so no text
            // buttons of their own are needed here.
            panel::toggle_button(self, ui);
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
            r.left()
        }).inner
    }















    fn main_view(&mut self, ui: &mut Ui) {
        // With the last session cached, the page shows straight away while the engine starts.
        let cached = self.library_loaded && self.engine_starting();
        if self.conn != Conn::Connected && self.route != Route::Spicetify && self.route != Route::Extensions && self.route != Route::Customize && self.route != Route::Report && self.route != Route::Lyrics && self.route != Route::Stats && self.route != Route::Settings && !cached {
            self.connect_card(ui);
            return;
        }
        // The engine answers, but the part Tonebox talks to did not load: say why, with one button
        // that repairs it, instead of a page that spins or a play button that does nothing.
        if let Some(reason) = self.engine_broken.clone() {
            if matches!(self.route, Route::Weekly | Route::Home | Route::Search | Route::Open(_)) {
                self.engine_broken_card(ui, &reason);
                return;
            }
        }
        match self.route.clone() {
            Route::Home => self.home(ui),
            Route::Weekly => self.weekly_page(ui),
            Route::Search => self.search_page(ui),
            Route::Open(uri) => self.collection_page(ui, &uri),
            Route::Spicetify => self.spicetify_page(ui),
            Route::Extensions => self.extensions_page(ui),
            Route::Customize => self.customize_page(ui),
            Route::Lyrics => self.lyrics_page(ui),
            Route::Stats => self.stats_page(ui),
            Route::Settings => audio::page(self, ui),
            Route::Report => {
                let conn_summary = format!("{:?}", self.conn);
                let pal = self.pal.clone();
                if let Some(msg) = self.report.show(ui, &pal, self.port, &conn_summary) {
                    self.notify(msg);
                }
            }
        }
    }


























    // ------------------------------------------------------------ right panel
    fn right_panel(&mut self, ui: &mut Ui) {
        self.flow_side_gradient(ui);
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
        if self.drastic_skin()==Some(crate::themes::drastic::Skin::Flow) {ui.shrink_clip_rect(edge);ui.set_max_width(edge.width());} else {ui.set_clip_rect(edge.expand2(vec2(PANEL_GAP, 0.0)).intersect(ui.clip_rect().expand2(vec2(PANEL_GAP, 0.0))));}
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
            if !self.left_jacket() { ui.horizontal(|ui| {
                ui.add_space(16.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(w.max(40.)), Sense::hover());
                let p = ui.painter().clone();
                if self.state.ad {
                    p.rect_filled(r, 8.0, self.c("card"));
                    p.text(r.center(), Align2::CENTER_CENTER, "Advertisement", bold(22.0), sub);
                } else {
                    let url = if self.state.big.is_empty() { self.state.img.clone() } else { self.state.big.clone() };
                    if self.drastic_skin()==Some(crate::themes::drastic::Skin::Turntable) && self.have_state {
                        self.vinyl_slot(ui,r,&url);
                    } else {self.cov(&p, r, &url, 8.0, false);}
                }
            }); }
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
                    Frame::new().fill(card).corner_radius(self.card_radius()).inner_margin(Margin::same(16)).show(ui, |ui| {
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
                    Frame::new().fill(card).corner_radius(self.card_radius()).inner_margin(Margin::same(16)).show(ui, |ui| {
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
                        let row = ui.horizontal(|ui| {
                            self.mini_track(ui, &t, w - 32.0);
                        });
                        self.song_context_menu(&row.response, &t, "");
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

    /// A song as a small row (queue, history), draggable onto a playlist.
    fn mini_track_row(&mut self, ui: &mut Ui, t: &Track, w: f32) -> egui::Response {
        let (r, resp) = ui.allocate_exact_size(vec2(w, 56.0), Sense::click_and_drag());
        self.drag_song(&resp, t);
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

    /// The context menu shared by every album, artist, playlist and podcast card (Home,
    /// shelves, search results, Discography), so a card offers the same actions everywhere.
    fn card_menu(&mut self, ui: &mut Ui, c: &Card) {
        if menu_action(ui, Icon::Play, "Play", None, true).clicked() {
            self.play(&c.uri, None);
            ui.close();
        }
        if menu_action(ui, Icon::Forward, "Open", None, true).clicked() {
            self.go(Route::Open(c.uri.clone()));
            ui.close();
        }
        if c.kind != "collection" {
            if let Some(canonical) = made_for_you::playlist_uri(&c.uri) {
                if menu_action(ui, Icon::ExternalLink, "Open on Spotify", menu_key(Key::O), true).clicked() {
                    let url = format!("https://open.spotify.com/playlist/{}", &canonical["spotify:playlist:".len()..]);
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    ui.close();
                }
            }
            if let Some(link) = card_link(c) {
                ui.menu_button(menu_atoms(Icon::Forward, "Share"), |ui| {
                    if menu_action(ui, Icon::Link, "Copy link", menu_key(Key::C), true).clicked() {
                        ui.ctx().copy_text(link.clone());
                        self.notify("Link copied to clipboard");
                        ui.close();
                    }
                    if let Some(embed) = card_embed(c) {
                        if menu_action(ui, Icon::Code, "Copy embed code", None, true).clicked() {
                            ui.ctx().copy_text(embed.clone());
                            self.notify("Embed code copied");
                            ui.close();
                        }
                    }
                });
            }
            ui.separator();
            let locally_pinned = self.sidebar_pinned(c);
            if menu_action(ui, if locally_pinned {Icon::Unpin} else {Icon::Pin}, if locally_pinned {"Unpin"} else {"Pin"}, menu_key(Key::P), !self.mixes.account.is_empty()).clicked() {
                if self.toggle_sidebar_pin(c){self.save_settings();}
                ui.close();
            }
            let in_library = self.library.iter().any(|x| x.uri == c.uri);
            if in_library {
                // An own playlist in Your Library has no remove path: removing it would take the
                // playlist out of the library. Other items can leave the library safely.
                if !(c.kind == "playlist" && c.own) {
                    let label = if c.kind == "artist" { "Unfollow" } else { "Remove from Your Library" };
                    if menu_action(ui, Icon::Minus, label, None, true).clicked() {
                        self.toggle_library_saved(&c.uri, false, Some(c.clone()));
                        ui.close();
                    }
                }
            } else if matches!(c.kind.as_str(), "playlist" | "album" | "artist" | "show" | "audiobook") {
                let label = if c.kind == "artist" { "Follow" } else { "Save to Your Library" };
                if menu_action(ui, Icon::Plus, label, None, true).clicked() {
                    self.toggle_library_saved(&c.uri, true, Some(c.clone()));
                    ui.close();
                }
            }
            if c.kind == "playlist" {
                ui.separator();
                if menu_action(ui, Icon::Duplicate, "Make a duplicate", None, true).clicked() {
                    self.edit("duplicatePlaylist", json!({"uri": c.uri, "name": c.name}), format!("Duplicated {}", c.name), &[]);
                    ui.close();
                }
                if c.own {
                    if c.editable && menu_action(ui, Icon::Edit, "Edit details", None, true).clicked() {
                        self.open_edit_details_from_card(&c.uri, c);
                        ui.close();
                    }
                    if menu_action(ui, Icon::Trash, "Delete", None, true).clicked() {
                        self.delete_playlist = Some((c.uri.clone(), c.name.clone()));
                        ui.close();
                    }
                }
            }
        }
    }

    /// The song menu shared by song tables, the queue rows, the small song rows and the
    /// now-playing bar, so every place offers the same actions. `ctx` is the list or album a
    /// table plays from; an empty `ctx` plays the song on its own.
    fn song_menu(&mut self, ui: &mut Ui, t: &Track, ctx: &str) {
        if menu_action(ui, Icon::Play, "Play", None, true).clicked() {
            if ctx.is_empty() {
                let one = Track { uid: String::new(), idx: -1, ..t.clone() };
                self.play("", Some(&one));
            } else {
                self.play(ctx, Some(t));
            }
            ui.close();
        }
        if menu_action(ui, Icon::Next, "Play next", None, true).clicked() {
            self.control("playNext", json!(t.uri));
            self.notify("Playing next");
            ui.close();
        }
        if menu_action(ui, Icon::Queue, "Add to queue", None, true).clicked() {
            self.control("queue", json!(t.uri));
            self.notify("Added to queue");
            ui.close();
        }
        ui.separator();
        self.add_to_playlist_menu(ui, &t.uri, &t.name);
        self.liked_menu_item(ui, &t.uri);
        if !ctx.is_empty() && !t.uid.is_empty() {
            if let Some(pl) = self.library.iter().find(|c| c.uri == ctx && c.edit).cloned() {
                if menu_action(ui, Icon::Minus, "Remove from this playlist", None, true).clicked() {
                    self.edit("removeFrom", json!({"playlist": pl.uri, "uri": t.uri, "uid": t.uid}), format!("Removed from {}", pl.name), &[&pl.uri]);
                    ui.close();
                }
            }
        }
        ui.separator();
        if !t.album.uri.is_empty() && menu_action(ui, Icon::Album, "Go to album", None, true).clicked() {
            self.go(Route::Open(t.album.uri.clone()));
            ui.close();
        }
        if let Some(a) = t.artists.iter().find(|a| !a.uri.is_empty()) {
            if menu_action(ui, Icon::Artist, "Go to artist", None, true).clicked() {
                self.go(Route::Open(a.uri.clone()));
                ui.close();
            }
        }
        if menu_action(ui, Icon::Link, "Copy song link", menu_key(Key::C), true).clicked() {
            ui.ctx().copy_text(bridge::song_link(&t.uri));
            ui.close();
        }
        ui.menu_button(menu_atoms(Icon::Forward, "Share"), |ui| {
            if menu_action(ui, Icon::Link, "Copy song link", menu_key(Key::C), true).clicked() {
                ui.ctx().copy_text(bridge::song_link(&t.uri));
                self.notify("Link copied to clipboard");
                ui.close();
            }
            if let Some(embed) = song_embed(&t.uri) {
                if menu_action(ui, Icon::Code, "Copy embed code", None, true).clicked() {
                    ui.ctx().copy_text(embed.clone());
                    self.notify("Embed code copied");
                    ui.close();
                }
            }
        });
        self.script_menu_items(ui, &t.uri);
    }

    /// Opens the song menu on a right-click anywhere within `resp`, also on top of child
    /// widgets such as a queue row's remove button. Only real songs and episodes get the menu.
    fn song_context_menu(&mut self, resp: &egui::Response, t: &Track, ctx: &str) {
        if !(t.uri.starts_with("spotify:track:") || t.uri.starts_with("spotify:episode:")) {
            return;
        }
        let t2 = t.clone();
        resp.container_context_menu(|ui| self.song_menu(ui, &t2, ctx));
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
        // The narrow Flow queue must leave every navigation target reachable.
        if self.drastic_skin() == Some(crate::themes::drastic::Skin::Flow) {let _ = self.flow_queue_tabs(ui);} else { ui.horizontal(|ui| {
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
        }); }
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
            let now = Track::playing(&self.state);
            let row = ui.horizontal(|ui| {
                ui.add_space(16.0);
                self.mini_track(ui, &now, w);
            });
            self.song_context_menu(&row.response, &now, "");
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.label(egui::RichText::new(format!("Next up · {}", self.queue.len())).font(bold(16.0)));
            if !self.queue.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(16.0);
                    let fill = self.c("main-elevated");
                    let outline = Some(with_alpha(sub, 0.5));
                    if pill(ui, "Clear queue", fill, sub, outline).on_hover_text("Clear the queue").clicked() {
                        self.queue.clear();
                        self.control("queueClear", json!(null));
                        self.notify("Queue cleared");
                    }
                });
            }
        });
        if self.queue.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(egui::RichText::new("Nothing queued").color(sub));
            });
        }
        for (idx, t) in self.queue.clone().into_iter().enumerate() {
            self.queue_track_row(ui, &t, w, idx);
        }
        // A drag released outside the queue leaves no stale source marker behind.
        if !egui::DragAndDrop::has_payload_of_type::<DragSongs>(ui.ctx()) && !ui.ctx().input(|i| i.pointer.any_down()) {
            ui.data_mut(|d| d.remove_temp::<QueueDrag>(egui::Id::new("tonebox-queue-drag")));
        }
    }

    /// One song in the queue: the usual small row, a remove button on the right while the row is
    /// under the mouse, and a double click that plays it. The row keeps its playlist drag payload
    /// and can also be dragged onto another queue row to reorder the queue.
    fn queue_track_row(&mut self, ui: &mut Ui, t: &Track, w: f32, idx: usize) {
        const BTN: f32 = 28.0;
        let drag_id = egui::Id::new("tonebox-queue-drag");
        let accent = self.c("accent");
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(16.0);
            let rank_w=self.extra_queue_rank(ui,idx);
            let row_w = (w - 16.0 - BTN - rank_w).max(120.0);
            let resp = self.mini_track_row(ui, t, row_w);
            if resp.drag_started() {
                ui.data_mut(|d| d.insert_temp(drag_id, QueueDrag { from: idx, uri: t.uri.clone() }));
            }
            let mut drop_move: Option<(usize, usize)> = None;
            if egui::DragAndDrop::has_payload_of_type::<DragSongs>(ui.ctx()) {
                let drag = ui.data_mut(|d| d.get_temp::<QueueDrag>(drag_id));
                if let Some(drag) = drag {
                    if drag.from != idx && self.queue.get(drag.from).is_some_and(|q| q.uri == drag.uri) {
                        if resp.dnd_hover_payload::<DragSongs>().is_some() {
                            ui.painter().rect_stroke(resp.rect, 4.0, Stroke::new(1.5, accent), StrokeKind::Inside);
                        }
                        if let Some(payload) = resp.dnd_release_payload::<DragSongs>() {
                            if payload.uris.first().is_some_and(|u| u == &drag.uri) {
                                drop_move = Some((drag.from, idx));
                            }
                        }
                    }
                }
            }
            if resp.double_clicked() {
                self.play(&self.state.ctx.clone(), Some(t));
            }
            let (r, btn) = ui.allocate_exact_size(Vec2::splat(BTN), Sense::click());
            if resp.hovered() || btn.hovered() {
                let col = if btn.hovered() { self.c("text") } else { self.c("subtext") };
                icons::paint(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(12.0)), Icon::Close, col);
                if btn.on_hover_text("Remove from queue").clicked() {
                    self.control("queueRemove", json!({"uri": t.uri, "uid": t.uid}));
                    self.notify("Removed from queue");
                }
            }
            drop_move
        });
        if let Some((from, to)) = row.inner {
            ui.data_mut(|d| d.remove_temp::<QueueDrag>(drag_id));
            if from < self.queue.len() && to < self.queue.len() && move_queue_item(&mut self.queue, from, to) {
                let arg = queue_reorder_arg(&self.queue);
                self.control("queueReorder", arg);
                self.notify(format!("Moved {} in the queue", t.name));
            }
        }
        // The whole row opens the menu, also above the remove button on its right.
        self.song_context_menu(&row.response, t, "");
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
            let row = ui.horizontal(|ui| {
                ui.add_space(16.0);
                // A song from the history plays on its own, as in Spotify's own list.
                if self.mini_track_row(ui, &t, w).double_clicked() {
                    let one = Track { uid: String::new(), idx: -1, ..t.clone() };
                    self.play("", Some(&one));
                }
            });
            self.song_context_menu(&row.response, &t, "");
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





    fn screenshot_ready(&self) -> bool {
        match self.conn {
            Conn::Searching => false,
            Conn::Connected => self.library_loaded && self.have_state && self.images.pending() == 0,
            _ => true,
        }
    }
}

/// What a finished update download asks the update dialog to do.
#[derive(Debug, PartialEq)]
enum UpdateFinish {
    Started,
    Failed(String),
    Cleared,
    Nothing,
}

/// Whether an update needs Spicetify's patch refreshed before the player starts. A current, clean
/// patch needs no `spicetify apply`; a stale patch (Spotify updated itself) or a repeated custom-app
/// declaration does.
fn update_needs_spicetify_apply(patch_current: bool, clean: bool) -> bool {
    !patch_current || !clean
}

fn update_finish(dl: &updater::DownloadProgress, launched: bool) -> UpdateFinish {
    if dl.finished && dl.succeeded && !launched {
        if dl.file_path.is_some() { UpdateFinish::Started } else { UpdateFinish::Cleared }
    } else if dl.finished && !dl.succeeded {
        match dl.error.clone() {
            Some(err) => UpdateFinish::Failed(err),
            None => UpdateFinish::Cleared,
        }
    } else {
        UpdateFinish::Nothing
    }
}

/// Move one queue row to another position. Returns false when the move changes nothing.
fn move_queue_item(queue: &mut Vec<Track>, from: usize, to: usize) -> bool {
    if from == to || from >= queue.len() || to >= queue.len() {
        return false;
    }
    let item = queue.remove(from);
    queue.insert(to.min(queue.len()), item);
    true
}

/// The full order sent to the engine after a queue drag. UIDs keep duplicate songs distinct.
fn queue_reorder_arg(queue: &[Track]) -> serde_json::Value {
    json!({
        "items": queue.iter().map(|t| json!({"uri": t.uri, "uid": t.uid})).collect::<Vec<_>>()
    })
}

fn content_pad(w: f32) -> f32 {
    // --content-spacing: clamp(16px, 16px + (width - 600px) / 424 * 8, 24px)
    (16.0 + (w - 600.0) / 424.0 * 8.0).clamp(16.0, 24.0)
}

fn artists_line(s: &PlayerState) -> String {
    s.artists.iter().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ")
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
fn switch(ui: &mut Ui, is_on: bool, enabled: bool, accent: Color32, sub: Color32, on_hover: &str, off_hover: &str) -> Option<bool> {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 20.0), if enabled { Sense::click() } else { Sense::hover() });
    let next = if resp.clicked() && enabled { Some(!is_on) } else { None };
    let p = ui.painter();
    let track = if !enabled { with_alpha(sub, 0.15) } else if is_on { accent } else { with_alpha(sub, 0.35) };
    p.rect_filled(rect, 10.0, track);
    let knob_x = if is_on { rect.right() - 10.0 } else { rect.left() + 10.0 };
    p.circle_filled(pos2(knob_x, rect.center().y), 7.0, if is_on { on(accent) } else { Color32::WHITE });
    resp.on_hover_text(if is_on { off_hover } else { on_hover });
    next
}

impl TonApp {
    /// Paint only the native workspace; no engine startup, file watcher or profile access.
    fn workspace_panels(&mut self, ui: &mut Ui) -> (f32, bool) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        let root_bg = self.c("sidebar");
        ui.painter().rect_filled(full, 0.0, root_bg);
        // Cover glow: a soft wash of the cover's colour behind the panels.
        if self.port_sky() {
            let motion=!self.settings.still_sky && !self.less_motion && !ctx.input(|i|i.viewport().minimized.unwrap_or(false));
            let sky_top = self.pal.colors.get("sidebar-alt").copied().unwrap_or_else(||self.c("main"));
            let star_colors = ["star","star-glow","shooting-star"].map(|k|self.pal.colors.get(k).copied().unwrap_or(Color32::WHITE));
            crate::themes::marketplace::sky(ui.painter(), full, sky_top, root_bg, star_colors, ctx.input(|i| i.time) as f32, motion);
            if motion { ctx.request_repaint_after(Duration::from_millis(50)); }
        } else if !self.port_sienna() && let Some(g) = self.glow_color() {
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

        self.external_backdrop(ui,full);
        // The theme decides the shape of the window: how round the panels are and how far apart.
        let sh = self.shape();
        let gap = sh.gap;
        let panel_frame = Frame::new().fill(self.panel_fill()).corner_radius(CornerRadius::same(sh.radius));
        let half = (gap / 2.0) as i8;
        let top_fill = if self.port_sienna() {self.c("main-elevated")} else if self.catalog_family()=="Matte" {self.theme_role("topbar","main-elevated")} else {Color32::TRANSPARENT};
        egui::Panel::top("topbar").exact_size(TOPBAR_HEIGHT).frame(Frame::NONE.fill(top_fill)).show(ui, |ui| { if self.catalog_family()=="Matte" {let r=ui.max_rect();ui.painter().line_segment([r.left_bottom(),r.right_bottom()],Stroke::new(2.,self.theme_role("topbar-border","border-inactive")));} self.top_bar(ui); self.expressive_frame(ui,"Nav"); });
        // Full App Display takes the player bar away: the view has its own controls, and the close
        // button or Escape brings the bar back.
        let full_open = fullscreen::view_open(self.fullscreen_open, fullscreen::extension_on(&self.setup));
        let sky_dock = !full_open && !self.settings.sky_full_controls && crate::themes::marketplace::docked(self.render_profile(), full.width(), full.height());
        let vertical=(self.drastic_skin()==Some(crate::themes::drastic::Skin::Flow) && !full_open && !self.state.ad).then(||crate::themes::drastic::flow_width(full.size())).flatten();
        let regular_bar=vertical.is_none() || ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("flow-more")).unwrap_or(false));
        if !full_open && !sky_dock && regular_bar {
            let bar_height=match self.catalog_family() {"SharkBlue"|"Matte"=>90.,_=>NOW_PLAYING_BAR_HEIGHT};
            let bar_height=self.external_height().unwrap_or(bar_height);
            egui::Panel::bottom("bar").exact_size(bar_height + gap).frame(Frame::NONE.inner_margin(Margin { left: half, right: half, top: 0, bottom: half })).show(ui, |ui| {
                if self.mcloud_on() && !self.state.ad && !self.settings.mcloud_full_controls {self.mcloud_player(ui);}else if !self.external_player(ui){self.player_bar(ui);} self.expressive_frame(ui,"Playing");
            });
        }
        let side_frame = if self.catalog_family()=="Matte" {panel_frame.stroke(Stroke::new(2.,self.theme_role("sidebar-border","border-inactive")))} else {panel_frame};
        let side_frame = side_frame.outer_margin(Margin { left: gap as i8, right: half, top: 0, bottom: half });
        if let Some(w)=vertical { egui::Panel::right("flow-vertical-player").exact_size(w).frame(Frame::NONE).show(ui,|ui|self.flow_player(ui)); }
        let remaining=full.width()-vertical.unwrap_or(0.);
        let (left_cap, mut right_w) = panel_sizes(remaining, self.settings.show_npv || sky_dock, if sky_dock && !self.settings.show_npv { 420.0 } else { self.settings.right_w });
        let flow_compact = self.drastic_skin()==Some(crate::themes::drastic::Skin::Flow) && self.settings.show_npv && remaining<1000.;
        if flow_compact {right_w=Some((remaining*0.32).clamp(245.,305.));}
        if self.settings.show_left && !flow_compact {
            egui::Panel::left("library").resizable(true).default_size(left_cap).size_range(280.0..=left_cap).frame(side_frame).show(ui, |ui| { self.marketplace_library_surface(ui); self.external_panel(ui,"Media Library",|a,u|a.library_panel(u));self.expressive_frame(ui,"Library"); });
        } else {
            egui::Panel::left("library-mini").exact_size(72.0 + gap).frame(side_frame).show(ui, |ui| {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    if icon_button(ui, Icon::Library, 40.0, 0.55, self.c("subtext"), self.c("text"), true).on_hover_text("Expand Your Library").clicked() {
                        self.settings.show_left = true;
                        if flow_compact { self.settings.show_npv=false; }
                        self.save_settings();
                    }
                    let items=self.sidebar_rows();
                    egui::ScrollArea::vertical().id_salt("library-mini-rows").auto_shrink([false,false]).show(ui,|ui|{
                        for c in items {
                            let (r, resp)=ui.allocate_exact_size(Vec2::splat(56.),Sense::click());
                            let p=ui.painter().clone();
                            if c.kind=="collection"{liked_cover(&p,r.shrink(4.),self.c("accent"),self.c("button-active"));}
                            else if made_for_you::official_shortcut(&c.uri).is_some(){self.shortcut_cover(&p,r.shrink(4.),&c.uri);}
                            else if ui.clip_rect().expand(112.).intersects(r){self.cov(&p,r.shrink(4.),&c.img,4.,c.kind=="artist");}
                            if c.pinned && c.kind!="collection" {icons::paint(&p,Rect::from_center_size(r.right_bottom()-vec2(8.,8.),Vec2::splat(13.)),Icon::Pin,self.c("accent"));}
                            resp.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,true,&c.name));
                            let resp=resp.on_hover_text(format!("{} - {}",c.name,c.sub));
                            if resp.clicked(){self.open_sidebar_card(ui.ctx(),&c.uri);}
                            resp.context_menu(|ui|self.sidebar_context_menu(ui,&c));
                        }
                    });
                });
            });
        }
        if let Some(rw) = right_w {
            let rf = panel_frame.outer_margin(Margin { left: half, right: gap as i8, top: 0, bottom: half });
            let rr = egui::Panel::right("npv").exact_size(rw + (gap * 1.5)).frame(rf).show(ui, |ui| {
                if sky_dock { self.starry_transport(ui); }
                if self.settings.show_npv { self.external_panel(ui,"Play Queue / Now Playing",|a,u|a.right_panel(u)); self.expressive_frame(ui,"Sidebar"); }
            });
            let _ = rr;
        }
        let cf = panel_frame.outer_margin(Margin { left: half, right: if right_w.is_some() { half } else { gap as i8 }, top: 0, bottom: half });
        egui::CentralPanel::default().frame(cf).show(ui, |ui| {
            ui.shrink_clip_rect(ui.max_rect());
            self.external_panel(ui,"Media Browser",|a,u|a.main_view(u));self.expressive_frame(ui,"Main");
        });
        self.expressive_overlay(&ctx);
        self.extra_stage_overlay(&ctx);

        (gap, full_open)
    }
}

impl eframe::App for TonApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame += 1;
        let frame_begin = Instant::now();
        if let Some(p) = &mut self.frame_probe {
            if self.route == Route::Lyrics {
                if let Some(last) = p.last_start {
                    p.intervals.push((frame_begin - last).as_secs_f32() * 1000.0);
                }
                p.last_start = Some(frame_begin);
            } else {
                p.last_start = None;
            }
        }
        if self.frame == 1 {
            trace("first frame");
        }
        if self.frame % 50 == 0 {
            trace(&format!("frame {}", self.frame));
        }
        self.pump(&ctx);
        // Closing the window with unsaved CSS asks first; the close waits for the answer.
        if ctx.input(|i| i.viewport().close_requested()) && self.css_unsaved() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.css_prompt.is_none() {
                self.css_prompt = Some(CssPrompt::Unsaved(CssAction::CloseWindow));
            }
        }
        // The full screen belongs to its extension: switching that off closes the view at once,
        // whether the switch was in this window, in Spotify's Marketplace or in a file.
        if self.fullscreen_open && !fullscreen::extension_on(&self.setup) {
            self.fullscreen_open = false;
            crate::logger::info("full screen: the extension is off, so the view closed");
        }
        self.engine_tick(&ctx);
        self.shortcuts(&ctx);
        self.timers_tick(&ctx);
        self.loop_tick();
        if self.state.playing && !ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
            ctx.request_repaint_after(self.playback_repaint_in(&ctx));
        }

        let full = ui.max_rect();
        if self.shot_popout {
            // TONEBOX_SHOT_POPOUT=WxH: the body of the small lyrics window, in this viewport.
            ui.painter().rect_filled(full, 0.0, self.c("main"));
            self.lyrics_window_body(ui);
        } else {
        let (gap, full_open) = self.workspace_panels(ui);
        self.resize_grips(&ctx, full);
        self.playlist_dialog(&ctx);
        self.edit_details_dialog(&ctx);
        self.dup_dialog(&ctx);
        self.update_dialog(&ctx);
        self.customize_dialog(&ctx);
        self.device_panel(&ctx);
        panel::draw(self, &ctx);
        // Full App Display: the screen-filling view of the song, above the panels and below the
        // player bar, so the button that opened it stays in reach.
        let view = if full_open {
            full
        } else {
            Rect::from_min_max(full.min, pos2(full.right(), full.bottom() - NOW_PLAYING_BAR_HEIGHT - gap))
        };
        self.fullscreen_view(&ctx, view);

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

        }
        self.splash(&ctx, full);

        // --screenshot: about 120 frames, wait a little longer for Spotify's data, save, exit.
        if let Some(shot) = &mut self.screenshot {
            ctx.request_repaint();
            if shot.done.load(Ordering::SeqCst) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if !shot.requested {
                let ready = if self.route == Route::Lyrics {
                    // Wait until the list has glided to the active line, so the picture is calm.
                    let settled = match &self.lyrics {
                        Some(Ok(l)) if self.shot_popout => self.lyrics_pop.settled(l.timed()),
                        Some(Ok(l)) => self.lyrics_main.settled(l.timed()),
                        Some(_) => true,
                        None => false,
                    };
                    self.frame >= 120 && self.splash_gone() && self.lyrics.is_some() && self.images.pending() == 0 && settled
                } else if self.route == Route::Stats {
                    // The two lists come from Spotify: wait until the page has real figures.
                    self.frame >= 120 && self.splash_gone() && self.stats.is_some() && !self.recent.is_empty()
                } else if self.route == Route::Report {
                    self.frame >= 120 && self.splash_gone() && !self.report.is_scanning()
                } else if let Route::Open(u) = &self.route {
                    // A playlist comes from Spotify: wait until its tracks are in, not just the library.
                    self.frame >= 120
                        && self.splash_gone()
                        && matches!(self.pages.get(u), Some(PageData::Ready(_)) | Some(PageData::Failed(_)))
                        && self.images.pending() == 0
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
        // The mini player is a second window too, drawn the same way.
        if self.screenshot.is_none() {
            self.mini_window(&ctx);
        }
        let _ = self.screenshot_ready();
        if let Some(p) = &mut self.frame_probe {
            if self.route == Route::Lyrics && p.last_start.is_some() {
                p.works.push(frame_begin.elapsed().as_secs_f32() * 1000.0);
            }
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = self.pal.get("sidebar");
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }
}

impl Drop for TonApp {
    fn drop(&mut self) {
        // A headless test must never manipulate the person’s real Spotify window or saved settings.
        #[cfg(test)] if self.offline_fixture { return; }
        if let Some(p) = &self.frame_probe {
            p.finish();
        }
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

// ------------------------------------------------------------------ extras
// What a listener had to install a Spicetify extension for, kept inside Tonebox: a sleep timer, a
// reminder that starts a song, an A–B loop, a mini player and the listening figures. Each one keeps
// its own logic beside this file; the window only presses the player's own buttons, so Spotify keeps
// doing the playing.
impl TonApp {
    /// Opens or closes the mini window, and keeps that choice for the next start.
    fn set_mini_player(&mut self, on: bool) {
        if self.mini.open == on {
            return;
        }
        self.mini.open = on;
        self.settings.mini_player = on;
        self.settings.mini_rect = self.mini.rect;
        self.save_settings();
        crate::logger::info(if on { "mini player: opened" } else { "mini player: closed" });
    }

    fn mini_action(&mut self, st: &crate::bridge::PlayerState, act: crate::mini::Action) {
        match act {
            crate::mini::Action::Toggle => self.control("toggle", json!(null)),
            // An ad plays in full, and a button Spotify greys out stays grey.
            crate::mini::Action::Next => {
                if !st.ad && st.can_next {
                    self.control("next", json!(null));
                }
            }
            crate::mini::Action::Prev => {
                if !st.ad && st.can_prev {
                    self.control("prev", json!(null));
                }
            }
            crate::mini::Action::Heart => {
                if !st.ad {
                    self.control("heart", json!(null));
                }
            }
            crate::mini::Action::OpenAlbum => {
                if !st.album.uri.is_empty() {
                    self.go(Route::Open(st.album.uri.clone()));
                }
            }
            crate::mini::Action::Seek(f) => {
                if !st.ad && st.can_seek && st.dur > 0.0 {
                    let ms = f * st.dur;
                    self.state.pos = ms;
                    self.state_at = Instant::now();
                    self.control("seek", json!(ms as i64));
                }
            }
        }
    }

    /// The desktop StarryNight grid puts transport above the right sidebar.
    fn marketplace_library_surface(&self,ui:&Ui) {
        if self.catalog_family()!="Sleek"{return}
        let r=ui.max_rect();let a=self.c("sidebar");let b=self.c("player");
        let mut mesh=egui::Mesh::default();
        for (pt,col) in [(r.left_top(),mix(a,b,0.5)),(r.right_top(),a),(r.left_bottom(),b),(r.right_bottom(),mix(a,b,0.5))]{mesh.colored_vertex(pt,col);}
        mesh.add_triangle(0,1,2);mesh.add_triangle(1,2,3);ui.painter().add(egui::Shape::mesh(mesh));
    }
    fn starry_transport(&mut self, ui: &mut Ui) {
        let st = self.state.clone();
        let pos = self.progress_ms();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 144.0), Sense::hover());
        let pal = self.pal.clone();
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            let enabled = self.conn == Conn::Connected && self.have_state;
            ui.add_enabled_ui(enabled, |ui| {
                ui.set_min_size(r.size());
                for act in crate::mini::themed_body(ui, &st, pos, &mut self.images, &pal, false) {
                    self.mini_action(&st, act);
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            let q = self.settings.show_npv && self.right_mode == RightMode::Queue;
            if ui.selectable_label(q, "Queue").clicked() { self.settings.show_npv = !q; self.right_mode = RightMode::Queue; self.save_settings(); }
            let n = self.settings.show_npv && self.right_mode == RightMode::NowPlaying;
            if ui.selectable_label(n, "Now playing").clicked() { self.settings.show_npv = !n; self.right_mode = RightMode::NowPlaying; self.save_settings(); }
            if ui.small_button("Full controls").on_hover_text("Switch to the full-width Tonebox transport").clicked() { self.settings.sky_full_controls = true; self.save_settings(); }
        });
        ui.separator();
    }

    /// The small window that stays on top of other windows: cover, song, a progress line and the
    /// three buttons. It comes back where it stood, like the lyrics window.
    fn mini_window(&mut self, ctx: &egui::Context) {
        if !self.mini.open {
            return;
        }
        let id = egui::ViewportId::from_hash_of("tonebox-mini-window");
        let [x, y, _, _] = self.mini.rect;
        let [w, h] = crate::mini::Mini::size(self.mini.rect);
        let mut builder = egui::ViewportBuilder::default()
            .with_title(crate::mini::Mini::caption(&self.state))
            .with_app_id("tonebox-mini")
            .with_inner_size([w, h])
            .with_min_inner_size([300.0, 120.0])
            .with_resizable(true)
            .with_decorations(true)
            .with_window_level(egui::WindowLevel::AlwaysOnTop)
            .with_icon(std::sync::Arc::new(logo_icon()));
        if x.is_finite() && y.is_finite() && (x.abs() > 1.0 || y.abs() > 1.0) {
            builder = builder.with_position([x, y]);
        }
        let app: &mut TonApp = self;
        ctx.show_viewport_immediate(id, builder, |ctx, _class| {
            let bg = app.c("main");
            egui::CentralPanel::default().frame(Frame::NONE.fill(bg)).show(ctx, |ui| {
                let st = app.state.clone();
                let pos = app.progress_ms();
                let pal = app.pal.clone();
                for act in crate::mini::body(ui, &st, pos, &mut app.images, &pal) {
                    app.mini_action(&st, act);
                }
            });
            if ctx.input(|i| i.viewport().close_requested()) {
                app.set_mini_player(false);
            }
            if let Some(o) = ctx.input(|i| i.viewport().outer_rect) {
                app.mini.rect[0] = o.left();
                app.mini.rect[1] = o.top();
            }
            if let Some(r) = ctx.input(|i| i.viewport().inner_rect) {
                app.mini.rect[2] = r.width();
                app.mini.rect[3] = r.height();
            }
            let moved = app.mini.rect.iter().zip(app.settings.mini_rect.iter()).any(|(a, b)| (a - b).abs() > 1.0);
            if moved && app.mini_saved_at.elapsed() > Duration::from_secs(2) {
                app.settings.mini_rect = app.mini.rect;
                app.save_settings();
                app.mini_saved_at = Instant::now();
            }
        });
    }

    /// The two clocks: what came due is done here, through the player's own buttons.
    fn timers_tick(&mut self, ctx: &egui::Context) {
        if !self.timers.busy() {
            self.timer_warned = false;
            return;
        }
        let now = Instant::now();
        // One minute left: say so once, not every half second.
        if !self.timer_warned {
            if let Some(what) = self.timers.soon(now) {
                self.timer_warned = true;
                crate::logger::info(&format!("{what}: one minute left"));
                self.notify(format!("The {what} runs out in a minute"));
            }
        }
        let due = self.timers.tick(now);
        for act in due {
            match act {
                crate::timers::Action::Pause => {
                    crate::logger::info("sleep timer: paused");
                    // An explicit pause: a timer that fires just after the person paused must never
                    // start the music again, which a toggle would do.
                    self.control("pause", json!(null));
                    self.state.playing = false;
                    self.state.pos = self.progress_ms();
                    self.state_at = Instant::now();
                }
                crate::timers::Action::Play(uri) => {
                    if self.state.ad {
                        // An ad plays in full, so the reminder waits for it.
                        let name = self.state.name.clone();
                        crate::logger::info("reminder: waits for the ad to end");
                        self.notify("Reminder waits until the ad is over");
                        self.timers.remind_in(Instant::now(), Duration::from_secs(20), &uri, &name);
                        continue;
                    }
                    crate::logger::info(&format!("reminder: playing {uri}"));
                    self.play(&uri, None);
                }
                crate::timers::Action::Notify(msg) => self.notify(msg),
            }
        }
        // The countdown in the top bar has to keep moving.
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    /// The A–B loop: when the song passes B, it goes back to A, once, not on every frame.
    fn loop_tick(&mut self) {
        // A loop belongs to one song: the next song starts clean, as Spotify's own repeat does.
        if !self.loop_song.is_empty() && self.loop_song != self.state.uri {
            self.loop_song.clear();
            if self.ab.end() {
                crate::logger::info("loop: ended (new song)");
                self.notify("Loop ended");
            }
            return;
        }
        self.ab.fit(self.state.dur);
        // An ad plays in full, and a song Spotify will not seek in cannot loop.
        if self.state.ad || !self.state.can_seek {
            return;
        }
        let Some(to) = self.ab.wrap_at(self.progress_ms(), self.state.playing) else { return };
        if self.loop_at.elapsed() < Duration::from_millis(700) {
            return;
        }
        self.loop_at = Instant::now();
        self.state.pos = to;
        self.state_at = Instant::now();
        self.control("seek", json!(to as i64));
        crate::logger::info(&format!("loop: back to {to:.0} ms"));
    }

    /// The Stats page: figures made from the two lists Spotify already gave us.
    fn stats_page(&mut self, ui: &mut Ui) {
        if !self.pages.contains_key(LIKED) {
            self.pages.insert(LIKED.into(), PageData::Loading);
            self.bridge.send(Cmd::Open(LIKED.into()));
        }
        if !self.stats_asked {
            self.stats_asked = true;
            self.bridge.send(Cmd::Recent);
        }
        // The lists are on their way: say so, instead of showing zeroes that look like a fact.
        if !matches!(self.pages.get(LIKED), Some(PageData::Ready(_))) {
            let (text, sub) = (self.c("text"), self.c("subtext"));
            ui.add_space(24.0);
            ui.horizontal(|ui| {
                ui.add_space(32.0);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Your listening").font(bold(28.0)).color(text));
                    ui.label(egui::RichText::new("Reading your Liked Songs and the songs you played lately…").font(regular(14.0)).color(sub));
                });
            });
            ctx_repaint(ui);
            return;
        }
        let liked = match self.pages.get(LIKED) {
            Some(PageData::Ready(c)) => c.tracks.clone(),
            _ => Vec::new(),
        };
        let recent = self.recent.clone();
        let key = format!("{}:{}", liked.len(), recent.len());
        if self.stats.is_none() || self.stats_key != key {
            let s = crate::stats::build(&liked, &recent);
            crate::logger::info(&format!("stats: {} liked songs, {} played lately", s.liked, s.recent));
            self.stats = Some(s);
            self.stats_key = key;
        }
        let s = self.stats.clone().unwrap_or_default();
        crate::stats::page(ui, &s, &self.pal);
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
        let status = if self.just_updated {
            "Finishing the update…"
        } else if self.conn == Conn::Connected {
            "Loading your library…"
        } else {
            "Starting the player…"
        };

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

#[cfg(test)]
impl TonApp {
    /// A TonApp with no engine or bridge thread, for frame tests of the native views.
    pub(super) fn test_app(ctx: &egui::Context) -> TonApp {
        let (tx, _cmd_rx) = std::sync::mpsc::channel();
        let (_evt_tx, rx) = std::sync::mpsc::channel();
        let (word_out, _word_in) = std::sync::mpsc::channel();
        let (_word_tx, word_back) = std::sync::mpsc::channel();
        TonApp {
            offline_fixture: true,
            shared_receiver:None,shared_pending:None,
            presence: Default::default(),
            pal: Palette::default_dark(),
            theme_stamp: None,
            album_sample: None,
            theme_checked: Instant::now(),
            setup: SpicetifySetup {
                found: false,
                config_path: PathBuf::new(),
                current_theme: String::new(),
                color_scheme: String::new(),
                inject_css: false,
                replace_colors: false,
                spotify_path: PathBuf::new(),
                launch_flags: vec![],
                extensions: vec![],
                custom_apps: vec![],
                themes: vec![],
                cli: None,
                version: String::new(),
            },
            settings: Settings::default(),
            bridge: Bridge { tx, rx },
            conn: Conn::Connected,
            info: None,
            state: PlayerState::default(),
            state_at: Instant::now(),
            have_state: false,
            mixes: Default::default(),
            library: vec![],
            library_loaded: false,
            lib_filter: None,
            lib_query: String::new(),
            lib_search_open: false,
            home_chip: 0,
            collection_filter: String::new(),
            collection_sort: String::new(),
            collection_desc: false,
            new_playlist: None,
            queue: vec![],
            recent_tab: false,
            recent: vec![],
            dup_prompt: None,
            css_text: String::new(),
            css_saved: String::new(),
            css_baseline: String::new(),
            css_snippet: None,
            css_name: String::new(),
            css_snippets: Vec::new(),
            css_snippets_stamp: None,
            css_error: None,
            css_prompt: None,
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
            pending_playlist_images: HashMap::new(),
            recs: HashMap::new(),
            rec_ticket: 0,
            route: Route::Home,
            back: vec![],
            fwd: vec![],
            search_q: String::new(),
            search_sent: String::new(),
            search_edit: Instant::now(),
            search_res: None,
            focus_search: false,
            images: Images::new(ctx.clone()),
            notice: None,
            right_mode: RightMode::NowPlaying,
            seek_drag: None,
            vol_drag: None,
            selected: None,
            library_toggle: None,
            playlist_check: None,
            cli_out: Arc::new(Mutex::new(None)),
            cli_busy: Arc::new(AtomicBool::new(false)),
            cli_apply: Arc::new(AtomicBool::new(false)),
            confirm_apply: None,
            screenshot: None,
            shot_popout: false,
            frame: 0,
            #[cfg(target_os = "windows")]
            hwnd: 0,
            #[cfg(target_os = "windows")]
            title_press: None,
            started: Instant::now(),
            launched_spotify: false,
            start_after_apply: false,
            engine_owned: false,
            engine_deadline: None,
            engine_recoveries: 0,
            engine_ready: false,
            start_after_setup: false,
            just_updated: false,
            hide_until: None,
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
            player: Player {
                spotify_dir: PathBuf::new(),
                spotify: false,
                store: false,
                spicetify: None,
                marketplace: false,
                patched: false,
                patch_current: false,
            },
            player_at: Instant::now(),
            install_step: Arc::new(Mutex::new(None)),
            install_error: Arc::new(Mutex::new(None)),
            port: 1,
            update_check: None,
            update_available: None,
            update_status: String::new(),
            update_dialog_open: false,
            update_download: None,
            update_setup_launched: false,
            update_installing: None,
            update_error: None,
            report: crate::report::ReportState::new(),
            lyrics: None,
            lyrics_for: String::new(),
            lyrics_main: crate::lyrics_view::Scroll::new(),
            lyrics_pop: crate::lyrics_view::Scroll::new(),
            lyrics_epoch: 0,
            frame_probe: None,
            less_motion: false,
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
            ext_stamp: None,
            ext_checked: Instant::now(),
            live_at: Instant::now(),
            edit_details: None,
            pending_edit_details: None,
            delete_playlist: None,
            search_tab: 0,
            panel_open: false,
            timers: crate::timers::Timers::default(),
            ab: crate::abloop::AbLoop::default(),
            loop_at: Instant::now(),
            stats: None,
            stats_key: String::new(),
            stats_asked: false,
            mini: crate::mini::Mini { open: false, rect: [0.0, 0.0, 368.0, 132.0] },
            mini_saved_at: Instant::now(),
            fullscreen_open: false,
            engine_broken: None,
            loop_song: String::new(),
            timer_warned: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finished(succeeded: bool, error: Option<&str>, path: Option<&str>) -> updater::DownloadProgress {
        updater::DownloadProgress {
            running: false,
            finished: true,
            succeeded,
            cancelled: false,
            phase: String::new(),
            downloaded: 100,
            total: 100,
            file_path: path.map(PathBuf::from),
            error: error.map(str::to_string),
        }
    }

    #[test]
    fn first_live_identity_matching_the_cache_keeps_the_startup_route() {
        let ctx = egui::Context::default();
        let mut app = TonApp::test_app(&ctx);
        let (evt_tx, evt_rx) = std::sync::mpsc::channel();
        app.bridge.rx = evt_rx;
        let (_cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        app.bridge.tx = _cmd_tx;
        let uri = "spotify:playlist:0000000000000000000001";
        app.info = Some(Info { account: "listener".into(), ..Default::default() });
        app.route = Route::Open(uri.into());
        app.pages.insert(uri.into(), PageData::Loading);
        evt_tx.send(Evt::Info(Info { account: "listener".into(), ..Default::default() })).unwrap();
        app.pump(&ctx);
        assert_eq!(app.mixes.account, "listener");
        assert_eq!(app.route, Route::Open(uri.into()));
        assert!(matches!(app.pages.get(uri), Some(PageData::Loading)));
        // A real account switch still leaves the old page and goes Home.
        evt_tx.send(Evt::Info(Info { account: "other".into(), ..Default::default() })).unwrap();
        app.pump(&ctx);
        assert_eq!(app.route, Route::Home);
        assert!(app.pages.is_empty());
        let _ = cmd_rx;
    }

    #[test]
    fn a_verified_update_gets_a_short_notice_before_the_silent_installer() {
        let dl = finished(true, None, Some(r"C:\Temp\Tonebox-Setup.exe"));
        assert_eq!(update_finish(&dl, false), UpdateFinish::Started);
        assert_eq!(update_finish(&dl, true), UpdateFinish::Nothing);
        let no_path = finished(true, None, None);
        assert_eq!(update_finish(&no_path, false), UpdateFinish::Cleared);
        assert_eq!(UPDATE_NOTICE_DELAY, Duration::from_millis(900));
    }

    #[test]
    fn a_failed_download_turns_into_the_dialog_error() {
        let msg = "The update checksum file is missing (HTTP 404), so Tonebox did not download or install the update. Try again later.";
        let dl = finished(false, Some(msg), None);
        assert_eq!(update_finish(&dl, false), UpdateFinish::Failed(msg.to_string()));
        assert_eq!(update_finish(&finished(false, None, None), false), UpdateFinish::Cleared);
        let running = updater::DownloadProgress {
            running: true,
            finished: false,
            ..finished(false, None, None)
        };
        assert_eq!(update_finish(&running, false), UpdateFinish::Nothing);
    }

    #[test]
    fn an_update_only_refreshes_spicetify_when_the_patch_is_stale_or_broken() {
        assert!(!update_needs_spicetify_apply(true, true));
        assert!(update_needs_spicetify_apply(false, true));
        assert!(update_needs_spicetify_apply(true, false));
    }

    fn collect_dialog_texts(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_dialog_texts(s, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn the_update_window_says_it_restarts_by_itself_and_stays_open_while_installing() {
        let ctx = egui::Context::default();
        let mut app = TonApp::test_app(&ctx);
        app.update_available = Some(updater::ReleaseInfo {
            version: "9.9.9".into(),
            title: "Tonebox 9.9.9".into(),
            changelog: String::new(),
            published_at: String::new(),
            html_url: String::new(),
            installer_name: Some("Tonebox-Setup-9.9.9.exe".into()),
            installer_url: Some("https://example.invalid/setup.exe".into()),
            installer_size: 1,
            sha256_url: None,
        });
        app.update_dialog_open = true;
        app.update_installing = Some(Instant::now());
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut time = 0.0;
        let mut frame = |events: Vec<egui::Event>| {
            time += 0.1;
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0)));
            raw.time = Some(time);
            raw.events = events;
            ctx.run_ui(raw, |_ui| app.update_dialog(&ctx))
        };
        let _ = frame(vec![]);
        let out = frame(vec![]);
        let mut labels = Vec::new();
        for clipped in &out.shapes {
            collect_dialog_texts(&clipped.shape, &mut labels);
        }
        assert!(labels.iter().any(|t| t == "Updating Tonebox…"), "labels: {labels:?}");
        assert!(labels.iter().any(|t| t.contains("closes and restarts by itself")), "labels: {labels:?}");
        assert!(!labels.iter().any(|t| t == "Download & Run Setup"), "labels: {labels:?}");
        // Escape must not close the update window while the installer is running.
        let _ = frame(vec![escape]);
        assert!(app.update_dialog_open);
        assert!(app.update_installing.is_some());
    }

    #[test]
    fn the_panels_leave_room_at_the_minimum_window() {
        let (left, right) = panel_sizes(800.0, true, RIGHT_DEFAULT);
        assert_eq!(left, 280.0);
        assert_eq!(right, None);
        let (left, right) = panel_sizes(1440.0, true, RIGHT_DEFAULT);
        assert_eq!(left, LEFT_DEFAULT);
        assert_eq!(right, Some(RIGHT_DEFAULT));
        let (left, right) = panel_sizes(1000.0, true, 520.0);
        assert_eq!(left, 300.0);
        assert!(right.unwrap() <= 280.5 && right.unwrap() >= 279.5);
    }

    #[test]
    fn saving_an_own_playlist_keeps_it_and_does_not_remove_it() {
        let own = Card {
            kind: "playlist".into(),
            uri: "spotify:playlist:mine".into(),
            name: "Happy HxH".into(),
            edit: true,
            own: true,
            ..Default::default()
        };
        let keep = Card { uri: "spotify:album:keep".into(), name: "Keep".into(), ..Default::default() };
        let mut library = vec![keep.clone()];
        // The own playlist was taken out of Your Library and its page still shows Save. Saving
        // it adds it back as one own playlist and leaves every other library item alone.
        let toggle = LibraryToggle::start(&mut library, &own.uri, true, Some(own.clone())).expect("save starts");
        assert!(toggle.save);
        assert_eq!(library.iter().filter(|c| c.uri == own.uri).count(), 1);
        assert!(library.iter().any(|c| c.uri == own.uri && c.own), "the own playlist is saved");
        assert!(library.iter().any(|c| c.uri == keep.uri), "other items stay");
        // A repeated Save for the saved own playlist is a no-op and never turns into a remove.
        assert!(LibraryToggle::start(&mut library, &own.uri, true, Some(own.clone())).is_none());
        assert!(library.iter().any(|c| c.uri == own.uri), "saving twice removes nothing");
        // Both toggle directions use the library membership ops, never deletePlaylist.
        assert_eq!(library_edit_op(true), "libAdd");
        assert_eq!(library_edit_op(false), "libRemove");
    }

    #[test]
    fn a_refused_library_write_rolls_back_to_the_state_spotify_still_has() {
        let album = Card { kind: "album".into(), uri: "spotify:album:a".into(), name: "A".into(), ..Default::default() };
        let mut library = vec![album.clone()];
        // Removing shows at once; a refused write puts the album back.
        let toggle = LibraryToggle::start(&mut library, &album.uri, false, None).expect("remove starts");
        assert!(library.is_empty());
        assert!(toggle.matches(false, &album.uri));
        assert!(!toggle.matches(true, &album.uri));
        assert!(!toggle.matches(false, "spotify:album:other"));
        toggle.rollback(&mut library);
        assert_eq!(library.len(), 1);
        assert_eq!(library[0].uri, album.uri);
        // Saving shows at once; a refused write removes the optimistic card again.
        let own = Card { uri: "spotify:playlist:mine".into(), name: "Mine".into(), own: true, edit: true, ..Default::default() };
        let toggle = LibraryToggle::start(&mut library, &own.uri, true, Some(own.clone())).expect("save starts");
        assert!(library.iter().any(|c| c.uri == own.uri));
        assert!(!toggle.matches(false, &own.uri));
        toggle.rollback(&mut library);
        assert!(!library.iter().any(|c| c.uri == own.uri));
        assert_eq!(library.len(), 1);
    }
}
#[cfg(test)]
mod shared_play_tests {
    use super::*;
    use crate::shared_link::{Outcome, Pending, Track};
    const ID: &str = "0123456789abcdefghijAB";
    fn track() -> Track {
        Track::from_id(ID).unwrap()
    }
    #[test]
    fn dispatch_plays_once_and_only_matching_live_playback_completes() {
        let ctx = egui::Context::default();
        let mut app = TonApp::test_app(&ctx);
        let (tx, rx) = std::sync::mpsc::channel();
        app.bridge.tx = tx;
        app.conn = Conn::Connected;
        app.engine_ready = true;
        app.shared_pending = Some(Pending::new(track()));
        app.pump_shared_links(&ctx);
        app.pump_shared_links(&ctx);
        let Cmd::SharedPlay(t, _, ticket) = rx.try_recv().unwrap() else {
            panic!("not a play")
        };
        assert_eq!(t, track());
        assert!(rx.try_recv().is_err());
        app.shared_play_result(&ctx, ticket.clone(), Outcome::Accepted);
        assert!(app.shared_pending.is_some());
        let mut s = PlayerState::default();
        s.playing = true;
        s.uri = "spotify:track:1123456789abcdefghijAB".into();
        app.observe_shared_play(&s);
        assert!(app.shared_pending.is_some());
        s.uri = track().spotify_uri();
        s.buffering = true;
        app.observe_shared_play(&s);
        assert!(app.shared_pending.is_some());
        s.buffering = false;
        app.observe_shared_play(&s);
        assert!(app.shared_pending.is_none());
        assert!(!ticket.current());
    }
    #[test]
    fn second_same_track_cancels_old_ticket_and_ignores_old_rejections() {
        let ctx = egui::Context::default();
        let mut app = TonApp::test_app(&ctx);
        let mut p = Pending::new(track());
        p.sent = true;
        let old = p.ticket.clone();
        app.shared_pending = Some(p);
        let mut newer = Pending::new(track());
        newer.sent = true;
        let ticket = newer.ticket.clone();
        app.shared_pending = Some(newer);
        assert!(!old.current());
        assert!(ticket.current());
        app.shared_play_result(&ctx, old, Outcome::Unavailable);
        assert!(app.shared_pending.is_some());
        app.shared_play_result(&ctx, ticket, Outcome::Ad);
        assert!(app.shared_pending.is_none());
    }
    #[test]
    fn accepted_but_no_effect_or_engine_timeout_opens_only_the_exact_spotify_track() {
        for dispatched in [false, true] {
            let ctx = egui::Context::default();
            let mut app = TonApp::test_app(&ctx);
            let mut p = Pending::new(track());
            p.until = Instant::now() - Duration::from_secs(1);
            p.sent = dispatched;
            let ticket = p.ticket.clone();
            app.shared_pending = Some(p);
            let out = ctx.run_ui(egui::RawInput::default(), |_| app.pump_shared_links(&ctx));
            let urls: Vec<_> = out
                .platform_output
                .commands
                .iter()
                .filter_map(|cmd| {
                    if let egui::OutputCommand::OpenUrl(u) = cmd {
                        Some(u.url.as_str())
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(
                urls,
                vec!["https://open.spotify.com/track/0123456789abcdefghijAB"]
            );
            assert!(!ticket.current());
            assert!(app.shared_pending.is_none());
        }
    }
}
