//! Bundled fonts, egui registration and text measurement.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, FontId};

/// The six document font families shipped with WayType.
pub const FAMILIES: [&str; 6] = ["Arimo", "Roboto", "Open Sans", "OpenMono Kinky", "Lato", "STIX Two Text"];

macro_rules! font_files {
    ($($name:literal => $file:literal),* $(,)?) => {
        pub const FONT_FILES: &[(&str, &[u8])] = &[
            $(($name, include_bytes!(concat!("../assets/fonts/", $file)))),*
        ];
    };
}

font_files! {
    "Arimo-0" => "Arimo-Regular.ttf",
    "Arimo-1" => "Arimo-Bold.ttf",
    "Arimo-2" => "Arimo-Italic.ttf",
    "Arimo-3" => "Arimo-BoldItalic.ttf",
    "Roboto-0" => "Roboto-Regular.ttf",
    "Roboto-1" => "Roboto-Bold.ttf",
    "Roboto-2" => "Roboto-Italic.ttf",
    "Roboto-3" => "Roboto-BoldItalic.ttf",
    "Open Sans-0" => "OpenSans-Regular.ttf",
    "Open Sans-1" => "OpenSans-Bold.ttf",
    "Open Sans-2" => "OpenSans-Italic.ttf",
    "Open Sans-3" => "OpenSans-BoldItalic.ttf",
    "OpenMono Kinky-0" => "OpenMonoKinky-Regular.ttf",
    "OpenMono Kinky-1" => "OpenMonoKinky-Bold.ttf",
    "OpenMono Kinky-2" => "OpenMonoKinky-Italic.ttf",
    "OpenMono Kinky-3" => "OpenMonoKinky-BoldItalic.ttf",
    "Lato-0" => "Lato-Regular.ttf",
    "Lato-1" => "Lato-Bold.ttf",
    "Lato-2" => "Lato-Italic.ttf",
    "Lato-3" => "Lato-BoldItalic.ttf",
    "STIX Two Text-0" => "STIXTwoText-Regular.ttf",
    "STIX Two Text-1" => "STIXTwoText-Bold.ttf",
    "STIX Two Text-2" => "STIXTwoText-Italic.ttf",
    "STIX Two Text-3" => "STIXTwoText-BoldItalic.ttf",
    "Roboto-Medium" => "Roboto-Medium.ttf",
}

pub const ICONS_OUTLINED: &[u8] = include_bytes!("../assets/icons/MaterialSymbolsOutlined.ttf");
pub const ICONS_FILLED: &[u8] = include_bytes!("../assets/icons/MaterialSymbolsFilled.ttf");

/// UI font families.
pub fn ui_family() -> FontFamily {
    FontFamily::Name("ui".into())
}
pub fn ui_medium() -> FontFamily {
    FontFamily::Name("ui-medium".into())
}
pub fn icon_family() -> FontFamily {
    FontFamily::Name("icons".into())
}
pub fn icon_filled_family() -> FontFamily {
    FontFamily::Name("icons-filled".into())
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct FontKey {
    pub fam: u8,
    pub bold: bool,
    pub italic: bool,
}

impl FontKey {
    pub fn new(name: &str, bold: bool, italic: bool) -> FontKey {
        FontKey { fam: family_index(name), bold, italic }
    }
    pub fn variant(&self) -> usize {
        (self.bold as usize) | ((self.italic as usize) << 1)
    }
    pub fn family(&self) -> FontFamily {
        FontFamily::Name(format!("{}-{}", FAMILIES[self.fam as usize], self.variant()).into())
    }
    pub fn name(&self) -> &'static str {
        FAMILIES[self.fam as usize]
    }
    pub fn file(&self) -> &'static [u8] {
        let key = format!("{}-{}", self.name(), self.variant());
        FONT_FILES.iter().find(|(n, _)| *n == key).map(|(_, b)| *b).unwrap_or(FONT_FILES[0].1)
    }
}

/// Map any font name (including imported Word fonts) to one of the bundled families.
pub fn family_index(name: &str) -> u8 {
    let l = name.to_ascii_lowercase();
    if let Some(i) = FAMILIES.iter().position(|f| f.eq_ignore_ascii_case(name)) {
        return i as u8;
    }
    if l.contains("roboto") {
        1
    } else if l.contains("open sans") || l.contains("opensans") || l.contains("segoe") || l.contains("verdana") {
        2
    } else if l.contains("mono") || l.contains("courier") || l.contains("consol") || l.contains("code") {
        3
    } else if l.contains("lato") || l.contains("calibri") || l.contains("tahoma") {
        4
    } else if l.contains("stix")
        || l.contains("times")
        || l.contains("georgia")
        || l.contains("serif") && !l.contains("sans")
        || l.contains("garamond")
        || l.contains("cambria")
        || l.contains("merriweather")
        || l.contains("playfair")
        || l.contains("book")
    {
        5
    } else {
        0
    }
}

/// Canonical (bundled) display name of a font name.
pub fn canonical(name: &str) -> &'static str {
    FAMILIES[family_index(name) as usize]
}

pub fn install(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let fallbacks: Vec<String> = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, bytes) in FONT_FILES {
        defs.font_data.insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
    }
    defs.font_data.insert("icons".into(), Arc::new(FontData::from_static(ICONS_OUTLINED)));
    defs.font_data.insert("icons-filled".into(), Arc::new(FontData::from_static(ICONS_FILLED)));
    for fam in FAMILIES {
        for v in 0..4 {
            let key = format!("{fam}-{v}");
            let mut list = vec![key.clone()];
            // fall back to the same family's regular face, then STIX (math) and egui defaults (emoji)
            if v != 0 {
                list.push(format!("{fam}-0"));
            }
            list.push("STIX Two Text-0".into());
            list.extend(fallbacks.iter().cloned());
            defs.families.insert(FontFamily::Name(key.into()), list);
        }
    }
    let mut ui = vec!["Roboto-0".to_string()];
    ui.extend(fallbacks.iter().cloned());
    defs.families.insert(ui_family(), ui.clone());
    let mut med = vec!["Roboto-Medium".to_string()];
    med.extend(fallbacks.iter().cloned());
    defs.families.insert(ui_medium(), med);
    defs.families.insert(icon_family(), vec!["icons".into()]);
    defs.families.insert(icon_filled_family(), vec!["icons-filled".into()]);
    // Make Roboto the default proportional UI font.
    defs.families.insert(FontFamily::Proportional, ui);
    ctx.set_fonts(defs);
}

/// Reference size at which text is measured; widths scale linearly.
pub const REF: f32 = 64.0;

#[derive(Debug)]
pub struct Measured {
    /// Cumulative x offset of every char boundary at REF size (len = chars + 1).
    pub xs: Vec<f32>,
}

impl Measured {
    pub fn width(&self) -> f32 {
        *self.xs.last().unwrap_or(&0.0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub ascent: f32,
    pub height: f32,
}

#[derive(Default)]
pub struct MeasureCache {
    words: HashMap<(FontKey, String), Arc<Measured>>,
    metrics: HashMap<FontKey, Metrics>,
}

impl MeasureCache {
    pub fn clear_if_big(&mut self) {
        if self.words.len() > 300_000 {
            self.words.clear();
        }
    }
}

/// Measurement interface used by the layout engine.
pub trait Measure {
    /// Char boundary offsets for `text` at `size` (points).
    fn measure(&mut self, text: &str, font: FontKey) -> Arc<Measured>;
    fn metrics(&mut self, font: FontKey) -> Metrics;
}

pub struct EguiMeasure<'a, 'b> {
    pub fonts: &'a mut egui::epaint::text::FontsView<'b>,
    pub cache: &'a mut MeasureCache,
}

impl Measure for EguiMeasure<'_, '_> {
    fn measure(&mut self, text: &str, font: FontKey) -> Arc<Measured> {
        if let Some(m) = self.cache.words.get(&(font, text.to_string())) {
            return m.clone();
        }
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::new(REF, font.family()), egui::Color32::BLACK);
        job.round_output_to_gui = false;
        let galley = self.fonts.layout_job(job);
        let n = text.chars().count();
        let mut xs = Vec::with_capacity(n + 1);
        if let Some(row) = galley.rows.first() {
            for g in row.row.glyphs.iter().take(n) {
                xs.push(g.pos.x);
            }
            let end = row.row.glyphs.last().map(|g| g.pos.x + g.advance_width).unwrap_or(0.0);
            while xs.len() < n {
                xs.push(end);
            }
            xs.push(end);
        } else {
            xs = vec![0.0; n + 1];
        }
        // Ensure monotonic
        for i in 1..xs.len() {
            if xs[i] < xs[i - 1] {
                xs[i] = xs[i - 1];
            }
        }
        let m = Arc::new(Measured { xs });
        self.cache.words.insert((font, text.to_string()), m.clone());
        m
    }
    fn metrics(&mut self, font: FontKey) -> Metrics {
        if let Some(m) = self.cache.metrics.get(&font) {
            return *m;
        }
        let mut job = egui::text::LayoutJob::simple_singleline("Hxg".into(), FontId::new(REF, font.family()), egui::Color32::BLACK);
        job.round_output_to_gui = false;
        let galley = self.fonts.layout_job(job);
        let m = galley
            .rows
            .first()
            .and_then(|r| r.row.glyphs.first())
            .map(|g| Metrics { ascent: g.font_face_ascent, height: g.font_face_height })
            .unwrap_or(Metrics { ascent: REF * 0.9, height: REF * 1.15 });
        self.cache.metrics.insert(font, m);
        m
    }
}
