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
    // atomic write
    let tmp = p.with_extension(format!("{}.part", p.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()));
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, p).map_err(|e| e.to_string())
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
    doc.tabs[0].blocks = s.replace("\r\n", "\n").split('\n').map(|l| Block::Para(Paragraph::with_text(StyleId::Normal, &l.replace('\t', "\t")))).collect();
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
        txt_blocks(doc, &t.blocks, &labels, &mut out);
    }
    if out.ends_with('\n') {
        out.pop();
    }
    out
}

fn txt_blocks(doc: &Document, blocks: &[Block], labels: &std::collections::HashMap<u64, String>, out: &mut String) {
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
                out.push_str(&para_text(doc, p));
                out.push('\n');
            }
            Block::Table(t) => {
                for r in &t.rows {
                    let cells: Vec<String> = r.cells.iter().filter(|c| !c.covered).map(|c| c.plain_text().replace('\n', " ")).collect();
                    out.push_str(&cells.join("\t"));
                    out.push('\n');
                }
            }
            Block::Toc(_) => {
                for p in all_paras(blocks).iter().filter_map(|pi| para_in(blocks, *pi)) {
                    if let Some(l) = p.style.heading_level() {
                        out.push_str(&"  ".repeat(l as usize - 1));
                        out.push_str(&p.plain_text());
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
    let mut s = String::new();
    for r in &p.runs {
        if matches!(&r.rev, Some(rv) if rv.kind == RevKind::Delete) {
            continue;
        }
        match r.inline.as_deref() {
            None => s.push_str(&r.text),
            Some(Inline::Equation(src)) => s.push_str(&crate::equation::display_text(src)),
            Some(Inline::FootnoteRef(n)) => s.push_str(&format!("[{n}]")),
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
