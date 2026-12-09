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

/// Readable text colour on top of `bg`.
pub fn on(bg: Color32) -> Color32 {
    let lum = 0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32;
    if lum > 150.0 { Color32::from_rgb(18, 14, 10) } else { Color32::WHITE }
}

/// Cover art: one image, or a 2x2 mosaic when the URL lists four ("a|b|c|d").
pub fn cover(p: &Painter, images: &mut Images, rect: Rect, url: &str, radius: f32, round: bool, placeholder: Color32, fg: Color32) -> Option<Color32> {
    let r = if round { rect.width() / 2.0 } else { radius };
    let parts: Vec<&str> = url.split('|').filter(|s| !s.is_empty()).collect();
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let mut avg = None;
    if parts.len() >= 4 {
        let mut any = false;
        for (i, u) in parts.iter().take(4).enumerate() {
            let cell = Rect::from_min_size(rect.min + vec2((i % 2) as f32, (i / 2) as f32) * rect.size() / 2.0, rect.size() / 2.0);
            if let Some((tex, c)) = images.get(u) {
                any = true;
                avg.get_or_insert(c);
                p.add(egui::Shape::Rect(egui::epaint::RectShape::filled(cell, corner_for(i, r), Color32::WHITE).with_texture(tex, uv)));
            } else {
                p.rect_filled(cell, corner_for(i, r), placeholder);
            }
        }
        if any {
            return avg;
        }
    } else if let Some(u) = parts.first() {
        if let Some((tex, c)) = images.get(u) {
            p.add(egui::Shape::Rect(egui::epaint::RectShape::filled(rect, egui::CornerRadius::same(r.min(255.0) as u8), Color32::WHITE).with_texture(tex, uv)));
            return Some(c);
        }
    }
    if parts.len() < 4 {
        p.rect_filled(rect, r, placeholder);
        // Neutral placeholder: a simple note made of a circle and a stem.
        let c = rect.center();
        let s = rect.width() * 0.16;
        p.circle_filled(c + vec2(-s * 0.4, s * 0.7), s * 0.55, fg);
        p.line_segment([c + vec2(s * 0.1, s * 0.7), c + vec2(s * 0.1, -s * 1.1)], Stroke::new((s * 0.22).max(1.0), fg));
        p.line_segment([c + vec2(s * 0.1, -s * 1.1), c + vec2(s * 0.9, -s * 0.7)], Stroke::new((s * 0.22).max(1.0), fg));
    }
    avg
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
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 16.0), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let bar = Rect::from_center_size(rect.center(), vec2(width, 4.0));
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
