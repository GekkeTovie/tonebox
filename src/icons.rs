//! Small vector icons drawn with the painter (no icon font, no brand art).

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Play,
    Pause,
    Next,
    Prev,
    Shuffle,
    Repeat,
    RepeatOne,
    Heart,
    HeartFilled,
    Search,
    Home,
    HomeFilled,
    Library,
    Queue,
    Volume(u8),
    Plus,
    Back,
    Forward,
    Clock,
    /// Three slider tracks: everything that changes how Tonebox looks and behaves.
    Sliders,
    Check,
    NowPlaying,
    Pin,
    Unpin,
    ExternalLink,
    Link,
    Duplicate,
    Edit,
    /// A framed landscape: choose a playlist image.
    Image,
    Trash,
    Artist,
    Album,
    /// </> : the person's own CSS and JavaScript.
    Code,
    /// Bug / diagnostics icon for the one-click GitHub log reporter.
    Bug,
    /// Microphone: the lyrics of the song that plays.
    Mic,
    /// A screen with a speaker: the devices Spotify can play on.
    Device,
    /// A phone, a computer, a TV and a speaker, for the rows of that list.
    Phone,
    Computer,
    Tv,
    Speaker,
    Close,
    /// Minimize: one short bar.
    Minus,
    /// Maximize: one square.
    Square,
    /// Restore: a square with a second one behind it.
    Restore,
    Bars,
    /// Four corners turned outward: the way to the full screen.
    Expand,
    /// Four corners turned inward: the way back out of the full screen.
    Collapse,
}

fn pts(r: Rect, list: &[(f32, f32)]) -> Vec<Pos2> {
    list.iter().map(|(x, y)| pos2(r.left() + x * r.width(), r.top() + y * r.height())).collect()
}

fn arc(c: Pos2, rad: f32, a0: f32, a1: f32, n: usize) -> Vec<Pos2> {
    (0..=n).map(|i| {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        c + vec2(a.cos(), a.sin()) * rad
    }).collect()
}

pub fn paint(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let r = Rect::from_center_size(rect.center(), Vec2::splat(rect.width().min(rect.height())));
    let w = r.width();
    let s = Stroke::new((w * 0.09).max(1.4), color);
    match icon {
        Icon::Play => {
            p.add(Shape::convex_polygon(pts(r, &[(0.25, 0.14), (0.86, 0.5), (0.25, 0.86)]), color, Stroke::NONE));
        }
        Icon::Pause => {
            // Two straight bars on the device pixel grid. The old rounded bars fell on fractional
            // pixels and rendered 2 vs 3 px wide at a zoom of 0.9, so they looked uneven.
            let ppp = p.pixels_per_point();
            let bar_px = ((w * 0.20) * ppp).round().max(2.0);
            let gap_px = ((w * 0.16) * ppp).round().max(2.0);
            let gap_px = gap_px + gap_px % 2.0;
            let h_px = ((r.height() * 0.72) * ppp).round().max(4.0);
            let total_px = bar_px * 2.0 + gap_px;
            let left_px = (r.center().x * ppp - total_px / 2.0).round();
            let top_px = (r.center().y * ppp - h_px / 2.0).round();
            let bar = |x0: f32, x1: f32| Rect::from_min_max(pos2(x0 / ppp, top_px / ppp), pos2(x1 / ppp, (top_px + h_px) / ppp));
            p.rect_filled(bar(left_px, left_px + bar_px), 0.0, color);
            p.rect_filled(bar(left_px + bar_px + gap_px, left_px + total_px), 0.0, color);
        }
        Icon::Next | Icon::Prev => {
            let flip = |x: f32| if icon == Icon::Prev { 1.0 - x } else { x };
            p.add(Shape::convex_polygon(pts(r, &[(flip(0.18), 0.14), (flip(0.72), 0.5), (flip(0.18), 0.86)]), color, Stroke::NONE));
            let x0 = flip(0.72).min(flip(0.84));
            p.rect_filled(Rect::from_min_max(r.lerp_inside(vec2(x0, 0.14)), r.lerp_inside(vec2(x0 + 0.12, 0.86))), 1.0, color);
        }
        Icon::Shuffle => {
            let a = pts(r, &[(0.08, 0.25), (0.3, 0.25), (0.62, 0.75), (0.86, 0.75)]);
            let b = pts(r, &[(0.08, 0.75), (0.3, 0.75), (0.62, 0.25), (0.86, 0.25)]);
            p.add(Shape::line(a, s));
            p.add(Shape::line(b, s));
            for y in [0.25, 0.75] {
                p.add(Shape::convex_polygon(pts(r, &[(0.8, y - 0.14), (0.96, y), (0.8, y + 0.14)]), color, Stroke::NONE));
            }
        }
        Icon::Repeat | Icon::RepeatOne => {
            let inner = Rect::from_min_max(r.lerp_inside(vec2(0.1, 0.28)), r.lerp_inside(vec2(0.9, 0.78)));
            p.rect_stroke(inner, w * 0.16, s, eframe::egui::StrokeKind::Middle);
            p.add(Shape::convex_polygon(pts(r, &[(0.56, 0.14), (0.72, 0.28), (0.56, 0.42)]), color, Stroke::NONE));
            if icon == Icon::RepeatOne {
                let c = r.lerp_inside(vec2(0.5, 0.53));
                p.circle_filled(c, w * 0.17, color);
                p.line_segment([c + vec2(0.0, -w * 0.09), c + vec2(0.0, w * 0.09)], Stroke::new(w * 0.06, Color32::BLACK));
            }
        }
        Icon::Heart | Icon::HeartFilled => {
            let c = r.lerp_inside(vec2(0.5, 0.52));
            let scale = w * 0.028;
            let path: Vec<Pos2> = (0..48).map(|i| {
                let t = i as f32 / 48.0 * 2.0 * PI;
                let x = 16.0 * t.sin().powi(3);
                let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
                c + vec2(x, -y) * scale
            }).collect();
            if icon == Icon::HeartFilled {
                // Not convex: fill with two circles and a triangle, then outline.
                p.circle_filled(c + vec2(-w * 0.19, -w * 0.12), w * 0.21, color);
                p.circle_filled(c + vec2(w * 0.19, -w * 0.12), w * 0.21, color);
                p.add(Shape::convex_polygon(vec![c + vec2(-w * 0.39, -w * 0.06), c + vec2(w * 0.39, -w * 0.06), c + vec2(0.0, w * 0.4)], color, Stroke::NONE));
            }
            p.add(Shape::closed_line(path, s));
        }
        Icon::Search => {
            let c = r.lerp_inside(vec2(0.44, 0.44));
            p.circle_stroke(c, w * 0.3, s);
            p.line_segment([r.lerp_inside(vec2(0.66, 0.66)), r.lerp_inside(vec2(0.9, 0.9))], s);
        }
        Icon::Home | Icon::HomeFilled => {
            let roof = pts(r, &[(0.5, 0.1), (0.9, 0.45), (0.9, 0.9), (0.1, 0.9), (0.1, 0.45)]);
            if icon == Icon::HomeFilled {
                p.add(Shape::convex_polygon(roof, color, Stroke::NONE));
            } else {
                p.add(Shape::closed_line(roof, s));
                p.line_segment([r.lerp_inside(vec2(0.4, 0.9)), r.lerp_inside(vec2(0.4, 0.62))], s);
                p.line_segment([r.lerp_inside(vec2(0.6, 0.9)), r.lerp_inside(vec2(0.6, 0.62))], s);
                p.line_segment([r.lerp_inside(vec2(0.4, 0.62)), r.lerp_inside(vec2(0.6, 0.62))], s);
            }
        }
        Icon::Library => {
            p.line_segment([r.lerp_inside(vec2(0.15, 0.1)), r.lerp_inside(vec2(0.15, 0.9))], s);
            p.line_segment([r.lerp_inside(vec2(0.4, 0.1)), r.lerp_inside(vec2(0.4, 0.9))], s);
            p.line_segment([r.lerp_inside(vec2(0.6, 0.12)), r.lerp_inside(vec2(0.88, 0.9))], s);
        }
        Icon::Queue => {
            for (i, y) in [0.2, 0.45, 0.7].iter().enumerate() {
                let x0 = if i == 0 { 0.35 } else { 0.1 };
                p.line_segment([r.lerp_inside(vec2(x0, *y)), r.lerp_inside(vec2(0.9, *y))], s);
            }
            p.add(Shape::convex_polygon(pts(r, &[(0.08, 0.08), (0.24, 0.2), (0.08, 0.32)]), color, Stroke::NONE));
            p.line_segment([r.lerp_inside(vec2(0.1, 0.92)), r.lerp_inside(vec2(0.9, 0.92))], s);
        }
        Icon::Volume(level) => {
            p.add(Shape::convex_polygon(pts(r, &[(0.08, 0.36), (0.26, 0.36), (0.5, 0.14), (0.5, 0.86), (0.26, 0.64), (0.08, 0.64)]), color, Stroke::NONE));
            let c = r.lerp_inside(vec2(0.5, 0.5));
            if level == 0 {
                p.line_segment([r.lerp_inside(vec2(0.64, 0.36)), r.lerp_inside(vec2(0.92, 0.64))], s);
                p.line_segment([r.lerp_inside(vec2(0.92, 0.36)), r.lerp_inside(vec2(0.64, 0.64))], s);
            } else {
                for i in 0..level.min(3) {
                    let rad = w * (0.17 + 0.13 * i as f32);
                    p.add(Shape::line(arc(c, rad, -PI / 3.5, PI / 3.5, 10), s));
                }
            }
        }
        Icon::Plus => {
            p.line_segment([r.lerp_inside(vec2(0.5, 0.15)), r.lerp_inside(vec2(0.5, 0.85))], s);
            p.line_segment([r.lerp_inside(vec2(0.15, 0.5)), r.lerp_inside(vec2(0.85, 0.5))], s);
        }
        Icon::Back | Icon::Forward => {
            let f = |x: f32| if icon == Icon::Back { x } else { 1.0 - x };
            p.add(Shape::line(pts(r, &[(f(0.62), 0.18), (f(0.3), 0.5), (f(0.62), 0.82)]), s));
        }
        Icon::Clock => {
            let c = r.center();
            p.circle_stroke(c, w * 0.42, Stroke::new(s.width * 0.8, color));
            p.line_segment([c, c + vec2(0.0, -w * 0.26)], Stroke::new(s.width * 0.8, color));
            p.line_segment([c, c + vec2(w * 0.18, w * 0.1)], Stroke::new(s.width * 0.8, color));
        }
        Icon::Sliders => {
            for (y, knob) in [(0.24, 0.38), (0.5, 0.66), (0.76, 0.3)] {
                p.line_segment([r.lerp_inside(vec2(0.12, y)), r.lerp_inside(vec2(0.88, y))], s);
                p.circle_filled(r.lerp_inside(vec2(knob, y)), w * 0.09, color);
            }
        }
        Icon::Check => {
            p.add(Shape::line(pts(r, &[(0.16, 0.52), (0.4, 0.76), (0.86, 0.26)]), s));
        }
        Icon::NowPlaying => {
            p.rect_stroke(Rect::from_min_max(r.lerp_inside(vec2(0.08, 0.14)), r.lerp_inside(vec2(0.92, 0.86))), 2.0, s, eframe::egui::StrokeKind::Middle);
            p.rect_filled(Rect::from_min_max(r.lerp_inside(vec2(0.56, 0.28)), r.lerp_inside(vec2(0.8, 0.72))), 1.0, color);
        }
        Icon::Pin | Icon::Unpin => {
            // Angled thumbtack, with a strike-through for the inverse state.
            let line = |points: &[(f32, f32)]| { p.add(Shape::line(pts(r, points), s)); };
            line(&[(0.54,0.12),(0.85,0.43),(0.72,0.44),(0.56,0.63),(0.57,0.75),(0.25,0.43),(0.38,0.43),(0.55,0.24),(0.54,0.12)]);
            line(&[(0.41,0.59),(0.15,0.87)]);
            if icon == Icon::Unpin { line(&[(0.12,0.13),(0.88,0.88)]); }
        }
        Icon::ExternalLink => {
            p.add(Shape::line(pts(r, &[(0.43,0.23),(0.19,0.23),(0.19,0.81),(0.77,0.81),(0.77,0.56)]), s));
            p.add(Shape::line(pts(r, &[(0.49,0.15),(0.85,0.15),(0.85,0.51)]), s));
            p.add(Shape::line(pts(r, &[(0.40,0.60),(0.83,0.17)]), s));
        }
        Icon::Link => {
            p.add(Shape::line(pts(r, &[(0.39,0.50),(0.28,0.60),(0.27,0.69),(0.33,0.76),(0.43,0.75),(0.56,0.62)]), s));
            p.add(Shape::line(pts(r, &[(0.45,0.38),(0.59,0.24),(0.69,0.24),(0.76,0.31),(0.75,0.41),(0.63,0.53)]), s));
            p.add(Shape::line(pts(r, &[(0.39,0.62),(0.62,0.39)]), s));
        }
        Icon::Duplicate => {
            p.rect_stroke(Rect::from_min_max(r.lerp_inside(vec2(0.33,0.34)),r.lerp_inside(vec2(0.84,0.87))),w*0.06,s,eframe::egui::StrokeKind::Middle);
            p.add(Shape::line(pts(r,&[(0.63,0.21),(0.63,0.14),(0.16,0.14),(0.16,0.63),(0.22,0.63)]),s));
        }
        Icon::Edit => {
            p.add(Shape::line(pts(r,&[(0.17,0.84),(0.25,0.59),(0.68,0.16),(0.85,0.32),(0.42,0.75),(0.17,0.84)]),s));
        }
        Icon::Image => {
            let frame = Rect::from_min_max(r.lerp_inside(vec2(0.13, 0.19)), r.lerp_inside(vec2(0.87, 0.81)));
            p.rect_stroke(frame, w * 0.05, s, eframe::egui::StrokeKind::Middle);
            p.circle_filled(r.lerp_inside(vec2(0.34, 0.38)), w * 0.07, color);
            p.add(Shape::line(pts(r, &[(0.2, 0.71), (0.4, 0.52), (0.55, 0.64), (0.68, 0.49), (0.8, 0.65)]), s));
        }
        Icon::Trash => {
            p.add(Shape::line(pts(r,&[(0.18,0.30),(0.82,0.30)]),s));
            p.add(Shape::line(pts(r,&[(0.39,0.17),(0.61,0.17)]),s));
            p.add(Shape::line(pts(r,&[(0.27,0.38),(0.31,0.82),(0.69,0.82),(0.73,0.38)]),s));
        }
        Icon::Artist => {
            p.circle_stroke(r.lerp_inside(vec2(0.5,0.30)),w*0.16,s);
            p.add(Shape::line(pts(r,&[(0.15,0.82),(0.20,0.66),(0.33,0.56),(0.67,0.56),(0.80,0.66),(0.85,0.82)]),s));
        }
        Icon::Album => {
            p.circle_stroke(r.center(),w*0.37,s);
            p.circle_filled(r.center(),w*0.08,color);
        }
        Icon::Code => {
            p.line_segment([r.lerp_inside(vec2(0.3, 0.25)), r.lerp_inside(vec2(0.08, 0.5))], s);
            p.line_segment([r.lerp_inside(vec2(0.08, 0.5)), r.lerp_inside(vec2(0.3, 0.75))], s);
            p.line_segment([r.lerp_inside(vec2(0.7, 0.25)), r.lerp_inside(vec2(0.92, 0.5))], s);
            p.line_segment([r.lerp_inside(vec2(0.92, 0.5)), r.lerp_inside(vec2(0.7, 0.75))], s);
            p.line_segment([r.lerp_inside(vec2(0.58, 0.15)), r.lerp_inside(vec2(0.42, 0.85))], s);
        }
        Icon::Mic => {
            // Same 16 px box, centre and 0.14..0.86 vertical bounds as Next and Repeat, so the
            // glyph sits on the row's baseline; the wider cradle matches their optical size.
            let half = (s.width * 0.5) / w;
            let (top, bottom) = (0.14 + half, 0.86 - half);
            let cap = Rect::from_min_max(r.lerp_inside(vec2(0.36, top)), r.lerp_inside(vec2(0.64, 0.48)));
            p.rect_stroke(cap, w * 0.12, s, eframe::egui::StrokeKind::Middle);
            let cradle_c = r.lerp_inside(vec2(0.5, 0.43));
            let mut cradle = vec![r.lerp_inside(vec2(0.20, 0.32)), r.lerp_inside(vec2(0.20, 0.43))];
            cradle.extend((0..=14).map(|i| {
                let a = PI + (0.0 - PI) * i as f32 / 14.0;
                cradle_c + vec2(a.cos() * w * 0.30, a.sin() * w * 0.27)
            }));
            cradle.push(r.lerp_inside(vec2(0.80, 0.32)));
            p.add(Shape::line(cradle, s));
            p.line_segment([r.lerp_inside(vec2(0.5, 0.70)), r.lerp_inside(vec2(0.5, bottom))], s);
            p.line_segment([r.lerp_inside(vec2(0.36, bottom)), r.lerp_inside(vec2(0.64, bottom))], s);
        }
        Icon::Device => {
            // A screen with a speaker beside it.
            p.rect_stroke(Rect::from_min_max(r.lerp_inside(vec2(0.04, 0.16)), r.lerp_inside(vec2(0.62, 0.62))), 1.5, s, eframe::egui::StrokeKind::Middle);
            p.line_segment([r.lerp_inside(vec2(0.33, 0.62)), r.lerp_inside(vec2(0.33, 0.8))], s);
            p.line_segment([r.lerp_inside(vec2(0.18, 0.8)), r.lerp_inside(vec2(0.48, 0.8))], s);
            p.rect_stroke(Rect::from_min_max(r.lerp_inside(vec2(0.7, 0.24)), r.lerp_inside(vec2(0.96, 0.86))), w * 0.08, s, eframe::egui::StrokeKind::Middle);
            p.circle_filled(r.lerp_inside(vec2(0.83, 0.4)), w * 0.05, color);
            p.circle_stroke(r.lerp_inside(vec2(0.83, 0.66)), w * 0.09, s);
        }
        Icon::Phone => {
            p.rect_stroke(Rect::from_min_max(r.lerp_inside(vec2(0.3, 0.06)), r.lerp_inside(vec2(0.7, 0.94))), w * 0.1, s, eframe::egui::StrokeKind::Middle);
            p.line_segment([r.lerp_inside(vec2(0.44, 0.16)), r.lerp_inside(vec2(0.56, 0.16))], s);
        }
        Icon::Computer => {
            p.rect_stroke(Rect::from_min_max(r.lerp_inside(vec2(0.14, 0.14)), r.lerp_inside(vec2(0.86, 0.62))), 1.5, s, eframe::egui::StrokeKind::Middle);
            p.line_segment([r.lerp_inside(vec2(0.5, 0.62)), r.lerp_inside(vec2(0.5, 0.8))], s);
            p.line_segment([r.lerp_inside(vec2(0.3, 0.8)), r.lerp_inside(vec2(0.7, 0.8))], s);
        }
        Icon::Tv => {
            // Wider and flatter than the computer, so the two read apart at 20 px.
            p.rect_stroke(Rect::from_min_max(r.lerp_inside(vec2(0.02, 0.24)), r.lerp_inside(vec2(0.98, 0.68))), 1.5, s, eframe::egui::StrokeKind::Middle);
            p.line_segment([r.lerp_inside(vec2(0.5, 0.68)), r.lerp_inside(vec2(0.5, 0.8))], s);
            p.line_segment([r.lerp_inside(vec2(0.34, 0.8)), r.lerp_inside(vec2(0.66, 0.8))], s);
        }
        Icon::Speaker => {
            p.rect_stroke(Rect::from_min_max(r.lerp_inside(vec2(0.28, 0.06)), r.lerp_inside(vec2(0.72, 0.94))), w * 0.1, s, eframe::egui::StrokeKind::Middle);
            p.circle_stroke(r.lerp_inside(vec2(0.5, 0.3)), w * 0.08, s);
            p.circle_stroke(r.lerp_inside(vec2(0.5, 0.66)), w * 0.14, s);
        }
        Icon::Bug => {
            let body = Rect::from_min_max(r.lerp_inside(vec2(0.28, 0.34)), r.lerp_inside(vec2(0.72, 0.86)));
            p.rect_stroke(body, w * 0.22, s, eframe::egui::StrokeKind::Middle);
            p.circle_stroke(r.lerp_inside(vec2(0.5, 0.25)), w * 0.12, s);
            p.line_segment([r.lerp_inside(vec2(0.5, 0.34)), r.lerp_inside(vec2(0.5, 0.86))], s);
            for y in [0.46, 0.62, 0.78] {
                p.line_segment([r.lerp_inside(vec2(0.1, y)), r.lerp_inside(vec2(0.28, y))], s);
                p.line_segment([r.lerp_inside(vec2(0.72, y)), r.lerp_inside(vec2(0.9, y))], s);
            }
            p.line_segment([r.lerp_inside(vec2(0.36, 0.12)), r.lerp_inside(vec2(0.44, 0.18))], s);
            p.line_segment([r.lerp_inside(vec2(0.64, 0.12)), r.lerp_inside(vec2(0.56, 0.18))], s);
        }
        Icon::Close => {
            p.line_segment([r.lerp_inside(vec2(0.2, 0.2)), r.lerp_inside(vec2(0.8, 0.8))], s);
            p.line_segment([r.lerp_inside(vec2(0.8, 0.2)), r.lerp_inside(vec2(0.2, 0.8))], s);
        }
        Icon::Minus => {
            p.line_segment([r.lerp_inside(vec2(0.24, 0.5)), r.lerp_inside(vec2(0.76, 0.5))], s);
        }
        Icon::Square => {
            p.rect_stroke(Rect::from_min_max(r.lerp_inside(vec2(0.22, 0.22)), r.lerp_inside(vec2(0.78, 0.78))), 1.0, s, eframe::egui::StrokeKind::Middle);
        }
        Icon::Restore => {
            p.rect_stroke(Rect::from_min_max(r.lerp_inside(vec2(0.34, 0.12)), r.lerp_inside(vec2(0.88, 0.64))), 1.0, s, eframe::egui::StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_max(r.lerp_inside(vec2(0.12, 0.36)), r.lerp_inside(vec2(0.66, 0.88))), 1.0, s, eframe::egui::StrokeKind::Middle);
        }
        Icon::Bars => {
            for (i, h) in [0.55, 0.85, 0.4, 0.7].iter().enumerate() {
                let x = 0.12 + i as f32 * 0.22;
                p.rect_filled(Rect::from_min_max(r.lerp_inside(vec2(x, 0.9 - h)), r.lerp_inside(vec2(x + 0.14, 0.9))), 0.5, color);
            }
        }
        Icon::Expand | Icon::Collapse => {
            // Four corners: outward for the full screen, inward for the way back.
            let out = icon == Icon::Expand;
            for (x, y) in [(0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9)] {
                let (ix, iy) = (if x < 0.5 { 0.36 } else { 0.64 }, if y < 0.5 { 0.36 } else { 0.64 });
                let (corner, inner) = if out { ((x, y), (ix, iy)) } else { ((ix, iy), (x, y)) };
                let c = r.lerp_inside(vec2(corner.0, corner.1));
                p.line_segment([c, r.lerp_inside(vec2(inner.0, corner.1))], s);
                p.line_segment([c, r.lerp_inside(vec2(corner.0, inner.1))], s);
            }
        }
    }
}
