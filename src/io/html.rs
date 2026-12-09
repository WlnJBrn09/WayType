//! HTML for the system clipboard (so rich text pastes into other apps).

use crate::model::*;

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn css_char(rc: &ResolvedChar) -> String {
    let mut s = format!("font-family:'{}';font-size:{}pt;color:#{};", rc.font, rc.size, rc.color.hex());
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

fn para_html(doc: &Document, p: &Paragraph, out: &mut String) {
    let rp = doc.resolve_para(p);
    let tag = match p.style.heading_level() {
        Some(l) => format!("h{l}"),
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
    for r in &p.runs {
        if r.inline.is_some() {
            continue;
        }
        let rc = doc.resolve_char(p, Some(&r.props));
        let text = esc(&r.text).replace('\u{000B}', "<br>");
        let span = format!("<span style=\"{}\">{}</span>", css_char(&rc), text);
        match &r.link {
            Some(l) => out.push_str(&format!("<a href=\"{}\">{}</a>", esc(l), span)),
            None => out.push_str(&span),
        }
    }
    if p.runs.is_empty() {
        out.push_str("<br>");
    }
    out.push_str(&format!("</{tag}>"));
}

pub fn fragment_html(doc: &Document, blocks: &[Block]) -> String {
    let mut out = String::from("<meta charset=\"utf-8\"><div>");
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
                para_html(doc, p, &mut out);
                out.push_str("</li>");
            } else {
                para_html(doc, p, &mut out);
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
                    let w = t.col_widths.get(ci).copied().unwrap_or(72.0);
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
                    for b in &c.blocks {
                        if let Block::Para(p) = b {
                            para_html(doc, p, &mut out);
                        }
                    }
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
    out.push_str("</div>");
    out
}
