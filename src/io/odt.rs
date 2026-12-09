//! OpenDocument Text (.odt) import and export.

use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Write};

use super::xml::{esc, parse, El, Node};
use super::Res;
use crate::model::*;

const XML_DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:loext="urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0" office:version="1.3""#;

fn pt(v: f32) -> String {
    format!("{:.2}pt", v)
}

fn heading_style_name(s: StyleId) -> &'static str {
    match s {
        StyleId::Normal => "Standard",
        StyleId::Title => "Title",
        StyleId::Subtitle => "Subtitle",
        StyleId::H1 => "Heading_20_1",
        StyleId::H2 => "Heading_20_2",
        StyleId::H3 => "Heading_20_3",
        StyleId::H4 => "Heading_20_4",
        StyleId::H5 => "Heading_20_5",
        StyleId::H6 => "Heading_20_6",
    }
}

fn text_props(c: &CharProps) -> String {
    let mut s = String::new();
    if let Some(f) = &c.font {
        s += &format!(" fo:font-family=\"{}\" style:font-family-asian=\"{0}\" style:font-family-complex=\"{0}\"", esc(f));
    }
    if let Some(z) = c.size {
        s += &format!(" fo:font-size=\"{}\" style:font-size-asian=\"{0}\" style:font-size-complex=\"{0}\"", pt(z));
    }
    if let Some(b) = c.bold {
        let v = if b { "bold" } else { "normal" };
        s += &format!(" fo:font-weight=\"{v}\" style:font-weight-asian=\"{v}\" style:font-weight-complex=\"{v}\"");
    }
    if let Some(i) = c.italic {
        let v = if i { "italic" } else { "normal" };
        s += &format!(" fo:font-style=\"{v}\" style:font-style-asian=\"{v}\" style:font-style-complex=\"{v}\"");
    }
    if let Some(u) = c.underline {
        s += if u { " style:text-underline-style=\"solid\" style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\"" } else { " style:text-underline-style=\"none\"" };
    }
    if let Some(st) = c.strike {
        s += if st { " style:text-line-through-style=\"solid\" style:text-line-through-type=\"single\"" } else { " style:text-line-through-style=\"none\"" };
    }
    if let Some(col) = c.color {
        s += &format!(" fo:color=\"#{}\"", col.hex().to_lowercase());
    }
    if let Some(h) = c.highlight {
        s += &format!(" fo:background-color=\"#{}\"", h.hex().to_lowercase());
    }
    if let Some(v) = c.vert {
        s += match v {
            VertAlign::Super => " style:text-position=\"super 58%\"",
            VertAlign::Sub => " style:text-position=\"sub 58%\"",
            VertAlign::Baseline => " style:text-position=\"0% 100%\"",
        };
    }
    s
}

fn para_props(p: &ParaProps, break_before: Option<&str>) -> String {
    let mut s = String::new();
    if let Some(a) = p.align {
        s += match a {
            Align::Left => " fo:text-align=\"start\"",
            Align::Center => " fo:text-align=\"center\"",
            Align::Right => " fo:text-align=\"end\"",
            Align::Justify => " fo:text-align=\"justify\"",
        };
    }
    if let Some(l) = p.line_spacing {
        s += &format!(" fo:line-height=\"{}%\"", (l * 100.0).round() as i64);
    }
    if let Some(v) = p.space_before {
        s += &format!(" fo:margin-top=\"{}\"", pt(v));
    }
    if let Some(v) = p.space_after {
        s += &format!(" fo:margin-bottom=\"{}\"", pt(v));
    }
    if let Some(v) = p.indent_left {
        s += &format!(" fo:margin-left=\"{}\"", pt(v));
    }
    if let Some(v) = p.indent_right {
        s += &format!(" fo:margin-right=\"{}\"", pt(v));
    }
    if let Some(v) = p.indent_first {
        s += &format!(" fo:text-indent=\"{}\"", pt(v));
    }
    if p.keep_with_next == Some(true) {
        s += " fo:keep-with-next=\"always\"";
    }
    if p.keep_together == Some(true) {
        s += " fo:keep-together=\"always\"";
    }
    if let Some(b) = break_before {
        s += &format!(" fo:break-before=\"{b}\"");
    } else if p.page_break_before == Some(true) {
        s += " fo:break-before=\"page\"";
    }
    if let Some(c) = p.shading {
        s += &format!(" fo:background-color=\"#{}\"", c.hex().to_lowercase());
    }
    if let Some(b) = &p.border {
        let line = format!("{} solid #{}", pt(b.width), b.color.hex().to_lowercase());
        for (on, side) in [(b.top, "top"), (b.bottom, "bottom"), (b.left, "left"), (b.right, "right")] {
            s += &format!(" fo:border-{side}=\"{}\"", if on { line.as_str() } else { "none" });
        }
        s += &format!(" fo:padding=\"{}\"", pt(b.padding));
    }
    s
}

// ------------------------------------------------------------------ writer

#[derive(Default)]
struct W<'a> {
    doc: Option<&'a Document>,
    auto: String,
    auto_names: HashMap<String, String>,
    n_p: u32,
    n_t: u32,
    n_fr: u32,
    n_tbl: u32,
    n_note: u32,
    n_ann: u32,
    pictures: BTreeMap<String, String>,
    open_comments: Vec<u32>,
    tab: usize,
    /// style-name prefix, so header/footer styles (in styles.xml) never clash with body ones
    pfx: &'static str,
}

impl<'a> W<'a> {
    fn doc(&self) -> &'a Document {
        self.doc.unwrap()
    }

    fn para_style(&mut self, p: &Paragraph, brk: Option<&str>, master: Option<&str>) -> String {
        let parent = heading_style_name(p.style);
        let pp = para_props(&p.props, brk);
        let tp = text_props(&p.mark);
        if pp.is_empty() && tp.is_empty() && master.is_none() {
            return parent.into();
        }
        let key = format!("P|{parent}|{pp}|{tp}|{master:?}");
        if let Some(n) = self.auto_names.get(&key) {
            return n.clone();
        }
        self.n_p += 1;
        let name = format!("{}P{}", self.pfx, self.n_p);
        let mp = master.map(|m| format!(" style:master-page-name=\"{m}\"")).unwrap_or_default();
        self.auto += &format!("<style:style style:name=\"{name}\" style:family=\"paragraph\" style:parent-style-name=\"{parent}\"{mp}><style:paragraph-properties{pp}/><style:text-properties{tp}/></style:style>");
        self.auto_names.insert(key, name.clone());
        name
    }

    fn text_style(&mut self, c: &CharProps) -> Option<String> {
        let tp = text_props(c);
        if tp.is_empty() {
            return None;
        }
        let key = format!("T|{tp}");
        if let Some(n) = self.auto_names.get(&key) {
            return Some(n.clone());
        }
        self.n_t += 1;
        let name = format!("{}T{}", self.pfx, self.n_t);
        self.auto += &format!("<style:style style:name=\"{name}\" style:family=\"text\"><style:text-properties{tp}/></style:style>");
        self.auto_names.insert(key, name.clone());
        Some(name)
    }

    fn picture(&mut self, key: &str) -> Option<String> {
        let d = self.doc().images.get(key)?;
        let ext = match d.mime.as_str() {
            "image/jpeg" => "jpg",
            "image/gif" => "gif",
            _ => "png",
        };
        Some(self.pictures.entry(key.to_string()).or_insert_with(|| format!("Pictures/{key}.{ext}")).clone())
    }

    fn frame(&mut self, img: &ImageObj) -> String {
        let Some(href) = self.picture(&img.key) else { return String::new() };
        self.n_fr += 1;
        let n = self.n_fr;
        let pfx = self.pfx;
        let (anchor, pos, wrap) = match img.wrap {
            Wrap::Inline => ("as-char", String::new(), "none"),
            w => (
                "paragraph",
                format!(" svg:x=\"{}\" svg:y=\"{}\"", pt(img.offset.0), pt(img.offset.1)),
                match w {
                    Wrap::WrapText => "parallel",
                    Wrap::BreakText => "none",
                    _ => "run-through",
                },
            ),
        };
        let behind = if img.wrap == Wrap::Behind { " style:run-through=\"background\"" } else { "" };
        let opacity = if img.opacity < 0.999 { format!(" draw:image-opacity=\"{}%\"", (img.opacity * 100.0).round() as i64) } else { String::new() };
        let mut gray = if img.recolor == Recolor::Grayscale { " draw:color-mode=\"greyscale\"".to_string() } else { String::new() };
        if img.brightness.abs() > 0.001 {
            gray += &format!(" draw:luminance=\"{}%\"", (img.brightness.clamp(-1.0, 1.0) * 100.0).round() as i64);
        }
        if img.contrast.abs() > 0.001 {
            gray += &format!(" draw:contrast=\"{}%\"", (img.contrast.clamp(-1.0, 1.0) * 100.0).round() as i64);
        }
        // crop: ODF clips in lengths of the picture at its own size (96 dpi)
        let c = img.crop_fracs();
        if c.iter().any(|v| *v > 0.0001) {
            let dims = self.doc().images.get(&img.key).and_then(|d| image::ImageReader::new(std::io::Cursor::new(d.bytes.as_slice())).with_guessed_format().ok()?.into_dimensions().ok());
            if let Some((pw, ph)) = dims {
                let (w, h) = (pw as f32 * 0.75, ph as f32 * 0.75);
                gray += &format!(" fo:clip=\"rect({}, {}, {}, {})\"", pt(c[1] * h), pt(c[2] * w), pt(c[3] * h), pt(c[0] * w));
            }
        }
        let m = pt(img.margin);
        self.auto += &format!(
            "<style:style style:name=\"{pfx}fr{n}\" style:family=\"graphic\"><style:graphic-properties style:wrap=\"{wrap}\"{behind} fo:margin-left=\"{m}\" fo:margin-right=\"{m}\" fo:margin-top=\"{m}\" fo:margin-bottom=\"{m}\" style:vertical-pos=\"{}\" style:vertical-rel=\"{}\" style:horizontal-pos=\"{}\" style:horizontal-rel=\"paragraph\"{opacity}{gray}/></style:style>",
            if img.wrap == Wrap::Inline { "top" } else { "from-top" },
            if img.wrap == Wrap::Inline { "baseline" } else { "paragraph" },
            if img.wrap == Wrap::Inline { "center" } else { "from-left" }
        );
        let title = if img.alt_title.is_empty() { String::new() } else { format!("<svg:title>{}</svg:title>", esc(&img.alt_title)) };
        let desc = if img.alt_text.is_empty() { String::new() } else { format!("<svg:desc>{}</svg:desc>", esc(&img.alt_text)) };
        format!(
            "<draw:frame draw:style-name=\"{}fr{n}\" draw:name=\"wt:{}\" text:anchor-type=\"{anchor}\"{pos} svg:width=\"{}\" svg:height=\"{}\" draw:z-index=\"{n}\"><draw:image xlink:href=\"{href}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>{title}{desc}</draw:frame>",
            self.pfx,
            esc(&img.key),
            pt(img.width),
            pt(img.height)
        )
    }

    fn text_content(s: &str) -> String {
        let mut out = String::new();
        let mut spaces = 0;
        let flush_sp = |n: &mut usize, out: &mut String| {
            if *n == 1 {
                out.push(' ');
            } else if *n > 1 {
                out.push(' ');
                out.push_str(&format!("<text:s text:c=\"{}\"/>", *n - 1));
            }
            *n = 0;
        };
        for c in s.chars() {
            match c {
                ' ' => spaces += 1,
                '\t' => {
                    flush_sp(&mut spaces, &mut out);
                    out.push_str("<text:tab/>");
                }
                '\u{b}' | '\n' => {
                    flush_sp(&mut spaces, &mut out);
                    out.push_str("<text:line-break/>");
                }
                OBJ => {}
                c => {
                    flush_sp(&mut spaces, &mut out);
                    out.push_str(&esc(&c.to_string()));
                }
            }
        }
        flush_sp(&mut spaces, &mut out);
        out
    }

    fn runs(&mut self, out: &mut String, runs: &[Run]) {
        let mut i = 0;
        while i < runs.len() {
            let link = runs[i].link.clone();
            let mut j = i;
            while j < runs.len() && runs[j].link == link {
                j += 1;
            }
            if let Some(l) = &link {
                let href = if let Some(id) = l.strip_prefix("#heading=") {
                    format!("#_wt_h{id}")
                } else if let Some(n) = l.strip_prefix("#bookmark=") {
                    format!("#{n}")
                } else {
                    l.clone()
                };
                out.push_str(&format!("<text:a xlink:type=\"simple\" xlink:href=\"{}\">", esc(&href)));
            }
            for r in &runs[i..j] {
                self.run(out, r);
            }
            if link.is_some() {
                out.push_str("</text:a>");
            }
            i = j;
        }
    }

    fn comment_marks(&mut self, out: &mut String, want: &[u32]) {
        for c in self.open_comments.clone() {
            if !want.contains(&c) {
                out.push_str(&format!("<office:annotation-end office:name=\"__Annotation__{c}\"/>"));
                self.open_comments.retain(|x| *x != c);
            }
        }
        for c in want {
            if self.open_comments.contains(c) {
                continue;
            }
            let Some(cm) = self.doc().comment(*c) else { continue };
            self.n_ann += 1;
            let resolved = if cm.resolved { " loext:resolved=\"true\"" } else { "" };
            let mut a = format!("<office:annotation office:name=\"__Annotation__{c}\"{resolved}><dc:creator>{}</dc:creator><dc:date>{}</dc:date>", esc(&cm.author), esc(&cm.date));
            for l in cm.text.split('\n') {
                a += &format!("<text:p>{}</text:p>", Self::text_content(l));
            }
            a += "</office:annotation>";
            // replies: LibreOffice's threaded annotations
            for (k, r) in cm.replies.iter().enumerate() {
                a += &format!("<office:annotation office:name=\"__Reply__{c}_{k}\" loext:parent-name=\"__Annotation__{c}\"><dc:creator>{}</dc:creator><dc:date>{}</dc:date>", esc(&r.author), esc(&r.date));
                for l in r.text.split('\n') {
                    a += &format!("<text:p>{}</text:p>", Self::text_content(l));
                }
                a += "</office:annotation>";
            }
            out.push_str(&a);
            self.open_comments.push(*c);
        }
    }

    fn run(&mut self, out: &mut String, r: &Run) {
        if matches!(r.rev, Some(Revision { kind: RevKind::Delete, .. })) {
            return; // export the document as it would read with suggestions accepted
        }
        self.comment_marks(out, &r.comments);
        let span = self.text_style(&r.props);
        let open = |out: &mut String| {
            if let Some(s) = &span {
                out.push_str(&format!("<text:span text:style-name=\"{s}\">"));
            }
        };
        let close = |out: &mut String| {
            if span.is_some() {
                out.push_str("</text:span>");
            }
        };
        match r.inline.as_deref() {
            None => {
                open(out);
                out.push_str(&Self::text_content(&r.text));
                close(out);
            }
            Some(Inline::Image(img)) => {
                let f = self.frame(img);
                out.push_str(&f);
            }
            Some(Inline::FootnoteRef(n)) => {
                self.n_note += 1;
                let blocks = self.doc().tabs[self.tab].footnotes.get(n).cloned().unwrap_or_default();
                let mut body = String::new();
                self.blocks(&mut body, &blocks);
                out.push_str(&format!("<text:note text:id=\"ftn{0}\" text:note-class=\"footnote\"><text:note-citation>{0}</text:note-citation><text:note-body>{body}</text:note-body></text:note>", self.n_note));
            }
            Some(Inline::PageNumber) => {
                open(out);
                out.push_str("<text:page-number text:select-page=\"current\">1</text:page-number>");
                close(out);
            }
            Some(Inline::PageCount) => {
                open(out);
                out.push_str("<text:page-count>1</text:page-count>");
                close(out);
            }
            Some(Inline::Bookmark(name)) => out.push_str(&format!("<text:bookmark text:name=\"{}\"/>", esc(name))),
            Some(Inline::Equation(src)) => {
                let st = self.text_style(&CharProps { font: Some("STIX Two Text".into()), italic: Some(true), ..r.props.clone() });
                let text = esc(&crate::equation::display_text(src));
                match st {
                    Some(st) => out.push_str(&format!("<text:span text:style-name=\"{st}\">{text}</text:span>")),
                    None => out.push_str(&text),
                }
            }
            Some(Inline::HRule) | Some(Inline::PageBreak) | Some(Inline::ColumnBreak) => {}
        }
    }

    fn para(&mut self, out: &mut String, p: &Paragraph, master: Option<&str>) {
        // split at hard page / column breaks: ODF breaks are paragraph properties
        let mut segs: Vec<(Option<&str>, &[Run])> = Vec::new();
        let mut start = 0;
        let mut brk: Option<&str> = None;
        for (i, r) in p.runs.iter().enumerate() {
            let b = match r.inline.as_deref() {
                Some(Inline::PageBreak) => Some("page"),
                Some(Inline::ColumnBreak) => Some("column"),
                _ => None,
            };
            if let Some(b) = b {
                segs.push((brk, &p.runs[start..i]));
                brk = Some(b);
                start = i + 1;
            }
        }
        segs.push((brk, &p.runs[start..]));
        let hrule = p.runs.iter().any(|r| matches!(r.inline.as_deref(), Some(Inline::HRule)));
        for (k, (brk, runs)) in segs.into_iter().enumerate() {
            let mut pc = p.clone();
            if hrule && pc.props.border.is_none() {
                pc.props.border = Some(ParaBorder { top: false, bottom: true, left: false, right: false, color: Rgb(160, 160, 160), width: 0.75, padding: 1.0 });
            }
            let st = self.para_style(&pc, brk, if k == 0 { master } else { None });
            let (tag, lvl) = match p.style.heading_level() {
                Some(l) if l > 0 => ("text:h", format!(" text:outline-level=\"{l}\"")),
                _ => ("text:p", String::new()),
            };
            out.push_str(&format!("<{tag} text:style-name=\"{st}\"{lvl}>"));
            if k == 0 && p.style.outline_level().is_some() {
                out.push_str(&format!("<text:bookmark text:name=\"_wt_h{}\"/>", p.id));
            }
            self.runs(out, runs);
            out.push_str(&format!("</{tag}>"));
        }
    }

    fn table(&mut self, out: &mut String, t: &Table) {
        self.n_tbl += 1;
        let tn = format!("{}Table{}", self.pfx, self.n_tbl);
        let align = match t.align {
            Align::Center => "center",
            Align::Right => "right",
            _ => "left",
        };
        self.auto += &format!("<style:style style:name=\"{tn}\" style:family=\"table\"><style:table-properties style:width=\"{}\" table:align=\"{align}\" fo:margin-left=\"{}\"/></style:style>", pt(t.width()), pt(t.indent));
        out.push_str(&format!("<table:table table:name=\"{tn}\" table:style-name=\"{tn}\">"));
        for (i, w) in t.col_widths.iter().enumerate() {
            self.auto += &format!("<style:style style:name=\"{tn}.C{i}\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"{}\"/></style:style>", pt(*w));
            out.push_str(&format!("<table:table-column table:style-name=\"{tn}.C{i}\"/>"));
        }
        let border = if t.border_width > 0.0 { format!("{} solid #{}", pt(t.border_width), t.border_color.hex().to_lowercase()) } else { "none".into() };
        let pinned = t.pinned_header_rows as usize;
        for (r, row) in t.rows.iter().enumerate() {
            if r == 0 && pinned > 0 {
                out.push_str("<table:table-header-rows>");
            }
            let rs = format!("{tn}.R{r}");
            self.auto += &format!("<style:style style:name=\"{rs}\" style:family=\"table-row\"><style:table-row-properties{}/></style:style>", if row.min_height > 0.0 { format!(" style:min-row-height=\"{}\"", pt(row.min_height)) } else { String::new() });
            out.push_str(&format!("<table:table-row table:style-name=\"{rs}\">"));
            for (c, cell) in row.cells.iter().enumerate().take(t.ncols()) {
                if cell.covered {
                    out.push_str("<table:covered-table-cell/>");
                    continue;
                }
                let va = match cell.v_align {
                    VAlign::Top => "top",
                    VAlign::Middle => "middle",
                    VAlign::Bottom => "bottom",
                };
                let bg = cell.bg.map(|b| format!(" fo:background-color=\"#{}\"", b.hex().to_lowercase())).unwrap_or_default();
                let key = format!("C|{border}|{va}|{bg}|{}", t.cell_padding);
                let cs = match self.auto_names.get(&key) {
                    Some(n) => n.clone(),
                    None => {
                        let n = format!("{tn}.Cell{r}_{c}");
                        self.auto += &format!("<style:style style:name=\"{n}\" style:family=\"table-cell\"><style:table-cell-properties fo:border=\"{border}\" fo:padding=\"{}\" style:vertical-align=\"{va}\"{bg}/></style:style>", pt(t.cell_padding));
                        self.auto_names.insert(key, n.clone());
                        n
                    }
                };
                let mut span = String::new();
                if cell.col_span > 1 {
                    span += &format!(" table:number-columns-spanned=\"{}\"", cell.col_span);
                }
                if cell.row_span > 1 {
                    span += &format!(" table:number-rows-spanned=\"{}\"", cell.row_span);
                }
                out.push_str(&format!("<table:table-cell table:style-name=\"{cs}\" office:value-type=\"string\"{span}>"));
                self.blocks(out, &cell.blocks);
                out.push_str("</table:table-cell>");
            }
            out.push_str("</table:table-row>");
            if pinned > 0 && r + 1 == pinned.min(t.rows.len()) {
                out.push_str("</table:table-header-rows>");
            }
        }
        out.push_str("</table:table>");
    }

    fn toc(&mut self, out: &mut String, t: &Toc) {
        let mut entries = Vec::new();
        crate::model::ops::for_each_para(&self.doc().tabs[self.tab].blocks, &mut |p: &Paragraph| {
            if let Some(l) = p.style.outline_level().filter(|_| p.style != StyleId::Title) {
                if l <= t.levels {
                    entries.push((p.id, l, p.plain_text()));
                }
            }
        });
        out.push_str(&format!("<text:table-of-content text:name=\"Table of Contents{}\"><text:table-of-content-source text:outline-level=\"{}\"/><text:index-body>", self.n_tbl + 100, t.levels.clamp(1, 10)));
        for (id, l, txt) in entries {
            let st = self.para_style(&Paragraph { props: ParaProps { indent_left: Some(18.0 * (l as f32 - 1.0)), space_after: Some(3.0), ..Default::default() }, ..Paragraph::new(StyleId::Normal) }, None, None);
            if t.show_links {
                out.push_str(&format!("<text:p text:style-name=\"{st}\"><text:a xlink:type=\"simple\" xlink:href=\"#_wt_h{id}\">{}</text:a></text:p>", esc(&txt)));
            } else {
                out.push_str(&format!("<text:p text:style-name=\"{st}\">{}</text:p>", esc(&txt)));
            }
        }
        out.push_str("</text:index-body></text:table-of-content>");
    }

    /// Blocks with list grouping. `masters`: block index -> master page to start there.
    fn blocks_with(&mut self, out: &mut String, blocks: &[Block], masters: &HashMap<usize, String>) {
        // open list nesting: Vec<(list id, item open)>
        let mut stack: Vec<bool> = Vec::new();
        let mut cur_list: Option<u32> = None;
        let close_all = |out: &mut String, stack: &mut Vec<bool>| {
            while let Some(open) = stack.pop() {
                if open {
                    out.push_str("</text:list-item>");
                }
                out.push_str("</text:list>");
            }
        };
        for (i, b) in blocks.iter().enumerate() {
            let master = masters.get(&i).map(|s| s.as_str());
            match b {
                Block::Para(p) if p.list.is_some() => {
                    let li = p.list.as_ref().unwrap();
                    if cur_list != Some(li.list) {
                        close_all(out, &mut stack);
                        cur_list = Some(li.list);
                    }
                    let want = li.level as usize + 1;
                    if stack.is_empty() {
                        out.push_str(&format!("<text:list text:style-name=\"L{}\">", li.list));
                        stack.push(false);
                    }
                    while stack.len() < want {
                        if !*stack.last().unwrap() {
                            out.push_str("<text:list-item>");
                            *stack.last_mut().unwrap() = true;
                        }
                        out.push_str("<text:list>");
                        stack.push(false);
                    }
                    while stack.len() > want {
                        if stack.pop().unwrap() {
                            out.push_str("</text:list-item>");
                        }
                        out.push_str("</text:list>");
                    }
                    if *stack.last().unwrap() {
                        out.push_str("</text:list-item>");
                    }
                    // a ticked checklist item uses the list's "checked" variant
                    if li.checked && self.doc().lists.get(&li.list).is_some_and(|d| d.kind == ListKind::Check) {
                        out.push_str(&format!("<text:list-item text:style-override=\"L{}c\">", li.list));
                    } else {
                        out.push_str("<text:list-item>");
                    }
                    *stack.last_mut().unwrap() = true;
                    self.para(out, p, master);
                }
                other => {
                    close_all(out, &mut stack);
                    cur_list = None;
                    match other {
                        Block::Para(p) => self.para(out, p, master),
                        Block::Table(t) => {
                            if let Some(m) = master {
                                let st = self.para_style(&Paragraph::new(StyleId::Normal), None, Some(m));
                                out.push_str(&format!("<text:p text:style-name=\"{st}\"/>"));
                            }
                            self.table(out, t)
                        }
                        Block::Toc(t) => self.toc(out, t),
                        Block::SectionBreak(_) => {}
                    }
                }
            }
        }
        close_all(out, &mut stack);
    }

    fn blocks(&mut self, out: &mut String, blocks: &[Block]) {
        self.blocks_with(out, blocks, &HashMap::new());
        if blocks.is_empty() {
            out.push_str("<text:p/>");
        }
    }

    fn list_styles(&self) -> String {
        let mut s = String::new();
        for (id, def) in &self.doc().lists {
            s += &format!("<text:list-style style:name=\"L{id}\">");
            for l in 1..=10u8 {
                let lv = (l - 1) % 3;
                let ind = format!("<style:list-level-properties text:list-level-position-and-space-mode=\"label-alignment\"><style:list-level-label-alignment text:label-followed-by=\"listtab\" text:list-tab-stop-position=\"{0}\" fo:text-indent=\"-18pt\" fo:margin-left=\"{0}\"/></style:list-level-properties>", pt(36.0 * l as f32));
                match def.kind {
                    ListKind::Bullet | ListKind::Check => {
                        let ch = if def.kind == ListKind::Check { "\u{2610}".to_string() } else { crate::layout::BULLET_PRESETS[(def.preset as usize).min(6)][lv as usize].to_string() };
                        s += &format!("<text:list-level-style-bullet text:level=\"{l}\" text:bullet-char=\"{}\">{ind}</text:list-level-style-bullet>", esc(&ch));
                    }
                    ListKind::Numbered => {
                        let (fmt, suf) = match (def.preset, lv) {
                            (1, 0) => ("1", ")"),
                            (1, 1) => ("a", ")"),
                            (1, _) => ("i", ")"),
                            (3, 0) => ("A", "."),
                            (4, 0) => ("I", "."),
                            (4, 1) => ("A", "."),
                            (4, _) => ("1", "."),
                            (5, _) => ("1", "."),
                            (_, 0) => ("1", "."),
                            (_, 1) => ("a", "."),
                            _ => ("i", "."),
                        };
                        let mut disp = if def.preset == 5 { format!(" text:display-levels=\"{l}\"") } else { String::new() };
                        if let (1, Some(st)) = (l, def.start) {
                            disp += &format!(" text:start-value=\"{st}\"");
                        }
                        s += &format!("<text:list-level-style-number text:level=\"{l}\" style:num-suffix=\"{suf}\" style:num-format=\"{fmt}\"{disp}>{ind}</text:list-level-style-number>");
                    }
                }
            }
            s += "</text:list-style>";
            if def.kind == ListKind::Check {
                s += &format!("<text:list-style style:name=\"L{id}c\">");
                for l in 1..=10u8 {
                    s += &format!("<text:list-level-style-bullet text:level=\"{l}\" text:bullet-char=\"☑\"><style:list-level-properties text:list-level-position-and-space-mode=\"label-alignment\"><style:list-level-label-alignment text:label-followed-by=\"listtab\" text:list-tab-stop-position=\"{0}\" fo:text-indent=\"-18pt\" fo:margin-left=\"{0}\"/></style:list-level-properties></text:list-level-style-bullet>", pt(36.0 * l as f32));
                }
                s += "</text:list-style>";
            }
        }
        s
    }

    fn named_styles(&self) -> String {
        let st = &self.doc().styles;
        let n = st.normal();
        let mut s = format!(
            "<style:default-style style:family=\"paragraph\"><style:paragraph-properties style:tab-stop-distance=\"36pt\"/><style:text-properties fo:font-family=\"Arimo\" fo:font-size=\"11pt\" fo:language=\"en\" fo:country=\"US\"/></style:default-style><style:style style:name=\"Standard\" style:family=\"paragraph\" style:class=\"text\"><style:paragraph-properties{}/><style:text-properties{}/></style:style>",
            para_props(&n.para, None),
            text_props(&n.char)
        );
        for id in StyleId::ALL.iter().skip(1) {
            let def = st.defs.get(id).cloned().unwrap_or_else(|| StyleSheet::default().defs[id].clone());
            let display = match id {
                StyleId::Title => "Title".to_string(),
                StyleId::Subtitle => "Subtitle".to_string(),
                h => format!("Heading {}", h.heading_level().unwrap_or(1)),
            };
            let lvl = id.heading_level().filter(|l| *l > 0).map(|l| format!(" style:default-outline-level=\"{l}\"")).unwrap_or_default();
            s += &format!(
                "<style:style style:name=\"{}\" style:display-name=\"{display}\" style:family=\"paragraph\" style:parent-style-name=\"Standard\" style:next-style-name=\"Standard\"{lvl} style:class=\"text\"><style:paragraph-properties{}/><style:text-properties{}/></style:style>",
                heading_style_name(*id),
                para_props(&def.para, None),
                text_props(&def.char)
            );
        }
        s
    }
}

pub fn write(doc: &Document) -> Res<Vec<u8>> {
    let mut w = W { doc: Some(doc), ..Default::default() };
    let mut hw = W { doc: Some(doc), pfx: "M", ..Default::default() };
    let mut body = String::new();
    let mut page_layouts = String::new();
    let mut masters = String::new();
    let mut mp_n = 0;
    for (ti, tab) in doc.tabs.iter().enumerate() {
        w.tab = ti;
        hw.tab = ti;
        // one master page per section
        let mut starts: HashMap<usize, String> = HashMap::new();
        for (si, (bi, sec)) in tab.sections().into_iter().enumerate() {
            mp_n += 1;
            let name = format!("MP{mp_n}");
            let (pw, ph) = sec.page_wh();
            // linked headers inherit from the previous section
            let resolve = |header: bool, kind: HfKind| -> Option<HeaderFooter> {
                let secs = tab.sections();
                let mut k = si as isize;
                while k >= 0 {
                    let s = secs[k as usize].1;
                    if let Some(h) = s.hf(header, kind) {
                        return Some(h.clone());
                    }
                    let linked = if header { s.header_linked } else { s.footer_linked };
                    if !linked {
                        return None;
                    }
                    k -= 1;
                }
                None
            };
            // [footer, header]
            let hdr = [resolve(false, HfKind::Default), resolve(true, HfKind::Default)];
            let has_h = hdr[1].is_some() || (sec.different_first && resolve(true, HfKind::First).is_some());
            let has_f = hdr[0].is_some() || (sec.different_first && resolve(false, HfKind::First).is_some());
            // ODF page margins run to the header/footer when there is one, else to the body
            let (m_top, m_bottom) = (if has_h { sec.header_margin } else { sec.margins.top }, if has_f { sec.footer_margin } else { sec.margins.bottom });
            let hdr_h = (sec.margins.top - sec.header_margin).max(0.0);
            let ftr_h = (sec.margins.bottom - sec.footer_margin).max(0.0);
            page_layouts += &format!(
                "<style:page-layout style:name=\"pm{mp_n}\"><style:page-layout-properties fo:page-width=\"{}\" fo:page-height=\"{}\" style:print-orientation=\"{}\" fo:margin-top=\"{}\" fo:margin-bottom=\"{}\" fo:margin-left=\"{}\" fo:margin-right=\"{}\"{}{}><style:columns fo:column-count=\"{}\" fo:column-gap=\"{}\"/></style:page-layout-properties><style:header-style><style:header-footer-properties fo:min-height=\"0pt\" fo:margin-bottom=\"{}\"/></style:header-style><style:footer-style><style:header-footer-properties fo:min-height=\"0pt\" fo:margin-top=\"{}\"/></style:footer-style></style:page-layout>",
                pt(pw),
                pt(ph),
                if sec.landscape { "landscape" } else { "portrait" },
                pt(m_top),
                pt(m_bottom),
                pt(sec.margins.left),
                pt(sec.margins.right),
                if doc.page_color != Rgb::WHITE { format!(" fo:background-color=\"#{}\"", doc.page_color.hex().to_lowercase()) } else { String::new() },
                if let Some(s) = sec.page_start { format!(" style:first-page-number=\"{s}\"") } else { String::new() },
                sec.columns.max(1),
                pt(sec.column_gap),
                pt(hdr_h.max(0.0) - 0.0),
                pt(ftr_h.max(0.0))
            );
            let mut hf = String::new();
            // comment ranges can't run from one header/footer into another
            let close = |hw: &mut W, c: &mut String| {
                for id in std::mem::take(&mut hw.open_comments) {
                    *c += &format!("<office:annotation-end office:name=\"__Annotation__{id}\"/>");
                }
                *c = fix_trailing_annotation_ends(std::mem::take(c));
            };
            for (header, tag) in [(true, "header"), (false, "footer")] {
                if let Some(h) = &hdr[header as usize] {
                    let mut c = String::new();
                    hw.blocks(&mut c, &h.blocks);
                    close(&mut hw, &mut c);
                    hf += &format!("<style:{tag}>{c}</style:{tag}>");
                }
                if sec.different_first {
                    let mut c = String::new();
                    if let Some(h) = resolve(header, HfKind::First) {
                        hw.blocks(&mut c, &h.blocks);
                        close(&mut hw, &mut c);
                    } else {
                        c.push_str("<text:p/>");
                    }
                    hf += &format!("<style:{tag}-first>{c}</style:{tag}-first>");
                }
            }
            masters += &format!("<style:master-page style:name=\"{name}\" style:page-layout-name=\"pm{mp_n}\">{hf}</style:master-page>");
            starts.insert(bi, name);
        }
        w.blocks_with(&mut body, &tab.blocks, &starts);
    }
    for c in w.open_comments.clone() {
        body += &format!("<office:annotation-end office:name=\"__Annotation__{c}\"/>");
    }
    w.pictures.append(&mut hw.pictures);
    let body = fix_trailing_annotation_ends(body);
    let list_styles = w.list_styles();
    let named = w.named_styles();
    let content = format!(
        "{XML_DECL}<office:document-content {NS}><office:automatic-styles>{}</office:automatic-styles><office:body><office:text>{body}</office:text></office:body></office:document-content>",
        w.auto
    );
    let styles = format!(
        "{XML_DECL}<office:document-styles {NS}><office:styles>{named}{list_styles}</office:styles><office:automatic-styles>{page_layouts}{}</office:automatic-styles><office:master-styles>{masters}</office:master-styles></office:document-styles>",
        hw.auto
    );
    let meta = format!(
        "{XML_DECL}<office:document-meta {NS}><office:meta><meta:generator>WayType/{}</meta:generator><dc:title>{}</dc:title><dc:date>{}</dc:date></office:meta></office:document-meta>",
        env!("CARGO_PKG_VERSION"),
        esc(&doc.title),
        chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S")
    );
    let mut manifest = String::from(XML_DECL);
    manifest += "<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\"><manifest:file-entry manifest:full-path=\"/\" manifest:version=\"1.3\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/><manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"styles.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"meta.xml\" manifest:media-type=\"text/xml\"/>";
    for (k, p) in &w.pictures {
        let mime = doc.images.get(k).map(|d| d.mime.clone()).unwrap_or_else(|| "image/png".into());
        manifest += &format!("<manifest:file-entry manifest:full-path=\"{p}\" manifest:media-type=\"{mime}\"/>");
    }
    manifest += "</manifest:manifest>";

    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflate = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut put = |name: &str, data: &[u8], o: zip::write::SimpleFileOptions| -> Res<()> {
        z.start_file(name, o).map_err(|e| e.to_string())?;
        z.write_all(data).map_err(|e| e.to_string())
    };
    put("mimetype", b"application/vnd.oasis.opendocument.text", stored)?;
    put("META-INF/manifest.xml", manifest.as_bytes(), deflate)?;
    put("content.xml", content.as_bytes(), deflate)?;
    put("styles.xml", styles.as_bytes(), deflate)?;
    put("meta.xml", meta.as_bytes(), deflate)?;
    for (k, p) in &w.pictures {
        if let Some(d) = doc.images.get(k) {
            put(p, &d.bytes, stored)?;
        }
    }
    drop(put);
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}

/// `<office:annotation-end>` must sit inside a paragraph: move trailing ones into the last one.
fn fix_trailing_annotation_ends(mut body: String) -> String {
    let mut ends = String::new();
    while let Some(i) = body.rfind("<office:annotation-end") {
        if !body[i..].ends_with("\"/>") || body[i..].matches('<').count() != 1 {
            break;
        }
        ends.insert_str(0, &body[i..]);
        body.truncate(i);
    }
    if ends.is_empty() {
        return body;
    }
    for close in ["</text:p>", "</text:h>"] {
        if body.ends_with(close) {
            let at = body.len() - close.len();
            body.insert_str(at, &ends);
            return body;
        }
    }
    body + "<text:p>" + &ends + "</text:p>"
}

// ------------------------------------------------------------------ reader

fn length(v: &str) -> Option<f32> {
    let v = v.trim();
    let (num, unit): (String, String) = (v.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect(), v.chars().skip_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect());
    let n: f32 = num.parse().ok()?;
    Some(match unit.trim() {
        "pt" | "" => n,
        "in" | "inch" => n * 72.0,
        "cm" => n * 72.0 / 2.54,
        "mm" => n * 72.0 / 25.4,
        "pc" => n * 12.0,
        "px" => n * 0.75,
        _ => return None,
    })
}

fn color(v: Option<&str>) -> Option<Rgb> {
    let v = v?;
    if v == "transparent" {
        return None;
    }
    Rgb::from_hex(v)
}

#[derive(Clone, Default)]
struct OStyle {
    parent: Option<String>,
    display: String,
    pp: Option<El>,
    tp: Option<El>,
    master: Option<String>,
    cell: Option<El>,
    graphic: Option<El>,
    col_w: Option<f32>,
    row_h: Option<f32>,
}

struct Rd<'a> {
    files: &'a HashMap<String, Vec<u8>>,
    doc: Document,
    styles: HashMap<String, OStyle>,
    list_styles: HashMap<String, (ListKind, u8, Option<u32>)>,
    list_ids: HashMap<String, u32>,
    default_tp: Option<El>,
    default_pp: Option<El>,
    masters: HashMap<String, (Section, Option<String>)>,
    open_comments: Vec<u32>,
    ann_names: HashMap<String, u32>,
    /// names of annotations that have an `annotation-end` (range comments)
    ann_ends: std::collections::HashSet<String>,
    /// point comments waiting for the next run
    point_comments: std::cell::RefCell<Vec<u32>>,
    /// list styles whose bullet is a ticked box
    checked_styles: std::collections::HashSet<String>,
    bm_para: HashMap<String, u64>,
    cur_para: u64,
    footnotes: BTreeMap<u32, Vec<Block>>,
    pending_master: Option<String>,
}

fn char_props(t: &El) -> CharProps {
    let mut c = CharProps::default();
    c.font = t.attr("fo:font-family").or_else(|| t.attr("style:font-name")).map(|s| s.trim_matches('\'').to_string());
    c.size = t.attr("fo:font-size").and_then(length);
    c.bold = t.attr("fo:font-weight").map(|w| w == "bold" || w.parse::<u32>().map(|n| n >= 600).unwrap_or(false));
    c.italic = t.attr("fo:font-style").map(|s| s == "italic" || s == "oblique");
    c.underline = t.attr("style:text-underline-style").map(|s| s != "none");
    c.strike = t.attr("style:text-line-through-style").map(|s| s != "none");
    c.color = color(t.attr("fo:color"));
    c.highlight = color(t.attr("fo:background-color"));
    c.vert = t.attr("style:text-position").map(|p| {
        if p.starts_with("super") || p.trim_start().starts_with(|ch: char| ch.is_ascii_digit() && ch != '0') {
            VertAlign::Super
        } else if p.starts_with("sub") || p.trim_start().starts_with('-') {
            VertAlign::Sub
        } else {
            VertAlign::Baseline
        }
    });
    c
}

fn para_props_of(p: &El) -> ParaProps {
    let mut r = ParaProps::default();
    r.align = p.attr("fo:text-align").map(|a| match a {
        "center" => Align::Center,
        "end" | "right" => Align::Right,
        "justify" => Align::Justify,
        _ => Align::Left,
    });
    r.line_spacing = p.attr("fo:line-height").and_then(|l| l.strip_suffix('%').and_then(|v| v.parse::<f32>().ok()).map(|v| v / 100.0).or_else(|| length(l).map(|v| v / 12.65)));
    r.space_before = p.attr("fo:margin-top").and_then(length);
    r.space_after = p.attr("fo:margin-bottom").and_then(length);
    r.indent_left = p.attr("fo:margin-left").and_then(length);
    r.indent_right = p.attr("fo:margin-right").and_then(length);
    r.indent_first = p.attr("fo:text-indent").and_then(length);
    r.keep_with_next = p.attr("fo:keep-with-next").map(|v| v == "always");
    r.keep_together = p.attr("fo:keep-together").map(|v| v == "always");
    r.page_break_before = p.attr("fo:break-before").map(|v| v == "page");
    r.shading = color(p.attr("fo:background-color")).filter(|c| *c != Rgb::WHITE);
    let side = |n: &str| p.attr(&format!("fo:border-{n}")).or_else(|| p.attr("fo:border")).filter(|v| *v != "none");
    if ["top", "bottom", "left", "right"].iter().any(|n| side(n).is_some()) {
        let any = ["top", "bottom", "left", "right"].iter().find_map(|n| side(n)).unwrap_or("");
        let mut width = 1.0;
        let mut col = Rgb::BLACK;
        for part in any.split_whitespace() {
            if let Some(l) = length(part) {
                width = l;
            } else if let Some(c) = Rgb::from_hex(part) {
                col = c;
            }
        }
        r.border = Some(ParaBorder { top: side("top").is_some(), bottom: side("bottom").is_some(), left: side("left").is_some(), right: side("right").is_some(), color: col, width, padding: p.attr("fo:padding").and_then(length).unwrap_or(1.0) });
    }
    r
}

fn diff<T: PartialEq + Clone>(a: &Option<T>, b: &Option<T>) -> Option<T> {
    if a.is_some() && a != b { a.clone() } else { None }
}

fn diff_char(a: &CharProps, b: &CharProps) -> CharProps {
    CharProps { font: diff(&a.font, &b.font), size: diff(&a.size, &b.size), bold: diff(&a.bold, &b.bold), italic: diff(&a.italic, &b.italic), underline: diff(&a.underline, &b.underline), strike: diff(&a.strike, &b.strike), color: diff(&a.color, &b.color), highlight: diff(&a.highlight, &b.highlight), vert: diff(&a.vert, &b.vert) }
}

fn diff_para(a: &ParaProps, b: &ParaProps) -> ParaProps {
    ParaProps {
        align: diff(&a.align, &b.align),
        line_spacing: diff(&a.line_spacing, &b.line_spacing),
        space_before: diff(&a.space_before, &b.space_before),
        space_after: diff(&a.space_after, &b.space_after),
        indent_left: diff(&a.indent_left, &b.indent_left),
        indent_right: diff(&a.indent_right, &b.indent_right),
        indent_first: diff(&a.indent_first, &b.indent_first),
        keep_with_next: diff(&a.keep_with_next, &b.keep_with_next),
        keep_together: diff(&a.keep_together, &b.keep_together),
        page_break_before: diff(&a.page_break_before, &b.page_break_before),
        shading: diff(&a.shading, &b.shading),
        border: diff(&a.border, &b.border),
    }
}

impl<'a> Rd<'a> {
    fn load_styles(&mut self, x: &El) {
        for sec in ["styles", "automatic-styles"] {
            let Some(s) = x.child(sec) else { continue };
            for st in s.elems() {
                match st.local() {
                    "style" => {
                        let name = st.attr("style:name").unwrap_or("").to_string();
                        let o = OStyle {
                            parent: st.attr("style:parent-style-name").map(|s| s.to_string()),
                            display: st.attr("style:display-name").unwrap_or(&name).to_string(),
                            pp: st.child("paragraph-properties").cloned(),
                            tp: st.child("text-properties").cloned(),
                            master: st.attr("style:master-page-name").filter(|m| !m.is_empty()).map(|s| s.to_string()),
                            cell: st.child("table-cell-properties").cloned(),
                            graphic: st.child("graphic-properties").cloned(),
                            col_w: st.child("table-column-properties").and_then(|c| c.attr("style:column-width")).and_then(length),
                            row_h: st.child("table-row-properties").and_then(|c| c.attr("style:min-row-height").or_else(|| c.attr("style:row-height"))).and_then(length),
                        };
                        self.styles.insert(name, o);
                    }
                    "default-style" if st.attr("style:family") == Some("paragraph") => {
                        self.default_pp = st.child("paragraph-properties").cloned();
                        self.default_tp = st.child("text-properties").cloned();
                    }
                    "list-style" => {
                        let name = st.attr("style:name").unwrap_or("").to_string();
                        let first = st.elems().next();
                        let v = match first {
                            Some(l) if l.is("list-level-style-bullet") => {
                                let ch = l.attr("text:bullet-char").unwrap_or("\u{2022}");
                                if ["\u{2611}", "\u{2612}"].contains(&ch) {
                                    self.checked_styles.insert(name.clone());
                                }
                                if ["\u{2610}", "\u{2611}", "\u{2612}", "\u{25A1}"].contains(&ch) {
                                    (ListKind::Check, 0, None)
                                } else {
                                    let p = crate::layout::BULLET_PRESETS.iter().position(|ps| ps[0] == ch).unwrap_or(if ch == "-" || ch == "\u{2013}" { 6 } else { 0 });
                                    (ListKind::Bullet, p as u8, None)
                                }
                            }
                            Some(l) if l.is("list-level-style-number") => {
                                let fmt = l.attr("style:num-format").unwrap_or("1");
                                let suf = l.attr("style:num-suffix").unwrap_or(".");
                                let multi = st.elems().nth(1).and_then(|l2| l2.attr("text:display-levels")).map(|d| d != "1").unwrap_or(false);
                                let p = match (fmt, suf) {
                                    _ if multi => 5,
                                    ("1", ")") => 1,
                                    ("A", _) => 3,
                                    ("I", _) => 4,
                                    _ => 0,
                                };
                                let start = l.attr("text:start-value").and_then(|v| v.parse::<u32>().ok()).filter(|s| *s != 1);
                                (ListKind::Numbered, p, start)
                            }
                            _ => (ListKind::Bullet, 0, None),
                        };
                        self.list_styles.insert(name, v);
                    }
                    _ => {}
                }
            }
        }
    }

    fn chain(&self, name: &str) -> Vec<&OStyle> {
        let mut v = Vec::new();
        let mut cur = Some(name.to_string());
        let mut n = 0;
        while let Some(c) = cur {
            n += 1;
            if n > 20 {
                break;
            }
            match self.styles.get(&c) {
                Some(s) => {
                    v.push(s);
                    cur = s.parent.clone();
                }
                None => break,
            }
        }
        v.reverse();
        v
    }

    fn resolved(&self, name: &str) -> (CharProps, ParaProps) {
        let mut c = self.default_tp.as_ref().map(char_props).unwrap_or_default();
        let mut p = self.default_pp.as_ref().map(para_props_of).unwrap_or_default();
        for s in self.chain(name) {
            if let Some(t) = &s.tp {
                c = c.merged(&char_props(t));
            }
            if let Some(pp) = &s.pp {
                p = p.merged(&para_props_of(pp));
            }
        }
        (c, p)
    }

    fn map_style(&self, name: &str, outline: Option<u8>) -> StyleId {
        for s in self.chain(name).iter().rev() {
            let d = s.display.to_lowercase();
            let id = StyleId::from_docx(&d);
            if id != StyleId::Normal {
                return id;
            }
            if d == "heading" {
                break;
            }
        }
        match outline {
            Some(l) if l > 0 => StyleId::from_heading(l),
            _ => StyleId::Normal,
        }
    }

    fn builtin(&self, sid: StyleId) -> String {
        let want = heading_style_name(sid);
        if self.styles.contains_key(want) {
            return want.into();
        }
        self.styles.iter().find(|(_, s)| StyleId::from_docx(&s.display.to_lowercase()) == sid && sid != StyleId::Normal).map(|(k, _)| k.clone()).unwrap_or_else(|| "Standard".into())
    }

    fn picture(&mut self, href: &str) -> Option<(String, u32, u32)> {
        let bytes = self.files.get(&href.trim_start_matches("./").to_lowercase())?.clone();
        self.doc.add_image(bytes)
    }

    fn blocks(&mut self, parent: &El, out: &mut Vec<Block>, list: Option<(u32, u8)>) {
        for e in parent.elems() {
            match e.local() {
                "p" | "h" => self.paragraph(e, out, list),
                "list" => {
                    let style = e.attr("text:style-name").map(|s| s.to_string());
                    let (lid, lvl) = match (list, &style) {
                        (Some((id, l)), _) => (id, l.saturating_add(1)),
                        (None, Some(st)) => {
                            let id = match self.list_ids.get(st) {
                                Some(id) => *id,
                                None => {
                                    let (k, p, start) = self.list_styles.get(st).copied().unwrap_or((ListKind::Bullet, 0, None));
                                    let id = self.doc.new_list(k, p);
                                    if let Some(d) = self.doc.lists.get_mut(&id) {
                                        d.start = start;
                                    }
                                    self.list_ids.insert(st.clone(), id);
                                    id
                                }
                            };
                            (id, 0)
                        }
                        (None, None) => (self.doc.new_list(ListKind::Bullet, 0), 0),
                    };
                    for item in e.elems().filter(|i| i.is("list-item") || i.is("list-header")) {
                        let before = out.len();
                        self.blocks(item, out, Some((lid, lvl)));
                        if item.attr("text:style-override").is_some_and(|s| self.checked_styles.contains(s)) {
                            if let Some(Block::Para(p)) = out[before..].iter_mut().find(|b| matches!(b, Block::Para(p) if p.list.is_some())) {
                                if let Some(li) = &mut p.list {
                                    li.checked = true;
                                }
                            }
                        }
                    }
                }
                "table" => {
                    let t = self.table(e);
                    out.push(Block::Table(t));
                }
                "table-of-content" => {
                    let levels = e.child("table-of-content-source").and_then(|s| s.attr_f("text:outline-level")).map(|v| v as u8).unwrap_or(3);
                    let mut tabs = Vec::new();
                    if let Some(b) = e.child("index-body") {
                        b.find_all("tab", &mut tabs);
                    }
                    let numbered = !tabs.is_empty();
                    let mut links = Vec::new();
                    if let Some(b) = e.child("index-body") {
                        b.find_all("a", &mut links);
                    }
                    let style = if numbered { TocStyle::Dotted } else { TocStyle::Links };
                    out.push(Block::Toc(Toc { id: new_id(), style, show_numbers: numbered, show_links: !links.is_empty() || !numbered, levels: levels.clamp(1, 6) }));
                }
                "section" | "soft-page-break" | "index-body" => self.blocks(e, out, list),
                _ => {}
            }
        }
    }

    fn paragraph(&mut self, e: &El, out: &mut Vec<Block>, list: Option<(u32, u8)>) {
        let sname = e.attr("text:style-name").unwrap_or("Standard").to_string();
        let outline = e.attr_f("text:outline-level").map(|v| v as u8).filter(|_| e.is("h"));
        let sid = self.map_style(&sname, outline);
        let mut p = Paragraph::new(sid);
        let (sc, sp) = self.resolved(&sname);
        let (bc, bp) = self.resolved(&self.builtin(sid));
        let extra_c = diff_char(&sc, &bc);
        p.props = diff_para(&sp, &bp);
        // a master page on the paragraph's own (automatic) style starts a new page; one on
        // a shared named style would otherwise break before every paragraph using it
        if let Some(m) = self.chain(&sname).first().and_then(|s| s.master.clone()) {
            self.pending_master = Some(m);
        }
        if let Some((lid, lvl)) = list {
            p.list = Some(ListItem { list: lid, level: lvl.min(8), checked: false });
            p.props.indent_left = p.props.indent_left.filter(|v| (v - (36.0 + 36.0 * lvl as f32)).abs() > 1.0 && *v > 0.5);
            p.props.indent_first = p.props.indent_first.filter(|v| (v + 18.0).abs() > 1.0 && v.abs() > 0.5);
        }
        p.mark = extra_c.clone();
        self.cur_para = p.id;
        // a column break before the paragraph (how breaks inside a paragraph are written)
        if self.chain(&sname).iter().find_map(|s| s.pp.as_ref().and_then(|pp| pp.attr("fo:break-before"))) == Some("column") {
            self.push_obj(&mut p, Inline::ColumnBreak, &extra_c, &None);
        }
        self.content(e, &mut p, &extra_c, None);
        p.normalize();
        if let Some(m) = self.pending_master.take() {
            if !out.is_empty() || self.doc.tabs[0].blocks.len() > 1 {
                if let Some((sec, _)) = self.masters.get(&m).cloned() {
                    out.push(Block::SectionBreak(SectionBreak { kind: BreakKind::NextPage, section: sec }));
                }
            } else {
                self.pending_master = Some(m);
                self.pending_first_master();
            }
        }
        out.push(Block::Para(p));
    }

    fn pending_first_master(&mut self) {
        if let Some(m) = self.pending_master.take() {
            if let Some((sec, _)) = self.masters.get(&m).cloned() {
                self.doc.tabs[0].first_section = sec;
            }
        }
    }

    fn push_text(&self, p: &mut Paragraph, t: &str, props: &CharProps, link: &Option<String>) {
        if t.is_empty() {
            return;
        }
        p.runs.push(Run { text: t.to_string(), props: props.clone(), link: link.clone(), inline: None, comments: self.run_comments(), rev: None });
    }

    fn run_comments(&self) -> Vec<u32> {
        let mut c = self.open_comments.clone();
        for id in self.point_comments.borrow_mut().drain(..) {
            if !c.contains(&id) {
                c.push(id);
            }
        }
        c
    }

    fn push_obj(&self, p: &mut Paragraph, i: Inline, props: &CharProps, link: &Option<String>) {
        p.runs.push(Run { text: OBJ.to_string(), props: props.clone(), link: link.clone(), inline: Some(Box::new(i)), comments: self.run_comments(), rev: None });
    }

    fn content(&mut self, el: &El, p: &mut Paragraph, props: &CharProps, link: Option<String>) {
        for n in &el.children {
            match n {
                Node::Text(t) => {
                    // collapse XML whitespace like ODF does: runs of white space are one
                    // space, and none at the start of a paragraph
                    let mut s = String::with_capacity(t.len());
                    let mut prev_ws = p.runs.last().map(|r| r.text.ends_with(' ') && r.inline.is_none()).unwrap_or(true);
                    for ch in t.chars() {
                        if matches!(ch, ' ' | '\t' | '\n' | '\r') {
                            if !prev_ws {
                                s.push(' ');
                            }
                            prev_ws = true;
                        } else {
                            s.push(ch);
                            prev_ws = false;
                        }
                    }
                    self.push_text(p, &s, props, &link);
                }
                Node::El(e) => match e.local() {
                    "span" => {
                        let mut c = props.clone();
                        if let Some(s) = e.attr("text:style-name") {
                            for st in self.chain(s) {
                                if let Some(t) = &st.tp {
                                    c = c.merged(&char_props(t));
                                }
                            }
                        }
                        self.content(e, p, &c, link.clone());
                    }
                    "a" => {
                        let href = e.attr("xlink:href").unwrap_or("").to_string();
                        let l = if let Some(n) = href.strip_prefix('#') { format!("#bookmark={n}") } else { href };
                        self.content(e, p, props, Some(l));
                    }
                    "s" => {
                        let n = e.attr_f("text:c").unwrap_or(1.0).clamp(1.0, 4096.0) as usize;
                        self.push_text(p, &" ".repeat(n), props, &link);
                    }
                    "tab" => self.push_text(p, "\t", props, &link),
                    "line-break" => self.push_text(p, "\u{b}", props, &link),
                    "page-number" => self.push_obj(p, Inline::PageNumber, props, &link),
                    "page-count" => self.push_obj(p, Inline::PageCount, props, &link),
                    "bookmark" | "bookmark-start" => {
                        let name = e.attr("text:name").unwrap_or("").to_string();
                        if !name.is_empty() {
                            self.bm_para.insert(name.clone(), self.cur_para);
                            if !name.starts_with('_') {
                                self.push_obj(p, Inline::Bookmark(name), &CharProps::default(), &None);
                            }
                        }
                    }
                    "note" => {
                        let n = self.doc.next_footnote;
                        self.doc.next_footnote += 1;
                        let mut b = Vec::new();
                        if let Some(body) = e.child("note-body") {
                            let saved = std::mem::take(&mut self.open_comments);
                            self.blocks(body, &mut b, None);
                            self.open_comments = saved;
                        }
                        if b.is_empty() {
                            b.push(Block::Para(Paragraph::new(StyleId::Normal)));
                        }
                        self.footnotes.insert(n, b);
                        let mut fp = props.clone();
                        fp.vert = None;
                        self.push_obj(p, Inline::FootnoteRef(n), &fp, &link);
                    }
                    "annotation" => {
                        let author = e.child("creator").map(|c| c.text()).unwrap_or_default();
                        let date = e.child("date").map(|c| c.text()).unwrap_or_default();
                        let text = e.kids("p").map(|p| p.text()).collect::<Vec<_>>().join("\n");
                        // a reply (LibreOffice): goes into its parent's thread
                        if let Some(parent) = e.attr("loext:parent-name").and_then(|n| self.ann_names.get(n)).copied() {
                            if let Some(c) = self.doc.comments.iter_mut().find(|c| c.id == parent) {
                                c.replies.push(CommentReply { author, date, text });
                                continue;
                            }
                        }
                        let id = self.doc.next_comment;
                        self.doc.next_comment += 1;
                        let resolved = e.attr("loext:resolved") == Some("true");
                        self.doc.comments.push(Comment { id, author, date, text, replies: vec![], resolved, quote: String::new() });
                        let name = e.attr("office:name").map(|n| n.to_string());
                        if let Some(n) = &name {
                            self.ann_names.insert(n.clone(), id);
                        }
                        if name.is_some_and(|n| self.ann_ends.contains(&n)) {
                            self.open_comments.push(id);
                        } else if let Some(last) = p.runs.last_mut() {
                            // a comment at a point: anchor it to the text just before
                            last.comments.push(id);
                        } else {
                            self.point_comments.borrow_mut().push(id);
                        }
                    }
                    "annotation-end" => {
                        if let Some(id) = e.attr("office:name").and_then(|n| self.ann_names.get(n)).copied() {
                            self.open_comments.retain(|x| *x != id);
                        }
                    }
                    "frame" => {
                        if let Some(img) = e.child("image").and_then(|i| i.attr("xlink:href")).map(|s| s.to_string()) {
                            if let Some((key, pw, ph)) = self.picture(&img) {
                                let w = e.attr("svg:width").and_then(length).unwrap_or(pw as f32 * 0.75);
                                let h = e.attr("svg:height").and_then(length).unwrap_or(ph as f32 * 0.75);
                                let mut o = ImageObj::new(key, w, h);
                                let gp = e.attr("draw:style-name").and_then(|s| self.styles.get(s)).and_then(|s| s.graphic.clone());
                                if let Some(g) = &gp {
                                    let pct = |k: &str| g.attr(k).and_then(|v| v.trim_end_matches('%').parse::<f32>().ok()).filter(|v| v.is_finite()).map(|v| (v / 100.0).clamp(-1.0, 1.0));
                                    o.brightness = pct("draw:luminance").unwrap_or(0.0);
                                    o.contrast = pct("draw:contrast").unwrap_or(0.0);
                                    if g.attr("draw:color-mode") == Some("greyscale") {
                                        o.recolor = Recolor::Grayscale;
                                    }
                                    if let Some(r) = g.attr("fo:clip").and_then(|v| v.trim().strip_prefix("rect(")).and_then(|v| v.strip_suffix(')')) {
                                        let v: Vec<f32> = r.split([',', ' ']).filter(|s| !s.is_empty()).map(|s| length(s).unwrap_or(0.0)).collect();
                                        if v.len() == 4 && pw > 0 && ph > 0 {
                                            let (iw, ih) = (pw as f32 * 0.75, ph as f32 * 0.75);
                                            o.crop = [v[3] / iw, v[0] / ih, v[1] / iw, v[2] / ih];
                                            o.crop = o.crop_fracs();
                                        }
                                    }
                                }
                                o.alt_title = e.child("title").map(|t| t.text()).unwrap_or_default();
                                o.alt_text = e.child("desc").map(|t| t.text()).unwrap_or_default();
                                if e.attr("text:anchor-type").map(|a| a != "as-char").unwrap_or(false) {
                                    let gp = e.attr("draw:style-name").and_then(|s| self.styles.get(s)).and_then(|s| s.graphic.clone());
                                    let wrap = gp.as_ref().and_then(|g| g.attr("style:wrap")).unwrap_or("none");
                                    let behind = gp.as_ref().and_then(|g| g.attr("style:run-through")) == Some("background");
                                    o.wrap = match wrap {
                                        "parallel" | "dynamic" | "left" | "right" | "biggest" => Wrap::WrapText,
                                        "run-through" => {
                                            if behind {
                                                Wrap::Behind
                                            } else {
                                                Wrap::InFront
                                            }
                                        }
                                        _ => Wrap::BreakText,
                                    };
                                    o.offset = (e.attr("svg:x").and_then(length).unwrap_or(0.0), e.attr("svg:y").and_then(length).unwrap_or(0.0));
                                    if let Some(op) = gp.as_ref().and_then(|g| g.attr("draw:image-opacity")).and_then(|v| v.trim_end_matches('%').parse::<f32>().ok()) {
                                        o.opacity = op / 100.0;
                                    }
                                }
                                self.push_obj(p, Inline::Image(o), props, &link);
                            }
                        } else if let Some(tb) = e.child("text-box") {
                            // flatten text box text into this paragraph
                            for inner in tb.elems() {
                                self.content(inner, p, props, link.clone());
                            }
                        }
                    }
                    "soft-page-break" | "change-start" | "change-end" | "change" | "reference-mark-start" | "reference-mark-end" | "bookmark-end" => {}
                    // shape metadata is not body text
                    "title" | "desc" | "enhanced-geometry" | "glue-point" | "tracked-changes" | "sequence-decls" | "user-field-decls" => {}
                    // drawing shapes: keep only the text they carry
                    "custom-shape" | "rect" | "ellipse" | "line" | "path" | "polygon" | "polyline" | "connector" | "g" | "circle" => {
                        for inner in e.elems().filter(|x| x.is("p") || x.is("h") || x.is("custom-shape") || x.is("rect") || x.is("g")) {
                            if inner.is("p") || inner.is("h") {
                                if !p.runs.is_empty() && !inner.text().trim().is_empty() {
                                    self.push_text(p, " ", props, &link);
                                }
                            }
                            self.content(inner, p, props, link.clone());
                        }
                    }
                    _ => self.content(e, p, props, link.clone()),
                },
            }
        }
    }

    fn table(&mut self, t: &El) -> Table {
        let mut widths = Vec::new();
        fn cols<'x>(e: &'x El, out: &mut Vec<&'x El>) {
            for c in e.elems() {
                match c.local() {
                    "table-column" => out.push(c),
                    "table-columns" | "table-column-group" | "table-header-columns" => cols(c, out),
                    _ => {}
                }
            }
        }
        let mut cs = Vec::new();
        cols(t, &mut cs);
        for c in cs {
            let n = c.attr_f("table:number-columns-repeated").unwrap_or(1.0).max(1.0) as usize;
            let w = c.attr("table:style-name").and_then(|s| self.styles.get(s)).and_then(|s| s.col_w).unwrap_or(0.0);
            for _ in 0..n.min(64) {
                widths.push(w);
            }
        }
        let mut rows: Vec<(&El, bool)> = Vec::new();
        fn rows_of<'x>(e: &'x El, header: bool, out: &mut Vec<(&'x El, bool)>) {
            for c in e.elems() {
                match c.local() {
                    "table-row" => {
                        let rep = c.attr_f("table:number-rows-repeated").unwrap_or(1.0).clamp(1.0, 1000.0) as usize;
                        for _ in 0..rep {
                            if out.len() >= 5000 {
                                return;
                            }
                            out.push((c, header));
                        }
                    }
                    "table-header-rows" => rows_of(c, true, out),
                    "table-rows" | "table-row-group" => rows_of(c, header, out),
                    _ => {}
                }
            }
        }
        rows_of(t, false, &mut rows);
        // columns a row reaches, counting spans that have no covered cells written out
        let row_w = |r: &El| {
            let (mut pos, mut end) = (0usize, 0usize);
            for c in r.elems().filter(|c| c.is("table-cell") || c.is("covered-table-cell")) {
                let rep = c.attr_f("table:number-columns-repeated").unwrap_or(1.0).clamp(1.0, 64.0) as usize;
                let span = c.attr_f("table:number-columns-spanned").unwrap_or(1.0).clamp(1.0, 64.0) as usize;
                for _ in 0..rep {
                    end = end.max(pos + if c.is("table-cell") { span } else { 1 });
                    pos += 1;
                }
                if pos > 64 {
                    break;
                }
            }
            end
        };
        let ncols = widths.len().max(rows.iter().map(|(r, _)| row_w(r)).max().unwrap_or(1)).clamp(1, 64);
        let total: f32 = widths.iter().sum();
        if total < 10.0 {
            widths = vec![468.0 / ncols as f32; ncols];
        }
        widths.resize(ncols, widths.last().copied().unwrap_or(72.0));
        let mut tb = Table::new(rows.len().max(1), ncols, widths.iter().sum());
        tb.col_widths = widths;
        tb.pinned_header_rows = rows.iter().take_while(|(_, h)| *h).count() as u16;
        let mut border: Option<(f32, Rgb)> = None;
        let mut pad: Option<f32> = None;
        for (r, (row, _)) in rows.iter().enumerate() {
            if let Some(h) = row.attr("table:style-name").and_then(|s| self.styles.get(s)).and_then(|s| s.row_h) {
                tb.rows[r].min_height = h;
            }
            let mut c = 0;
            for cell in row.elems() {
                let rep = cell.attr_f("table:number-columns-repeated").unwrap_or(1.0).max(1.0) as usize;
                for _ in 0..rep.min(64) {
                    if cell.is("table-cell") {
                        // skip places a span already covers (when covered cells weren't written)
                        while c < ncols && tb.rows[r].cells[c].covered {
                            c += 1;
                        }
                    }
                    if c >= ncols {
                        break;
                    }
                    if cell.is("covered-table-cell") {
                        tb.rows[r].cells[c].covered = true;
                    } else if cell.is("table-cell") {
                        let mut out = Vec::new();
                        self.blocks(cell, &mut out, None);
                        if !matches!(out.last(), Some(Block::Para(_))) {
                            out.push(Block::Para(Paragraph::new(StyleId::Normal)));
                        }
                        let cp = cell.attr("table:style-name").and_then(|s| self.styles.get(s)).and_then(|s| s.cell.clone());
                        let nrows = tb.rows.len();
                        tb.rows[r].cells[c].blocks = out;
                        let cs = (cell.attr_f("table:number-columns-spanned").unwrap_or(1.0).max(1.0) as usize).min(ncols - c);
                        let rs = (cell.attr_f("table:number-rows-spanned").unwrap_or(1.0).max(1.0) as usize).min(nrows - r);
                        let target = &mut tb.rows[r].cells[c];
                        target.col_span = cs as u16;
                        target.row_span = rs as u16;
                        for rr in r..r + rs {
                            for cc in c..c + cs {
                                if (rr, cc) != (r, c) {
                                    tb.rows[rr].cells[cc].covered = true;
                                }
                            }
                        }
                        let target = &mut tb.rows[r].cells[c];
                        if let Some(cp) = cp {
                            target.bg = color(cp.attr("fo:background-color")).filter(|c| *c != Rgb::WHITE);
                            target.v_align = match cp.attr("style:vertical-align") {
                                Some("middle") => VAlign::Middle,
                                Some("bottom") => VAlign::Bottom,
                                _ => VAlign::Top,
                            };
                            if border.is_none() {
                                let b = cp.attr("fo:border").or_else(|| cp.attr("fo:border-top")).unwrap_or("none");
                                if b == "none" {
                                    border = Some((0.0, Rgb::BLACK));
                                } else {
                                    let mut w = 1.0;
                                    let mut col = Rgb::BLACK;
                                    for part in b.split_whitespace() {
                                        if let Some(l) = length(part) {
                                            w = l;
                                        } else if let Some(cc) = Rgb::from_hex(part) {
                                            col = cc;
                                        }
                                    }
                                    border = Some((w, col));
                                }
                            }
                            if pad.is_none() {
                                pad = cp.attr("fo:padding").or_else(|| cp.attr("fo:padding-left")).and_then(length);
                            }
                        }
                    }
                    c += 1;
                }
            }
        }
        if let Some((w, c)) = border {
            tb.border_width = w;
            tb.border_color = c;
        }
        if let Some(p) = pad {
            tb.cell_padding = p;
        }
        tb
    }

    fn load_masters(&mut self, styles: &El) {
        let mut layouts: HashMap<String, El> = HashMap::new();
        if let Some(a) = styles.child("automatic-styles") {
            for l in a.kids("page-layout") {
                layouts.insert(l.attr("style:name").unwrap_or("").to_string(), l.clone());
            }
        }
        let Some(ms) = styles.child("master-styles") else { return };
        for m in ms.kids("master-page") {
            let name = m.attr("style:name").unwrap_or("").to_string();
            let mut sec = Section::default();
            if let Some(l) = m.attr("style:page-layout-name").and_then(|n| layouts.get(n)) {
                if let Some(pp) = l.child("page-layout-properties") {
                    let w = pp.attr("fo:page-width").and_then(length).unwrap_or(612.0);
                    let h = pp.attr("fo:page-height").and_then(length).unwrap_or(792.0);
                    sec.size = PageSize { w: w.min(h), h: w.max(h) };
                    sec.landscape = pp.attr("style:print-orientation") == Some("landscape") || w > h;
                    let g = |k: &str, d: f32| pp.attr(k).and_then(length).unwrap_or(d);
                    let top = g("fo:margin-top", 72.0);
                    let bottom = g("fo:margin-bottom", 72.0);
                    sec.margins = Margins { top, bottom, left: g("fo:margin-left", 72.0), right: g("fo:margin-right", 72.0) };
                    // ODF header sits inside the margin box: content starts below header + spacing
                    let hh = l.child("header-style").and_then(|h| h.child("header-footer-properties"));
                    let fh = l.child("footer-style").and_then(|h| h.child("header-footer-properties"));
                    if m.child("header").is_some() {
                        sec.header_margin = top;
                        let extra = hh.and_then(|h| h.attr("fo:min-height").and_then(length)).unwrap_or(0.0) + hh.and_then(|h| h.attr("fo:margin-bottom").and_then(length)).unwrap_or(0.0);
                        sec.margins.top = top + extra.max(14.0);
                    }
                    if m.child("footer").is_some() {
                        sec.footer_margin = bottom;
                        let extra = fh.and_then(|h| h.attr("fo:min-height").and_then(length)).unwrap_or(0.0) + fh.and_then(|h| h.attr("fo:margin-top").and_then(length)).unwrap_or(0.0);
                        sec.margins.bottom = bottom + extra.max(14.0);
                    }
                    sec.page_start = pp.attr_f("style:first-page-number").filter(|v| v.is_finite() && *v >= 0.0).map(|v| v.min(1e6) as u32);
                    if let Some(c) = pp.child("columns") {
                        sec.columns = c.attr_f("fo:column-count").map(|v| v as u8).unwrap_or(1).clamp(1, 3);
                        sec.column_gap = c.attr("fo:column-gap").and_then(length).unwrap_or(36.0);
                    }
                    if let Some(c) = color(pp.attr("fo:background-color")) {
                        self.doc.page_color = c;
                    }
                }
            }
            for (tag, header, kind) in [("header", true, HfKind::Default), ("footer", false, HfKind::Default), ("header-first", true, HfKind::First), ("footer-first", false, HfKind::First)] {
                if let Some(h) = m.child(tag) {
                    if h.attr("style:display") == Some("false") {
                        continue;
                    }
                    let mut b = Vec::new();
                    self.blocks(h, &mut b, None);
                    if b.is_empty() {
                        b.push(Block::Para(Paragraph::new(StyleId::Normal)));
                    }
                    *sec.hf_mut(header, kind) = Some(HeaderFooter { blocks: b });
                    if kind == HfKind::First {
                        sec.different_first = true;
                    } else if header {
                        sec.header_linked = false;
                    } else {
                        sec.footer_linked = false;
                    }
                }
            }
            self.masters.insert(name.clone(), (sec, None));
        }
    }
}

pub fn read(bytes: &[u8]) -> Res<Document> {
    let files = crate::io::xml::unzip(bytes, ".odt")?;
    let content = parse(&crate::io::xml::decode(files.get("content.xml").ok_or("This .odt has no content.")?))?;
    let styles = files.get("styles.xml").and_then(|b| parse(&crate::io::xml::decode(b)).ok());
    let mut rd = Rd {
        files: &files,
        doc: Document::new(),
        styles: HashMap::new(),
        list_styles: HashMap::new(),
        list_ids: HashMap::new(),
        default_tp: None,
        default_pp: None,
        masters: HashMap::new(),
        open_comments: Vec::new(),
        ann_names: HashMap::new(),
        ann_ends: {
            let mut v = Vec::new();
            content.find_all("annotation-end", &mut v);
            v.iter().filter_map(|e| e.attr("office:name")).map(|s| s.to_string()).collect()
        },
        point_comments: Default::default(),
        checked_styles: Default::default(),
        bm_para: HashMap::new(),
        cur_para: 0,
        footnotes: BTreeMap::new(),
        pending_master: None,
    };
    if let Some(s) = &styles {
        rd.load_styles(s);
    }
    rd.load_styles(&content);
    // built-in style definitions
    let (nc, np) = rd.resolved("Standard");
    let mut sheet = StyleSheet::default();
    {
        let n = sheet.defs.get_mut(&StyleId::Normal).unwrap();
        n.char = n.char.merged(&nc);
        n.para = n.para.merged(&np);
        if np.line_spacing.is_none() {
            n.para.line_spacing = Some(1.0);
        }
    }
    for sid in StyleId::ALL.iter().skip(1) {
        let b = rd.builtin(*sid);
        if b != "Standard" {
            let (c, p) = rd.resolved(&b);
            let mut def = StyleDef { char: diff_char(&c, &nc), para: diff_para(&p, &np) };
            def.para.keep_with_next = Some(true);
            sheet.defs.insert(*sid, def);
        }
    }
    rd.doc.styles = sheet;
    if let Some(s) = &styles {
        rd.load_masters(s);
    }
    if let Some((sec, _)) = rd.masters.get("Standard").cloned().or_else(|| rd.masters.iter().min_by(|a, b| a.0.cmp(b.0)).map(|(_, v)| v.clone())) {
        rd.doc.tabs[0].first_section = sec;
    }
    let text = content.child("body").and_then(|b| b.child("text")).ok_or("This .odt has no text body.")?;
    let mut blocks = Vec::new();
    rd.blocks(text, &mut blocks, None);
    if blocks.is_empty() {
        blocks.push(Block::Para(Paragraph::new(StyleId::Normal)));
    }
    // links to headings
    let bm = rd.bm_para.clone();
    crate::model::ops::for_each_para_mut(&mut blocks, &mut |p: &mut Paragraph| {
        for r in &mut p.runs {
            if let Some(name) = r.link.as_deref().and_then(|l| l.strip_prefix("#bookmark=")) {
                if name.starts_with('_') {
                    if let Some(id) = bm.get(name) {
                        r.link = Some(format!("#heading={id}"));
                    }
                }
            }
        }
    });
    let mut doc = rd.doc;
    doc.tabs[0].blocks = blocks;
    doc.tabs[0].footnotes = rd.footnotes;
    if let Some(m) = files.get("meta.xml").and_then(|b| parse(&crate::io::xml::decode(b)).ok()) {
        if let Some(t) = m.find("title").map(|t| t.text()) {
            if !t.trim().is_empty() {
                doc.title = t.trim().to_string();
            }
        }
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn odt_round_trip() {
        let mut d = Document::new();
        d.title = "ODT test".into();
        let list = d.new_list(ListKind::Bullet, 0);
        let mut li = Paragraph::with_text(StyleId::Normal, "nested");
        li.list = Some(ListItem { list, level: 1, checked: false });
        let mut li0 = Paragraph::with_text(StyleId::Normal, "top");
        li0.list = Some(ListItem { list, level: 0, checked: false });
        let mut p = Paragraph::with_text(StyleId::Normal, "Hello  world");
        p.runs.push(Run { text: " bold".into(), props: CharProps { bold: Some(true), ..Default::default() }, ..Default::default() });
        let mut t = Table::new(2, 3, 300.0);
        t.rows[1].cells[2].blocks = vec![Block::Para(Paragraph::with_text(StyleId::Normal, "C"))];
        d.tabs[0].blocks = vec![Block::Para(Paragraph::with_text(StyleId::H2, "Head")), Block::Para(p), Block::Para(li0), Block::Para(li), Block::Table(t), Block::Para(Paragraph::new(StyleId::Normal))];
        let b = write(&d).unwrap();
        let r = read(&b).unwrap();
        let ps: Vec<&Paragraph> = r.tabs[0].blocks.iter().filter_map(|b| b.as_para()).collect();
        assert_eq!(ps[0].style, StyleId::H2);
        assert_eq!(ps[1].plain_text(), "Hello  world bold");
        assert!(ps[1].runs.iter().any(|r| r.props.bold == Some(true)));
        assert_eq!(ps[2].list.as_ref().map(|l| l.level), Some(0));
        assert_eq!(ps[3].list.as_ref().map(|l| l.level), Some(1));
        assert!(r.tabs[0].blocks.iter().any(|b| matches!(b, Block::Table(t) if t.ncols() == 3 && t.rows[1].cells[2].plain_text() == "C")));
        assert_eq!(r.title, "ODT test");
    }

    #[test]
    fn odt_round_trip_details() {
        let mut d = Document::new();
        let list = d.new_list(ListKind::Check, 0);
        let mut done = Paragraph::with_text(StyleId::Normal, "done");
        done.list = Some(ListItem { list, level: 0, checked: true });
        let mut todo = Paragraph::with_text(StyleId::Normal, "todo");
        todo.list = Some(ListItem { list, level: 0, checked: false });
        let mut c = Paragraph::with_text(StyleId::Normal, "commented");
        c.runs[0].comments = vec![1];
        d.comments.push(Comment { id: 1, author: "A".into(), date: "2026-01-02T03:04:05Z".into(), text: "note".into(), replies: vec![CommentReply { author: "B".into(), date: String::new(), text: "reply".into() }], resolved: true, quote: String::new() });
        d.next_comment = 2;
        let mut t = Table::new(2, 3, 300.0);
        t.rows[0].cells[0].col_span = 2;
        t.rows[0].cells[1].covered = true;
        t.border_width = 2.0;
        d.tabs[0].first_section.page_start = Some(5);
        d.tabs[0].first_section.margins.top = 100.0;
        d.tabs[0].blocks = vec![Block::Para(done), Block::Para(todo), Block::Para(c), Block::Table(t), Block::Para(Paragraph::new(StyleId::Normal))];
        let r = read(&write(&d).unwrap()).unwrap();
        let ps: Vec<&Paragraph> = r.tabs[0].blocks.iter().filter_map(|b| b.as_para()).collect();
        assert_eq!(ps[0].list.as_ref().map(|l| l.checked), Some(true));
        assert_eq!(ps[1].list.as_ref().map(|l| l.checked), Some(false));
        assert_eq!(r.comments.len(), 1);
        assert_eq!(r.comments[0].replies.len(), 1);
        assert!(r.comments[0].resolved);
        assert!(ps[2].runs.iter().any(|run| run.comments.contains(&r.comments[0].id)));
        let s = &r.tabs[0].first_section;
        assert_eq!(s.page_start, Some(5));
        assert!((s.margins.top - 100.0).abs() < 0.1, "{}", s.margins.top);
        let t = r.tabs[0].blocks.iter().find_map(|b| if let Block::Table(t) = b { Some(t) } else { None }).unwrap();
        assert_eq!(t.rows[0].cells[0].col_span, 2);
        assert!(t.rows[0].cells[1].covered);
        assert!((t.border_width - 2.0).abs() < 0.01);
    }

    #[test]
    fn point_annotation_and_whitespace() {
        let content = r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/"><office:body><office:text>
            <text:p>
                Alpha<office:annotation><dc:creator>X</dc:creator><text:p>pt</text:p></office:annotation> beta
            </text:p>
            <text:p>gamma</text:p>
        </office:text></office:body></office:document-content>"#;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            z.start_file("content.xml", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(content.as_bytes()).unwrap();
            z.finish().unwrap();
        }
        let r = read(buf.get_ref()).unwrap();
        let ps: Vec<&Paragraph> = r.tabs[0].blocks.iter().filter_map(|b| b.as_para()).collect();
        assert_eq!(ps[0].plain_text().trim_end(), "Alpha beta");
        // the point comment doesn't spread to later text
        assert!(ps[1].runs.iter().all(|run| run.comments.is_empty()));
    }
}
