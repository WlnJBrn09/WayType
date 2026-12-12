//! Visual language: colors, icons and custom-painted widgets (Google Docs layout, WayType brand).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui,
};

use crate::fonts::{icon_family, icon_filled_family, ui_family, ui_medium};

// Brand
pub const ERROR_RED: Color32 = Color32::from_rgb(0xD9, 0x30, 0x25);
pub const GRAMMAR_BLUE: Color32 = Color32::from_rgb(0x1A, 0x6D, 0xE0);
pub const SUGGEST: Color32 = Color32::from_rgb(0x14, 0x8A, 0x5B);
pub const FIND_HL_CUR: Color32 = Color32::from_rgb(0xF9, 0xAB, 0x00);
pub const SELECTION_INACTIVE: Color32 = Color32::from_rgba_premultiplied(10, 10, 10, 40);

/// Every colour that differs between the light and dark themes.
pub struct Palette {
    pub accent: Color32,
    pub accent_dark: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub accent_softer: Color32,
    pub app_bg: Color32,
    pub toolbar_bg: Color32,
    pub surface: Color32,
    pub surface_dim: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub disabled: Color32,
    pub divider: Color32,
    pub light_divider: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub outline: Color32,
    pub page_border: Color32,
    pub tooltip_bg: Color32,
    pub selection: Color32,
    pub comment_hl: Color32,
    pub comment_hl_active: Color32,
    pub find_hl: Color32,
    pub link: Color32,
}

// Neutrals: Google Material 3 greys
pub const LIGHT: Palette = Palette {
    accent: Color32::from_rgb(0x5A, 0x4F, 0xE0),
    accent_dark: Color32::from_rgb(0x43, 0x38, 0xCA),
    accent_hover: Color32::from_rgb(0x43, 0x38, 0xCA),
    accent_soft: Color32::from_rgb(0xE4, 0xE1, 0xFC),
    accent_softer: Color32::from_rgb(0xEF, 0xED, 0xFE),
    app_bg: Color32::from_rgb(0xF9, 0xF9, 0xFD),
    toolbar_bg: Color32::from_rgb(0xEE, 0xEF, 0xFA),
    surface: Color32::WHITE,
    surface_dim: Color32::from_rgb(0xF6, 0xF7, 0xFC),
    text: Color32::from_rgb(0x1F, 0x1F, 0x1F),
    text2: Color32::from_rgb(0x44, 0x47, 0x46),
    text3: Color32::from_rgb(0x5F, 0x63, 0x68),
    disabled: Color32::from_rgb(0xA8, 0xAB, 0xAE),
    divider: Color32::from_rgb(0xC7, 0xC7, 0xC7),
    light_divider: Color32::from_rgb(0xE3, 0xE3, 0xE3),
    hover: Color32::from_rgba_premultiplied(17, 18, 18, 20),
    pressed: Color32::from_rgba_premultiplied(25, 26, 26, 31),
    outline: Color32::from_rgb(0x74, 0x77, 0x75),
    page_border: Color32::from_rgb(0xDA, 0xDC, 0xE0),
    tooltip_bg: Color32::from_rgb(0x3C, 0x40, 0x43),
    // Premultiplied: over white this lands on #C8C4F5 (brand-tinted, like Docs' #ACCEF7).
    selection: Color32::from_rgba_premultiplied(35, 31, 80, 90),
    comment_hl: Color32::from_rgb(0xFD, 0xF1, 0xC4),
    comment_hl_active: Color32::from_rgb(0xFB, 0xDB, 0x7A),
    find_hl: Color32::from_rgb(0xFC, 0xE8, 0xB2),
    link: Color32::from_rgb(0x11, 0x55, 0xCC),
};

pub const DARK: Palette = Palette {
    accent: Color32::from_rgb(0x76, 0x6C, 0xF0),
    accent_dark: Color32::from_rgb(0xB9, 0xB3, 0xFB),
    accent_hover: Color32::from_rgb(0x8C, 0x84, 0xF4),
    accent_soft: Color32::from_rgb(0x3A, 0x35, 0x6E),
    accent_softer: Color32::from_rgb(0x2D, 0x2A, 0x4E),
    app_bg: Color32::from_rgb(0x18, 0x18, 0x1C),
    toolbar_bg: Color32::from_rgb(0x27, 0x27, 0x30),
    surface: Color32::from_rgb(0x22, 0x22, 0x28),
    surface_dim: Color32::from_rgb(0x1D, 0x1D, 0x23),
    text: Color32::from_rgb(0xE6, 0xE6, 0xEA),
    text2: Color32::from_rgb(0xC4, 0xC7, 0xCC),
    text3: Color32::from_rgb(0x9A, 0xA0, 0xA6),
    disabled: Color32::from_rgb(0x5F, 0x63, 0x68),
    divider: Color32::from_rgb(0x4A, 0x4A, 0x52),
    light_divider: Color32::from_rgb(0x36, 0x36, 0x3E),
    hover: Color32::from_rgba_premultiplied(22, 22, 22, 22),
    pressed: Color32::from_rgba_premultiplied(36, 36, 36, 36),
    outline: Color32::from_rgb(0x8E, 0x91, 0x8F),
    page_border: Color32::from_rgb(0x3C, 0x3C, 0x44),
    tooltip_bg: Color32::from_rgb(0x5F, 0x63, 0x68),
    selection: Color32::from_rgba_premultiplied(56, 50, 130, 140),
    comment_hl: Color32::from_rgb(0x5A, 0x4A, 0x16),
    comment_hl_active: Color32::from_rgb(0x8A, 0x6D, 0x10),
    find_hl: Color32::from_rgb(0x6B, 0x55, 0x1A),
    link: Color32::from_rgb(0x8A, 0xB4, 0xF8),
};

static DARK_MODE: AtomicBool = AtomicBool::new(false);

pub fn is_dark() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}

pub fn pal() -> &'static Palette {
    if is_dark() { &DARK } else { &LIGHT }
}

/// Switch themes; call `apply_style` afterwards so egui's own widgets follow.
pub fn set_dark(on: bool) {
    DARK_MODE.store(on, Ordering::Relaxed);
}

macro_rules! palette_fns {
    ($($name:ident => $field:ident),* $(,)?) => {
        $(
            #[allow(non_snake_case)]
            #[inline]
            pub fn $name() -> Color32 {
                pal().$field
            }
        )*
    };
}

palette_fns! {
    ACCENT => accent,
    ACCENT_DARK => accent_dark,
    ACCENT_SOFT => accent_soft,
    ACCENT_SOFTER => accent_softer,
    APP_BG => app_bg,
    TOOLBAR_BG => toolbar_bg,
    SURFACE => surface,
    SURFACE_DIM => surface_dim,
    TEXT => text,
    TEXT2 => text2,
    TEXT3 => text3,
    DISABLED => disabled,
    DIVIDER => divider,
    LIGHT_DIVIDER => light_divider,
    HOVER => hover,
    PRESSED => pressed,
    OUTLINE => outline,
    PAGE_BORDER => page_border,
    TOOLTIP_BG => tooltip_bg,
    SELECTION => selection,
    COMMENT_HL => comment_hl,
    COMMENT_HL_ACTIVE => comment_hl_active,
    FIND_HL => find_hl,
    LINK => link,
}

/// Document colours as painted on screen. In dark mode the lightness is flipped (hue kept),
/// so a white page turns charcoal and black text turns light grey. Files are never changed.
pub fn doc_color(c: Color32) -> Color32 {
    if !is_dark() {
        return c;
    }
    let (r, g, b) = (c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    let d = mx - mn;
    let (h, sat) = if d < 1e-6 {
        (0.0, 0.0)
    } else {
        let sat = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
        let h = if mx == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if mx == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h * 60.0, sat)
    };
    // white -> 0.14 (page), black -> 0.88 (text)
    let l2 = 0.14 + (1.0 - l) * 0.74;
    let cc = (1.0 - (2.0 * l2 - 1.0).abs()) * sat;
    let x = cc * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l2 - cc / 2.0;
    let (r1, g1, b1) = match (h / 60.0) as i32 {
        0 => (cc, x, 0.0),
        1 => (x, cc, 0.0),
        2 => (0.0, cc, x),
        3 => (0.0, x, cc),
        4 => (x, 0.0, cc),
        _ => (cc, 0.0, x),
    };
    let to = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(to(r1), to(g1), to(b1), c.a())
}

pub fn ui_font(size: f32) -> FontId {
    FontId::new(size, ui_family())
}
pub fn ui_font_medium(size: f32) -> FontId {
    FontId::new(size, ui_medium())
}

static ICONS: OnceLock<HashMap<String, char>> = OnceLock::new();

/// Look up a Material Symbols glyph by name.
pub fn icon(name: &str) -> char {
    let map = ICONS.get_or_init(|| {
        let mut m = HashMap::new();
        for line in include_str!("../assets/icons/MSO.codepoints").lines() {
            let mut it = line.split_whitespace();
            if let (Some(n), Some(h)) = (it.next(), it.next()) {
                if let Some(c) = u32::from_str_radix(h, 16).ok().and_then(char::from_u32) {
                    m.insert(n.to_string(), c);
                }
            }
        }
        m
    });
    map.get(name).copied().unwrap_or('?')
}

pub fn paint_icon(ui: &Ui, center: egui::Pos2, name: &str, size: f32, color: Color32) {
    ui.painter().text(center, Align2::CENTER_CENTER, icon(name), FontId::new(size, icon_family()), color);
}

pub fn paint_icon_filled(ui: &Ui, center: egui::Pos2, name: &str, size: f32, color: Color32) {
    ui.painter().text(center, Align2::CENTER_CENTER, icon(name), FontId::new(size, icon_filled_family()), color);
}

/// Configure egui's own visuals to blend with the custom widgets.
pub fn apply_style(ctx: &egui::Context) {
    ctx.set_theme(if is_dark() { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.global_style_mut(|s| {
        s.visuals = if is_dark() { egui::Visuals::dark() } else { egui::Visuals::light() };
        s.visuals.panel_fill = APP_BG();
        s.visuals.window_fill = SURFACE();
        s.visuals.extreme_bg_color = SURFACE();
        s.visuals.faint_bg_color = SURFACE_DIM();
        s.visuals.selection.bg_fill = ACCENT_SOFT();
        s.visuals.selection.stroke = Stroke::new(1.0, ACCENT());
        s.visuals.hyperlink_color = LINK();
        s.visuals.override_text_color = Some(TEXT());
        s.visuals.window_corner_radius = CornerRadius::same(8);
        s.visuals.menu_corner_radius = CornerRadius::same(4);
        s.visuals.window_stroke = Stroke::new(1.0, LIGHT_DIVIDER());
        s.visuals.text_cursor.stroke = Stroke::new(1.5, ACCENT());
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, OUTLINE());
        s.visuals.widgets.inactive.corner_radius = CornerRadius::same(4);
        s.visuals.widgets.hovered.corner_radius = CornerRadius::same(4);
        s.visuals.widgets.active.corner_radius = CornerRadius::same(4);
        s.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, TEXT());
        s.visuals.widgets.active.bg_stroke = Stroke::new(2.0, ACCENT());
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        s.text_styles.insert(egui::TextStyle::Body, ui_font(14.0));
        s.text_styles.insert(egui::TextStyle::Button, ui_font(14.0));
        s.text_styles.insert(egui::TextStyle::Small, ui_font(12.0));
        s.text_styles.insert(egui::TextStyle::Heading, ui_font(22.0));
        s.text_styles.insert(egui::TextStyle::Monospace, FontId::new(13.0, egui::FontFamily::Name("OpenMono Kinky-0".into())));
        s.interaction.tooltip_delay = 0.5;
    });
}

// ------------------------------------------------------------- tooltips

/// Docs-style dark tooltip shown below a hovered widget.
pub fn tooltip(ui: &Ui, resp: &Response, text: &str) {
    if text.is_empty() || !resp.hovered() || ui.ctx().input(|i| i.pointer.any_down()) {
        return;
    }
    let id = resp.id.with("tt");
    let now = ui.ctx().input(|i| i.time);
    let start: f64 = ui.ctx().data_mut(|d| *d.get_temp_mut_or(id, now));
    let frame = ui.ctx().cumulative_frame_nr();
    ui.ctx().data_mut(|d| d.insert_temp(id.with("seen"), frame));
    if now - start < 0.45 {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        return;
    }
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("wt_tooltip")));
    let galley = painter.layout_no_wrap(text.to_string(), ui_font(12.0), Color32::WHITE);
    let size = galley.size() + vec2(16.0, 10.0);
    let screen = ui.ctx().content_rect();
    let mut pos = pos2(resp.rect.center().x - size.x / 2.0, resp.rect.bottom() + 4.0);
    pos.x = clampf(pos.x, 4.0, screen.right() - size.x - 4.0);
    if pos.y + size.y > screen.bottom() {
        pos.y = resp.rect.top() - size.y - 4.0;
    }
    let r = Rect::from_min_size(pos, size);
    painter.rect_filled(r, 4.0, TOOLTIP_BG());
    painter.galley(r.min + vec2(8.0, 5.0), galley, Color32::WHITE);
}

/// Reset hover timers for tooltips that weren't hovered this frame.
pub fn tooltip_gc(ui: &Ui, resp: &Response) {
    if !resp.hovered() {
        let id = resp.id.with("tt");
        ui.ctx().data_mut(|d| d.remove::<f64>(id));
    }
}

// ------------------------------------------------------------- buttons

pub fn icon_button(ui: &mut Ui, name: &str, tip: &str, active: bool, enabled: bool) -> Response {
    icon_button_sized(ui, name, tip, active, enabled, vec2(28.0, 28.0), 20.0)
}

pub fn icon_button_sized(ui: &mut Ui, name: &str, tip: &str, active: bool, enabled: bool, size: egui::Vec2, isz: f32) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let p = ui.painter();
    if active {
        p.rect_filled(rect, 4.0, ACCENT_SOFT());
    } else if resp.is_pointer_button_down_on() && enabled {
        p.rect_filled(rect, 4.0, PRESSED());
    } else if resp.hovered() && enabled {
        p.rect_filled(rect, 4.0, HOVER());
    }
    let col = if !enabled {
        DISABLED()
    } else if active {
        ACCENT_DARK()
    } else {
        TEXT2()
    };
    paint_icon(ui, rect.center(), name, isz, col);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    tooltip_gc(ui, &resp);
    tooltip(ui, &resp, tip);
    resp
}

/// Round icon button (title bar style).
pub fn round_icon_button(ui: &mut Ui, name: &str, tip: &str, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    if resp.hovered() {
        ui.painter().circle_filled(rect.center(), size / 2.0, HOVER());
    }
    paint_icon(ui, rect.center(), name, 20.0, TEXT2());
    tooltip_gc(ui, &resp);
    tooltip(ui, &resp, tip);
    resp
}

/// Toolbar dropdown: text + arrow.
pub fn dropdown_button(ui: &mut Ui, text: &str, width: f32, tip: &str, font: FontId, open: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
    let p = ui.painter();
    if open {
        p.rect_filled(rect, 4.0, ACCENT_SOFT());
    } else if resp.hovered() {
        p.rect_filled(rect, 4.0, HOVER());
    }
    // Docs truncates long names with an ellipsis ("PT Sa...")
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, TEXT());
    job.wrap = egui::text::TextWrapping { max_width: (width - 30.0).max(8.0), max_rows: 1, break_anywhere: true, overflow_character: Some('\u{2026}') };
    let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
    p.galley(pos2(rect.left() + 8.0, rect.center().y - g.size().y / 2.0), g, TEXT());
    paint_icon(ui, pos2(rect.right() - 12.0, rect.center().y), if open { "arrow_drop_up" } else { "arrow_drop_down" }, 20.0, TEXT2());
    tooltip_gc(ui, &resp);
    tooltip(ui, &resp, tip);
    resp
}

/// Docs-style timestamp for comments and suggestions: "9:09 PM Today", "Dec 6", "Dec 6, 2025".
/// Accepts the RFC 3339 / ISO strings stored in documents; anything else is shown as is.
pub fn nice_date(s: &str) -> String {
    let parsed = chrono::DateTime::parse_from_rfc3339(s).map(|d| d.with_timezone(&chrono::Local)).ok().or_else(|| {
        chrono::NaiveDateTime::parse_from_str(s.trim_end_matches('Z'), "%Y-%m-%dT%H:%M:%S").ok().map(|n| chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(n, chrono::Utc).with_timezone(&chrono::Local))
    });
    let Some(d) = parsed else { return s.to_string() };
    let now = chrono::Local::now();
    if d.date_naive() == now.date_naive() {
        format!("{} Today", d.format("%-I:%M %p"))
    } else if d.date_naive() == now.date_naive() - chrono::Days::new(1) {
        format!("{} Yesterday", d.format("%-I:%M %p"))
    } else if d.format("%Y").to_string() == now.format("%Y").to_string() {
        d.format("%-I:%M %p %b %-d").to_string()
    } else {
        d.format("%b %-d, %Y").to_string()
    }
}

/// `clamp` that never panics: when the bounds cross (tiny windows) the lower one wins.
pub fn clampf(v: f32, lo: f32, hi: f32) -> f32 {
    v.min(hi).max(lo)
}

pub fn toolbar_sep(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 28.0), Sense::hover());
    ui.painter().line_segment([pos2(rect.center().x, rect.top() + 4.0), pos2(rect.center().x, rect.bottom() - 4.0)], Stroke::new(1.0, DIVIDER()));
}

/// Filled pill button (primary dialog action).
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    pill_button(ui, text, true, true)
}

pub fn secondary_button(ui: &mut Ui, text: &str) -> Response {
    pill_button(ui, text, false, true)
}

pub fn pill_button(ui: &mut Ui, text: &str, primary: bool, enabled: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), ui_font_medium(14.0), Color32::WHITE);
    let w = galley.size().x + 48.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w.max(72.0), 36.0), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    if primary {
        let bg = if !enabled {
            LIGHT_DIVIDER()
        } else if resp.hovered() {
            pal().accent_hover
        } else {
            ACCENT()
        };
        p.rect_filled(rect, 18.0, bg);
        p.text(rect.center(), Align2::CENTER_CENTER, text, ui_font_medium(14.0), if enabled { Color32::WHITE } else { DISABLED() });
    } else {
        if resp.hovered() && enabled {
            p.rect_filled(rect, 18.0, ACCENT_SOFTER());
        }
        p.text(rect.center(), Align2::CENTER_CENTER, text, ui_font_medium(14.0), if enabled { ACCENT() } else { DISABLED() });
    }
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// Outlined pill button (like "Share" in its neutral state).
pub fn outlined_button(ui: &mut Ui, text: &str, icon_name: Option<&str>) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), ui_font_medium(14.0), TEXT());
    let w = galley.size().x + 32.0 + if icon_name.is_some() { 26.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
    let p = ui.painter();
    p.rect_stroke(rect.shrink(0.5), 18.0, Stroke::new(1.0, OUTLINE()), StrokeKind::Inside);
    if resp.hovered() {
        p.rect_filled(rect, 18.0, ACCENT_SOFTER());
    }
    let mut x = rect.left() + 16.0;
    if let Some(n) = icon_name {
        paint_icon(ui, pos2(x + 9.0, rect.center().y), n, 18.0, ACCENT());
        x += 26.0;
    }
    ui.painter().text(pos2(x, rect.center().y), Align2::LEFT_CENTER, text, ui_font_medium(14.0), ACCENT());
    resp
}

pub fn checkbox(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), ui_font(14.0), TEXT());
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0 + galley.size().x + 4.0, 28.0), Sense::click());
    if resp.clicked() {
        *value = !*value;
    }
    let b = Rect::from_center_size(pos2(rect.left() + 11.0, rect.center().y), vec2(16.0, 16.0));
    // hover halo first, so the box is drawn over it
    if resp.hovered() {
        ui.painter().circle_filled(b.center(), 16.0, HOVER());
    }
    let p = ui.painter();
    if *value {
        p.rect_filled(b, 2.0, ACCENT());
        paint_icon(ui, b.center(), "check", 16.0, Color32::WHITE);
    } else {
        p.rect_stroke(b, 2.0, Stroke::new(2.0, TEXT2()), StrokeKind::Inside);
    }
    ui.painter().galley(pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0), galley, TEXT());
    resp
}

pub fn radio(ui: &mut Ui, selected: bool, label: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), ui_font(14.0), TEXT());
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0 + galley.size().x + 4.0, 28.0), Sense::click());
    let c = pos2(rect.left() + 11.0, rect.center().y);
    let p = ui.painter();
    if resp.hovered() {
        p.circle_filled(c, 16.0, HOVER());
    }
    p.circle_stroke(c, 8.0, Stroke::new(2.0, if selected { ACCENT() } else { TEXT2() }));
    if selected {
        p.circle_filled(c, 4.5, ACCENT());
    }
    p.galley(pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0), galley, TEXT());
    resp
}

/// Material outlined text field.
pub fn text_field(ui: &mut Ui, value: &mut String, width: f32, hint: &str) -> Response {
    let te = egui::TextEdit::singleline(value)
        .hint_text(egui::RichText::new(hint).font(ui_font(14.0)).color(TEXT3()))
        .desired_width(width - 16.0)
        .font(ui_font(14.0))
        .margin(egui::Margin::symmetric(8, 7))
        .align(egui::Align2::LEFT_CENTER)
        .frame(egui::Frame::NONE);
    let r = ui
        .scope(|ui| {
            let resp = ui.add(te);
            let rect = resp.rect;
            let focused = resp.has_focus();
            ui.painter().rect_stroke(
                rect,
                4.0,
                if focused { Stroke::new(2.0, ACCENT()) } else { Stroke::new(1.0, OUTLINE()) },
                StrokeKind::Inside,
            );
            resp
        })
        .inner;
    r
}

/// Labeled select box. Returns the newly picked index.
pub fn select(ui: &mut Ui, id: Id, current: &str, options: &[String], width: f32) -> Option<usize> {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let open_id = id.with("open");
    let mut open = ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
    let p = ui.painter();
    p.rect_stroke(rect, 4.0, if open { Stroke::new(2.0, ACCENT()) } else { Stroke::new(1.0, OUTLINE()) }, StrokeKind::Inside);
    p.with_clip_rect(rect.shrink(2.0)).text(pos2(rect.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, current, ui_font(14.0), TEXT());
    paint_icon(ui, pos2(rect.right() - 16.0, rect.center().y), "arrow_drop_down", 22.0, TEXT2());
    if resp.clicked() {
        open = !open;
    }
    let mut picked = None;
    if open {
        let area = egui::Area::new(id.with("pop")).order(egui::Order::Foreground).fixed_pos(rect.left_bottom() + vec2(0.0, 2.0)).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).fill(Color32::WHITE).inner_margin(egui::Margin::symmetric(0, 6)).show(ui, |ui| {
                ui.set_min_width(width);
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for (i, o) in options.iter().enumerate() {
                        let (r, rr) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
                        if rr.hovered() {
                            ui.painter().rect_filled(r, 0.0, HOVER());
                        }
                        if o == current {
                            ui.painter().rect_filled(r, 0.0, ACCENT_SOFTER());
                        }
                        ui.painter().text(pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, o, ui_font(14.0), TEXT());
                        if rr.clicked() {
                            picked = Some(i);
                        }
                    }
                });
            });
        });
        let clicked_outside = ui.ctx().input(|i| i.pointer.any_pressed())
            && !area.response.rect.contains(ui.ctx().input(|i| i.pointer.interact_pos().unwrap_or_default()))
            && !rect.contains(ui.ctx().input(|i| i.pointer.interact_pos().unwrap_or_default()));
        if picked.is_some() || clicked_outside {
            open = false;
        }
    }
    ui.data_mut(|d| d.insert_temp(open_id, open));
    picked
}

/// Section label inside panels/dialogs.
pub fn label(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).font(ui_font(size)).color(color)).selectable(false))
}

pub fn label_medium(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).font(ui_font_medium(size)).color(color)).selectable(false))
}

pub fn to_c32(c: crate::model::Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

pub fn from_c32(c: Color32) -> crate::model::Rgb {
    crate::model::Rgb(c.r(), c.g(), c.b())
}

/// Paint a drop shadow behind popups.
pub fn shadow(painter: &egui::Painter, rect: Rect, radius: f32) {
    for i in 1..=6 {
        let a = (10 - i).max(1) as u8;
        painter.rect_filled(rect.expand(i as f32).translate(vec2(0.0, i as f32 * 0.5)), radius + i as f32, Color32::from_black_alpha(a));
    }
}

/// Docs color palette rows used by the text/highlight color pickers.
pub const COLOR_GRID: [[u32; 10]; 8] = [
    [0x000000, 0x434343, 0x666666, 0x999999, 0xB7B7B7, 0xCCCCCC, 0xD9D9D9, 0xEFEFEF, 0xF3F3F3, 0xFFFFFF],
    [0x980000, 0xFF0000, 0xFF9900, 0xFFFF00, 0x00FF00, 0x00FFFF, 0x4A86E8, 0x0000FF, 0x9900FF, 0xFF00FF],
    [0xE6B8AF, 0xF4CCCC, 0xFCE5CD, 0xFFF2CC, 0xD9EAD3, 0xD0E0E3, 0xC9DAF8, 0xCFE2F3, 0xD9D2E9, 0xEAD1DC],
    [0xDD7E6B, 0xEA9999, 0xF9CB9C, 0xFFE599, 0xB6D7A8, 0xA2C4C9, 0xA4C2F4, 0x9FC5E8, 0xB4A7D6, 0xD5A6BD],
    [0xCC4125, 0xE06666, 0xF6B26B, 0xFFD966, 0x93C47D, 0x76A5AF, 0x6D9EEB, 0x6FA8DC, 0x8E7CC3, 0xC27BA0],
    [0xA61C00, 0xCC0000, 0xE69138, 0xF1C232, 0x6AA84F, 0x45818E, 0x3C78D8, 0x3D85C6, 0x674EA7, 0xA64D79],
    [0x85200C, 0x990000, 0xB45F06, 0xBF9000, 0x38761D, 0x134F5C, 0x1155CC, 0x0B5394, 0x351C75, 0x741B47],
    [0x5B0F00, 0x660000, 0x783F04, 0x7F6000, 0x274E13, 0x0C343D, 0x1C4587, 0x073763, 0x20124D, 0x4C1130],
];

pub fn rgb_u32(v: u32) -> crate::model::Rgb {
    crate::model::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Pick a one-off colour for the current theme.
pub fn themed(light: Color32, dark: Color32) -> Color32 {
    if is_dark() { dark } else { light }
}
