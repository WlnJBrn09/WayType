//! Markdown import (pulldown-cmark) and export (GitHub-flavoured).

use std::path::Path;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use super::Res;
use crate::model::*;

pub fn read(src: &str, base: Option<&Path>) -> Res<Document> {
    let mut doc = Document::new();
    let mut blocks: Vec<Block> = Vec::new();
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    let mut cur: Option<Paragraph> = None;
    let mut props = CharProps::default();
    let mut bold = 0;
    let mut italic = 0;
    let mut strike = 0;
    let mut code = 0;
    let mut link: Option<String> = None;
    // list stack: (list id, ordered)
    let mut lists: Vec<(u32, bool)> = Vec::new();
    let mut pending_item = false;
    let mut checked: Option<bool> = None;
    let mut quote = 0;
    let mut table: Option<(Vec<Vec<Vec<Block>>>, bool)> = None;
    let mut cell_blocks: Option<Vec<Block>> = None;
    let mut image: Option<(String, String)> = None;
    let mut title_taken = false;
    // footnotes: label -> id, and the body blocks saved while a definition is open
    let mut fn_ids: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    let mut fn_def: Option<(u32, Vec<Block>)> = None;
    let mut fn_id = |doc: &mut Document, label: &str| -> u32 {
        *fn_ids.entry(label.to_string()).or_insert_with(|| {
            let id = doc.next_footnote;
            doc.next_footnote += 1;
            id
        })
    };

    let flush = |cur: &mut Option<Paragraph>, blocks: &mut Vec<Block>, cell: &mut Option<Vec<Block>>| {
        if let Some(mut p) = cur.take() {
            p.normalize();
            match cell {
                Some(c) => c.push(Block::Para(p)),
                None => blocks.push(Block::Para(p)),
            }
        }
    };

    for ev in Parser::new_ext(src, opts) {
        let mkpara = |style: StyleId, lists: &Vec<(u32, bool)>, quote: i32| {
            let mut p = Paragraph::new(style);
            if quote > 0 {
                p.props.indent_left = Some(36.0 * quote as f32);
            }
            let _ = lists;
            p
        };
        match ev {
            Event::Start(Tag::Paragraph) => {
                if cur.is_none() || !pending_item {
                    flush(&mut cur, &mut blocks, &mut cell_blocks);
                    cur = Some(mkpara(StyleId::Normal, &lists, quote));
                }
                pending_item = false;
            }
            Event::End(TagEnd::Paragraph) => {
                // a lone non-breaking space is how empty paragraphs are exported
                if let Some(p) = &mut cur {
                    if p.runs.len() == 1 && p.runs[0].inline.is_none() && p.runs[0].text == "\u{a0}" {
                        p.runs.clear();
                    }
                }
                flush(&mut cur, &mut blocks, &mut cell_blocks)
            }
            Event::FootnoteReference(label) => {
                let id = fn_id(&mut doc, &label);
                cur.get_or_insert_with(|| Paragraph::new(StyleId::Normal)).runs.push(Run::object(Inline::FootnoteRef(id), CharProps::default()));
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                flush(&mut cur, &mut blocks, &mut cell_blocks);
                let id = fn_id(&mut doc, &label);
                fn_def = Some((id, std::mem::take(&mut blocks)));
            }
            Event::End(TagEnd::FootnoteDefinition) => {
                flush(&mut cur, &mut blocks, &mut cell_blocks);
                if let Some((id, saved)) = fn_def.take() {
                    let mut body = std::mem::replace(&mut blocks, saved);
                    for b in &mut body {
                        if let Block::Para(p) = b {
                            p.mark.size = Some(10.0);
                        }
                    }
                    if body.is_empty() {
                        let mut p = Paragraph::new(StyleId::Normal);
                        p.mark.size = Some(10.0);
                        body.push(Block::Para(p));
                    }
                    doc.tabs[0].footnotes.insert(id, body);
                }
            }
            Event::Start(Tag::Heading { level, .. }) => {
                flush(&mut cur, &mut blocks, &mut cell_blocks);
                let st = match level {
                    HeadingLevel::H1 => StyleId::H1,
                    HeadingLevel::H2 => StyleId::H2,
                    HeadingLevel::H3 => StyleId::H3,
                    HeadingLevel::H4 => StyleId::H4,
                    HeadingLevel::H5 => StyleId::H5,
                    HeadingLevel::H6 => StyleId::H6,
                };
                cur = Some(mkpara(st, &lists, quote));
            }
            Event::End(TagEnd::Heading(_)) => {
                if !title_taken {
                    if let Some(p) = &cur {
                        if p.style == StyleId::H1 {
                            doc.title = p.plain_text();
                            title_taken = true;
                        }
                    }
                }
                flush(&mut cur, &mut blocks, &mut cell_blocks);
            }
            Event::Start(Tag::BlockQuote(_)) => quote += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote -= 1,
            Event::Start(Tag::CodeBlock(_)) => {
                flush(&mut cur, &mut blocks, &mut cell_blocks);
                code += 1;
                cur = Some(mkpara(StyleId::Normal, &lists, quote));
            }
            Event::End(TagEnd::CodeBlock) => {
                code -= 1;
                // split collected text into lines
                if let Some(p) = cur.take() {
                    let text = p.plain_text();
                    let text = text.strip_suffix('\n').unwrap_or(&text);
                    for l in text.split('\n') {
                        let mut q = Paragraph::new(StyleId::Normal);
                        q.props.shading = Some(Rgb(0xF1, 0xF3, 0xF4));
                        q.props.line_spacing = Some(1.0);
                        q.props.space_after = Some(0.0);
                        let cp = CharProps { font: Some("OpenMono Kinky".into()), size: Some(10.0), ..Default::default() };
                        if !l.is_empty() {
                            q.runs.push(Run::text(l, cp.clone()));
                        }
                        q.mark = cp;
                        match &mut cell_blocks {
                            Some(c) => c.push(Block::Para(q)),
                            None => blocks.push(Block::Para(q)),
                        }
                    }
                }
            }
            Event::Start(Tag::List(start)) => {
                flush(&mut cur, &mut blocks, &mut cell_blocks);
                let ordered = start.is_some();
                let kind = if ordered { ListKind::Numbered } else { ListKind::Bullet };
                // nested lists of the same kind share the outer list id so numbering is per
                // level; a different kind (ordered inside bullets, ...) gets its own list.
                match lists.last() {
                    Some((outer, _)) if doc.lists.get(outer).map(|d| d.kind) == Some(kind) => lists.push((*outer, ordered)),
                    _ => {
                        let id = doc.new_list(kind, 0);
                        if lists.is_empty() {
                            if let Some(d) = doc.lists.get_mut(&id) {
                                d.start = start.map(|s| s.min(u32::MAX as u64) as u32).filter(|s| *s != 1);
                            }
                        }
                        lists.push((id, ordered));
                    }
                }
            }
            Event::End(TagEnd::List(_)) => {
                flush(&mut cur, &mut blocks, &mut cell_blocks);
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                flush(&mut cur, &mut blocks, &mut cell_blocks);
                let mut p = mkpara(StyleId::Normal, &lists, quote);
                if let Some((id, _)) = lists.last() {
                    p.list = Some(ListItem { list: *id, level: (lists.len() - 1) as u8, checked: false });
                }
                cur = Some(p);
                pending_item = true;
                checked = None;
            }
            Event::End(TagEnd::Item) => {
                flush(&mut cur, &mut blocks, &mut cell_blocks);
                pending_item = false;
            }
            Event::TaskListMarker(c) => {
                checked = Some(c);
                if let Some(p) = &mut cur {
                    if let Some(li) = &mut p.list {
                        // task lists become checklists
                        let lid = li.list;
                        if doc.lists.get(&lid).map(|d| d.kind) != Some(ListKind::Check) {
                            let nid = doc.new_list(ListKind::Check, 0);
                            for b in blocks.iter_mut().rev() {
                                match b {
                                    Block::Para(q) if q.list.as_ref().map(|l| l.list) == Some(lid) => q.list.as_mut().unwrap().list = nid,
                                    _ => break,
                                }
                            }
                            for l in lists.iter_mut() {
                                if l.0 == lid {
                                    l.0 = nid;
                                }
                            }
                            li.list = nid;
                        }
                        li.checked = c;
                    }
                }
            }
            Event::Start(Tag::Table(_)) => {
                flush(&mut cur, &mut blocks, &mut cell_blocks);
                table = Some((Vec::new(), false));
            }
            Event::End(TagEnd::Table) => {
                if let Some((rows, _)) = table.take() {
                    let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
                    let mut t = Table::new(rows.len().max(1), ncols, 468.0);
                    for (ri, r) in rows.into_iter().enumerate() {
                        for (ci, c) in r.into_iter().enumerate() {
                            if !c.is_empty() {
                                t.rows[ri].cells[ci].blocks = c;
                            }
                        }
                    }
                    blocks.push(Block::Table(t));
                }
            }
            Event::Start(Tag::TableHead) => {
                if let Some((rows, head)) = &mut table {
                    rows.push(Vec::new());
                    *head = true;
                }
            }
            Event::Start(Tag::TableRow) => {
                if let Some((rows, head)) = &mut table {
                    rows.push(Vec::new());
                    *head = false;
                }
            }
            Event::Start(Tag::TableCell) => {
                cell_blocks = Some(Vec::new());
                let mut p = Paragraph::new(StyleId::Normal);
                if table.as_ref().map(|t| t.1).unwrap_or(false) {
                    p.mark.bold = Some(true);
                    bold += 1;
                }
                cur = Some(p);
            }
            Event::End(TagEnd::TableCell) => {
                flush(&mut cur, &mut blocks, &mut cell_blocks);
                if table.as_ref().map(|t| t.1).unwrap_or(false) {
                    bold -= 1;
                }
                if let (Some((rows, _)), Some(c)) = (&mut table, cell_blocks.take()) {
                    if let Some(r) = rows.last_mut() {
                        r.push(c);
                    }
                }
            }
            Event::End(TagEnd::TableHead) => {
                if let Some((_, head)) = &mut table {
                    *head = false;
                }
            }
            Event::Start(Tag::Emphasis) => italic += 1,
            Event::End(TagEnd::Emphasis) => italic -= 1,
            Event::Start(Tag::Strong) => bold += 1,
            Event::End(TagEnd::Strong) => bold -= 1,
            Event::Start(Tag::Strikethrough) => strike += 1,
            Event::End(TagEnd::Strikethrough) => strike -= 1,
            Event::Start(Tag::Link { dest_url, .. }) => link = Some(dest_url.to_string()),
            Event::End(TagEnd::Link) => link = None,
            Event::Start(Tag::Image { dest_url, .. }) => image = Some((dest_url.to_string(), String::new())),
            Event::End(TagEnd::Image) => {
                if let Some((url, alt)) = image.take() {
                    let bytes = base.map(|b| b.join(&url)).and_then(|p| std::fs::read(p).ok());
                    if let Some((key, w, h)) = bytes.and_then(|b| doc.add_image(b)) {
                        let mut iw = w as f32 * 0.75;
                        let mut ih = h as f32 * 0.75;
                        if iw > 468.0 {
                            ih *= 468.0 / iw;
                            iw = 468.0;
                        }
                        let mut obj = ImageObj::new(key, iw, ih);
                        obj.alt_text = alt;
                        cur.get_or_insert_with(|| Paragraph::new(StyleId::Normal)).runs.push(Run::object(Inline::Image(obj), CharProps::default()));
                    }
                }
            }
            Event::Rule => {
                flush(&mut cur, &mut blocks, &mut cell_blocks);
                let mut p = Paragraph::new(StyleId::Normal);
                p.runs.push(Run::object(Inline::HRule, CharProps::default()));
                blocks.push(Block::Para(p));
            }
            Event::Text(_) | Event::Code(_) => {
                let (t, inline_code) = match ev {
                    Event::Text(t) => (t, false),
                    Event::Code(t) => (t, true),
                    _ => unreachable!(),
                };
                if let Some((_, alt)) = &mut image {
                    alt.push_str(&t);
                    continue;
                }
                let is_code = inline_code || code > 0;
                props.bold = if bold > 0 { Some(true) } else { None };
                props.italic = if italic > 0 { Some(true) } else { None };
                props.strike = if strike > 0 { Some(true) } else { None };
                props.font = if is_code { Some("OpenMono Kinky".into()) } else { None };
                let mut r = Run::text(t.to_string(), props.clone());
                r.link = link.clone();
                if link.is_some() {
                    r.props.underline = Some(true);
                    r.props.color = Some(Rgb(0x11, 0x55, 0xCC));
                }
                cur.get_or_insert_with(|| Paragraph::new(StyleId::Normal)).runs.push(r);
            }
            Event::SoftBreak => {
                if let Some(p) = &mut cur {
                    if code > 0 {
                        p.runs.push(Run::text("\n", CharProps::default()));
                    } else {
                        p.runs.push(Run::text(" ", props.clone()));
                    }
                }
            }
            Event::HardBreak => {
                if let Some(p) = &mut cur {
                    p.runs.push(Run::text("\u{000B}", props.clone()));
                }
            }
            _ => {}
        }
        let _ = checked;
    }
    flush(&mut cur, &mut blocks, &mut cell_blocks);
    if let Some((_, saved)) = fn_def.take() {
        blocks = saved;
    }
    if blocks.is_empty() {
        blocks.push(Block::Para(Paragraph::new(StyleId::Normal)));
    }
    doc.tabs[0].blocks = blocks;
    Ok(doc)
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        if "\\`*_[]#<>|~".contains(c) {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// Inline code span with a backtick fence longer than any backtick run inside.
fn code_span(s: &str) -> String {
    let mut longest = 0;
    let mut cur = 0;
    for c in s.chars() {
        if c == '`' {
            cur += 1;
            longest = longest.max(cur);
        } else {
            cur = 0;
        }
    }
    let fence = "`".repeat(longest + 1);
    let pad = if s.starts_with('`') || s.ends_with('`') { " " } else { "" };
    format!("{fence}{pad}{s}{pad}{fence}")
}

/// Link destination, wrapped in <...> when it contains characters that would end it.
fn link_dest(url: &str) -> String {
    if url.chars().any(|c| c.is_whitespace() || c == '(' || c == ')' || c == '<' || c == '>') {
        format!("<{}>", url.replace('<', "%3C").replace('>', "%3E"))
    } else {
        url.to_string()
    }
}

/// Escape text at the start of a paragraph that Markdown would read as block syntax
/// (list markers, thematic breaks, setext underlines, block quotes).
fn esc_block_start(text: &str) -> String {
    let digits = text.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits <= 9 {
        let rest = &text[digits..];
        if (rest.starts_with(". ") || rest.starts_with(") ")) || rest == "." || rest == ")" {
            return format!("{}\\{}", &text[..digits], rest);
        }
    }
    match text.chars().next() {
        Some('-' | '+' | '=') => format!("\\{text}"),
        _ => text.to_string(),
    }
}

fn image_ext(mime: &str) -> &'static str {
    match mime {
        m if m.contains("jpeg") || m.contains("jpg") => "jpg",
        m if m.contains("gif") => "gif",
        m if m.contains("webp") => "webp",
        m if m.contains("bmp") => "bmp",
        m if m.contains("svg") => "svg",
        _ => "png",
    }
}

fn runs_md(doc: &Document, p: &Paragraph, img_dir: &mut Option<(std::path::PathBuf, String, usize)>, fn_nums: &std::collections::HashMap<u32, u32>) -> String {
    let mut out = String::new();
    let base = doc.resolve_char(p, None);
    for r in &p.runs {
        if matches!(&r.rev, Some(rv) if rv.kind == RevKind::Delete) {
            continue;
        }
        if let Some(inl) = r.inline.as_deref() {
            match inl {
                Inline::Image(img) => {
                    if let (Some((dir, rel, n)), Some(data)) = (img_dir.as_mut(), doc.images.get(&img.key)) {
                        *n += 1;
                        let ext = image_ext(&data.mime);
                        let name = format!("image{n}.{ext}");
                        let _ = std::fs::create_dir_all(&*dir);
                        if std::fs::write(dir.join(&name), &*data.bytes).is_ok() {
                            out.push_str(&format!("![{}]({}/{})", esc(&img.alt_text), rel, name));
                        }
                    }
                }
                Inline::Equation(s) => out.push_str(&format!("${}$", s)),
                Inline::FootnoteRef(n) => out.push_str(&format!("[^{}]", fn_nums.get(n).copied().unwrap_or(*n))),
                _ => {}
            }
            continue;
        }
        let rc = doc.resolve_char(p, Some(&r.props));
        let mut t = esc(&r.text).replace('\u{000B}', "  \n");
        if t.trim().is_empty() {
            out.push_str(&t);
            continue;
        }
        let lead = t.len() - t.trim_start().len();
        let trail = t.len() - t.trim_end().len();
        let (pre, body, post) = (t[..lead].to_string(), t[lead..t.len() - trail].to_string(), t[t.len() - trail..].to_string());
        if body.is_empty() {
            out.push_str(&t);
            continue;
        }
        t = body;
        let mono = rc.font == "OpenMono Kinky";
        if mono {
            t = code_span(r.text.trim());
        }
        if rc.strike {
            t = format!("~~{t}~~");
        }
        if rc.italic && !base.italic {
            t = format!("*{t}*");
        }
        if rc.bold && !base.bold {
            t = format!("**{t}**");
        }
        if let Some(l) = &r.link {
            t = format!("[{t}]({})", link_dest(l));
        }
        out.push_str(&pre);
        out.push_str(&t);
        out.push_str(&post);
    }
    // merge adjacent markers "**a****b**" -> "**ab**"
    out.replace("****", "").replace("~~~~", "")
}

pub fn write(doc: &Document, path: &Path) -> Res<String> {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "document".into());
    let rel = format!("{stem}_images");
    let mut img_dir = path.parent().map(|d| (d.join(&rel), rel.clone(), 0usize));
    let mut out = String::new();
    for (ti, tab) in doc.tabs.iter().enumerate() {
        if doc.tabs.len() > 1 && ti > 0 {
            out.push_str("\n---\n\n");
        }
        let fn_nums = crate::layout::footnote_numbers(&tab.blocks);
        // ordinal of each numbered item (Markdown only knows arabic numbers)
        let mut counters: std::collections::HashMap<u32, [u32; 9]> = std::collections::HashMap::new();
        let mut prev_list = false;
        // trailing empty paragraphs are not worth exporting
        let last_content = tab.blocks.iter().rposition(|b| !matches!(b, Block::Para(p) if p.list.is_none() && p.style == StyleId::Normal && p.runs.is_empty())).map(|i| i + 1).unwrap_or(0);
        for b in &tab.blocks[..last_content] {
            match b {
                Block::Para(p) => {
                    let text = esc_block_start(&runs_md(doc, p, &mut img_dir, &fn_nums));
                    if let Some(li) = &p.list {
                        let indent = "    ".repeat(li.level as usize);
                        let def = doc.lists.get(&li.list);
                        let kind = def.map(|d| d.kind).unwrap_or(ListKind::Bullet);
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
                        let marker = match kind {
                            ListKind::Bullet => "-".to_string(),
                            ListKind::Numbered => format!("{}.", c[lvl]),
                            ListKind::Check => if li.checked { "- [x]".into() } else { "- [ ]".into() },
                        };
                        out.push_str(&format!("{indent}{marker} {text}\n"));
                        prev_list = true;
                        continue;
                    }
                    if prev_list {
                        out.push('\n');
                        prev_list = false;
                    }
                    if p.runs.iter().any(|r| matches!(r.inline.as_deref(), Some(Inline::HRule))) && p.plain_text().trim_matches(OBJ).is_empty() {
                        out.push_str("---\n\n");
                        continue;
                    }
                    let prefix = match p.style {
                        StyleId::Title | StyleId::H1 => "# ",
                        StyleId::H2 => "## ",
                        StyleId::H3 => "### ",
                        StyleId::H4 => "#### ",
                        StyleId::H5 => "##### ",
                        StyleId::H6 => "###### ",
                        _ => "",
                    };
                    if text.trim().is_empty() && prefix.is_empty() {
                        // keep blank lines the author put in (read back as empty paragraphs)
                        out.push_str("&nbsp;\n\n");
                        continue;
                    }
                    if p.style == StyleId::Subtitle {
                        out.push_str(&format!("*{}*\n\n", text.trim()));
                    } else {
                        out.push_str(&format!("{prefix}{text}\n\n"));
                    }
                }
                Block::Table(t) => {
                    if prev_list {
                        out.push('\n');
                        prev_list = false;
                    }
                    for (ri, r) in t.rows.iter().enumerate() {
                        let cells: Vec<String> = r
                            .cells
                            .iter()
                            .map(|c| {
                                if c.covered {
                                    return String::new();
                                }
                                c.blocks.iter().filter_map(|b| b.as_para()).map(|p| runs_md(doc, p, &mut img_dir, &fn_nums)).collect::<Vec<_>>().join("<br>")
                            })
                            .collect();
                        out.push_str(&format!("| {} |\n", cells.join(" | ")));
                        if ri == 0 {
                            out.push_str(&format!("|{}\n", " --- |".repeat(r.cells.len())));
                        }
                    }
                    out.push('\n');
                }
                Block::Toc(toc) => {
                    if prev_list {
                        out.push('\n');
                        prev_list = false;
                    }
                    for (_, lvl, text, _) in outline(&tab.blocks).into_iter().filter(|h| h.1 <= toc.levels.max(1)) {
                        let anchor: String = text.to_lowercase().chars().filter_map(|c| if c.is_alphanumeric() { Some(c) } else if c == ' ' || c == '-' { Some('-') } else { None }).collect();
                        out.push_str(&format!("{}- [{}](#{})\n", "  ".repeat((lvl as usize).saturating_sub(1)), esc(&text), anchor));
                    }
                    out.push('\n');
                }
                Block::SectionBreak(_) => {}
            }
        }
        if prev_list {
            out.push('\n');
        }
        let mut fns: Vec<(u32, &Vec<Block>)> = tab.footnotes.iter().filter_map(|(id, b)| fn_nums.get(id).map(|n| (*n, b))).collect();
        fns.sort_by_key(|(n, _)| *n);
        for (n, bl) in fns {
            let t: Vec<String> = bl.iter().filter_map(|b| b.as_para()).map(|p| runs_md(doc, p, &mut img_dir, &fn_nums)).filter(|t| !t.trim().is_empty()).collect();
            out.push_str(&format!("[^{n}]: {}\n", t.join(" ")));
        }
    }
    Ok(out.trim_end().to_string() + "\n")
}

/// Headings shown in a table of contents: same entries as the on-page TOC (no Title).
pub fn outline(blocks: &[Block]) -> Vec<(u64, u8, String, PIdx)> {
    blocks
        .iter()
        .enumerate()
        .filter_map(|(i, b)| {
            let p = b.as_para()?;
            if p.style == StyleId::Title {
                return None;
            }
            let l = p.style.outline_level()?;
            let t = p.plain_text();
            if t.trim().is_empty() {
                return None;
            }
            Some((p.id, l, t, PIdx::top(i)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_with(blocks: Vec<Block>) -> Document {
        let mut d = Document::new();
        d.tabs[0].blocks = blocks;
        d
    }

    #[test]
    fn title_and_toc_export() {
        let d = doc_with(vec![
            Block::Para(Paragraph::with_text(StyleId::Title, "Report")),
            Block::Toc(Toc { id: 1, style: TocStyle::Dotted, show_numbers: true, show_links: true, levels: 3 }),
            Block::Para(Paragraph::with_text(StyleId::H1, "Intro")),
        ]);
        let md = write(&d, Path::new("/nonexistent/x.md")).unwrap();
        assert!(md.contains("- [Intro](#intro)"));
        assert!(!md.contains("[Report]"));
        let txt = crate::io::txt_write(&d);
        assert!(txt.contains("Intro"));
    }

    #[test]
    fn whitespace_run() {
        let mut p = Paragraph::new(StyleId::Normal);
        p.runs.push(Run::text("a", CharProps { bold: Some(true), ..Default::default() }));
        p.runs.push(Run::text(" ", CharProps::default()));
        p.runs.push(Run::text("b", CharProps { italic: Some(true), ..Default::default() }));
        let md = write(&doc_with(vec![Block::Para(p)]), Path::new("/nonexistent/x.md")).unwrap();
        assert_eq!(md, "**a** *b*\n");
    }

    #[test]
    fn footnotes_round_trip() {
        let d = read("Hello[^a] world.\n\n[^a]: The note.\n", None).unwrap();
        assert_eq!(d.tabs[0].blocks.len(), 1);
        assert_eq!(d.tabs[0].footnotes.len(), 1);
        let body = d.tabs[0].footnotes.values().next().unwrap();
        assert_eq!(body[0].as_para().unwrap().plain_text(), "The note.");
        let md = write(&d, Path::new("/nonexistent/x.md")).unwrap();
        assert!(md.contains("Hello[^1] world."), "{md}");
        assert!(md.contains("[^1]: The note."), "{md}");
    }

    #[test]
    fn lists_and_escapes() {
        let d = read("3. a\n4. b\n    - x\n\n1\\. not a list\n\n&nbsp;\n\nend\n", None).unwrap();
        let md = write(&d, Path::new("/nonexistent/x.md")).unwrap();
        assert!(md.starts_with("3. a\n4. b\n    - x\n"), "{md}");
        assert!(md.contains("1\\. not a list"), "{md}");
        assert!(md.contains("&nbsp;"), "{md}");
        let p = |i: usize| d.tabs[0].blocks[i].as_para().unwrap().clone();
        assert_ne!(p(0).list.as_ref().unwrap().list, p(2).list.as_ref().unwrap().list);
        assert!(p(4).runs.is_empty());
    }
}
