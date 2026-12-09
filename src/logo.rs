//! The WayType mark: an indigo page with a folded corner, a white "W" and a text caret.
//! One geometry (in a 48x48 box) is used for the SVG file, in-app painting and the window icon.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};

pub const INDIGO: (u8, u8, u8) = (0x5A, 0x4F, 0xE0);
pub const FOLD: (u8, u8, u8) = (0xA9, 0xA2, 0xF5);

const FOLD_TRI: [(f32, f32); 3] = [(30.0, 4.0), (40.0, 14.0), (30.0, 14.0)];
/// The W stroke.
const W: [(f32, f32); 5] = [(14.5, 20.0), (18.5, 34.0), (22.5, 24.5), (26.5, 34.0), (30.5, 20.0)];
/// Caret to the right of the W.
const CARET: [(f32, f32); 2] = [(35.2, 17.5), (35.2, 36.5)];

pub fn svg() -> String {
    let pts = |v: &[(f32, f32)]| v.iter().map(|(x, y)| format!("{x},{y}")).collect::<Vec<_>>().join(" ");
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" width="48" height="48">
  <title>WayType</title>
  <path d="M11 4H30L40 14V42a2 2 0 0 1-2 2H11a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Z" fill="#5A4FE0"/>
  <path d="M30 4L40 14H32a2 2 0 0 1-2-2Z" fill="#A9A2F5"/>
  <polyline points="{}" fill="none" stroke="#FFFFFF" stroke-width="3.4" stroke-linecap="round" stroke-linejoin="round"/>
  <line x1="{}" y1="{}" x2="{}" y2="{}" stroke="#A9A2F5" stroke-width="2.2" stroke-linecap="round"/>
</svg>
"##,
        pts(&W),
        CARET[0].0,
        CARET[0].1,
        CARET[1].0,
        CARET[1].1
    )
}

/// Paint the mark into `rect` (square).
pub fn paint(painter: &Painter, rect: Rect) {
    let s = rect.width().min(rect.height()) / 48.0;
    let o = rect.center() - egui::vec2(24.0, 24.0) * s;
    let m = |p: (f32, f32)| -> Pos2 { o + egui::vec2(p.0, p.1) * s };
    let indigo = Color32::from_rgb(INDIGO.0, INDIGO.1, INDIGO.2);
    // rounded page: body rect + fold
    let body = Rect::from_min_max(m((9.0, 14.0)), m((40.0, 44.0)));
    painter.rect_filled(body, egui::CornerRadius { nw: 0, ne: 0, sw: (2.0 * s) as u8, se: (2.0 * s) as u8 }, indigo);
    let top = Rect::from_min_max(m((9.0, 4.0)), m((30.0, 14.5)));
    painter.rect_filled(top, egui::CornerRadius { nw: (2.0 * s) as u8, ne: 0, sw: 0, se: 0 }, indigo);
    painter.add(Shape::convex_polygon(vec![m((29.9, 4.0)), m((40.0, 14.1)), m((29.9, 14.1))], indigo, Stroke::NONE));
    painter.add(Shape::convex_polygon(FOLD_TRI.iter().map(|p| m(*p)).collect(), Color32::from_rgb(FOLD.0, FOLD.1, FOLD.2), Stroke::NONE));
    let w: Vec<Pos2> = W.iter().map(|p| m(*p)).collect();
    let st = Stroke::new(3.4 * s, Color32::WHITE);
    painter.add(Shape::line(w.clone(), st));
    for p in &w {
        painter.circle_filled(*p, 1.7 * s, Color32::WHITE);
    }
    let fold = Color32::from_rgb(FOLD.0, FOLD.1, FOLD.2);
    painter.line_segment([m(CARET[0]), m(CARET[1])], Stroke::new(2.2 * s, fold));
    painter.circle_filled(m(CARET[0]), 1.1 * s, fold);
    painter.circle_filled(m(CARET[1]), 1.1 * s, fold);
}

/// RGBA icon for the window.
pub fn icon_rgba(size: u32) -> (Vec<u8>, u32, u32) {
    use tiny_skia::*;
    let mut pm = Pixmap::new(size, size).unwrap();
    let s = size as f32 / 48.0;
    let tf = Transform::from_scale(s, s);
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color_rgba8(INDIGO.0, INDIGO.1, INDIGO.2, 255);
    let mut pb = PathBuilder::new();
    pb.move_to(11.0, 4.0);
    pb.line_to(30.0, 4.0);
    pb.line_to(40.0, 14.0);
    pb.line_to(40.0, 42.0);
    pb.quad_to(40.0, 44.0, 38.0, 44.0);
    pb.line_to(11.0, 44.0);
    pb.quad_to(9.0, 44.0, 9.0, 42.0);
    pb.line_to(9.0, 6.0);
    pb.quad_to(9.0, 4.0, 11.0, 4.0);
    pb.close();
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &paint, FillRule::Winding, tf, None);
    }
    paint.set_color_rgba8(FOLD.0, FOLD.1, FOLD.2, 255);
    let mut pb = PathBuilder::new();
    pb.move_to(30.0, 4.0);
    pb.line_to(40.0, 14.0);
    pb.line_to(30.0, 14.0);
    pb.close();
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &paint, FillRule::Winding, tf, None);
    }
    paint.set_color_rgba8(255, 255, 255, 255);
    let mut pb = PathBuilder::new();
    pb.move_to(W[0].0, W[0].1);
    for p in &W[1..] {
        pb.line_to(p.0, p.1);
    }
    let stroke = tiny_skia::Stroke { width: 3.4, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    if let Some(p) = pb.finish() {
        pm.stroke_path(&p, &paint, &stroke, tf, None);
    }
    let mut pb = PathBuilder::new();
    pb.move_to(CARET[0].0, CARET[0].1);
    pb.line_to(CARET[1].0, CARET[1].1);
    paint.set_color_rgba8(FOLD.0, FOLD.1, FOLD.2, 255);
    let stroke = tiny_skia::Stroke { width: 2.2, line_cap: LineCap::Round, ..Default::default() };
    if let Some(p) = pb.finish() {
        pm.stroke_path(&p, &paint, &stroke, tf, None);
    }
    // demultiply
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for px in pm.pixels() {
        let c = px.demultiply();
        out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    (out, size, size)
}
