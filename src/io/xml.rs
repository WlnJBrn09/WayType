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
                        _ => String::new(),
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
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\t' | '\n' | '\r' => o.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => o.push(c),
        }
    }
    o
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
