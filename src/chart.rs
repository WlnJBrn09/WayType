//! Built-in charts (replaces the Sheets-linked charts of Google Docs).

use serde::{Deserialize, Serialize};
use tiny_skia::{PathBuilder, Pixmap};

use crate::fonts::{family_index, FontKey};
use crate::model::Rgb;
use crate::raster::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum ChartKind {
    Bar,
    #[default]
    Column,
    Line,
    Pie,
}

impl ChartKind {
    pub fn name(self) -> &'static str {
        match self {
            ChartKind::Bar => "Bar chart",
            ChartKind::Column => "Column chart",
            ChartKind::Line => "Line chart",
            ChartKind::Pie => "Pie chart",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum PieLabel {
    None,
    Label,
    Value,
    #[default]
    Percentage,
    ValueAndPercentage,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum LegendPos {
    None,
    Top,
    Bottom,
    #[default]
    Right,
    Left,
    Labeled,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Series {
    pub name: String,
    pub values: Vec<f64>,
    pub color: Rgb,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ChartSpec {
    pub kind: ChartKind,
    pub title: String,
    pub subtitle: String,
    pub title_color: Rgb,
    pub title_bold: bool,
    pub title_italic: bool,
    pub title_size: f32,
    pub categories: Vec<String>,
    pub series: Vec<Series>,
    pub slice_colors: Vec<Rgb>,
    pub slice_distance: Vec<f32>,
    pub background: Rgb,
    pub border: Option<Rgb>,
    pub font: String,
    pub text_color: Rgb,
    pub donut: f32,
    pub three_d: bool,
    pub pie_label: PieLabel,
    pub legend: LegendPos,
    pub stacked: bool,
    pub gridlines: bool,
    pub x_title: String,
    pub y_title: String,
    pub maximize: bool,
    pub label_bold: bool,
    pub label_italic: bool,
}

pub const PALETTE: [Rgb; 10] = [
    Rgb(0x42, 0x85, 0xF4),
    Rgb(0xEA, 0x43, 0x35),
    Rgb(0xFB, 0xBC, 0x04),
    Rgb(0x34, 0xA8, 0x53),
    Rgb(0xFF, 0x6D, 0x01),
    Rgb(0x46, 0xBD, 0xC6),
    Rgb(0x7B, 0xAA, 0xF7),
    Rgb(0xF0, 0x7B, 0x72),
    Rgb(0xFC, 0xD0, 0x4F),
    Rgb(0x71, 0xC2, 0x87),
];

impl ChartSpec {
    pub fn sample(kind: ChartKind) -> ChartSpec {
        let categories: Vec<String> = ["Project 1", "Project 2", "Project 3", "Project 4"].iter().map(|s| s.to_string()).collect();
        let series = if kind == ChartKind::Pie {
            vec![Series { name: "Expenses".into(), values: vec![24000.0, 36000.0, 12000.0, 38000.0], color: PALETTE[0] }]
        } else {
            vec![
                Series { name: "2024".into(), values: vec![12.0, 19.0, 8.0, 15.0], color: PALETTE[0] },
                Series { name: "2025".into(), values: vec![16.0, 23.0, 11.0, 21.0], color: PALETTE[1] },
            ]
        };
        ChartSpec {
            kind,
            title: if kind == ChartKind::Pie { "Points scored".into() } else { "Chart title".into() },
            subtitle: String::new(),
            title_color: Rgb(0x75, 0x75, 0x75),
            title_bold: false,
            title_italic: false,
            title_size: 16.0,
            categories,
            series,
            slice_colors: PALETTE.to_vec(),
            slice_distance: vec![0.0; 10],
            background: Rgb::WHITE,
            border: None,
            font: "Roboto".into(),
            text_color: Rgb(0x22, 0x22, 0x22),
            donut: 0.0,
            three_d: false,
            pie_label: PieLabel::Percentage,
            legend: if kind == ChartKind::Pie { LegendPos::Labeled } else { LegendPos::Bottom },
            stacked: false,
            gridlines: true,
            x_title: String::new(),
            y_title: String::new(),
            maximize: false,
            label_bold: false,
            label_italic: false,
        }
    }

    pub fn slice_color(&self, i: usize) -> Rgb {
        self.slice_colors.get(i).copied().unwrap_or(PALETTE[i % PALETTE.len()])
    }

    /// Render to a pixmap of the given pixel size (at least 16x16).
    pub fn render(&self, w: u32, h: u32) -> Pixmap {
        let (w, h) = (w.clamp(16, 16_384), h.clamp(16, 16_384));
        let mut pm = Pixmap::new(w, h).unwrap();
        let s = w as f32 / 600.0; // design units: 600 wide
        fill_rect(&mut pm, 0.0, 0.0, w as f32, h as f32, self.background, 1.0);
        if let Some(b) = self.border {
            if let Some(rect) = tiny_skia::Rect::from_xywh(0.5, 0.5, w as f32 - 1.0, h as f32 - 1.0) {
                let mut pb = PathBuilder::new();
                pb.push_rect(rect);
                stroke_path(&mut pm, pb, b, 1.0, false);
            }
        }
        let fam = family_index(&self.font);
        let font = FontKey { fam, bold: false, italic: false };
        let tfont = FontKey { fam, bold: self.title_bold, italic: self.title_italic };
        let lfont = FontKey { fam, bold: self.label_bold, italic: self.label_italic };
        let pad = if self.maximize { 8.0 * s } else { 20.0 * s };
        let mut top = pad;
        if !self.title.is_empty() {
            let ts = self.title_size * s * 1.1;
            draw_text(&mut pm, &self.title, tfont, ts, pad, top + ts, self.title_color);
            top += ts * 1.5;
        }
        if !self.subtitle.is_empty() {
            let ts = 12.0 * s;
            draw_text(&mut pm, &self.subtitle, font, ts, pad, top + ts, self.title_color);
            top += ts * 1.6;
        }
        let (mut l, mut r, mut b) = (pad, w as f32 - pad, h as f32 - pad);
        let fs = 11.0 * s;
        // legend
        let items: Vec<(String, Rgb)> = if self.kind == ChartKind::Pie {
            self.categories.iter().enumerate().map(|(i, c)| (c.clone(), self.slice_color(i))).collect()
        } else {
            self.series.iter().map(|se| (se.name.clone(), se.color)).collect()
        };
        match self.legend {
            LegendPos::Right | LegendPos::Left => {
                let lw = items.iter().map(|(n, _)| text_width(n, font, fs)).fold(0.0, f32::max) + 24.0 * s;
                let x0 = if self.legend == LegendPos::Right { r - lw } else { l };
                let mut y = top + 10.0 * s;
                for (n, c) in &items {
                    fill_rect(&mut pm, x0, y, 10.0 * s, 10.0 * s, *c, 1.0);
                    draw_text(&mut pm, n, font, fs, x0 + 16.0 * s, y + 9.5 * s, self.text_color);
                    y += 18.0 * s;
                }
                if self.legend == LegendPos::Right {
                    r -= lw + 10.0 * s;
                } else {
                    l += lw + 10.0 * s;
                }
            }
            LegendPos::Top | LegendPos::Bottom => {
                let total: f32 = items.iter().map(|(n, _)| text_width(n, font, fs) + 30.0 * s).sum();
                let mut x = (w as f32 - total) / 2.0;
                let y = if self.legend == LegendPos::Top { top + 2.0 * s } else { b - 12.0 * s };
                for (n, c) in &items {
                    fill_rect(&mut pm, x, y, 10.0 * s, 10.0 * s, *c, 1.0);
                    x += draw_text(&mut pm, n, font, fs, x + 14.0 * s, y + 9.5 * s, self.text_color) + 30.0 * s;
                }
                if self.legend == LegendPos::Top {
                    top += 22.0 * s;
                } else {
                    b -= 24.0 * s;
                }
            }
            _ => {}
        }
        match self.kind {
            ChartKind::Pie => self.render_pie(&mut pm, l, top, r, b, s, font, lfont),
            _ => self.render_xy(&mut pm, l, top, r, b, s, font),
        }
        pm
    }

    #[allow(clippy::too_many_arguments)]
    fn render_pie(&self, pm: &mut Pixmap, l: f32, t: f32, r: f32, b: f32, s: f32, font: FontKey, lfont: FontKey) {
        let values: Vec<f64> = self.series.first().map(|se| se.values.iter().map(|v| if v.is_finite() { v.clamp(-MAX_VALUE, MAX_VALUE) } else { 0.0 }).collect()).unwrap_or_default();
        let total: f64 = values.iter().map(|v| v.max(0.0)).sum();
        if total <= 0.0 {
            return;
        }
        let labeled = self.legend == LegendPos::Labeled;
        let margin = if labeled { 70.0 * s } else { 10.0 * s };
        let cx = (l + r) / 2.0;
        let depth = if self.three_d { 22.0 * s } else { 0.0 };
        let avail_h = b - t - 2.0 * margin.min(30.0 * s) - depth;
        let rad = ((r - l) / 2.0 - margin).min(avail_h / 2.0).max(10.0);
        let cy = t + (b - t - depth) / 2.0;
        let ry = if self.three_d { rad * 0.62 } else { rad };
        let mut a0 = -std::f32::consts::FRAC_PI_2;
        let mut slices = Vec::new();
        for (i, v) in values.iter().enumerate() {
            let frac = (v.max(0.0) / total) as f32;
            let a1 = a0 + frac * std::f32::consts::TAU;
            let dist = self.slice_distance.get(i).copied().unwrap_or(0.0) * rad;
            let mid = (a0 + a1) / 2.0;
            let (ox, oy) = (mid.cos() * dist, mid.sin() * dist * ry / rad);
            slices.push((i, a0, a1, ox, oy, frac, *v));
            a0 = a1;
        }
        let wedge = |cx: f32, cy: f32, a0: f32, a1: f32, rx: f32, ry: f32, hole: f32| {
            let mut pb = PathBuilder::new();
            let steps = (((a1 - a0).abs() / 0.03) as usize).max(2);
            if hole > 0.0 {
                pb.move_to(cx + a0.cos() * rx * hole, cy + a0.sin() * ry * hole);
            } else {
                pb.move_to(cx, cy);
            }
            for k in 0..=steps {
                let a = a0 + (a1 - a0) * k as f32 / steps as f32;
                pb.line_to(cx + a.cos() * rx, cy + a.sin() * ry);
            }
            if hole > 0.0 {
                for k in (0..=steps).rev() {
                    let a = a0 + (a1 - a0) * k as f32 / steps as f32;
                    pb.line_to(cx + a.cos() * rx * hole, cy + a.sin() * ry * hole);
                }
            }
            pb.close();
            pb
        };
        if self.three_d {
            // extruded sides
            for d in (1..=(depth as i32)).rev() {
                for &(i, a0, a1, ox, oy, _, _) in &slices {
                    let c = self.slice_color(i);
                    let dark = Rgb((c.0 as f32 * 0.72) as u8, (c.1 as f32 * 0.72) as u8, (c.2 as f32 * 0.72) as u8);
                    fill_path(pm, wedge(cx + ox, cy + oy + d as f32, a0, a1, rad, ry, self.donut), dark, 1.0);
                }
            }
        }
        for &(i, a0, a1, ox, oy, _, _) in &slices {
            fill_path(pm, wedge(cx + ox, cy + oy, a0, a1, rad, ry, self.donut), self.slice_color(i), 1.0);
            // separators
            let mut pb = PathBuilder::new();
            pb.move_to(cx + ox + a0.cos() * rad * self.donut, cy + oy + a0.sin() * ry * self.donut);
            pb.line_to(cx + ox + a0.cos() * rad, cy + oy + a0.sin() * ry);
            stroke_path(pm, pb, self.background, 1.5 * s, false);
        }
        let fs = 11.0 * s;
        for &(i, a0, a1, ox, oy, frac, v) in &slices {
            let mid = (a0 + a1) / 2.0;
            let txt = match self.pie_label {
                PieLabel::None => String::new(),
                PieLabel::Label => self.categories.get(i).cloned().unwrap_or_default(),
                PieLabel::Value => fmt_value(v),
                PieLabel::Percentage => format!("{:.1}%", frac * 100.0),
                PieLabel::ValueAndPercentage => format!("{} ({:.1}%)", fmt_value(v), frac * 100.0),
            };
            if !txt.is_empty() && frac > 0.03 {
                let k = if self.donut > 0.0 { (1.0 + self.donut) / 2.0 } else { 0.62 };
                let x = cx + ox + mid.cos() * rad * k;
                let y = cy + oy + mid.sin() * ry * k + fs * 0.35;
                draw_text_aligned(pm, &txt, lfont, fs, x, y, Rgb::WHITE, HAlign::Center);
            }
            if labeled {
                let x1 = cx + ox + mid.cos() * rad;
                let y1 = cy + oy + mid.sin() * ry;
                let x2 = cx + mid.cos() * (rad + 18.0 * s);
                let y2 = cy + mid.sin() * (ry + 18.0 * s);
                let right = mid.cos() >= 0.0;
                let x3 = if right { x2 + 16.0 * s } else { x2 - 16.0 * s };
                let gray = Rgb(0x9e, 0x9e, 0x9e);
                line(pm, x1, y1, x2, y2, gray, 1.0 * s);
                line(pm, x2, y2, x3, y2, gray, 1.0 * s);
                let name = self.categories.get(i).cloned().unwrap_or_default();
                let al = if right { HAlign::Left } else { HAlign::Right };
                let tx = if right { x3 + 4.0 * s } else { x3 - 4.0 * s };
                draw_text_aligned(pm, &name, font, fs, tx, y2 - 2.0 * s, self.text_color, al);
                draw_text_aligned(pm, &format!("{:.1}%", frac * 100.0), font, fs * 0.9, tx, y2 + fs, Rgb(0x75, 0x75, 0x75), al);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_xy(&self, pm: &mut Pixmap, l: f32, t: f32, r: f32, b: f32, s: f32, font: FontKey) {
        let n = self.categories.len().max(1);
        let ns = self.series.len().max(1);
        // values from files may be anything: keep them finite and far from overflow
        let val = |se: &Series, i: usize| -> f64 {
            let v = se.values.get(i).copied().unwrap_or(0.0);
            if v.is_finite() { v.clamp(-MAX_VALUE, MAX_VALUE) } else { 0.0 }
        };
        let mut maxv: f64 = 0.0;
        let mut minv: f64 = 0.0;
        for i in 0..n {
            if self.stacked {
                // positive values stack up from zero, negative ones down
                let pos: f64 = self.series.iter().map(|se| val(se, i).max(0.0)).sum();
                let neg: f64 = self.series.iter().map(|se| val(se, i).min(0.0)).sum();
                maxv = maxv.max(pos);
                minv = minv.min(neg);
            } else {
                for se in &self.series {
                    let v = val(se, i);
                    maxv = maxv.max(v);
                    minv = minv.min(v);
                }
            }
        }
        // one step size for both sides of zero, from the larger extent
        let extent = maxv.max(-minv);
        let step = nice_scale(if extent > 0.0 { extent } else { 1.0 }).0;
        let top = if maxv > 0.0 || minv >= 0.0 { ((maxv / step).ceil() * step).max(if minv >= 0.0 { step } else { 0.0 }) } else { 0.0 };
        let bottom_v = if minv < 0.0 { (minv / step).floor() * step } else { 0.0 };
        let fs = 10.5 * s;
        let gray = Rgb(0x75, 0x75, 0x75);
        let horizontal = self.kind == ChartKind::Bar;
        let label_w = if horizontal {
            self.categories.iter().map(|c| text_width(c, font, fs)).fold(0.0, f32::max) + 8.0 * s
        } else {
            text_width(&fmt_value(top), font, fs) + 8.0 * s
        };
        let mut pl = l + label_w;
        if !self.y_title.is_empty() {
            pl += 16.0 * s;
        }
        let pb_ = b - fs * 2.0 - if self.x_title.is_empty() { 0.0 } else { 16.0 * s };
        let (pt, pr) = (t + 8.0 * s, r - 6.0 * s);
        let span = (top - bottom_v).max(1e-9);
        // grid + value axis (a bounded number of ticks, whatever the values)
        let ticks = (((top - bottom_v) / step).round().max(0.0) as usize).min(100);
        for ti in 0..=ticks {
            let v = bottom_v + step * ti as f64;
            let f = ((v - bottom_v) / span) as f32;
            if horizontal {
                let x = pl + f * (pr - pl);
                if self.gridlines {
                    line(pm, x, pt, x, pb_, Rgb(0xe0, 0xe0, 0xe0), 1.0);
                }
                draw_text_aligned(pm, &fmt_value(v), font, fs, x, pb_ + fs * 1.4, gray, HAlign::Center);
            } else {
                let y = pb_ - f * (pb_ - pt);
                if self.gridlines {
                    line(pm, pl, y, pr, y, Rgb(0xe0, 0xe0, 0xe0), 1.0);
                }
                draw_text_aligned(pm, &fmt_value(v), font, fs, pl - 6.0 * s, y + fs * 0.35, gray, HAlign::Right);
            }
        }
        let zero_f = ((0.0 - bottom_v) / span) as f32;
        let band = if horizontal { (pb_ - pt) / n as f32 } else { (pr - pl) / n as f32 };
        let mut stack = vec![0.0f64; n];
        let mut stack_neg = vec![0.0f64; n];
        let mut line_pts: Vec<Vec<(f32, f32)>> = vec![vec![]; self.series.len()];
        for i in 0..n {
            let label = self.categories.get(i).cloned().unwrap_or_default();
            if horizontal {
                let y = pt + band * (i as f32 + 0.5);
                draw_text_aligned(pm, &label, font, fs, pl - 6.0 * s, y + fs * 0.35, gray, HAlign::Right);
            } else {
                let x = pl + band * (i as f32 + 0.5);
                draw_text_aligned(pm, &label, font, fs, x, pb_ + fs * 1.4, gray, HAlign::Center);
            }
            for (k, se) in self.series.iter().enumerate() {
                let val = val(se, i);
                let (f0, f1) = if self.stacked {
                    let st = if val < 0.0 { &mut stack_neg[i] } else { &mut stack[i] };
                    let a = ((*st - bottom_v) / span) as f32;
                    *st += val;
                    (a, ((*st - bottom_v) / span) as f32)
                } else {
                    (zero_f, ((val - bottom_v) / span) as f32)
                };
                match self.kind {
                    ChartKind::Line => {
                        let x = pl + band * (i as f32 + 0.5);
                        let y = pb_ - f1 * (pb_ - pt);
                        line_pts[k].push((x, y));
                    }
                    _ => {
                        let inner = band * 0.7;
                        let (bw, boff) = if self.stacked { (inner, 0.0) } else { (inner / ns as f32, inner / ns as f32 * k as f32) };
                        if horizontal {
                            let y = pt + band * i as f32 + band * 0.15 + boff;
                            let x0 = pl + f0.min(f1) * (pr - pl);
                            let x1 = pl + f0.max(f1) * (pr - pl);
                            fill_rect(pm, x0, y, x1 - x0, bw, se.color, 1.0);
                        } else {
                            let x = pl + band * i as f32 + band * 0.15 + boff;
                            let y0 = pb_ - f0.max(f1) * (pb_ - pt);
                            let y1 = pb_ - f0.min(f1) * (pb_ - pt);
                            fill_rect(pm, x, y0, bw, y1 - y0, se.color, 1.0);
                        }
                    }
                }
            }
        }
        for (k, pts) in line_pts.iter().enumerate() {
            let Some(se) = self.series.get(k) else { continue };
            let c = se.color;
            let mut pb = PathBuilder::new();
            for (j, (x, y)) in pts.iter().enumerate() {
                if j == 0 {
                    pb.move_to(*x, *y);
                } else {
                    pb.line_to(*x, *y);
                }
            }
            stroke_path(pm, pb, c, 2.5 * s, false);
            for (x, y) in pts {
                let mut pb = PathBuilder::new();
                pb.push_circle(*x, *y, 3.5 * s);
                fill_path(pm, pb, c, 1.0);
            }
        }
        // axis line
        if horizontal {
            let x = pl + zero_f * (pr - pl);
            line(pm, x, pt, x, pb_, Rgb(0x33, 0x33, 0x33), 1.0);
        } else {
            let y = pb_ - zero_f * (pb_ - pt);
            line(pm, pl, y, pr, y, Rgb(0x33, 0x33, 0x33), 1.0);
        }
        if !self.x_title.is_empty() {
            draw_text_aligned(pm, &self.x_title, font, fs * 1.1, (pl + pr) / 2.0, b - 2.0 * s, self.text_color, HAlign::Center);
        }
        if !self.y_title.is_empty() {
            // vertical title approximated horizontally at top-left
            draw_text(pm, &self.y_title, font, fs * 1.1, l, pt - 2.0 * s, self.text_color);
        }
    }
}

/// Largest magnitude a chart value may have.
pub const MAX_VALUE: f64 = 1e15;

fn nice_scale(maxv: f64) -> (f64, f64) {
    let raw = maxv / 5.0;
    let mag = 10f64.powf(raw.log10().floor());
    let norm = raw / mag;
    let step = if norm <= 1.0 {
        1.0
    } else if norm <= 2.0 {
        2.0
    } else if norm <= 2.5 {
        2.5
    } else if norm <= 5.0 {
        5.0
    } else {
        10.0
    } * mag;
    (step, (maxv / step).ceil() * step)
}

pub fn fmt_value(v: f64) -> String {
    if v.abs() >= 1000.0 && v.fract() == 0.0 {
        let s = format!("{}", v.abs() as i64);
        let mut out = String::new();
        for (i, ch) in s.chars().enumerate() {
            if i > 0 && (s.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        if v < 0.0 { format!("-{out}") } else { out }
    } else if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod chart_tests {
    use super::*;

    fn spec(values: Vec<f64>, series: bool) -> ChartSpec {
        let mut c = ChartSpec::sample(ChartKind::Column);
        c.categories = (0..values.len()).map(|i| format!("c{i}")).collect();
        if series {
            c.series = vec![Series { name: "a".into(), values, color: PALETTE[0] }];
        } else {
            c.series.clear();
        }
        c
    }

    #[test]
    fn extreme_and_empty_values_render() {
        // each of these used to hang or panic
        spec(vec![-5.0, -3.0], true).render(300, 200);
        spec(vec![f64::MAX, 1.0], true).render(300, 200);
        spec(vec![f64::NAN, f64::INFINITY], true).render(300, 200);
        spec(vec![], false).render(300, 200);
        let mut s = spec(vec![1.0, -2.0], true);
        s.stacked = true;
        s.border = Some(Rgb(0, 0, 0));
        s.render(0, 0);
        s.kind = ChartKind::Line;
        s.series.clear();
        s.render(100, 100);
    }
}
