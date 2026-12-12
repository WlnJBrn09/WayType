//! Paginating layout engine.
//!
//! Produces absolutely positioned lines/fragments per page (in points, page-relative).

use std::collections::HashMap;
use std::sync::Arc;

use crate::fonts::{FontKey, Measure, Measured, REF};
use crate::model::*;

#[derive(Clone, Debug, PartialEq)]
pub enum FragKind {
    Text,
    Space,
    Tab,
    Image(Box<ImageObj>),
    Rule,
    Label,
    Check(bool),
    Equation(String),
    /// Zero-width markers (bookmarks, page breaks...).
    Marker(char),
}

#[derive(Clone, Debug)]
pub struct Frag {
    pub x: f32,
    pub w: f32,
    pub start: usize,
    pub n: usize,
    pub xs: Vec<f32>,
    pub text: String,
    pub font: FontKey,
    pub size: f32,
    pub color: Rgb,
    pub underline: bool,
    pub strike: bool,
    pub highlight: Option<Rgb>,
    pub shift: f32,
    pub asc: f32,
    pub desc: f32,
    pub kind: FragKind,
    pub link: Option<String>,
    pub comments: Vec<u32>,
    pub rev: Option<(RevKind, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Para,
    Toc(usize),
    SectionMark(usize),
}

#[derive(Clone, Debug)]
pub struct LineBox {
    pub page: usize,
    pub story: Story,
    pub pidx: PIdx,
    pub para_id: u64,
    pub kind: LineKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub baseline: f32,
    pub start: usize,
    pub end: usize,
    /// x where text starts for offset 0 of this line.
    pub text_x: f32,
    pub frags: Vec<Frag>,
    pub label: Option<Frag>,
    pub last_in_para: bool,
    /// Area available to the paragraph (for selection painting).
    pub area_l: f32,
    pub area_r: f32,
}

impl LineBox {
    /// X coordinate (page space) of the caret at paragraph offset `off`.
    pub fn x_of(&self, off: usize) -> f32 {
        for f in &self.frags {
            if off >= f.start && off <= f.start + f.n && f.n > 0 {
                let i = (off - f.start).min(f.xs.len().saturating_sub(1));
                return f.x + f.xs.get(i).copied().unwrap_or(f.w);
            }
        }
        if let Some(f) = self.frags.last() {
            if off >= f.start + f.n {
                return f.x + f.w;
            }
        }
        self.text_x
    }
    /// Paragraph offset closest to x.
    pub fn off_at(&self, x: f32) -> usize {
        let mut best = self.start;
        let mut best_d = f32::MAX;
        for f in &self.frags {
            if f.n == 0 {
                continue;
            }
            for (i, xx) in f.xs.iter().enumerate() {
                let d = (f.x + xx - x).abs();
                let off = f.start + i;
                if d < best_d && off <= self.end {
                    best_d = d;
                    best = off;
                }
            }
        }
        best.clamp(self.start, self.end)
    }
}

#[derive(Clone, Debug)]
pub enum Deco {
    Fill { page: usize, x: f32, y: f32, w: f32, h: f32, color: Rgb },
    Line { page: usize, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, color: Rgb, dashed: bool },
}

#[derive(Clone, Debug)]
pub struct PlacedImage {
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub obj: ImageObj,
    pub story: Story,
    pub pidx: PIdx,
    pub off: usize,
    pub behind: bool,
}

#[derive(Clone, Debug)]
pub struct PlacedTable {
    pub page: usize,
    pub story: Story,
    pub block: usize,
    pub x: f32,
    pub col_x: Vec<f32>,
    /// (row index, y, h)
    pub rows: Vec<(usize, f32, f32)>,
}

#[derive(Clone, Debug, Default)]
pub struct PageBox {
    pub w: f32,
    pub h: f32,
    pub section: usize,
    pub number: u32,
    pub first_of_section: bool,
    pub content_top: f32,
    pub content_bottom: f32,
    pub left: f32,
    pub right: f32,
    pub header_bottom: f32,
    pub footer_top: f32,
}

#[derive(Default, Debug)]
pub struct DocLayout {
    pub pages: Vec<PageBox>,
    pub lines: Vec<LineBox>,
    pub para_lines: HashMap<(Story, PIdx), Vec<usize>>,
    pub decos: Vec<Deco>,
    pub images: Vec<PlacedImage>,
    pub tables: Vec<PlacedTable>,
    pub heading_pages: HashMap<u64, u32>,
    pub footnote_numbers: HashMap<u32, u32>,
    /// Block index -> (page, y) for TOC/section marks.
    pub block_pos: HashMap<usize, (usize, f32)>,
    pub has_toc: bool,
    /// Line indices per page, in line order (built when layout finishes).
    pub page_lines: Vec<Vec<usize>>,
}

impl DocLayout {
    pub fn lines_on_page(&self, page: usize) -> impl Iterator<Item = (usize, &LineBox)> {
        let indexed = !self.page_lines.is_empty();
        let fast = self.page_lines.get(page).into_iter().flatten().map(move |&i| (i, &self.lines[i]));
        // a layout built by hand (no index): scan
        let slow = (!indexed).then(|| self.lines.iter().enumerate().filter(move |(_, l)| l.page == page)).into_iter().flatten();
        fast.chain(slow)
    }
    /// Find the line holding a position; prefers `page_hint` for repeated stories.
    pub fn line_of(&self, pos: &Pos, page_hint: Option<usize>) -> Option<usize> {
        let v = self.para_lines.get(&(pos.story, pos.p))?;
        let cands: Vec<usize> = match page_hint {
            Some(pg) if v.iter().any(|i| self.lines[*i].page == pg) => {
                v.iter().copied().filter(|i| self.lines[*i].page == pg).collect()
            }
            _ => {
                if matches!(pos.story, Story::Header { .. } | Story::Footer { .. }) {
                    let first = self.lines[v[0]].page;
                    v.iter().copied().filter(|i| self.lines[*i].page == first).collect()
                } else {
                    v.clone()
                }
            }
        };
        for (k, &i) in cands.iter().enumerate() {
            let l = &self.lines[i];
            let last = k + 1 == cands.len();
            if pos.off >= l.start && (pos.off < l.end || last || (pos.off == l.end && l.last_in_para)) {
                return Some(i);
            }
        }
        cands.last().copied()
    }
}

pub struct LayoutOpts {
    pub pageless: bool,
    pub pageless_width: f32,
    pub prev_heading_pages: HashMap<u64, u32>,
}

// ---------------------------------------------------------------- tokens

#[derive(Clone, Debug, PartialEq)]
enum TK {
    Text,
    Space,
    Tab,
    Newline,
    Image(Box<ImageObj>),
    Float,
    Rule,
    PageBreak,
    ColBreak,
    Zero(char),
    Equation(String),
}

#[derive(Clone, Debug)]
struct Tok {
    kind: TK,
    start: usize,
    n: usize,
    text: String,
    font: FontKey,
    size: f32,
    xs: Vec<f32>,
    asc: f32,
    desc: f32,
    run: usize,
    shift: f32,
}

impl Tok {
    fn w(&self) -> f32 {
        *self.xs.last().unwrap_or(&0.0)
    }
}

struct RunStyle {
    rc: ResolvedChar,
    link: Option<String>,
    comments: Vec<u32>,
    rev: Option<(RevKind, String)>,
}

fn scaled(m: &Arc<Measured>, size: f32) -> Vec<f32> {
    let k = size / REF;
    m.xs.iter().map(|x| x * k).collect()
}

pub fn font_of(rc: &ResolvedChar) -> FontKey {
    FontKey::new(&rc.font, rc.bold, rc.italic)
}

pub struct Ctx<'a> {
    pub doc: &'a Document,
    pub tab: &'a DocTab,
    pub m: &'a mut dyn Measure,
    pub labels: HashMap<u64, String>,
    pub fn_numbers: HashMap<u32, u32>,
    pub page_num: u32,
    pub page_count: u32,
    pub headings: Vec<(u64, u8, String, usize)>,
    pub heading_pages: HashMap<u64, u32>,
}

impl Ctx<'_> {
    fn tokenize(&mut self, p: &Paragraph) -> (Vec<Tok>, Vec<RunStyle>) {
        let mut toks = Vec::new();
        let mut styles = Vec::new();
        let mut off = 0usize;
        for (ri, run) in p.runs.iter().enumerate() {
            let rc = self.doc.resolve_char(p, Some(&run.props));
            let rev = run.rev.as_ref().map(|r| (r.kind, r.author.clone()));
            styles.push(RunStyle { rc: rc.clone(), link: run.link.clone(), comments: run.comments.clone(), rev });
            let (size, shift) = match rc.vert {
                VertAlign::Baseline => (rc.size, 0.0),
                VertAlign::Super => (rc.size * 0.65, -rc.size * 0.33),
                VertAlign::Sub => (rc.size * 0.65, rc.size * 0.15),
            };
            let font = font_of(&rc);
            let met = self.m.metrics(font);
            let asc = met.ascent * size / REF;
            let desc = (met.height - met.ascent) * size / REF;
            // line metrics use the unshifted full size
            let fasc = met.ascent * rc.size / REF;
            let fdesc = (met.height - met.ascent) * rc.size / REF;
            let _ = (asc, desc);
            if let Some(inl) = &run.inline {
                let mk = |kind: TK, xs: Vec<f32>, a: f32, d: f32, text: String| Tok {
                    kind,
                    start: off,
                    n: 1,
                    text,
                    font,
                    size,
                    xs,
                    asc: a,
                    desc: d,
                    run: ri,
                    shift,
                };
                match &**inl {
                    Inline::Image(img) => {
                        if img.wrap == Wrap::Inline {
                            toks.push(mk(TK::Image(Box::new(img.clone())), vec![0.0, img.width], img.height, fdesc * 0.3, String::new()));
                        } else {
                            toks.push(mk(TK::Float, vec![0.0, 0.0], 0.0, 0.0, String::new()));
                        }
                    }
                    Inline::FootnoteRef(id) => {
                        let num = self.fn_numbers.get(id).copied().unwrap_or(0).to_string();
                        let sz = rc.size * 0.65;
                        let mm = self.m.measure(&num, font);
                        let w = mm.width() * sz / REF;
                        let mut t = mk(TK::Text, vec![0.0, w], fasc, fdesc, num);
                        t.size = sz;
                        t.shift = -rc.size * 0.33;
                        toks.push(t);
                    }
                    Inline::PageNumber | Inline::PageCount => {
                        let s = if matches!(**inl, Inline::PageNumber) { self.page_num } else { self.page_count }.to_string();
                        let mm = self.m.measure(&s, font);
                        let w = mm.width() * size / REF;
                        toks.push(mk(TK::Text, vec![0.0, w], fasc, fdesc, s));
                    }
                    Inline::Bookmark(_) => toks.push(mk(TK::Zero('\u{2691}'), vec![0.0, 0.0], fasc, fdesc, String::new())),
                    Inline::Equation(src) => {
                        let disp = crate::equation::display_text(src);
                        let mm = self.m.measure(&disp, FontKey { fam: 5, bold: false, italic: true });
                        let w = mm.width() * size / REF + 4.0;
                        toks.push(mk(TK::Equation(src.clone()), vec![0.0, w], fasc, fdesc, disp));
                    }
                    Inline::HRule => toks.push(mk(TK::Rule, vec![0.0, 0.0], fasc, fdesc, String::new())),
                    Inline::PageBreak => toks.push(mk(TK::PageBreak, vec![0.0, 0.0], fasc, fdesc, String::new())),
                    Inline::ColumnBreak => toks.push(mk(TK::ColBreak, vec![0.0, 0.0], fasc, fdesc, String::new())),
                }
                off += 1;
                continue;
            }
            // split text into words / spaces / tabs / newlines
            let mut cur = String::new();
            let mut cur_start = off;
            let mut cur_space: Option<bool> = None;
            let flush = |cur: &mut String, cur_start: usize, is_space: bool, toks: &mut Vec<Tok>, m: &mut dyn Measure| {
                if cur.is_empty() {
                    return;
                }
                let mm = m.measure(cur, font);
                toks.push(Tok {
                    kind: if is_space { TK::Space } else { TK::Text },
                    start: cur_start,
                    n: cur.chars().count(),
                    text: std::mem::take(cur),
                    font,
                    size,
                    xs: scaled(&mm, size),
                    asc: fasc,
                    desc: fdesc,
                    run: ri,
                    shift,
                });
            };
            for ch in run.text.chars() {
                match ch {
                    '\t' | '\n' | '\u{b}' => {
                        flush(&mut cur, cur_start, cur_space.unwrap_or(false), &mut toks, self.m);
                        toks.push(Tok {
                            kind: if ch == '\t' { TK::Tab } else { TK::Newline },
                            start: off,
                            n: 1,
                            text: String::new(),
                            font,
                            size,
                            xs: vec![0.0, 0.0],
                            asc: fasc,
                            desc: fdesc,
                            run: ri,
                            shift,
                        });
                        off += 1;
                        cur_start = off;
                        cur_space = None;
                    }
                    _ => {
                        let sp = ch == ' ';
                        if cur_space.is_some() && cur_space != Some(sp) {
                            flush(&mut cur, cur_start, cur_space.unwrap_or(false), &mut toks, self.m);
                            cur_start = off;
                        }
                        cur_space = Some(sp);
                        cur.push(ch);
                        off += 1;
                    }
                }
            }
            flush(&mut cur, cur_start, cur_space.unwrap_or(false), &mut toks, self.m);
        }
        (toks, styles)
    }

    fn mark_metrics(&mut self, p: &Paragraph) -> (f32, f32, FontKey, f32) {
        let rc = self.doc.resolve_char(p, p.runs.last().map(|r| &r.props));
        let font = font_of(&rc);
        let met = self.m.metrics(font);
        (met.ascent * rc.size / REF, (met.height - met.ascent) * rc.size / REF, font, rc.size)
    }
}

// ---------------------------------------------------------------- line breaking

struct Draft {
    a: usize,
    b: usize,
    width: f32,
    asc: f32,
    desc: f32,
    img_h: f32,
    newline: bool,
    page_break: bool,
    rule: bool,
    /// widths of tabs resolved during breaking (token index -> width)
    tabs: Vec<(usize, f32)>,
}

struct Breaker {
    toks: Vec<Tok>,
    i: usize,
    done: bool,
    trailing_break: bool,
}

impl Breaker {
    fn breakable_before(&self, j: usize) -> bool {
        if j == 0 {
            return false;
        }
        let prev = &self.toks[j - 1].kind;
        let cur = &self.toks[j].kind;
        matches!(prev, TK::Space | TK::Tab | TK::Image(_) | TK::Equation(_)) || matches!(cur, TK::Image(_) | TK::Tab | TK::Equation(_))
            || (matches!(prev, TK::Text) && self.toks[j - 1].text.ends_with(['-', '/', '\u{2014}']))
    }

    /// Produce the next line given available width; `x0` is where the line starts (for tabs).
    fn next(&mut self, avail: f32, x0_rel: f32) -> Option<Draft> {
        if self.done {
            return None;
        }
        if self.i >= self.toks.len() {
            self.done = true;
            if self.i == 0 || self.trailing_break {
                self.trailing_break = false;
                let i = self.i;
                return Some(Draft { a: i, b: i, width: 0.0, asc: 0.0, desc: 0.0, img_h: 0.0, newline: false, page_break: false, rule: false, tabs: vec![] });
            }
            return None;
        }
        let a = self.i;
        let mut w = 0.0f32;
        let mut last_break: Option<(usize, f32)> = None;
        let mut j = a;
        let mut newline = false;
        let mut page_break = false;
        let mut rule = false;
        let mut tabs = Vec::new();
        while j < self.toks.len() {
            if j > a && self.breakable_before(j) {
                last_break = Some((j, w));
            }
            let t = &self.toks[j];
            match &t.kind {
                TK::Newline => {
                    j += 1;
                    newline = true;
                    break;
                }
                TK::PageBreak | TK::ColBreak => {
                    j += 1;
                    page_break = true;
                    break;
                }
                TK::Rule => {
                    if j > a {
                        break;
                    }
                    j += 1;
                    rule = true;
                    break;
                }
                TK::Space => {
                    w += t.w();
                    j += 1;
                    continue;
                }
                TK::Tab => {
                    let pos = x0_rel + w;
                    let next = ((pos + 0.01) / TAB_STOP).floor() * TAB_STOP + TAB_STOP;
                    let tw = (next - pos).max(2.0);
                    if w + tw > avail && j > a {
                        // tab wraps to next line
                        break;
                    }
                    tabs.push((j, tw));
                    w += tw;
                    j += 1;
                    continue;
                }
                _ => {}
            }
            let tw = t.w();
            if w + tw > avail + 0.01 && j > a {
                if let Some((b, bw)) = last_break {
                    if b > a {
                        j = b;
                        w = bw;
                        tabs.retain(|(k, _)| *k < b);
                        break;
                    }
                }
                // no break opportunity: split this token by characters
                if matches!(t.kind, TK::Text) && t.n > 1 {
                    let room = avail - w;
                    let mut k = 0;
                    while k + 1 < t.xs.len() && t.xs[k + 1] <= room {
                        k += 1;
                    }
                    if k == 0 && j == a {
                        k = 1;
                    }
                    if k > 0 {
                        self.split_tok(j, k);
                        w += self.toks[j].w();
                        j += 1;
                    }
                }
                break;
            }
            if tw > avail && j == a && matches!(t.kind, TK::Text) && t.n > 1 {
                let mut k = 0;
                while k + 1 < t.xs.len() && t.xs[k + 1] <= avail {
                    k += 1;
                }
                let k = k.max(1);
                if k < t.n {
                    self.split_tok(j, k);
                    w += self.toks[j].w();
                    j += 1;
                    break;
                }
            }
            w += tw;
            j += 1;
        }
        self.i = j;
        if j >= self.toks.len() {
            if newline || page_break {
                self.trailing_break = true;
            } else {
                self.done = true;
            }
        }
        // trailing spaces don't count
        let mut width = w;
        let mut k = j;
        while k > a && matches!(self.toks[k - 1].kind, TK::Space | TK::Newline | TK::PageBreak | TK::ColBreak) {
            if matches!(self.toks[k - 1].kind, TK::Space) {
                width -= self.toks[k - 1].w();
            }
            k -= 1;
        }
        let mut asc = 0.0f32;
        let mut desc = 0.0f32;
        let mut img_h = 0.0f32;
        for t in &self.toks[a..j] {
            match &t.kind {
                TK::Image(img) => img_h = img_h.max(img.height),
                TK::Float | TK::Zero(_) => {}
                _ => {
                    asc = asc.max(t.asc);
                    desc = desc.max(t.desc);
                }
            }
        }
        Some(Draft { a, b: j, width, asc, desc, img_h, newline, page_break, rule, tabs })
    }

    fn split_tok(&mut self, j: usize, k: usize) {
        let t = self.toks[j].clone();
        let byte = t.text.char_indices().nth(k).map(|(b, _)| b).unwrap_or(t.text.len());
        let base = t.xs[k];
        let mut a = t.clone();
        a.text = t.text[..byte].to_string();
        a.n = k;
        a.xs = t.xs[..=k].to_vec();
        let mut b = t.clone();
        b.text = t.text[byte..].to_string();
        b.n = t.n - k;
        b.start = t.start + k;
        b.xs = t.xs[k..].iter().map(|x| x - base).collect();
        self.toks[j] = a;
        self.toks.insert(j + 1, b);
    }

    fn rewind(&mut self, d: &Draft) {
        self.i = d.a;
        self.done = false;
        if d.a == d.b && d.a >= self.toks.len() && d.a > 0 {
            self.trailing_break = true;
        }
    }
}

// ---------------------------------------------------------------- list labels

pub const BULLET_PRESETS: [[&str; 3]; 7] = [
    ["\u{25CF}", "\u{25CB}", "\u{25A0}"],
    ["\u{2756}", "\u{27A2}", "\u{25A0}"],
    ["\u{2794}", "\u{25C6}", "\u{25CF}"],
    ["\u{2605}", "\u{25CB}", "\u{25A0}"],
    ["\u{27A2}", "\u{25CB}", "\u{25A0}"],
    ["\u{2713}", "\u{25CF}", "\u{25A0}"],
    ["-", "\u{25CB}", "\u{25A0}"],
];

pub const NUMBER_PRESETS: [&str; 6] = ["1. a. i.", "1) a) i)", "01. a. i.", "A. a. i.", "I. A. 1.", "1. 1.1. 1.1.1."];

fn roman(mut n: u32, upper: bool) -> String {
    let t = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
    let mut s = String::new();
    for (v, r) in t {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    if upper { s.to_uppercase() } else { s }
}

fn alpha(n: u32, upper: bool) -> String {
    let mut n = n.max(1) - 1;
    let mut s = String::new();
    loop {
        let c = (b'a' + (n % 26) as u8) as char;
        s.insert(0, c);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    if upper { s.to_uppercase() } else { s }
}

pub fn number_label(preset: u8, level: u8, counters: &[u32]) -> String {
    let n = counters[level as usize];
    let lv = level % 3;
    match preset {
        1 => match lv {
            0 => format!("{n})"),
            1 => format!("{})", alpha(n, false)),
            _ => format!("{})", roman(n, false)),
        },
        2 => match lv {
            0 => format!("{n:02}."),
            1 => format!("{}.", alpha(n, false)),
            _ => format!("{}.", roman(n, false)),
        },
        3 => match lv {
            0 => format!("{}.", alpha(n, true)),
            1 => format!("{}.", alpha(n, false)),
            _ => format!("{}.", roman(n, false)),
        },
        4 => match lv {
            0 => format!("{}.", roman(n, true)),
            1 => format!("{}.", alpha(n, true)),
            _ => format!("{n}."),
        },
        5 => {
            let parts: Vec<String> = counters[..=level as usize].iter().map(|c| c.max(&1).to_string()).collect();
            format!("{}.", parts.join("."))
        }
        _ => match lv {
            0 => format!("{n}."),
            1 => format!("{}.", alpha(n, false)),
            _ => format!("{}.", roman(n, false)),
        },
    }
}

/// Compute list labels for every list paragraph of the given blocks.
pub fn compute_labels(doc: &Document, blocks: &[Block], out: &mut HashMap<u64, String>) {
    let mut counters: HashMap<u32, [u32; 9]> = HashMap::new();
    let mut visit = |p: &Paragraph| {
        if let Some(li) = &p.list {
            let def = doc.lists.get(&li.list);
            let kind = def.map(|d| d.kind).unwrap_or(ListKind::Bullet);
            let preset = def.map(|d| d.preset).unwrap_or(0);
            let lvl = (li.level as usize).min(8);
            let c = counters.entry(li.list).or_insert_with(|| {
                let mut c = [0; 9];
                c[0] = def.and_then(|d| d.start).unwrap_or(1).saturating_sub(1);
                c
            });
            c[lvl] += 1;
            for d in c.iter_mut().skip(lvl + 1) {
                *d = 0;
            }
            let label = match kind {
                ListKind::Bullet => BULLET_PRESETS[(preset as usize).min(6)][lvl % 3].to_string(),
                ListKind::Numbered => number_label(preset, lvl as u8, &c[..]),
                ListKind::Check => String::new(),
            };
            out.insert(p.id, label);
        }
    };
    crate::model::ops::for_each_para(blocks, &mut visit);
}

// ---------------------------------------------------------------- paragraph -> lines (free layout)

pub struct Placed {
    pub lines: Vec<LineBox>,
    pub decos: Vec<Deco>,
    pub images: Vec<PlacedImage>,
    pub tables: Vec<PlacedTable>,
    pub height: f32,
}

impl Placed {
    fn new() -> Placed {
        Placed { lines: vec![], decos: vec![], images: vec![], tables: vec![], height: 0.0 }
    }
    fn shift(&mut self, dx: f32, dy: f32, page: usize) {
        for l in &mut self.lines {
            l.x += dx;
            l.y += dy;
            l.baseline += dy;
            l.text_x += dx;
            l.area_l += dx;
            l.area_r += dx;
            l.page = page;
            for f in &mut l.frags {
                f.x += dx;
            }
            if let Some(f) = &mut l.label {
                f.x += dx;
            }
        }
        for d in &mut self.decos {
            match d {
                Deco::Fill { page: pg, x, y, .. } => {
                    *x += dx;
                    *y += dy;
                    *pg = page;
                }
                Deco::Line { page: pg, x0, y0, x1, y1, .. } => {
                    *x0 += dx;
                    *x1 += dx;
                    *y0 += dy;
                    *y1 += dy;
                    *pg = page;
                }
            }
        }
        for i in &mut self.images {
            i.x += dx;
            i.y += dy;
            i.page = page;
        }
        for t in &mut self.tables {
            t.x += dx;
            for c in &mut t.col_x {
                *c += dx;
            }
            for r in &mut t.rows {
                r.1 += dy;
            }
            t.page = page;
        }
    }
    fn append(&mut self, o: Placed) {
        self.lines.extend(o.lines);
        self.decos.extend(o.decos);
        self.images.extend(o.images);
        self.tables.extend(o.tables);
    }
}

impl Ctx<'_> {
    /// Build a LineBox from a draft.
    #[allow(clippy::too_many_arguments)]
    fn build_line(
        &mut self,
        br: &Breaker,
        styles: &[RunStyle],
        d: &Draft,
        p: &Paragraph,
        rp: &ResolvedPara,
        story: Story,
        pidx: PIdx,
        left: f32,
        avail: f32,
        y: f32,
        first: bool,
        last: bool,
        label: Option<&str>,
        mark: (f32, f32, FontKey, f32),
    ) -> LineBox {
        let (mut asc, mut desc) = (d.asc, d.desc);
        if asc == 0.0 && desc == 0.0 {
            asc = mark.0;
            desc = mark.1;
        }
        let text_h = asc + desc;
        let mut h = text_h * rp.line_spacing;
        let mut baseline = y + h - desc - (text_h * (rp.line_spacing - 1.0)).max(0.0) * 0.0;
        // place extra spacing above the text, like Google Docs
        if d.img_h > 0.0 {
            let ih = d.img_h + desc;
            if ih > h {
                h = ih;
            }
            baseline = y + h - desc;
        }
        if d.rule {
            h = h.max(12.0);
        }
        // alignment
        let extra = (avail - d.width).max(0.0);
        let justify = rp.align == Align::Justify && !last && !d.newline && !d.page_break;
        let mut x = left
            + match rp.align {
                Align::Center => extra / 2.0,
                Align::Right => extra,
                _ => 0.0,
            };
        let n_spaces = if justify {
            // spaces not at line end
            let mut e = d.b;
            while e > d.a && matches!(br.toks[e - 1].kind, TK::Space) {
                e -= 1;
            }
            br.toks[d.a..e].iter().filter(|t| matches!(t.kind, TK::Space)).count()
        } else {
            0
        };
        let space_extra = if n_spaces > 0 { extra / n_spaces as f32 } else { 0.0 };
        let mut frags: Vec<Frag> = Vec::new();
        let start = br.toks.get(d.a).map(|t| t.start).unwrap_or(if d.a > 0 { p.len() } else { 0 });
        let text_x = x;
        for (k, t) in br.toks[d.a..d.b].iter().enumerate() {
            let ti = d.a + k;
            let st = &styles[t.run.min(styles.len().saturating_sub(1))];
            let rc = &st.rc;
            let mut xs = t.xs.clone();
            let kind = match &t.kind {
                TK::Text => FragKind::Text,
                TK::Space => {
                    if space_extra > 0.0 && ti < d.b {
                        let n = xs.len() - 1;
                        for (i, v) in xs.iter_mut().enumerate() {
                            *v += space_extra * i as f32 / n.max(1) as f32;
                        }
                    }
                    FragKind::Space
                }
                TK::Tab => {
                    let w = d.tabs.iter().find(|(j, _)| *j == ti).map(|(_, w)| *w).unwrap_or(0.0);
                    xs = vec![0.0, w];
                    FragKind::Tab
                }
                TK::Newline => FragKind::Marker('\u{21B5}'),
                TK::PageBreak | TK::ColBreak => FragKind::Marker('\u{2193}'),
                TK::Zero(c) => FragKind::Marker(*c),
                TK::Float => FragKind::Marker('\u{2693}'),
                TK::Image(img) => FragKind::Image(img.clone()),
                TK::Rule => {
                    xs = vec![0.0, avail];
                    FragKind::Rule
                }
                TK::Equation(s) => FragKind::Equation(s.clone()),
            };
            let w = *xs.last().unwrap_or(&0.0);
            let is_ins = st.rev.as_ref().map(|r| r.0 == RevKind::Insert).unwrap_or(false);
            let is_del = st.rev.as_ref().map(|r| r.0 == RevKind::Delete).unwrap_or(false);
            let color = if st.link.is_some() && rc.color == Rgb::BLACK { Rgb(0x11, 0x55, 0xCC) } else { rc.color };
            // merge with previous text frag of same style
            let can_merge = matches!(kind, FragKind::Text | FragKind::Space)
                && space_extra == 0.0
                && frags.last().map(|f: &Frag| {
                    matches!(f.kind, FragKind::Text | FragKind::Space)
                        && f.font == t.font
                        && f.size == t.size
                        && f.color == color
                        && f.shift == t.shift
                        && f.underline == (rc.underline || st.link.is_some() || is_ins)
                        && f.strike == (rc.strike || is_del)
                        && f.highlight == rc.highlight
                        && f.link == st.link
                        && f.comments == st.comments
                        && f.rev == st.rev
                        && f.start + f.n == t.start
                }).unwrap_or(false);
            if can_merge {
                let f = frags.last_mut().unwrap();
                let base = f.w;
                f.xs.extend(xs[1..].iter().map(|v| v + base));
                f.w += w;
                f.n += t.n;
                f.text.push_str(&t.text);
                if matches!(kind, FragKind::Text) {
                    f.kind = FragKind::Text;
                }
            } else {
                frags.push(Frag {
                    x,
                    w,
                    start: t.start,
                    n: t.n,
                    xs,
                    text: t.text.clone(),
                    font: t.font,
                    size: t.size,
                    color,
                    underline: rc.underline || st.link.is_some() || is_ins,
                    strike: rc.strike || is_del,
                    highlight: rc.highlight,
                    shift: t.shift,
                    asc: t.asc,
                    desc: t.desc,
                    kind,
                    link: st.link.clone(),
                    comments: st.comments.clone(),
                    rev: st.rev.clone(),
                });
            }
            x += w;
        }
        let end = br.toks.get(d.b.saturating_sub(1)).filter(|_| d.b > d.a).map(|t| t.start + t.n).unwrap_or(start);
        let end = if last { p.len() } else { end };
        // list label
        let label_frag = if first {
            label.map(|lab| {
                let rc = self.doc.resolve_char(p, p.runs.first().map(|r| &r.props));
                let font = FontKey { bold: rc.bold, italic: false, fam: font_of(&rc).fam };
                let checklist = p.list.as_ref().and_then(|l| self.doc.lists.get(&l.list)).map(|d| d.kind == ListKind::Check).unwrap_or(false);
                let m = self.m.measure(lab, font);
                let w = if checklist { rc.size * 1.1 } else { m.width() * rc.size / REF };
                let lx = left + rp.indent_first.min(0.0);
                let lx = if rp.indent_first < 0.0 { lx } else { left - 18.0 };
                Frag {
                    x: lx,
                    w,
                    start: 0,
                    n: 0,
                    xs: vec![0.0, w],
                    text: lab.to_string(),
                    font,
                    size: rc.size,
                    color: rc.color,
                    underline: false,
                    strike: false,
                    highlight: None,
                    shift: 0.0,
                    asc,
                    desc,
                    kind: if checklist { FragKind::Check(p.list.as_ref().map(|l| l.checked).unwrap_or(false)) } else { FragKind::Label },
                    link: None,
                    comments: vec![],
                    rev: None,
                }
            })
        } else {
            None
        };
        LineBox {
            page: 0,
            story,
            pidx,
            para_id: p.id,
            kind: LineKind::Para,
            x: left,
            y,
            w: avail,
            h,
            baseline,
            start,
            end,
            text_x,
            frags,
            label: label_frag,
            last_in_para: last,
            area_l: left,
            area_r: left + avail,
        }
    }

    /// Free (unpaginated) layout of a paragraph at width, starting y=0.
    fn para_free(&mut self, p: &Paragraph, story: Story, pidx: PIdx, width: f32) -> Placed {
        let rp = self.doc.resolve_para(p);
        let (toks, styles) = self.tokenize(p);
        let mark = self.mark_metrics(p);
        let mut br = Breaker { toks, i: 0, done: false, trailing_break: false };
        let mut out = Placed::new();
        let mut y = rp.space_before;
        let label = self.labels.get(&p.id).cloned();
        let mut first = true;
        let left_base = rp.indent_left;
        while let Some(d) = {
            let l = if first { left_base + rp.indent_first } else { left_base };
            let avail = (width - l - rp.indent_right).max(10.0);
            br.next(avail, l)
        } {
            let l = if first { left_base + rp.indent_first } else { left_base };
            let avail = (width - l - rp.indent_right).max(10.0);
            let last = br.done;
            let line = self.build_line(&br, &styles, &d, p, &rp, story, pidx, l, avail, y, first, last, label.as_deref(), mark);
            y += line.h;
            out.lines.push(line);
            first = false;
        }
        // floating images (cells, headers, footers, footnotes): placed relative to the
        // paragraph like in the body, without text wrapping around them
        let mut off = 0;
        for r in &p.runs {
            if let Some(Inline::Image(img)) = r.inline.as_deref() {
                if img.wrap != Wrap::Inline {
                    out.images.push(PlacedImage {
                        page: 0,
                        x: img.offset.0,
                        y: rp.space_before + img.offset.1,
                        w: img.width,
                        h: img.height,
                        obj: img.clone(),
                        story,
                        pidx,
                        off,
                        behind: img.wrap == Wrap::Behind,
                    });
                }
            }
            off += r.len();
        }
        y += rp.space_after;
        if let Some(bg) = rp.shading {
            out.decos.insert(0, Deco::Fill { page: 0, x: rp.indent_left, y: rp.space_before, w: width - rp.indent_left - rp.indent_right, h: y - rp.space_before - rp.space_after, color: bg });
        }
        out.height = y;
        out
    }

    /// Free layout of a list of blocks (cells, headers, footnotes).
    pub fn blocks_free(&mut self, blocks: &[Block], story: Story, base: impl Fn(usize) -> PIdx + Copy, width: f32) -> Placed {
        let mut out = Placed::new();
        let mut y = 0.0;
        for (i, b) in blocks.iter().enumerate() {
            match b {
                Block::Para(p) => {
                    let mut pl = self.para_free(p, story, base(i), width);
                    let h = pl.height;
                    pl.shift(0.0, y, 0);
                    out.append(pl);
                    y += h;
                }
                Block::Table(t) if story != Story::Body || true => {
                    let mut ty = 0.0;
                    let mut tp = Placed::new();
                    let mut rows = Vec::new();
                    let col_x = table_col_x(t, 0.0, width);
                    let floors = self.span_floors(t, story, i, width);
                    for r in 0..t.rows.len() {
                        let (mut rl, rh) = self.table_row(t, r, story, i, width, floors[r]);
                        rl.shift(0.0, ty, 0);
                        rows.push((r, ty, rh));
                        tp.append(rl);
                        ty += rh;
                    }
                    tp.tables.push(PlacedTable { page: 0, story, block: i, x: col_x[0], col_x, rows });
                    tp.shift(0.0, y, 0);
                    out.append(tp);
                    y += ty;
                }
                _ => {}
            }
        }
        out.height = y;
        out
    }

    /// Lay out one table row. Returns (placed relative to row top, row height).
    /// `min_h`: extra floor for the row height (rows under a tall vertically merged cell).
    fn table_row(&mut self, t: &Table, r: usize, story: Story, block: usize, avail: f32, min_h: f32) -> (Placed, f32) {
        let col_x = table_col_x(t, 0.0, avail);
        let pad = t.cell_padding;
        let row = &t.rows[r];
        let origin = cell_origins(t);
        let mut cells = Vec::new();
        let mut h = row.min_height.max(0.0).max(min_h);
        for (c, cell) in row.cells.iter().enumerate() {
            if cell.covered {
                continue;
            }
            let span = (cell.col_span.max(1) as usize).min(t.ncols() - c.min(t.ncols() - 1));
            let x0 = col_x[c.min(col_x.len() - 1)];
            let x1 = col_x[(c + span).min(col_x.len() - 1)];
            let w = (x1 - x0 - 2.0 * pad).max(4.0);
            let bl = block;
            let mut pl = self.blocks_free(&cell.blocks, story, move |bi| PIdx::in_cell(bl, r, c, bi), w);
            let ch = pl.height + 2.0 * pad;
            // a cell spanning rows gets its height from all of them (see `span_floors`)
            if cell.row_span <= 1 {
                h = h.max(ch);
            }
            pl.shift(x0 + pad, pad, 0);
            cells.push((c, x0, x1, ch, pl, cell.bg, cell.v_align, cell.row_span > 1));
        }
        let mut out = Placed::new();
        // cells covered by a merge that started in an earlier row continue its background
        for c in 0..row.cells.len() {
            if let Some((or, oc)) = origin.get(r).and_then(|v| v.get(c)).copied().flatten() {
                if or < r {
                    if let Some(bg) = t.rows[or].cells[oc].bg {
                        let (x0, x1) = (col_x[c.min(col_x.len() - 1)], col_x[(c + 1).min(col_x.len() - 1)]);
                        out.decos.push(Deco::Fill { page: 0, x: x0, y: 0.0, w: x1 - x0, h, color: bg });
                    }
                }
            }
        }
        for (_c, x0, x1, ch, mut pl, bg, va, multi_row) in cells {
            if let Some(bg) = bg {
                out.decos.push(Deco::Fill { page: 0, x: x0, y: 0.0, w: x1 - x0, h, color: bg });
            }
            let dy = if multi_row {
                0.0
            } else {
                match va {
                    VAlign::Top => 0.0,
                    VAlign::Middle => (h - ch) / 2.0,
                    VAlign::Bottom => h - ch,
                }
            };
            pl.shift(0.0, dy.max(0.0), 0);
            out.append(pl);
        }
        // borders: no line through a merged area
        if t.border_width > 0.0 {
            let bw = t.border_width;
            let bc = t.border_color;
            let right = *col_x.last().unwrap();
            let covered_from_above = |rr: usize, c: usize| origin.get(rr).and_then(|v| v.get(c)).copied().flatten().map(|(or, _)| or < rr).unwrap_or(false);
            let ncells = row.cells.len();
            for c in 0..ncells {
                let (x0, x1) = (col_x[c.min(col_x.len() - 1)], col_x[(c + 1).min(col_x.len() - 1)]);
                if !covered_from_above(r, c) {
                    out.decos.push(Deco::Line { page: 0, x0, y0: 0.0, x1, y1: 0.0, width: bw, color: bc, dashed: false });
                }
                if !(r + 1 < t.rows.len() && covered_from_above(r + 1, c)) {
                    out.decos.push(Deco::Line { page: 0, x0, y0: h, x1, y1: h, width: bw, color: bc, dashed: false });
                }
                // left edge of a cell: not inside a horizontal merge
                let inner = origin.get(r).and_then(|v| v.get(c)).copied().flatten().map(|(_, oc)| oc < c).unwrap_or(false);
                if !inner || c == 0 {
                    out.decos.push(Deco::Line { page: 0, x0, y0: 0.0, x1: x0, y1: h, width: bw, color: bc, dashed: false });
                }
            }
            out.decos.push(Deco::Line { page: 0, x0: right, y0: 0.0, x1: right, y1: h, width: bw, color: bc, dashed: false });
        }
        out.height = h;
        (out, h)
    }

    /// Height floors per row so that each vertically merged cell fits in the rows it
    /// spans (the missing height goes to the last of them). Empty without such cells.
    fn span_floors(&mut self, t: &Table, story: Story, block: usize, avail: f32) -> Vec<f32> {
        let spans: Vec<(usize, usize, usize)> = t
            .rows
            .iter()
            .enumerate()
            .flat_map(|(r, row)| row.cells.iter().enumerate().filter(|(_, c)| !c.covered && c.row_span > 1).map(move |(c, cell)| (r, c, cell.row_span as usize)))
            .collect();
        let mut floors = vec![0.0f32; t.rows.len()];
        if spans.is_empty() {
            return floors;
        }
        let natural: Vec<f32> = (0..t.rows.len()).map(|r| self.table_row(t, r, story, block, avail, 0.0).1).collect();
        let col_x = table_col_x(t, 0.0, avail);
        let pad = t.cell_padding;
        let mut heights = natural.clone();
        for (r, c, rs) in spans {
            let rs = rs.min(t.rows.len() - r);
            let cell = &t.rows[r].cells[c];
            let span = (cell.col_span.max(1) as usize).min(t.ncols() - c.min(t.ncols() - 1));
            let w = (col_x[(c + span).min(col_x.len() - 1)] - col_x[c.min(col_x.len() - 1)] - 2.0 * pad).max(4.0);
            let ch = self.blocks_free(&cell.blocks, story, move |bi| PIdx::in_cell(block, r, c, bi), w).height + 2.0 * pad;
            let have: f32 = heights[r..r + rs].iter().sum();
            if ch > have {
                let last = r + rs - 1;
                heights[last] += ch - have;
                floors[last] = heights[last];
            }
        }
        floors
    }
}

/// For every cell, the (row, col) of the merged area covering it, if any.
fn cell_origins(t: &Table) -> Vec<Vec<Option<(usize, usize)>>> {
    let mut v: Vec<Vec<Option<(usize, usize)>>> = t.rows.iter().map(|r| vec![None; r.cells.len()]).collect();
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate() {
            if cell.covered || (cell.row_span <= 1 && cell.col_span <= 1) {
                continue;
            }
            for rr in r..(r + cell.row_span.max(1) as usize).min(t.rows.len()) {
                for cc in c..(c + cell.col_span.max(1) as usize).min(v[rr].len()) {
                    if (rr, cc) != (r, c) {
                        v[rr][cc] = Some((r, c));
                    }
                }
            }
        }
    }
    v
}

pub fn table_col_x(t: &Table, left: f32, avail: f32) -> Vec<f32> {
    let total = t.width();
    let scale = if total > avail + 0.5 { avail / total } else { 1.0 };
    let tw = total * scale;
    let mut x = left
        + t.indent
        + match t.align {
            Align::Center => (avail - tw) / 2.0,
            Align::Right => avail - tw,
            _ => 0.0,
        };
    let mut v = vec![x];
    for w in &t.col_widths {
        x += w * scale;
        v.push(x);
    }
    v
}

// ---------------------------------------------------------------- paginated body flow

struct Excl {
    page: usize,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    full: bool,
}

struct Flow {
    out: DocLayout,
    page: usize,
    y: f32,
    excl: Vec<Excl>,
    fn_h: f32,
    fn_on_page: Vec<u32>,
    sec: usize,
    hf_h: HashMap<(usize, bool, bool), f32>,
    pageless: bool,
}

/// Display numbers for footnote references, in body order (id -> 1-based number).
pub fn footnote_numbers(blocks: &[Block]) -> HashMap<u32, u32> {
    let mut fn_numbers = HashMap::new();
    let mut n = 0;
    crate::model::ops::for_each_para(blocks, &mut |p| {
        for r in &p.runs {
            if let Some(i) = &r.inline {
                if let Inline::FootnoteRef(id) = **i {
                    if !fn_numbers.contains_key(&id) {
                        n += 1;
                        fn_numbers.insert(id, n);
                    }
                }
            }
        }
    });
    fn_numbers
}

pub fn layout_tab(doc: &Document, tab_idx: usize, m: &mut dyn Measure, opts: &LayoutOpts) -> DocLayout {
    let tab = &doc.tabs[tab_idx.min(doc.tabs.len() - 1)];
    let mut labels = HashMap::new();
    compute_labels(doc, &tab.blocks, &mut labels);
    for fnb in tab.footnotes.values() {
        compute_labels(doc, fnb, &mut labels);
    }
    for (_, s) in tab.sections() {
        for hf in [&s.header, &s.header_first, &s.footer, &s.footer_first].into_iter().flatten() {
            compute_labels(doc, &hf.blocks, &mut labels);
        }
    }
    // footnote numbering in body order
    let fn_numbers = footnote_numbers(&tab.blocks);
    // headings for TOC
    let mut headings = Vec::new();
    for (bi, b) in tab.blocks.iter().enumerate() {
        if let Block::Para(p) = b {
            if let Some(l) = p.style.outline_level() {
                if p.style != StyleId::Title {
                    let t = p.plain_text();
                    if !t.trim().is_empty() {
                        headings.push((p.id, l, t, bi));
                    }
                }
            }
        }
    }
    let mut ctx = Ctx {
        doc,
        tab,
        m,
        labels,
        fn_numbers: fn_numbers.clone(),
        page_num: 1,
        page_count: 1,
        headings,
        heading_pages: opts.prev_heading_pages.clone(),
    };
    let sections: Vec<Section> = tab.sections().into_iter().map(|(_, s)| s.clone()).collect();
    let mut flow = Flow {
        out: DocLayout::default(),
        page: 0,
        y: 0.0,
        excl: vec![],
        fn_h: 0.0,
        fn_on_page: vec![],
        sec: 0,
        hf_h: HashMap::new(),
        pageless: opts.pageless,
    };
    flow.out.footnote_numbers = fn_numbers;
    // measure header/footer heights per section
    for (si, s) in sections.iter().enumerate() {
        for header in [true, false] {
            for first in [false, true] {
                let kind = if first && s.different_first { HfKind::First } else { HfKind::Default };
                if let Some(hf) = effective_hf(&sections, si, header, kind) {
                    let story = if header { Story::Header { section: hf.0 as u16, kind } } else { Story::Footer { section: hf.0 as u16, kind } };
                    let pl = ctx.blocks_free(&hf.1.blocks, story, PIdx::top, s.content_width());
                    flow.hf_h.insert((si, header, first), pl.height);
                }
            }
        }
    }
    new_page(&mut flow, &sections, &opts, true);
    let mut sec_idx = 0;
    for (bi, b) in tab.blocks.iter().enumerate() {
        match b {
            Block::Para(p) => {
                if !opts.pageless {
                    keep_break(&mut ctx, &mut flow, &sections, opts, p, tab.blocks.get(bi + 1));
                }
                place_para(&mut ctx, &mut flow, &sections, opts, p, Story::Body, PIdx::top(bi))
            }
            Block::Table(t) => place_table(&mut ctx, &mut flow, &sections, opts, t, bi),
            Block::Toc(toc) => place_toc(&mut ctx, &mut flow, &sections, opts, toc, bi),
            Block::SectionBreak(sb) => {
                flow.out.block_pos.insert(bi, (flow.page, flow.y));
                sec_idx += 1;
                flow.sec = sec_idx;
                if !opts.pageless && sb.kind == BreakKind::NextPage {
                    finish_page(&mut ctx, &mut flow);
                    new_page(&mut flow, &sections, opts, true);
                }
                let pg = &flow.out.pages[flow.page];
                let mark = LineBox {
                    page: flow.page,
                    story: Story::Body,
                    pidx: PIdx::top(bi),
                    para_id: 0,
                    kind: LineKind::SectionMark(bi),
                    x: pg.left,
                    y: flow.y,
                    w: pg.right - pg.left,
                    h: 0.0,
                    baseline: flow.y,
                    start: 0,
                    end: 0,
                    text_x: pg.left,
                    frags: vec![],
                    label: None,
                    last_in_para: true,
                    area_l: pg.left,
                    area_r: pg.right,
                };
                push_line(&mut flow.out, mark);
            }
        }
    }
    finish_page(&mut ctx, &mut flow);
    // headers / footers with real page numbers
    // NUMPAGES is the number of pages, whatever number the first one shows
    ctx.page_count = flow.out.pages.len() as u32;
    if !opts.pageless {
        for pi in 0..flow.out.pages.len() {
            let pg = flow.out.pages[pi].clone();
            ctx.page_num = pg.number;
            let s = &sections[pg.section.min(sections.len() - 1)];
            let first = pg.first_of_section && s.different_first;
            let kind = if first { HfKind::First } else { HfKind::Default };
            for header in [true, false] {
                if let Some((owner, hf)) = effective_hf(&sections, pg.section, header, kind) {
                    let story = if header { Story::Header { section: owner as u16, kind } } else { Story::Footer { section: owner as u16, kind } };
                    let mut pl = ctx.blocks_free(&hf.blocks, story, PIdx::top, pg.right - pg.left);
                    let y = if header { s.header_margin } else { pg.h - s.footer_margin - pl.height };
                    pl.shift(pg.left, y, pi);
                    for l in pl.lines {
                        push_line(&mut flow.out, l);
                    }
                    flow.out.decos.extend(pl.decos);
                    flow.out.images.extend(pl.images);
                    flow.out.tables.extend(pl.tables);
                }
            }
        }
    }
    flow.out.heading_pages = ctx.heading_pages.clone();
    let mut page_lines = vec![Vec::new(); flow.out.pages.len()];
    for (i, l) in flow.out.lines.iter().enumerate() {
        if let Some(v) = page_lines.get_mut(l.page) {
            v.push(i);
        }
    }
    flow.out.page_lines = page_lines;
    flow.out
}

/// Header/footer content that applies to section `si` (following "link to previous").
fn effective_hf(sections: &[Section], si: usize, header: bool, kind: HfKind) -> Option<(usize, &HeaderFooter)> {
    let mut i = si as isize;
    while i >= 0 {
        let s = &sections[i as usize];
        let k = if s.different_first { kind } else { HfKind::Default };
        if let Some(h) = s.hf(header, k) {
            return Some((i as usize, h));
        }
        let linked = if header { s.header_linked } else { s.footer_linked };
        if !linked {
            return None;
        }
        i -= 1;
    }
    None
}

fn push_line(out: &mut DocLayout, l: LineBox) {
    let idx = out.lines.len();
    out.para_lines.entry((l.story, l.pidx)).or_default().push(idx);
    out.lines.push(l);
}

fn new_page(flow: &mut Flow, sections: &[Section], opts: &LayoutOpts, section_start: bool) {
    let si = flow.sec.min(sections.len() - 1);
    let s = &sections[si];
    let (w, h) = if opts.pageless { (opts.pageless_width.max(400.0), 1.0e7) } else { s.page_wh() };
    let prev_num = flow.out.pages.last().map(|p| p.number).unwrap_or(0);
    let number = if section_start { s.page_start.unwrap_or(prev_num + 1) } else { prev_num + 1 };
    let first_of_section = section_start;
    let hh = flow.hf_h.get(&(si, true, first_of_section)).copied().unwrap_or(0.0);
    let fh = flow.hf_h.get(&(si, false, first_of_section)).copied().unwrap_or(0.0);
    let (left, right) = if opts.pageless {
        let tw = (w - 2.0 * 72.0).min(720.0);
        ((w - tw) / 2.0, (w + tw) / 2.0)
    } else {
        (s.margins.left, w - s.margins.right)
    };
    let mut top = s.margins.top;
    let mut bottom = h - s.margins.bottom;
    if !opts.pageless {
        if hh > 0.0 {
            top = top.max(s.header_margin + hh + 6.0);
        }
        if fh > 0.0 {
            bottom = bottom.min(h - s.footer_margin - fh - 6.0);
        }
    } else {
        top = 48.0;
        bottom = h;
    }
    // margins larger than the page still leave a (small) content area
    let min_content = 36.0f32.min(h);
    top = top.clamp(0.0, h - min_content);
    bottom = bottom.clamp(top + min_content, h);
    let (left, right) = if right - left < 36.0 {
        let l = left.clamp(0.0, (w - 36.0).max(0.0));
        (l, (l + 36.0).min(w))
    } else {
        (left, right)
    };
    flow.out.pages.push(PageBox {
        w,
        h,
        section: si,
        number,
        first_of_section,
        content_top: top,
        content_bottom: bottom,
        left,
        right,
        header_bottom: s.header_margin + hh,
        footer_top: h - s.footer_margin - fh,
    });
    flow.page = flow.out.pages.len() - 1;
    flow.y = top;
    flow.fn_h = 0.0;
    flow.fn_on_page.clear();
}

fn finish_page(ctx: &mut Ctx, flow: &mut Flow) {
    // place footnotes at the bottom of the page
    if flow.fn_on_page.is_empty() {
        if flow.pageless {
            let pg = &mut flow.out.pages[flow.page];
            pg.h = (flow.y + 96.0).max(800.0);
            pg.content_bottom = pg.h;
        }
        return;
    }
    let pg = flow.out.pages[flow.page].clone();
    let ids = std::mem::take(&mut flow.fn_on_page);
    let mut y = if flow.pageless { flow.y + 24.0 } else { pg.content_bottom - flow.fn_h };
    flow.out.decos.push(Deco::Line { page: flow.page, x0: pg.left, y0: y + 6.0, x1: pg.left + 144.0, y1: y + 6.0, width: 0.75, color: Rgb(0, 0, 0), dashed: false });
    y += 12.0;
    for id in ids {
        if let Some(blocks) = ctx.tab.footnotes.get(&id) {
            let num = ctx.fn_numbers.get(&id).copied().unwrap_or(0);
            let mut pl = ctx.blocks_free(blocks, Story::Footnote(id), PIdx::top, pg.right - pg.left - 12.0);
            pl.shift(pg.left + 12.0, y, flow.page);
            // number label
            if let Some(first) = pl.lines.first_mut() {
                let f = first.frags.first().cloned();
                let size = f.as_ref().map(|f| f.size).unwrap_or(10.0) * 0.65;
                let font = f.as_ref().map(|f| f.font).unwrap_or(FontKey { fam: 0, bold: false, italic: false });
                let s = num.to_string();
                let w = ctx.m.measure(&s, font).width() * size / REF;
                let numf = Frag {
                    x: pg.left + 12.0 - w - 2.0,
                    w,
                    start: 0,
                    n: 0,
                    xs: vec![0.0, w],
                    text: s,
                    font,
                    size,
                    color: Rgb::BLACK,
                    underline: false,
                    strike: false,
                    highlight: None,
                    shift: -size * 0.5,
                    asc: 0.0,
                    desc: 0.0,
                    kind: FragKind::Label,
                    link: None,
                    comments: vec![],
                    rev: None,
                };
                // keep a list label the footnote's first paragraph may have
                if first.label.is_some() {
                    first.frags.insert(0, numf);
                } else {
                    first.label = Some(numf);
                }
            }
            y += pl.height;
            for l in pl.lines {
                push_line(&mut flow.out, l);
            }
            flow.out.decos.extend(pl.decos);
            flow.out.images.extend(pl.images);
        }
    }
    if flow.pageless {
        let pg = &mut flow.out.pages[flow.page];
        pg.h = (y + 96.0).max(800.0);
        pg.content_bottom = pg.h;
    }
}

fn avail_at(flow: &Flow, y: f32, h: f32, left: f32, right: f32) -> (f32, f32, Option<f32>) {
    // returns (x0, x1, push_to_y)
    let mut x0 = left;
    let mut x1 = right;
    for e in flow.excl.iter().filter(|e| e.page == flow.page) {
        if y + h > e.y0 && y < e.y1 {
            if e.full {
                return (left, right, Some(e.y1));
            }
            let lw = e.x0 - x0;
            let rw = x1 - e.x1;
            if lw >= rw {
                x1 = x1.min(e.x0);
            } else {
                x0 = x0.max(e.x1);
            }
            if x1 - x0 < 48.0 {
                return (left, right, Some(e.y1));
            }
        }
    }
    (x0, x1, None)
}

/// Start a new page before `p` when "keep lines together" or "keep with next" can't be
/// honoured on what is left of this page but could be on a fresh one.
fn keep_break(ctx: &mut Ctx, flow: &mut Flow, sections: &[Section], opts: &LayoutOpts, p: &Paragraph, next: Option<&Block>) {
    let rp = ctx.doc.resolve_para(p);
    if !(rp.keep_together || rp.keep_with_next) || rp.page_break_before {
        return;
    }
    let pg = flow.out.pages[flow.page].clone();
    if (flow.y - pg.content_top).abs() < 0.5 {
        return;
    }
    let width = pg.right - pg.left;
    let pl = ctx.para_free(p, Story::Body, PIdx::top(0), width);
    let mut need = if rp.keep_together || rp.keep_with_next { pl.height } else { 0.0 };
    if rp.keep_with_next {
        need += match next {
            Some(Block::Para(q)) => {
                let qp = ctx.doc.resolve_para(q);
                qp.space_before + ctx.para_free(q, Story::Body, PIdx::top(0), width).lines.first().map(|l| l.h).unwrap_or(0.0)
            }
            Some(Block::Table(t)) if !t.rows.is_empty() => ctx.table_row(t, 0, Story::Body, 0, width, 0.0).1,
            _ => 0.0,
        };
    }
    let avail = pg.content_bottom - flow.fn_h - flow.y;
    let full = pg.content_bottom - pg.content_top;
    if need > avail + 0.01 && need <= full {
        finish_page(ctx, flow);
        new_page(flow, sections, opts, false);
    }
}

/// Paragraph border lines for the part of a paragraph on one page.
#[allow(clippy::too_many_arguments)]
fn para_border(flow: &mut Flow, rp: &ResolvedPara, page: usize, y0: f32, y1: f32, top: bool, bottom: bool) {
    let Some(b) = &rp.border else { return };
    let pg = &flow.out.pages[page];
    let (x0, x1) = (pg.left + rp.indent_left - b.padding, pg.right - rp.indent_right + b.padding);
    let mut ln = |a: (f32, f32), c: (f32, f32)| flow.out.decos.push(Deco::Line { page, x0: a.0, y0: a.1, x1: c.0, y1: c.1, width: b.width, color: b.color, dashed: false });
    if b.top && top {
        ln((x0, y0), (x1, y0));
    }
    if b.bottom && bottom {
        ln((x0, y1), (x1, y1));
    }
    if b.left {
        ln((x0, y0), (x0, y1));
    }
    if b.right {
        ln((x1, y0), (x1, y1));
    }
}

/// Move the floating images (and their text exclusions) a paragraph placed from index
/// `img0`/`excl0` on to the current page, when its first line didn't fit where they were.
fn move_floats(flow: &mut Flow, img0: usize, excl0: usize, anchor_top: &mut f32) {
    let dy = flow.y - *anchor_top;
    let page = flow.page;
    for im in &mut flow.out.images[img0..] {
        im.page = page;
        im.y = (im.y + dy).max(0.0);
    }
    for e in &mut flow.excl[excl0..] {
        e.page = page;
        e.y0 += dy;
        e.y1 += dy;
    }
    *anchor_top = flow.y;
}

#[allow(clippy::too_many_arguments)]
fn place_para(ctx: &mut Ctx, flow: &mut Flow, sections: &[Section], opts: &LayoutOpts, p: &Paragraph, story: Story, pidx: PIdx) {
    let rp = ctx.doc.resolve_para(p);
    if rp.page_break_before && !opts.pageless && flow.y > flow.out.pages[flow.page].content_top + 0.5 {
        finish_page(ctx, flow);
        new_page(flow, sections, opts, false);
    }
    let (toks, styles) = ctx.tokenize(p);
    let mark = ctx.mark_metrics(p);
    let label = ctx.labels.get(&p.id).cloned();
    // text exclusions of earlier pages are done with
    let cur_page = flow.page;
    flow.excl.retain(|e| e.page >= cur_page);
    // floating images anchored here
    let para_top = flow.y + rp.space_before;
    let (img0, excl0) = (flow.out.images.len(), flow.excl.len());
    let mut anchor_top = para_top;
    {
        let pg = flow.out.pages[flow.page].clone();
        let mut off = 0;
        for r in &p.runs {
            if let Some(inl) = &r.inline {
                if let Inline::Image(img) = &**inl {
                    if img.wrap != Wrap::Inline {
                        let x = pg.left + img.offset.0;
                        let y = (para_top + img.offset.1).max(0.0);
                        flow.out.images.push(PlacedImage {
                            page: flow.page,
                            x,
                            y,
                            w: img.width,
                            h: img.height,
                            obj: img.clone(),
                            story,
                            pidx,
                            off,
                            behind: img.wrap == Wrap::Behind,
                        });
                        if matches!(img.wrap, Wrap::WrapText | Wrap::BreakText) {
                            flow.excl.push(Excl {
                                page: flow.page,
                                x0: x - img.margin,
                                x1: x + img.width + img.margin,
                                y0: y - img.margin,
                                y1: y + img.height + img.margin,
                                full: img.wrap == Wrap::BreakText,
                            });
                        }
                    }
                }
            }
            off += r.len();
        }
    }
    let mut br = Breaker { toks, i: 0, done: false, trailing_break: false };
    let mut first = true;
    flow.y += rp.space_before;
    // border segment on the current page: (top y, is the paragraph's first segment)
    let pad = rp.border.as_ref().map(|b| b.padding).unwrap_or(0.0);
    let mut seg = (flow.y - pad, true);
    let mut guard = 0;
    loop {
        guard += 1;
        if guard > 100_000 {
            break;
        }
        let pg = flow.out.pages[flow.page].clone();
        let left_base = pg.left + rp.indent_left;
        let lx = if first { left_base + rp.indent_first } else { left_base };
        let right = pg.right - rp.indent_right;
        let est_h = (mark.0 + mark.1) * rp.line_spacing;
        let (x0, x1, push) = avail_at(flow, flow.y, est_h, lx, right);
        if let Some(ny) = push {
            if ny > pg.content_bottom - flow.fn_h {
                if !first {
                    para_border(flow, &rp, flow.page, seg.0, flow.y + pad, seg.1, false);
                }
                finish_page(ctx, flow);
                new_page(flow, sections, opts, false);
                if first {
                    move_floats(flow, img0, excl0, &mut anchor_top);
                } else {
                    seg = (flow.y, false);
                }
            } else {
                flow.y = ny;
            }
            continue;
        }
        let avail = (x1 - x0).max(12.0);
        // default tab stops count from the margin, as in free layout
        let Some(d) = br.next(avail, x0 - pg.left) else { break };
        // footnotes referenced on this line
        let mut new_fn: Vec<u32> = Vec::new();
        for t in &br.toks[d.a..d.b] {
            if let Some(run) = p.runs.get(t.run) {
                if let Some(inl) = &run.inline {
                    if let Inline::FootnoteRef(id) = **inl {
                        if !flow.fn_on_page.contains(&id) {
                            new_fn.push(id);
                        }
                    }
                }
            }
        }
        let mut fn_add = 0.0;
        if !new_fn.is_empty() {
            if flow.fn_on_page.is_empty() {
                fn_add += 14.0;
            }
            for id in &new_fn {
                if let Some(b) = ctx.tab.footnotes.get(id) {
                    fn_add += ctx.blocks_free(b, Story::Footnote(*id), PIdx::top, pg.right - pg.left - 12.0).height;
                }
            }
        }
        let last = br.done;
        let line = ctx.build_line(&br, &styles, &d, p, &rp, story, pidx, x0, avail, flow.y, first, last, label.as_deref(), mark);
        let bottom = pg.content_bottom - flow.fn_h - fn_add;
        let at_top = (flow.y - pg.content_top).abs() < 0.5 || flow.pageless;
        if flow.y + line.h > bottom + 0.01 && !at_top && !opts.pageless {
            br.rewind(&d);
            if !first {
                para_border(flow, &rp, flow.page, seg.0, flow.y + pad, seg.1, false);
            }
            finish_page(ctx, flow);
            new_page(flow, sections, opts, false);
            if first {
                // the paragraph starts on the new page: so do its floating images
                move_floats(flow, img0, excl0, &mut anchor_top);
                seg = (flow.y - pad, true);
            } else {
                seg = (flow.y, false);
            }
            continue;
        }
        flow.fn_h += fn_add;
        flow.fn_on_page.extend(new_fn);
        let mut line = line;
        line.page = flow.page;
        flow.y += line.h;
        if first {
            if let Some(_l) = p.style.outline_level() {
                ctx.heading_pages.insert(p.id, flow.out.pages[flow.page].number);
            }
        }
        if let Some(bg) = rp.shading {
            flow.out.decos.push(Deco::Fill { page: flow.page, x: left_base - 2.0, y: line.y, w: right - left_base + 4.0, h: line.h, color: bg });
        }
        push_line(&mut flow.out, line);
        first = false;
        if d.page_break && !opts.pageless {
            para_border(flow, &rp, flow.page, seg.0, flow.y + pad, seg.1, false);
            finish_page(ctx, flow);
            new_page(flow, sections, opts, false);
            seg = (flow.y, false);
        }
        if br.done {
            break;
        }
    }
    para_border(flow, &rp, flow.page, seg.0, flow.y + pad, seg.1, true);
    flow.y += rp.space_after;
}

fn place_table(ctx: &mut Ctx, flow: &mut Flow, sections: &[Section], opts: &LayoutOpts, t: &Table, bi: usize) {
    let mut pt: Option<PlacedTable> = None;
    let header_rows = (t.pinned_header_rows as usize).min(t.rows.len());
    let width0 = flow.out.pages[flow.page].right - flow.out.pages[flow.page].left;
    let floors = ctx.span_floors(t, Story::Body, bi, width0);
    // no row of the table placed on the current page yet (pinned header copies aside)
    let mut fresh_page = false;
    let mut r = 0;
    while r < t.rows.len() {
        let pg = flow.out.pages[flow.page].clone();
        let width = pg.right - pg.left;
        let (mut rl, h) = ctx.table_row(t, r, Story::Body, bi, width, floors[r]);
        // footnotes referenced in this row go to the bottom of the page it lands on
        let new_fn: Vec<u32> = row_footnotes(t, r).into_iter().filter(|id| !flow.fn_on_page.contains(id)).collect();
        let mut fn_add = 0.0;
        if !new_fn.is_empty() {
            if flow.fn_on_page.is_empty() {
                fn_add += 14.0;
            }
            for id in &new_fn {
                if let Some(b) = ctx.tab.footnotes.get(id) {
                    fn_add += ctx.blocks_free(b, Story::Footnote(*id), PIdx::top, width - 12.0).height;
                }
            }
        }
        let bottom = pg.content_bottom - flow.fn_h - fn_add;
        let at_top = (flow.y - pg.content_top).abs() < 0.5 || fresh_page;
        if flow.y + h > bottom && !at_top && !opts.pageless {
            if let Some(p) = pt.take() {
                flow.out.tables.push(p);
            }
            finish_page(ctx, flow);
            new_page(flow, sections, opts, false);
            fresh_page = true;
            // repeat pinned header rows, unless they'd leave little room for the body
            if r >= header_rows && header_rows > 0 {
                let pg = flow.out.pages[flow.page].clone();
                let w = pg.right - pg.left;
                let heads: Vec<(Placed, f32)> = (0..header_rows).map(|hr| ctx.table_row(t, hr, Story::Body, bi, w, floors[hr])).collect();
                let total: f32 = heads.iter().map(|x| x.1).sum();
                if total < (pg.content_bottom - pg.content_top) * 0.5 {
                    for (mut hl, hh) in heads {
                        // repeated rows are display-only: their lines point at the original
                        // paragraphs but don't become the caret's home
                        hl.shift(pg.left, flow.y, flow.page);
                        flow.out.lines.extend(hl.lines);
                        flow.out.decos.extend(hl.decos);
                        flow.out.images.extend(hl.images);
                        flow.y += hh;
                    }
                }
            }
            continue;
        }
        fresh_page = false;
        flow.fn_h += fn_add;
        flow.fn_on_page.extend(new_fn);
        rl.shift(pg.left, flow.y, flow.page);
        let p = pt.get_or_insert_with(|| PlacedTable {
            page: flow.page,
            story: Story::Body,
            block: bi,
            x: pg.left,
            col_x: table_col_x(t, pg.left, width),
            rows: vec![],
        });
        p.rows.push((r, flow.y, h));
        for l in rl.lines {
            push_line(&mut flow.out, l);
        }
        flow.out.decos.extend(rl.decos);
        flow.out.images.extend(rl.images);
        flow.y += h;
        r += 1;
    }
    if let Some(p) = pt {
        flow.out.tables.push(p);
    }
}

/// Footnotes referenced from the cells of row `r`, in order.
fn row_footnotes(t: &Table, r: usize) -> Vec<u32> {
    let mut v = Vec::new();
    for c in &t.rows[r].cells {
        if !c.covered {
            v.extend(crate::model::ops::footnote_refs(&c.blocks));
        }
    }
    v
}

fn place_toc(ctx: &mut Ctx, flow: &mut Flow, sections: &[Section], opts: &LayoutOpts, toc: &Toc, bi: usize) {
    flow.out.has_toc = true;
    flow.out.block_pos.insert(bi, (flow.page, flow.y));
    let headings = ctx.headings.clone();
    if headings.is_empty() {
        // placeholder
        let p = Paragraph::with_text(StyleId::Normal, "Add headings (Format > Paragraph styles) and they will appear in your table of contents.");
        let pg = flow.out.pages[flow.page].clone();
        let mut pl = ctx.para_free(&p, Story::Body, PIdx::top(bi), pg.right - pg.left);
        pl.shift(pg.left, flow.y, flow.page);
        for mut l in pl.lines {
            l.kind = LineKind::Toc(bi);
            for f in &mut l.frags {
                f.color = Rgb(0x80, 0x86, 0x8b);
                f.size *= 0.95;
            }
            push_line(&mut flow.out, l);
        }
        flow.y += pl.height;
        return;
    }
    for (id, level, text, _) in headings.iter() {
        if *level > toc.levels.max(1) {
            continue;
        }
        let mut p = Paragraph::new(StyleId::Normal);
        let link = toc.show_links.then(|| format!("#heading={id}"));
        let blue = toc.style == TocStyle::Links && toc.show_links;
        let mut run = Run::text(text.clone(), CharProps::default());
        run.link = link.clone();
        if blue {
            run.props.underline = Some(true);
            run.props.color = Some(Rgb(0x11, 0x55, 0xCC));
        } else {
            run.props.underline = Some(false);
            run.props.color = Some(Rgb::BLACK);
        }
        p.runs.push(run);
        p.props.indent_left = Some(18.0 * (*level as f32 - 1.0).max(0.0));
        p.props.space_after = Some(0.0);
        let pg = flow.out.pages[flow.page].clone();
        let numbers = toc.show_numbers;
        let num_w = if numbers { 36.0 } else { 0.0 };
        let width = pg.right - pg.left;
        let mut pl = ctx.para_free(&p, Story::Body, PIdx::top(bi), width - num_w);
        if flow.y + pl.height > pg.content_bottom - flow.fn_h && !opts.pageless {
            finish_page(ctx, flow);
            new_page(flow, sections, opts, false);
        }
        let pg = flow.out.pages[flow.page].clone();
        pl.shift(pg.left, flow.y, flow.page);
        let n = pl.lines.len();
        for (k, mut l) in pl.lines.into_iter().enumerate() {
            l.kind = LineKind::Toc(bi);
            for f in &mut l.frags {
                if !blue {
                    f.underline = false;
                    f.color = Rgb::BLACK;
                }
            }
            if numbers && k + 1 == n {
                let pnum = ctx.heading_pages.get(id).copied().unwrap_or(1).to_string();
                let font = l.frags.first().map(|f| f.font).unwrap_or(FontKey { fam: 0, bold: false, italic: false });
                let size = l.frags.first().map(|f| f.size).unwrap_or(11.0);
                let w = ctx.m.measure(&pnum, font).width() * size / REF;
                let nx = pg.right - w;
                if toc.style == TocStyle::Dotted {
                    let end = l.frags.last().map(|f| f.x + f.w).unwrap_or(l.text_x) + 4.0;
                    let dot_w = ctx.m.measure(".", font).width() * size / REF;
                    let count = if dot_w > 0.0 { ((nx - 4.0 - end) / dot_w).clamp(0.0, 10_000.0) as usize } else { 0 };
                    if count > 0 {
                        let dots: String = ".".repeat(count);
                        let dw = dot_w * count as f32;
                        l.frags.push(Frag {
                            x: nx - 4.0 - dw,
                            w: dw,
                            start: 0,
                            n: 0,
                            xs: vec![0.0, dw],
                            text: dots,
                            font,
                            size,
                            color: Rgb::BLACK,
                            underline: false,
                            strike: false,
                            highlight: None,
                            shift: 0.0,
                            asc: 0.0,
                            desc: 0.0,
                            kind: FragKind::Label,
                            link: None,
                            comments: vec![],
                            rev: None,
                        });
                    }
                }
                l.frags.push(Frag {
                    x: nx,
                    w,
                    start: 0,
                    n: 0,
                    xs: vec![0.0, w],
                    text: pnum,
                    font,
                    size,
                    color: Rgb::BLACK,
                    underline: false,
                    strike: false,
                    highlight: None,
                    shift: 0.0,
                    asc: 0.0,
                    desc: 0.0,
                    kind: FragKind::Label,
                    link: link.clone(),
                    comments: vec![],
                    rev: None,
                });
            }
            push_line(&mut flow.out, l);
        }
        flow.y += pl.height;
    }
    flow.y += 6.0;
}

#[cfg(test)]
mod pagination_tests {
    use super::*;
    use crate::fonts::Metrics;

    /// Every char half an em wide; line height one em.
    struct Mono;
    impl Measure for Mono {
        fn measure(&mut self, text: &str, _f: FontKey) -> std::sync::Arc<Measured> {
            std::sync::Arc::new(Measured { xs: (0..=text.chars().count()).map(|i| i as f32 * REF * 0.5).collect() })
        }
        fn metrics(&mut self, _f: FontKey) -> Metrics {
            Metrics { ascent: REF * 0.8, height: REF }
        }
    }

    fn opts() -> LayoutOpts {
        LayoutOpts { pageless: false, pageless_width: 0.0, prev_heading_pages: HashMap::new() }
    }

    fn para(words: usize) -> Block {
        Block::Para(Paragraph::with_text(StyleId::Normal, &"word ".repeat(words)))
    }

    #[test]
    fn pinned_header_with_tall_rows_terminates() {
        // header ~ a third of a page, body rows ~ most of a page: used to loop forever
        let mut doc = Document::new();
        let mut t = Table::new(6, 2, 468.0);
        t.pinned_header_rows = 1;
        t.rows[0].cells[0].blocks = vec![para(400)];
        for r in 1..6 {
            t.rows[r].cells[0].blocks = vec![para(900)];
        }
        doc.tabs[0].blocks = vec![Block::Table(t), para(1)];
        let lay = layout_tab(&doc, 0, &mut Mono, &opts());
        assert!(lay.pages.len() < 50, "{} pages", lay.pages.len());
        // and a header taller than the page itself
        let mut t = Table::new(4, 1, 468.0);
        t.pinned_header_rows = 1;
        t.rows[0].cells[0].blocks = vec![para(6000)];
        doc.tabs[0].blocks = vec![Block::Table(t), para(1)];
        let lay = layout_tab(&doc, 0, &mut Mono, &opts());
        assert!(lay.pages.len() < 50, "{} pages", lay.pages.len());
    }

    #[test]
    fn vertical_merge_gets_room() {
        let mut doc = Document::new();
        let mut t = Table::new(3, 2, 468.0);
        t.rows[0].cells[0].blocks = vec![para(300)];
        t.rows[0].cells[0].row_span = 3;
        t.rows[1].cells[0].covered = true;
        t.rows[2].cells[0].covered = true;
        doc.tabs[0].blocks = vec![Block::Table(t), para(1)];
        let lay = layout_tab(&doc, 0, &mut Mono, &opts());
        let total: f32 = lay.tables.iter().flat_map(|p| p.rows.iter().map(|r| r.2)).sum();
        let text_bottom = lay.lines.iter().filter(|l| l.pidx.cell.is_some()).map(|l| l.y + l.h).fold(0.0, f32::max);
        let top = lay.tables[0].rows[0].1;
        assert!(top + total >= text_bottom - 0.5, "rows end at {} but text at {text_bottom}", top + total);
    }

    #[test]
    fn heading_stays_with_next_paragraph() {
        for filler in 0..60 {
            let mut doc = Document::new();
            let mut blocks: Vec<Block> = (0..filler).map(|_| para(3)).collect();
            let h = Paragraph::with_text(StyleId::H1, "Heading");
            let hid = h.id;
            blocks.push(Block::Para(h));
            let next = Paragraph::with_text(StyleId::Normal, "Body text");
            let nid = next.id;
            blocks.push(Block::Para(next));
            doc.tabs[0].blocks = blocks;
            let lay = layout_tab(&doc, 0, &mut Mono, &opts());
            let page = |id: u64| lay.lines.iter().find(|l| l.para_id == id).map(|l| l.page);
            assert_eq!(page(hid), page(nid), "filler {filler}");
        }
    }
}
