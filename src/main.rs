#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Much of the engine handling is Windows-only; on Linux those parts simply aren't used.
#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

mod app;
mod bridge;
mod custom;
mod glyphs;
mod engine;
mod extensions;
mod icons;
mod images;
mod log_report;
mod logger;
mod lyrics;
mod report_ui;
// The player setup is shared with the setup program, so both do the same thing.
#[path = "../shared/player_setup.rs"]
mod player_setup;
mod spicetify;
mod ui_kit;
mod updater;
mod wordlyrics;

use std::path::PathBuf;

fn main() -> eframe::Result {
    logger::init();
    app::trace("start");
    let args: Vec<String> = std::env::args().collect();
    let screenshot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // One Tonebox at a time, and the window guard runs before Spotify can show anything.
    if screenshot.is_none() {
        if engine::already_running() {
            return Ok(());
        }
        engine::KEEP_HIDDEN.store(app::hide_engine_setting(), std::sync::atomic::Ordering::SeqCst);
        engine::start_watchdog();
    }
    // Start Spotify's engine first thing, so it boots while the window is being made.
    let booted = screenshot.is_none() && app::boot_engine();
    app::trace(if booted { "engine launched" } else { "engine not launched" });

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Tonebox")
        // The window buttons are Tonebox's own (title_bar in app.rs), so the OS bar is off.
        .with_decorations(false)
        // Linux: the window's id, matching the menu entry (tonebox.desktop).
        .with_app_id("tonebox")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([800.0, 600.0])
        .with_icon(std::sync::Arc::new(app::logo_icon()));
    if screenshot.is_some() {
        // Open without taking focus, and on Windows behind other windows.
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let options = eframe::NativeOptions {
        viewport,
        #[cfg(target_os = "macos")]
        event_loop_builder: if screenshot.is_some() {
            Some(Box::new(|b| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                b.with_activate_ignoring_other_apps(false);
            }))
        } else {
            None
        },
        ..Default::default()
    };
    eframe::run_native("Tonebox", options, Box::new(move |cc| Ok(Box::new(app::TonApp::new(cc, screenshot, booted)))))
}
