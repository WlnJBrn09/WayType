//! Citation formatting (MLA 9, APA 7, Chicago author-date) for in-text citations and works cited.

use crate::model::*;

pub const KINDS: &[&str] = &["Website", "Book", "Journal article", "Newspaper article", "Film", "Other"];

fn names(src: &CitationSource) -> Vec<(String, String)> {
    src.contributors.iter().filter(|(f, l)| !f.trim().is_empty() || !l.trim().is_empty()).map(|(f, l)| (f.trim().to_string(), l.trim().to_string())).collect()
}

fn year(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect::<String>().chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<String>()
}

fn initials(first: &str) -> String {
    first.split_whitespace().filter_map(|w| w.chars().next()).map(|c| format!("{c}.")).collect::<Vec<_>>().join(" ")
}

/// In-text citation, e.g. "(Smith 12)" / "(Smith, 2020, p. 12)" / "(Smith 2020, 12)".
pub fn in_text(src: &CitationSource, fmt: CitationFormat, page: &str) -> String {
    let n = names(src);
    let who = match n.len() {
        0 => {
            let t: String = src.title.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
            if fmt == CitationFormat::Mla { format!("\u{201C}{t}\u{201D}") } else { t }
        }
        1 => n[0].1.clone(),
        2 => match fmt {
            CitationFormat::Apa => format!("{} & {}", n[0].1, n[1].1),
            _ => format!("{} and {}", n[0].1, n[1].1),
        },
        _ => format!("{} et al.", n[0].1),
    };
    let y = year(&src.published);
    let page = page.trim();
    match fmt {
        CitationFormat::Mla => {
            if page.is_empty() { format!("({who})") } else { format!("({who} {page})") }
        }
        CitationFormat::Apa => {
            let y = if y.is_empty() { "n.d.".to_string() } else { y };
            if page.is_empty() { format!("({who}, {y})") } else { format!("({who}, {y}, p. {page})") }
        }
        CitationFormat::Chicago => {
            let y = if y.is_empty() { "n.d.".to_string() } else { y };
            if page.is_empty() { format!("({who} {y})") } else { format!("({who} {y}, {page})") }
        }
    }
}

/// A works-cited entry as runs (titles italicised where the style asks).
pub fn entry(src: &CitationSource, fmt: CitationFormat) -> Vec<(String, bool)> {
    let n = names(src);
    let mut out: Vec<(String, bool)> = Vec::new();
    let push = |out: &mut Vec<(String, bool)>, s: String, it: bool| {
        if !s.is_empty() {
            out.push((s, it));
        }
    };
    let y = year(&src.published);
    let container_italic = src.kind != "Book" && src.kind != "Film";
    match fmt {
        CitationFormat::Mla => {
            let who = match n.len() {
                0 => String::new(),
                1 => format!("{}, {}. ", n[0].1, n[0].0),
                2 => format!("{}, {}, and {} {}. ", n[0].1, n[0].0, n[1].0, n[1].1),
                _ => format!("{}, {}, et al. ", n[0].1, n[0].0),
            };
            push(&mut out, who.replace("..", "."), false);
            if src.kind == "Book" || src.kind == "Film" {
                push(&mut out, format!("{}.", src.title.trim_end_matches('.')), true);
                push(&mut out, " ".into(), false);
            } else {
                push(&mut out, format!("\u{201C}{}.\u{201D} ", src.title.trim_end_matches('.')), false);
            }
            if !src.container.is_empty() && container_italic {
                push(&mut out, src.container.clone(), true);
                push(&mut out, ", ".into(), false);
            }
            let mut tail = Vec::new();
            if !src.volume.is_empty() {
                tail.push(format!("vol. {}", src.volume));
            }
            if !src.issue.is_empty() {
                tail.push(format!("no. {}", src.issue));
            }
            if !src.publisher.is_empty() {
                tail.push(src.publisher.clone());
            }
            if !src.published.is_empty() {
                tail.push(src.published.clone());
            }
            if !src.pages.is_empty() {
                tail.push(format!("pp. {}", src.pages));
            }
            if !src.url.is_empty() {
                tail.push(src.url.trim_start_matches("https://").trim_start_matches("http://").to_string());
            }
            let mut t = tail.join(", ");
            if !t.is_empty() {
                t.push('.');
            }
            if !src.accessed.is_empty() && !src.url.is_empty() {
                t.push_str(&format!(" Accessed {}.", src.accessed));
            }
            push(&mut out, t, false);
        }
        CitationFormat::Apa => {
            let fmt_name = |(f, l): &(String, String)| if f.is_empty() { l.clone() } else { format!("{}, {}", l, initials(f)) };
            let who = match n.len() {
                0 => String::new(),
                1 => fmt_name(&n[0]),
                _ => {
                    let mut v: Vec<String> = n.iter().map(fmt_name).collect();
                    let last = v.pop().unwrap();
                    format!("{}, & {}", v.join(", "), last)
                }
            };
            let y = if y.is_empty() { "n.d.".to_string() } else { y };
            if who.is_empty() {
                push(&mut out, format!("{}. ", src.title), src.kind == "Book");
                push(&mut out, format!("({y}). "), false);
            } else {
                push(&mut out, format!("{} ({y}). ", who.trim_end_matches('.').to_string() + "."), false);
                let it = src.kind == "Book" || src.kind == "Website" || src.kind == "Film";
                push(&mut out, format!("{}.", src.title.trim_end_matches('.')), it);
                push(&mut out, " ".into(), false);
            }
            if !src.container.is_empty() {
                push(&mut out, src.container.clone(), true);
                if !src.volume.is_empty() {
                    push(&mut out, ", ".into(), false);
                    push(&mut out, src.volume.clone(), true);
                }
                if !src.issue.is_empty() {
                    push(&mut out, format!("({})", src.issue), false);
                }
                if !src.pages.is_empty() {
                    push(&mut out, format!(", {}", src.pages), false);
                }
                push(&mut out, ". ".into(), false);
            }
            if !src.publisher.is_empty() {
                push(&mut out, format!("{}. ", src.publisher), false);
            }
            push(&mut out, src.url.clone(), false);
        }
        CitationFormat::Chicago => {
            let who = match n.len() {
                0 => String::new(),
                1 => format!("{}, {}. ", n[0].1, n[0].0),
                2 => format!("{}, {}, and {} {}. ", n[0].1, n[0].0, n[1].0, n[1].1),
                _ => format!("{}, {}, et al. ", n[0].1, n[0].0),
            };
            push(&mut out, who.replace("..", "."), false);
            let y = if y.is_empty() { "n.d.".to_string() } else { y };
            push(&mut out, format!("{y}. "), false);
            if src.kind == "Book" || src.kind == "Film" {
                push(&mut out, format!("{}.", src.title.trim_end_matches('.')), true);
                push(&mut out, " ".into(), false);
                let place = [src.city.clone(), src.publisher.clone()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(": ");
                if !place.is_empty() {
                    push(&mut out, format!("{place}. "), false);
                }
            } else {
                push(&mut out, format!("\u{201C}{}.\u{201D} ", src.title.trim_end_matches('.')), false);
                if !src.container.is_empty() {
                    push(&mut out, src.container.clone(), true);
                    let mut t = String::new();
                    if !src.volume.is_empty() {
                        t.push_str(&format!(" {}", src.volume));
                    }
                    if !src.issue.is_empty() {
                        t.push_str(&format!(" ({})", src.issue));
                    }
                    if !src.pages.is_empty() {
                        t.push_str(&format!(": {}", src.pages));
                    }
                    push(&mut out, format!("{t}. "), false);
                }
            }
            push(&mut out, src.url.clone(), false);
        }
    }
    if out.is_empty() {
        out.push((src.title.clone(), false));
    }
    out
}

pub fn sort_key(src: &CitationSource) -> String {
    names(src).first().map(|n| n.1.to_lowercase()).unwrap_or_else(|| src.title.to_lowercase().trim_start_matches("the ").to_string())
}

/// Bibliography heading + one hanging-indent paragraph per source.
pub fn bibliography(doc: &Document) -> Vec<Block> {
    let fmt = doc.citation_format;
    let mut out = Vec::new();
    let title = match fmt {
        CitationFormat::Mla => "Works Cited",
        CitationFormat::Apa => "References",
        CitationFormat::Chicago => "Bibliography",
    };
    let mut h = Paragraph::with_text(StyleId::Normal, title);
    h.props.align = Some(Align::Center);
    h.props.page_break_before = Some(true);
    if fmt != CitationFormat::Mla {
        for r in &mut h.runs {
            r.props.bold = Some(true);
        }
    }
    out.push(Block::Para(h));
    let mut srcs = doc.citations.clone();
    srcs.sort_by_key(sort_key);
    for s in &srcs {
        let mut p = Paragraph::new(StyleId::Normal);
        p.props.indent_left = Some(36.0);
        p.props.indent_first = Some(-36.0);
        p.props.line_spacing = Some(2.0);
        for (t, it) in entry(s, fmt) {
            p.runs.push(Run::text(t, CharProps { italic: if it { Some(true) } else { None }, ..Default::default() }));
        }
        p.normalize();
        out.push(Block::Para(p));
    }
    out
}
