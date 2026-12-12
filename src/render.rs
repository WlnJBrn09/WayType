//! Painting the paginated document and mapping screen points back to positions.

use std::collections::HashMap;

use egui::{pos2, vec2, Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureHandle};

use crate::editor::{Editor, Mode};
use crate::layout::*;
use crate::model::*;
use crate::theme::*;

pub const PAGE_GAP: f32 = 12.0;
pub const TOP_PAD: f32 = 12.0;

/// Screen mapping of the paginated canvas.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub origin: Pos2,
    pub scale: f32,
    pub tops: Vec<f32>,
    pub lefts: Vec<f32>,
    pub total: egui::Vec2,
}

impl View {
    pub fn compute(layout: &DocLayout, zoom: f32, viewport_w: f32) -> View {
        let scale = zoom * 96.0 / 72.0;
        let maxw = layout.pages.iter().map(|p| p.w).fold(0.0f32, f32::max) * scale;
        let total_w = (maxw + 2.0 * 24.0).max(viewport_w);
        let mut y = TOP_PAD;
        let mut tops = Vec::new();
        let mut lefts = Vec::new();
        for p in &layout.pages {
            tops.push(y);
            lefts.push(((total_w - p.w * scale) / 2.0).round());
            y += p.h * scale + PAGE_GAP;
        }
        View { origin: Pos2::ZERO, scale, tops, lefts, total: vec2(total_w, y + 24.0) }
    }
    pub fn page_rect(&self, layout: &DocLayout, i: usize) -> Rect {
        let p = &layout.pages[i];
        Rect::from_min_size(self.origin + vec2(self.lefts[i], self.tops[i]), vec2(p.w, p.h) * self.scale)
    }
    pub fn to_screen(&self, page: usize, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(self.lefts.get(page).copied().unwrap_or(0.0) + x * self.scale, self.tops.get(page).copied().unwrap_or(0.0) + y * self.scale)
    }
    /// (page, x_pt, y_pt) for a screen point (nearest page).
    pub fn from_screen(&self, layout: &DocLayout, p: Pos2) -> Option<(usize, f32, f32)> {
        if layout.pages.is_empty() {
            return None;
        }
        let rel = p - self.origin;
        let mut best = 0;
        for (i, t) in self.tops.iter().enumerate() {
            if rel.y >= *t - PAGE_GAP / 2.0 {
                best = i;
            }
        }
        Some((best, (rel.x - self.lefts[best]) / self.scale, (rel.y - self.tops[best]) / self.scale))
    }
}

#[derive(Default)]
pub struct TexCache {
    map: HashMap<String, (TextureHandle, u64)>,
    pub frame: u64,
}

impl TexCache {
    pub fn get(&mut self, ctx: &egui::Context, doc: &Document, obj: &ImageObj) -> Option<TextureHandle> {
        let sig = format!("{}|{:.3}|{:.3}|{:.3}|{:?}", obj.key, obj.opacity, obj.brightness, obj.contrast, obj.recolor);
        if let Some((t, f)) = self.map.get_mut(&sig) {
            *f = self.frame;
            return Some(t.clone());
        }
        let data = doc.images.get(&obj.key)?;
        let img = image::load_from_memory(&data.bytes).ok()?;
        // keep textures at a sane size
        let img = if img.width() > 2400 || img.height() > 2400 { img.resize(2400, 2400, image::imageops::FilterType::Triangle) } else { img };
        let mut rgba = img.to_rgba8();
        if obj.has_adjustments() {
            adjust(&mut rgba, obj);
        }
        let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
        let t = ctx.load_texture(sig.clone(), ci, egui::TextureOptions::LINEAR);
        self.map.insert(sig, (t.clone(), self.frame));
        Some(t)
    }
    pub fn get_raw(&mut self, ctx: &egui::Context, key: &str, bytes: &[u8]) -> Option<TextureHandle> {
        if let Some((t, f)) = self.map.get_mut(key) {
            *f = self.frame;
            return Some(t.clone());
        }
        let img = image::load_from_memory(bytes).ok()?;
        let rgba = img.to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
        let t = ctx.load_texture(key.to_string(), ci, egui::TextureOptions::LINEAR);
        self.map.insert(key.to_string(), (t.clone(), self.frame));
        Some(t)
    }
    pub fn gc(&mut self) {
        let f = self.frame;
        self.map.retain(|_, (_, last)| f.saturating_sub(*last) < 600);
        self.frame += 1;
    }
}

pub fn adjust(rgba: &mut image::RgbaImage, obj: &ImageObj) {
    let b = obj.brightness.clamp(-1.0, 1.0) * 255.0;
    let c = obj.contrast.clamp(-1.0, 1.0);
    let cf = (1.0 + c) / (1.0 - c.min(0.99));
    for px in rgba.pixels_mut() {
        let mut v = [px[0] as f32, px[1] as f32, px[2] as f32];
        match obj.recolor {
            Recolor::None => {}
            Recolor::Grayscale => {
                let g = 0.299 * v[0] + 0.587 * v[1] + 0.114 * v[2];
                v = [g, g, g];
            }
            Recolor::Sepia => {
                let (r, g, bl) = (v[0], v[1], v[2]);
                v = [(0.393 * r + 0.769 * g + 0.189 * bl).min(255.0), (0.349 * r + 0.686 * g + 0.168 * bl).min(255.0), (0.272 * r + 0.534 * g + 0.131 * bl).min(255.0)];
            }
            Recolor::Light(t) => {
                let g = (0.299 * v[0] + 0.587 * v[1] + 0.114 * v[2]) / 255.0;
                let k = 0.55 + 0.45 * g;
                v = [255.0 - (255.0 - t.0 as f32) * (1.0 - k) * 2.0, 255.0 - (255.0 - t.1 as f32) * (1.0 - k) * 2.0, 255.0 - (255.0 - t.2 as f32) * (1.0 - k) * 2.0];
            }
            Recolor::Dark(t) => {
                let g = (0.299 * v[0] + 0.587 * v[1] + 0.114 * v[2]) / 255.0;
                v = [t.0 as f32 * g, t.1 as f32 * g, t.2 as f32 * g];
            }
        }
        for x in v.iter_mut() {
            *x = ((*x - 128.0) * cf + 128.0 + b).clamp(0.0, 255.0);
        }
        px[0] = v[0] as u8;
        px[1] = v[1] as u8;
        px[2] = v[2] as u8;
        px[3] = (px[3] as f32 * obj.opacity.clamp(0.0, 1.0)) as u8;
    }
}

/// Paint a texture into `rect` rotated by `deg` degrees around its center, with crop uv.
pub fn paint_image(painter: &Painter, tex: &TextureHandle, rect: Rect, obj: &ImageObj) {
    let [l, t, r, b] = obj.crop_fracs();
    let uv = Rect::from_min_max(pos2(l, t), pos2(1.0 - r, 1.0 - b));
    if obj.rotation.abs() < 0.01 {
        painter.image(tex.id(), rect, uv, Color32::WHITE);
        return;
    }
    let mut mesh = Mesh::with_texture(tex.id());
    let c = rect.center();
    let (s, co) = obj.rotation.to_radians().sin_cos();
    let rot = |p: Pos2| {
        let d = p - c;
        pos2(c.x + d.x * co - d.y * s, c.y + d.x * s + d.y * co)
    };
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    let uvs = [uv.left_top(), uv.right_top(), uv.right_bottom(), uv.left_bottom()];
    for i in 0..4 {
        mesh.vertices.push(egui::epaint::Vertex { pos: rot(corners[i]), uv: uvs[i], color: Color32::WHITE });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

pub struct PaintOpts<'a> {
    pub focused: bool,
    pub caret_on: bool,
    pub nonprinting: bool,
    pub spell: &'a mut dyn FnMut(&str) -> bool,
    pub hf_mode: bool,
    pub drag_image: Option<(Rect, f32)>,
    /// grammar suggestions to underline
    pub grammar: Option<&'a crate::ai::Marks>,
    /// predictive text to show after the caret
    pub ghost: Option<&'a str>,
}

/// A document colour as painted on screen (lightness flipped in dark mode).
pub fn c32(c: Rgb) -> Color32 {
    crate::theme::doc_color(Color32::from_rgb(c.0, c.1, c.2))
}

fn line_sel_range(l: &LineBox, s: &Pos, e: &Pos) -> Option<(usize, usize, bool)> {
    let ls = Pos { story: l.story, p: l.pidx, off: l.start };
    let le = Pos { story: l.story, p: l.pidx, off: l.end };
    if l.story != s.story || le < *s || ls > *e {
        return None;
    }
    if ls == le && (ls < *s || ls >= *e) && !(ls >= *s && ls < *e) {
        // empty line fully inside selection still shows a small mark
        if !(ls > *s && ls < *e) {
            return None;
        }
    }
    let a = if l.pidx == s.p { s.off.max(l.start) } else { l.start };
    let b = if l.pidx == e.p { e.off.min(l.end) } else { l.end };
    let continues = l.last_in_para && (l.pidx != e.p) && (l.pidx >= s.p);
    if b < a {
        return None;
    }
    Some((a, b, continues))
}

pub fn paint_doc(ui: &egui::Ui, painter: &Painter, ed: &Editor, view: &View, clip: Rect, tex: &mut TexCache, o: &mut PaintOpts) {
    let layout = &ed.layout;
    let s = view.scale;
    let ctx = ui.ctx();
    let page_bg = c32(ed.doc.page_color);
    let (sel_s, sel_e) = ed.sel.ordered();
    let sel_color = if o.focused { SELECTION() } else { SELECTION_INACTIVE };
    // Precompute caret line
    // the word being typed isn't spell-checked until it's finished
    let typing = ed.typed_at.filter(|p| ed.sel.is_caret() && *p == ed.sel.head);
    let caret_line = if ed.sel.is_caret() && ed.sel_image.is_none() { layout.line_of(&ed.sel.head, ed.page_hint) } else { None };

    for (pi, pg) in layout.pages.iter().enumerate() {
        if pi >= view.tops.len() {
            break;
        }
        let pr = view.page_rect(layout, pi);
        if !pr.intersects(clip) {
            continue;
        }
        // page + shadow
        if !ed.doc.pageless {
            painter.rect_filled(pr.translate(vec2(0.0, 1.0)).expand(1.0), 0.0, Color32::from_black_alpha(14));
            painter.rect_filled(pr.expand(0.5), 0.0, PAGE_BORDER());
        }
        painter.rect_filled(pr, 0.0, page_bg);
        let p = painter.with_clip_rect(pr.intersect(clip));
        let to = |x: f32, y: f32| view.to_screen(pi, x, y);

        // watermark
        if let Some(wm) = &ed.doc.watermark {
            paint_watermark(&p, ctx, ed, wm, pr, s, tex);
        }
        // behind-text images
        for im in layout.images.iter().filter(|i| i.page == pi && i.behind) {
            let r = Rect::from_min_size(to(im.x, im.y), vec2(im.w, im.h) * s);
            if let Some(t) = tex.get(ctx, &ed.doc, &im.obj) {
                paint_image(&p, &t, r, &im.obj);
            }
        }
        // fills (cells, shading)
        for d in &layout.decos {
            if let Deco::Fill { page, x, y, w, h, color } = d {
                if *page == pi {
                    p.rect_filled(Rect::from_min_size(to(*x, *y), vec2(*w, *h) * s), 0.0, c32(*color));
                }
            }
        }
        // highlights: comments / find / selection
        let find_ranges: Vec<(Pos, Pos, bool)> = if ed.show_find || !ed.find.query.is_empty() && ed.show_find {
            ed.find.matches.iter().enumerate().map(|(i, (a, b))| (*a, *b, i == ed.find.current)).collect()
        } else {
            vec![]
        };
        for (_, l) in layout.lines_on_page(pi) {
            let dim_body = o.hf_mode && matches!(l.story, Story::Body | Story::Footnote(_));
            let _ = dim_body;
            for f in &l.frags {
                if let Some(hl) = f.highlight {
                    let r = Rect::from_min_max(to(f.x, l.baseline - f.asc), to(f.x + f.w, l.baseline + f.desc));
                    p.rect_filled(r, 0.0, c32(hl));
                }
                let open_comments: Vec<u32> = f.comments.iter().copied().filter(|c| ed.doc.comment(*c).map(|x| !x.resolved).unwrap_or(false)).collect();
                if !open_comments.is_empty() {
                    let active = ed.active_comment.map(|a| open_comments.contains(&a)).unwrap_or(false);
                    let r = Rect::from_min_max(to(f.x, l.y), to(f.x + f.w, l.y + l.h));
                    p.rect_filled(r, 0.0, if active { COMMENT_HL_ACTIVE() } else { COMMENT_HL() });
                }
            }
            for (a, b, cur) in &find_ranges {
                if a.story == l.story && a.p == l.pidx && b.off > l.start && a.off < l.end.max(l.start + 1) {
                    let x0 = l.x_of(a.off.max(l.start));
                    let x1 = l.x_of(b.off.min(l.end));
                    p.rect_filled(Rect::from_min_max(to(x0, l.y), to(x1, l.y + l.h)), 0.0, if *cur { FIND_HL_CUR } else { FIND_HL() });
                }
            }
            if !ed.sel.is_caret() {
                if let Some((a, b, cont)) = line_sel_range(l, &sel_s, &sel_e) {
                    let x0 = l.x_of(a);
                    let mut x1 = l.x_of(b);
                    if cont {
                        x1 += 4.0;
                    }
                    if x1 > x0 {
                        p.rect_filled(Rect::from_min_max(to(x0, l.y), to(x1, l.y + l.h)), 0.0, sel_color);
                    }
                }
            }
        }
        // selected table cells (whole-cell selection across cells)
        if !ed.sel.is_caret() && sel_s.p.cell.is_some() && sel_e.p.cell.is_some() && sel_s.p.block == sel_e.p.block && sel_s.p.cell.map(|c| (c.0, c.1)) != sel_e.p.cell.map(|c| (c.0, c.1)) {
            if let Some(pt) = layout.tables.iter().find(|t| t.page == pi && t.block == sel_s.p.block as usize && t.story == sel_s.story) {
                let (r0, c0, _) = sel_s.p.cell.unwrap();
                let (r1, c1, _) = sel_e.p.cell.unwrap();
                let (ra, rb) = (r0.min(r1) as usize, r0.max(r1) as usize);
                let (ca, cb) = (c0.min(c1) as usize, c0.max(c1) as usize);
                for (r, y, h) in &pt.rows {
                    if *r >= ra && *r <= rb {
                        let x0 = pt.col_x[ca.min(pt.col_x.len() - 1)];
                        let x1 = pt.col_x[(cb + 1).min(pt.col_x.len() - 1)];
                        p.rect_filled(Rect::from_min_max(to(x0, *y), to(x1, y + h)), 0.0, sel_color);
                    }
                }
            }
        }

        // text
        for (_, l) in layout.lines_on_page(pi) {
            if !clip.intersects(Rect::from_min_max(to(l.x - 40.0, l.y), to(l.x + l.w + 40.0, l.y + l.h + 4.0))) {
                continue;
            }
            let dim = (o.hf_mode && matches!(l.story, Story::Body | Story::Footnote(_))) || (!o.hf_mode && matches!(l.story, Story::Header { .. } | Story::Footer { .. }) && false);
            let alpha = if dim { 0.45 } else { 1.0 };
            let para = ed.tab().para(l.story, l.pidx);
            let checked = para.and_then(|p| p.list.as_ref()).map(|li| li.checked).unwrap_or(false) && para.and_then(|p| p.list.as_ref()).and_then(|li| ed.doc.lists.get(&li.list)).map(|d| d.kind == ListKind::Check && d.preset != 1).unwrap_or(false);
            if let Some(lab) = &l.label {
                paint_frag(&p, ctx, ed, lab, l, &to, s, alpha, false, tex);
            }
            for f in &l.frags {
                paint_frag(&p, ctx, ed, f, l, &to, s, alpha, checked, tex);
                // spelling
                if matches!(f.kind, FragKind::Text) && f.link.is_none() && !dim {
                    let skip = typing.filter(|t| t.story == l.story && t.p == l.pidx).map(|t| t.off);
                    paint_spelling(&p, f, l, &to, s, o.spell, skip);
                }
                if o.nonprinting {
                    if let FragKind::Space = f.kind {
                        for i in 0..f.n {
                            let cx = f.x + (f.xs[i] + f.xs[i + 1]) / 2.0;
                            p.circle_filled(to(cx, l.baseline - f.asc * 0.3), 1.2 * s.max(0.8), Color32::from_gray(150));
                        }
                    }
                }
            }
            // grammar
            if let Some(ms) = o.grammar.and_then(|g| g.get(&(l.story, l.pidx))) {
                if !dim {
                    for m in ms {
                        let (a, b) = (m.a.max(l.start), m.b.min(l.end));
                        if a >= b {
                            continue;
                        }
                        let size = l.frags.iter().find(|f| a >= f.start && a < f.start + f.n).map(|f| f.size).unwrap_or(11.0);
                        squiggle(&p, &to, l.x_of(a), l.x_of(b), l.baseline + size * 0.18, s, GRAMMAR_BLUE);
                    }
                }
            }
            if o.nonprinting && l.last_in_para && l.kind == LineKind::Para {
                let x = l.frags.last().map(|f| f.x + f.w).unwrap_or(l.text_x);
                let size = l.frags.last().map(|f| f.size).unwrap_or(11.0);
                p.text(to(x + 1.0, l.baseline), Align2::LEFT_BOTTOM, "\u{00B6}", FontId::new(size * s * 0.95, egui::FontFamily::Name("Arimo-0".into())), Color32::from_gray(150));
            }
            if let LineKind::SectionMark(_) = l.kind {
                if o.nonprinting {
                    let a = to(l.x, l.y + 2.0);
                    let b = to(l.x + l.w, l.y + 2.0);
                    p.add(Shape::dashed_line(&[a, b], Stroke::new(1.0, Color32::from_gray(140)), 4.0, 3.0));
                    p.text(pos2((a.x + b.x) / 2.0, a.y), Align2::CENTER_CENTER, " Section break ", ui_font(10.0), Color32::from_gray(110));
                }
            }
        }
        // borders and rules
        for d in &layout.decos {
            if let Deco::Line { page, x0, y0, x1, y1, width, color, dashed } = d {
                if *page == pi {
                    let st = Stroke::new((*width * s).max(1.0), c32(*color));
                    if *dashed {
                        p.add(Shape::dashed_line(&[to(*x0, *y0), to(*x1, *y1)], st, 4.0, 3.0));
                    } else {
                        p.line_segment([to(*x0, *y0), to(*x1, *y1)], st);
                    }
                }
            }
        }
        // front images (in-front and wrap)
        for im in layout.images.iter().filter(|i| i.page == pi && !i.behind) {
            let r = Rect::from_min_size(to(im.x, im.y), vec2(im.w, im.h) * s);
            if let Some(t) = tex.get(ctx, &ed.doc, &im.obj) {
                paint_image(&p, &t, r, &im.obj);
            }
        }
        // header/footer editing chrome
        if o.hf_mode && !ed.doc.pageless {
            let hb = pg.header_bottom.max(pg.content_top - 12.0);
            let ft = pg.footer_top.min(pg.content_bottom + 12.0);
            let st = Stroke::new(1.0, Color32::from_gray(160));
            p.add(Shape::dashed_line(&[to(0.0, hb), to(pg.w, hb)], st, 3.0, 3.0));
            p.add(Shape::dashed_line(&[to(0.0, ft), to(pg.w, ft)], st, 3.0, 3.0));
            p.rect_filled(Rect::from_min_max(to(0.0, hb + 0.5), to(pg.w, ft - 0.5)), 0.0, crate::theme::themed(Color32::from_white_alpha(70), Color32::from_black_alpha(70)));
        }
        // caret
        if let Some(li) = caret_line {
            let l = &layout.lines[li];
            if l.page == pi && o.caret_on && ed.mode != Mode::Viewing {
                let x = l.x_of(ed.sel.head.off);
                let (asc, desc) = caret_metrics(l, ed.sel.head.off);
                let top = to(x, l.baseline - asc);
                let bot = to(x, l.baseline + desc);
                p.line_segment([top, bot], Stroke::new(2.0_f32.max(1.5 * s.min(1.4)), crate::theme::doc_color(Color32::BLACK)));
            }
            if l.page == pi && ed.mode != Mode::Viewing {
                if let Some(text) = o.ghost {
                    paint_ghost(&p, layout, l, ed.sel.head.off, text, &to, s);
                }
            }
        }
        // selected image frame
        if let Some(ip) = &ed.sel_image {
            if let Some(r) = image_rect(ed, ip) {
                if r.0 == pi {
                    let rr = Rect::from_min_size(to(r.1, r.2), vec2(r.3, r.4) * s);
                    let rr = if let Some((drag, _)) = o.drag_image { drag } else { rr };
                    p.rect_stroke(rr, 0.0, Stroke::new(1.0, ACCENT()), egui::StrokeKind::Middle);
                    for h in handle_points(rr) {
                        p.rect_filled(Rect::from_center_size(h, vec2(8.0, 8.0)), 0.0, ACCENT());
                        p.rect_stroke(Rect::from_center_size(h, vec2(8.0, 8.0)), 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Inside);
                    }
                    // rotate handle
                    let rh = pos2(rr.center().x, rr.top() - 22.0);
                    p.line_segment([pos2(rr.center().x, rr.top()), rh], Stroke::new(1.0, ACCENT()));
                    p.circle_filled(rh, 5.0, ACCENT());
                }
            }
        }
    }
}

pub fn handle_points(r: Rect) -> [Pos2; 8] {
    [r.left_top(), r.center_top(), r.right_top(), r.right_center(), r.right_bottom(), r.center_bottom(), r.left_bottom(), r.left_center()]
}

fn caret_metrics(l: &LineBox, off: usize) -> (f32, f32) {
    for f in &l.frags {
        if off >= f.start && off <= f.start + f.n && matches!(f.kind, FragKind::Text | FragKind::Space | FragKind::Tab) {
            return (f.asc.max(4.0), f.desc.max(1.0));
        }
    }
    let asc = l.frags.iter().filter(|f| matches!(f.kind, FragKind::Text | FragKind::Space)).map(|f| f.asc).fold(0.0, f32::max);
    let desc = l.frags.iter().map(|f| f.desc).fold(0.0, f32::max);
    if asc > 0.0 {
        (asc, desc)
    } else if let Some(size) = l.frags.iter().map(|f| f.size).find(|s| *s > 0.0) {
        // only objects (image, chart, drawing) on the line: a text-height caret at the baseline
        (size * 0.92, size * 0.24)
    } else {
        let h = (l.h / 1.15).clamp(8.0, 40.0);
        (h * 0.78, h * 0.22)
    }
}

/// (page, x, y, w, h) of the image object at a position (inline frags or floats).
pub fn image_rect(ed: &Editor, pos: &Pos) -> Option<(usize, f32, f32, f32, f32)> {
    for im in &ed.layout.images {
        if im.story == pos.story && im.pidx == pos.p && im.off == pos.off {
            return Some((im.page, im.x, im.y, im.w, im.h));
        }
    }
    let li = ed.layout.para_lines.get(&(pos.story, pos.p))?;
    for &i in li {
        let l = &ed.layout.lines[i];
        for f in &l.frags {
            if let FragKind::Image(img) = &f.kind {
                if f.start == pos.off {
                    return Some((l.page, f.x, l.baseline - img.height, img.width, img.height));
                }
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn paint_frag(p: &Painter, ctx: &egui::Context, ed: &Editor, f: &Frag, l: &LineBox, to: &dyn Fn(f32, f32) -> Pos2, s: f32, alpha: f32, checked: bool, tex: &mut TexCache) {
    let mut color = c32(f.color);
    if let Some((k, _)) = &f.rev {
        color = if *k == RevKind::Insert { SUGGEST } else { Color32::from_rgb(0xC5, 0x22, 0x1F) };
    }
    if checked && f.kind == FragKind::Text {
        color = Color32::from_gray(120);
    }
    let color = color.gamma_multiply(alpha);
    let base = l.baseline + f.shift;
    match &f.kind {
        FragKind::Text | FragKind::Label => {
            if f.text.is_empty() {
                return;
            }
            let fid = FontId::new((f.size * s).max(1.0), f.font.family());
            let galley = p.layout_no_wrap(f.text.clone(), fid, color);
            let asc = galley.rows.first().and_then(|r| r.row.glyphs.first()).map(|g| g.pos.y + r_offset(&galley)).unwrap_or(f.size * s * 0.8);
            let pos = to(f.x, base) - vec2(0.0, asc);
            p.galley(pos, galley, color);
        }
        FragKind::Equation(_) => {
            let fid = FontId::new((f.size * s).max(1.0), egui::FontFamily::Name("STIX Two Text-2".into()));
            let galley = p.layout_no_wrap(f.text.clone(), fid, color);
            let asc = galley.rows.first().and_then(|r| r.row.glyphs.first()).map(|g| g.pos.y + r_offset(&galley)).unwrap_or(f.size * s * 0.8);
            let pos = to(f.x + 2.0, base) - vec2(0.0, asc);
            p.rect_filled(Rect::from_min_max(to(f.x, l.y + 1.0), to(f.x + f.w, l.y + l.h - 1.0)), 2.0, crate::theme::themed(Color32::from_rgba_unmultiplied(232, 232, 246, 140), Color32::from_rgba_unmultiplied(60, 60, 80, 140)));
            p.galley(pos, galley, color);
        }
        FragKind::Check(on) => {
            let sz = f.size * 0.95;
            let r = Rect::from_min_size(to(f.x, l.baseline - sz * 0.82), vec2(sz, sz) * s);
            p.rect_stroke(r, 2.0 * s, Stroke::new(1.3 * s.max(0.8), color), egui::StrokeKind::Inside);
            if *on {
                p.rect_filled(r, 2.0 * s, ACCENT());
                p.text(r.center(), Align2::CENTER_CENTER, icon("check"), FontId::new(sz * s, crate::fonts::icon_family()), Color32::WHITE);
            }
        }
        FragKind::Image(img) => {
            let r = Rect::from_min_size(to(f.x, l.baseline - img.height), vec2(img.width, img.height) * s);
            if let Some(t) = tex.get(ctx, &ed.doc, img) {
                paint_image(p, &t, r, img);
            } else {
                p.rect_filled(r, 0.0, Color32::from_gray(230));
            }
        }
        FragKind::Rule => {
            let y = l.y + l.h / 2.0;
            p.line_segment([to(l.x, y), to(l.x + l.w, y)], Stroke::new((1.0 * s).max(1.0), Color32::from_gray(160)));
        }
        FragKind::Marker(c) => {
            if *c == '\u{2691}' {
                // bookmark ribbon in the left margin
                let pg = &ed.layout.pages[l.page];
                let x = pg.left - 18.0;
                p.text(to(x, l.baseline), Align2::LEFT_BOTTOM, icon("bookmark"), FontId::new(14.0 * s, crate::fonts::icon_filled_family()), LINK());
            }
        }
        _ => {}
    }
    if (f.underline || f.strike || checked) && matches!(f.kind, FragKind::Text | FragKind::Space | FragKind::Tab) && f.w > 0.0 {
        let th = (f.size * 0.07 * s).max(1.0);
        if f.underline {
            let y = base + f.size * 0.13;
            p.line_segment([to(f.x, y), to(f.x + f.w, y)], Stroke::new(th, color));
        }
        if f.strike || checked {
            let y = base - f.size * 0.28;
            p.line_segment([to(f.x, y), to(f.x + f.w, y)], Stroke::new(th, color));
        }
    }
}

fn r_offset(g: &egui::Galley) -> f32 {
    g.rows.first().map(|r| r.pos.y).unwrap_or(0.0)
}

/// Wavy underline from x0 to x1 (page space) at y.
fn squiggle(p: &Painter, to: &dyn Fn(f32, f32) -> Pos2, x0: f32, x1: f32, y: f32, s: f32, color: Color32) {
    let mut pts = Vec::new();
    let mut x = x0;
    let mut up = true;
    let step = 2.0 / s.max(0.5);
    while x < x1 {
        pts.push(to(x, y + if up { 0.0 } else { 1.5 / s.max(0.5) }));
        x += step;
        up = !up;
    }
    if pts.len() > 1 {
        p.add(Shape::line(pts, Stroke::new(1.2, color)));
    }
}

/// Predictive text in grey after the caret, with a small "Tab" key hint after it. Words
/// that don't fit go on the next line when nothing is drawn there.
fn paint_ghost(p: &Painter, layout: &DocLayout, l: &LineBox, off: usize, text: &str, to: &dyn Fn(f32, f32) -> Pos2, s: f32) {
    let Some(f) = l.frags.iter().rev().find(|f| matches!(f.kind, FragKind::Text | FragKind::Space) && off >= f.start && off <= f.start + f.n) else { return };
    let x = l.x_of(off);
    let fid = FontId::new((f.size * s).max(1.0), f.font.family());
    let color = crate::theme::doc_color(Color32::from_gray(150));
    let width = |t: &str| p.layout_no_wrap(t.to_string(), fid.clone(), color).size().x;
    // split into what fits after the caret and what spills onto a second line
    let avail = (l.area_r - x) * s;
    let full = (l.area_r - l.area_l) * s;
    let mut first = text.to_string();
    while !first.is_empty() && width(&first) > avail {
        match first.trim_end().rfind(' ') {
            Some(i) if i > 0 => first.truncate(i),
            _ => first.clear(),
        }
    }
    let mut rest = text[first.len()..].trim_start().to_string();
    if !rest.is_empty() {
        let below = (l.y + l.h, l.y + 2.0 * l.h);
        let free = !layout.lines.iter().any(|o| o.page == l.page && o.y < below.1 && o.y + o.h > below.0 && o.x < l.area_r && o.x + o.w > l.area_l);
        while !rest.is_empty() && width(&rest) > full {
            match rest.trim_end().rfind(' ') {
                Some(i) if i > 0 => rest.truncate(i),
                _ => rest.clear(),
            }
        }
        if !free {
            rest.clear();
        }
    }
    if first.trim().is_empty() && rest.is_empty() {
        return;
    }
    let mut end = to(x, l.baseline);
    for (t, px, base) in [(first, x, l.baseline + f.shift), (rest, l.area_l, l.baseline + f.shift + l.h)] {
        if t.trim().is_empty() {
            continue;
        }
        let galley = p.layout_no_wrap(t, fid.clone(), color);
        let asc = galley.rows.first().and_then(|r| r.row.glyphs.first()).map(|g| g.pos.y + r_offset(&galley)).unwrap_or(f.size * s * 0.8);
        let pos = to(px, base) - vec2(0.0, asc);
        end = pos2(pos.x + galley.size().x, to(px, base).y);
        p.galley(pos, galley, color);
    }
    // key hint
    let hint = p.layout_no_wrap("Tab".to_string(), ui_font(10.0), TEXT2());
    let hr = Rect::from_min_size(pos2(end.x + 6.0, end.y - hint.size().y - 1.0), hint.size() + vec2(10.0, 2.0));
    p.rect_stroke(hr, 3.0, Stroke::new(1.0, crate::theme::themed(Color32::from_gray(190), Color32::from_gray(110))), egui::StrokeKind::Inside);
    p.galley(hr.min + vec2(5.0, 1.0), hint, TEXT2());
}

/// `skip`: paragraph offset of the caret while typing; the word touching it is left alone.
fn paint_spelling(p: &Painter, f: &Frag, l: &LineBox, to: &dyn Fn(f32, f32) -> Pos2, s: f32, spell: &mut dyn FnMut(&str) -> bool, skip: Option<usize>) {
    let chars: Vec<char> = f.text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_alphabetic() {
            let a = i;
            while i < chars.len() && (chars[i].is_alphabetic() || chars[i] == '\'' || chars[i] == '\u{2019}') {
                i += 1;
            }
            let word: String = chars[a..i].iter().collect();
            let in_progress = skip.is_some_and(|c| (f.start + a..=f.start + i).contains(&c));
            if !in_progress && spell(&word) {
                let x0 = f.x + f.xs[a];
                let x1 = f.x + f.xs[i.min(f.xs.len() - 1)];
                squiggle(p, to, x0, x1, l.baseline + f.size * 0.18, s, ERROR_RED);
            }
        } else {
            i += 1;
        }
    }
}

fn paint_watermark(p: &Painter, ctx: &egui::Context, ed: &Editor, wm: &Watermark, pr: Rect, s: f32, tex: &mut TexCache) {
    if let Some(key) = &wm.image {
        if let Some(data) = ed.doc.images.get(key) {
            let mut obj = ImageObj::new(key.clone(), data.px.0 as f32, data.px.1 as f32);
            obj.opacity = wm.opacity.clamp(0.05, 1.0);
            if let Some(t) = tex.get(ctx, &ed.doc, &obj) {
                let aspect = data.px.1 as f32 / data.px.0.max(1) as f32;
                let w = pr.width() * 0.6 * wm.image_scale.max(0.1);
                let r = Rect::from_center_size(pr.center(), vec2(w, w * aspect));
                p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
    }
    if !wm.text.is_empty() {
        let fam = crate::fonts::FontKey::new(&wm.font, false, false).family();
        let col = c32(wm.color).gamma_multiply(wm.opacity.clamp(0.05, 1.0));
        let size = if wm.size.is_finite() { wm.size.clamp(1.0, 1000.0) } else { 72.0 };
        let galley = p.layout_no_wrap(wm.text.clone(), FontId::new(size * s, fam), col);
        let size = galley.size();
        let angle = if wm.diagonal { -45f32.to_radians() } else { 0.0 };
        let c = pr.center();
        let (sn, cs) = angle.sin_cos();
        let off = vec2(-size.x / 2.0, -size.y / 2.0);
        let rot = vec2(off.x * cs - off.y * sn, off.x * sn + off.y * cs);
        let shape = egui::epaint::TextShape::new(c + rot, galley, col).with_angle(angle);
        p.add(shape);
    }
}

// ------------------------------------------------------------ hit testing

#[derive(Clone, Debug, Default)]
pub struct Hit {
    pub page: usize,
    pub pos: Option<Pos>,
    pub link: Option<String>,
    pub image: Option<Pos>,
    pub check: Option<(Story, PIdx)>,
    pub toc: Option<usize>,
    pub zone: Zone,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Zone {
    #[default]
    Body,
    Header,
    Footer,
}

pub fn hit_test(ed: &Editor, view: &View, sp: Pos2, hf_mode: bool) -> Option<Hit> {
    let layout = &ed.layout;
    let (page, x, y) = view.from_screen(layout, sp)?;
    let pg = layout.pages.get(page)?;
    let zone = if ed.doc.pageless {
        Zone::Body
    } else if y < pg.content_top - 4.0 {
        Zone::Header
    } else if y > pg.content_bottom + 4.0 && !layout.lines_on_page(page).any(|(_, l)| matches!(l.story, Story::Footnote(_)) && y >= l.y && y <= l.y + l.h) {
        Zone::Footer
    } else {
        Zone::Body
    };
    let mut hit = Hit { page, zone, x, y, ..Default::default() };
    // images (floating first)
    for im in layout.images.iter().rev() {
        if im.page == page && x >= im.x && x <= im.x + im.w && y >= im.y && y <= im.y + im.h {
            let in_hf = matches!(im.story, Story::Header { .. } | Story::Footer { .. });
            if in_hf == hf_mode {
                hit.image = Some(Pos { story: im.story, p: im.pidx, off: im.off });
            }
        }
    }
    let allowed = |st: &Story| -> bool {
        if hf_mode {
            matches!(st, Story::Header { .. } | Story::Footer { .. })
        } else {
            matches!(st, Story::Body | Story::Footnote(_))
        }
    };
    let mut best: Option<(usize, f32)> = None;
    for (i, l) in layout.lines_on_page(page) {
        if !allowed(&l.story) || matches!(l.kind, LineKind::SectionMark(_)) {
            continue;
        }
        if hf_mode {
            let header_story = matches!(l.story, Story::Header { .. });
            let want_header = y < pg.h / 2.0;
            if header_story != want_header {
                continue;
            }
        }
        let dy = if y < l.y { l.y - y } else if y > l.y + l.h { y - l.y - l.h } else { 0.0 };
        let dx = if x < l.area_l { l.area_l - x } else if x > l.area_r { x - l.area_r } else { 0.0 };
        let score = dy * 4.0 + dx;
        if best.map(|b| score < b.1).unwrap_or(true) {
            best = Some((i, score));
        }
    }
    if let Some((i, _)) = best {
        let l = &layout.lines[i];
        if let LineKind::Toc(b) = l.kind {
            hit.toc = Some(b);
            for f in &l.frags {
                if x >= f.x && x <= f.x + f.w && f.link.is_some() {
                    hit.link = f.link.clone();
                }
            }
            return Some(hit);
        }
        let off = l.off_at(x);
        hit.pos = Some(Pos { story: l.story, p: l.pidx, off });
        if let Some(lab) = &l.label {
            if let FragKind::Check(_) = lab.kind {
                if x >= lab.x - 2.0 && x <= lab.x + lab.w + 2.0 && y >= l.y && y <= l.y + l.h {
                    hit.check = Some((l.story, l.pidx));
                }
            }
        }
        for f in &l.frags {
            if x >= f.x && x <= f.x + f.w && y >= l.y && y <= l.y + l.h {
                if f.link.is_some() {
                    hit.link = f.link.clone();
                }
                if let FragKind::Image(_) = f.kind {
                    hit.image = Some(Pos { story: l.story, p: l.pidx, off: f.start });
                }
            }
        }
    }
    Some(hit)
}

/// Screen rect of the caret (for scrolling / popups).
pub fn caret_rect(ed: &Editor, view: &View) -> Option<Rect> {
    let li = ed.layout.line_of(&ed.sel.head, ed.page_hint)?;
    let l = &ed.layout.lines[li];
    let x = l.x_of(ed.sel.head.off);
    Some(Rect::from_min_max(view.to_screen(l.page, x, l.y), view.to_screen(l.page, x + 1.0, l.y + l.h)))
}

/// Screen-space rect spanning a position (line box).
pub fn pos_rect(ed: &Editor, view: &View, pos: &Pos) -> Option<Rect> {
    let li = ed.layout.line_of(pos, ed.page_hint)?;
    let l = &ed.layout.lines[li];
    let x = l.x_of(pos.off);
    Some(Rect::from_min_max(view.to_screen(l.page, x, l.y), view.to_screen(l.page, x + 1.0, l.y + l.h)))
}
