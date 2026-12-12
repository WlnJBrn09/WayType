//! The WayType mark: an indigo page whose fold is a darker shade of the same indigo,
//! with three left-aligned white text lines of 5, 3 and 5 units.
//! One geometry (in a 48x48 box) is used for the SVG file, in-app painting and the window icon.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};

pub const INDIGO: (u8, u8, u8) = (0x5A, 0x4F, 0xE0);
pub const FOLD: (u8, u8, u8) = (0x43, 0x38, 0xCA);

/// Page outline corners (folded top-right corner), radius R on the other three.
const L: f32 = 9.0;
const T: f32 = 5.0;
const RT: f32 = 39.0;
const B: f32 = 43.0;
const R: f32 = 3.0;
const FOLD_X: f32 = 29.0;
const FOLD_Y: f32 = 15.0;
const FOLD_TRI: [(f32, f32); 3] = [(FOLD_X, T), (RT, FOLD_Y), (FOLD_X, FOLD_Y)];
/// Text lines: visible lengths in units (round caps included), flush left at `LINE_LEFT`.
const UNIT: f32 = 3.4;
const LINE_UNITS: [f32; 3] = [5.0, 3.0, 5.0];
const LINE_Y: [f32; 3] = [21.0, 28.0, 35.0];
const LINE_LEFT: f32 = 15.5;
const MARK_W: f32 = 3.2;

/// Stroke centre-line endpoints of each text line.
fn lines() -> [[(f32, f32); 2]; 3] {
    let h = MARK_W / 2.0;
    std::array::from_fn(|i| [(LINE_LEFT + h, LINE_Y[i]), (LINE_LEFT + LINE_UNITS[i] * UNIT - h, LINE_Y[i])])
}

pub fn svg() -> String {
    let lines = lines()
        .iter()
        .map(|[a, b]| format!(r##"  <line x1="{}" y1="{}" x2="{}" y2="{}" stroke="#FFFFFF" stroke-width="{MARK_W}" stroke-linecap="round"/>"##, a.0, a.1, b.0, b.1))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" width="48" height="48">
  <title>WayType</title>
  <path d="M{l2} {t}H{fx}L{rt} {fy}V{b2}a{r} {r} 0 0 1-{r} {r}H{l2}a{r} {r} 0 0 1-{r}-{r}V{t2}a{r} {r} 0 0 1 {r}-{r}Z" fill="#5A4FE0"/>
  <path d="M{fx} {t}L{rt} {fy}H{fx}Z" fill="#4338CA"/>
{lines}
</svg>
"##,
        l2 = L + R,
        t = T,
        t2 = T + R,
        fx = FOLD_X,
        fy = FOLD_Y,
        rt = RT,
        b2 = B - R,
        r = R,
    )
}

/// Paint the mark into `rect` (square).
pub fn paint(painter: &Painter, rect: Rect) {
    let s = rect.width().min(rect.height()) / 48.0;
    let o = rect.center() - egui::vec2(24.0, 24.0) * s;
    let m = |p: (f32, f32)| -> Pos2 { o + egui::vec2(p.0, p.1) * s };
    let indigo = Color32::from_rgb(INDIGO.0, INDIGO.1, INDIGO.2);
    let fold = Color32::from_rgb(FOLD.0, FOLD.1, FOLD.2);
    let r = (R * s).round() as u8;
    let body = Rect::from_min_max(m((L, FOLD_Y)), m((RT, B)));
    painter.rect_filled(body, egui::CornerRadius { nw: 0, ne: 0, sw: r, se: r }, indigo);
    let top = Rect::from_min_max(m((L, T)), m((FOLD_X + 0.1, FOLD_Y + 0.5)));
    painter.rect_filled(top, egui::CornerRadius { nw: r, ne: 0, sw: 0, se: 0 }, indigo);
    painter.add(Shape::convex_polygon(FOLD_TRI.iter().map(|p| m(*p)).collect(), fold, Stroke::NONE));
    for [a, b] in lines() {
        let (a, b) = (m(a), m(b));
        painter.line_segment([a, b], Stroke::new(MARK_W * s, Color32::WHITE));
        // round caps
        painter.circle_filled(a, MARK_W * 0.5 * s, Color32::WHITE);
        painter.circle_filled(b, MARK_W * 0.5 * s, Color32::WHITE);
    }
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
    pb.move_to(L + R, T);
    pb.line_to(FOLD_X, T);
    pb.line_to(RT, FOLD_Y);
    pb.line_to(RT, B - R);
    pb.quad_to(RT, B, RT - R, B);
    pb.line_to(L + R, B);
    pb.quad_to(L, B, L, B - R);
    pb.line_to(L, T + R);
    pb.quad_to(L, T, L + R, T);
    pb.close();
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &paint, FillRule::Winding, tf, None);
    }
    paint.set_color_rgba8(FOLD.0, FOLD.1, FOLD.2, 255);
    let mut pb = PathBuilder::new();
    pb.move_to(FOLD_TRI[0].0, FOLD_TRI[0].1);
    pb.line_to(FOLD_TRI[1].0, FOLD_TRI[1].1);
    pb.line_to(FOLD_TRI[2].0, FOLD_TRI[2].1);
    pb.close();
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &paint, FillRule::Winding, tf, None);
    }
    paint.set_color_rgba8(255, 255, 255, 255);
    let mut pb = PathBuilder::new();
    for [a, b] in lines() {
        pb.move_to(a.0, a.1);
        pb.line_to(b.0, b.1);
    }
    let stroke = tiny_skia::Stroke { width: MARK_W, line_cap: LineCap::Round, ..Default::default() };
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
