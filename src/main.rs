#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Much of the engine handling is Windows-only; on Linux those parts simply aren't used.
#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

mod abloop;
mod app;
#[path = "../shared/background.rs"]
mod background;
mod bridge;
mod custom;
mod glyphs;
mod engine;
mod extensions;
mod fullscreen;
mod icons;
mod images;
mod logger;
mod playlist_image;
mod lyrics;
mod lyrics_view;
mod mini;
mod recommend;
mod report;
mod rich_presence;
mod shared_link;
mod stats;
mod timers;
// The player setup is shared with the setup program, so both do the same thing.
#[path = "../shared/player_setup.rs"]
mod player_setup;
mod spicetify;
mod themes;
mod ui_kit;
mod updater;
mod wordlyrics;

use std::path::PathBuf;

fn main() -> eframe::Result {
    // Protocol invocation is a separate, strictly validated entry point before any debug flags.
    let argv: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let Ok(shared_track) = shared_link::launch_arg(&argv) else { return Ok(()) };
    logger::init();
    app::trace("start");
    let args = argv;
    let screenshot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // --size 1440x1700 makes a taller window, so one screenshot can hold a long panel.
    let size = args
        .iter()
        .position(|a| a == "--size")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.split_once('x'))
        .and_then(|(w, h)| Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?]));
    // One Tonebox at a time, and the window guard runs before Spotify can show anything.
    if screenshot.is_none() {
        if engine::already_running() {
            if let Some(track) = &shared_track {
                if shared_link::forward(track).is_err() { updater::open_url(&track.spotify_url()); }
            }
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
        .with_inner_size(size.unwrap_or([1440.0, 900.0]))
        // A screenshot may ask for a smaller window than the app lets a person make by hand.
        .with_min_inner_size(if screenshot.is_some() { [300.0, 260.0] } else { [800.0, 600.0] })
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
    eframe::run_native("Tonebox", options, Box::new(move |cc| {
        let mut player = app::TonApp::new(cc, screenshot, booted);
        player.listen_for_shared_tracks(&cc.egui_ctx, shared_track);
        Ok(Box::new(player))
    }))
}
