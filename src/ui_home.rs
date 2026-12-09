//! Home screen: new document / template strip and recent documents.

use std::path::PathBuf;
use std::sync::Arc;

use egui::{pos2, vec2, Align2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};

use crate::app::{App, Dialog};
use crate::editor::Editor;
use crate::layout::{layout_tab, LayoutOpts};
use crate::model::*;
use crate::render::{paint_doc, PaintOpts, View};
use crate::theme::*;

/// A laid-out document used only to paint a first-page thumbnail.
pub struct Thumb {
    pub ed: Editor,
}

fn build_thumb(app: &mut App, ctx: &egui::Context, doc: Document) -> Arc<Thumb> {
    let mut ed = Editor::new(doc, None, String::new());
    let opts = LayoutOpts { pageless: false, pageless_width: 0.0, prev_heading_pages: Default::default() };
    let cache = &mut app.measure;
    let lay = ctx.fonts_mut(|f| {
        let mut m = crate::fonts::EguiMeasure { fonts: f, cache };
        layout_tab(&ed.doc, 0, &mut m, &opts)
    });
    ed.layout = Arc::new(lay);
    Arc::new(Thumb { ed })
}

fn thumb_for(app: &mut App, ctx: &egui::Context, key: PathBuf, budget: &mut usize, make: impl FnOnce() -> Option<Document>) -> Option<Arc<Thumb>> {
    if let Some(t) = app.thumbs.get(&key) {
        return t.clone();
    }
    if *budget == 0 {
        ctx.request_repaint();
        return None;
    }
    *budget -= 1;
    let t = make().map(|mut d| {
        d.pageless = false;
        build_thumb(app, ctx, d)
    });
    app.thumbs.insert(key, t.clone());
    t
}

fn paint_thumb(app: &mut App, ui: &Ui, rect: Rect, thumb: &Thumb) {
    let layout = &thumb.ed.layout;
    let Some(pg) = layout.pages.first() else { return };
    let scale = rect.width() / pg.w;
    let view = View { origin: rect.min, scale, tops: vec![0.0], lefts: vec![0.0], total: rect.size() };
    let painter = ui.painter_at(rect);
    let mut no_spell = |_: &str| false;
    let mut opts = PaintOpts { focused: false, caret_on: false, nonprinting: false, spell: &mut no_spell, hf_mode: false, drag_image: None };
    // only the first page: clip to the card
    paint_doc(ui, &painter, &thumb.ed, &view, rect, &mut app.tex, &mut opts);
}

/// Template card proportions (Docs: 144 x 182 tile, title 18 below, subtitle 38 below).
pub const TPL_W: f32 = 144.0;
pub const TPL_H: f32 = 182.0;
pub const TPL_LABEL_H: f32 = 52.0;

/// A template card (thumbnail + name). Used by the home strip and the gallery.
pub fn template_card(app: &mut App, ui: &mut Ui, i: usize, w: f32) -> egui::Response {
    let ctx = ui.ctx().clone();
    let h = w * TPL_H / TPL_W;
    let (r, resp) = ui.allocate_exact_size(vec2(w, h + TPL_LABEL_H), Sense::click());
    let card = Rect::from_min_size(r.min, vec2(w, h));
    ui.painter().rect_filled(card, 0.0, Color32::WHITE);
    let mut budget = 2usize;
    let budget_id = Id::unique("thumb_budget");
    let frame = ctx.cumulative_frame_nr();
    let (bf, b): (u64, usize) = ctx.data(|d| d.get_temp(budget_id)).unwrap_or((0, 2));
    budget = if bf == frame { b } else { budget };
    if let Some(t) = thumb_for(app, &ctx, PathBuf::from(format!("template:{i}")), &mut budget, || Some(crate::templates::build_template(i))) {
        paint_thumb(app, ui, card, &t);
    }
    ctx.data_mut(|d| d.insert_temp(budget_id, (frame, budget)));
    card_border(ui, card, resp.hovered());
    let tpl = &crate::templates::TEMPLATES[i];
    let lp = ui.painter().with_clip_rect(Rect::from_min_max(pos2(card.left(), card.bottom()), pos2(card.right() + 4.0, r.bottom())));
    lp.text(pos2(card.left() + 4.0, card.bottom() + 18.0), Align2::LEFT_CENTER, tpl.name, ui_font_medium(14.0), TEXT);
    lp.text(pos2(card.left() + 4.0, card.bottom() + 38.0), Align2::LEFT_CENTER, tpl.variant, ui_font(14.0), TEXT3);
    if resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Docs-style tile border: hairline grey, brand-coloured when hovered.
fn card_border(ui: &Ui, card: Rect, hovered: bool) {
    ui.painter().rect_stroke(card, 1.0, Stroke::new(1.0, if hovered { ACCENT } else { PAGE_BORDER }), StrokeKind::Inside);
}

fn fmt_opened(ts: i64) -> String {
    let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) else { return String::new() };
    let local: chrono::DateTime<chrono::Local> = dt.into();
    let now = chrono::Local::now();
    if local.date_naive() == now.date_naive() {
        local.format("%-I:%M %p").to_string()
    } else if local.format("%Y").to_string() == now.format("%Y").to_string() {
        local.format("%b %-d").to_string()
    } else {
        local.format("%b %-d, %Y").to_string()
    }
}

#[derive(Clone, PartialEq)]
enum HomeMenu {
    Drawer,
    Sort(Rect),
    Templates(Rect),
    Card(PathBuf, Rect),
}

fn home_menu_id() -> Id {
    Id::unique("wt_home_menu")
}

fn circle_button(ui: &mut Ui, id: Id, center: egui::Pos2, d: f32, icon_name: &str, tip: &str) -> egui::Response {
    let r = Rect::from_center_size(center, vec2(d, d));
    let resp = ui.interact(r, id, Sense::click());
    if resp.hovered() {
        ui.painter().circle_filled(center, d / 2.0, HOVER);
    }
    paint_icon(ui, center, icon_name, 24.0, TEXT2);
    tooltip_gc(ui, &resp);
    if !tip.is_empty() {
        tooltip(ui, &resp, tip);
    }
    resp
}

/// Geometry of the home screen for a body width, in points. Docs keeps fixed-size tiles and
/// shows as many as fit, inside a centred column.
struct HomeGrid {
    left: f32,
    width: f32,
    tpl_cols: usize,
    tpl_w: f32,
    tpl_gap: f32,
    rec_left: f32,
    rec_cols: usize,
    rec_w: f32,
    rec_gap: f32,
}

fn home_grid(body_w: f32) -> HomeGrid {
    const TPL_GAP: f32 = 18.4;
    const REC_W: f32 = 208.0;
    const REC_GAP: f32 = 21.6;
    let avail = (body_w - 32.0).max(100.0);
    let mut tpl_cols = (((avail + TPL_GAP) / (TPL_W + TPL_GAP)).floor() as usize).clamp(1, 7);
    let mut tpl_w = TPL_W;
    // narrow tiles: keep two templates side by side, shrinking them rather than dropping to one
    if tpl_cols < 3 {
        tpl_cols = if avail >= 2.0 * 96.0 + TPL_GAP { 2 } else { 1 };
        tpl_w = ((avail - (tpl_cols - 1) as f32 * TPL_GAP) / tpl_cols as f32).min(TPL_W);
    }
    let width = tpl_cols as f32 * tpl_w + (tpl_cols - 1) as f32 * TPL_GAP;
    let left = ((body_w - width) / 2.0 - if tpl_cols >= 3 { 16.0 } else { 0.0 }).max(16.0);
    // recent documents: Docs' fixed 208pt cards, five across at full width
    let rec_avail = if tpl_cols >= 7 { width + 12.0 } else { body_w - 32.0 };
    let rec_cols = (((rec_avail + REC_GAP) / (REC_W + REC_GAP)).floor() as usize).max(1);
    let (rec_w, rec_gap) = if rec_cols == 1 { ((body_w - 32.0).clamp(120.0, 320.0), 0.0) } else { (REC_W, REC_GAP) };
    let block = rec_cols as f32 * rec_w + (rec_cols - 1) as f32 * rec_gap;
    let rec_left = (left - 6.0).min((body_w - block) / 2.0).max(12.0);
    HomeGrid { left, width, tpl_cols, tpl_w, tpl_gap: TPL_GAP, rec_left, rec_cols, rec_w, rec_gap }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, Color32::WHITE);
    let mut menu: Option<HomeMenu> = ctx.data(|d| d.get_temp(home_menu_id()));
    let narrow = full.width() < 640.0;
    // ---- top bar (Docs: 70 tall, hamburger, logo + wordmark, centred search, avatar)
    let bar = Rect::from_min_size(full.min, vec2(full.width(), 70.0));
    let cy = bar.top() + 36.0;
    if circle_button(ui, Id::unique("home_hamburger"), pos2(bar.left() + 34.0, cy), 48.0, "menu", "Main menu").clicked() {
        menu = if menu == Some(HomeMenu::Drawer) { None } else { Some(HomeMenu::Drawer) };
    }
    let lr = Rect::from_center_size(pos2(bar.left() + 82.0, cy), vec2(40.0, 40.0));
    crate::logo::paint(ui.painter(), lr);
    if !narrow {
        ui.painter().text(pos2(bar.left() + 110.0, cy), Align2::LEFT_CENTER, "WayType", ui_font(22.0), TEXT2);
    }
    let avatar_c = pos2(bar.right() - 47.0, cy);
    let s_left = if narrow { lr.right() + 12.0 } else { (bar.left() + 250.0).max(bar.center().x - 358.0) };
    let s_right = (if narrow { avatar_c.x - 28.0 } else { (bar.center().x + 358.0).min(avatar_c.x - 60.0) }).max(s_left + 48.0);
    let sr = Rect::from_min_max(pos2(s_left, cy - 24.0), pos2(s_right, cy + 24.0));
    ui.painter().rect_filled(sr, CornerRadius::same(24), TOOLBAR_BG);
    paint_icon(ui, pos2(sr.left() + 26.0, sr.center().y), "search", 24.0, TEXT2);
    let sid = Id::unique("home_search");
    let mut q: String = ctx.data(|d| d.get_temp(sid)).unwrap_or_default();
    if sr.width() > 90.0 {
        ui.put(Rect::from_min_max(pos2(sr.left() + 52.0, sr.top() + 8.0), pos2(sr.right() - 20.0, sr.bottom() - 8.0)), egui::TextEdit::singleline(&mut q).hint_text(egui::RichText::new("Search").font(ui_font(16.0)).color(TEXT3)).font(ui_font(16.0)).frame(egui::Frame::NONE).align(egui::Align2::LEFT_CENTER));
    }
    ctx.data_mut(|d| d.insert_temp(sid, q.clone()));
    let ar = Rect::from_center_size(avatar_c, vec2(40.0, 40.0));
    let aresp = ui.interact(ar, Id::unique("home_avatar"), Sense::click());
    if aresp.hovered() {
        ui.painter().circle_filled(avatar_c, 20.0, HOVER);
    }
    ui.painter().circle_filled(avatar_c, 16.0, Color32::from_rgb(0x2E, 0x7D, 0x6B));
    ui.painter().text(avatar_c, Align2::CENTER_CENTER, app.settings.author.chars().next().unwrap_or('W').to_uppercase().to_string(), ui_font_medium(16.0), Color32::WHITE);
    tooltip_gc(ui, &aresp);
    tooltip(ui, &aresp, &app.settings.author);
    if aresp.clicked() {
        app.ui.dialog = Some(Dialog::Preferences { tab: 0 });
    }

    let body = Rect::from_min_max(pos2(full.left(), bar.bottom()), full.max);
    let g = home_grid(body.width());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
    let mut action_open: Option<PathBuf> = None;
    let mut action_new: Option<Document> = None;
    egui::ScrollArea::vertical().id_salt("home_scroll").auto_shrink([false, false]).show(&mut child, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let left = body.left() + g.left;
        let right = left + g.width;
        // ---- start a new document (Docs band: 312 tall, #F1F3F4)
        if !app.settings.home_hide_templates {
            let (strip, _) = ui.allocate_exact_size(vec2(body.width(), 312.0 - TPL_H + g.tpl_w * TPL_H / TPL_W), Sense::hover());
            ui.painter().rect_filled(strip, 0.0, Color32::from_rgb(0xF1, 0xF3, 0xF4));
            ui.painter().text(pos2(left + 6.0, strip.top() + 28.0), Align2::LEFT_CENTER, "Start a new document", ui_font(16.0), TEXT);
            // template gallery button + overflow menu
            let kc = pos2(if g.tpl_cols >= 3 { right - 28.0 } else { body.right() - 44.0 }, strip.top() + 28.0);
            let k = circle_button(ui, Id::unique("tpl_more"), kc, 40.0, "more_vert", "More actions");
            if k.clicked() {
                menu = Some(HomeMenu::Templates(k.rect));
            }
            let gw = 162.0;
            let gr = Rect::from_min_size(pos2(kc.x - 34.0 - gw, kc.y - 18.0), vec2(gw, 36.0));
            if gr.left() > left + 190.0 {
                let gresp = ui.interact(gr, Id::unique("tpl_gallery"), Sense::click());
                if gresp.hovered() {
                    ui.painter().rect_filled(gr, 4.0, HOVER);
                }
                ui.painter().text(pos2(gr.left() + 10.0, gr.center().y), Align2::LEFT_CENTER, "Template gallery", ui_font_medium(14.0), TEXT2);
                paint_icon(ui, pos2(gr.right() - 20.0, gr.center().y), "unfold_more", 20.0, TEXT2);
                if gresp.clicked() {
                    app.ui.dialog = Some(Dialog::Templates);
                }
            }
            let y = strip.top() + 60.0;
            let tw = g.tpl_w;
            let th = tw * TPL_H / TPL_W;
            // blank
            {
                let card = Rect::from_min_size(pos2(left, y), vec2(tw, th));
                let resp = ui.interact(Rect::from_min_size(card.min, vec2(tw, th + TPL_LABEL_H)), Id::unique("blank_card"), Sense::click());
                ui.painter().rect_filled(card, 0.0, Color32::WHITE);
                card_border(ui, card, resp.hovered());
                // the brand's multi-colour plus (Docs: 48 wide, 6 thick)
                let c = card.center();
                let arm = 21.0 * tw / TPL_W;
                let th = 6.0 * tw / TPL_W;
                ui.painter().rect_filled(Rect::from_center_size(c + vec2(0.0, -arm / 2.0 - th / 4.0), vec2(th, arm)), 1.0, ACCENT);
                ui.painter().rect_filled(Rect::from_center_size(c + vec2(0.0, arm / 2.0 + th / 4.0), vec2(th, arm)), 1.0, Color32::from_rgb(0xA9, 0xA2, 0xF5));
                ui.painter().rect_filled(Rect::from_center_size(c + vec2(-arm / 2.0 - th / 4.0, 0.0), vec2(arm, th)), 1.0, Color32::from_rgb(0x2E, 0x7D, 0x6B));
                ui.painter().rect_filled(Rect::from_center_size(c + vec2(arm / 2.0 + th / 4.0, 0.0), vec2(arm, th)), 1.0, Color32::from_rgb(0xE6, 0x7C, 0x00));
                ui.painter().text(pos2(card.left() + 4.0, card.bottom() + 18.0), Align2::LEFT_CENTER, "Blank document", ui_font_medium(14.0), TEXT);
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    action_new = Some(Document::new());
                }
            }
            // Docs' featured order, then more templates when the window is wider
            let featured = [0usize, 1, 2, 3, 4, 5, 8, 9, 6, 7, 10, 11];
            for (k, i) in featured.iter().copied().take(g.tpl_cols.saturating_sub(1)).enumerate() {
                let x = left + (k + 1) as f32 * (tw + g.tpl_gap);
                let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(x, y), vec2(tw, th + TPL_LABEL_H))));
                if template_card(app, &mut cu, i, tw).clicked() {
                    action_new = Some(crate::templates::build_template(i));
                }
            }
        }
        // ---- recent documents header
        let (hr, _) = ui.allocate_exact_size(vec2(body.width(), 70.0), Sense::hover());
        let hy = hr.top() + 34.0;
        let rec_left = body.left() + g.rec_left;
        ui.painter().text(pos2(rec_left, hy), Align2::LEFT_CENTER, "Recent documents", ui_font_medium(16.0), TEXT);
        let rec_right = rec_left + g.rec_cols as f32 * g.rec_w + (g.rec_cols - 1) as f32 * g.rec_gap;
        let fold = circle_button(ui, Id::unique("home_open"), pos2(rec_right - 21.0, hy), 40.0, "folder_open", "Open file picker");
        if fold.clicked() {
            app.open_dialog(ui.ctx());
        }
        let sort = circle_button(ui, Id::unique("home_sort"), pos2(rec_right - 63.0, hy), 40.0, "sort_by_alpha", "Sort options");
        if sort.clicked() {
            menu = Some(HomeMenu::Sort(sort.rect));
        }
        let lv = circle_button(ui, Id::unique("home_listview"), pos2(rec_right - 105.0, hy), 40.0, if app.settings.home_list_view { "grid_view" } else { "view_list" }, if app.settings.home_list_view { "Grid view" } else { "List view" });
        if lv.clicked() {
            app.settings.home_list_view = !app.settings.home_list_view;
            app.settings.save();
        }
        ui.add_space(6.0);
        let ql = q.to_lowercase();
        let mut recents: Vec<crate::settings::Recent> = app.settings.recents.iter().filter(|r| r.path.exists() && (ql.is_empty() || r.title.to_lowercase().contains(&ql))).cloned().collect();
        if app.settings.home_sort == 1 {
            recents.sort_by_key(|r| r.title.to_lowercase());
        } else {
            recents.sort_by_key(|r| std::cmp::Reverse(r.opened));
        }
        if recents.is_empty() {
            ui.add_space(40.0);
            let (r, _) = ui.allocate_exact_size(vec2(body.width(), 80.0), Sense::hover());
            ui.painter().text(pos2(r.center().x, r.top() + 20.0), Align2::CENTER_CENTER, if ql.is_empty() { "No documents yet" } else { "No matching documents" }, ui_font_medium(16.0), TEXT2);
            ui.painter().text(pos2(r.center().x, r.top() + 46.0), Align2::CENTER_CENTER, "Click + to create a new document, or open one from your computer.", ui_font(14.0), TEXT3);
            return;
        }
        let mut budget = 1usize;
        if app.settings.home_list_view {
            let w = rec_right - rec_left;
            for rc in &recents {
                let (r, resp) = ui.allocate_exact_size(vec2(body.width(), 48.0), Sense::click());
                let rr = Rect::from_min_max(pos2(rec_left, r.top()), pos2(rec_right, r.bottom()));
                if resp.hovered() {
                    ui.painter().rect_filled(rr, CornerRadius::same(24), Color32::from_rgb(0xF1, 0xF3, 0xF4));
                }
                paint_icon_filled(ui, pos2(rr.left() + 24.0, rr.center().y), "description", 22.0, ACCENT);
                ui.painter().with_clip_rect(Rect::from_min_max(rr.min, pos2(rr.left() + w * 0.55, rr.bottom()))).text(pos2(rr.left() + 52.0, rr.center().y), Align2::LEFT_CENTER, &rc.title, ui_font_medium(14.0), TEXT);
                if rc.starred {
                    paint_icon_filled(ui, pos2(rr.left() + w * 0.55, rr.center().y), "star", 16.0, Color32::from_rgb(0xF4, 0xB4, 0x00));
                }
                if w > 560.0 {
                    ui.painter().with_clip_rect(Rect::from_min_max(pos2(rr.left() + w * 0.6, rr.top()), pos2(rr.right() - 150.0, rr.bottom()))).text(pos2(rr.left() + w * 0.6, rr.center().y), Align2::LEFT_CENTER, rc.path.parent().map(|p| p.display().to_string()).unwrap_or_default(), ui_font(13.0), TEXT3);
                }
                ui.painter().text(pos2(rr.right() - 56.0, rr.center().y), Align2::RIGHT_CENTER, fmt_opened(rc.opened), ui_font(13.0), TEXT3);
                let k = circle_button(ui, Id::unique(("recent_more_l", rc.path.clone())), pos2(rr.right() - 24.0, rr.center().y), 40.0, "more_vert", "");
                if k.clicked() {
                    menu = Some(HomeMenu::Card(rc.path.clone(), k.rect));
                } else if resp.clicked() {
                    action_open = Some(rc.path.clone());
                }
            }
        } else {
            // Docs: 208 x 336 cards, 264-tall page preview edge to edge, 72-tall footer
            const CARD_H: f32 = 336.0;
            const THUMB_H: f32 = 264.0;
            let card_h = if g.rec_w > 208.0 { THUMB_H * g.rec_w / 208.0 + 72.0 } else { CARD_H };
            let thumb_h = card_h - 72.0;
            for chunk in recents.chunks(g.rec_cols) {
                let (rowr, _) = ui.allocate_exact_size(vec2(body.width(), card_h + 22.0), Sense::hover());
                for (k, rc) in chunk.iter().enumerate() {
                    let cr = Rect::from_min_size(pos2(rec_left + k as f32 * (g.rec_w + g.rec_gap), rowr.top()), vec2(g.rec_w, card_h));
                    let resp = ui.interact(cr, Id::unique(("recent", rc.path.clone())), Sense::click());
                    ui.painter().rect_filled(cr, 6.0, Color32::WHITE);
                    let tr = Rect::from_min_max(cr.min, pos2(cr.right(), cr.top() + thumb_h));
                    let path = rc.path.clone();
                    if let Some(th) = thumb_for(app, &ctx, path.clone(), &mut budget, || crate::io::open(&path).ok()) {
                        let inner = tr.shrink(1.0);
                        let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                        cu.set_clip_rect(inner);
                        let pr = Rect::from_min_size(inner.min, vec2(inner.width(), inner.width() * 11.0 / 8.5));
                        paint_thumb(app, &cu, pr.intersect(inner).union(pr), &th);
                    }
                    ui.painter().line_segment([pos2(cr.left(), tr.bottom()), pos2(cr.right(), tr.bottom())], Stroke::new(1.0, PAGE_BORDER));
                    ui.painter().rect_stroke(cr, 6.0, Stroke::new(1.0, if resp.hovered() { ACCENT } else { PAGE_BORDER }), StrokeKind::Inside);
                    ui.painter().with_clip_rect(Rect::from_min_max(cr.min, pos2(cr.right() - 12.0, cr.bottom()))).text(pos2(cr.left() + 18.0, tr.bottom() + 25.0), Align2::LEFT_CENTER, &rc.title, ui_font_medium(14.0), TEXT);
                    let sy = tr.bottom() + 50.0;
                    paint_icon_filled(ui, pos2(cr.left() + 27.0, sy), "description", 20.0, ACCENT);
                    let mut tx = cr.left() + 46.0;
                    if rc.starred {
                        paint_icon_filled(ui, pos2(tx + 6.0, sy), "star", 14.0, Color32::from_rgb(0xF4, 0xB4, 0x00));
                        tx += 18.0;
                    }
                    ui.painter().text(pos2(tx, sy), Align2::LEFT_CENTER, format!("Opened {}", fmt_opened(rc.opened)), ui_font(14.0), TEXT3);
                    let kb = circle_button(ui, Id::unique(("recent_more", rc.path.clone())), pos2(cr.right() - 24.0, sy), 36.0, "more_vert", "");
                    if resp.hovered() && !kb.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if kb.clicked() {
                        menu = Some(HomeMenu::Card(rc.path.clone(), kb.rect));
                    } else if resp.clicked() {
                        action_open = Some(rc.path.clone());
                    }
                    if resp.secondary_clicked() {
                        menu = Some(HomeMenu::Card(rc.path.clone(), Rect::from_min_size(resp.interact_pointer_pos().unwrap_or(cr.center()), vec2(1.0, 1.0))));
                    }
                }
            }
        }
    });
    // ---- menus
    let mut rects = Vec::new();
    let mut close = false;
    let mut anchor = Rect::NOTHING;
    match menu.clone() {
        Some(HomeMenu::Drawer) => {
            let dr = Rect::from_min_size(full.min, vec2(280.0_f32.min(full.width() - 40.0), full.height()));
            rects.push(dr);
            egui::Area::new(Id::unique("home_drawer")).order(egui::Order::Foreground).fixed_pos(dr.min).show(&ctx, |ui| {
                ui.set_min_size(dr.size());
                shadow(ui.painter(), dr, 0.0);
                ui.painter().rect_filled(dr, 0.0, Color32::WHITE);
                let lr = Rect::from_center_size(pos2(dr.left() + 40.0, dr.top() + 36.0), vec2(40.0, 40.0));
                crate::logo::paint(ui.painter(), lr);
                ui.painter().text(pos2(dr.left() + 72.0, dr.top() + 36.0), Align2::LEFT_CENTER, "WayType", ui_font(22.0), TEXT2);
                ui.allocate_exact_size(vec2(dr.width(), 76.0), Sense::hover());
                let w = dr.width();
                let item = |ui: &mut Ui, icon_name: &str, label: &str, active: bool| -> bool {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
                    let pill = Rect::from_min_max(pos2(r.left(), r.top()), pos2(r.right() - 12.0, r.bottom()));
                    if active {
                        ui.painter().rect_filled(pill, CornerRadius { nw: 0, sw: 0, ne: 24, se: 24 }, Color32::from_rgb(0xE8, 0xE6, 0xFB));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(pill, CornerRadius { nw: 0, sw: 0, ne: 24, se: 24 }, HOVER);
                    }
                    paint_icon(ui, pos2(r.left() + 36.0, r.center().y), icon_name, 22.0, if active { ACCENT } else { TEXT2 });
                    ui.painter().text(pos2(r.left() + 72.0, r.center().y), Align2::LEFT_CENTER, label, ui_font_medium(14.0), if active { ACCENT_DARK } else { TEXT });
                    resp.clicked()
                };
                if item(ui, "description", "Documents", true) {
                    close = true;
                }
                let (sr, _) = ui.allocate_exact_size(vec2(w, 17.0), Sense::hover());
                ui.painter().line_segment([pos2(sr.left(), sr.center().y), pos2(sr.right(), sr.center().y)], Stroke::new(1.0, LIGHT_DIVIDER));
                if item(ui, "folder_open", "Open a file", false) {
                    close = true;
                    app.open_dialog(&ctx);
                }
                if item(ui, "settings", "Settings", false) {
                    close = true;
                    app.ui.dialog = Some(Dialog::Preferences { tab: 0 });
                }
                if item(ui, "keyboard", "Keyboard shortcuts", false) {
                    close = true;
                    app.ui.dialog = Some(Dialog::Shortcuts { search: String::new(), section: 0 });
                }
                if item(ui, "info", "About WayType", false) {
                    close = true;
                    app.ui.dialog = Some(Dialog::About);
                }
            });
            // scrim
            egui::Area::new(Id::unique("home_scrim")).order(egui::Order::Middle).fixed_pos(full.min).show(&ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(full.size(), Sense::click());
                ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(80));
                if resp.clicked() {
                    close = true;
                }
            });
            rects.push(full);
        }
        Some(HomeMenu::Sort(a)) => {
            anchor = a;
            let w = 220.0;
            let r = crate::ui_popup::surface(&ctx, Id::unique("home_sort_menu"), pos2(a.right() - w, a.bottom() + 4.0), w, |ui| {
                crate::ui_popup::header(ui, w, "Sort by");
                for (i, l) in ["Last opened by me", "Title"].iter().enumerate() {
                    let o = crate::ui_popup::RowOpts { icon: None, label: l, shortcut: "", checked: Some(app.settings.home_sort == i as u8), enabled: true, submenu: false, highlight: false };
                    if crate::ui_popup::row(ui, w, o).clicked() {
                        app.settings.home_sort = i as u8;
                        app.settings.save();
                        close = true;
                    }
                }
            });
            rects.push(r);
        }
        Some(HomeMenu::Templates(a)) => {
            anchor = a;
            let w = 220.0;
            let r = crate::ui_popup::surface(&ctx, Id::unique("home_tpl_menu"), pos2(a.right() - w, a.bottom() + 4.0), w, |ui| {
                let o = crate::ui_popup::RowOpts { icon: Some("visibility_off"), label: "Hide all templates", shortcut: "", checked: None, enabled: true, submenu: false, highlight: false };
                if crate::ui_popup::row(ui, w, o).clicked() {
                    app.settings.home_hide_templates = true;
                    app.settings.save();
                    close = true;
                }
            });
            rects.push(r);
        }
        Some(HomeMenu::Card(p, a)) => {
            anchor = a;
            let w = 220.0;
            let r = crate::ui_popup::surface(&ctx, Id::unique("home_card_menu"), pos2(a.left(), a.bottom() + 4.0), w, |ui| {
                let mk = |icon_name, label| crate::ui_popup::RowOpts { icon: Some(icon_name), label, shortcut: "", checked: None, enabled: true, submenu: false, highlight: false };
                if crate::ui_popup::row(ui, w, mk("open_in_new", "Open")).clicked() {
                    action_open = Some(p.clone());
                    close = true;
                }
                if crate::ui_popup::row(ui, w, mk("folder", "Show in folder")).clicked() {
                    if let Some(dir) = p.parent() {
                        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
                    }
                    close = true;
                }
                crate::ui_popup::sep(ui, w);
                if crate::ui_popup::row(ui, w, mk("delete", "Remove from list")).clicked() {
                    app.settings.recents.retain(|r| r.path != p);
                    app.settings.save();
                    close = true;
                }
            });
            rects.push(r);
        }
        None => {}
    }
    if menu.is_some() && !matches!(menu, Some(HomeMenu::Drawer)) && crate::ui_popup::pressed_outside(&ctx, &rects, anchor) {
        close = true;
    }
    if menu.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if close {
        menu = None;
    }
    ctx.data_mut(|d| match &menu {
        Some(m) => {
            d.insert_temp(home_menu_id(), m.clone());
        }
        None => d.remove::<HomeMenu>(home_menu_id()),
    });
    // templates hidden: Docs' floating "create" button
    if app.settings.home_hide_templates {
        let c = pos2(full.right() - 56.0, full.bottom() - 56.0);
        let r = Rect::from_center_size(c, vec2(56.0, 56.0));
        let resp = ui.interact(r, Id::unique("home_fab"), Sense::click());
        shadow(ui.painter(), r, 16.0);
        ui.painter().rect_filled(r, 16.0, if resp.hovered() { Color32::from_rgb(0xE8, 0xE6, 0xFB) } else { Color32::WHITE });
        paint_icon(ui, c, "add", 30.0, ACCENT);
        tooltip_gc(ui, &resp);
        tooltip(ui, &resp, "Create new document");
        if resp.clicked() {
            action_new = Some(Document::new());
        }
        if resp.secondary_clicked() {
            app.settings.home_hide_templates = false;
            app.settings.save();
        }
    }
    if let Some(d) = action_new {
        app.new_doc(d);
    } else if let Some(p) = action_open {
        app.open_path(&p);
    }
    // keyboard: Ctrl+N / Ctrl+O on the home screen
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::N)) {
        app.new_doc(Document::new());
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::O)) {
        app.open_dialog(ui.ctx());
    }
}
