//! Tonebox Setup: installs Tonebox for the current user, with no administrator rights.
//!
//! It carries Tonebox inside it and puts it in %LOCALAPPDATA%\Programs\Tonebox, adds a Start-menu
//! and (if wanted) a desktop shortcut, and registers it with Windows (Settings > Apps) so it can be
//! removed like any other app. Run again to update.
//!
//! - `--uninstall` removes it (Settings > Apps runs this).
//! - `--silent` does it without a window (`--no-desktop`: Start-menu shortcut only).
//! - `--screenshot <file.png> [--page welcome|working|done|failed]` saves a picture of the window
//!   and quits, changing nothing.
//!
//! It never touches Spotify or Spicetify: Tonebox offers to install Spotify itself when it first
//! opens.

#![windows_subsystem = "windows"]

mod gui;
mod setup;

pub const TITLE: &str = "Tonebox Setup";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a.eq_ignore_ascii_case(f));
    let value = |f: &str| args.iter().position(|a| a.eq_ignore_ascii_case(f)).and_then(|i| args.get(i + 1)).cloned();
    let uninstall = has("--uninstall") || has("/uninstall");
    let screenshot = value("--screenshot");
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
