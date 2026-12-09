//! File formats: .docx (native), .odt, .md, .txt import/export and PDF export.

pub mod docx;
pub mod html;
pub mod md;
pub mod odt;
pub mod pdf;
pub mod xml;

use std::path::Path;

use crate::actions::Fmt;
use crate::fonts::MeasureCache;
use crate::model::*;

pub type Res<T> = Result<T, String>;

pub fn fmt_of(p: &Path) -> Option<Fmt> {
    let ext = p.extension()?.to_string_lossy().to_lowercase();
    Some(match ext.as_str() {
        "docx" => Fmt::Docx,
        "odt" => Fmt::Odt,
        "pdf" => Fmt::Pdf,
        "txt" => Fmt::Txt,
        "md" | "markdown" => Fmt::Md,
        _ => return None,
    })
}

/// Files WayType saves back to in place.
pub fn is_native(p: &Path) -> bool {
    fmt_of(p) == Some(Fmt::Docx)
}

fn title_from(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled document".into())
}

pub fn open(p: &Path) -> Res<Document> {
    let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
    let mut doc = match fmt_of(p) {
        Some(Fmt::Docx) => docx::read(&bytes)?,
        Some(Fmt::Odt) => odt::read(&bytes)?,
        Some(Fmt::Md) => md::read(&String::from_utf8_lossy(&bytes), p.parent())?,
        Some(Fmt::Txt) | None => txt_read(&String::from_utf8_lossy(&bytes)),
        Some(Fmt::Pdf) => return Err("PDF files can't be opened for editing.".into()),
    };
    if doc.title.trim().is_empty() || doc.title == "Untitled document" {
        doc.title = title_from(p);
    }
    for t in &mut doc.tabs {
        if t.blocks.is_empty() || !matches!(t.blocks.last(), Some(Block::Para(_))) {
            t.blocks.push(Block::Para(Paragraph::new(StyleId::Normal)));
        }
    }
    Ok(doc)
}

pub fn save(doc: &Document, p: &Path, fmt: Fmt, measure: &mut MeasureCache, ctx: &egui::Context) -> Res<()> {
    let bytes = match fmt {
        Fmt::Docx => docx::write(doc)?,
        Fmt::Odt => odt::write(doc)?,
        Fmt::Md => md::write(doc, p)?.into_bytes(),
        Fmt::Txt => txt_write(doc).into_bytes(),
        Fmt::Pdf => pdf::write(doc, measure, ctx)?,
    };
    write_atomic(p, &bytes)
}

/// Write via a temporary sibling file + rename so a failed write never truncates the
/// existing file. Falls back to writing in place when the directory doesn't allow
/// creating new files (but the target itself is writable).
fn write_atomic(p: &Path, bytes: &[u8]) -> Res<()> {
    let tmp = p.with_extension(format!("{}.part", p.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()));
    match std::fs::write(&tmp, bytes) {
        Ok(()) => std::fs::rename(&tmp, p).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        }),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && p.exists() => std::fs::write(p, bytes).map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// Save without a UI context (every format except PDF). Used by the CLI test hooks.
pub fn save_headless(doc: &Document, p: &Path) -> Res<()> {
    let bytes = match fmt_of(p) {
        Some(Fmt::Docx) => docx::write(doc)?,
        Some(Fmt::Odt) => odt::write(doc)?,
        Some(Fmt::Md) => md::write(doc, p)?.into_bytes(),
        Some(Fmt::Txt) => txt_write(doc).into_bytes(),
        _ => return Err("unsupported output format".into()),
    };
    std::fs::write(p, bytes).map_err(|e| e.to_string())
}

pub fn txt_read(s: &str) -> Document {
    let mut doc = Document::new();
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    doc.tabs[0].blocks = s.replace("\r\n", "\n").split('\n').map(|l| Block::Para(Paragraph::with_text(StyleId::Normal, l))).collect();
    doc
}

pub fn txt_write(doc: &Document) -> String {
    let mut out = String::new();
    for (i, t) in doc.tabs.iter().enumerate() {
        if i > 0 {
            out.push_str("\n\n");
        }
        let mut labels = std::collections::HashMap::new();
        crate::layout::compute_labels(doc, &t.blocks, &mut labels);
        for fnb in t.footnotes.values() {
            crate::layout::compute_labels(doc, fnb, &mut labels);
        }
        let nums = crate::layout::footnote_numbers(&t.blocks);
        let tx = Txt { doc, labels: &labels, fn_nums: &nums };
        txt_blocks(&tx, &t.blocks, &t.blocks, &mut out);
        // footnote bodies, in reference order
        let mut fns: Vec<(u32, &Vec<Block>)> = t.footnotes.iter().filter_map(|(id, b)| nums.get(id).map(|n| (*n, b))).collect();
        fns.sort_by_key(|(n, _)| *n);
        if !fns.is_empty() {
            out.push_str("\n----\n");
            for (n, b) in fns {
                let mut body = String::new();
                txt_blocks(&tx, b, b, &mut body);
                out.push_str(&format!("[{n}] {}", body.trim_start()));
                if !out.ends_with('\n') {
                    out.push('\n');
                }
            }
        }
    }
    if out.ends_with('\n') {
        out.pop();
    }
    out
}

struct Txt<'a> {
    doc: &'a Document,
    labels: &'a std::collections::HashMap<u64, String>,
    fn_nums: &'a std::collections::HashMap<u32, u32>,
}

/// `root` is the tab's top-level block list (used to build a table of contents).
fn txt_blocks(tx: &Txt, blocks: &[Block], root: &[Block], out: &mut String) {
    let (doc, labels) = (tx.doc, tx.labels);
    for b in blocks {
        match b {
            Block::Para(p) => {
                if let Some(li) = &p.list {
                    for _ in 0..li.level {
                        out.push_str("    ");
                    }
                    match doc.lists.get(&li.list).map(|d| d.kind) {
                        Some(ListKind::Check) => out.push_str(if li.checked { "[x] " } else { "[ ] " }),
                        _ => {
                            if let Some(l) = labels.get(&p.id) {
                                out.push_str(l);
                                out.push(' ');
                            }
                        }
                    }
                }
                out.push_str(&para_text_num(doc, p, Some(tx.fn_nums)));
                out.push('\n');
            }
            Block::Table(t) => {
                for r in &t.rows {
                    let cells: Vec<String> = r
                        .cells
                        .iter()
                        .filter(|c| !c.covered)
                        .map(|c| {
                            let mut s = String::new();
                            txt_blocks(tx, &c.blocks, root, &mut s);
                            s.trim_end_matches('\n').replace('\n', " ")
                        })
                        .collect();
                    out.push_str(&cells.join("\t"));
                    out.push('\n');
                }
            }
            Block::Toc(toc) => {
                // Same entries as the on-page TOC: top-level headings, never the Title.
                for p in root.iter().filter_map(|b| b.as_para()) {
                    if p.style == StyleId::Title {
                        continue;
                    }
                    if let Some(l) = p.style.outline_level().filter(|l| *l <= toc.levels.max(1)) {
                        let t = p.plain_text();
                        if t.trim().is_empty() {
                            continue;
                        }
                        out.push_str(&"  ".repeat((l as usize).saturating_sub(1)));
                        out.push_str(&t);
                        out.push('\n');
                    }
                }
            }
            Block::SectionBreak(_) => {}
        }
    }
}

/// Paragraph text with inline objects expanded (no deleted suggestions).
pub fn para_text(doc: &Document, p: &Paragraph) -> String {
    para_text_num(doc, p, None)
}

/// Like [`para_text`], printing footnote references with their display numbers.
fn para_text_num(doc: &Document, p: &Paragraph, fn_nums: Option<&std::collections::HashMap<u32, u32>>) -> String {
    let mut s = String::new();
    for r in &p.runs {
        if matches!(&r.rev, Some(rv) if rv.kind == RevKind::Delete) {
            continue;
        }
        match r.inline.as_deref() {
            None => s.push_str(&r.text),
            Some(Inline::Equation(src)) => s.push_str(&crate::equation::display_text(src)),
            Some(Inline::FootnoteRef(n)) => {
                let n = fn_nums.and_then(|m| m.get(n)).copied().unwrap_or(*n);
                s.push_str(&format!("[{n}]"))
            }
            Some(Inline::Image(i)) => {
                if !i.alt_text.is_empty() {
                    s.push_str(&format!("[{}]", i.alt_text));
                }
            }
            Some(Inline::PageBreak) => s.push('\u{000C}'),
            _ => {}
        }
    }
    let _ = doc;
    s
}
