//! Software rasterizing helpers (charts, drawings, template artwork, thumbnails).

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::fonts::FontKey;
use crate::model::Rgb;

pub fn paint(c: Rgb, a: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(c.0, c.1, c.2, (a.clamp(0.0, 1.0) * 255.0) as u8));
    p.anti_alias = true;
    p
}

pub fn fill_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, c: Rgb, a: f32) {
    if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w.max(0.01), h.max(0.01)) {
        pm.fill_rect(r, &paint(c, a), Transform::identity(), None);
    }
}

pub fn fill_path(pm: &mut Pixmap, pb: PathBuilder, c: Rgb, a: f32) {
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &paint(c, a), FillRule::Winding, Transform::identity(), None);
    }
}

pub fn stroke_path(pm: &mut Pixmap, pb: PathBuilder, c: Rgb, width: f32, dash: bool) {
    if let Some(p) = pb.finish() {
        let mut s = Stroke { width, ..Default::default() };
        s.line_cap = tiny_skia::LineCap::Round;
        s.line_join = tiny_skia::LineJoin::Round;
        if dash {
            s.dash = tiny_skia::StrokeDash::new(vec![width * 3.0, width * 2.0], 0.0);
        }
        pm.stroke_path(&p, &paint(c, 1.0), &s, Transform::identity(), None);
    }
}

pub fn line(pm: &mut Pixmap, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgb, w: f32) {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    stroke_path(pm, pb, c, w, false);
}

fn font_ref(key: FontKey) -> FontRef<'static> {
    FontRef::try_from_slice(key.file()).unwrap_or_else(|_| FontRef::try_from_slice(crate::fonts::FONT_FILES[0].1).unwrap())
}

pub fn text_width(text: &str, key: FontKey, size: f32) -> f32 {
    let f = font_ref(key);
    let sf = f.as_scaled(PxScale::from(size));
    let mut w = 0.0;
    let mut prev = None;
    for ch in text.chars() {
        let g = sf.glyph_id(ch);
        if let Some(p) = prev {
            w += sf.kern(p, g);
        }
        w += sf.h_advance(g);
        prev = Some(g);
    }
    w
}

/// Draw text with its left baseline at (x, y). Returns the advance width.
pub fn draw_text(pm: &mut Pixmap, text: &str, key: FontKey, size: f32, x: f32, y: f32, c: Rgb) -> f32 {
    let f = font_ref(key);
    let scale = PxScale::from(size);
    let sf = f.as_scaled(scale);
    let mut pen = x;
    let mut prev = None;
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    for ch in text.chars() {
        let gid = sf.glyph_id(ch);
        if let Some(p) = prev {
            pen += sf.kern(p, gid);
        }
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(pen, y));
        if let Some(og) = f.outline_glyph(glyph) {
            let b = og.px_bounds();
            og.draw(|gx, gy, cov| {
                let px = b.min.x as i32 + gx as i32;
                let py = b.min.y as i32 + gy as i32;
                if px < 0 || py < 0 || px >= w || py >= h {
                    return;
                }
                let i = ((py * w + px) * 4) as usize;
                let a = cov.clamp(0.0, 1.0);
                // premultiplied blend
                let src = [c.0 as f32 * a, c.1 as f32 * a, c.2 as f32 * a, 255.0 * a];
                for k in 0..4 {
                    let d = data[i + k] as f32;
                    data[i + k] = (src[k] + d * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
                }
            });
        }
        pen += sf.h_advance(gid);
        prev = Some(gid);
    }
    pen - x
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

pub fn draw_text_aligned(pm: &mut Pixmap, text: &str, key: FontKey, size: f32, x: f32, y: f32, c: Rgb, al: HAlign) {
    let w = text_width(text, key, size);
    let x = match al {
        HAlign::Left => x,
        HAlign::Center => x - w / 2.0,
        HAlign::Right => x - w,
    };
    draw_text(pm, text, key, size, x, y, c);
}

/// Encode a pixmap (premultiplied) to PNG bytes.
pub fn to_png(pm: &Pixmap) -> Vec<u8> {
    pm.encode_png().unwrap_or_default()
}

/// Convert premultiplied pixmap to straight RGBA.
pub fn to_rgba(pm: &Pixmap) -> Vec<u8> {
    let mut v = Vec::with_capacity(pm.data().len());
    for p in pm.pixels() {
        let c = p.demultiply();
        v.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    v
}
