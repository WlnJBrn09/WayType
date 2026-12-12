use serde::{Deserialize, Serialize};

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, PartialOrd, Ord, Default)]
pub enum StyleId {
    #[default]
    Normal,
    Title,
    Subtitle,
    H1,
    H2,
    H3,
    H4,
    H5,
    H6,
}

impl StyleId {
    pub const ALL: [StyleId; 9] = [
        StyleId::Normal,
        StyleId::Title,
        StyleId::Subtitle,
        StyleId::H1,
        StyleId::H2,
        StyleId::H3,
        StyleId::H4,
        StyleId::H5,
        StyleId::H6,
    ];
    pub fn name(self) -> &'static str {
        match self {
            StyleId::Normal => "Normal text",
            StyleId::Title => "Title",
            StyleId::Subtitle => "Subtitle",
            StyleId::H1 => "Heading 1",
            StyleId::H2 => "Heading 2",
            StyleId::H3 => "Heading 3",
            StyleId::H4 => "Heading 4",
            StyleId::H5 => "Heading 5",
            StyleId::H6 => "Heading 6",
        }
    }
    /// docx style id
    pub fn docx_id(self) -> &'static str {
        match self {
            StyleId::Normal => "Normal",
            StyleId::Title => "Title",
            StyleId::Subtitle => "Subtitle",
            StyleId::H1 => "Heading1",
            StyleId::H2 => "Heading2",
            StyleId::H3 => "Heading3",
            StyleId::H4 => "Heading4",
            StyleId::H5 => "Heading5",
            StyleId::H6 => "Heading6",
        }
    }
    pub fn from_docx(id: &str) -> StyleId {
        let l = id.to_ascii_lowercase().replace([' ', '_', '-'], "");
        match l.as_str() {
            "title" => StyleId::Title,
            "subtitle" => StyleId::Subtitle,
            "heading1" | "h1" => StyleId::H1,
            "heading2" | "h2" => StyleId::H2,
            "heading3" | "h3" => StyleId::H3,
            "heading4" | "h4" => StyleId::H4,
            "heading5" | "h5" => StyleId::H5,
            "heading6" | "h6" | "heading7" | "heading8" | "heading9" => StyleId::H6,
            _ => StyleId::Normal,
        }
    }
    pub fn heading_level(self) -> Option<u8> {
        match self {
            StyleId::Title => Some(0),
            StyleId::H1 => Some(1),
            StyleId::H2 => Some(2),
            StyleId::H3 => Some(3),
            StyleId::H4 => Some(4),
            StyleId::H5 => Some(5),
            StyleId::H6 => Some(6),
            _ => None,
        }
    }
    /// Level used by the outline / table of contents (Title & H1..H6).
    pub fn outline_level(self) -> Option<u8> {
        match self {
            StyleId::Title => Some(1),
            StyleId::H1 => Some(1),
            StyleId::H2 => Some(2),
            StyleId::H3 => Some(3),
            StyleId::H4 => Some(4),
            StyleId::H5 => Some(5),
            StyleId::H6 => Some(6),
            _ => None,
        }
    }
    pub fn from_heading(level: u8) -> StyleId {
        match level {
            1 => StyleId::H1,
            2 => StyleId::H2,
            3 => StyleId::H3,
            4 => StyleId::H4,
            5 => StyleId::H5,
            _ => StyleId::H6,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct StyleDef {
    pub char: CharProps,
    pub para: ParaProps,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(from = "RawStyleSheet")]
pub struct StyleSheet {
    pub defs: BTreeMap<StyleId, StyleDef>,
}

/// A stylesheet as stored in a file or the settings; may lack built-in styles.
#[derive(Deserialize)]
struct RawStyleSheet {
    #[serde(default)]
    defs: BTreeMap<StyleId, StyleDef>,
}

impl From<RawStyleSheet> for StyleSheet {
    fn from(r: RawStyleSheet) -> Self {
        let mut s = StyleSheet { defs: r.defs };
        s.fill_missing();
        s
    }
}

pub const DEFAULT_FONT: &str = "Arimo";

fn sd(size: f32, color: Option<Rgb>, italic: bool, before: f32, after: f32) -> StyleDef {
    StyleDef {
        char: CharProps {
            font: None,
            size: Some(size),
            color,
            italic: if italic { Some(true) } else { None },
            ..Default::default()
        },
        para: ParaProps {
            space_before: Some(before),
            space_after: Some(after),
            keep_with_next: Some(true),
            ..Default::default()
        },
    }
}

impl Default for StyleSheet {
    fn default() -> Self {
        let mut defs = BTreeMap::new();
        defs.insert(
            StyleId::Normal,
            StyleDef {
                char: CharProps {
                    font: Some(DEFAULT_FONT.into()),
                    size: Some(11.0),
                    bold: Some(false),
                    italic: Some(false),
                    underline: Some(false),
                    strike: Some(false),
                    color: Some(Rgb::BLACK),
                    highlight: None,
                    vert: Some(VertAlign::Baseline),
                },
                para: ParaProps {
                    align: Some(Align::Justify),
                    line_spacing: Some(1.15),
                    space_before: Some(0.0),
                    space_after: Some(0.0),
                    indent_left: Some(0.0),
                    indent_right: Some(0.0),
                    indent_first: Some(0.0),
                    keep_with_next: Some(false),
                    keep_together: Some(false),
                    page_break_before: Some(false),
                    shading: None,
                    border: None,
                },
            },
        );
        defs.insert(StyleId::Title, sd(26.0, None, false, 0.0, 3.0));
        defs.insert(StyleId::Subtitle, sd(15.0, Some(Rgb(0x66, 0x66, 0x66)), false, 0.0, 16.0));
        defs.insert(StyleId::H1, sd(20.0, None, false, 20.0, 6.0));
        defs.insert(StyleId::H2, sd(16.0, None, false, 18.0, 6.0));
        defs.insert(StyleId::H3, sd(14.0, Some(Rgb(0x43, 0x43, 0x43)), false, 16.0, 4.0));
        defs.insert(StyleId::H4, sd(12.0, Some(Rgb(0x66, 0x66, 0x66)), false, 14.0, 4.0));
        defs.insert(StyleId::H5, sd(11.0, Some(Rgb(0x66, 0x66, 0x66)), false, 12.0, 4.0));
        defs.insert(StyleId::H6, sd(11.0, Some(Rgb(0x66, 0x66, 0x66)), true, 12.0, 4.0));
        StyleSheet { defs }
    }
}

impl StyleSheet {
    /// Add the default definition of every built-in style that is missing.
    pub fn fill_missing(&mut self) {
        for (id, d) in StyleSheet::default().defs {
            self.defs.entry(id).or_insert(d);
        }
    }
    pub fn normal(&self) -> &StyleDef {
        static FALLBACK: std::sync::LazyLock<StyleDef> = std::sync::LazyLock::new(|| StyleSheet::default().defs[&StyleId::Normal].clone());
        self.defs.get(&StyleId::Normal).unwrap_or(&FALLBACK)
    }
    /// Style definition merged on top of Normal.
    pub fn get(&self, id: StyleId) -> StyleDef {
        let n = self.normal();
        if id == StyleId::Normal {
            return n.clone();
        }
        match self.defs.get(&id) {
            Some(d) => StyleDef { char: n.char.merged(&d.char), para: n.para.merged(&d.para) },
            None => n.clone(),
        }
    }
    pub fn finish_char(&self, c: &CharProps) -> ResolvedChar {
        ResolvedChar {
            font: c.font.clone().unwrap_or_else(|| DEFAULT_FONT.into()),
            size: c.size.unwrap_or(11.0).clamp(1.0, 400.0),
            bold: c.bold.unwrap_or(false),
            italic: c.italic.unwrap_or(false),
            underline: c.underline.unwrap_or(false),
            strike: c.strike.unwrap_or(false),
            color: c.color.unwrap_or(Rgb::BLACK),
            highlight: c.highlight,
            vert: c.vert.unwrap_or_default(),
        }
    }
    pub fn finish_para(p: &ParaProps) -> ResolvedPara {
        ResolvedPara {
            align: p.align.unwrap_or_default(),
            line_spacing: p.line_spacing.unwrap_or(1.15),
            space_before: p.space_before.unwrap_or(0.0),
            space_after: p.space_after.unwrap_or(0.0),
            indent_left: p.indent_left.unwrap_or(0.0),
            indent_right: p.indent_right.unwrap_or(0.0),
            indent_first: p.indent_first.unwrap_or(0.0),
            keep_with_next: p.keep_with_next.unwrap_or(false),
            keep_together: p.keep_together.unwrap_or(false),
            page_break_before: p.page_break_before.unwrap_or(false),
            shading: p.shading,
            border: p.border.clone(),
        }
    }
}
