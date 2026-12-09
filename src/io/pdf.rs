//! PDF export (File › Download › PDF, and Print). Walks the same layout the editor paints,
//! so the PDF matches the screen: real text with embedded fonts, vector rules and borders,
//! images, clickable links and a heading outline.

use std::collections::HashMap;
use std::sync::Arc;

use krilla::action::LinkAction;
use krilla::annotation::{LinkAnnotation, Target};
use krilla::color::rgb;
use krilla::destination::XyzDestination;
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::{Fill, Stroke, StrokeDash};
use krilla::surface::Surface;
use krilla::text::{Font, TextDirection};
use krilla::Data;

use super::Res;
use crate::fonts::{FontKey, MeasureCache};
use crate::layout::{layout_tab, Deco, DocLayout, FragKind, LayoutOpts};
use crate::model::*;

fn col(c: Rgb) -> rgb::Color {
    rgb::Color::new(c.0, c.1, c.2)
}

fn fill(c: Rgb, a: f32) -> Fill {
    Fill { paint: col(c).into(), opacity: NormalizedF32::new(a.clamp(0.0, 1.0)).unwrap_or(NormalizedF32::ONE), ..Default::default() }
}

fn stroke(c: Rgb, w: f32, dashed: bool) -> Stroke {
    Stroke { paint: col(c).into(), width: w.max(0.1), dash: if dashed { Some(StrokeDash { array: vec![3.0, 2.0], offset: 0.0 }) } else { None }, ..Default::default() }
}

fn rect_path(x: f32, y: f32, w: f32, h: f32) -> Option<krilla::geom::Path> {
    let mut pb = PathBuilder::new();
    pb.push_rect(Rect::from_xywh(x, y, w.max(0.01), h.max(0.01))?);
    pb.finish()
}

fn fill_rect(s: &mut Surface, x: f32, y: f32, w: f32, h: f32, c: Rgb, a: f32) {
    if let Some(p) = rect_path(x, y, w, h) {
        s.set_stroke(None);
        s.set_fill(Some(fill(c, a)));
        s.draw_path(&p);
    }
}

fn line(s: &mut Surface, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgb, w: f32, dashed: bool) {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    if let Some(p) = pb.finish() {
        s.set_fill(None);
        s.set_stroke(Some(stroke(c, w, dashed)));
        s.draw_path(&p);
        s.set_stroke(None);
    }
}

#[derive(Default)]
struct Res2 {
    fonts: HashMap<FontKey, Font>,
    images: HashMap<String, Option<Image>>,
    /// fonts for characters the document font lacks (math, symbols, emoji), in the
    /// order the screen uses them; built on first need
    fallbacks: Option<Vec<(Font, Arc<Vec<u8>>)>>,
}

impl Res2 {
    fn fallbacks(&mut self) -> &[(Font, Arc<Vec<u8>>)] {
        self.fallbacks.get_or_insert_with(|| {
            let mut v: Vec<Arc<Vec<u8>>> = vec![Arc::new(FontKey::new("STIX Two Text", false, false).file().to_vec())];
            let defs = egui::FontDefinitions::default();
            for name in defs.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default() {
                if let Some(d) = defs.font_data.get(&name) {
                    v.push(Arc::new((*d.font).as_ref().to_vec()));
                }
            }
            v.into_iter().filter_map(|b| Font::new(Data::from(Arc::clone(&b)), 0).map(|f| (f, b))).collect()
        })
    }

    fn font(&mut self, k: FontKey) -> Font {
        self.fonts.entry(k).or_insert_with(|| Font::new(Data::from(k.file()), 0).expect("bundled font")).clone()
    }

    fn image(&mut self, doc: &Document, obj: &ImageObj) -> Option<Image> {
        let sig = format!("{}|{:.3}|{:.3}|{:.3}|{:?}|{:?}", obj.key, obj.opacity, obj.brightness, obj.contrast, obj.recolor, obj.crop);
        if let Some(i) = self.images.get(&sig) {
            return i.clone();
        }
        let r = (|| {
            let data = doc.images.get(&obj.key)?;
            let plain = !obj.has_adjustments() && obj.crop.iter().all(|v| *v <= 0.0001);
            if plain {
                let d = Data::from(Arc::clone(&data.bytes));
                let im = match data.mime.as_str() {
                    "image/jpeg" => Image::from_jpeg(d, true).ok(),
                    "image/png" => Image::from_png(d, true).ok(),
                    "image/gif" => Image::from_gif(d, true).ok(),
                    _ => None,
                };
                if im.is_some() {
                    return im;
                }
            }
            let img = image::load_from_memory(&data.bytes).ok()?;
            let img = if img.width() > 3000 || img.height() > 3000 { img.resize(3000, 3000, image::imageops::FilterType::Triangle) } else { img };
            let mut rgba = img.to_rgba8();
            if obj.has_adjustments() {
                crate::render::adjust(&mut rgba, obj);
            }
            let [l, t, r, b] = obj.crop_fracs();
            if l + r > 0.0001 || t + b > 0.0001 {
                let (w, h) = (rgba.width() as f32, rgba.height() as f32);
                let x0 = (l * w) as u32;
                let y0 = (t * h) as u32;
                let cw = ((1.0 - l - r) * w).max(1.0) as u32;
                let ch = ((1.0 - t - b) * h).max(1.0) as u32;
                rgba = image::imageops::crop_imm(&rgba, x0, y0, cw, ch).to_image();
            }
            let (w, h) = (rgba.width(), rgba.height());
            Some(Image::from_rgba8(rgba.into_raw(), w, h))
        })();
        self.images.insert(sig, r.clone());
        r
    }
}

fn draw_image(s: &mut Surface, res: &mut Res2, doc: &Document, obj: &ImageObj, x: f32, y: f32, w: f32, h: f32) {
    let Some(im) = res.image(doc, obj) else { return };
    let Some(size) = Size::from_wh(w.max(0.1), h.max(0.1)) else { return };
    let rotated = obj.rotation.abs() > 0.01;
    if rotated {
        s.push_transform(&Transform::from_rotate_at(obj.rotation, x + w / 2.0, y + h / 2.0));
    }
    s.push_transform(&Transform::from_translate(x, y));
    s.draw_image(im, size);
    s.pop();
    if rotated {
        s.pop();
    }
}

fn draw_str(s: &mut Surface, res: &mut Res2, text: &str, key: FontKey, size: f32, x: f32, y: f32, c: Rgb, a: f32) {
    use ab_glyph::{Font as _, ScaleFont as _};
    if text.trim().is_empty() {
        return;
    }
    s.set_stroke(None);
    s.set_fill(Some(fill(c, a)));
    let prim = key.file();
    let has = |f: &ab_glyph::FontRef, ch: char| ch.is_whitespace() || ch.is_control() || f.glyph_id(ch).0 != 0;
    let pf = ab_glyph::FontRef::try_from_slice(prim).ok();
    if pf.as_ref().is_none_or(|f| text.chars().all(|ch| has(f, ch))) {
        let f = res.font(key);
        s.draw_text(Point::from_xy(x, y), f, size, text, false, TextDirection::Auto);
        return;
    }
    let pf = pf.unwrap();
    // split into runs per font: 0 = the document font, i + 1 = fallback i
    let fbs: Vec<(Font, Arc<Vec<u8>>)> = res.fallbacks().to_vec();
    let fb_refs: Vec<Option<ab_glyph::FontRef>> = fbs.iter().map(|(_, b)| ab_glyph::FontRef::try_from_slice(b.as_slice()).ok()).collect();
    let mut segs: Vec<(usize, String)> = Vec::new();
    for ch in text.chars() {
        let idx = if has(&pf, ch) { 0 } else { fb_refs.iter().position(|f| f.as_ref().is_some_and(|f| f.glyph_id(ch).0 != 0)).map(|i| i + 1).unwrap_or(0) };
        match segs.last_mut() {
            Some((i, sg)) if *i == idx => sg.push(ch),
            _ => segs.push((idx, ch.to_string())),
        }
    }
    let mut x = x;
    for (idx, sg) in segs {
        let (font, metrics) = if idx == 0 { (res.font(key), Some(&pf)) } else { (fbs[idx - 1].0.clone(), fb_refs[idx - 1].as_ref()) };
        s.draw_text(Point::from_xy(x, y), font, size, &sg, false, TextDirection::Auto);
        if let Some(m) = metrics {
            let sc = m.as_scaled(m.pt_to_px_scale(size).unwrap_or(ab_glyph::PxScale::from(size)));
            x += sg.chars().map(|ch| sc.h_advance(m.glyph_id(ch))).sum::<f32>();
        }
    }
}

struct Laid {
    layout: DocLayout,
    tab: usize,
}

fn lay_out(doc: &Document, measure: &mut MeasureCache, ctx: &egui::Context, tab: usize) -> DocLayout {
    let mut prev = HashMap::new();
    let mut out = DocLayout::default();
    for _ in 0..2 {
        let opts = LayoutOpts { pageless: false, pageless_width: 0.0, prev_heading_pages: prev.clone() };
        let lay = ctx.fonts_mut(|f| {
            let mut m = crate::fonts::EguiMeasure { fonts: f, cache: measure };
            layout_tab(doc, tab, &mut m, &opts)
        });
        let again = lay.has_toc && lay.heading_pages != prev;
        prev = lay.heading_pages.clone();
        out = lay;
        if !again {
            break;
        }
    }
    out
}

fn paint_page(s: &mut Surface, res: &mut Res2, doc: &Document, lay: &DocLayout, tab: usize, pi: usize, links: &mut Vec<(Rect, String)>) {
    let pg = &lay.pages[pi];
    if doc.page_color != Rgb::WHITE {
        fill_rect(s, 0.0, 0.0, pg.w, pg.h, doc.page_color, 1.0);
    }
    // watermark
    if let Some(wm) = &doc.watermark {
        if let Some(key) = &wm.image {
            if let Some(d) = doc.images.get(key) {
                let mut obj = ImageObj::new(key.clone(), d.px.0 as f32, d.px.1 as f32);
                obj.opacity = wm.opacity.clamp(0.05, 1.0);
                let aspect = d.px.1 as f32 / d.px.0.max(1) as f32;
                let w = pg.w * 0.6 * wm.image_scale.max(0.1);
                draw_image(s, res, doc, &obj, (pg.w - w) / 2.0, (pg.h - w * aspect) / 2.0, w, w * aspect);
            }
        }
        if !wm.text.is_empty() {
            let key = FontKey::new(&wm.font, false, false);
            let wsize = if wm.size.is_finite() { wm.size.clamp(1.0, 1000.0) } else { 72.0 };
            let tw = crate::raster::text_width(&wm.text, key, wsize);
            let (cx, cy) = (pg.w / 2.0, pg.h / 2.0);
            if wm.diagonal {
                s.push_transform(&Transform::from_rotate_at(-45.0, cx, cy));
            }
            draw_str(s, res, &wm.text, key, wsize, cx - tw / 2.0, cy + wsize * 0.35, wm.color, wm.opacity.clamp(0.05, 1.0));
            if wm.diagonal {
                s.pop();
            }
        }
    }
    let tabref = &doc.tabs[tab];
    for im in lay.images.iter().filter(|i| i.page == pi && i.behind) {
        draw_image(s, res, doc, &im.obj, im.x, im.y, im.w, im.h);
    }
    for d in &lay.decos {
        if let Deco::Fill { page, x, y, w, h, color } = d {
            if *page == pi {
                fill_rect(s, *x, *y, *w, *h, *color, 1.0);
            }
        }
    }
    for (_, l) in lay.lines_on_page(pi) {
        let para = tabref.para(l.story, l.pidx);
        let checked = para.and_then(|p| p.list.as_ref()).map(|li| li.checked).unwrap_or(false)
            && para.and_then(|p| p.list.as_ref()).and_then(|li| doc.lists.get(&li.list)).map(|d| d.kind == ListKind::Check && d.preset != 1).unwrap_or(false);
        for f in l.label.iter().chain(l.frags.iter()) {
            let mut color = f.color;
            if let Some((k, _)) = &f.rev {
                color = if *k == RevKind::Insert { Rgb(0x14, 0x6C, 0x2E) } else { Rgb(0xC5, 0x22, 0x1F) };
            }
            if checked && f.kind == FragKind::Text {
                color = Rgb(120, 120, 120);
            }
            let base = l.baseline + f.shift;
            if let Some(hl) = f.highlight {
                fill_rect(s, f.x, l.baseline - f.asc, f.w, f.asc + f.desc, hl, 1.0);
            }
            match &f.kind {
                FragKind::Text | FragKind::Label => draw_str(s, res, &f.text, f.font, f.size, f.x, base, color, 1.0),
                FragKind::Equation(_) => draw_str(s, res, &f.text, FontKey::new("STIX Two Text", false, true), f.size, f.x + 2.0, base, color, 1.0),
                FragKind::Check(on) => {
                    let sz = f.size * 0.95;
                    let (x, y) = (f.x, l.baseline - sz * 0.82);
                    if *on {
                        fill_rect(s, x, y, sz, sz, Rgb(0x5A, 0x4F, 0xE0), 1.0);
                        let mut pb = PathBuilder::new();
                        pb.move_to(x + sz * 0.22, y + sz * 0.52);
                        pb.line_to(x + sz * 0.42, y + sz * 0.72);
                        pb.line_to(x + sz * 0.78, y + sz * 0.3);
                        if let Some(p) = pb.finish() {
                            s.set_fill(None);
                            s.set_stroke(Some(stroke(Rgb::WHITE, sz * 0.12, false)));
                            s.draw_path(&p);
                            s.set_stroke(None);
                        }
                    } else if let Some(p) = rect_path(x, y, sz, sz) {
                        s.set_fill(None);
                        s.set_stroke(Some(stroke(color, 1.0, false)));
                        s.draw_path(&p);
                        s.set_stroke(None);
                    }
                }
                FragKind::Image(img) => draw_image(s, res, doc, img, f.x, l.baseline - img.height, img.width, img.height),
                FragKind::Rule => line(s, l.x, l.y + l.h / 2.0, l.x + l.w, l.y + l.h / 2.0, Rgb(160, 160, 160), 1.0, false),
                _ => {}
            }
            if (f.underline || f.strike || checked) && matches!(f.kind, FragKind::Text | FragKind::Space | FragKind::Tab) && f.w > 0.0 {
                let th = (f.size * 0.07).max(0.5);
                if f.underline {
                    let y = base + f.size * 0.13;
                    line(s, f.x, y, f.x + f.w, y, color, th, false);
                }
                if f.strike || checked {
                    let y = base - f.size * 0.28;
                    line(s, f.x, y, f.x + f.w, y, color, th, false);
                }
            }
            if let Some(link) = &f.link {
                if f.w > 0.0 {
                    if let Some(r) = Rect::from_xywh(f.x, l.y, f.w, l.h) {
                        links.push((r, link.clone()));
                    }
                }
            }
        }
    }
    for d in &lay.decos {
        if let Deco::Line { page, x0, y0, x1, y1, width, color, dashed } = d {
            if *page == pi {
                line(s, *x0, *y0, *x1, *y1, *color, *width, *dashed);
            }
        }
    }
    for im in lay.images.iter().filter(|i| i.page == pi && !i.behind) {
        draw_image(s, res, doc, &im.obj, im.x, im.y, im.w, im.h);
    }
}

/// Export all tabs, or one tab; optionally only some 1-based page numbers of the result.
/// `scale`: content scale around the page centre (print scaling; 1 = as laid out).
pub fn write_pages(doc: &Document, measure: &mut MeasureCache, ctx: &egui::Context, tab: Option<usize>, pages: Option<&[usize]>, scale: f32) -> Res<Vec<u8>> {
    let scale = if scale.is_finite() { scale.clamp(0.1, 4.0) } else { 1.0 };
    let tabs: Vec<usize> = match tab {
        Some(t) => vec![t.min(doc.tabs.len().saturating_sub(1))],
        None => (0..doc.tabs.len()).collect(),
    };
    let laid: Vec<Laid> = tabs.iter().map(|t| Laid { layout: lay_out(doc, measure, ctx, *t), tab: *t }).collect();
    // global page list: (laid index, page index)
    let mut all: Vec<(usize, usize)> = Vec::new();
    for (li, l) in laid.iter().enumerate() {
        for pi in 0..l.layout.pages.len() {
            all.push((li, pi));
        }
    }
    let chosen: Vec<(usize, usize)> = match pages {
        Some(ps) if !ps.is_empty() => ps.iter().filter_map(|n| all.get(n.wrapping_sub(1)).copied()).collect(),
        _ => all.clone(),
    };
    if chosen.is_empty() {
        return Err("Nothing to export.".into());
    }
    let out_index: HashMap<(usize, usize), usize> = chosen.iter().enumerate().map(|(i, k)| (*k, i)).collect();
    // heading positions for internal links and the outline
    let mut heading_pos: HashMap<u64, (usize, f32)> = HashMap::new();
    for (li, l) in laid.iter().enumerate() {
        for line in &l.layout.lines {
            if matches!(line.story, Story::Body) && !heading_pos.contains_key(&line.para_id) {
                if let Some(&oi) = out_index.get(&(li, line.page)) {
                    heading_pos.insert(line.para_id, (oi, line.y));
                }
            }
        }
    }
    // bookmarks: (laid index, name) -> paragraph holding it
    let mut bookmark_para: HashMap<(usize, String), u64> = HashMap::new();
    for (li, l) in laid.iter().enumerate() {
        crate::model::ops::for_each_para(&doc.tabs[l.tab].blocks, &mut |p: &Paragraph| {
            for r in &p.runs {
                if let Some(Inline::Bookmark(name)) = r.inline.as_deref() {
                    bookmark_para.entry((li, name.clone())).or_insert(p.id);
                }
            }
        });
    }
    let mut res = Res2::default();
    let mut pdf = krilla::Document::new();
    for &(li, pi) in &chosen {
        let l = &laid[li];
        let pg = &l.layout.pages[pi];
        let size = Size::from_wh(pg.w, pg.h).ok_or("bad page size")?;
        let mut page = pdf.start_page_with(PageSettings::new(size));
        let mut links = Vec::new();
        {
            let mut s = page.surface();
            let scaled = (scale - 1.0).abs() > 0.001;
            if scaled {
                s.push_transform(&Transform::from_row(scale, 0.0, 0.0, scale, (1.0 - scale) * pg.w / 2.0, (1.0 - scale) * pg.h / 2.0));
            }
            paint_page(&mut s, &mut res, doc, &l.layout, l.tab, pi, &mut links);
            if scaled {
                s.pop();
            }
            s.finish();
        }
        let (tx, ty) = ((1.0 - scale) * pg.w / 2.0, (1.0 - scale) * pg.h / 2.0);
        let sy = |y: f32| y * scale + ty;
        for (r, link) in links {
            let Some(r) = Rect::from_ltrb(r.left() * scale + tx, sy(r.top()), r.right() * scale + tx, sy(r.bottom())) else { continue };
            let target = if let Some(id) = link.strip_prefix("#heading=").and_then(|v| v.parse::<u64>().ok()) {
                match heading_pos.get(&id) {
                    Some((p, y)) => Target::Destination(XyzDestination::new(*p, Point::from_xy(0.0, sy(*y))).into()),
                    None => continue,
                }
            } else if let Some(name) = link.strip_prefix("#bookmark=") {
                match bookmark_para.get(&(li, name.to_string())).and_then(|id| heading_pos.get(id)) {
                    Some((p, y)) => Target::Destination(XyzDestination::new(*p, Point::from_xy(0.0, sy(*y))).into()),
                    None => continue,
                }
            } else if link.starts_with('#') {
                continue;
            } else {
                Target::Action(LinkAction::new(link).into())
            };
            page.add_annotation(LinkAnnotation::new(r, target).into());
        }
        page.finish();
    }
    // outline from headings
    let mut outline = Outline::new();
    let mut stack: Vec<(u8, OutlineNode)> = Vec::new();
    fn close_to(stack: &mut Vec<(u8, OutlineNode)>, outline: &mut Outline, level: u8) {
        while let Some((l, _)) = stack.last() {
            if *l < level {
                break;
            }
            let (_, node) = stack.pop().unwrap();
            match stack.last_mut() {
                Some((_, parent)) => parent.push_child(node),
                None => outline.push_child(node),
            }
        }
    }
    for t in &tabs {
        let mut heads = Vec::new();
        crate::model::ops::for_each_para(&doc.tabs[*t].blocks, &mut |p: &Paragraph| {
            if let Some(level) = p.style.outline_level() {
                let txt = p.plain_text();
                if !txt.trim().is_empty() {
                    heads.push((p.id, level, txt.trim().to_string()));
                }
            }
        });
        for (id, level, txt) in heads {
            let Some((p, y)) = heading_pos.get(&id) else { continue };
            close_to(&mut stack, &mut outline, level);
            stack.push((level, OutlineNode::new(txt, XyzDestination::new(*p, Point::from_xy(0.0, *y)))));
        }
    }
    close_to(&mut stack, &mut outline, 0);
    pdf.set_outline(outline);
    pdf.set_metadata(Metadata::new().title(doc.title.clone()).creator("WayType".into()));
    pdf.finish().map_err(|e| format!("PDF export failed: {e:?}"))
}

pub fn write(doc: &Document, measure: &mut MeasureCache, ctx: &egui::Context) -> Res<Vec<u8>> {
    write_pages(doc, measure, ctx, None, None, 1.0)
}

/// Installed CUPS printers (`lpstat -a`).
pub fn printers() -> Vec<String> {
    let Ok(out) = std::process::Command::new("lpstat").arg("-a").output() else { return vec![] };
    String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.split_whitespace().next()).map(|s| s.to_string()).collect()
}

/// Send a PDF to a CUPS printer through `lp`.
pub fn send_to_printer(printer: &str, pdf: &[u8]) -> Res<()> {
    use std::io::Write;
    let mut child = std::process::Command::new("lp")
        .args(["-d", printer, "-t", "WayType document", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("Couldn't start lp: {e}"))?;
    child.stdin.take().ok_or("no stdin")?.write_all(pdf).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}
