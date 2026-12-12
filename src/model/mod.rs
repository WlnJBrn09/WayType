//! WayType document model.
//!
//! All lengths are in typographic points (1/72 inch).

pub mod ops;
pub mod pos;
pub mod styles;

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub use pos::*;
pub use styles::*;

/// Object replacement character used for every inline object.
pub const OBJ: char = '\u{FFFC}';
/// Default tab stop and the step of Tab / Increase indent, in points (half an inch).
pub const TAB_STOP: f32 = 36.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);
    pub const WHITE: Rgb = Rgb(255, 255, 255);
    pub fn hex(&self) -> String {
        format!("{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }
    pub fn from_hex(s: &str) -> Option<Rgb> {
        let s = s.trim().trim_start_matches('#');
        if s.len() == 3 {
            let v: Vec<u8> = s
                .chars()
                .filter_map(|c| c.to_digit(16).map(|d| (d * 17) as u8))
                .collect();
            if v.len() == 3 {
                return Some(Rgb(v[0], v[1], v[2]));
            }
            return None;
        }
        // byte slicing below needs ASCII (and from_str_radix would accept a '+')
        if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let p = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
        Some(Rgb(p(0)?, p(2)?, p(4)?))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum VertAlign {
    #[default]
    Baseline,
    Super,
    Sub,
}

/// Character formatting. `None` means "inherit from the paragraph style".
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct CharProps {
    pub font: Option<String>,
    pub size: Option<f32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub color: Option<Rgb>,
    pub highlight: Option<Rgb>,
    pub vert: Option<VertAlign>,
}

impl CharProps {
    /// Overlay `o` on top of self.
    pub fn merged(&self, o: &CharProps) -> CharProps {
        CharProps {
            font: o.font.clone().or_else(|| self.font.clone()),
            size: o.size.or(self.size),
            bold: o.bold.or(self.bold),
            italic: o.italic.or(self.italic),
            underline: o.underline.or(self.underline),
            strike: o.strike.or(self.strike),
            color: o.color.or(self.color),
            highlight: o.highlight.or(self.highlight),
            vert: o.vert.or(self.vert),
        }
    }
    pub fn is_empty(&self) -> bool {
        *self == CharProps::default()
    }
}

/// Fully resolved character style used by layout.
#[derive(Clone, PartialEq, Debug)]
pub struct ResolvedChar {
    pub font: String,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Rgb,
    pub highlight: Option<Rgb>,
    pub vert: VertAlign,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ParaProps {
    pub align: Option<Align>,
    /// Line spacing multiplier (1.0 = single).
    pub line_spacing: Option<f32>,
    pub space_before: Option<f32>,
    pub space_after: Option<f32>,
    pub indent_left: Option<f32>,
    pub indent_right: Option<f32>,
    /// First line indent relative to indent_left (negative = hanging).
    pub indent_first: Option<f32>,
    pub keep_with_next: Option<bool>,
    pub keep_together: Option<bool>,
    pub page_break_before: Option<bool>,
    pub shading: Option<Rgb>,
    pub border: Option<ParaBorder>,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ParaBorder {
    pub top: bool,
    pub bottom: bool,
    pub left: bool,
    pub right: bool,
    pub color: Rgb,
    pub width: f32,
    pub padding: f32,
}

impl ParaProps {
    pub fn merged(&self, o: &ParaProps) -> ParaProps {
        ParaProps {
            align: o.align.or(self.align),
            line_spacing: o.line_spacing.or(self.line_spacing),
            space_before: o.space_before.or(self.space_before),
            space_after: o.space_after.or(self.space_after),
            indent_left: o.indent_left.or(self.indent_left),
            indent_right: o.indent_right.or(self.indent_right),
            indent_first: o.indent_first.or(self.indent_first),
            keep_with_next: o.keep_with_next.or(self.keep_with_next),
            keep_together: o.keep_together.or(self.keep_together),
            page_break_before: o.page_break_before.or(self.page_break_before),
            shading: o.shading.or(self.shading),
            border: o.border.clone().or_else(|| self.border.clone()),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct ResolvedPara {
    pub align: Align,
    pub line_spacing: f32,
    pub space_before: f32,
    pub space_after: f32,
    pub indent_left: f32,
    pub indent_right: f32,
    pub indent_first: f32,
    pub keep_with_next: bool,
    pub keep_together: bool,
    pub page_break_before: bool,
    pub shading: Option<Rgb>,
    pub border: Option<ParaBorder>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum RevKind {
    Insert,
    Delete,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Revision {
    pub id: u32,
    pub kind: RevKind,
    pub author: String,
    pub date: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Wrap {
    #[default]
    Inline,
    WrapText,
    BreakText,
    Behind,
    InFront,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Recolor {
    #[default]
    None,
    Grayscale,
    Sepia,
    Light(Rgb),
    Dark(Rgb),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ImageObj {
    /// Key into `Document::images`.
    pub key: String,
    pub width: f32,
    pub height: f32,
    pub wrap: Wrap,
    /// Offset relative to the anchor paragraph's top-left of the content box
    /// (only for non-inline wraps).
    pub offset: (f32, f32),
    pub margin: f32,
    pub opacity: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub recolor: Recolor,
    pub rotation: f32,
    pub alt_text: String,
    pub alt_title: String,
    /// Crop fractions (left, top, right, bottom).
    pub crop: [f32; 4],
    pub source: ImageSource,
}

impl ImageObj {
    /// Crop fractions made safe to use: finite, non-negative and leaving some of the
    /// image on each axis (imported files may say anything).
    pub fn crop_fracs(&self) -> [f32; 4] {
        let mut c = self.crop.map(|v| if v.is_finite() { v.clamp(0.0, 0.95) } else { 0.0 });
        for (a, b) in [(0, 2), (1, 3)] {
            let sum = c[a] + c[b];
            if sum > 0.95 {
                c[a] *= 0.95 / sum;
                c[b] *= 0.95 / sum;
            }
        }
        c
    }
    pub fn new(key: String, width: f32, height: f32) -> Self {
        ImageObj {
            key,
            width,
            height,
            wrap: Wrap::Inline,
            offset: (0.0, 0.0),
            margin: 9.0,
            opacity: 1.0,
            brightness: 0.0,
            contrast: 0.0,
            recolor: Recolor::None,
            rotation: 0.0,
            alt_text: String::new(),
            alt_title: String::new(),
            crop: [0.0; 4],
            source: ImageSource::Raster,
        }
    }
    pub fn has_adjustments(&self) -> bool {
        self.opacity < 0.999
            || self.brightness.abs() > 0.001
            || self.contrast.abs() > 0.001
            || self.recolor != Recolor::None
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
pub enum ImageSource {
    #[default]
    Raster,
    Chart(crate::chart::ChartSpec),
    Drawing(crate::drawing::DrawingSpec),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Inline {
    Image(ImageObj),
    FootnoteRef(u32),
    PageNumber,
    PageCount,
    Bookmark(String),
    Equation(String),
    HRule,
    PageBreak,
    ColumnBreak,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Run {
    pub text: String,
    pub props: CharProps,
    pub link: Option<String>,
    pub inline: Option<Box<Inline>>,
    pub comments: Vec<u32>,
    pub rev: Option<Revision>,
}

impl Run {
    pub fn text(text: impl Into<String>, props: CharProps) -> Run {
        Run { text: text.into(), props, ..Default::default() }
    }
    pub fn object(inline: Inline, props: CharProps) -> Run {
        Run {
            text: OBJ.to_string(),
            props,
            inline: Some(Box::new(inline)),
            ..Default::default()
        }
    }
    pub fn len(&self) -> usize {
        self.text.chars().count()
    }
    /// True when two runs can be merged.
    pub fn same_format(&self, o: &Run) -> bool {
        self.inline.is_none()
            && o.inline.is_none()
            && self.props == o.props
            && self.link == o.link
            && self.comments == o.comments
            && self.rev == o.rev
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash)]
pub enum ListKind {
    Bullet,
    Numbered,
    Check,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ListDef {
    pub kind: ListKind,
    /// Preset index (glyph set / number format set).
    pub preset: u8,
    /// First number of the top level (numbered lists); `None` = 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ListItem {
    pub list: u32,
    pub level: u8,
    pub checked: bool,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Paragraph {
    pub id: u64,
    pub runs: Vec<Run>,
    pub style: StyleId,
    pub props: ParaProps,
    pub list: Option<ListItem>,
    /// Formatting of the paragraph mark (used for typing into empty paragraphs).
    pub mark: CharProps,
}

impl Default for Paragraph {
    fn default() -> Self {
        Paragraph::new(StyleId::Normal)
    }
}

pub fn new_id() -> u64 {
    fastrand::u64(1..u64::MAX >> 12)
}

impl Paragraph {
    pub fn new(style: StyleId) -> Self {
        Paragraph {
            id: new_id(),
            runs: Vec::new(),
            style,
            props: ParaProps::default(),
            list: None,
            mark: CharProps::default(),
        }
    }
    pub fn with_text(style: StyleId, text: &str) -> Self {
        let mut p = Paragraph::new(style);
        if !text.is_empty() {
            p.runs.push(Run::text(text, CharProps::default()));
        }
        p
    }
    pub fn len(&self) -> usize {
        self.runs.iter().map(|r| r.len()).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.runs.iter().all(|r| r.text.is_empty())
    }
    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        for r in &self.runs {
            if r.rev.as_ref().map(|v| v.kind == RevKind::Delete).unwrap_or(false) {
                continue;
            }
            if r.inline.is_none() {
                s.push_str(&r.text);
            }
        }
        s
    }
    /// Text with every char (including object chars) — offsets match positions.
    pub fn raw_text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
    /// Find (run index, char offset inside run) for paragraph offset `off`.
    /// Returns position *before* the char at `off`; at run boundaries prefers the earlier run end.
    pub fn locate(&self, off: usize) -> (usize, usize) {
        let mut acc = 0;
        for (i, r) in self.runs.iter().enumerate() {
            let l = r.len();
            if off <= acc + l {
                return (i, off - acc);
            }
            acc += l;
        }
        (self.runs.len(), 0)
    }
    /// Run that "owns" the format at offset (char before the caret, or first char).
    pub fn run_at(&self, off: usize) -> Option<&Run> {
        if self.runs.is_empty() {
            return None;
        }
        let mut acc = 0;
        for r in &self.runs {
            let l = r.len();
            if off > acc && off <= acc + l {
                return Some(r);
            }
            acc += l;
        }
        self.runs.first()
    }
    /// Merge adjacent runs with identical formatting and remove empties.
    pub fn normalize(&mut self) {
        let mut out: Vec<Run> = Vec::with_capacity(self.runs.len());
        for r in self.runs.drain(..) {
            if r.text.is_empty() {
                continue;
            }
            if let Some(last) = out.last_mut() {
                if last.same_format(&r) {
                    last.text.push_str(&r.text);
                    continue;
                }
            }
            out.push(r);
        }
        self.runs = out;
    }
    pub fn is_heading(&self) -> bool {
        self.style.heading_level().is_some()
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Cell {
    pub blocks: Vec<Block>,
    pub bg: Option<Rgb>,
    pub v_align: VAlign,
    pub col_span: u16,
    pub row_span: u16,
    /// Covered by a merged neighbour.
    pub covered: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum VAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

impl Default for Cell {
    fn default() -> Self {
        Cell {
            blocks: vec![Block::Para(Paragraph::new(StyleId::Normal))],
            bg: None,
            v_align: VAlign::Top,
            col_span: 1,
            row_span: 1,
            covered: false,
        }
    }
}

impl Cell {
    pub fn plain_text(&self) -> String {
        self.blocks
            .iter()
            .filter_map(|b| b.as_para())
            .map(|p| p.plain_text())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TableRow {
    pub cells: Vec<Cell>,
    pub min_height: f32,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Table {
    pub id: u64,
    pub rows: Vec<TableRow>,
    pub col_widths: Vec<f32>,
    pub border_color: Rgb,
    pub border_width: f32,
    pub cell_padding: f32,
    pub align: Align,
    pub indent: f32,
    pub pinned_header_rows: u16,
}

impl Table {
    pub fn new(rows: usize, cols: usize, width: f32) -> Table {
        let cw = width / cols as f32;
        Table {
            id: new_id(),
            rows: (0..rows)
                .map(|_| TableRow { cells: (0..cols).map(|_| Cell::default()).collect(), min_height: 0.0 })
                .collect(),
            col_widths: vec![cw; cols],
            border_color: Rgb(0, 0, 0),
            border_width: 1.0,
            cell_padding: 5.0,
            align: Align::Left,
            indent: 0.0,
            pinned_header_rows: 0,
        }
    }
    pub fn ncols(&self) -> usize {
        self.col_widths.len()
    }
    pub fn width(&self) -> f32 {
        self.col_widths.iter().sum()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum TocStyle {
    #[default]
    PlainNumbers,
    Dotted,
    Links,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Toc {
    pub id: u64,
    pub style: TocStyle,
    pub show_numbers: bool,
    pub show_links: bool,
    pub levels: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum BreakKind {
    #[default]
    NextPage,
    Continuous,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SectionBreak {
    pub kind: BreakKind,
    /// Properties of the section that *starts* at this break.
    pub section: Section,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Block {
    Para(Paragraph),
    Table(Table),
    Toc(Toc),
    SectionBreak(SectionBreak),
}

impl Block {
    pub fn as_para(&self) -> Option<&Paragraph> {
        match self {
            Block::Para(p) => Some(p),
            _ => None,
        }
    }
    pub fn as_para_mut(&mut self) -> Option<&mut Paragraph> {
        match self {
            Block::Para(p) => Some(p),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct PageSize {
    pub w: f32,
    pub h: f32,
}

pub const PAPER_SIZES: &[(&str, f32, f32)] = &[
    ("Letter (8.5\" x 11\")", 612.0, 792.0),
    ("Tabloid (11\" x 17\")", 792.0, 1224.0),
    ("Legal (8.5\" x 14\")", 612.0, 1008.0),
    ("Statement (5.5\" x 8.5\")", 396.0, 612.0),
    ("Executive (7.25\" x 10.5\")", 522.0, 756.0),
    ("Folio (8.5\" x 13\")", 612.0, 936.0),
    ("A3 (11.69\" x 16.54\")", 841.89, 1190.55),
    ("A4 (8.27\" x 11.69\")", 595.28, 841.89),
    ("A5 (5.83\" x 8.27\")", 419.53, 595.28),
    ("B4 (9.84\" x 13.90\")", 708.66, 1000.63),
    ("B5 (6.93\" x 9.84\")", 498.9, 708.66),
];

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Margins {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash, PartialOrd, Ord)]
pub enum HfKind {
    Default,
    First,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
pub struct HeaderFooter {
    pub blocks: Vec<Block>,
}

impl HeaderFooter {
    pub fn empty() -> HeaderFooter {
        HeaderFooter { blocks: vec![Block::Para(Paragraph::new(StyleId::Normal))] }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Section {
    pub size: PageSize,
    pub landscape: bool,
    pub margins: Margins,
    pub header_margin: f32,
    pub footer_margin: f32,
    pub different_first: bool,
    pub header_linked: bool,
    pub footer_linked: bool,
    pub header: Option<HeaderFooter>,
    pub header_first: Option<HeaderFooter>,
    pub footer: Option<HeaderFooter>,
    pub footer_first: Option<HeaderFooter>,
    pub page_start: Option<u32>,
    pub columns: u8,
    pub column_gap: f32,
}

impl Default for Section {
    fn default() -> Self {
        Section {
            size: PageSize { w: 612.0, h: 792.0 },
            landscape: false,
            margins: Margins { top: 72.0, bottom: 72.0, left: 72.0, right: 72.0 },
            header_margin: 36.0,
            footer_margin: 36.0,
            different_first: false,
            header_linked: true,
            footer_linked: true,
            header: None,
            header_first: None,
            footer: None,
            footer_first: None,
            page_start: None,
            columns: 1,
            column_gap: 36.0,
        }
    }
}

impl Section {
    /// Page size accounting for orientation.
    pub fn page_wh(&self) -> (f32, f32) {
        let (a, b) = (self.size.w.min(self.size.h), self.size.w.max(self.size.h));
        if self.landscape { (b, a) } else { (a, b) }
    }
    pub fn content_width(&self) -> f32 {
        self.page_wh().0 - self.margins.left - self.margins.right
    }
    pub fn hf(&self, header: bool, kind: HfKind) -> Option<&HeaderFooter> {
        match (header, kind) {
            (true, HfKind::Default) => self.header.as_ref(),
            (true, HfKind::First) => self.header_first.as_ref(),
            (false, HfKind::Default) => self.footer.as_ref(),
            (false, HfKind::First) => self.footer_first.as_ref(),
        }
    }
    pub fn hf_mut(&mut self, header: bool, kind: HfKind) -> &mut Option<HeaderFooter> {
        match (header, kind) {
            (true, HfKind::Default) => &mut self.header,
            (true, HfKind::First) => &mut self.header_first,
            (false, HfKind::Default) => &mut self.footer,
            (false, HfKind::First) => &mut self.footer_first,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DocTab {
    pub id: u64,
    pub title: String,
    pub emoji: Option<String>,
    /// Nesting depth (0 = top level, 1 = subtab, ...).
    pub depth: u8,
    pub blocks: Vec<Block>,
    pub first_section: Section,
    pub footnotes: BTreeMap<u32, Vec<Block>>,
}

impl DocTab {
    pub fn new(title: &str) -> DocTab {
        DocTab {
            id: new_id(),
            title: title.to_string(),
            emoji: None,
            depth: 0,
            blocks: vec![Block::Para(Paragraph::new(StyleId::Normal))],
            first_section: Section::default(),
            footnotes: BTreeMap::new(),
        }
    }
    /// All sections of this tab in order: (block index where it starts, section).
    pub fn sections(&self) -> Vec<(usize, &Section)> {
        let mut v = vec![(0usize, &self.first_section)];
        for (i, b) in self.blocks.iter().enumerate() {
            if let Block::SectionBreak(sb) = b {
                v.push((i + 1, &sb.section));
            }
        }
        v
    }
    pub fn section_mut(&mut self, idx: usize) -> &mut Section {
        if idx == 0 {
            return &mut self.first_section;
        }
        let mut n = 0;
        for b in self.blocks.iter_mut() {
            if let Block::SectionBreak(sb) = b {
                n += 1;
                if n == idx {
                    return &mut sb.section;
                }
            }
        }
        &mut self.first_section
    }
    pub fn section_count(&self) -> usize {
        1 + self.blocks.iter().filter(|b| matches!(b, Block::SectionBreak(_))).count()
    }
    /// Section index containing block `bi`.
    pub fn section_of_block(&self, bi: usize) -> usize {
        self.blocks[..bi.min(self.blocks.len())]
            .iter()
            .filter(|b| matches!(b, Block::SectionBreak(_)))
            .count()
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CommentReply {
    pub author: String,
    pub date: String,
    pub text: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Comment {
    pub id: u32,
    pub author: String,
    pub date: String,
    pub text: String,
    pub replies: Vec<CommentReply>,
    pub resolved: bool,
    pub quote: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
pub struct Watermark {
    pub text: String,
    pub image: Option<String>,
    pub opacity: f32,
    pub diagonal: bool,
    pub font: String,
    pub size: f32,
    pub color: Rgb,
    pub image_scale: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum CitationFormat {
    #[default]
    Mla,
    Apa,
    Chicago,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
pub struct CitationSource {
    pub id: u32,
    pub kind: String,
    pub contributors: Vec<(String, String)>,
    pub title: String,
    pub container: String,
    pub publisher: String,
    pub url: String,
    pub published: String,
    pub accessed: String,
    pub volume: String,
    pub issue: String,
    pub pages: String,
    pub city: String,
    pub edition: String,
}

#[derive(Clone, Debug)]
pub struct ImageData {
    pub bytes: Arc<Vec<u8>>,
    pub mime: String,
    /// Pixel dimensions.
    pub px: (u32, u32),
}

#[derive(Clone, Debug)]
pub struct Document {
    pub title: String,
    pub tabs: Vec<DocTab>,
    pub styles: StyleSheet,
    pub lists: BTreeMap<u32, ListDef>,
    pub images: BTreeMap<String, ImageData>,
    pub comments: Vec<Comment>,
    pub citations: Vec<CitationSource>,
    pub citation_format: CitationFormat,
    pub page_color: Rgb,
    pub pageless: bool,
    pub watermark: Option<Watermark>,
    pub next_footnote: u32,
    pub next_comment: u32,
    pub next_rev: u32,
}

impl Default for Document {
    fn default() -> Self {
        Document::new()
    }
}

impl Document {
    pub fn new() -> Document {
        Document {
            title: "Untitled document".into(),
            tabs: vec![DocTab::new("Tab 1")],
            styles: StyleSheet::default(),
            lists: BTreeMap::new(),
            images: BTreeMap::new(),
            comments: Vec::new(),
            citations: Vec::new(),
            citation_format: CitationFormat::Mla,
            page_color: Rgb::WHITE,
            pageless: false,
            watermark: None,
            next_footnote: 1,
            next_comment: 1,
            next_rev: 1,
        }
    }

    pub fn new_list(&mut self, kind: ListKind, preset: u8) -> u32 {
        let id = self.lists.keys().next_back().copied().unwrap_or(0) + 1;
        self.lists.insert(id, ListDef { kind, preset, start: None });
        id
    }

    pub fn add_image(&mut self, bytes: Vec<u8>) -> Option<(String, u32, u32)> {
        let img = image::load_from_memory(&bytes).ok()?;
        let (w, h) = (img.width(), img.height());
        let fmt = image::guess_format(&bytes).ok();
        let (mime, bytes) = match fmt {
            Some(image::ImageFormat::Png) => ("image/png", bytes),
            Some(image::ImageFormat::Jpeg) => ("image/jpeg", bytes),
            Some(image::ImageFormat::Gif) => ("image/gif", bytes),
            _ => {
                // Re-encode exotic formats to PNG so every exporter can embed them.
                let mut out = Vec::new();
                img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
                ("image/png", out)
            }
        };
        let key = format!("img{:x}", new_id());
        self.images.insert(
            key.clone(),
            ImageData { bytes: Arc::new(bytes), mime: mime.to_string(), px: (w, h) },
        );
        Some((key, w, h))
    }

    pub fn comment(&self, id: u32) -> Option<&Comment> {
        self.comments.iter().find(|c| c.id == id)
    }
    pub fn comment_mut(&mut self, id: u32) -> Option<&mut Comment> {
        self.comments.iter_mut().find(|c| c.id == id)
    }

    pub fn resolve_char(&self, p: &Paragraph, run: Option<&CharProps>) -> ResolvedChar {
        let st = self.styles.get(p.style);
        let mut c = st.char.clone();
        c = c.merged(&p.mark);
        if let Some(r) = run {
            c = c.merged(r);
        }
        self.styles.finish_char(&c)
    }
    pub fn resolve_para(&self, p: &Paragraph) -> ResolvedPara {
        let st = self.styles.get(p.style);
        let mut pp = st.para.merged(&p.props);
        if let Some(li) = &p.list {
            if p.props.indent_left.is_none() {
                pp.indent_left = Some(36.0 + 36.0 * li.level as f32);
            }
            if p.props.indent_first.is_none() {
                pp.indent_first = Some(-18.0);
            }
        }
        StyleSheet::finish_para(&pp)
    }

    /// Word statistics across all tabs (or one).
    pub fn all_text(&self, tab: Option<usize>) -> String {
        let mut s = String::new();
        let tabs: Vec<&DocTab> = match tab {
            Some(t) => self.tabs.get(t).into_iter().collect(),
            None => self.tabs.iter().collect(),
        };
        for t in tabs {
            blocks_text(&t.blocks, &mut s);
        }
        s
    }
}

impl Document {
    /// Nothing worth saving: only empty, unlisted body paragraphs and no headers,
    /// footers, footnotes, objects, tables, watermark, comments or citations.
    pub fn is_blank(&self) -> bool {
        let blank_blocks = |blocks: &[Block]| {
            blocks.iter().all(|b| match b {
                Block::Para(p) => p.list.is_none() && p.runs.iter().all(|r| r.inline.is_none() && r.text.trim().is_empty()),
                _ => false,
            })
        };
        self.watermark.is_none()
            && self.comments.is_empty()
            && self.citations.is_empty()
            && self.tabs.len() <= 1
            && self.tabs.iter().all(|t| {
                t.footnotes.is_empty()
                    && blank_blocks(&t.blocks)
                    && t.sections().iter().all(|(_, s)| s.header.is_none() && s.footer.is_none() && s.header_first.is_none() && s.footer_first.is_none())
            })
    }
}

pub fn blocks_text(blocks: &[Block], s: &mut String) {
    for b in blocks {
        match b {
            Block::Para(p) => {
                s.push_str(&p.plain_text());
                s.push('\n');
            }
            Block::Table(t) => {
                for r in &t.rows {
                    for c in &r.cells {
                        blocks_text(&c.blocks, s);
                    }
                }
            }
            _ => {}
        }
    }
}
