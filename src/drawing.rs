//! Insert > Drawing: a small vector canvas whose result is embedded as an image.

use serde::{Deserialize, Serialize};
use tiny_skia::{PathBuilder, Pixmap};

use crate::fonts::FontKey;
use crate::model::Rgb;
use crate::raster::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ShapeKind {
    Line,
    Arrow,
    Rect,
    RoundRect,
    Ellipse,
    Triangle,
    Diamond,
    Star,
    Text,
    Scribble,
}

impl ShapeKind {
    pub const SHAPES: [ShapeKind; 6] = [ShapeKind::Rect, ShapeKind::RoundRect, ShapeKind::Ellipse, ShapeKind::Triangle, ShapeKind::Diamond, ShapeKind::Star];
    pub fn name(self) -> &'static str {
        match self {
            ShapeKind::Line => "Line",
            ShapeKind::Arrow => "Arrow",
            ShapeKind::Rect => "Rectangle",
            ShapeKind::RoundRect => "Rounded rectangle",
            ShapeKind::Ellipse => "Oval",
            ShapeKind::Triangle => "Triangle",
            ShapeKind::Diamond => "Diamond",
            ShapeKind::Star => "Star",
            ShapeKind::Text => "Text box",
            ShapeKind::Scribble => "Scribble",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Shape {
    pub kind: ShapeKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub points: Vec<(f32, f32)>,
    pub stroke: Option<Rgb>,
    pub stroke_w: f32,
    pub fill: Option<Rgb>,
    pub text: String,
    pub text_color: Rgb,
    pub font_size: f32,
    pub bold: bool,
    pub dashed: bool,
}

impl Shape {
    pub fn new(kind: ShapeKind, x: f32, y: f32) -> Shape {
        let filled = !matches!(kind, ShapeKind::Line | ShapeKind::Arrow | ShapeKind::Scribble | ShapeKind::Text);
        Shape {
            kind,
            x,
            y,
            w: 0.0,
            h: 0.0,
            points: vec![],
            stroke: if kind == ShapeKind::Text { None } else { Some(Rgb(0x59, 0x5e, 0x65)) },
            stroke_w: 2.0,
            fill: if filled { Some(Rgb(0xd3, 0xe3, 0xfd)) } else { None },
            text: String::new(),
            text_color: Rgb::BLACK,
            font_size: 18.0,
            bold: false,
            dashed: false,
        }
    }
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        if self.kind == ShapeKind::Scribble && !self.points.is_empty() {
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for (x, y) in &self.points {
                x0 = x0.min(*x);
                y0 = y0.min(*y);
                x1 = x1.max(*x);
                y1 = y1.max(*y);
            }
            return (x0, y0, x1 - x0, y1 - y0);
        }
        let (x0, x1) = if self.w < 0.0 { (self.x + self.w, self.x) } else { (self.x, self.x + self.w) };
        let (y0, y1) = if self.h < 0.0 { (self.y + self.h, self.y) } else { (self.y, self.y + self.h) };
        (x0, y0, x1 - x0, y1 - y0)
    }
    pub fn hit(&self, px: f32, py: f32) -> bool {
        let (x, y, w, h) = self.bounds();
        px >= x - 6.0 && px <= x + w + 6.0 && py >= y - 6.0 && py <= y + h + 6.0
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DrawingSpec {
    pub width: f32,
    pub height: f32,
    pub background: Option<Rgb>,
    pub shapes: Vec<Shape>,
}

impl Default for DrawingSpec {
    fn default() -> Self {
        DrawingSpec { width: 640.0, height: 400.0, background: None, shapes: vec![] }
    }
}

impl DrawingSpec {
    /// Tight bounds of all shapes (for cropping the exported image).
    pub fn content_bounds(&self) -> (f32, f32, f32, f32) {
        if self.shapes.is_empty() {
            return (0.0, 0.0, 100.0, 60.0);
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for s in &self.shapes {
            let (x, y, w, h) = s.bounds();
            let pad = s.stroke_w + 2.0;
            x0 = x0.min(x - pad);
            y0 = y0.min(y - pad);
            x1 = x1.max(x + w + pad);
            y1 = y1.max(y + h + pad);
            if s.kind == ShapeKind::Text {
                // every line (as `draw_shape` lays them out: 1.25 line height)
                let font = FontKey { fam: 0, bold: s.bold, italic: false };
                let tw = s.text.lines().map(|l| text_width(l, font, s.font_size)).fold(0.0f32, f32::max);
                let n = s.text.lines().count().max(1) as f32;
                x1 = x1.max(x + tw + 8.0);
                y1 = y1.max(y + n * s.font_size * 1.25 + s.font_size * 0.5);
            }
        }
        (x0.max(0.0), y0.max(0.0), (x1 - x0.max(0.0)).max(4.0), (y1 - y0.max(0.0)).max(4.0))
    }

    pub fn render(&self, scale: f32, crop: bool) -> Pixmap {
        let (ox, oy, w, h) = if crop { self.content_bounds() } else { (0.0, 0.0, self.width, self.height) };
        let mut pm = Pixmap::new(((w * scale).ceil() as u32).max(1), ((h * scale).ceil() as u32).max(1)).unwrap();
        if let Some(bg) = self.background {
            let (pw, ph) = (pm.width() as f32, pm.height() as f32);
            fill_rect(&mut pm, 0.0, 0.0, pw, ph, bg, 1.0);
        }
        for s in &self.shapes {
            draw_shape(&mut pm, s, -ox, -oy, scale);
        }
        pm
    }
}

pub fn shape_path(s: &Shape, dx: f32, dy: f32, k: f32) -> PathBuilder {
    let (x, y, w, h) = s.bounds();
    let (x, y, w, h) = ((x + dx) * k, (y + dy) * k, w * k, h * k);
    let mut pb = PathBuilder::new();
    match s.kind {
        ShapeKind::Rect | ShapeKind::Text => {
            if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w.max(0.5), h.max(0.5)) {
                pb.push_rect(r);
            }
        }
        ShapeKind::RoundRect => {
            let r = (w.min(h) * 0.18).min(24.0 * k);
            pb.move_to(x + r, y);
            pb.line_to(x + w - r, y);
            pb.quad_to(x + w, y, x + w, y + r);
            pb.line_to(x + w, y + h - r);
            pb.quad_to(x + w, y + h, x + w - r, y + h);
            pb.line_to(x + r, y + h);
            pb.quad_to(x, y + h, x, y + h - r);
            pb.line_to(x, y + r);
            pb.quad_to(x, y, x + r, y);
            pb.close();
        }
        ShapeKind::Ellipse => {
            if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w.max(0.5), h.max(0.5)) {
                pb.push_oval(r);
            }
        }
        ShapeKind::Triangle => {
            pb.move_to(x + w / 2.0, y);
            pb.line_to(x + w, y + h);
            pb.line_to(x, y + h);
            pb.close();
        }
        ShapeKind::Diamond => {
            pb.move_to(x + w / 2.0, y);
            pb.line_to(x + w, y + h / 2.0);
            pb.line_to(x + w / 2.0, y + h);
            pb.line_to(x, y + h / 2.0);
            pb.close();
        }
        ShapeKind::Star => {
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            for i in 0..10 {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let rr = if i % 2 == 0 { 1.0 } else { 0.42 };
                let (px, py) = (cx + a.cos() * w / 2.0 * rr, cy + a.sin() * h / 2.0 * rr);
                if i == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
            pb.close();
        }
        ShapeKind::Line | ShapeKind::Arrow => {
            pb.move_to((s.x + dx) * k, (s.y + dy) * k);
            pb.line_to((s.x + s.w + dx) * k, (s.y + s.h + dy) * k);
        }
        ShapeKind::Scribble => {
            for (i, (px, py)) in s.points.iter().enumerate() {
                if i == 0 {
                    pb.move_to((px + dx) * k, (py + dy) * k);
                } else {
                    pb.line_to((px + dx) * k, (py + dy) * k);
                }
            }
        }
    }
    pb
}

pub fn draw_shape(pm: &mut Pixmap, s: &Shape, dx: f32, dy: f32, k: f32) {
    if let Some(f) = s.fill {
        fill_path(pm, shape_path(s, dx, dy, k), f, 1.0);
    }
    if let Some(c) = s.stroke {
        stroke_path(pm, shape_path(s, dx, dy, k), c, s.stroke_w * k, s.dashed);
        if s.kind == ShapeKind::Arrow {
            let (x1, y1) = ((s.x + s.w + dx) * k, (s.y + s.h + dy) * k);
            let ang = s.h.atan2(s.w);
            let len = (10.0 + s.stroke_w * 2.0) * k;
            let mut pb = PathBuilder::new();
            pb.move_to(x1, y1);
            pb.line_to(x1 - len * (ang - 0.45).cos(), y1 - len * (ang - 0.45).sin());
            pb.line_to(x1 - len * (ang + 0.45).cos(), y1 - len * (ang + 0.45).sin());
            pb.close();
            fill_path(pm, pb, c, 1.0);
        }
    }
    if !s.text.is_empty() {
        let (x, y, w, h) = s.bounds();
        let font = FontKey { fam: 0, bold: s.bold, italic: false };
        let size = s.font_size * k;
        let lines: Vec<&str> = s.text.lines().collect();
        let total = lines.len() as f32 * size * 1.25;
        let mut ty = (y + dy) * k + ((h * k - total) / 2.0).max(0.0) + size;
        for ln in lines {
            let tw = text_width(ln, font, size);
            let tx = if s.kind == ShapeKind::Text { (x + dx) * k + 4.0 * k } else { (x + dx) * k + (w * k - tw) / 2.0 };
            draw_text(pm, ln, font, size, tx, ty, s.text_color);
            ty += size * 1.25;
        }
    }
}
