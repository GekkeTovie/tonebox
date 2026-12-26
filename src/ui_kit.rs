//! Small drawing helpers shared by the screens.

use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::icons::{self, Icon};
use crate::images::Images;

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// A size that lands on whole device pixels. A theme zoom of 0.9 turns 12 pt into 10.8 px, and a
/// glyph rasterised at 10.8 px is smeared instead of drawn.
pub fn crisp_size(size: f32, ppp: f32) -> f32 {
    let ppp = ppp.max(0.1);
    (size * ppp).round().max(1.0) / ppp
}

/// The whole device pixel nearest to `y`. The glyph atlas has no subpixel rows, so text drawn
/// between two rows is blurred.
pub fn pixel_y(y: f32, ppp: f32) -> f32 {
    let ppp = ppp.max(0.1);
    (y * ppp).round() / ppp
}

pub fn fmt_ms(ms: f64) -> String {
    let s = (ms.max(0.0) / 1000.0).floor() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub fn fmt_total(ms: f64) -> String {
    let m = (ms / 60000.0).round() as u64;
    if m >= 60 { format!("{} hr {} min", m / 60, m % 60) } else { format!("{m} min") }
}

/// Text cut to one line with an ellipsis. Returns the rect it used.
pub fn text_clip(p: &Painter, pos: Pos2, anchor: Align2, text: &str, font: FontId, color: Color32, max_w: f32) -> Rect {
    let mut job = egui::text::LayoutJob::single_section(text.to_string(), egui::TextFormat { font_id: font, color, ..Default::default() });
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(8.0));
    let galley = p.layout_job(job);
    let rect = anchor.anchor_size(pos, galley.size());
    p.galley(rect.min, galley, color);
    rect
}

/// Wrapped text up to `rows` lines.
pub fn text_wrap(p: &Painter, pos: Pos2, text: &str, font: FontId, color: Color32, max_w: f32, rows: usize) -> Rect {
    let mut job = egui::text::LayoutJob::single_section(text.to_string(), egui::TextFormat { font_id: font, color, ..Default::default() });
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(8.0), max_rows: rows, break_anywhere: false, overflow_character: Some('…') };
    let galley = p.layout_job(job);
    let rect = Rect::from_min_size(pos, galley.size());
    p.galley(pos, galley, color);
    rect
}

pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Readable text colour on top of `bg`: whichever of the two text colours has the higher WCAG
/// contrast against it.
pub fn on(bg: Color32) -> Color32 {
    let dark = Color32::from_rgb(18, 14, 10);
    if crate::fullscreen::contrast(dark, bg) >= crate::fullscreen::contrast(Color32::WHITE, bg) { dark } else { Color32::WHITE }
}

/// The colour at the top of a page header: the accent mixed into the window and taken down until
/// the theme's `text` (4.5:1) and `subtext` (3:1) keep a readable contrast on it.
pub fn header_top(base: Color32, main: Color32, text: Color32, sub: Color32) -> Color32 {
    let tint = mix(base, Color32::BLACK, 0.25);
    let mut a = 0.85f32;
    loop {
        let c = mix(main, tint, a);
        if (crate::fullscreen::contrast(text, c) >= 4.5 && crate::fullscreen::contrast(sub, c) >= 3.0) || a <= 0.0 {
            return c;
        }
        a = (a - 0.05).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_picks_the_text_colour_with_the_higher_contrast() {
        let dark = Color32::from_rgb(18, 14, 10);
        for bg in [Color32::BLACK, Color32::from_rgb(10, 14, 20), Color32::from_rgb(194, 217, 53), Color32::from_rgb(240, 240, 240), Color32::WHITE, Color32::from_rgb(120, 120, 120)] {
            let picked = on(bg);
            let other = if picked == dark { Color32::WHITE } else { dark };
            assert_eq!(picked, if crate::fullscreen::contrast(dark, bg) >= crate::fullscreen::contrast(Color32::WHITE, bg) { dark } else { Color32::WHITE });
            assert!(crate::fullscreen::contrast(picked, bg) >= crate::fullscreen::contrast(other, bg), "{bg:?}");
        }
        assert_eq!(on(Color32::from_rgb(194, 217, 53)), dark);
        assert_eq!(on(Color32::from_rgb(10, 14, 20)), Color32::WHITE);
    }
}

/// The cover URLs in a card's image address: one URL, or four for a 2x2 collage (`a|b|c|d`).
fn cover_urls(url: &str) -> Vec<&str> {
    url.split('|').filter(|s| !s.is_empty()).collect()
}

/// Draws the loaded cover pieces: one picture, or four tiles for a 2x2 collage. An empty spot
/// keeps `empty`. Returns the first average colour that was drawn, or None when no picture was.
fn paint_cover_pieces(
    p: &Painter,
    rect: Rect,
    r: f32,
    pieces: &[Option<(egui::TextureId, Color32)>],
    tint: Color32,
    empty: Color32,
) -> Option<Color32> {
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let mut avg = None;
    if pieces.len() >= 4 {
        let size = rect.size() / 2.0;
        for (i, piece) in pieces.iter().take(4).enumerate() {
            let cell = Rect::from_min_size(rect.min + vec2((i % 2) as f32, (i / 2) as f32) * size, size);
            if let Some((tex, c)) = piece {
                avg.get_or_insert(*c);
                let shape = egui::epaint::RectShape::filled(cell, corner_for(i, r), tint)
                    .with_texture(*tex, uv);
                p.add(egui::Shape::Rect(shape));
            } else {
                p.rect_filled(cell, corner_for(i, r), empty);
            }
        }
    } else if let Some((tex, c)) = pieces.first().copied().flatten() {
        let shape = egui::epaint::RectShape::filled(rect, egui::CornerRadius::same(r.min(255.0) as u8), tint)
            .with_texture(tex, uv);
        p.add(egui::Shape::Rect(shape));
        avg = Some(c);
    }
    avg
}

/// Cover art: one image, or a 2x2 mosaic when the URL lists four ("a|b|c|d").
pub fn cover(p: &Painter, images: &mut Images, rect: Rect, url: &str, radius: f32, round: bool, placeholder: Color32, fg: Color32) -> Option<Color32> {
    let r = if round { rect.width() / 2.0 } else { radius };
    let urls = cover_urls(url);
    let take = if urls.len() >= 4 { 4 } else { urls.len().min(1) };
    let pieces: Vec<Option<(egui::TextureId, Color32)>> = urls.iter().take(take).map(|u| images.get(u)).collect();
    if let Some(avg) = paint_cover_pieces(p, rect, r, &pieces, Color32::WHITE, placeholder) {
        return Some(avg);
    }
    if pieces.len() < 4 {
        p.rect_filled(rect, r, placeholder);
        // Neutral placeholder: a simple note made of a circle and a stem.
        let c = rect.center();
        let s = rect.width() * 0.16;
        p.circle_filled(c + vec2(-s * 0.4, s * 0.7), s * 0.55, fg);
        p.line_segment([c + vec2(s * 0.1, s * 0.7), c + vec2(s * 0.1, -s * 1.1)], Stroke::new((s * 0.22).max(1.0), fg));
        p.line_segment([c + vec2(s * 0.1, -s * 1.1), c + vec2(s * 0.9, -s * 0.7)], Stroke::new((s * 0.22).max(1.0), fg));
    }
    None
}

fn corner_for(i: usize, r: f32) -> egui::CornerRadius {
    let r = r.min(255.0) as u8;
    match i {
        0 => egui::CornerRadius { nw: r, ne: 0, sw: 0, se: 0 },
        1 => egui::CornerRadius { nw: 0, ne: r, sw: 0, se: 0 },
        2 => egui::CornerRadius { nw: 0, ne: 0, sw: r, se: 0 },
        _ => egui::CornerRadius { nw: 0, ne: 0, sw: 0, se: r },
    }
}

/// A painted atom keeps the label and hit area a single native, keyboard-accessible button.
fn menu_glyph(icon: Icon) -> egui::Atom<'static> {
    egui::Atom::paint(Vec2::splat(15.0), move |ui, a| {
        icons::paint(ui.painter(), a.rect, icon, a.fallback_text_color);
    })
}

/// No extra image/emoji fonts: icons use the active theme's foreground and disabled opacity.
pub fn menu_atoms(icon: Icon, label: &str) -> (egui::Atom<'static>, &str) {
    (menu_glyph(icon), label)
}

/// Menu-only accelerators. Alt distinguishes these from global selected-song shortcuts.
pub fn menu_key(key: egui::Key) -> Option<egui::KeyboardShortcut> {
    Some(egui::KeyboardShortcut::new(egui::Modifiers::ALT, key))
}

pub struct MenuActivation {
    response: Response,
    by_key: bool,
}
impl MenuActivation {
    pub fn clicked(&self) -> bool { self.response.clicked() || self.by_key }

    pub fn on_hover_text(mut self, text: &str) -> Self {
        self.response = self.response.on_hover_text(text);
        self
    }
}

pub fn menu_action(ui: &mut Ui, icon: Icon, label: &str, shortcut: Option<egui::KeyboardShortcut>, enabled: bool) -> MenuActivation {
    let width = (ui.ctx().content_rect().width() - 24.0).clamp(72.0, 216.0);
    let mut button = egui::Button::new(menu_atoms(icon, label)).min_size(vec2(width, 25.0)).gap(7.0).truncate();
    if let Some(key) = shortcut {
        button = button.right_text(egui::RichText::new(ui.ctx().format_shortcut(&key)).size(11.5));
    }
    let response = ui.add_enabled(enabled, button);
    // Only the foreground menu under this row can handle its chords. No Ctrl+Alt (AltGr),
    // held-key repeats, keyboard activation from a measuring pass, or parent-menu spillover.
    let by_key = shortcut.is_some_and(|key| {
        if !response.enabled() || !ui.is_visible() || ui.is_sizing_pass()
            || !ui.stack().iter().any(|s| matches!(s.kind(), Some(egui::UiKind::Menu | egui::UiKind::Popup)))
            || ui.ctx().layer_id_at(response.rect.center()) != Some(ui.layer_id())
            || egui::containers::menu::MenuState::from_ui(ui, |s, _| s.open_item.is_some()) {
            return false;
        }
        ui.input_mut(|input| {
            let at = input.events.iter().position(|event| matches!(event, egui::Event::Key {
                key: k, modifiers, pressed: true, repeat: false, ..
            } if *k == key.logical_key && *modifiers == key.modifiers));
            if let Some(at) = at { input.events.remove(at); true } else { false }
        })
    });
    MenuActivation { response, by_key }
}

/// The cover pieces of a menu row: one picture, or four for Spotify's 2x2 playlist collage.
/// Playlist covers arrive as URLs joined by `|` in that case, as in the page covers.
#[derive(Clone, Default)]
pub struct MenuCover {
    parts: Vec<Option<(egui::TextureId, Color32)>>,
}

impl MenuCover {
    /// Ask the image loader for the cover pieces. A piece that is still loading stays empty.
    pub fn load(images: &mut Images, url: &str) -> Self {
        let urls = cover_urls(url);
        let take = if urls.len() >= 4 { 4 } else { urls.len().min(1) };
        MenuCover { parts: urls.iter().take(take).map(|u| images.get(u)).collect() }
    }
}

/// A menu row for a playlist: a small square picture before the name, and an optional status icon
/// on the right. The picture shows the loaded cover; without one a neutral picture stands in.
pub fn menu_picture_action(
    ui: &mut Ui,
    cover: MenuCover,
    status: Option<Icon>,
    label: &str,
    enabled: bool,
) -> MenuActivation {
    let width = (ui.ctx().content_rect().width() - 24.0).clamp(72.0, 216.0);
    let picture = egui::Atom::paint(Vec2::splat(20.0), move |ui, a| {
        let p = ui.painter();
        let rect = a.rect;
        let tint = if ui.is_enabled() {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(110)
        };
        let empty = with_alpha(a.fallback_text_color, 0.16);
        // A collage with nothing loaded yet shows the neutral mark instead of empty tiles.
        let drawn = if cover.parts.len() >= 4 && !cover.parts.iter().any(Option::is_some) {
            None
        } else {
            paint_cover_pieces(p, rect, 4.0, &cover.parts, tint, empty)
        };
        if drawn.is_none() {
            p.rect_filled(rect, 4.0, empty);
            icons::paint(
                p,
                rect.shrink(4.0),
                Icon::Library,
                with_alpha(a.fallback_text_color, 0.85),
            );
        }
    });
    let mut button = egui::Button::new((picture, label))
        .min_size(vec2(width, 26.0))
        .gap(7.0)
        .truncate();
    if let Some(icon) = status {
        button = button.right_text(menu_glyph(icon));
    }
    let response = ui.add_enabled(enabled, button);
    MenuActivation { response, by_key: false }
}

/// A round icon button. `size` is the hit area; the icon is drawn at `icon_frac` of it.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, icon_frac: f32, color: Color32, hover: Color32, enabled: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), if enabled { Sense::click() } else { Sense::hover() });
    let c = if !enabled { with_alpha(color, 0.35) } else if resp.hovered() { hover } else { color };
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(size * icon_frac)), icon, c);
    resp
}

/// Accent-filled round play button (the green circle in stock Spotify).
pub fn play_circle(p: &Painter, center: Pos2, d: f32, fill: Color32, playing: bool, hovered: bool) {
    let d = if hovered { d * 1.04 } else { d };
    p.circle_filled(center + vec2(0.0, 2.0), d / 2.0, with_alpha(Color32::BLACK, 0.3));
    p.circle_filled(center, d / 2.0, fill);
    let ic = if playing { Icon::Pause } else { Icon::Play };
    let off = if playing { 0.0 } else { d * 0.03 };
    icons::paint(p, Rect::from_center_size(center + vec2(off, 0.0), Vec2::splat(d * 0.42)), ic, on(fill));
}

pub fn chip(ui: &mut Ui, text: &str, selected: bool, bg: Color32, sel_bg: Color32, fg: Color32) -> Response {
    let font = regular(14.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let size = vec2(galley.size().x + 24.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if selected { sel_bg } else if resp.hovered() { mix(bg, fg, 0.12) } else { bg };
    ui.painter().rect_filled(rect, 16.0, fill);
    let tc = if selected { on(sel_bg) } else { fg };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, regular(14.0), tc);
    resp
}

/// A pill button with text (for the Spicetify page and connect card).
pub fn pill(ui: &mut Ui, text: &str, fill: Color32, fg: Color32, outline: Option<Color32>) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), bold(14.0), fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 32.0, 36.0), Sense::click());
    let f = if resp.hovered() { mix(fill, Color32::WHITE, 0.1) } else { fill };
    ui.painter().rect_filled(rect, 18.0, f);
    if let Some(o) = outline {
        ui.painter().rect_stroke(rect, 18.0, Stroke::new(1.0, o), StrokeKind::Inside);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, bold(14.0), fg);
    resp
}

/// Thin progress/volume bar. Returns the new fraction while dragged/clicked.
pub fn slider_bar(ui: &mut Ui, width: f32, frac: f32, track: Color32, fill: Color32, hover_fill: Color32, knob: Color32, enabled: bool) -> (Response, Option<f32>) {
    slider_bar_height(ui,width,frac,track,fill,hover_fill,knob,enabled,4.)
}
pub fn slider_bar_height(ui: &mut Ui, width:f32, frac:f32, track:Color32, fill:Color32, hover_fill:Color32, knob:Color32, enabled:bool,height:f32) -> (Response,Option<f32>) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 16.0), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let bar = Rect::from_center_size(rect.center(), vec2(width, height));
    let p = ui.painter();
    p.rect_filled(bar, 2.0, track);
    let mut f = frac.clamp(0.0, 1.0);
    let mut out = None;
    if enabled && (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on()) {
        if let Some(pos) = resp.interact_pointer_pos() {
            f = ((pos.x - bar.left()) / bar.width()).clamp(0.0, 1.0);
            out = Some(f);
        }
    }
    let active = resp.hovered() || resp.dragged();
    let done = Rect::from_min_max(bar.min, pos2(bar.left() + bar.width() * f, bar.bottom()));
    p.rect_filled(done, 2.0, if active { hover_fill } else { fill });
    if active {
        p.circle_filled(pos2(done.right(), bar.center().y), 6.0, knob);
    }
    (resp, out)
}
