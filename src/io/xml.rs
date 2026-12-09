//! Tiny XML DOM over quick-xml, plus an escaping writer. Shared by the docx and odt codecs.

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

#[derive(Debug, Clone, Default)]
pub struct El {
    /// Qualified name as written (e.g. `w:p`).
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

#[derive(Debug, Clone)]
pub enum Node {
    El(El),
    Text(String),
}

pub fn local(n: &str) -> &str {
    match n.rfind(':') {
        Some(i) => &n[i + 1..],
        None => n,
    }
}

impl El {
    pub fn local(&self) -> &str {
        local(&self.name)
    }
    pub fn is(&self, l: &str) -> bool {
        self.local() == l
    }
    /// Attribute by qualified name, falling back to the local name.
    pub fn attr(&self, key: &str) -> Option<&str> {
        if let Some((_, v)) = self.attrs.iter().find(|(k, _)| k == key) {
            return Some(v);
        }
        let lk = local(key);
        self.attrs.iter().find(|(k, _)| !k.starts_with("xmlns") && local(k) == lk).map(|(_, v)| v.as_str())
    }
    pub fn attr_f(&self, key: &str) -> Option<f32> {
        self.attr(key).and_then(|v| v.trim().parse::<f32>().ok())
    }
    pub fn elems(&self) -> impl Iterator<Item = &El> {
        self.children.iter().filter_map(|n| if let Node::El(e) = n { Some(e) } else { None })
    }
    pub fn child(&self, l: &str) -> Option<&El> {
        self.elems().find(|e| e.is(l))
    }
    pub fn kids<'a>(&'a self, l: &'a str) -> impl Iterator<Item = &'a El> + 'a {
        self.elems().filter(move |e| e.is(l))
    }
    /// `<x:l x:val="..."/>` child value.
    pub fn val(&self, l: &str) -> Option<&str> {
        self.child(l).and_then(|c| c.attr("w:val").or_else(|| c.attr("val")))
    }
    /// On/off property such as `<w:b/>` or `<w:b w:val="0"/>`.
    pub fn flag(&self, l: &str) -> Option<bool> {
        let c = self.child(l)?;
        Some(!matches!(c.attr("w:val"), Some("0" | "false" | "off" | "none")))
    }
    /// All descendant text.
    pub fn text(&self) -> String {
        let mut s = String::new();
        self.collect_text(&mut s);
        s
    }
    fn collect_text(&self, s: &mut String) {
        for c in &self.children {
            match c {
                Node::Text(t) => s.push_str(t),
                Node::El(e) => e.collect_text(s),
            }
        }
    }
    /// First descendant with this local name (depth first).
    pub fn find(&self, l: &str) -> Option<&El> {
        for e in self.elems() {
            if e.is(l) {
                return Some(e);
            }
            if let Some(f) = e.find(l) {
                return Some(f);
            }
        }
        None
    }
    pub fn find_all<'a>(&'a self, l: &str, out: &mut Vec<&'a El>) {
        for e in self.elems() {
            if e.is(l) {
                out.push(e);
            }
            e.find_all(l, out);
        }
    }
}

fn start(e: &BytesStart) -> El {
    let name = e.name().as_ref().to_string();
    let attrs = e
        .attributes()
        .flatten()
        .map(|a| {
            let k = a.key.as_ref().to_string();
            let v = a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map(|v| v.to_string()).unwrap_or_else(|_| a.value.to_string());
            (k, v)
        })
        .collect();
    El { name, attrs, children: Vec::new() }
}

fn push_text(stack: &mut [El], t: &str) {
    if t.is_empty() {
        return;
    }
    let top = stack.last_mut().unwrap();
    if let Some(Node::Text(prev)) = top.children.last_mut() {
        prev.push_str(t);
    } else {
        top.children.push(Node::Text(t.to_string()));
    }
}

/// Parse a whole XML document and return its root element.
pub fn parse(src: &str) -> Result<El, String> {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut r = Reader::from_str(src);
    let mut stack: Vec<El> = vec![El { name: "#root".into(), ..Default::default() }];
    loop {
        match r.read_event().map_err(|e| format!("XML error at {}: {e}", r.buffer_position()))? {
            Event::Start(e) => stack.push(start(&e)),
            Event::Empty(e) => {
                let el = start(&e);
                stack.last_mut().unwrap().children.push(Node::El(el));
            }
            Event::End(_) => {
                if stack.len() < 2 {
                    return Err("XML error: unbalanced end tag".into());
                }
                let el = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(Node::El(el));
            }
            Event::Text(t) => push_text(&mut stack, &t.xml10_content()),
            Event::CData(c) => push_text(&mut stack, &c.xml10_content()),
            Event::GeneralRef(g) => {
                let s = match g.resolve_char_ref() {
                    Ok(Some(c)) => c.to_string(),
                    _ => match g.into_inner().as_ref() {
                        "amp" => "&".into(),
                        "lt" => "<".into(),
                        "gt" => ">".into(),
                        "quot" => "\"".into(),
                        "apos" => "'".into(),
                        // an entity we can't resolve (DTD-defined): keep it as written
                        other => format!("&{other};"),
                    },
                };
                push_text(&mut stack, &s);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    while stack.len() > 1 {
        // tolerate unclosed elements
        let el = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(Node::El(el));
    }
    let root = stack.pop().unwrap();
    root.children.into_iter().find_map(|n| if let Node::El(e) = n { Some(e) } else { None }).ok_or_else(|| "XML error: no root element".to_string())
}

// ------------------------------------------------------------------ writing

/// Escape text / attribute content. Drops characters that are illegal in XML 1.0.
/// Tabs and line breaks become character references so they survive attribute value
/// normalization (alt text, author names) as well as in text.
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\t' => o.push_str("&#9;"),
            '\n' => o.push_str("&#10;"),
            '\r' => o.push_str("&#13;"),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => o.push(c),
        }
    }
    o
}

/// Text of an XML part: UTF-8, or UTF-16 when it starts with a byte order mark.
pub fn decode(b: &[u8]) -> String {
    let utf16 = |be: bool| {
        let units: Vec<u16> = b[2..].chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
        String::from_utf16_lossy(&units)
    };
    match b {
        [0xFF, 0xFE, ..] => utf16(false),
        [0xFE, 0xFF, ..] => utf16(true),
        _ => String::from_utf8_lossy(b).into_owned(),
    }
}

/// Largest single part and total unpacked size accepted from a zip package.
const MAX_PART: u64 = 256 * 1024 * 1024;
const MAX_TOTAL: u64 = 1024 * 1024 * 1024;

/// Unpack every file of a zip package (names lower-cased, leading '/' removed), with
/// limits that don't trust the sizes the archive claims.
pub fn unzip(bytes: &[u8], what: &str) -> Result<std::collections::HashMap<String, Vec<u8>>, String> {
    use std::io::Read;
    let mut a = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| format!("Not a valid {what} file ({e})"))?;
    let mut files = std::collections::HashMap::new();
    let mut total = 0u64;
    for i in 0..a.len() {
        let f = a.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().map(|n| n.trim_start_matches('/').to_lowercase()).unwrap_or_default();
        let mut v = Vec::with_capacity(f.size().min(16 * 1024 * 1024) as usize);
        f.take(MAX_PART + 1).read_to_end(&mut v).map_err(|e| e.to_string())?;
        if v.len() as u64 > MAX_PART {
            // too large to be a real document part: skip it
            continue;
        }
        total += v.len() as u64;
        if total > MAX_TOTAL {
            return Err(format!("This {what} file is too large to open."));
        }
        files.insert(name, v);
    }
    Ok(files)
}

/// FNV-1a 64-bit (stable across builds; used to detect external edits).
pub fn fnv64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_basic() {
        let e = parse(r#"<?xml version="1.0"?><w:p xmlns:w="x"><w:r><w:t xml:space="preserve"> a &amp; b&#x41;</w:t></w:r><w:b w:val="0"/></w:p>"#).unwrap();
        assert!(e.is("p"));
        assert_eq!(e.text(), " a & bA");
        assert_eq!(e.flag("b"), Some(false));
        assert_eq!(esc("<a&\"\u{1}"), "&lt;a&amp;&quot;");
    }
}

#[cfg(test)]
mod decode_tests {
    use super::*;

    #[test]
    fn utf16_parts_entities_and_attr_newlines() {
        let src = "<a x=\"1\">h\u{e9}</a>";
        let mut le = vec![0xFF, 0xFE];
        le.extend(src.encode_utf16().flat_map(|u| u.to_le_bytes()));
        let mut be = vec![0xFE, 0xFF];
        be.extend(src.encode_utf16().flat_map(|u| u.to_be_bytes()));
        assert_eq!(parse(&decode(&le)).unwrap().text(), "h\u{e9}");
        assert_eq!(parse(&decode(&be)).unwrap().text(), "h\u{e9}");
        assert_eq!(parse("<a>&nbsp;x</a>").unwrap().text(), "&nbsp;x");
        let e = parse(&format!("<a t=\"{}\"/>", esc("line1\nline2"))).unwrap();
        assert_eq!(e.attr("t"), Some("line1\nline2"));
    }
}
