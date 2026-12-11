//! The setup window, in the style of the Team Offline launcher: a near-black window
//! (#171717) under a dark 135° gradient, a black glass side panel and cards with hairline white
//! borders and 12 px corners, white main buttons with dark text, outlined secondary buttons, small
//! spaced-out capital labels in gold, green for done and soft red for problems, in Segoe UI.
//! (Its colours, radii and type are taken from the launcher's own stylesheet.)

use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::setup;

// The launcher's palette (dark theme).
const BG_APP: Color32 = Color32::from_rgb(0x17, 0x17, 0x17);
const GRAD_START: Color32 = Color32::from_rgb(0x00, 0x00, 0x00);
const GRAD_END: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);
/// How strongly the gradient covers the base colour (the launcher's default, 65%).
const GRAD_STRENGTH: f32 = 0.65;
const SURFACE: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 0xdb);
const ELEVATED: Color32 = Color32::from_rgb(0x0f, 0x0f, 0x0f);
const HOVER: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x1f);
const BORDER_SUBTLE: Color32 = Color32::from_rgba_premultiplied(0x17, 0x17, 0x17, 0x17);
const BORDER_STRONG: Color32 = Color32::from_rgba_premultiplied(0x2e, 0x2e, 0x2e, 0x2e);
const ACCENT: Color32 = Color32::WHITE;
const ACCENT_INK: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);
const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(0x24, 0x24, 0x24, 0x24);
const TEXT: Color32 = Color32::from_rgb(0xf1, 0xf5, 0xf9);
const MUTED: Color32 = Color32::from_rgb(0xa1, 0xa1, 0xa1);
const FAINT: Color32 = Color32::from_rgb(0x73, 0x73, 0x73);
const GOLD: Color32 = Color32::from_rgb(0xd4, 0xa8, 0x43);
const GOLD_SOFT: Color32 = Color32::from_rgba_premultiplied(0x1a, 0x14, 0x08, 0x1f);
const EMERALD: Color32 = Color32::from_rgb(0x4a, 0xde, 0x80);
const EMERALD_SOFT: Color32 = Color32::from_rgba_premultiplied(0x09, 0x1b, 0x0f, 0x1f);
const ROSE: Color32 = Color32::from_rgb(0xe5, 0x73, 0x73);
const ROSE_SOFT: Color32 = Color32::from_rgba_premultiplied(0x1b, 0x0d, 0x0d, 0x1f);
/// Corner radii: cards (radius-xl), fields and small buttons (radius-md).
const R_CARD: f32 = 12.0;
const R_FIELD: f32 = 6.0;

pub const WINDOW: [f32; 2] = [780.0, 520.0];
const TITLE_BAR: f32 = 40.0;
const SIDE: f32 = 260.0;

/// The working page stays this long, even when the work is done sooner: a window that flashes past
/// tells nobody what happened.
const MIN_WORKING: std::time::Duration = std::time::Duration::from_secs(8);

/// True when Windows itself speaks Dutch (LANGID 0x0413), so the window does too.
fn dutch() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x13 }
}

/// One line in the person's own language.
fn say(en: &'static str, nl: &'static str) -> &'static str {
    if dutch() { nl } else { en }
}

/// The step list in Dutch, so not one English word is left when the window speaks Dutch.
fn step_text(en: &'static str) -> &'static str {
    if !dutch() {
        return en;
    }
    match en {
        "Closing Tonebox" => "Tonebox wordt gesloten",
        "Copying Tonebox" => "Tonebox wordt gekopieerd",
        "Adding the uninstaller" => "Weghalen wordt klaargezet",
        "Registering with Windows" => "Aanmelden bij Windows",
        "Making shortcuts" => "Snelkoppelingen worden gemaakt",
        "Installing Spotify" => "Spotify wordt geinstalleerd",
        "Installing Spicetify" => "Spicetify wordt geinstalleerd",
        "Patching Spotify" => "De Spotify-weergave wordt bijgewerkt",
        "Adding the Marketplace" => "De Marketplace wordt toegevoegd",
        other => other,
    }
}

const LOGO_PNG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tonebox-256.png"));

pub fn logo_rgba() -> Option<image::RgbaImage> {
    image::load_from_memory(LOGO_PNG).ok().map(|i| i.to_rgba8())
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Install,
    Update,
    Uninstall,
}

#[derive(Clone, PartialEq)]
enum Page {
    Welcome,
    Working,
    Done(Option<String>),
    Failed(String),
}

#[derive(Default)]
struct Progress {
    step: usize,
    result: Option<Result<Option<String>, String>>,
}

pub struct SetupApp {
    mode: Mode,
    page: Page,
    desktop: bool,
    open_after: bool,
    delete_settings: bool,
    progress: Arc<Mutex<Progress>>,
    logo: Option<egui::TextureHandle>,
    started: Instant,
    /// When the work started, for the least time the working page stays.
    working_at: Option<Instant>,
    styled_window: bool,
    /// --screenshot: where to save the picture, frames drawn, and whether it was asked for.
    shot: Option<std::path::PathBuf>,
    frames: u32,
    shot_asked: bool,
}

fn fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
    for (key, file) in [("ui", "segoeui.ttf"), ("semibold", "seguisb.ttf"), ("bold", "segoeuib.ttf"), ("mono", "consola.ttf")] {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            f.font_data.insert(key.into(), Arc::new(egui::FontData::from_owned(bytes)));
        }
    }
    let with = |first: &str, f: &egui::FontDefinitions| {
        let mut list: Vec<String> = if f.font_data.contains_key(first) { vec![first.into()] } else { vec![] };
        list.extend(f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
        list
    };
    let ui = with("ui", &f);
    let semibold = with("semibold", &f);
    let bold = with("bold", &f);
    let mut mono = with("mono", &f);
    mono.extend(f.families.get(&FontFamily::Monospace).cloned().unwrap_or_default());
    f.families.insert(FontFamily::Proportional, ui);
    f.families.insert(FontFamily::Name("semibold".into()), semibold);
    f.families.insert(FontFamily::Name("bold".into()), bold);
    f.families.insert(FontFamily::Monospace, mono);
    ctx.set_fonts(f);
}

fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Small capitals with wide letter spacing (the launcher's `uppercase tracking-widest` labels).
fn label(painter: &egui::Painter, pos: Pos2, align: Align2, text: &str, color: Color32) -> Rect {
    let mut job = egui::text::LayoutJob::default();
    job.append(&text.to_uppercase(), 0.0, egui::TextFormat { font_id: semibold(11.0), color, extra_letter_spacing: 1.6, ..Default::default() });
    let galley = painter.layout_job(job);
    let rect = align.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// Wrapped text inside a width; returns its height.
fn paragraph(painter: &egui::Painter, pos: Pos2, width: f32, text: &str, font: FontId, color: Color32) -> f32 {
    let galley = painter.layout(text.to_string(), font, color, width);
    let h = galley.size().y;
    painter.galley(pos, galley, color);
    h
}

#[derive(Clone, Copy)]
enum Kind {
    Primary,
    Secondary,
    Danger,
}

fn button(ui: &mut Ui, rect: Rect, text: &str, kind: Kind) -> egui::Response {
    let resp = ui.allocate_rect(rect, Sense::click());
    let hot = resp.hovered();
    let p = ui.painter();
    let (fill, stroke, fg) = match kind {
        Kind::Primary => (if hot { Color32::from_rgb(0xe5, 0xe5, 0xe5) } else { ACCENT }, None, ACCENT_INK),
        Kind::Secondary => (if hot { HOVER } else { Color32::TRANSPARENT }, Some(BORDER_STRONG), TEXT),
        Kind::Danger => (if hot { Color32::from_rgba_premultiplied(0x2e, 0x15, 0x15, 0x33) } else { ROSE_SOFT }, Some(Color32::from_rgba_premultiplied(0x2d, 0x16, 0x16, 0x40)), ROSE),
    };
    p.rect_filled(rect, R_FIELD, fill);
    if let Some(s) = stroke {
        p.rect_stroke(rect, R_FIELD, Stroke::new(1.0, s), StrokeKind::Inside);
    }
    p.text(rect.center(), Align2::CENTER_CENTER, text, semibold(14.0), fg);
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// A setting row with a switch (the launcher's toggles: white when on).
fn toggle(ui: &mut Ui, rect: Rect, title: &str, hint: &str, on: &mut bool) {
    let resp = ui.allocate_rect(rect, Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, R_FIELD, Color32::from_rgba_premultiplied(0x0a, 0x0a, 0x0a, 0x0a));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    p.text(pos2(rect.left() + 12.0, rect.center().y - 8.0), Align2::LEFT_CENTER, title, semibold(13.5), TEXT);
    p.text(pos2(rect.left() + 12.0, rect.center().y + 10.0), Align2::LEFT_CENTER, hint, regular(12.0), FAINT);
    let t = ui.ctx().animate_bool(resp.id, *on);
    let track = Rect::from_center_size(pos2(rect.right() - 34.0, rect.center().y), vec2(40.0, 22.0));
    let fill = lerp_color(Color32::from_rgb(0x40, 0x40, 0x40), ACCENT, t);
    p.rect_filled(track, 11.0, fill);
    let knob_x = egui::lerp(track.left() + 11.0..=track.right() - 11.0, t);
    p.circle_filled(pos2(knob_x, track.center().y), 8.0, lerp_color(TEXT, ACCENT_INK, t));
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// The launcher's background: the base colour under a 135° gradient.
fn background(p: &egui::Painter, r: Rect) {
    p.rect_filled(r, 0.0, BG_APP);
    let a = lerp_color(BG_APP, GRAD_START, GRAD_STRENGTH);
    let b = lerp_color(BG_APP, GRAD_END, GRAD_STRENGTH);
    let mid = lerp_color(a, b, 0.5);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(r.left_top(), a);
    mesh.colored_vertex(r.right_top(), mid);
    mesh.colored_vertex(r.right_bottom(), b);
    mesh.colored_vertex(r.left_bottom(), mid);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
}

/// A turning arc while a step runs.
fn spinner(p: &egui::Painter, c: Pos2, r: f32, t: f32, color: Color32) {
    let start = t * std::f32::consts::TAU * 1.2;
    let pts: Vec<Pos2> = (0..=24).map(|i| {
        let a = start + i as f32 / 24.0 * std::f32::consts::TAU * 0.7;
        c + vec2(a.cos(), a.sin()) * r
    }).collect();
    p.add(Shape::line(pts, Stroke::new(2.0, color)));
}

fn check(p: &egui::Painter, c: Pos2, s: f32, color: Color32, width: f32) {
    p.line_segment([c + vec2(-0.45, 0.0) * s, c + vec2(-0.12, 0.33) * s], Stroke::new(width, color));
    p.line_segment([c + vec2(-0.12, 0.33) * s, c + vec2(0.48, -0.32) * s], Stroke::new(width, color));
}

impl SetupApp {
    pub fn new(cc: &eframe::CreationContext<'_>, mode: Mode, shot: Option<std::path::PathBuf>, page: Option<String>) -> SetupApp {
        fonts(&cc.egui_ctx);
        let logo = logo_rgba().map(|i| {
            let size = [i.width() as usize, i.height() as usize];
            cc.egui_ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied(size, i.as_raw()), egui::TextureOptions::LINEAR)
        });
        let mut app = SetupApp { mode, page: Page::Welcome, desktop: true, open_after: true, delete_settings: false, progress: Arc::default(), logo, started: Instant::now(), working_at: None, styled_window: false, shot, frames: 0, shot_asked: false };
        // Pictures of the other pages, for checking the design (nothing is installed).
        if app.shot.is_some() {
            match page.as_deref() {
                Some("working") => {
                    app.page = Page::Working;
                    app.progress.lock().unwrap().step = 2;
                }
                Some("done") => app.page = Page::Done(None),
                Some("failed") => app.page = Page::Failed(r"Couldn't write C:\Users\you\AppData\Local\Programs\Tonebox\Tonebox.exe: the file is in use.".into()),
                _ => {}
            }
        }
        app
    }

    fn steps(&self) -> &'static [&'static str] {
        if self.mode == Mode::Uninstall { setup::UNINSTALL_STEPS } else { setup::INSTALL_STEPS }
    }

    fn start(&mut self, ctx: &egui::Context) {
        *self.progress.lock().unwrap() = Progress::default();
        self.page = Page::Working;
        self.working_at = Some(Instant::now());
        // Above other windows while it works: an update must not hide behind Spotify, Tonebox or
        // a helper that opens something.
        self.topmost(true);
        let progress = self.progress.clone();
        let (mode, desktop, delete) = (self.mode, self.desktop, self.delete_settings);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let step = |i: usize| {
                progress.lock().unwrap().step = i;
                ctx.request_repaint();
            };
            let r = if mode == Mode::Uninstall { setup::uninstall(delete, &step) } else { setup::install(desktop, &step) };
            progress.lock().unwrap().result = Some(r);
            ctx.request_repaint();
        });
    }

    /// Keeps this window above the others (`on`), or lets it go back in line.
    fn topmost(&mut self, on: bool) {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn FindWindowW(class: *const u16, title: *const u16) -> *mut std::ffi::c_void;
            fn SetWindowPos(h: *mut std::ffi::c_void, after: *mut std::ffi::c_void, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        }
        unsafe {
            let h = FindWindowW(std::ptr::null(), setup::wide(crate::TITLE).as_ptr());
            if !h.is_null() {
                let after = if on { (-1isize) as *mut std::ffi::c_void } else { (-2isize) as *mut std::ffi::c_void };
                SetWindowPos(h, after, 0, 0, 0, 0, 0x0003);
            }
        }
    }

    /// Rounded corners and a dark hairline border for the borderless window (Windows 11).
    fn style_window(&mut self) {
        if self.styled_window {
            return;
        }
        self.styled_window = true;
        #[link(name = "dwmapi")]
        unsafe extern "system" {
            fn DwmSetWindowAttribute(h: *mut std::ffi::c_void, attr: u32, value: *const u32, size: u32) -> i32;
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn FindWindowW(class: *const u16, title: *const u16) -> *mut std::ffi::c_void;
        }
        unsafe {
            let h = FindWindowW(std::ptr::null(), setup::wide(crate::TITLE).as_ptr());
            if !h.is_null() {
                let round = 2u32; // DWMWCP_ROUND
                DwmSetWindowAttribute(h, 33, &round, 4);
                let border = 0x002e2e2eu32; // COLORREF 0x00BBGGRR
                DwmSetWindowAttribute(h, 34, &border, 4);
            }
        }
    }

    fn title_bar(&mut self, ui: &mut Ui, r: Rect) {
        let bar = Rect::from_min_size(r.min, vec2(r.width(), TITLE_BAR));
        let drag = ui.interact(bar, egui::Id::unique("title-drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let p = ui.painter().clone();
        if let Some(t) = &self.logo {
            p.image(t.id(), Rect::from_center_size(pos2(bar.left() + 24.0, bar.center().y), vec2(18.0, 18.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        label(&p, pos2(bar.left() + 42.0, bar.center().y), Align2::LEFT_CENTER, "Tonebox Setup", MUTED);
        // Window buttons: minimise and close (close turns red on hover, as in the launcher).
        let close = Rect::from_min_size(pos2(bar.right() - 46.0, bar.top()), vec2(46.0, TITLE_BAR));
        let min = close.translate(vec2(-46.0, 0.0));
        let busy = self.page == Page::Working;
        for (rect, is_close) in [(min, false), (close, true)] {
            let resp = ui.interact(rect, egui::Id::unique(("winbtn", is_close)), Sense::click());
            let hot = resp.hovered() && !(is_close && busy);
            if hot {
                p.rect_filled(rect, 0.0, if is_close { Color32::from_rgb(0xc4, 0x2b, 0x1c) } else { HOVER });
            }
            let c = rect.center();
            let col = if is_close && busy { FAINT } else { TEXT };
            if is_close {
                p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], Stroke::new(1.2, col));
                p.line_segment([c + vec2(5.0, -5.0), c + vec2(-5.0, 5.0)], Stroke::new(1.2, col));
            } else {
                p.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], Stroke::new(1.2, col));
            }
            if resp.clicked() {
                if is_close {
                    // Never stop halfway through.
                    if !busy {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            }
        }
    }

    /// The black glass panel on the left: logo, name, version.
    fn side(&self, ui: &mut Ui, r: Rect) {
        let p = ui.painter();
        p.rect_filled(r, 0.0, SURFACE);
        p.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, BORDER_SUBTLE));
        let c = pos2(r.center().x, r.top() + 150.0);
        // A soft white halo behind the logo.
        for i in 0..14 {
            let rad = 92.0 - i as f32 * 4.0;
            p.circle_filled(c, rad, Color32::from_rgba_premultiplied(3, 3, 3, 3));
        }
        let logo_rect = Rect::from_center_size(c, vec2(112.0, 112.0));
        p.rect_filled(logo_rect.expand(6.0), 24.0, ELEVATED);
        p.rect_stroke(logo_rect.expand(6.0), 24.0, Stroke::new(1.0, BORDER_STRONG), StrokeKind::Inside);
        if let Some(t) = &self.logo {
            egui::Image::new((t.id(), logo_rect.size())).corner_radius(CornerRadius::same(20)).paint_at(ui, logo_rect);
        }
        let p = ui.painter();
        p.text(pos2(c.x, logo_rect.bottom() + 40.0), Align2::CENTER_CENTER, "Tonebox", bold(26.0), TEXT);
        // Version chip.
        let v = format!("v{}", setup::VERSION);
        let g = p.layout_no_wrap(v.clone(), semibold(12.0), TEXT);
        let chip = Rect::from_center_size(pos2(c.x, logo_rect.bottom() + 72.0), g.size() + vec2(20.0, 8.0));
        p.rect_filled(chip, 999.0, ACCENT_SOFT);
        p.text(chip.center(), Align2::CENTER_CENTER, v, semibold(12.0), TEXT);
        paragraph(p, pos2(r.left() + 28.0, r.bottom() - 64.0), r.width() - 56.0, say("Plays through Spotify's own app, with your own account.", "Speelt via Spotify's eigen app, met je eigen account."), regular(12.0), FAINT);
    }

    fn content(&mut self, ui: &mut Ui, r: Rect) {
        let inner = r.shrink2(vec2(36.0, 28.0));
        let p = ui.painter().clone();
        let buttons_y = inner.bottom() - 40.0;
        let primary = Rect::from_min_size(pos2(inner.right() - 150.0, buttons_y), vec2(150.0, 40.0));
        let secondary = primary.translate(vec2(-116.0, 0.0)).with_max_x(primary.left() - 10.0).with_min_x(primary.left() - 116.0);
        match self.page.clone() {
            Page::Welcome => {
                let (tag, title, text, go) = match self.mode {
                    Mode::Install => ("Installer", "Install Tonebox", "A light, fast player for your music. It plays through Spotify's own app with your own account, ads included on a free account. This also sets up Spotify's normal desktop app, Spicetify, its patch and the Spicetify Marketplace, so everything works the first time Tonebox opens.", "Install"),
                    Mode::Update => ("Update", "Update Tonebox", "A newer Tonebox replaces the one you have. Your settings, themes and scripts stay as they are. It also checks Spotify, Spicetify, its patch and the Marketplace, and puts back only what is missing.", "Update"),
                    Mode::Uninstall => ("Uninstall", "Remove Tonebox", "Tonebox is removed from this computer. Spotify and Spicetify stay installed.", "Uninstall"),
                };
                label(&p, inner.left_top(), Align2::LEFT_TOP, tag, GOLD);
                p.text(inner.left_top() + vec2(0.0, 22.0), Align2::LEFT_TOP, title, bold(24.0), TEXT);
                let mut y = inner.top() + 62.0;
                y += paragraph(&p, pos2(inner.left(), y), inner.width(), text, regular(13.5), MUTED) + 20.0;
                if self.mode != Mode::Uninstall {
                    label(&p, pos2(inner.left(), y), Align2::LEFT_TOP, "Install location", FAINT);
                    let field = Rect::from_min_size(pos2(inner.left(), y + 20.0), vec2(inner.width(), 34.0));
                    p.rect_filled(field, R_FIELD, ELEVATED);
                    p.rect_stroke(field, R_FIELD, Stroke::new(1.0, BORDER_SUBTLE), StrokeKind::Inside);
                    p.text(pos2(field.left() + 12.0, field.center().y), Align2::LEFT_CENTER, setup::install_dir().display().to_string(), FontId::monospace(12.0), TEXT);
                    y = field.bottom() + 14.0;
                    let card = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 104.0));
                    p.rect_filled(card, R_CARD, SURFACE);
                    p.rect_stroke(card, R_CARD, Stroke::new(1.0, BORDER_SUBTLE), StrokeKind::Inside);
                    let row = |i: f32| Rect::from_min_size(card.min + vec2(4.0, 4.0 + i * 48.0), vec2(card.width() - 8.0, 48.0));
                    toggle(ui, row(0.0), "Desktop shortcut", "Also put Tonebox on your desktop (it's always in the Start menu).", &mut self.desktop);
                    p.line_segment([pos2(card.left() + 16.0, card.top() + 52.0), pos2(card.right() - 16.0, card.top() + 52.0)], Stroke::new(1.0, BORDER_SUBTLE));
                    toggle(ui, row(1.0), "Open Tonebox when it's done", "Starts Tonebox right after installing.", &mut self.open_after);
                    y = card.bottom() + 12.0;
                } else {
                    let card = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 56.0));
                    p.rect_filled(card, R_CARD, SURFACE);
                    p.rect_stroke(card, R_CARD, Stroke::new(1.0, BORDER_SUBTLE), StrokeKind::Inside);
                    toggle(ui, card.shrink(4.0), "Also delete my settings", "Your themes, custom CSS and scripts, and saved covers.", &mut self.delete_settings);
                    y = card.bottom() + 12.0;
                }
                if setup::tonebox_open() {
                    let note = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 36.0));
                    p.rect_filled(note, R_FIELD, GOLD_SOFT);
                    p.rect_stroke(note, R_FIELD, Stroke::new(1.0, Color32::from_rgba_premultiplied(0x1e, 0x18, 0x09, 0x30)), StrokeKind::Inside);
                    p.text(pos2(note.left() + 12.0, note.center().y), Align2::LEFT_CENTER, "Tonebox is open: it will be closed first.", semibold(12.5), GOLD);
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                }
                if button(ui, secondary, "Cancel", Kind::Secondary).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                let kind = if self.mode == Mode::Uninstall { Kind::Danger } else { Kind::Primary };
                if button(ui, primary, go, kind).clicked() {
                    self.start(ui.ctx());
                }
            }
            Page::Working => {
                let (mut step, result) = {
                    let g = self.progress.lock().unwrap();
                    (g.step, g.result.clone())
                };
                let waited = self.working_at.map(|t| t.elapsed()).unwrap_or_default();
                if let Some(r) = result.clone() {
                    if waited >= MIN_WORKING {
                        self.page = match r {
                            Ok(w) => Page::Done(w),
                            Err(e) => Page::Failed(e),
                        };
                        if matches!(self.page, Page::Done(_)) && self.open_after && self.mode != Mode::Uninstall {
                            let _ = setup::launch();
                        }
                        ui.ctx().request_repaint();
                        return;
                    }
                    // The work is already done; the window stays a moment so the person can read
                    // what happens instead of seeing it flash past.
                    step = self.steps().len();
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                }
                let steps = self.steps();
                let tag = match self.mode {
                    Mode::Uninstall => say("Removing", "Verwijderen"),
                    Mode::Update => say("Updating", "Bijwerken"),
                    Mode::Install => say("Installing", "Installeren"),
                };
                label(&p, inner.left_top(), Align2::LEFT_TOP, tag, GOLD);
                p.text(inner.left_top() + vec2(0.0, 22.0), Align2::LEFT_TOP, say("Just a moment…", "Even geduld…"), bold(24.0), TEXT);
                // Progress bar (a full pill track, white fill), eased towards the current step.
                let frac = ui.ctx().animate_value_with_time(egui::Id::unique("progress"), (step as f32 + 0.5) / steps.len() as f32, 0.35);
                let track = Rect::from_min_size(pos2(inner.left(), inner.top() + 72.0), vec2(inner.width(), 6.0));
                p.rect_filled(track, 3.0, BORDER_STRONG);
                p.rect_filled(Rect::from_min_size(track.min, vec2(track.width() * frac, 6.0)), 3.0, ACCENT);
                // One calm line that says what is happening now.
                let note = match self.mode {
                    Mode::Uninstall => say("Tonebox is being removed.", "Tonebox wordt weggehaald."),
                    Mode::Update => say(
                        "Tonebox is updating what Spotify shows. This takes about twenty seconds.",
                        "Tonebox werkt de Spotify-weergave bij. Dit duurt ongeveer twintig seconden.",
                    ),
                    Mode::Install => say("Tonebox is setting up the player. This can take a few minutes.", "Tonebox zet de speler klaar. Dit kan een paar minuten duren."),
                };
                p.text(pos2(inner.left(), track.bottom() + 8.0), Align2::LEFT_TOP, note, regular(12.5), MUTED);
                // Rows share the height that is left above the buttons, so a longer list fits.
                let top = track.bottom() + 34.0;
                let row = ((buttons_y - top - 12.0) / steps.len() as f32).clamp(22.0, 40.0);
                let card = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), steps.len() as f32 * row + 12.0));
                p.rect_filled(card, R_CARD, SURFACE);
                p.rect_stroke(card, R_CARD, Stroke::new(1.0, BORDER_SUBTLE), StrokeKind::Inside);
                let t = self.started.elapsed().as_secs_f32();
                for (i, s) in steps.iter().enumerate() {
                    let cy = card.top() + 6.0 + row * (i as f32 + 0.5);
                    let dot = pos2(card.left() + 26.0, cy);
                    let (col, font) = if i < step {
                        p.circle_filled(dot, 9.0, EMERALD_SOFT);
                        check(&p, dot, 11.0, EMERALD, 1.8);
                        (MUTED, regular(13.5))
                    } else if i == step {
                        spinner(&p, dot, 7.0, t, ACCENT);
                        (TEXT, semibold(13.5))
                    } else {
                        p.circle_stroke(dot, 7.0, Stroke::new(1.2, BORDER_STRONG));
                        (FAINT, regular(13.5))
                    };
                    p.text(pos2(dot.x + 22.0, cy), Align2::LEFT_CENTER, step_text(s), font, col);
                }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
            }
            Page::Done(warning) => {
                let c = pos2(inner.left() + 28.0, inner.top() + 28.0);
                p.circle_filled(c, 28.0, EMERALD_SOFT);
                p.circle_stroke(c, 28.0, Stroke::new(1.0, Color32::from_rgba_premultiplied(0x0f, 0x2c, 0x19, 0x33)));
                check(&p, c, 26.0, EMERALD, 2.6);
                let (tag, title, text) = match self.mode {
                    Mode::Install => (
                        say("All set", "Klaar"),
                        say("Tonebox is installed", "Tonebox is geinstalleerd"),
                        say("Find it in the Start menu any time. To remove it later, use Settings → Apps.", "Je vindt het in het startmenu. Weghalen kan later via Instellingen → Apps."),
                    ),
                    Mode::Update => (
                        say("All set", "Klaar"),
                        say("Tonebox is updated", "Tonebox is bijgewerkt"),
                        say("Your settings, themes and scripts were kept.", "Je instellingen, thema's en scripts zijn gebleven."),
                    ),
                    Mode::Uninstall => (
                        say("Done", "Klaar"),
                        say("Tonebox is removed", "Tonebox is weggehaald"),
                        say("Spotify and Spicetify are still installed. Thanks for using Tonebox.", "Spotify en Spicetify staan er nog. Bedankt voor het gebruiken van Tonebox."),
                    ),
                };
                label(&p, pos2(inner.left(), inner.top() + 76.0), Align2::LEFT_TOP, tag, EMERALD);
                p.text(pos2(inner.left(), inner.top() + 98.0), Align2::LEFT_TOP, title, bold(24.0), TEXT);
                let mut y = inner.top() + 138.0;
                y += paragraph(&p, pos2(inner.left(), y), inner.width(), text, regular(13.5), MUTED) + 16.0;
                if let Some(w) = warning {
                    let h = p.layout(w.clone(), regular(12.5), GOLD, inner.width() - 24.0).size().y + 20.0;
                    let note = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), h));
                    p.rect_filled(note, R_FIELD, GOLD_SOFT);
                    paragraph(&p, note.min + vec2(12.0, 10.0), inner.width() - 24.0, &w, regular(12.5), GOLD);
                }
                if self.mode != Mode::Uninstall && !self.open_after {
                    if button(ui, secondary, say("Close", "Sluiten"), Kind::Secondary).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if button(ui, primary, say("Open Tonebox", "Tonebox openen"), Kind::Primary).clicked() {
                        let _ = setup::launch();
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else if button(ui, primary, say("Close", "Sluiten"), Kind::Primary).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Page::Failed(e) => {
                let c = pos2(inner.left() + 28.0, inner.top() + 28.0);
                p.circle_filled(c, 28.0, ROSE_SOFT);
                p.text(c, Align2::CENTER_CENTER, "!", bold(26.0), ROSE);
                label(&p, pos2(inner.left(), inner.top() + 76.0), Align2::LEFT_TOP, "Something went wrong", ROSE);
                p.text(pos2(inner.left(), inner.top() + 98.0), Align2::LEFT_TOP, "That didn't finish", bold(24.0), TEXT);
                let h = p.layout(e.clone(), regular(13.0), ROSE, inner.width() - 24.0).size().y + 24.0;
                let note = Rect::from_min_size(pos2(inner.left(), inner.top() + 142.0), vec2(inner.width(), h));
                p.rect_filled(note, R_FIELD, ROSE_SOFT);
                p.rect_stroke(note, R_FIELD, Stroke::new(1.0, Color32::from_rgba_premultiplied(0x2d, 0x16, 0x16, 0x40)), StrokeKind::Inside);
                paragraph(&p, note.min + vec2(12.0, 12.0), inner.width() - 24.0, &e, regular(13.0), ROSE);
                if button(ui, secondary, "Close", Kind::Secondary).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if button(ui, primary, "Try again", Kind::Primary).clicked() {
                    self.start(ui.ctx());
                }
            }
        }
    }
}

impl eframe::App for SetupApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.style_window();
        self.frames += 1;
        if let Some(path) = self.shot.clone() {
            if self.frames >= 30 && !self.shot_asked {
                self.shot_asked = true;
                let ctx = ui.ctx().clone();
                ui.ctx().request_screenshot(move |img| {
                    let [w, h] = img.resolution();
                    let mut buf = Vec::with_capacity(w * h * 4);
                    for p in img.pixels() {
                        buf.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
                    }
                    let _ = image::save_buffer(&path, &buf, w as u32, h as u32, image::ColorType::Rgba8);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            }
            ui.ctx().request_repaint();
        }
        let full = ui.max_rect();
        background(ui.painter(), full);
        let body = Rect::from_min_max(pos2(full.left(), full.top() + TITLE_BAR), full.max);
        self.side(ui, Rect::from_min_max(body.min, pos2(body.left() + SIDE, body.bottom())));
        self.content(ui, Rect::from_min_max(pos2(body.left() + SIDE, body.top()), body.max));
        // Title bar last, over the side panel's top edge.
        ui.painter().line_segment([pos2(full.left(), full.top() + TITLE_BAR), pos2(full.right(), full.top() + TITLE_BAR)], Stroke::new(1.0, BORDER_SUBTLE));
        self.title_bar(ui, full);
    }
}

