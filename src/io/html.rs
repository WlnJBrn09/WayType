//! HTML for the system clipboard (so rich text pastes into other apps).

use crate::model::*;

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// Font family names come from imported files: keep only characters that are inert in
/// both a CSS string and an HTML attribute.
fn css_font(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.')).collect()
}

fn css_char(rc: &ResolvedChar) -> String {
    let mut s = format!("font-family:'{}';font-size:{}pt;color:#{};", css_font(&rc.font), rc.size, rc.color.hex());
    if rc.bold {
        s.push_str("font-weight:700;");
    }
    if rc.italic {
        s.push_str("font-style:italic;");
    }
    let mut deco = Vec::new();
    if rc.underline {
        deco.push("underline");
    }
    if rc.strike {
        deco.push("line-through");
    }
    if !deco.is_empty() {
        s.push_str(&format!("text-decoration:{};", deco.join(" ")));
    }
    if let Some(h) = rc.highlight {
        s.push_str(&format!("background-color:#{};", h.hex()));
    }
    match rc.vert {
        VertAlign::Super => s.push_str("vertical-align:super;"),
        VertAlign::Sub => s.push_str("vertical-align:sub;"),
        _ => {}
    }
    s
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for ch in data.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if ch.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if ch.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

fn inline_html(doc: &Document, inl: &Inline, out: &mut String) {
    match inl {
        Inline::Image(img) => {
            if let Some(d) = doc.images.get(&img.key) {
                out.push_str(&format!(
                    "<img src=\"data:{};base64,{}\" width=\"{}\" height=\"{}\" alt=\"{}\">",
                    esc(&d.mime),
                    base64(&d.bytes),
                    (img.width / 0.75).round(),
                    (img.height / 0.75).round(),
                    esc(&img.alt_text)
                ));
            }
        }
        Inline::Equation(src) => out.push_str(&esc(&crate::equation::display_text(src))),
        Inline::FootnoteRef(n) => out.push_str(&format!("<sup>{n}</sup>")),
        Inline::HRule => out.push_str("<hr>"),
        _ => {}
    }
}

fn para_html(doc: &Document, p: &Paragraph, out: &mut String) {
    let rp = doc.resolve_para(p);
    // h1..h6; the document title is exported as a top-level heading
    let tag = match p.style.heading_level() {
        Some(l) => format!("h{}", l.clamp(1, 6)),
        None => "p".into(),
    };
    let align = match rp.align {
        Align::Center => "center",
        Align::Right => "right",
        Align::Justify => "justify",
        _ => "left",
    };
    out.push_str(&format!(
        "<{tag} style=\"margin:{}pt 0 {}pt {}pt;text-align:{align};line-height:{};\">",
        rp.space_before, rp.space_after, rp.indent_left, rp.line_spacing
    ));
    let mut any = false;
    for r in &p.runs {
        if matches!(&r.rev, Some(rv) if rv.kind == RevKind::Delete) {
            continue;
        }
        if let Some(inl) = r.inline.as_deref() {
            let mut s = String::new();
            inline_html(doc, inl, &mut s);
            any |= !s.is_empty();
            out.push_str(&s);
            continue;
        }
        any = true;
        let rc = doc.resolve_char(p, Some(&r.props));
        let text = esc(&r.text).replace('\u{000B}', "<br>");
        let span = format!("<span style=\"{}\">{}</span>", css_char(&rc), text);
        match &r.link {
            Some(l) => out.push_str(&format!("<a href=\"{}\">{}</a>", esc(l), span)),
            None => out.push_str(&span),
        }
    }
    if !any {
        out.push_str("<br>");
    }
    out.push_str(&format!("</{tag}>"));
}

fn blocks_html(doc: &Document, blocks: &[Block], out: &mut String) {
    let mut in_list: Option<bool> = None;
    for b in blocks {
        if let Block::Para(p) = b {
            let ordered = p.list.as_ref().map(|l| doc.lists.get(&l.list).map(|d| d.kind == ListKind::Numbered).unwrap_or(false));
            if ordered != in_list {
                if let Some(o) = in_list {
                    out.push_str(if o { "</ol>" } else { "</ul>" });
                }
                if let Some(o) = ordered {
                    out.push_str(if o { "<ol>" } else { "<ul>" });
                }
                in_list = ordered;
            }
            if in_list.is_some() {
                out.push_str("<li>");
                para_html(doc, p, out);
                out.push_str("</li>");
            } else {
                para_html(doc, p, out);
            }
            continue;
        }
        if let Some(o) = in_list.take() {
            out.push_str(if o { "</ol>" } else { "</ul>" });
        }
        if let Block::Table(t) = b {
            out.push_str("<table style=\"border-collapse:collapse;\">");
            for r in &t.rows {
                out.push_str("<tr>");
                for (ci, c) in r.cells.iter().enumerate() {
                    if c.covered {
                        continue;
                    }
                    let w: f32 = (ci..ci + c.col_span.max(1) as usize).map(|i| t.col_widths.get(i).copied().unwrap_or(72.0)).sum();
                    out.push_str(&format!(
                        "<td colspan=\"{}\" rowspan=\"{}\" style=\"border:{}pt solid #{};padding:{}pt;width:{}pt;{}\">",
                        c.col_span,
                        c.row_span,
                        t.border_width,
                        t.border_color.hex(),
                        t.cell_padding,
                        w,
                        c.bg.map(|b| format!("background:#{};", b.hex())).unwrap_or_default()
                    ));
                    blocks_html(doc, &c.blocks, out);
                    out.push_str("</td>");
                }
                out.push_str("</tr>");
            }
            out.push_str("</table>");
        }
    }
    if let Some(o) = in_list {
        out.push_str(if o { "</ol>" } else { "</ul>" });
    }
}

pub fn fragment_html(doc: &Document, blocks: &[Block]) -> String {
    let mut out = String::from("<meta charset=\"utf-8\"><div>");
    blocks_html(doc, blocks, &mut out);
    out.push_str("</div>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_injection_and_title() {
        let mut d = Document::new();
        let mut p = Paragraph::with_text(StyleId::Title, "T");
        p.runs[0].props.font = Some("x'\"><script>alert(1)</script>".into());
        let mut del = Run::text("gone", CharProps::default());
        del.rev = Some(Revision { id: 1, kind: RevKind::Delete, author: String::new(), date: String::new() });
        p.runs.push(del);
        d.tabs[0].blocks = vec![Block::Para(p)];
        let h = fragment_html(&d, &d.tabs[0].blocks);
        assert!(!h.contains("<script"), "{h}");
        assert!(h.contains("<h1"), "{h}");
        assert!(!h.contains("gone"), "{h}");
        assert_eq!(base64(b"hello"), "aGVsbG8=");
    }
}
