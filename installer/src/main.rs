//! Tonebox Setup: installs Tonebox for the current user, with no administrator rights.
//!
//! It carries Tonebox inside it and puts it in %LOCALAPPDATA%\Programs\Tonebox, adds a Start-menu
//! and (if wanted) a desktop shortcut, and registers it with Windows (Settings > Apps) so it can be
//! removed like any other app. Run again to update.
//!
//! It also gets the player ready before Tonebox first opens: Spotify's normal desktop app, Spicetify,
//! Spicetify's patch on Spotify and the Spicetify Marketplace (see shared/player_setup.rs). Every
//! part that is already there is skipped, and a part that fails is shown with its reason.
//!
//! - `--uninstall` removes it (Settings > Apps runs this).
//! - `--silent` does it without a window (`--no-desktop`: Start-menu shortcut only).
//! - `--check [file]` writes what the player setup would still do, and quits (no changes).
//! - `--screenshot <file.png> [--page welcome|working|done|failed]` saves a picture of the window
//!   and quits, changing nothing.

#![windows_subsystem = "windows"]

mod gui;
mod setup;

// The player setup is shared with Tonebox itself, so both do the same thing.
#[path = "../../shared/player_setup.rs"]
pub mod player_setup;

pub const TITLE: &str = "Tonebox Setup";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a.eq_ignore_ascii_case(f));
    let value = |f: &str| args.iter().position(|a| a.eq_ignore_ascii_case(f)).and_then(|i| args.get(i + 1)).cloned();
    let uninstall = has("--uninstall") || has("/uninstall");
    let screenshot = value("--screenshot");
    // `--check` reports what the player setup would do now. A Windows program has no console of
    // its own, so the report goes to a file (for support, and for the installer's own tests).
    if has("--check") {
        let path = value("--check").filter(|v| !v.starts_with("--")).map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("tonebox-setup-check.txt"));
        let report = setup::check_report();
        let _ = std::fs::write(&path, &report);
        std::process::exit(if report.contains("ready") { 0 } else { 1 });
    }
    if screenshot.is_none() && (has("--silent") || has("/s") || has("/silent")) {
        let desktop = !has("--no-desktop");
        let r = if uninstall { setup::uninstall(false, &|_| {}) } else { setup::install(desktop, &|_| {}) };
        setup::finish();
        std::process::exit(if r.is_ok() { 0 } else { 1 });
    }
    let mode = if uninstall {
        gui::Mode::Uninstall
    } else if setup::is_installed() {
        gui::Mode::Update
    } else {
        gui::Mode::Install
    };
    let icon = gui::logo_rgba().map(|i| eframe::egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }).unwrap_or_default();
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size(gui::WINDOW)
        .with_resizable(false)
        .with_maximize_button(false)
        .with_decorations(false)
        .with_icon(std::sync::Arc::new(icon));
    if screenshot.is_some() {
        viewport = viewport.with_active(false);
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    let page = value("--page");
    let _ = eframe::run_native(TITLE, options, Box::new(move |cc| Ok(Box::new(gui::SetupApp::new(cc, mode, screenshot.map(std::path::PathBuf::from), page)))));
    setup::finish();
}
