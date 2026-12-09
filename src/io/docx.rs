//! .docx (Office Open XML) — WayType's native format.
//!
//! The writer produces ordinary WordprocessingML that Word, LibreOffice and Google Docs
//! render faithfully. Everything WayType knows that OOXML can't express (tabs, citations,
//! chart/drawing specs, checklists, watermark, pageless, …) is kept in a hidden custom XML
//! part together with a hash of `document.xml`. On reading, an unchanged hash means the file
//! was last written by WayType and the model is restored losslessly; otherwise the OOXML is
//! parsed and the extras are merged back where they still apply.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor, Write};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::xml::{esc, fnv64, parse, El, Node};
use super::Res;
use crate::model::*;

const EMU: f32 = 12700.0;
const PAYLOAD_NS: &str = "urn:waytype:doc:1";

const NS: &str = r#"xmlns:wpc="http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:wp14="http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:w10="urn:schemas-microsoft-com:office:word" xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml" xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" mc:Ignorable="w14 w15 wp14""#;

const XML_DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
const REL_LINK: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
const REL_HEADER: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/header";
const REL_FOOTER: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer";

// ------------------------------------------------------------------ payload

#[derive(Serialize)]
struct PayloadOut<'a> {
    v: u32,
    hash: String,
    title: &'a str,
    tabs: &'a [DocTab],
    styles: &'a StyleSheet,
    lists: &'a BTreeMap<u32, ListDef>,
    comments: &'a [Comment],
    citations: &'a [CitationSource],
    citation_format: CitationFormat,
    page_color: Rgb,
    pageless: bool,
    watermark: &'a Option<Watermark>,
    next_footnote: u32,
    next_comment: u32,
    next_rev: u32,
    media: BTreeMap<String, MediaRef>,
}

#[derive(Serialize, Deserialize, Clone)]
struct MediaRef {
    path: String,
    mime: String,
    w: u32,
    h: u32,
}

#[derive(Deserialize)]
struct Payload {
    hash: String,
    title: String,
    tabs: Vec<DocTab>,
    styles: StyleSheet,
    lists: BTreeMap<u32, ListDef>,
    comments: Vec<Comment>,
    citations: Vec<CitationSource>,
    citation_format: CitationFormat,
    page_color: Rgb,
    pageless: bool,
    watermark: Option<Watermark>,
    next_footnote: u32,
    next_comment: u32,
    next_rev: u32,
    media: BTreeMap<String, MediaRef>,
}

// ------------------------------------------------------------------ small helpers

fn tw(pt: f32) -> i64 {
    (pt * 20.0).round() as i64
}
fn emu(pt: f32) -> i64 {
    (pt * EMU).round() as i64
}
fn hp(pt: f32) -> i64 {
    (pt * 2.0).round() as i64
}

fn ext_of(mime: &str) -> &'static str {
    match mime {
        "image/jpeg" => "jpeg",
        "image/gif" => "gif",
        _ => "png",
    }
}

fn valid_date(d: &str) -> Option<String> {
    let d = d.trim();
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(d) {
        return Some(t.with_timezone(&chrono::Utc).format("%Y-%m-%dT%H:%M:%SZ").to_string());
    }
    if let Ok(t) = chrono::NaiveDateTime::parse_from_str(d, "%Y-%m-%dT%H:%M:%S") {
        return Some(t.format("%Y-%m-%dT%H:%M:%SZ").to_string());
    }
    None
}

fn initials(name: &str) -> String {
    let s: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(3).collect();
    if s.is_empty() { "W".into() } else { s.to_uppercase() }
}

// ------------------------------------------------------------------ writer

#[derive(Clone)]
struct Rel {
    id: String,
    ty: String,
    target: String,
    external: bool,
}

#[derive(Default)]
struct W<'a> {
    doc: Option<&'a Document>,
    rels: Vec<Rel>,
    media: BTreeMap<String, String>,
    parts: Vec<(String, Vec<u8>)>,
    overrides: Vec<(String, String)>,
    bm_id: u32,
    drawing_id: u32,
    rev_id: u32,
    open_comments: Vec<u32>,
    reply_ids: HashMap<u32, Vec<u32>>,
    footnotes: Vec<(u32, usize, u32)>, // (written id, tab, model n)
    hdr_n: u32,
    cur_tab: usize,
    has_toc: bool,
}

impl<'a> W<'a> {
    fn doc(&self) -> &'a Document {
        self.doc.unwrap()
    }

    fn rel(&mut self, ty: &str, target: &str, external: bool) -> String {
        if let Some(r) = self.rels.iter().find(|r| r.ty == ty && r.target == target) {
            return r.id.clone();
        }
        let id = format!("rId{}", self.rels.len() + 1);
        self.rels.push(Rel { id: id.clone(), ty: ty.into(), target: target.into(), external });
        id
    }

    fn rels_xml(rels: &[Rel]) -> String {
        let mut s = format!("{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
        for r in rels {
            s += &format!(
                "<Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"{}/>",
                r.id,
                r.ty,
                esc(&r.target),
                if r.external { " TargetMode=\"External\"" } else { "" }
            );
        }
        s + "</Relationships>"
    }

    /// Run `f` with a fresh relationship list (for header/footer/footnote parts).
    fn with_rels<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> (R, Vec<Rel>) {
        let saved = std::mem::take(&mut self.rels);
        let r = f(self);
        let mine = std::mem::replace(&mut self.rels, saved);
        (r, mine)
    }

    fn image_rel(&mut self, key: &str) -> Option<String> {
        let data = self.doc().images.get(key)?;
        let path = match self.media.get(key) {
            Some(p) => p.clone(),
            None => {
                let p = format!("media/{}.{}", key, ext_of(&data.mime));
                self.media.insert(key.to_string(), p.clone());
                p
            }
        };
        Some(self.rel(REL_IMAGE, &path, false))
    }

    // ---------------------------------------------------------------- properties

    fn rpr(&self, c: &CharProps, link: bool, extra: &str) -> String {
        let mut s = String::new();
        if link {
            s += "<w:rStyle w:val=\"Hyperlink\"/>";
        }
        if let Some(f) = &c.font {
            let f = esc(f);
            s += &format!("<w:rFonts w:ascii=\"{f}\" w:hAnsi=\"{f}\" w:eastAsia=\"{f}\" w:cs=\"{f}\"/>");
        }
        if let Some(b) = c.bold {
            s += if b { "<w:b/><w:bCs/>" } else { "<w:b w:val=\"0\"/><w:bCs w:val=\"0\"/>" };
        }
        if let Some(i) = c.italic {
            s += if i { "<w:i/><w:iCs/>" } else { "<w:i w:val=\"0\"/><w:iCs w:val=\"0\"/>" };
        }
        if let Some(st) = c.strike {
            s += if st { "<w:strike/>" } else { "<w:strike w:val=\"0\"/>" };
        }
        if let Some(col) = c.color {
            s += &format!("<w:color w:val=\"{}\"/>", col.hex());
        }
        if let Some(sz) = c.size {
            s += &format!("<w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/>", hp(sz));
        }
        if let Some(u) = c.underline {
            s += if u { "<w:u w:val=\"single\"/>" } else { "<w:u w:val=\"none\"/>" };
        }
        if let Some(h) = c.highlight {
            s += &format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", h.hex());
        }
        if let Some(v) = c.vert {
            s += match v {
                VertAlign::Super => "<w:vertAlign w:val=\"superscript\"/>",
                VertAlign::Sub => "<w:vertAlign w:val=\"subscript\"/>",
                VertAlign::Baseline => "<w:vertAlign w:val=\"baseline\"/>",
            };
        }
        s += extra;
        if s.is_empty() { s } else { format!("<w:rPr>{s}</w:rPr>") }
    }

    fn ppr_inner(&self, pp: &ParaProps, style: Option<StyleId>, list: Option<&ListItem>, _hrule: bool) -> String {
        let mut s = String::new();
        if let Some(st) = style {
            if st != StyleId::Normal {
                s += &format!("<w:pStyle w:val=\"{}\"/>", st.docx_id());
            }
        }
        if let Some(true) = pp.keep_with_next {
            s += "<w:keepNext/>";
        } else if pp.keep_with_next == Some(false) && style.is_some() {
            s += "<w:keepNext w:val=\"0\"/>";
        }
        if let Some(true) = pp.keep_together {
            s += "<w:keepLines/>";
        }
        if let Some(true) = pp.page_break_before {
            s += "<w:pageBreakBefore/>";
        }
        if let Some(li) = list {
            s += &format!("<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{}\"/></w:numPr>", li.level.min(8), li.list);
        }
        if let Some(b) = &pp.border {
            let side = |on: bool, n: &str| {
                if on {
                    format!("<w:{n} w:val=\"single\" w:sz=\"{}\" w:space=\"{}\" w:color=\"{}\"/>", (b.width * 8.0).round().max(2.0) as i64, b.padding.round() as i64, b.color.hex())
                } else {
                    String::new()
                }
            };
            s += &format!("<w:pBdr>{}{}{}{}</w:pBdr>", side(b.top, "top"), side(b.left, "left"), side(b.bottom, "bottom"), side(b.right, "right"));
        }
        if let Some(c) = pp.shading {
            s += &format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", c.hex());
        }
        let mut sp = String::new();
        if let Some(b) = pp.space_before {
            sp += &format!(" w:before=\"{}\"", tw(b));
        }
        if let Some(a) = pp.space_after {
            sp += &format!(" w:after=\"{}\"", tw(a));
        }
        if let Some(l) = pp.line_spacing {
            sp += &format!(" w:line=\"{}\" w:lineRule=\"auto\"", (l * 240.0).round() as i64);
        }
        if !sp.is_empty() {
            s += &format!("<w:spacing{sp}/>");
        }
        let mut ind = String::new();
        if let Some(l) = pp.indent_left {
            ind += &format!(" w:left=\"{}\"", tw(l));
        }
        if let Some(r) = pp.indent_right {
            ind += &format!(" w:right=\"{}\"", tw(r));
        }
        if let Some(f) = pp.indent_first {
            if f < 0.0 {
                ind += &format!(" w:hanging=\"{}\"", tw(-f));
            } else {
                ind += &format!(" w:firstLine=\"{}\"", tw(f));
            }
        }
        if !ind.is_empty() {
            s += &format!("<w:ind{ind}/>");
        }
        if let Some(a) = pp.align {
            s += match a {
                Align::Left => "<w:jc w:val=\"left\"/>",
                Align::Center => "<w:jc w:val=\"center\"/>",
                Align::Right => "<w:jc w:val=\"right\"/>",
                Align::Justify => "<w:jc w:val=\"both\"/>",
            };
        }
        s
    }

    fn sect_pr(&mut self, sec: &Section, kind: BreakKind) -> String {
        let mut s = String::from("<w:sectPr>");
        let mut refs_h = String::new();
        let mut refs_f = String::new();
        for (header, kindhf, ty) in [(true, HfKind::Default, "default"), (true, HfKind::First, "first"), (false, HfKind::Default, "default"), (false, HfKind::First, "first")] {
            let Some(hf) = sec.hf(header, kindhf) else { continue };
            self.hdr_n += 1;
            let n = self.hdr_n;
            let (tag, file, rel_ty, ct) = if header {
                ("hdr", format!("header{n}.xml"), REL_HEADER, "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml")
            } else {
                ("ftr", format!("footer{n}.xml"), REL_FOOTER, "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml")
            };
            let (body, rels) = self.with_rels(|w| {
                let mut b = String::new();
                w.blocks(&mut b, &hf.blocks);
                w.close_comments(&mut b);
                b
            });
            let xml = format!("{XML_DECL}<w:{tag} {NS}>{body}</w:{tag}>");
            self.parts.push((format!("word/{file}"), xml.into_bytes()));
            if !rels.is_empty() {
                self.parts.push((format!("word/_rels/{file}.rels"), Self::rels_xml(&rels).into_bytes()));
            }
            self.overrides.push((format!("/word/{file}"), ct.into()));
            let rid = self.rel(rel_ty, &file, false);
            let r = format!("<w:{}Reference w:type=\"{ty}\" r:id=\"{rid}\"/>", if header { "header" } else { "footer" });
            if header {
                refs_h += &r;
            } else {
                refs_f += &r;
            }
        }
        s += &refs_h;
        s += &refs_f;
        if kind == BreakKind::Continuous {
            s += "<w:type w:val=\"continuous\"/>";
        }
        let (w, h) = sec.page_wh();
        s += &format!("<w:pgSz w:w=\"{}\" w:h=\"{}\"{}/>", tw(w), tw(h), if sec.landscape { " w:orient=\"landscape\"" } else { "" });
        s += &format!(
            "<w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"{}\" w:footer=\"{}\" w:gutter=\"0\"/>",
            tw(sec.margins.top),
            tw(sec.margins.right),
            tw(sec.margins.bottom),
            tw(sec.margins.left),
            tw(sec.header_margin),
            tw(sec.footer_margin)
        );
        if let Some(st) = sec.page_start {
            s += &format!("<w:pgNumType w:start=\"{st}\"/>");
        }
        if sec.columns > 1 {
            s += &format!("<w:cols w:num=\"{}\" w:space=\"{}\"/>", sec.columns, tw(sec.column_gap));
        } else {
            s += "<w:cols w:space=\"720\"/>";
        }
        if sec.different_first {
            s += "<w:titlePg/>";
        }
        s + "</w:sectPr>"
    }

    // ---------------------------------------------------------------- blocks

    fn blocks(&mut self, out: &mut String, blocks: &[Block]) {
        for b in blocks {
            match b {
                Block::Para(p) => self.para(out, p, ""),
                Block::Table(t) => self.table(out, t),
                Block::Toc(t) => self.toc(out, t),
                // section breaks are handled by `body`; inside cells/headers they can't occur
                Block::SectionBreak(_) => {}
            }
        }
        if !matches!(blocks.last(), Some(Block::Para(_))) {
            out.push_str("<w:p/>");
        }
    }

    fn para(&mut self, out: &mut String, p: &Paragraph, extra_ppr: &str) {
        let hrule = p.runs.iter().any(|r| matches!(r.inline.as_deref(), Some(Inline::HRule)));
        let mut ppr = self.ppr_inner(&p.props, Some(p.style), p.list.as_ref(), hrule);
        let mark = self.rpr(&p.mark, false, "");
        ppr += &mark;
        ppr += extra_ppr;
        out.push_str("<w:p>");
        if !ppr.is_empty() {
            out.push_str(&format!("<w:pPr>{ppr}</w:pPr>"));
        }
        let heading = p.style.outline_level().is_some();
        if heading {
            self.bm_id += 1;
            out.push_str(&format!("<w:bookmarkStart w:id=\"{}\" w:name=\"_wt_h{}\"/>", self.bm_id, p.id));
        }
        let hb = self.bm_id;
        let mut i = 0;
        // bookmarks and equations stay outside hyperlinks
        let link_of = |r: &Run| if matches!(r.inline.as_deref(), Some(Inline::Bookmark(_) | Inline::Equation(_))) { None } else { r.link.clone() };
        while i < p.runs.len() {
            let link = link_of(&p.runs[i]);
            let mut j = i;
            while j < p.runs.len() && link_of(&p.runs[j]) == link {
                j += 1;
            }
            if let Some(l) = &link {
                let attr = if let Some(id) = l.strip_prefix("#heading=") {
                    format!("w:anchor=\"_wt_h{}\"", esc(id))
                } else if let Some(name) = l.strip_prefix("#bookmark=") {
                    format!("w:anchor=\"{}\"", esc(name))
                } else if let Some(name) = l.strip_prefix('#') {
                    format!("w:anchor=\"{}\"", esc(name))
                } else {
                    let rid = self.rel(REL_LINK, l, true);
                    format!("r:id=\"{rid}\" w:history=\"1\"")
                };
                out.push_str(&format!("<w:hyperlink {attr}>"));
            }
            for r in &p.runs[i..j] {
                self.run(out, r, link.is_some());
            }
            if link.is_some() {
                out.push_str("</w:hyperlink>");
            }
            i = j;
        }
        if heading {
            out.push_str(&format!("<w:bookmarkEnd w:id=\"{hb}\"/>"));
        }
        out.push_str("</w:p>");
    }

    fn comment_transitions(&mut self, out: &mut String, want: &[u32]) {
        let closing: Vec<u32> = self.open_comments.iter().copied().filter(|c| !want.contains(c)).collect();
        for c in closing {
            self.close_comment(out, c);
        }
        for c in want {
            if !self.open_comments.contains(c) && self.doc().comment(*c).is_some() {
                out.push_str(&format!("<w:commentRangeStart w:id=\"{c}\"/>"));
                for r in self.reply_ids.get(c).cloned().unwrap_or_default() {
                    out.push_str(&format!("<w:commentRangeStart w:id=\"{r}\"/>"));
                }
                self.open_comments.push(*c);
            }
        }
    }

    fn close_comment(&mut self, out: &mut String, c: u32) {
        self.open_comments.retain(|x| *x != c);
        let mut ids = vec![c];
        ids.extend(self.reply_ids.get(&c).cloned().unwrap_or_default());
        for id in ids {
            out.push_str(&format!(
                "<w:commentRangeEnd w:id=\"{id}\"/><w:r><w:rPr><w:rStyle w:val=\"CommentReference\"/></w:rPr><w:commentReference w:id=\"{id}\"/></w:r>"
            ));
        }
    }

    fn close_comments(&mut self, out: &mut String) {
        for c in self.open_comments.clone() {
            self.close_comment(out, c);
        }
    }

    fn run(&mut self, out: &mut String, r: &Run, link: bool) {
        self.comment_transitions(out, &r.comments);
        // bookmarks are paragraph-level markers
        let deleted = matches!(&r.rev, Some(Revision { kind: RevKind::Delete, .. }));
        let rev_open = |w: &mut Self| {
            r.rev.as_ref().map(|rev| {
                w.rev_id += 1;
                let tag = if deleted { "del" } else { "ins" };
                let date = valid_date(&rev.date).map(|d| format!(" w:date=\"{d}\"")).unwrap_or_default();
                format!("<w:{tag} w:id=\"{}\" w:author=\"{}\"{date}>", w.rev_id, esc(&rev.author))
            })
        };
        let rev_close = if r.rev.is_none() { "" } else if deleted { "</w:del>" } else { "</w:ins>" };
        if let Some(Inline::Bookmark(name)) = r.inline.as_deref() {
            let open = rev_open(self).unwrap_or_default();
            self.bm_id += 1;
            out.push_str(&format!("{open}<w:bookmarkStart w:id=\"{0}\" w:name=\"{1}\"/><w:bookmarkEnd w:id=\"{0}\"/>{rev_close}", self.bm_id, esc(name)));
            return;
        }
        if let Some(Inline::Equation(src)) = r.inline.as_deref() {
            // a tracked equation: the revision wraps its math runs
            let open = rev_open(self).unwrap_or_default();
            out.push_str(&format!("<m:oMath>{open}<m:r><m:t>{}</m:t></m:r>{rev_close}</m:oMath>", esc(&crate::equation::display_text(src))));
            return;
        }
        if let Some(o) = rev_open(self) {
            out.push_str(&o);
        }
        let extra = match r.inline.as_deref() {
            Some(Inline::FootnoteRef(_)) => "<w:vertAlign w:val=\"superscript\"/>",
            _ => "",
        };
        let mut props = r.props.clone();
        if !extra.is_empty() {
            props.vert = None;
        }
        let rpr = self.rpr(&props, link, extra);
        let rpr_plain = self.rpr(&r.props, link, "");
        match r.inline.as_deref() {
            None => {
                let tt = if deleted { "w:delText" } else { "w:t" };
                let mut body = String::new();
                let mut seg = String::new();
                let flush = |seg: &mut String, body: &mut String| {
                    if !seg.is_empty() {
                        body.push_str(&format!("<{tt} xml:space=\"preserve\">{}</{tt}>", esc(seg)));
                        seg.clear();
                    }
                };
                for c in r.text.chars() {
                    match c {
                        '\t' => {
                            flush(&mut seg, &mut body);
                            body.push_str("<w:tab/>");
                        }
                        '\u{b}' | '\n' => {
                            flush(&mut seg, &mut body);
                            body.push_str("<w:br/>");
                        }
                        OBJ => {}
                        c => seg.push(c),
                    }
                }
                flush(&mut seg, &mut body);
                if !body.is_empty() {
                    out.push_str(&format!("<w:r>{rpr}{body}</w:r>"));
                }
            }
            Some(Inline::Image(img)) => {
                if let Some(d) = self.drawing(img) {
                    out.push_str(&format!("<w:r>{rpr}<w:drawing>{d}</w:drawing></w:r>"));
                }
            }
            Some(Inline::FootnoteRef(n)) => {
                let id = self.footnotes.len() as u32 + 1;
                self.footnotes.push((id, self.cur_tab, *n));
                out.push_str(&format!("<w:r>{rpr}<w:footnoteReference w:id=\"{id}\"/></w:r>"));
            }
            Some(Inline::PageNumber) | Some(Inline::PageCount) => {
                let instr = if matches!(r.inline.as_deref(), Some(Inline::PageNumber)) { "PAGE" } else { "NUMPAGES" };
                out.push_str(&format!(
                    "<w:r>{rpr_plain}<w:fldChar w:fldCharType=\"begin\"/></w:r><w:r>{rpr_plain}<w:instrText xml:space=\"preserve\"> {instr} </w:instrText></w:r><w:r>{rpr_plain}<w:fldChar w:fldCharType=\"separate\"/></w:r><w:r>{rpr_plain}<w:t>1</w:t></w:r><w:r>{rpr_plain}<w:fldChar w:fldCharType=\"end\"/></w:r>"
                ));
            }
            Some(Inline::HRule) => {
                out.push_str("<w:r><w:pict><v:rect style=\"width:0;height:1.5pt\" o:hralign=\"center\" o:hrstd=\"t\" o:hr=\"t\" fillcolor=\"#a0a0a0\" stroked=\"f\"/></w:pict></w:r>");
            }
            Some(Inline::PageBreak) => out.push_str(&format!("<w:r>{rpr_plain}<w:br w:type=\"page\"/></w:r>")),
            Some(Inline::ColumnBreak) => out.push_str(&format!("<w:r>{rpr_plain}<w:br w:type=\"column\"/></w:r>")),
            Some(Inline::Bookmark(_)) | Some(Inline::Equation(_)) => {}
        }
        if r.rev.is_some() {
            out.push_str(if deleted { "</w:del>" } else { "</w:ins>" });
        }
    }

    fn drawing(&mut self, img: &ImageObj) -> Option<String> {
        let rid = self.image_rel(&img.key)?;
        self.drawing_id += 1;
        let id = self.drawing_id;
        let (cx, cy) = (emu(img.width.max(1.0)), emu(img.height.max(1.0)));
        let name = format!("wt:{}", esc(&img.key));
        let mut effects = String::new();
        if img.opacity < 0.999 {
            effects += &format!("<a:alphaModFix amt=\"{}\"/>", (img.opacity.clamp(0.0, 1.0) * 100000.0) as i64);
        }
        if img.recolor == Recolor::Grayscale {
            effects += "<a:grayscl/>";
        }
        if img.brightness.abs() > 0.001 || img.contrast.abs() > 0.001 {
            effects += &format!("<a:lum bright=\"{}\" contrast=\"{}\"/>", (img.brightness * 100000.0) as i64, (img.contrast * 100000.0) as i64);
        }
        let c = img.crop;
        let src_rect = if c.iter().any(|v| *v > 0.0001) {
            format!("<a:srcRect l=\"{}\" t=\"{}\" r=\"{}\" b=\"{}\"/>", (c[0] * 100000.0) as i64, (c[1] * 100000.0) as i64, (c[2] * 100000.0) as i64, (c[3] * 100000.0) as i64)
        } else {
            String::new()
        };
        let rot = if img.rotation.abs() > 0.01 { format!(" rot=\"{}\"", (img.rotation.rem_euclid(360.0) * 60000.0) as i64) } else { String::new() };
        let title = if img.alt_title.is_empty() { String::new() } else { format!(" title=\"{}\"", esc(&img.alt_title)) };
        let doc_pr = format!("<wp:docPr id=\"{id}\" name=\"{name}\" descr=\"{}\"{title}/>", esc(&img.alt_text));
        let graphic = format!(
            "<a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"{name}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{rid}\">{effects}</a:blip>{src_rect}<a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm{rot}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>"
        );
        let frame = "<wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" noChangeAspect=\"1\"/></wp:cNvGraphicFramePr>";
        Some(match img.wrap {
            Wrap::Inline => format!("<wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>{doc_pr}{frame}{graphic}</wp:inline>"),
            w => {
                let m = emu(img.margin.max(0.0));
                let wrap = match w {
                    Wrap::WrapText => "<wp:wrapSquare wrapText=\"bothSides\"/>",
                    Wrap::BreakText => "<wp:wrapTopAndBottom/>",
                    _ => "<wp:wrapNone/>",
                };
                format!(
                    "<wp:anchor distT=\"{m}\" distB=\"{m}\" distL=\"{m}\" distR=\"{m}\" simplePos=\"0\" relativeHeight=\"{}\" behindDoc=\"{}\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\"><wp:simplePos x=\"0\" y=\"0\"/><wp:positionH relativeFrom=\"column\"><wp:posOffset>{}</wp:posOffset></wp:positionH><wp:positionV relativeFrom=\"paragraph\"><wp:posOffset>{}</wp:posOffset></wp:positionV><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>{wrap}{doc_pr}{frame}{graphic}</wp:anchor>",
                    251658240 + id,
                    if w == Wrap::Behind { 1 } else { 0 },
                    emu(img.offset.0),
                    emu(img.offset.1)
                )
            }
        })
    }

    fn table(&mut self, out: &mut String, t: &Table) {
        let ncols = t.ncols();
        let bw = (t.border_width * 8.0).round() as i64;
        let border = |n: &str| {
            if bw <= 0 {
                format!("<w:{n} w:val=\"nil\"/>")
            } else {
                format!("<w:{n} w:val=\"single\" w:sz=\"{bw}\" w:space=\"0\" w:color=\"{}\"/>", t.border_color.hex())
            }
        };
        let jc = match t.align {
            Align::Center => "center",
            Align::Right => "right",
            _ => "left",
        };
        out.push_str(&format!(
            "<w:tbl><w:tblPr><w:tblW w:w=\"{}\" w:type=\"dxa\"/><w:jc w:val=\"{jc}\"/><w:tblInd w:w=\"{}\" w:type=\"dxa\"/><w:tblBorders>{}{}{}{}{}{}</w:tblBorders><w:tblLayout w:type=\"fixed\"/><w:tblCellMar><w:top w:w=\"{p}\" w:type=\"dxa\"/><w:left w:w=\"{p}\" w:type=\"dxa\"/><w:bottom w:w=\"{p}\" w:type=\"dxa\"/><w:right w:w=\"{p}\" w:type=\"dxa\"/></w:tblCellMar><w:tblLook w:val=\"0600\" w:firstRow=\"0\" w:lastRow=\"0\" w:firstColumn=\"0\" w:lastColumn=\"0\" w:noHBand=\"1\" w:noVBand=\"1\"/></w:tblPr><w:tblGrid>",
            tw(t.width()),
            tw(t.indent),
            border("top"),
            border("left"),
            border("bottom"),
            border("right"),
            border("insideH"),
            border("insideV"),
            p = tw(t.cell_padding)
        ));
        for w in &t.col_widths {
            out.push_str(&format!("<w:gridCol w:w=\"{}\"/>", tw(*w)));
        }
        out.push_str("</w:tblGrid>");
        // which origin covers each position
        let nrows = t.rows.len();
        let mut origin: Vec<Vec<Option<(usize, usize)>>> = vec![vec![None; ncols]; nrows];
        for (r, row) in t.rows.iter().enumerate() {
            for (c, cell) in row.cells.iter().enumerate().take(ncols) {
                if cell.covered {
                    continue;
                }
                for rr in r..(r + cell.row_span.max(1) as usize).min(nrows) {
                    for cc in c..(c + cell.col_span.max(1) as usize).min(ncols) {
                        if origin[rr][cc].is_none() {
                            origin[rr][cc] = Some((r, c));
                        }
                    }
                }
            }
        }
        for (r, row) in t.rows.iter().enumerate() {
            out.push_str("<w:tr>");
            let mut trpr = String::new();
            if row.min_height > 0.0 {
                trpr += &format!("<w:trHeight w:val=\"{}\" w:hRule=\"atLeast\"/>", tw(row.min_height));
            }
            if (r as u16) < t.pinned_header_rows {
                trpr += "<w:tblHeader/>";
            }
            if !trpr.is_empty() {
                out.push_str(&format!("<w:trPr>{trpr}</w:trPr>"));
            }
            let mut c = 0;
            while c < ncols {
                let (or, oc) = origin[r][c].unwrap_or((r, c));
                if oc != c {
                    c += 1;
                    continue; // horizontally covered
                }
                let ocell = t.rows.get(or).and_then(|rw| rw.cells.get(oc));
                let Some(ocell) = ocell else {
                    out.push_str("<w:tc><w:p/></w:tc>");
                    c += 1;
                    continue;
                };
                let span = (ocell.col_span.max(1) as usize).min(ncols - c);
                let w: f32 = t.col_widths[c..c + span].iter().sum();
                let mut tcpr = format!("<w:tcW w:w=\"{}\" w:type=\"dxa\"/>", tw(w));
                if span > 1 {
                    tcpr += &format!("<w:gridSpan w:val=\"{span}\"/>");
                }
                if ocell.row_span > 1 {
                    tcpr += if or == r { "<w:vMerge w:val=\"restart\"/>" } else { "<w:vMerge/>" };
                }
                if let Some(bg) = ocell.bg {
                    tcpr += &format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", bg.hex());
                }
                tcpr += match ocell.v_align {
                    VAlign::Top => "",
                    VAlign::Middle => "<w:vAlign w:val=\"center\"/>",
                    VAlign::Bottom => "<w:vAlign w:val=\"bottom\"/>",
                };
                out.push_str(&format!("<w:tc><w:tcPr>{tcpr}</w:tcPr>"));
                if or == r {
                    self.blocks(out, &ocell.blocks);
                } else {
                    out.push_str("<w:p/>");
                }
                out.push_str("</w:tc>");
                c += span;
            }
            out.push_str("</w:tr>");
        }
        out.push_str("</w:tbl>");
    }

    fn toc(&mut self, out: &mut String, t: &Toc) {
        self.has_toc = true;
        let tab = &self.doc().tabs[self.cur_tab];
        let mut entries: Vec<(u64, u8, String)> = Vec::new();
        crate::model::ops::for_each_para(&tab.blocks, &mut |p: &Paragraph| {
            if let Some(l) = p.style.outline_level() {
                if l <= t.levels.max(1) {
                    let txt = p.plain_text();
                    if !txt.trim().is_empty() {
                        entries.push((p.id, l, txt));
                    }
                }
            }
        });
        let instr = format!(" TOC \\o \"1-{}\"{} \\z \\u ", t.levels.clamp(1, 6), if t.show_links { " \\h" } else { "" });
        out.push_str("<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val=\"Table of Contents\"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent>");
        let begin = format!(
            "<w:r><w:fldChar w:fldCharType=\"begin\" w:dirty=\"true\"/></w:r><w:r><w:instrText xml:space=\"preserve\">{}</w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>",
            esc(&instr)
        );
        if entries.is_empty() {
            out.push_str(&format!("<w:p>{begin}<w:r><w:t>No headings found</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>"));
        } else {
            let n = entries.len();
            for (i, (id, lvl, txt)) in entries.iter().enumerate() {
                out.push_str(&format!("<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"60\"/><w:ind w:left=\"{}\"/></w:pPr>", tw(18.0 * (*lvl as f32 - 1.0))));
                if i == 0 {
                    out.push_str(&begin);
                }
                let txt = esc(txt);
                if t.show_links {
                    out.push_str(&format!("<w:hyperlink w:anchor=\"_wt_h{id}\" w:history=\"1\"><w:r><w:rPr><w:rStyle w:val=\"Hyperlink\"/></w:rPr><w:t xml:space=\"preserve\">{txt}</w:t></w:r></w:hyperlink>"));
                } else {
                    out.push_str(&format!("<w:r><w:t xml:space=\"preserve\">{txt}</w:t></w:r>"));
                }
                if i + 1 == n {
                    out.push_str("<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>");
                }
                out.push_str("</w:p>");
            }
        }
        out.push_str("</w:sdtContent></w:sdt>");
    }

    /// The main body: every tab in order, with section properties at section ends.
    fn body(&mut self) -> String {
        let doc = self.doc();
        let mut out = String::new();
        let ntabs = doc.tabs.len();
        let mut cur: Option<(Section, BreakKind)> = None;
        for (ti, tab) in doc.tabs.iter().enumerate() {
            self.cur_tab = ti;
            if let Some((sec, kind)) = cur.take() {
                // end the previous tab's last section
                self.close_comments(&mut out);
                let sp = self.sect_pr(&sec, kind);
                out.push_str(&format!("<w:p><w:pPr>{sp}</w:pPr></w:p>"));
            }
            cur = Some((tab.first_section.clone(), BreakKind::NextPage));
            if ntabs > 1 {
                self.bm_id += 1;
                out.push_str(&format!("<w:bookmarkStart w:id=\"{0}\" w:name=\"_WayTypeTab_{ti}\"/><w:bookmarkEnd w:id=\"{0}\"/>", self.bm_id));
            }
            let mut start = 0;
            for (i, b) in tab.blocks.iter().enumerate() {
                if let Block::SectionBreak(sb) = b {
                    self.blocks_flat(&mut out, &tab.blocks[start..i]);
                    let (sec, kind) = cur.take().unwrap();
                    self.close_comments(&mut out);
                    let sp = self.sect_pr(&sec, kind);
                    out.push_str(&format!("<w:p><w:pPr>{sp}</w:pPr></w:p>"));
                    cur = Some((sb.section.clone(), sb.kind));
                    start = i + 1;
                }
            }
            self.blocks_flat(&mut out, &tab.blocks[start..]);
        }
        if !matches!(self.doc().tabs.last().and_then(|t| t.blocks.last()), Some(Block::Para(_)) | None) {
            out.push_str("<w:p/>");
        }
        self.close_comments(&mut out);
        let (sec, kind) = cur.unwrap_or((Section::default(), BreakKind::NextPage));
        let sp = self.sect_pr(&sec, kind);
        out.push_str(&sp);
        out
    }

    fn blocks_flat(&mut self, out: &mut String, blocks: &[Block]) {
        for b in blocks {
            match b {
                Block::Para(p) => self.para(out, p, ""),
                Block::Table(t) => self.table(out, t),
                Block::Toc(t) => self.toc(out, t),
                Block::SectionBreak(_) => {}
            }
        }
    }

    // ---------------------------------------------------------------- parts

    fn styles_xml(&self) -> String {
        let st = &self.doc().styles;
        let normal = st.normal();
        let mut s = format!("{XML_DECL}<w:styles {NS}>");
        s += "<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Arimo\" w:hAnsi=\"Arimo\" w:eastAsia=\"Arimo\" w:cs=\"Arimo\"/><w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/><w:lang w:val=\"en-US\" w:eastAsia=\"en-US\" w:bidi=\"ar-SA\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"0\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>";
        let ppr = self.ppr_inner(&normal.para, None, None, false);
        let rpr = self.rpr(&normal.char, false, "");
        s += &format!("<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/><w:pPr>{ppr}</w:pPr>{rpr}</w:style>");
        for id in StyleId::ALL.iter().skip(1) {
            let def = st.defs.get(id).cloned().unwrap_or_else(|| StyleSheet::default().defs[id].clone());
            let name = match id {
                StyleId::Title => "Title".to_string(),
                StyleId::Subtitle => "Subtitle".to_string(),
                h => format!("heading {}", h.heading_level().unwrap_or(1)),
            };
            let mut ppr = self.ppr_inner(&def.para, None, None, false);
            if let Some(l) = id.heading_level().filter(|l| *l > 0) {
                ppr += &format!("<w:outlineLvl w:val=\"{}\"/>", l - 1);
            }
            let rpr = self.rpr(&def.char, false, "");
            s += &format!(
                "<w:style w:type=\"paragraph\" w:styleId=\"{}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"9\"/><w:qFormat/><w:pPr>{ppr}</w:pPr>{rpr}</w:style>",
                id.docx_id()
            );
        }
        s += "<w:style w:type=\"character\" w:default=\"1\" w:styleId=\"DefaultParagraphFont\"><w:name w:val=\"Default Paragraph Font\"/><w:uiPriority w:val=\"1\"/><w:semiHidden/><w:unhideWhenUsed/></w:style>";
        s += "<w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/><w:basedOn w:val=\"DefaultParagraphFont\"/><w:uiPriority w:val=\"99\"/><w:unhideWhenUsed/><w:rPr><w:color w:val=\"1155CC\"/><w:u w:val=\"single\"/></w:rPr></w:style>";
        s += "<w:style w:type=\"character\" w:styleId=\"CommentReference\"><w:name w:val=\"annotation reference\"/><w:basedOn w:val=\"DefaultParagraphFont\"/><w:semiHidden/><w:unhideWhenUsed/><w:rPr><w:sz w:val=\"16\"/><w:szCs w:val=\"16\"/></w:rPr></w:style>";
        s += "<w:style w:type=\"paragraph\" w:styleId=\"CommentText\"><w:name w:val=\"annotation text\"/><w:basedOn w:val=\"Normal\"/><w:semiHidden/><w:unhideWhenUsed/><w:rPr><w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/></w:rPr></w:style>";
        s += "<w:style w:type=\"paragraph\" w:styleId=\"FootnoteText\"><w:name w:val=\"footnote text\"/><w:basedOn w:val=\"Normal\"/><w:semiHidden/><w:unhideWhenUsed/><w:pPr><w:spacing w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:rPr><w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/></w:rPr></w:style>";
        s += "<w:style w:type=\"character\" w:styleId=\"FootnoteReference\"><w:name w:val=\"footnote reference\"/><w:basedOn w:val=\"DefaultParagraphFont\"/><w:semiHidden/><w:unhideWhenUsed/><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr></w:style>";
        s += "<w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:uiPriority w:val=\"99\"/><w:semiHidden/><w:unhideWhenUsed/><w:tblPr><w:tblInd w:w=\"0\" w:type=\"dxa\"/><w:tblCellMar><w:top w:w=\"0\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/><w:bottom w:w=\"0\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>";
        s + "</w:styles>"
    }

    fn numbering_xml(&self) -> String {
        let mut s = format!("{XML_DECL}<w:numbering {NS}>");
        for (id, def) in &self.doc().lists {
            s += &format!("<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>");
            for l in 0..9u8 {
                let (fmt, text) = level_format(def, l);
                let rpr = if fmt == "bullet" { "<w:rPr><w:rFonts w:ascii=\"Arimo\" w:hAnsi=\"Arimo\" w:cs=\"Arimo\" w:hint=\"default\"/><w:u w:val=\"none\"/></w:rPr>" } else { "<w:rPr><w:u w:val=\"none\"/></w:rPr>" };
                let start = if l == 0 { def.start.unwrap_or(1) } else { 1 };
                s += &format!(
                    "<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"{start}\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr>{rpr}</w:lvl>",
                    esc(&text),
                    720 * (l as i64 + 1)
                );
            }
            s += "</w:abstractNum>";
        }
        for id in self.doc().lists.keys() {
            s += &format!("<w:num w:numId=\"{id}\"><w:abstractNumId w:val=\"{id}\"/></w:num>");
        }
        s + "</w:numbering>"
    }

    fn footnotes_xml(&mut self) -> (String, Vec<Rel>) {
        let list = self.footnotes.clone();
        self.with_rels(|w| {
            let mut s = format!("{XML_DECL}<w:footnotes {NS}><w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:type=\"continuationSeparator\" w:id=\"0\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>");
            for (id, tab, n) in list {
                let blocks = w.doc().tabs.get(tab).and_then(|t| t.footnotes.get(&n)).cloned().unwrap_or_else(|| vec![Block::Para(Paragraph::new(StyleId::Normal))]);
                let mut body = String::new();
                w.cur_tab = tab;
                for (i, b) in blocks.iter().enumerate() {
                    match b {
                        Block::Para(p) => {
                            let mut inner = String::new();
                            w.para(&mut inner, p, "");
                            if i == 0 {
                                // insert the footnote mark at the start of the first paragraph
                                let mark = "<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteRef/></w:r><w:r><w:t xml:space=\"preserve\"> </w:t></w:r>";
                                let at = inner.find("</w:pPr>").map(|k| k + 8).unwrap_or(5);
                                inner.insert_str(at, mark);
                            }
                            body += &inner;
                        }
                        Block::Table(t) => w.table(&mut body, t),
                        _ => {}
                    }
                }
                w.close_comments(&mut body);
                s += &format!("<w:footnote w:id=\"{id}\">{body}</w:footnote>");
            }
            s + "</w:footnotes>"
        })
    }

    /// comments.xml and commentsExtended.xml
    fn comments_xml(&self) -> (String, String) {
        let doc = self.doc();
        let mut c = format!("{XML_DECL}<w:comments {NS}>");
        let mut x = format!("{XML_DECL}<w15:commentsEx {NS}>");
        let mut pid = 0x1000_0000u32;
        let mut one = |id: u32, author: &str, date: &str, text: &str, c: &mut String| -> String {
            let date = valid_date(date).map(|d| format!(" w:date=\"{d}\"")).unwrap_or_default();
            *c += &format!("<w:comment w:id=\"{id}\" w:author=\"{}\"{date} w:initials=\"{}\">", esc(author), esc(&initials(author)));
            let lines: Vec<&str> = text.split('\n').collect();
            let mut last = String::new();
            for (i, l) in lines.iter().enumerate() {
                pid += 1;
                last = format!("{pid:08X}");
                *c += &format!("<w:p w14:paraId=\"{last}\" w14:textId=\"77777777\"><w:pPr><w:pStyle w:val=\"CommentText\"/></w:pPr>");
                if i == 0 {
                    *c += "<w:r><w:rPr><w:rStyle w:val=\"CommentReference\"/></w:rPr><w:annotationRef/></w:r>";
                }
                *c += &format!("<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>", esc(l));
            }
            *c += "</w:comment>";
            last
        };
        for cm in &doc.comments {
            let parent = one(cm.id, &cm.author, &cm.date, &cm.text, &mut c);
            x += &format!("<w15:commentEx w15:paraId=\"{parent}\" w15:done=\"{}\"/>", if cm.resolved { 1 } else { 0 });
            let ids = self.reply_ids.get(&cm.id).cloned().unwrap_or_default();
            for (r, rid) in cm.replies.iter().zip(ids) {
                let p = one(rid, &r.author, &r.date, &r.text, &mut c);
                x += &format!("<w15:commentEx w15:paraId=\"{p}\" w15:paraIdParent=\"{parent}\" w15:done=\"{}\"/>", if cm.resolved { 1 } else { 0 });
            }
        }
        (c + "</w:comments>", x + "</w15:commentsEx>")
    }
}

fn level_format(def: &ListDef, l: u8) -> (&'static str, String) {
    let n = l as usize + 1;
    let lv = l % 3;
    match def.kind {
        ListKind::Bullet => ("bullet", crate::layout::BULLET_PRESETS[(def.preset as usize).min(6)][lv as usize].to_string()),
        ListKind::Check => ("bullet", "\u{2610}".to_string()),
        ListKind::Numbered => {
            let (fmt, sep): (&str, &str) = match (def.preset, lv) {
                (1, 0) => ("decimal", ")"),
                (1, 1) => ("lowerLetter", ")"),
                (1, _) => ("lowerRoman", ")"),
                (2, 0) => ("decimalZero", "."),
                (3, 0) => ("upperLetter", "."),
                (4, 0) => ("upperRoman", "."),
                (4, 1) => ("upperLetter", "."),
                (4, _) => ("decimal", "."),
                (5, _) => ("decimal", "."),
                (_, 0) => ("decimal", "."),
                (_, 1) => ("lowerLetter", "."),
                _ => ("lowerRoman", "."),
            };
            if def.preset == 5 {
                let t: Vec<String> = (1..=n).map(|k| format!("%{k}")).collect();
                return ("decimal", format!("{}.", t.join(".")));
            }
            (fmt, format!("%{n}{sep}"))
        }
    }
}

pub fn write(doc: &Document) -> Res<Vec<u8>> {
    let mut w = W { doc: Some(doc), ..Default::default() };
    // reply ids follow the highest comment id
    let mut next = doc.comments.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    for c in &doc.comments {
        let ids: Vec<u32> = c.replies.iter().map(|_| {
            next += 1;
            next - 1
        }).collect();
        w.reply_ids.insert(c.id, ids);
    }
    let body = w.body();
    let background = if doc.page_color != Rgb::WHITE { format!("<w:background w:color=\"{}\"/>", doc.page_color.hex()) } else { String::new() };
    let document = format!("{XML_DECL}<w:document {NS}>{background}<w:body>{body}</w:body></w:document>");

    let (footnotes, fn_rels) = w.footnotes_xml();
    let styles = w.styles_xml();
    let numbering = w.numbering_xml();
    let (comments, comments_ex) = w.comments_xml();

    let mut settings = format!("{XML_DECL}<w:settings xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">");
    if doc.page_color != Rgb::WHITE {
        settings += "<w:displayBackgroundShape/>";
    }
    settings += "<w:defaultTabStop w:val=\"720\"/><w:characterSpacingControl w:val=\"doNotCompress\"/>";
    if w.has_toc {
        settings += "<w:updateFields w:val=\"true\"/>";
    }
    settings += "<w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>";

    w.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles", "styles.xml", false);
    w.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering", "numbering.xml", false);
    w.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings", "settings.xml", false);
    w.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes", "footnotes.xml", false);
    if !doc.comments.is_empty() {
        w.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments", "comments.xml", false);
        w.rel("http://schemas.microsoft.com/office/2011/relationships/commentsExtended", "commentsExtended.xml", false);
    }
    w.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml", "../customXml/item1.xml", false);

    // payload
    let media: BTreeMap<String, MediaRef> = doc
        .images
        .iter()
        .filter_map(|(k, d)| w.media.get(k).map(|p| (k.clone(), MediaRef { path: format!("word/{p}"), mime: d.mime.clone(), w: d.px.0, h: d.px.1 })))
        .collect();
    // also keep images referenced only from the payload (e.g. watermark image)
    let mut extra_media = Vec::new();
    let mut media = media;
    if let Some(wm) = &doc.watermark {
        if let Some(k) = &wm.image {
            if let (false, Some(d)) = (media.contains_key(k), doc.images.get(k)) {
                let p = format!("media/{}.{}", k, ext_of(&d.mime));
                media.insert(k.clone(), MediaRef { path: format!("word/{p}"), mime: d.mime.clone(), w: d.px.0, h: d.px.1 });
                extra_media.push((k.clone(), p));
            }
        }
    }
    let payload = PayloadOut {
        v: 1,
        hash: format!("{:016x}", fnv64(document.as_bytes())),
        title: &doc.title,
        tabs: &doc.tabs,
        styles: &doc.styles,
        lists: &doc.lists,
        comments: &doc.comments,
        citations: &doc.citations,
        citation_format: doc.citation_format,
        page_color: doc.page_color,
        pageless: doc.pageless,
        watermark: &doc.watermark,
        next_footnote: doc.next_footnote,
        next_comment: doc.next_comment,
        next_rev: doc.next_rev,
        media,
    };
    // U+FFFE/U+FFFF can't appear in XML: write them as JSON escapes
    let json = serde_json::to_string(&payload).map_err(|e| e.to_string())?.replace('\u{FFFE}', "\\ufffe").replace('\u{FFFF}', "\\uffff");
    let item = format!("{XML_DECL}<wt:waytype xmlns:wt=\"{PAYLOAD_NS}\">{}</wt:waytype>", esc(&json));
    let item_props = format!(
        "{XML_DECL}<ds:datastoreItem ds:itemID=\"{{6A3D2B1C-0F4E-4B7A-9C51-57A7E1D0A001}}\" xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\"><ds:schemaRefs><ds:schemaRef ds:uri=\"{PAYLOAD_NS}\"/></ds:schemaRefs></ds:datastoreItem>"
    );

    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    let core = format!(
        "{XML_DECL}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:dcmitype=\"http://purl.org/dc/dcmitype/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:title>{}</dc:title><dcterms:modified xsi:type=\"dcterms:W3CDTF\">{now}</dcterms:modified></cp:coreProperties>",
        esc(&doc.title)
    );
    let app = format!("{XML_DECL}<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>WayType</Application><AppVersion>{}</AppVersion></Properties>", env!("CARGO_PKG_VERSION"));

    let mut ct = String::from(XML_DECL);
    ct += "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/><Default Extension=\"jpg\" ContentType=\"image/jpeg\"/><Default Extension=\"gif\" ContentType=\"image/gif\"/>";
    let wml = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    for (p, t) in [
        ("/word/document.xml", format!("{wml}.document.main+xml")),
        ("/word/styles.xml", format!("{wml}.styles+xml")),
        ("/word/numbering.xml", format!("{wml}.numbering+xml")),
        ("/word/settings.xml", format!("{wml}.settings+xml")),
        ("/word/footnotes.xml", format!("{wml}.footnotes+xml")),
        ("/docProps/core.xml", "application/vnd.openxmlformats-package.core-properties+xml".into()),
        ("/docProps/app.xml", "application/vnd.openxmlformats-officedocument.extended-properties+xml".into()),
        ("/customXml/itemProps1.xml", "application/vnd.openxmlformats-officedocument.customXmlProperties+xml".into()),
    ] {
        ct += &format!("<Override PartName=\"{p}\" ContentType=\"{t}\"/>");
    }
    if !doc.comments.is_empty() {
        ct += &format!("<Override PartName=\"/word/comments.xml\" ContentType=\"{wml}.comments+xml\"/><Override PartName=\"/word/commentsExtended.xml\" ContentType=\"{wml}.commentsExtended+xml\"/>");
    }
    for (p, t) in &w.overrides {
        ct += &format!("<Override PartName=\"{p}\" ContentType=\"{t}\"/>");
    }
    ct += "</Types>";

    let root_rels = format!("{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/></Relationships>");
    let item_rels = format!("{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps\" Target=\"itemProps1.xml\"/></Relationships>");

    // ---- zip
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut put = |name: &str, data: &[u8], o: zip::write::SimpleFileOptions| -> Res<()> {
        z.start_file(name, o).map_err(|e| e.to_string())?;
        z.write_all(data).map_err(|e| e.to_string())
    };
    put("[Content_Types].xml", ct.as_bytes(), opts)?;
    put("_rels/.rels", root_rels.as_bytes(), opts)?;
    put("docProps/core.xml", core.as_bytes(), opts)?;
    put("docProps/app.xml", app.as_bytes(), opts)?;
    put("word/document.xml", document.as_bytes(), opts)?;
    put("word/_rels/document.xml.rels", W::rels_xml(&w.rels).as_bytes(), opts)?;
    put("word/styles.xml", styles.as_bytes(), opts)?;
    put("word/numbering.xml", numbering.as_bytes(), opts)?;
    put("word/settings.xml", settings.as_bytes(), opts)?;
    put("word/footnotes.xml", footnotes.as_bytes(), opts)?;
    if !fn_rels.is_empty() {
        put("word/_rels/footnotes.xml.rels", W::rels_xml(&fn_rels).as_bytes(), opts)?;
    }
    if !doc.comments.is_empty() {
        put("word/comments.xml", comments.as_bytes(), opts)?;
        put("word/commentsExtended.xml", comments_ex.as_bytes(), opts)?;
    }
    for (name, data) in &w.parts {
        put(name, data, opts)?;
    }
    let mut written = HashSet::new();
    for (k, p) in w.media.iter().map(|(k, p)| (k.clone(), p.clone())).chain(extra_media) {
        if !written.insert(p.clone()) {
            continue;
        }
        if let Some(d) = doc.images.get(&k) {
            put(&format!("word/{p}"), &d.bytes, stored)?;
        }
    }
    put("customXml/item1.xml", item.as_bytes(), opts)?;
    put("customXml/itemProps1.xml", item_props.as_bytes(), opts)?;
    put("customXml/_rels/item1.xml.rels", item_rels.as_bytes(), opts)?;
    drop(put);
    let cur = z.finish().map_err(|e| e.to_string())?;
    Ok(cur.into_inner())
}

// ------------------------------------------------------------------ reader

struct Pkg {
    files: HashMap<String, Vec<u8>>,
}

impl Pkg {
    fn open(bytes: &[u8]) -> Res<Pkg> {
        Ok(Pkg { files: crate::io::xml::unzip(bytes, ".docx")? })
    }
    fn get(&self, p: &str) -> Option<&[u8]> {
        self.files.get(&p.trim_start_matches('/').to_lowercase()).map(|v| v.as_slice())
    }
    fn text(&self, p: &str) -> Option<String> {
        self.get(p).map(crate::io::xml::decode)
    }
    fn xml(&self, p: &str) -> Option<El> {
        self.text(p).and_then(|s| parse(&s).ok())
    }
    /// Relationships of a part: id -> (type, absolute target, external)
    fn rels(&self, part: &str) -> HashMap<String, (String, String, bool)> {
        let (dir, file) = match part.rfind('/') {
            Some(i) => (&part[..i], &part[i + 1..]),
            None => ("", part),
        };
        let rp = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
        let mut out = HashMap::new();
        if let Some(x) = self.xml(&rp) {
            for r in x.kids("Relationship") {
                let id = r.attr("Id").unwrap_or("").to_string();
                let ty = r.attr("Type").unwrap_or("").to_string();
                let t = r.attr("Target").unwrap_or("").to_string();
                let ext = r.attr("TargetMode") == Some("External");
                let target = if ext { t } else { resolve_path(dir, &t) };
                out.insert(id, (ty, target, ext));
            }
        }
        out
    }
}

fn resolve_path(dir: &str, t: &str) -> String {
    let mut parts: Vec<&str> = if t.starts_with('/') { Vec::new() } else { dir.split('/').filter(|s| !s.is_empty()).collect() };
    for seg in t.trim_start_matches('/').split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

type Rels = HashMap<String, (String, String, bool)>;

#[derive(Clone, Default)]
struct StyleInfo {
    kind: String,
    name: String,
    based_on: Option<String>,
    ppr: Option<El>,
    rpr: Option<El>,
    tblpr: Option<El>,
}

#[derive(Clone)]
struct LvlInfo {
    start: Option<u32>,
    fmt: String,
    text: String,
    left: Option<f32>,
    hanging: Option<f32>,
}

enum Item {
    Block(Block),
    SectEnd(Section, BreakKind),
    TabMark(usize),
}

#[derive(Default, Clone)]
struct RunCtx {
    style_char: CharProps,
    link: Option<String>,
    rev: Option<Revision>,
}

struct Field {
    instr: String,
    result: bool,
    suppress: bool,
    link: Option<String>,
    toc: bool,
}

struct Rd<'a> {
    pkg: &'a Pkg,
    doc: Document,
    styles: HashMap<String, StyleInfo>,
    default_para: String,
    defaults_r: Option<El>,
    defaults_p: Option<El>,
    theme_minor: String,
    theme_major: String,
    num_levels: HashMap<String, Vec<LvlInfo>>,
    num_list: HashMap<String, u32>,
    num_style: HashMap<String, (String, u8)>,
    img_cache: HashMap<String, (String, u32, u32)>,
    img_names: HashMap<String, String>,
    footnote_bodies: HashMap<String, El>,
    endnote_bodies: HashMap<String, El>,
    note_refs: Vec<(u32, String, bool)>,
    comment_map: HashMap<String, u32>,
    open_comments: Vec<u32>,
    bm_para: HashMap<String, u64>,
    pending_tab: Option<usize>,
    cur_para: u64,
    fields: Vec<Field>,
    toc_pending: Option<Toc>,
    in_toc_para: bool,
}

fn twip(v: Option<f32>) -> Option<f32> {
    v.map(|x| x / 20.0)
}

fn highlight_color(name: &str) -> Option<Rgb> {
    Some(match name {
        "yellow" => Rgb(255, 255, 0),
        "green" => Rgb(0, 255, 0),
        "cyan" => Rgb(0, 255, 255),
        "magenta" => Rgb(255, 0, 255),
        "blue" => Rgb(0, 0, 255),
        "red" => Rgb(255, 0, 0),
        "darkBlue" => Rgb(0, 0, 139),
        "darkCyan" => Rgb(0, 139, 139),
        "darkGreen" => Rgb(0, 100, 0),
        "darkMagenta" => Rgb(139, 0, 139),
        "darkRed" => Rgb(139, 0, 0),
        "darkYellow" => Rgb(128, 128, 0),
        "darkGray" => Rgb(169, 169, 169),
        "lightGray" => Rgb(211, 211, 211),
        "black" => Rgb(0, 0, 0),
        "white" => Rgb(255, 255, 255),
        _ => return None,
    })
}

fn hex_color(v: Option<&str>) -> Option<Rgb> {
    let v = v?;
    if v.eq_ignore_ascii_case("auto") {
        return None;
    }
    Rgb::from_hex(v)
}

fn diff_char(a: &CharProps, b: &CharProps) -> CharProps {
    fn d<T: PartialEq + Clone>(a: &Option<T>, b: &Option<T>) -> Option<T> {
        if a.is_some() && a != b { a.clone() } else { None }
    }
    CharProps {
        font: d(&a.font, &b.font),
        size: d(&a.size, &b.size),
        bold: d(&a.bold, &b.bold),
        italic: d(&a.italic, &b.italic),
        underline: d(&a.underline, &b.underline),
        strike: d(&a.strike, &b.strike),
        color: d(&a.color, &b.color),
        highlight: d(&a.highlight, &b.highlight),
        vert: d(&a.vert, &b.vert),
    }
}

fn diff_para(a: &ParaProps, b: &ParaProps) -> ParaProps {
    fn d<T: PartialEq + Clone>(a: &Option<T>, b: &Option<T>) -> Option<T> {
        if a.is_some() && a != b { a.clone() } else { None }
    }
    ParaProps {
        align: d(&a.align, &b.align),
        line_spacing: d(&a.line_spacing, &b.line_spacing),
        space_before: d(&a.space_before, &b.space_before),
        space_after: d(&a.space_after, &b.space_after),
        indent_left: d(&a.indent_left, &b.indent_left),
        indent_right: d(&a.indent_right, &b.indent_right),
        indent_first: d(&a.indent_first, &b.indent_first),
        keep_with_next: d(&a.keep_with_next, &b.keep_with_next),
        keep_together: d(&a.keep_together, &b.keep_together),
        page_break_before: d(&a.page_break_before, &b.page_break_before),
        shading: d(&a.shading, &b.shading),
        border: d(&a.border, &b.border),
    }
}

impl<'a> Rd<'a> {
    fn new(pkg: &'a Pkg) -> Rd<'a> {
        Rd {
            pkg,
            doc: Document::new(),
            styles: HashMap::new(),
            default_para: "Normal".into(),
            defaults_r: None,
            defaults_p: None,
            theme_minor: "Arimo".into(),
            theme_major: "Arimo".into(),
            num_levels: HashMap::new(),
            num_list: HashMap::new(),
            num_style: HashMap::new(),
            img_cache: HashMap::new(),
            img_names: HashMap::new(),
            footnote_bodies: HashMap::new(),
            endnote_bodies: HashMap::new(),
            note_refs: Vec::new(),
            comment_map: HashMap::new(),
            open_comments: Vec::new(),
            bm_para: HashMap::new(),
            pending_tab: None,
            cur_para: 0,
            fields: Vec::new(),
            toc_pending: None,
            in_toc_para: false,
        }
    }

    // ---------------------------------------------------------------- props

    fn font_name(&self, f: &El) -> Option<String> {
        if let Some(n) = f.attr("w:ascii").or_else(|| f.attr("w:hAnsi")) {
            return Some(n.to_string());
        }
        match f.attr("w:asciiTheme").or_else(|| f.attr("w:hAnsiTheme")) {
            Some(t) if t.starts_with("major") => Some(self.theme_major.clone()),
            Some(_) => Some(self.theme_minor.clone()),
            None => None,
        }
    }

    fn char_props(&self, rpr: &El) -> CharProps {
        let mut c = CharProps::default();
        if let Some(f) = rpr.child("rFonts") {
            c.font = self.font_name(f);
        }
        c.bold = rpr.flag("b");
        c.italic = rpr.flag("i");
        c.strike = rpr.flag("strike").or_else(|| rpr.flag("dstrike"));
        if let Some(u) = rpr.child("u") {
            c.underline = Some(!matches!(u.attr("w:val"), Some("none") | Some("0")));
        }
        c.color = hex_color(rpr.val("color"));
        if let Some(sz) = rpr.child("sz").and_then(|s| s.attr_f("w:val")) {
            c.size = Some(sz / 2.0);
        }
        if let Some(h) = rpr.val("highlight") {
            c.highlight = highlight_color(h);
        }
        if c.highlight.is_none() {
            if let Some(s) = rpr.child("shd") {
                c.highlight = hex_color(s.attr("w:fill"));
            }
        }
        c.vert = match rpr.val("vertAlign") {
            Some("superscript") => Some(VertAlign::Super),
            Some("subscript") => Some(VertAlign::Sub),
            Some("baseline") => Some(VertAlign::Baseline),
            _ => None,
        };
        c
    }

    fn para_props(&self, ppr: &El) -> ParaProps {
        let mut p = ParaProps::default();
        p.align = match ppr.val("jc") {
            Some("center") => Some(Align::Center),
            Some("right") | Some("end") => Some(Align::Right),
            Some("both") | Some("distribute") => Some(Align::Justify),
            Some("left") | Some("start") => Some(Align::Left),
            _ => None,
        };
        if let Some(s) = ppr.child("spacing") {
            p.space_before = twip(s.attr_f("w:before"));
            p.space_after = twip(s.attr_f("w:after"));
            if let Some(l) = s.attr_f("w:line") {
                p.line_spacing = Some(match s.attr("w:lineRule") {
                    Some("exact") | Some("atLeast") => (l / 20.0 / 12.65).clamp(0.5, 5.0),
                    _ => (l / 240.0).clamp(0.5, 5.0),
                });
            }
        }
        if let Some(i) = ppr.child("ind") {
            p.indent_left = twip(i.attr_f("w:left").or_else(|| i.attr_f("w:start")));
            p.indent_right = twip(i.attr_f("w:right").or_else(|| i.attr_f("w:end")));
            if let Some(h) = i.attr_f("w:hanging") {
                p.indent_first = Some(-h / 20.0);
            } else if let Some(f) = i.attr_f("w:firstLine") {
                p.indent_first = Some(f / 20.0);
            }
        }
        p.keep_with_next = ppr.flag("keepNext");
        p.keep_together = ppr.flag("keepLines");
        p.page_break_before = ppr.flag("pageBreakBefore");
        if let Some(s) = ppr.child("shd") {
            p.shading = hex_color(s.attr("w:fill")).filter(|c| *c != Rgb::WHITE);
        }
        if let Some(b) = ppr.child("pBdr") {
            let on = |n: &str| b.child(n).map(|e| !matches!(e.attr("w:val"), Some("none") | Some("nil"))).unwrap_or(false);
            let first = ["top", "bottom", "left", "right"].iter().find_map(|n| b.child(n).filter(|e| !matches!(e.attr("w:val"), Some("none") | Some("nil"))));
            if let Some(f) = first {
                p.border = Some(ParaBorder {
                    top: on("top"),
                    bottom: on("bottom"),
                    left: on("left"),
                    right: on("right"),
                    color: hex_color(f.attr("w:color")).unwrap_or(Rgb::BLACK),
                    width: f.attr_f("w:sz").map(|s| s / 8.0).unwrap_or(1.0),
                    padding: f.attr_f("w:space").unwrap_or(1.0),
                });
            }
        }
        p
    }

    fn style_chain(&self, id: &str) -> Vec<&StyleInfo> {
        let mut v = Vec::new();
        let mut cur = Some(id.to_string());
        let mut seen = HashSet::new();
        while let Some(c) = cur {
            if !seen.insert(c.clone()) {
                break;
            }
            match self.styles.get(&c) {
                Some(s) => {
                    v.push(s);
                    cur = s.based_on.clone();
                }
                None => break,
            }
        }
        v.reverse();
        v
    }

    /// Effective char and para props of a paragraph style (doc defaults included).
    fn resolved_style(&self, id: &str) -> (CharProps, ParaProps) {
        let mut c = self.defaults_r.as_ref().map(|r| self.char_props(r)).unwrap_or_default();
        let mut p = self.defaults_p.as_ref().map(|r| self.para_props(r)).unwrap_or_default();
        for s in self.style_chain(id) {
            if let Some(r) = &s.rpr {
                c = c.merged(&self.char_props(r));
            }
            if let Some(pp) = &s.ppr {
                p = p.merged(&self.para_props(pp));
            }
        }
        (c, p)
    }

    fn char_style(&self, id: &str) -> CharProps {
        let mut c = CharProps::default();
        for s in self.style_chain(id) {
            if let Some(r) = &s.rpr {
                c = c.merged(&self.char_props(r));
            }
        }
        c
    }

    fn map_style(&self, id: &str) -> StyleId {
        for s in self.style_chain(id).iter().rev() {
            let by_name = StyleId::from_docx(&s.name);
            if by_name != StyleId::Normal {
                return by_name;
            }
        }
        StyleId::from_docx(id)
    }

    fn builtin_id(&self, sid: StyleId) -> Option<String> {
        if sid == StyleId::Normal {
            return Some(self.default_para.clone());
        }
        let want = sid.docx_id();
        if self.styles.contains_key(want) {
            return Some(want.into());
        }
        self.styles.iter().find(|(k, s)| s.kind == "paragraph" && StyleId::from_docx(&s.name) == sid && StyleId::from_docx(k) == sid).map(|(k, _)| k.clone()).or_else(|| self.styles.iter().find(|(_, s)| s.kind == "paragraph" && StyleId::from_docx(&s.name) == sid).map(|(k, _)| k.clone()))
    }

    // ---------------------------------------------------------------- setup

    fn load_theme(&mut self, rels: &Rels) {
        let Some((_, path, _)) = rels.values().find(|(t, _, _)| t.ends_with("/theme")) else { return };
        let Some(x) = self.pkg.xml(path) else { return };
        if let Some(f) = x.find("minorFont").and_then(|m| m.child("latin")).and_then(|l| l.attr("typeface")) {
            if !f.is_empty() {
                self.theme_minor = f.to_string();
            }
        }
        if let Some(f) = x.find("majorFont").and_then(|m| m.child("latin")).and_then(|l| l.attr("typeface")) {
            if !f.is_empty() {
                self.theme_major = f.to_string();
            }
        }
    }

    fn load_styles(&mut self, rels: &Rels) {
        let Some((_, path, _)) = rels.values().find(|(t, _, _)| t.ends_with("/styles")) else { return };
        let Some(x) = self.pkg.xml(path) else { return };
        if let Some(dd) = x.child("docDefaults") {
            self.defaults_r = dd.child("rPrDefault").and_then(|r| r.child("rPr")).cloned();
            self.defaults_p = dd.child("pPrDefault").and_then(|r| r.child("pPr")).cloned();
        }
        for s in x.kids("style") {
            let id = s.attr("w:styleId").unwrap_or("").to_string();
            let kind = s.attr("w:type").unwrap_or("paragraph").to_string();
            if kind == "paragraph" && s.attr("w:default").map(|v| v == "1" || v == "true").unwrap_or(false) {
                self.default_para = id.clone();
            }
            let info = StyleInfo {
                kind,
                name: s.val("name").unwrap_or(&id).to_string(),
                based_on: s.val("basedOn").map(|v| v.to_string()),
                ppr: s.child("pPr").cloned(),
                rpr: s.child("rPr").cloned(),
                tblpr: s.child("tblPr").cloned(),
            };
            if let Some(np) = info.ppr.as_ref().and_then(|p| p.child("numPr")) {
                if let Some(n) = np.val("numId") {
                    self.num_style.insert(id.clone(), (n.to_string(), np.val("ilvl").and_then(|v| v.parse().ok()).unwrap_or(0)));
                }
            }
            self.styles.insert(id, info);
        }
        // built-in style definitions
        let (nc, np) = self.resolved_style(&self.default_para.clone());
        let mut sheet = StyleSheet::default();
        {
            let base = sheet.defs.get_mut(&StyleId::Normal).unwrap();
            base.char = base.char.merged(&nc);
            base.para = base.para.merged(&np);
            if np.line_spacing.is_none() {
                base.para.line_spacing = Some(1.0);
            }
            if np.space_after.is_none() {
                base.para.space_after = Some(0.0);
            }
        }
        for sid in StyleId::ALL.iter().skip(1) {
            if let Some(id) = self.builtin_id(*sid) {
                let (c, p) = self.resolved_style(&id);
                let mut def = StyleDef { char: diff_char(&c, &nc), para: diff_para(&p, &np) };
                if def.para.keep_with_next.is_none() {
                    def.para.keep_with_next = Some(true);
                }
                sheet.defs.insert(*sid, def);
            }
        }
        self.doc.styles = sheet;
    }

    fn load_numbering(&mut self, rels: &Rels) {
        let Some((_, path, _)) = rels.values().find(|(t, _, _)| t.ends_with("/numbering")) else { return };
        let Some(x) = self.pkg.xml(path) else { return };
        let mut abs: HashMap<String, Vec<LvlInfo>> = HashMap::new();
        for a in x.kids("abstractNum") {
            let id = a.attr("w:abstractNumId").unwrap_or("").to_string();
            let mut lv = Vec::new();
            for l in a.kids("lvl") {
                let ind = l.child("pPr").and_then(|p| p.child("ind"));
                lv.push(LvlInfo {
                    start: l.val("start").and_then(|v| v.parse().ok()),
                    fmt: l.val("numFmt").unwrap_or("decimal").to_string(),
                    text: l.val("lvlText").unwrap_or("").to_string(),
                    left: twip(ind.and_then(|i| i.attr_f("w:left").or_else(|| i.attr_f("w:start")))),
                    hanging: twip(ind.and_then(|i| i.attr_f("w:hanging"))),
                });
            }
            abs.insert(id, lv);
        }
        for n in x.kids("num") {
            let id = n.attr("w:numId").unwrap_or("").to_string();
            if let Some(a) = n.val("abstractNumId") {
                if let Some(l) = abs.get(a) {
                    self.num_levels.insert(id, l.clone());
                }
            }
        }
    }

    fn list_for(&mut self, num_id: &str) -> Option<u32> {
        if num_id == "0" {
            return None;
        }
        if let Some(l) = self.num_list.get(num_id) {
            return Some(*l);
        }
        let lv = self.num_levels.get(num_id)?.clone();
        let l0 = lv.first()?;
        let (kind, preset) = if l0.fmt == "bullet" || l0.fmt == "none" {
            let g = l0.text.trim();
            if ["\u{2610}", "\u{2611}", "\u{2612}", "\u{274F}", "\u{25A1}", "\u{F0A8}", "\u{F06F}"].contains(&g) {
                (ListKind::Check, 0)
            } else {
                let p = crate::layout::BULLET_PRESETS.iter().position(|ps| ps[0] == g).unwrap_or(if g == "-" || g == "\u{2013}" { 6 } else { 0 });
                (ListKind::Bullet, p as u8)
            }
        } else {
            let multi = lv.get(1).map(|l| l.text.contains("%1")).unwrap_or(false);
            let p = match (l0.fmt.as_str(), l0.text.ends_with(')')) {
                _ if multi => 5,
                ("decimal", true) => 1,
                ("decimalZero", _) => 2,
                ("upperLetter", _) => 3,
                ("upperRoman", _) => 4,
                _ => 0,
            };
            (ListKind::Numbered, p)
        };
        let id = self.doc.new_list(kind, preset);
        if kind == ListKind::Numbered {
            if let Some(d) = self.doc.lists.get_mut(&id) {
                d.start = l0.start.filter(|s| *s != 1);
            }
        }
        self.num_list.insert(num_id.to_string(), id);
        Some(id)
    }

    fn load_comments(&mut self, rels: &Rels) {
        let Some((_, path, _)) = rels.values().find(|(t, _, _)| t.ends_with("/comments")) else { return };
        let Some(x) = self.pkg.xml(path) else { return };
        // threading / resolved info
        let mut ext: HashMap<String, (bool, Option<String>)> = HashMap::new();
        if let Some((_, p, _)) = rels.values().find(|(t, _, _)| t.ends_with("/commentsExtended")) {
            if let Some(e) = self.pkg.xml(p) {
                for c in e.kids("commentEx") {
                    let pid = c.attr("w15:paraId").unwrap_or("").to_string();
                    let done = matches!(c.attr("w15:done"), Some("1") | Some("true"));
                    ext.insert(pid, (done, c.attr("w15:paraIdParent").map(|s| s.to_string())));
                }
            }
        }
        let comments: Vec<&El> = x.kids("comment").collect();
        let pid_of = |c: &El| c.kids("p").last().and_then(|p| p.attr("w14:paraId")).unwrap_or("").to_string();
        // the thread a comment belongs to: its top-most ancestor (replies may come first)
        let known: std::collections::HashSet<String> = comments.iter().map(|c| pid_of(c)).filter(|p| !p.is_empty()).collect();
        let root_of = |pid: &str| -> Option<String> {
            let mut cur = pid.to_string();
            let mut found = None;
            for _ in 0..64 {
                match ext.get(&cur).and_then(|e| e.1.clone()).filter(|p| known.contains(p) && *p != cur) {
                    Some(p) => {
                        found = Some(p.clone());
                        cur = p;
                    }
                    None => break,
                }
            }
            found
        };
        let mut by_para: HashMap<String, u32> = HashMap::new();
        let mut next = 1u32;
        // thread starters first, so replies always find them
        let mut order: Vec<&El> = comments.iter().copied().filter(|c| { let p = pid_of(c); p.is_empty() || root_of(&p).is_none() }).collect();
        order.extend(comments.iter().copied().filter(|c| { let p = pid_of(c); !p.is_empty() && root_of(&p).is_some() }));
        for c in order {
            let did = c.attr("w:id").unwrap_or("").to_string();
            let author = c.attr("w:author").unwrap_or("").to_string();
            let date = c.attr("w:date").unwrap_or("").to_string();
            let paras: Vec<&El> = c.kids("p").collect();
            let text = paras.iter().map(|p| p.text()).collect::<Vec<_>>().join("\n").trim().to_string();
            let pid = pid_of(c);
            let done = ext.get(&pid).map(|e| e.0).unwrap_or(false);
            let parent = if pid.is_empty() { None } else { root_of(&pid) };
            if let Some(parent_id) = parent.as_ref().and_then(|pp| by_para.get(pp)).copied() {
                if let Some(pc) = self.doc.comment_mut(parent_id) {
                    pc.replies.push(CommentReply { author, date, text });
                    if done {
                        pc.resolved = true;
                    }
                }
                self.comment_map.insert(did, parent_id);
                continue;
            }
            let id = next;
            next += 1;
            self.doc.comments.push(Comment { id, author, date, text, replies: vec![], resolved: done, quote: String::new() });
            self.comment_map.insert(did, id);
            if !pid.is_empty() {
                by_para.insert(pid, id);
            }
        }
        self.doc.next_comment = next;
    }

    fn load_notes(&mut self, rels: &Rels) {
        for (suffix, tag, endnote) in [("/footnotes", "footnote", false), ("/endnotes", "endnote", true)] {
            let Some((_, path, _)) = rels.values().find(|(t, _, _)| t.ends_with(suffix)) else { continue };
            let Some(x) = self.pkg.xml(path) else { continue };
            for f in x.kids(tag) {
                if f.attr("w:type").map(|t| t != "normal").unwrap_or(false) {
                    continue;
                }
                let id = f.attr("w:id").unwrap_or("").to_string();
                if endnote {
                    self.endnote_bodies.insert(id, f.clone());
                } else {
                    self.footnote_bodies.insert(id, f.clone());
                }
            }
        }
    }

    // ---------------------------------------------------------------- content

    fn blocks(&mut self, parent: &El, rels: &Rels, out: &mut Vec<Item>) {
        for e in parent.elems() {
            match e.local() {
                "p" => self.paragraph(e, rels, out),
                "tbl" => {
                    let t = self.table(e, rels);
                    out.push(Item::Block(Block::Table(t)));
                }
                "sdt" => {
                    let gallery = e.child("sdtPr").and_then(|p| p.find("docPartGallery")).and_then(|g| g.attr("w:val")).unwrap_or("");
                    if gallery.contains("Table of Contents") {
                        let mut instrs = Vec::new();
                        e.find_all("instrText", &mut instrs);
                        let s: String = instrs.iter().map(|i| i.text()).collect();
                        out.push(Item::Block(Block::Toc(toc_from_instr(&s))));
                    } else if let Some(c) = e.child("sdtContent") {
                        self.blocks(c, rels, out);
                    }
                }
                "customXml" | "smartTag" => self.blocks(e, rels, out),
                "AlternateContent" => {
                    if let Some(c) = e.child("Choice").or_else(|| e.child("Fallback")) {
                        self.blocks(c, rels, out);
                    }
                }
                "bookmarkStart" => {
                    if let Some(n) = e.attr("w:name").and_then(|n| n.strip_prefix("_WayTypeTab_")).and_then(|n| n.parse().ok()) {
                        self.pending_tab = Some(n);
                    }
                }
                _ => {}
            }
        }
    }

    fn plain_blocks(&mut self, parent: &El, rels: &Rels) -> Vec<Block> {
        let mut items = Vec::new();
        self.blocks(parent, rels, &mut items);
        let mut v: Vec<Block> = items.into_iter().filter_map(|i| if let Item::Block(b) = i { Some(b) } else { None }).collect();
        if !matches!(v.last(), Some(Block::Para(_))) {
            v.push(Block::Para(Paragraph::new(StyleId::Normal)));
        }
        v
    }

    fn paragraph(&mut self, el: &El, rels: &Rels, out: &mut Vec<Item>) {
        let ppr = el.child("pPr");
        let style_raw = ppr.and_then(|p| p.val("pStyle")).map(|s| s.to_string()).unwrap_or_else(|| self.default_para.clone());
        let sid = self.map_style(&style_raw);
        let mut p = Paragraph::new(sid);
        // formatting from a custom style beyond the mapped built-in one
        let (sc, sp) = self.resolved_style(&style_raw);
        let base = self.builtin_id(sid).unwrap_or_else(|| self.default_para.clone());
        let (bc, bp) = self.resolved_style(&base);
        let extra_c = diff_char(&sc, &bc);
        let extra_p = diff_para(&sp, &bp);
        let direct = ppr.map(|x| self.para_props(x)).unwrap_or_default();
        p.props = extra_p.merged(&direct);
        // numbering
        let num = ppr
            .and_then(|x| x.child("numPr"))
            .and_then(|np| np.val("numId").map(|n| (n.to_string(), np.val("ilvl").and_then(|v| v.parse::<u8>().ok()).unwrap_or(0))))
            .or_else(|| self.style_chain(&style_raw).iter().rev().find_map(|s| self.num_style.iter().find(|(k, _)| self.styles.get(*k).map(|x| x.name == s.name).unwrap_or(false)).map(|(_, v)| v.clone())));
        if let Some((nid, lvl)) = num {
            if let Some(list) = self.list_for(&nid) {
                p.list = Some(ListItem { list, level: lvl.min(8), checked: false });
                // drop indents that equal our list defaults
                let def_left = 36.0 + 36.0 * lvl as f32;
                let li = self.num_levels.get(&nid).and_then(|v| v.get(lvl as usize)).cloned();
                let left = p.props.indent_left.or(li.as_ref().and_then(|l| l.left));
                let first = p.props.indent_first.or(li.as_ref().and_then(|l| l.hanging.map(|h| -h)));
                p.props.indent_left = left.filter(|v| (v - def_left).abs() > 1.0);
                p.props.indent_first = first.filter(|v| (v + 18.0).abs() > 1.0);
            }
        }
        if let Some(r) = ppr.and_then(|x| x.child("rPr")) {
            p.mark = extra_c.merged(&self.char_props(r));
        }
        self.cur_para = p.id;
        let was_toc = self.fields.iter().any(|f| f.toc);
        let ctx = RunCtx { style_char: extra_c, link: None, rev: None };
        self.content(el, rels, &mut p, &ctx);
        let in_toc = was_toc || self.fields.iter().any(|f| f.toc) || self.in_toc_para;
        self.in_toc_para = false;
        p.normalize();
        if let Some(n) = self.pending_tab.take() {
            out.push(Item::TabMark(n));
        }
        let sect = ppr.and_then(|x| x.child("sectPr"));
        if let Some(t) = self.toc_pending.take() {
            out.push(Item::Block(Block::Toc(t)));
        }
        let empty_marker = sect.is_some() && p.runs.is_empty() && p.list.is_none();
        if !in_toc && !empty_marker {
            out.push(Item::Block(Block::Para(p)));
        }
        if let Some(s) = sect {
            let (sec, kind) = self.section(s, rels);
            out.push(Item::SectEnd(sec, kind));
        }
    }

    fn field_link(&self) -> Option<String> {
        self.fields.iter().rev().find_map(|f| f.link.clone())
    }

    fn skipping(&self) -> bool {
        self.fields.iter().any(|f| !f.result || f.suppress || f.toc)
    }

    fn push_text(&mut self, p: &mut Paragraph, text: &str, props: &CharProps, ctx: &RunCtx) {
        if text.is_empty() || self.skipping() {
            return;
        }
        let link = ctx.link.clone().or_else(|| self.field_link());
        p.runs.push(Run { text: text.to_string(), props: props.clone(), link, inline: None, comments: self.open_comments.clone(), rev: ctx.rev.clone() });
    }

    fn push_obj(&mut self, p: &mut Paragraph, inl: Inline, props: &CharProps, ctx: &RunCtx) {
        let link = ctx.link.clone().or_else(|| self.field_link());
        p.runs.push(Run { text: OBJ.to_string(), props: props.clone(), link, inline: Some(Box::new(inl)), comments: self.open_comments.clone(), rev: ctx.rev.clone() });
    }

    fn content(&mut self, el: &El, rels: &Rels, p: &mut Paragraph, ctx: &RunCtx) {
        for e in el.elems() {
            match e.local() {
                "r" => self.run(e, rels, p, ctx),
                "hyperlink" => {
                    let mut c = ctx.clone();
                    if let Some(rid) = e.attr("r:id") {
                        if let Some((_, t, _)) = rels.get(rid) {
                            let anchor = e.attr("w:anchor").map(|a| format!("#{a}")).unwrap_or_default();
                            c.link = Some(format!("{t}{anchor}"));
                        }
                    } else if let Some(a) = e.attr("w:anchor") {
                        c.link = Some(format!("#bookmark={a}"));
                    }
                    self.content(e, rels, p, &c);
                }
                "ins" | "del" | "moveTo" | "moveFrom" => {
                    let mut c = ctx.clone();
                    let kind = if matches!(e.local(), "ins" | "moveTo") { RevKind::Insert } else { RevKind::Delete };
                    let id = self.doc.next_rev;
                    self.doc.next_rev += 1;
                    c.rev = Some(Revision { id, kind, author: e.attr("w:author").unwrap_or("").to_string(), date: e.attr("w:date").unwrap_or("").to_string() });
                    self.content(e, rels, p, &c);
                }
                "smartTag" | "customXml" | "dir" | "bdo" => self.content(e, rels, p, ctx),
                "sdt" => {
                    if let Some(c) = e.child("sdtContent") {
                        self.content(c, rels, p, ctx);
                    }
                }
                "fldSimple" => {
                    let instr = e.attr("w:instr").unwrap_or("").trim().to_string();
                    let kw = instr.split_whitespace().next().unwrap_or("").to_uppercase();
                    let props = ctx.style_char.clone();
                    match kw.as_str() {
                        "PAGE" => self.push_obj(p, Inline::PageNumber, &props, ctx),
                        "NUMPAGES" | "SECTIONPAGES" => self.push_obj(p, Inline::PageCount, &props, ctx),
                        "HYPERLINK" => {
                            let mut c = ctx.clone();
                            c.link = hyperlink_target(&instr);
                            self.content(e, rels, p, &c);
                        }
                        "TOC" => {
                            self.toc_pending = Some(toc_from_instr(&instr));
                            self.in_toc_para = true;
                        }
                        _ => self.content(e, rels, p, ctx),
                    }
                }
                "bookmarkStart" => {
                    let name = e.attr("w:name").unwrap_or("").to_string();
                    if let Some(n) = name.strip_prefix("_WayTypeTab_").and_then(|n| n.parse().ok()) {
                        self.pending_tab = Some(n);
                    } else if !name.is_empty() {
                        self.bm_para.insert(name.clone(), self.cur_para);
                        if !name.starts_with('_') {
                            self.push_obj(p, Inline::Bookmark(name), &CharProps::default(), ctx);
                        }
                    }
                }
                "commentRangeStart" => {
                    if let Some(id) = e.attr("w:id").and_then(|i| self.comment_map.get(i)).copied() {
                        if !self.open_comments.contains(&id) {
                            self.open_comments.push(id);
                        }
                    }
                }
                "commentRangeEnd" => {
                    if let Some(id) = e.attr("w:id").and_then(|i| self.comment_map.get(i)).copied() {
                        self.open_comments.retain(|x| *x != id);
                    }
                }
                "oMath" | "oMathPara" => {
                    let mut ts = Vec::new();
                    e.find_all("t", &mut ts);
                    let s: String = ts.iter().map(|t| t.text()).collect();
                    if !s.trim().is_empty() {
                        let props = ctx.style_char.clone();
                        self.push_obj(p, Inline::Equation(s.trim().to_string()), &props, ctx);
                    }
                }
                "AlternateContent" => {
                    if let Some(c) = e.child("Choice").or_else(|| e.child("Fallback")) {
                        self.content(c, rels, p, ctx);
                    }
                }
                _ => {}
            }
        }
    }

    fn run(&mut self, r: &El, rels: &Rels, p: &mut Paragraph, ctx: &RunCtx) {
        let rpr = r.child("rPr");
        let rstyle = rpr.and_then(|x| x.val("rStyle")).map(|s| s.to_string());
        let mut props = ctx.style_char.clone();
        let in_link = ctx.link.is_some() || self.field_link().is_some();
        if let Some(rs) = &rstyle {
            let is_link_style = rs.to_lowercase().contains("hyperlink") || self.styles.get(rs).map(|s| s.name.to_lowercase().contains("hyperlink")).unwrap_or(false);
            if !(is_link_style || rs.contains("FootnoteReference") || rs.contains("EndnoteReference")) {
                props = props.merged(&self.char_style(rs));
            }
        }
        if let Some(x) = rpr {
            props = props.merged(&self.char_props(x));
        }
        if in_link {
            if matches!(props.color, Some(Rgb(0x11, 0x55, 0xCC)) | Some(Rgb(0x05, 0x63, 0xC1)) | Some(Rgb(0, 0, 0xFF))) {
                props.color = None;
            }
            if props.underline == Some(true) {
                props.underline = None;
            }
        }
        let deleted = matches!(ctx.rev, Some(Revision { kind: RevKind::Delete, .. }));
        let mut buf = String::new();
        for e in r.elems() {
            match e.local() {
                "t" => {
                    if !deleted {
                        buf.push_str(&e.text());
                    }
                }
                "delText" => {
                    if deleted {
                        buf.push_str(&e.text());
                    }
                }
                "tab" | "ptab" => buf.push('\t'),
                "br" => match e.attr("w:type") {
                    Some("page") => {
                        self.flush(p, &mut buf, &props, ctx);
                        if !self.skipping() {
                            self.push_obj(p, Inline::PageBreak, &props, ctx);
                        }
                    }
                    Some("column") => {
                        self.flush(p, &mut buf, &props, ctx);
                        if !self.skipping() {
                            self.push_obj(p, Inline::ColumnBreak, &props, ctx);
                        }
                    }
                    _ => buf.push('\u{b}'),
                },
                "cr" => buf.push('\u{b}'),
                "noBreakHyphen" => buf.push('\u{2011}'),
                "sym" => {
                    if let Some(c) = e.attr("w:char").and_then(|h| u32::from_str_radix(h, 16).ok()) {
                        let c = if (0xF000..0xF100).contains(&c) { c - 0xF000 } else { c };
                        if let Some(ch) = char::from_u32(c).filter(|ch| !ch.is_control()) {
                            buf.push(ch);
                        }
                    }
                }
                "fldChar" => {
                    self.flush(p, &mut buf, &props, ctx);
                    match e.attr("w:fldCharType") {
                        Some("begin") => self.fields.push(Field { instr: String::new(), result: false, suppress: false, link: None, toc: false }),
                        Some("separate") => {
                            if let Some(f) = self.fields.last_mut() {
                                f.result = true;
                                let instr = f.instr.trim().to_string();
                                let kw = instr.split_whitespace().next().unwrap_or("").to_uppercase();
                                match kw.as_str() {
                                    "PAGE" | "NUMPAGES" | "SECTIONPAGES" => {
                                        f.suppress = true;
                                        let inl = if kw == "PAGE" { Inline::PageNumber } else { Inline::PageCount };
                                        let link = ctx.link.clone();
                                        p.runs.push(Run { text: OBJ.to_string(), props: props.clone(), link, inline: Some(Box::new(inl)), comments: self.open_comments.clone(), rev: ctx.rev.clone() });
                                    }
                                    "HYPERLINK" => f.link = hyperlink_target(&instr),
                                    "TOC" => {
                                        f.toc = true;
                                        self.toc_pending = Some(toc_from_instr(&instr));
                                    }
                                    _ => {}
                                }
                            }
                        }
                        Some("end") => {
                            if let Some(f) = self.fields.pop() {
                                if f.toc {
                                    self.in_toc_para = true;
                                }
                                if !f.result {
                                    // field without a result part: honour PAGE etc.
                                    let kw = f.instr.split_whitespace().next().unwrap_or("").to_uppercase();
                                    if kw == "PAGE" || kw == "NUMPAGES" {
                                        let inl = if kw == "PAGE" { Inline::PageNumber } else { Inline::PageCount };
                                        self.push_obj(p, inl, &props, ctx);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                "instrText" => {
                    if let Some(f) = self.fields.last_mut() {
                        if !f.result {
                            f.instr.push_str(&e.text());
                        }
                    }
                }
                "footnoteReference" | "endnoteReference" => {
                    self.flush(p, &mut buf, &props, ctx);
                    let endnote = e.is("endnoteReference");
                    let did = e.attr("w:id").unwrap_or("").to_string();
                    let n = self.doc.next_footnote;
                    self.doc.next_footnote += 1;
                    self.note_refs.push((n, did, endnote));
                    let mut fp = props.clone();
                    fp.vert = None;
                    self.push_obj(p, Inline::FootnoteRef(n), &fp, ctx);
                }
                "drawing" => {
                    self.flush(p, &mut buf, &props, ctx);
                    if let Some(d) = e.child("inline").or_else(|| e.child("anchor")) {
                        if let Some(img) = self.image(d, rels) {
                            if !self.skipping() {
                                self.push_obj(p, Inline::Image(img), &props, ctx);
                            }
                        }
                    }
                }
                "pict" | "object" => {
                    self.flush(p, &mut buf, &props, ctx);
                    let hr = e.elems().any(|c| c.attr("o:hr") == Some("t"));
                    if hr {
                        self.push_obj(p, Inline::HRule, &CharProps::default(), ctx);
                    } else if let Some(img) = self.vml_image(e, rels) {
                        self.push_obj(p, Inline::Image(img), &props, ctx);
                    }
                }
                "AlternateContent" => {
                    self.flush(p, &mut buf, &props, ctx);
                    // prefer a picture in the fallback over an unsupported shape
                    let choice = e.child("Choice");
                    let has_pic = choice.map(|c| c.find("blip").is_some()).unwrap_or(false);
                    let pick = if has_pic { choice } else { e.child("Fallback").or(choice) };
                    if let Some(c) = pick {
                        let wrapper = El { name: "w:r".into(), attrs: vec![], children: c.children.clone().into_iter().chain(r.child("rPr").cloned().map(Node::El)).collect() };
                        self.run(&wrapper, rels, p, ctx);
                    }
                }
                _ => {}
            }
        }
        self.flush(p, &mut buf, &props, ctx);
    }

    fn flush(&mut self, p: &mut Paragraph, buf: &mut String, props: &CharProps, ctx: &RunCtx) {
        if !buf.is_empty() {
            let t = std::mem::take(buf);
            self.push_text(p, &t, props, ctx);
        }
    }

    fn add_image_part(&mut self, path: &str) -> Option<(String, u32, u32)> {
        if let Some(v) = self.img_cache.get(path) {
            return Some(v.clone());
        }
        let bytes = self.pkg.get(path)?.to_vec();
        let r = self.doc.add_image(bytes)?;
        self.img_cache.insert(path.to_string(), r.clone());
        Some(r)
    }

    fn image(&mut self, d: &El, rels: &Rels) -> Option<ImageObj> {
        let blip = d.find("blip")?;
        let rid = blip.attr("r:embed")?;
        let (_, path, ext) = rels.get(rid)?.clone();
        if ext {
            return None;
        }
        let (key, pw, ph) = self.add_image_part(&path)?;
        let extent = d.child("extent");
        let w = extent.and_then(|e| e.attr_f("cx")).map(|v| v / EMU).filter(|v| *v > 0.5).unwrap_or(pw as f32 * 0.75);
        let h = extent.and_then(|e| e.attr_f("cy")).map(|v| v / EMU).filter(|v| *v > 0.5).unwrap_or(ph as f32 * 0.75);
        let mut o = ImageObj::new(key.clone(), w, h);
        if let Some(dp) = d.child("docPr") {
            o.alt_text = dp.attr("descr").unwrap_or("").to_string();
            o.alt_title = dp.attr("title").unwrap_or("").to_string();
            if let Some(orig) = dp.attr("name").and_then(|n| n.strip_prefix("wt:")) {
                self.img_names.insert(key.clone(), orig.to_string());
            }
        }
        if let Some(sr) = d.find("srcRect") {
            let f = |n: &str| sr.attr_f(n).map(|v| (v / 100000.0).clamp(0.0, 0.95)).unwrap_or(0.0);
            o.crop = [f("l"), f("t"), f("r"), f("b")];
        }
        if let Some(rot) = d.find("xfrm").and_then(|x| x.attr_f("rot")) {
            o.rotation = rot / 60000.0;
        }
        if let Some(a) = blip.find("alphaModFix").and_then(|a| a.attr_f("amt")) {
            o.opacity = (a / 100000.0).clamp(0.0, 1.0);
        }
        if blip.find("grayscl").is_some() {
            o.recolor = Recolor::Grayscale;
        }
        if let Some(l) = blip.find("lum") {
            o.brightness = l.attr_f("bright").map(|v| v / 100000.0).unwrap_or(0.0);
            o.contrast = l.attr_f("contrast").map(|v| v / 100000.0).unwrap_or(0.0);
        }
        if d.is("anchor") {
            let behind = matches!(d.attr("behindDoc"), Some("1") | Some("true"));
            o.wrap = if d.child("wrapNone").is_some() {
                if behind { Wrap::Behind } else { Wrap::InFront }
            } else if d.child("wrapTopAndBottom").is_some() {
                Wrap::BreakText
            } else {
                Wrap::WrapText
            };
            let off = |n: &str| d.child(n).and_then(|p| p.child("posOffset")).and_then(|o| o.text().trim().parse::<f32>().ok()).map(|v| v / EMU).unwrap_or(0.0);
            o.offset = (off("positionH"), off("positionV"));
            o.margin = d.attr_f("distL").map(|v| v / EMU).unwrap_or(9.0);
        }
        Some(o)
    }

    fn vml_image(&mut self, e: &El, rels: &Rels) -> Option<ImageObj> {
        let id = e.find("imagedata")?;
        let rid = id.attr("r:id")?;
        let (_, path, ext) = rels.get(rid)?.clone();
        if ext {
            return None;
        }
        let (key, pw, ph) = self.add_image_part(&path)?;
        // style="width:123pt;height:45pt"
        let style = e.find("shape").and_then(|s| s.attr("style")).unwrap_or("");
        let dim = |k: &str| {
            style.split(';').find_map(|kv| {
                let (a, b) = kv.split_once(':')?;
                if a.trim() != k {
                    return None;
                }
                let b = b.trim();
                if let Some(v) = b.strip_suffix("pt") {
                    v.parse::<f32>().ok()
                } else if let Some(v) = b.strip_suffix("in") {
                    v.parse::<f32>().ok().map(|x| x * 72.0)
                } else if let Some(v) = b.strip_suffix("px") {
                    v.parse::<f32>().ok().map(|x| x * 0.75)
                } else {
                    None
                }
            })
        };
        Some(ImageObj::new(key, dim("width").unwrap_or(pw as f32 * 0.75), dim("height").unwrap_or(ph as f32 * 0.75)))
    }

    fn table(&mut self, t: &El, rels: &Rels) -> Table {
        let tpr = t.child("tblPr");
        let mut widths: Vec<f32> = t.child("tblGrid").map(|g| g.kids("gridCol").map(|c| c.attr_f("w:w").unwrap_or(0.0) / 20.0).collect()).unwrap_or_default();
        struct Placed {
            r: usize,
            c: usize,
            span: usize,
            cont: bool,
            cell: Cell,
        }
        let mut placed: Vec<Placed> = Vec::new();
        let mut rows_meta: Vec<(f32, bool)> = Vec::new();
        let mut cell_border: Option<(f32, Rgb)> = None;
        let mut rows_el: Vec<&El> = Vec::new();
        fn collect_rows<'x>(e: &'x El, out: &mut Vec<&'x El>) {
            for c in e.elems() {
                match c.local() {
                    "tr" => out.push(c),
                    "sdt" => {
                        if let Some(sc) = c.child("sdtContent") {
                            collect_rows(sc, out);
                        }
                    }
                    "customXml" => collect_rows(c, out),
                    _ => {}
                }
            }
        }
        collect_rows(t, &mut rows_el);
        for (r, tr) in rows_el.iter().enumerate() {
            let trpr = tr.child("trPr");
            let h = trpr.and_then(|x| x.child("trHeight")).and_then(|x| x.attr_f("w:val")).map(|v| v / 20.0).unwrap_or(0.0);
            let header = trpr.map(|x| x.flag("tblHeader").unwrap_or(false)).unwrap_or(false);
            rows_meta.push((h, header));
            let mut col = trpr.and_then(|x| x.child("gridBefore")).and_then(|g| g.attr_f("w:val")).map(|v| v as usize).unwrap_or(0);
            let mut tcs: Vec<&El> = Vec::new();
            fn collect_cells<'x>(e: &'x El, out: &mut Vec<&'x El>) {
                for c in e.elems() {
                    match c.local() {
                        "tc" => out.push(c),
                        "sdt" => {
                            if let Some(sc) = c.child("sdtContent") {
                                collect_cells(sc, out);
                            }
                        }
                        "customXml" => collect_cells(c, out),
                        _ => {}
                    }
                }
            }
            collect_cells(tr, &mut tcs);
            for tc in tcs {
                let tcpr = tc.child("tcPr");
                let span = tcpr.and_then(|x| x.val("gridSpan")).and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).max(1);
                let vm = tcpr.and_then(|x| x.child("vMerge"));
                let cont = vm.map(|v| v.attr("w:val").map(|x| x == "continue").unwrap_or(true)).unwrap_or(false);
                let mut cell = Cell::default();
                if let Some(x) = tcpr {
                    cell.bg = x.child("shd").and_then(|s| hex_color(s.attr("w:fill"))).filter(|c| *c != Rgb::WHITE);
                    cell.v_align = match x.val("vAlign") {
                        Some("center") => VAlign::Middle,
                        Some("bottom") => VAlign::Bottom,
                        _ => VAlign::Top,
                    };
                    if cell_border.is_none() {
                        if let Some(b) = x.child("tcBorders").and_then(|b| b.child("top").or_else(|| b.child("left"))) {
                            if !matches!(b.attr("w:val"), Some("nil") | Some("none")) {
                                cell_border = Some((b.attr_f("w:sz").map(|s| s / 8.0).unwrap_or(1.0), hex_color(b.attr("w:color")).unwrap_or(Rgb::BLACK)));
                            } else {
                                cell_border = Some((0.0, Rgb::BLACK));
                            }
                        }
                    }
                    if widths.len() < col + span {
                        if let Some(w) = x.child("tcW").and_then(|w| w.attr_f("w:w")).filter(|_| x.child("tcW").and_then(|w| w.attr("w:type")) == Some("dxa")) {
                            while widths.len() < col + span {
                                widths.push(w / 20.0 / span as f32);
                            }
                        }
                    }
                }
                if !cont {
                    cell.blocks = self.plain_blocks(tc, rels);
                }
                cell.col_span = span as u16;
                placed.push(Placed { r, c: col, span, cont, cell });
                col += span;
            }
        }
        let nrows = rows_el.len().max(1);
        let ncols = placed.iter().map(|p| p.c + p.span).max().unwrap_or(1).max(widths.len()).max(1);
        while widths.len() < ncols {
            widths.push(widths.last().copied().unwrap_or(72.0));
        }
        widths.truncate(ncols);
        for w in widths.iter_mut() {
            if *w < 9.0 {
                *w = 72.0;
            }
        }
        let mut tb = Table::new(nrows, ncols, widths.iter().sum());
        tb.col_widths = widths;
        for (r, (h, _)) in rows_meta.iter().enumerate() {
            tb.rows[r].min_height = *h;
        }
        tb.pinned_header_rows = rows_meta.iter().take_while(|(_, h)| *h).count() as u16;
        for pl in placed {
            if pl.c >= ncols || pl.r >= nrows {
                continue;
            }
            if pl.cont {
                // extend the origin above
                let mut rr = pl.r;
                while rr > 0 {
                    rr -= 1;
                    let c = &tb.rows[rr].cells[pl.c];
                    if !c.covered {
                        break;
                    }
                }
                if !tb.rows[rr].cells[pl.c].covered {
                    tb.rows[rr].cells[pl.c].row_span = (pl.r - rr + 1) as u16;
                }
                for cc in pl.c..(pl.c + pl.span).min(ncols) {
                    tb.rows[pl.r].cells[cc] = Cell { covered: true, ..Cell::default() };
                }
            } else {
                for cc in pl.c + 1..(pl.c + pl.span).min(ncols) {
                    tb.rows[pl.r].cells[cc] = Cell { covered: true, ..Cell::default() };
                }
                tb.rows[pl.r].cells[pl.c] = pl.cell;
            }
        }
        if let Some(x) = tpr {
            tb.align = match x.val("jc") {
                Some("center") => Align::Center,
                Some("right") | Some("end") => Align::Right,
                _ => Align::Left,
            };
            tb.indent = x.child("tblInd").and_then(|i| i.attr_f("w:w")).map(|v| v / 20.0).unwrap_or(0.0).max(0.0);
            if let Some(b) = x.child("tblBorders").and_then(|b| b.child("top").or_else(|| b.child("insideH"))) {
                if matches!(b.attr("w:val"), Some("nil") | Some("none")) {
                    tb.border_width = 0.0;
                } else {
                    tb.border_width = b.attr_f("w:sz").map(|s| s / 8.0).unwrap_or(1.0);
                    tb.border_color = hex_color(b.attr("w:color")).unwrap_or(Rgb::BLACK);
                }
            } else if let Some((w, c)) = cell_border {
                tb.border_width = w;
                tb.border_color = c;
            } else {
                // borders from the table style chain; Word's "Normal Table" has none
                let from_style = x.val("tblStyle").and_then(|id| {
                    self.style_chain(id).iter().rev().find_map(|st| st.tblpr.as_ref().and_then(|tp| tp.child("tblBorders")).and_then(|b| b.child("top").or_else(|| b.child("insideH"))).cloned())
                });
                match from_style {
                    Some(b) if !matches!(b.attr("w:val"), Some("nil") | Some("none")) => {
                        tb.border_width = b.attr_f("w:sz").map(|s| s / 8.0).unwrap_or(1.0);
                        tb.border_color = hex_color(b.attr("w:color")).unwrap_or(Rgb::BLACK);
                    }
                    _ => tb.border_width = 0.0,
                }
            }
            if let Some(m) = x.child("tblCellMar").and_then(|m| m.child("left").or_else(|| m.child("start"))) {
                tb.cell_padding = m.attr_f("w:w").map(|v| v / 20.0).unwrap_or(5.0);
            }
        } else {
            let (w, c) = cell_border.unwrap_or((0.0, Rgb::BLACK));
            tb.border_width = w;
            tb.border_color = c;
        }
        tb
    }

    fn hf_part(&mut self, rels: &Rels, rid: &str) -> Option<HeaderFooter> {
        let (_, path, _) = rels.get(rid)?.clone();
        let x = self.pkg.xml(&path)?;
        let prels = self.pkg.rels(&path);
        let saved_comments = std::mem::take(&mut self.open_comments);
        let blocks = self.plain_blocks(&x, &prels);
        self.open_comments = saved_comments;
        Some(HeaderFooter { blocks })
    }

    fn section(&mut self, s: &El, rels: &Rels) -> (Section, BreakKind) {
        let mut sec = Section::default();
        if let Some(pg) = s.child("pgSz") {
            let w = pg.attr_f("w:w").map(|v| v / 20.0).unwrap_or(612.0);
            let h = pg.attr_f("w:h").map(|v| v / 20.0).unwrap_or(792.0);
            sec.size = PageSize { w: w.min(h), h: w.max(h) };
            sec.landscape = pg.attr("w:orient") == Some("landscape") || w > h;
        }
        if let Some(m) = s.child("pgMar") {
            let g = |n: &str, d: f32| m.attr_f(n).map(|v| v.abs() / 20.0).unwrap_or(d);
            sec.margins = Margins { top: g("w:top", 72.0), bottom: g("w:bottom", 72.0), left: g("w:left", 72.0), right: g("w:right", 72.0) };
            sec.header_margin = g("w:header", 36.0);
            sec.footer_margin = g("w:footer", 36.0);
        }
        sec.different_first = s.flag("titlePg").unwrap_or(false);
        sec.page_start = s.child("pgNumType").and_then(|p| p.attr_f("w:start")).map(|v| v as u32);
        if let Some(c) = s.child("cols") {
            sec.columns = c.attr_f("w:num").map(|v| v as u8).unwrap_or(1).clamp(1, 3);
            sec.column_gap = c.attr_f("w:space").map(|v| v / 20.0).unwrap_or(36.0);
        }
        let mut has_h = false;
        let mut has_f = false;
        for (tag, header) in [("headerReference", true), ("footerReference", false)] {
            for r in s.kids(tag) {
                let Some(rid) = r.attr("r:id") else { continue };
                let kind = match r.attr("w:type") {
                    Some("first") => HfKind::First,
                    Some("even") => continue,
                    _ => HfKind::Default,
                };
                if let Some(hf) = self.hf_part(rels, rid) {
                    *sec.hf_mut(header, kind) = Some(hf);
                    if kind == HfKind::Default {
                        if header {
                            has_h = true;
                        } else {
                            has_f = true;
                        }
                    }
                }
            }
        }
        sec.header_linked = !has_h;
        sec.footer_linked = !has_f;
        let kind = if s.val("type") == Some("continuous") { BreakKind::Continuous } else { BreakKind::NextPage };
        (sec, kind)
    }

    fn note_blocks(&mut self, el: &El, rels: &Rels) -> Vec<Block> {
        let mut blocks = self.plain_blocks(el, rels);
        // strip the leading space that follows the footnote mark
        if let Some(Block::Para(p)) = blocks.first_mut() {
            if let Some(r) = p.runs.first_mut() {
                if r.inline.is_none() && r.text.starts_with(' ') {
                    r.text.remove(0);
                }
            }
            p.runs.retain(|r| !(r.inline.is_none() && r.text.is_empty()));
        }
        blocks
    }
}

fn hyperlink_target(instr: &str) -> Option<String> {
    let rest = instr.trim().strip_prefix("HYPERLINK").or_else(|| instr.trim().strip_prefix("hyperlink"))?.trim();
    let local = rest.contains("\\l");
    let q: Vec<&str> = rest.split('"').collect();
    let target = q.get(1).map(|s| s.to_string()).unwrap_or_else(|| rest.split_whitespace().next().unwrap_or("").to_string());
    if target.is_empty() {
        return None;
    }
    Some(if local { format!("#bookmark={target}") } else { target })
}

fn toc_from_instr(instr: &str) -> Toc {
    let mut levels = 3u8;
    if let Some(i) = instr.find("\\o") {
        let q: Vec<&str> = instr[i..].split('"').collect();
        if let Some(r) = q.get(1) {
            if let Some((_, b)) = r.split_once('-') {
                levels = b.trim().parse().unwrap_or(3);
            }
        }
    }
    let links = instr.contains("\\h");
    Toc { id: new_id(), style: if links { TocStyle::Links } else { TocStyle::PlainNumbers }, show_numbers: !links, show_links: links, levels: levels.clamp(1, 6) }
}

fn find_payload(pkg: &Pkg) -> Option<Payload> {
    let mut names: Vec<&String> = pkg.files.keys().filter(|k| k.starts_with("customxml/item") && !k.contains("props") && k.ends_with(".xml")).collect();
    names.sort();
    for n in names {
        let s = crate::io::xml::decode(pkg.files.get(n)?);
        if !s.contains(PAYLOAD_NS) {
            continue;
        }
        let x = parse(&s).ok()?;
        if let Ok(p) = serde_json::from_str::<Payload>(&x.text()) {
            return Some(p);
        }
    }
    None
}

fn from_payload(pl: Payload, pkg: &Pkg) -> Document {
    let mut doc = Document::new();
    doc.title = pl.title;
    doc.tabs = pl.tabs;
    doc.styles = pl.styles;
    doc.lists = pl.lists;
    doc.comments = pl.comments;
    doc.citations = pl.citations;
    doc.citation_format = pl.citation_format;
    doc.page_color = pl.page_color;
    doc.pageless = pl.pageless;
    doc.watermark = pl.watermark;
    doc.next_footnote = pl.next_footnote;
    doc.next_comment = pl.next_comment;
    doc.next_rev = pl.next_rev;
    for (k, m) in pl.media {
        if let Some(b) = pkg.get(&m.path) {
            doc.images.insert(k, ImageData { bytes: Arc::new(b.to_vec()), mime: m.mime, px: (m.w, m.h) });
        }
    }
    if doc.tabs.is_empty() {
        doc.tabs.push(DocTab::new("Tab 1"));
    }
    doc
}

fn collect_sources(blocks: &[Block], out: &mut HashMap<String, ImageSource>) {
    crate::model::ops::for_each_para(blocks, &mut |p: &Paragraph| {
        for r in &p.runs {
            if let Some(Inline::Image(i)) = r.inline.as_deref() {
                if i.source != ImageSource::Raster {
                    out.insert(i.key.clone(), i.source.clone());
                }
            }
        }
    });
}

pub fn read(bytes: &[u8]) -> Res<Document> {
    let pkg = Pkg::open(bytes)?;
    let main = pkg
        .rels("")
        .into_iter()
        .find(|(_, (t, _, _))| t.ends_with("/officeDocument"))
        .map(|(_, (_, p, _))| p)
        .unwrap_or_else(|| "word/document.xml".into());
    let doc_bytes = pkg.get(&main).ok_or("This .docx has no main document part.")?;
    let payload = find_payload(&pkg);
    if let Some(pl) = &payload {
        if pl.hash == format!("{:016x}", fnv64(doc_bytes)) {
            return Ok(from_payload(find_payload(&pkg).unwrap(), &pkg));
        }
    }
    let root = parse(&crate::io::xml::decode(doc_bytes))?;
    let rels = pkg.rels(&main);
    let mut rd = Rd::new(&pkg);
    rd.load_theme(&rels);
    rd.load_styles(&rels);
    rd.load_numbering(&rels);
    rd.load_comments(&rels);
    rd.load_notes(&rels);
    if let Some(c) = root.child("background").and_then(|b| hex_color(b.attr("w:color"))) {
        rd.doc.page_color = c;
    }
    let body = root.child("body").ok_or("This .docx has no document body.")?;
    let mut items = Vec::new();
    rd.blocks(body, &rels, &mut items);
    let final_sec = body.child("sectPr").map(|s| rd.section(s, &rels)).unwrap_or((Section::default(), BreakKind::NextPage));

    // sections
    let mut ends: Vec<(Section, BreakKind)> = items.iter().filter_map(|i| if let Item::SectEnd(s, k) = i { Some((s.clone(), *k)) } else { None }).collect();
    ends.push(final_sec);
    let mut flat: Vec<Block> = Vec::new();
    let mut marks: Vec<(usize, usize)> = Vec::new();
    let mut k = 0;
    for it in items {
        match it {
            Item::Block(b) => flat.push(b),
            Item::SectEnd(..) => {
                k += 1;
                if let Some((s, kind)) = ends.get(k) {
                    flat.push(Block::SectionBreak(SectionBreak { kind: *kind, section: s.clone() }));
                }
            }
            Item::TabMark(n) => marks.push((flat.len(), n)),
        }
    }
    let first_section = ends[0].0.clone();
    // split into tabs
    let mut tabs: Vec<DocTab> = Vec::new();
    let mut tab_ns: Vec<usize> = Vec::new();
    let splits: Vec<(usize, usize)> = marks.into_iter().filter(|(i, n)| *n > 0 || *i > 0).collect();
    let mut cur = DocTab::new("Tab 1");
    cur.first_section = first_section;
    let mut cur_n = 0usize;
    let mut cur_sec = cur.first_section.clone();
    let mut idx = 0usize;
    let mut split_iter = splits.into_iter().peekable();
    // DocTab::new starts with an empty paragraph; drop it before the first real block
    cur.blocks.clear();
    let mut idx_fresh = false;
    for b in flat {
        while let Some((at, n)) = split_iter.peek().copied() {
            if at > idx {
                break;
            }
            split_iter.next();
            if n == 0 {
                continue;
            }
            // the section break right before a tab boundary opens the new tab
            let mut next_first = cur_sec.clone();
            if let Some(Block::SectionBreak(sb)) = cur.blocks.last() {
                next_first = sb.section.clone();
                cur.blocks.pop();
            }
            tabs.push(std::mem::replace(&mut cur, DocTab::new(&format!("Tab {}", n + 1))));
            tab_ns.push(cur_n);
            cur.first_section = next_first;
            cur_n = n;
            idx_fresh = true;
        }
        if let Block::SectionBreak(sb) = &b {
            cur_sec = sb.section.clone();
        }
        if idx_fresh {
            cur.blocks.clear();
            idx_fresh = false;
        }
        cur.blocks.push(b);
        idx += 1;
    }
    tabs.push(cur);
    tab_ns.push(cur_n);
    for t in &mut tabs {
        if t.blocks.is_empty() {
            t.blocks.push(Block::Para(Paragraph::new(StyleId::Normal)));
        }
    }

    // footnotes / endnotes
    let refs = std::mem::take(&mut rd.note_refs);
    let fn_path = rels.values().find(|(t, _, _)| t.ends_with("/footnotes")).map(|(_, p, _)| p.clone()).unwrap_or_default();
    let en_path = rels.values().find(|(t, _, _)| t.ends_with("/endnotes")).map(|(_, p, _)| p.clone()).unwrap_or_default();
    let fn_rels = pkg.rels(&fn_path);
    let en_rels = pkg.rels(&en_path);
    let mut bodies: HashMap<u32, Vec<Block>> = HashMap::new();
    for (n, did, endnote) in refs {
        let el = if endnote { rd.endnote_bodies.get(&did).cloned() } else { rd.footnote_bodies.get(&did).cloned() };
        if let Some(el) = el {
            let r = if endnote { &en_rels } else { &fn_rels };
            let saved = std::mem::take(&mut rd.open_comments);
            let b = rd.note_blocks(&el, r);
            rd.open_comments = saved;
            bodies.insert(n, b);
        }
    }
    for t in &mut tabs {
        let mut ns = Vec::new();
        crate::model::ops::for_each_para(&t.blocks, &mut |p: &Paragraph| {
            for r in &p.runs {
                if let Some(Inline::FootnoteRef(n)) = r.inline.as_deref() {
                    ns.push(*n);
                }
            }
        });
        for n in ns {
            if let Some(b) = bodies.remove(&n) {
                t.footnotes.insert(n, b);
            }
        }
    }

    // links to headings / bookmarks
    let bm = rd.bm_para.clone();
    let fix = |p: &mut Paragraph| {
        for r in &mut p.runs {
            if let Some(l) = &r.link {
                if let Some(name) = l.strip_prefix("#bookmark=") {
                    if let Some(id) = name.strip_prefix("_wt_h").and_then(|_| bm.get(name)) {
                        r.link = Some(format!("#heading={id}"));
                    } else if name.starts_with('_') {
                        if let Some(id) = bm.get(name) {
                            r.link = Some(format!("#heading={id}"));
                        }
                    }
                }
            }
        }
    };
    let mut fix = fix;
    for t in &mut tabs {
        crate::model::ops::for_each_para_mut(&mut t.blocks, &mut fix);
    }

    let mut doc = rd.doc;
    doc.tabs = tabs;
    // comment quotes
    let mut quotes: HashMap<u32, String> = HashMap::new();
    for t in &doc.tabs {
        crate::model::ops::for_each_para(&t.blocks, &mut |p: &Paragraph| {
            for r in &p.runs {
                for c in &r.comments {
                    if r.inline.is_none() {
                        quotes.entry(*c).or_default().push_str(&r.text);
                    }
                }
            }
        });
    }
    for c in &mut doc.comments {
        if let Some(q) = quotes.get(&c.id) {
            c.quote = q.chars().take(200).collect();
        }
    }
    if let Some(t) = pkg.xml("docProps/core.xml").and_then(|c| c.child("title").map(|t| t.text())) {
        if !t.trim().is_empty() {
            doc.title = t.trim().to_string();
        }
    }

    // WayType extras when the file was edited elsewhere
    if let Some(pl) = payload {
        doc.citations = pl.citations;
        doc.citation_format = pl.citation_format;
        doc.watermark = pl.watermark.clone();
        doc.pageless = pl.pageless;
        if let Some(wm) = &pl.watermark {
            if let Some(k) = &wm.image {
                if let Some(m) = pl.media.get(k) {
                    if let Some(b) = pkg.get(&m.path) {
                        doc.images.insert(k.clone(), ImageData { bytes: Arc::new(b.to_vec()), mime: m.mime.clone(), px: (m.w, m.h) });
                    }
                }
            }
        }
        for (i, t) in doc.tabs.iter_mut().enumerate() {
            let n = tab_ns.get(i).copied().unwrap_or(i);
            if let Some(src) = pl.tabs.get(n) {
                t.title = src.title.clone();
                t.emoji = src.emoji.clone();
                t.depth = src.depth;
            }
        }
        let mut sources = HashMap::new();
        for t in &pl.tabs {
            collect_sources(&t.blocks, &mut sources);
        }
        let names = rd.img_names.clone();
        for t in &mut doc.tabs {
            crate::model::ops::for_each_para_mut(&mut t.blocks, &mut |p: &mut Paragraph| {
                for r in &mut p.runs {
                    if let Some(Inline::Image(i)) = r.inline.as_deref_mut() {
                        if let Some(src) = names.get(&i.key).and_then(|orig| sources.get(orig)) {
                            i.source = src.clone();
                        }
                    }
                }
            });
        }
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Document {
        let mut d = Document::new();
        d.title = "Round trip".into();
        let mut h = Paragraph::with_text(StyleId::H1, "Heading one");
        h.props.align = Some(Align::Center);
        let mut p = Paragraph::with_text(StyleId::Normal, "Hello ");
        p.runs.push(Run { text: "bold link".into(), props: CharProps { bold: Some(true), ..Default::default() }, link: Some("https://example.com".into()), ..Default::default() });
        p.runs.push(Run::object(Inline::FootnoteRef(1), CharProps::default()));
        let list = d.new_list(ListKind::Numbered, 0);
        let mut li = Paragraph::with_text(StyleId::Normal, "item");
        li.list = Some(ListItem { list, level: 1, checked: false });
        let mut t = Table::new(2, 2, 400.0);
        t.rows[0].cells[0].blocks = vec![Block::Para(Paragraph::with_text(StyleId::Normal, "A1"))];
        t.rows[0].cells[0].col_span = 2;
        t.rows[0].cells[1].covered = true;
        d.tabs[0].blocks = vec![Block::Para(h), Block::Para(p), Block::Para(li), Block::Table(t), Block::Para(Paragraph::new(StyleId::Normal))];
        d.tabs[0].footnotes.insert(1, vec![Block::Para(Paragraph::with_text(StyleId::Normal, "A note"))]);
        d.next_footnote = 2;
        let mut t2 = DocTab::new("Second");
        t2.blocks = vec![Block::Para(Paragraph::with_text(StyleId::Normal, "In tab two"))];
        d.tabs.push(t2);
        d.comments.push(Comment { id: 1, author: "A".into(), date: "2026-12-07T08:00:00Z".into(), text: "note".into(), replies: vec![CommentReply { author: "B".into(), date: "2026-12-07T09:00:00Z".into(), text: "reply".into() }], resolved: false, quote: String::new() });
        if let Block::Para(p) = &mut d.tabs[0].blocks[1] {
            p.runs[0].comments = vec![1];
        }
        d
    }

    #[test]
    fn lossless_round_trip() {
        let d = sample();
        let bytes = write(&d).unwrap();
        let r = read(&bytes).unwrap();
        assert_eq!(r.tabs, d.tabs);
        assert_eq!(r.comments, d.comments);
        assert_eq!(r.title, d.title);
    }

    #[test]
    fn ooxml_fallback() {
        let d = sample();
        let bytes = write(&d).unwrap();
        // simulate an external edit: drop the payload
        let pkg = Pkg::open(&bytes).unwrap();
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in &pkg.files {
            if name.starts_with("customxml") {
                continue;
            }
            let n = if name == "[content_types].xml" { "[Content_Types].xml".to_string() } else { name.clone() };
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        let b = z.finish().unwrap().into_inner();
        let r = read(&b).unwrap();
        assert_eq!(r.tabs.len(), 2);
        let t0 = &r.tabs[0];
        let paras: Vec<&Paragraph> = t0.blocks.iter().filter_map(|b| b.as_para()).collect();
        assert_eq!(paras[0].style, StyleId::H1);
        assert_eq!(paras[0].plain_text(), "Heading one");
        assert_eq!(paras[0].props.align, Some(Align::Center));
        assert!(paras[1].runs.iter().any(|r| r.link.as_deref() == Some("https://example.com") && r.props.bold == Some(true)));
        assert!(paras[2].list.as_ref().map(|l| l.level) == Some(1));
        assert!(t0.blocks.iter().any(|b| matches!(b, Block::Table(t) if t.rows[0].cells[0].col_span == 2 && t.rows[0].cells[1].covered)));
        assert_eq!(t0.footnotes.len(), 1);
        assert_eq!(r.tabs[1].blocks[0].as_para().unwrap().plain_text(), "In tab two");
        assert_eq!(r.comments.len(), 1);
        assert_eq!(r.comments[0].replies.len(), 1);
        assert_eq!(r.comments[0].quote, "Hello ");
    }
}
