//! Editor chrome: title bar, menu bar, toolbar, outline sidebar, ruler and global shortcuts.

use egui::{pos2, vec2, Align2, Color32, CornerRadius, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui};

use crate::actions::{menus, Action, MI};
use crate::app::{now, App, ColorTarget, Dialog, Popup, Side};
use crate::editor::Mode;
use crate::model::*;
use crate::theme::*;
use crate::ui_popup::{self, row, surface, RowOpts};

pub const TITLE_H: f32 = 64.0;
pub const TOOLBAR_H: f32 = 56.0;
pub const RULER_H: f32 = 24.0;
/// Toolbar icon button width (Docs: 31.4pt pitch with 1.4 spacing).
const TB_W: f32 = 30.0;
/// Tabs & outline sidebar width (Docs: 248pt pill at 14pt inset).
pub const OUTLINE_W: f32 = 276.0;

// ------------------------------------------------------------------ shortcuts

fn parse_shortcut(s: &str) -> Option<(Modifiers, Key)> {
    let mut m = Modifiers::NONE;
    let mut key = None;
    for part in s.split('+') {
        match part {
            "Ctrl" => m.ctrl = true,
            "Shift" => m.shift = true,
            "Alt" => m.alt = true,
            "" => key = Key::from_name("+"),
            "Del" => key = Some(Key::Delete),
            k => key = Key::from_name(k),
        }
    }
    if s.ends_with("++") {
        key = Key::from_name("+");
    }
    m.command = m.ctrl;
    key.map(|k| (m, k))
}

fn shortcut_table() -> &'static Vec<(Modifiers, Key, Action)> {
    static T: std::sync::OnceLock<Vec<(Modifiers, Key, Action)>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut v = Vec::new();
        let mut acts: Vec<Action> = crate::actions::flat_actions().into_iter().map(|x| x.1).collect();
        acts.extend([Action::Bullets(255), Action::Numbered(255), Action::Checklist, Action::SearchMenus, Action::Find, Action::Shortcuts]);
        for a in acts {
            for sc in a.shortcut().split(' ') {
                if sc.is_empty() {
                    continue;
                }
                // Clipboard and Delete are handled by the canvas via events.
                if matches!(a, Action::Cut | Action::Copy | Action::Paste | Action::PastePlain | Action::Delete) {
                    continue;
                }
                if let Some((m, k)) = parse_shortcut(sc) {
                    if !v.iter().any(|(mm, kk, _): &(Modifiers, Key, Action)| *mm == m && *kk == k) {
                        v.push((m, k, a));
                    }
                }
            }
        }
        // extras
        let extra = [
            ("Ctrl+=", Action::SizeUp),
            ("Ctrl+Shift+Z", Action::Redo),
            ("Ctrl+Alt+M", Action::InsertComment),
            ("Ctrl+Shift+X", Action::Shortcuts),
            ("Ctrl+Alt+H", Action::ToggleOutline),
            ("Ctrl+Space", Action::ClearFormatting),
            ("Ctrl+G", Action::FindNext),
            ("Ctrl+Shift+G", Action::FindPrev),
            ("Ctrl+Alt+C", Action::CopyFormat),
            ("Ctrl+Alt+V", Action::PasteFormat),
            ("Alt+Shift+Up", Action::MoveParaUp),
            ("Alt+Shift+Down", Action::MoveParaDown),
        ];
        for (s, a) in extra {
            if let Some((m, k)) = parse_shortcut(s) {
                if !v.iter().any(|(mm, kk, _)| *mm == m && *kk == k) {
                    v.push((m, k, a));
                }
            }
        }
        v
    })
}

/// Handle application shortcuts (when no text field owns the keyboard).
/// Match a key press against the shortcut table.
pub fn match_shortcut(key: Key, physical_key: Option<Key>, modifiers: egui::Modifiers) -> Option<Action> {
    if !(modifiers.ctrl || modifiers.alt || modifiers.command) && !matches!(key, Key::F11) {
        return None;
    }
    shortcut_table().iter().find_map(|(m, k, a)| {
        // "Ctrl" shortcuts are Cmd on macOS (`command` is Ctrl elsewhere)
        let mods_ok = m.ctrl == (modifiers.ctrl || modifiers.command) && m.alt == modifiers.alt && m.shift == modifiers.shift;
        let key_ok = *k == key || Some(*k) == physical_key;
        (mods_ok && key_ok).then_some(*a)
    })
}

/// Shortcuts when the document canvas does not have focus. (With canvas focus the
/// canvas handles them inline, in event order, so `Enter` then `Ctrl+Alt+1` in one
/// frame applies the heading to the new paragraph.)
pub fn global_shortcuts(app: &mut App, ctx: &egui::Context) {
    let focused = ctx.memory(|m| m.focused());
    let canvas_handles = focused == Some(app.canvas_id) && app.ui.dialog.is_none();
    let text_field_focus = focused.is_some() && focused != Some(app.canvas_id);
    let dialog_open = app.ui.dialog.is_some();
    let mut fired = Vec::new();
    if !canvas_handles {
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                if let egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } = e {
                    if let Some(a) = match_shortcut(*key, *physical_key, *modifiers) {
                        // A modal dialog owns the keyboard (the drawing editor has its own
                        // undo): nothing may change the document behind it.
                        if dialog_open && !matches!(a, Action::FullScreen) {
                            return true;
                        }
                        // While typing in a field, only document-level commands fire.
                        if text_field_focus && !matches!(a, Action::Save | Action::SaveAs | Action::Open | Action::New | Action::Print | Action::SearchMenus | Action::Shortcuts | Action::FullScreen) {
                            return true;
                        }
                        fired.push(a);
                        return false;
                    }
                }
                true
            });
        });
    }
    for a in fired {
        app.run(ctx, a);
    }
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        if app.ui.popup.is_some() || app.ui.ctx_menu.is_some() {
            app.ui.popup = None;
            app.ui.ctx_menu = None;
            app.ui.menu_path.clear();
        }
    }
}

// ------------------------------------------------------------------ layout

pub fn show(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    if !app.ui.menus_hidden {
        egui::Panel::top("wt_title").exact_size(TITLE_H).frame(egui::Frame::NONE.fill(APP_BG())).show(ui, |ui| title_bar(app, ui));
    }
    egui::Panel::top("wt_toolbar").exact_size(if app.settings.show_equation_toolbar { TOOLBAR_H + 40.0 } else { TOOLBAR_H }).frame(egui::Frame::NONE.fill(APP_BG())).show(ui, |ui| toolbar(app, ui));
    if let Some(side) = app.ui.side.clone() {
        // a narrow window gives the side panel the whole width (it has its own close button)
        let win_w = ctx.content_rect().width();
        let side_w = if win_w < 720.0 { win_w } else { 340.0 };
        egui::Panel::right("wt_side").exact_size(side_w).resizable(false).frame(egui::Frame::NONE.fill(SURFACE()).inner_margin(egui::Margin::ZERO)).show(ui, |ui| {
            crate::ui_panels::show(app, ui, side);
        });
    }
    egui::CentralPanel::no_frame().show(ui, |ui| {
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, APP_BG());
        let mut rect = full;
        let ruler = app.settings.show_ruler && !app.ed.doc.pageless;
        if ruler {
            rect.min.y += RULER_H;
        }
        // Docs docks the outline only when it fits beside the page; otherwise it folds away and
        // opens as a floating panel over the document
        let page_px = app.ed.layout.pages.iter().map(|p| p.w).fold(0.0f32, f32::max) * app.ed.zoom * 96.0 / 72.0;
        let dock_ok = (app.ed.doc.pageless && full.width() >= 900.0) || full.width() >= page_px + OUTLINE_W + 40.0;
        if dock_ok {
            app.ui.outline_overlay = false;
        }
        let docked = app.settings.show_outline && dock_ok;
        let outline_w = if docked { OUTLINE_W } else { 0.0 };
        crate::ui_canvas::show(app, ui, rect, outline_w);
        if ruler {
            ruler_bar(app, ui, Rect::from_min_max(full.min, pos2(full.right(), full.top() + RULER_H)));
        }
        if docked {
            outline(app, ui, Rect::from_min_max(rect.min + vec2(0.0, -2.0), pos2(rect.left() + outline_w, rect.bottom())));
        } else if app.ui.outline_overlay {
            let pr = Rect::from_min_max(rect.min, pos2(rect.left() + OUTLINE_W.min(full.width() - 32.0), rect.bottom()));
            shadow(ui.painter(), pr, 0.0);
            ui.painter().rect_filled(pr, 0.0, APP_BG());
            app.ui.canvas_overlays.push(pr);
            let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(pr));
            cu.set_clip_rect(pr);
            outline(app, &mut cu, Rect::from_min_max(pr.min + vec2(0.0, -2.0), pr.max));
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                app.ui.outline_overlay = false;
            }
        } else {
            let r = Rect::from_min_size(rect.min + vec2(20.0, 16.0), vec2(40.0, 40.0));
            let resp = ui.interact(r, Id::unique("outline_open"), Sense::click());
            ui.painter().circle_filled(r.center(), 20.0, if resp.hovered() { ACCENT_SOFT() } else { TOOLBAR_BG() });
            paint_icon(ui, r.center(), "list_alt", 20.0, TEXT2());
            tooltip_gc(ui, &resp);
            tooltip(ui, &resp, "Show tabs & outlines");
            if resp.clicked() {
                if dock_ok {
                    app.run(&ctx, Action::ToggleOutline);
                } else {
                    app.ui.outline_overlay = true;
                }
            }
        }
    });
    popups(app, &ctx);
}

// ------------------------------------------------------------------ title bar

fn title_bar(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    // logo
    let lr = Rect::from_center_size(pos2(r.left() + 33.0, r.top() + 36.0), vec2(42.0, 42.0));
    let lresp = ui.interact(lr, Id::unique("logo"), Sense::click());
    if lresp.hovered() {
        ui.painter().circle_filled(lr.center(), 22.0, HOVER());
    }
    crate::logo::paint(ui.painter(), lr.shrink(2.0));
    tooltip_gc(ui, &lresp);
    tooltip(ui, &lresp, "Docs home");
    if lresp.clicked() {
        app.run(&ctx, Action::Home);
    }
    // title
    let tx = r.left() + 54.0;
    let ty = r.top() + 14.0;
    // right cluster geometry first, so the title and menus know their room
    let cluster_left = r.right() - CLUSTER_EDGE - 49.0 - 20.0 - 8.0;
    let title_icons = cluster_left - tx > 260.0;
    let title_max = if title_icons { (cluster_left - tx - 96.0).min(520.0) } else { (cluster_left - tx - 8.0).max(40.0) };
    let title_font = ui_font(18.0);
    if let Some(mut t) = app.ui.title_edit.take() {
        // same box as the hover outline, so the text doesn't jump when editing starts
        let w = (ctx.fonts_mut(|f| f.layout_no_wrap(t.clone(), title_font.clone(), TEXT()).size().x) + 18.0).clamp(40.0_f32.min(title_max), title_max);
        let id = Id::unique("title_edit");
        // egui gives text edits a 28px minimum height, so lay it out 28px tall around the 24px
        // box: the text then sits exactly where the hover state draws it.
        let boxr = Rect::from_min_size(pos2(tx, ty), vec2(w, 24.0));
        let resp = ui.put(
            boxr.expand2(vec2(0.0, 2.0)),
            egui::TextEdit::singleline(&mut t)
                .id(id)
                .font(title_font.clone())
                .min_size(vec2(w, 28.0))
                .desired_width(f32::INFINITY)
                .align(egui::Align2::LEFT_CENTER)
                // margin() is ignored once a frame is given, so the padding goes on the frame
                .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(6, 0))),
        );
        ui.painter().rect_stroke(boxr, 4.0, Stroke::new(2.0, ACCENT()), StrokeKind::Inside);
        if !resp.has_focus() && !resp.lost_focus() {
            resp.request_focus();
        }
        if resp.lost_focus() || ctx.input(|i| i.key_pressed(Key::Enter)) {
            let t = t.trim().to_string();
            if !t.is_empty() && t != app.ed.doc.title {
                app.ed.begin(crate::editor::EditKind::Other, now(&ctx));
                app.ed.doc.title = t;
                app.ed.changed();
            }
            ctx.memory_mut(|m| m.request_focus(app.canvas_id));
        } else {
            app.ui.title_edit = Some(t);
        }
    } else {
        let g = ctx.fonts_mut(|f| f.layout_no_wrap(app.ed.doc.title.clone(), title_font.clone(), TEXT()));
        let w = (g.size().x + 12.0).min(title_max);
        let tr = Rect::from_min_size(pos2(tx, ty), vec2(w, 24.0));
        let resp = ui.interact(tr, Id::unique("title"), Sense::click());
        if resp.hovered() {
            ui.painter().rect_stroke(tr, 4.0, Stroke::new(1.0, TEXT2()), StrokeKind::Inside);
            ctx.set_cursor_icon(egui::CursorIcon::Text);
        }
        ui.painter().with_clip_rect(tr).galley(pos2(tx + 6.0, ty + 12.0 - g.size().y / 2.0), g, TEXT());
        tooltip_gc(ui, &resp);
        tooltip(ui, &resp, "Rename");
        if resp.clicked() && !app.ed.readonly() {
            app.ui.title_edit = Some(app.ed.doc.title.clone());
        }
        if title_icons {
            title_icons_row(app, ui, &ctx, tr);
        }
    }
    // menu bar
    menu_bar(app, ui, &ctx, tx, r.top() + 38.0, cluster_left);
    right_cluster(app, ui, r);
}

/// Star, move and save-status icons after the document title.
fn title_icons_row(app: &mut App, ui: &mut Ui, ctx: &egui::Context, tr: Rect) {
    let ty = tr.top();
    {
        let ctx = ctx.clone();
        let mut x = tr.right() + 6.0;
        let starred = app.ed.path.as_ref().map(|p| app.settings.recents.iter().any(|r| &r.path == p && r.starred)).unwrap_or(false);
        let sr = Rect::from_center_size(pos2(x + 13.0, ty + 12.0), vec2(26.0, 26.0));
        let sresp = ui.interact(sr, Id::unique("star"), Sense::click());
        if sresp.hovered() {
            ui.painter().circle_filled(sr.center(), 13.0, HOVER());
        }
        if starred {
            paint_icon_filled(ui, sr.center(), "star", 18.0, Color32::from_rgb(0xF4, 0xB4, 0x00));
        } else {
            paint_icon(ui, sr.center(), "star", 18.0, TEXT2());
        }
        tooltip_gc(ui, &sresp);
        tooltip(ui, &sresp, if starred { "Remove from starred" } else { "Star" });
        if sresp.clicked() {
            if let Some(p) = app.ed.path.clone() {
                if let Some(rc) = app.settings.recents.iter_mut().find(|r| r.path == p) {
                    rc.starred = !rc.starred;
                    app.settings.save();
                }
            } else {
                app.toast(&ctx, "Save the document to star it");
            }
        }
        x += 30.0;
        let fr = Rect::from_center_size(pos2(x + 13.0, ty + 12.0), vec2(26.0, 26.0));
        let fresp = ui.interact(fr, Id::unique("folder"), Sense::click());
        if fresp.hovered() {
            ui.painter().circle_filled(fr.center(), 13.0, HOVER());
        }
        paint_icon(ui, fr.center(), "drive_file_move", 18.0, TEXT2());
        tooltip_gc(ui, &fresp);
        tooltip(ui, &fresp, "Save as");
        if fresp.clicked() {
            app.run(&ctx, Action::SaveAs);
        }
        x += 30.0;
        let cr = Rect::from_center_size(pos2(x + 13.0, ty + 12.0), vec2(26.0, 26.0));
        let cresp = ui.interact(cr, Id::unique("status"), Sense::hover());
        let (ic, tip) = if app.ed.path.is_none() {
            ("draft", "Not saved yet")
        } else if app.ed.dirty() {
            ("sync", "Saving\u{2026}")
        } else {
            ("cloud_done", "Saved to this computer")
        };
        paint_icon(ui, cr.center(), ic, 18.0, TEXT2());
        tooltip_gc(ui, &cresp);
        tooltip(ui, &cresp, tip);
    }
}

fn menu_bar(app: &mut App, ui: &mut Ui, ctx: &egui::Context, tx: f32, my: f32, limit: f32) {
    let mut mx = tx - 1.0;
    let ms = menus();
    let widths: Vec<f32> = ms.iter().map(|(n, _)| ctx.fonts_mut(|f| f.layout_no_wrap(n.to_string(), ui_font(14.0), TEXT()).size().x) + 14.0).collect();
    let all: f32 = widths.iter().sum();
    // menus that do not fit fold into a trailing "⋯" menu
    let mut fit = ms.len();
    if mx + all > limit {
        let mut acc = mx + 32.0;
        fit = 0;
        for w in &widths {
            if acc + w > limit {
                break;
            }
            acc += w;
            fit += 1;
        }
    }
    for (i, (name, _)) in ms.iter().enumerate().take(fit) {
        let g = ctx.fonts_mut(|f| f.layout_no_wrap(name.to_string(), ui_font(14.0), TEXT()));
        let mr = Rect::from_min_size(pos2(mx, my), vec2(g.size().x + 14.0, 24.0));
        let resp = ui.interact(mr, Id::unique(("menubar", i)), Sense::click());
        let open = app.ui.popup == Some(Popup::Menu(i));
        if open {
            ui.painter().rect_filled(mr, 4.0, ACCENT_SOFT());
        } else if resp.hovered() {
            ui.painter().rect_filled(mr, 4.0, HOVER());
        }
        ui.painter().galley(pos2(mr.left() + 7.0, mr.center().y - g.size().y / 2.0), g, TEXT());
        if resp.clicked() {
            if open {
                app.ui.popup = None;
            } else {
                open_popup(app, Popup::Menu(i), mr);
            }
        } else if resp.hovered() && matches!(app.ui.popup, Some(Popup::Menu(_))) && !open {
            open_popup(app, Popup::Menu(i), mr);
        }
        mx = mr.right();
    }
    if fit < ms.len() {
        let mr = Rect::from_min_size(pos2(mx, my), vec2(30.0, 24.0));
        let resp = ui.interact(mr, Id::unique("menubar_more"), Sense::click());
        let pop = Popup::Menu(MENU_MORE + fit);
        let open = app.ui.popup == Some(pop);
        if open {
            ui.painter().rect_filled(mr, 4.0, ACCENT_SOFT());
        } else if resp.hovered() {
            ui.painter().rect_filled(mr, 4.0, HOVER());
        }
        paint_icon(ui, mr.center(), "more_horiz", 20.0, TEXT());
        tooltip_gc(ui, &resp);
        tooltip(ui, &resp, "More menus");
        if resp.clicked() {
            if open {
                app.ui.popup = None;
            } else {
                open_popup(app, pop, mr);
            }
        } else if resp.hovered() && matches!(app.ui.popup, Some(Popup::Menu(_))) && !open {
            open_popup(app, pop, mr);
        }
    }
}

/// Centre of the rightmost title-bar button (comment history), from the window edge.
const CLUSTER_EDGE: f32 = 35.0;

/// `Popup::Menu(MENU_MORE + k)` is the overflow menu holding menus k.. of the menu bar.
const MENU_MORE: usize = 100;

fn right_cluster(app: &mut App, ui: &mut Ui, r: Rect) {
    // right side: comment history at the edge, review suggestions beside it
    let cy = r.top() + 34.0;
    // comment history
    let cmr = Rect::from_center_size(pos2(r.right() - CLUSTER_EDGE, cy), vec2(40.0, 40.0));
    let cmresp = ui.interact(cmr, Id::unique("comments_btn"), Sense::click());
    let active = matches!(app.ui.side, Some(Side::Comments));
    if active {
        ui.painter().circle_filled(cmr.center(), 20.0, ACCENT_SOFT());
    } else if cmresp.hovered() {
        ui.painter().circle_filled(cmr.center(), 20.0, HOVER());
    }
    paint_icon(ui, cmr.center(), "comment", 24.0, TEXT2());
    let open_count = app.ed.doc.comments.iter().filter(|c| !c.resolved).count();
    if open_count > 0 {
        let b = cmr.center() + vec2(10.0, -10.0);
        ui.painter().circle_filled(b, 7.0, ACCENT());
        ui.painter().text(b, Align2::CENTER_CENTER, open_count.min(99).to_string(), ui_font_medium(9.0), Color32::WHITE);
    }
    tooltip_gc(ui, &cmresp);
    tooltip(ui, &cmresp, "Open comment history");
    if cmresp.clicked() {
        app.ui.side = if active { None } else { Some(Side::Comments) };
    }
    let hr = Rect::from_center_size(pos2(cmr.center().x - 49.0, cy), vec2(40.0, 40.0));
    let hresp = ui.interact(hr, Id::unique("sugg_btn"), Sense::click());
    let sactive = matches!(app.ui.side, Some(Side::Suggestions));
    if sactive {
        ui.painter().circle_filled(hr.center(), 20.0, ACCENT_SOFT());
    } else if hresp.hovered() {
        ui.painter().circle_filled(hr.center(), 20.0, HOVER());
    }
    paint_icon(ui, hr.center(), "rate_review", 24.0, TEXT2());
    tooltip_gc(ui, &hresp);
    tooltip(ui, &hresp, "Review suggested edits");
    if hresp.clicked() {
        app.ui.side = if sactive { None } else { Some(Side::Suggestions) };
    }
}

pub fn open_popup(app: &mut App, p: Popup, anchor: Rect) {
    app.ui.popup = Some(p);
    app.ui.popup_anchor = anchor.into();
    app.ui.popup_opened_frame = app.ui.frame;
    app.ui.menu_path.clear();
}

// ------------------------------------------------------------------ toolbar

fn tb_btn(app: &mut App, ui: &mut Ui, icon_name: &str, a: Action, active: bool) {
    let tip = {
        let sc = a.shortcut().split(' ').next().unwrap_or("");
        if sc.is_empty() { a.label() } else { format!("{} ({})", a.label(), sc) }
    };
    let en = app.enabled(&a);
    if icon_button_sized(ui, icon_name, &tip, active, en, vec2(TB_W, 28.0), 20.0).clicked() {
        let ctx = ui.ctx().clone();
        app.run(&ctx, a);
        ctx.memory_mut(|m| m.request_focus(app.canvas_id));
    }
}

fn tb_btn_w(app: &mut App, ui: &mut Ui, icon_name: &str, a: Action, w: f32) {
    let tip = {
        let sc = a.shortcut().split(' ').next().unwrap_or("");
        if sc.is_empty() { a.label() } else { format!("{} ({})", a.label(), sc) }
    };
    let en = app.enabled(&a);
    if icon_button_sized(ui, icon_name, &tip, false, en, vec2(w, 28.0), 20.0).clicked() {
        let ctx = ui.ctx().clone();
        app.run(&ctx, a);
        ctx.memory_mut(|m| m.request_focus(app.canvas_id));
    }
}

fn tb_drop(app: &mut App, ui: &mut Ui, icon_name: &str, tip: &str, p: Popup, active: bool) -> egui::Response {
    let open = app.ui.popup == Some(p);
    let (rect, resp) = ui.allocate_exact_size(vec2(38.0, 28.0), Sense::click());
    if open || active {
        ui.painter().rect_filled(rect, 4.0, ACCENT_SOFT());
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, HOVER());
    }
    paint_icon(ui, pos2(rect.left() + 13.0, rect.center().y), icon_name, 20.0, if active { ACCENT_DARK() } else { TEXT2() });
    paint_icon(ui, pos2(rect.right() - 8.0, rect.center().y), "arrow_drop_down", 18.0, TEXT2());
    tooltip_gc(ui, &resp);
    tooltip(ui, &resp, tip);
    if resp.clicked() {
        if open {
            app.ui.popup = None;
        } else {
            open_popup(app, p, rect);
        }
    }
    resp
}

/// Toolbar items, in Docs' order. Whatever does not fit goes into the "⋮" overflow popup.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tb {
    Search,
    Undo,
    Redo,
    Print,
    Spell,
    Paint,
    Zoom,
    Sep,
    Style,
    Font,
    Size,
    Bold,
    Italic,
    Underline,
    Color,
    Highlight,
    Link,
    Comment,
    Image,
    Align,
    Spacing,
    Check,
    Bullets,
    Numbered,
    Outdent,
    Indent,
    Clear,
}

const TB_ITEMS: [Tb; 32] = {
    use Tb::*;
    [Search, Undo, Redo, Print, Spell, Paint, Zoom, Sep, Style, Sep, Font, Sep, Size, Sep, Bold, Italic, Underline, Color, Highlight, Sep, Link, Comment, Image, Sep, Align, Spacing, Check, Bullets, Numbered, Outdent, Indent, Clear]
};

/// Width an item takes in the bar, including the 1.4pt item spacing after it.
fn tb_width(t: Tb) -> f32 {
    1.4 + match t {
        Tb::Search => TB_W + 3.4,
        Tb::Sep => 9.0,
        Tb::Zoom => 74.0,
        Tb::Style => 116.0,
        Tb::Font => 91.0,
        Tb::Size => 2.4 + 24.0 + 1.4 + 4.0 + 32.0 + 1.4 + 24.0,
        Tb::Align => 38.0,
        Tb::Check | Tb::Bullets | Tb::Numbered => 43.0,
        _ => TB_W,
    }
}

fn tb_draw(app: &mut App, ui: &mut Ui, t: Tb) {
    let ctx = ui.ctx().clone();
    let ed_ro = app.ed.readonly();
    let rc = app.ed.caret_char();
    let para = app.ed.cur_para().cloned().unwrap_or_default();
    let list_kind = para.list.as_ref().and_then(|l| app.ed.doc.lists.get(&l.list)).map(|d| d.kind);
    match t {
        Tb::Search => {
            let (rect, resp) = ui.allocate_exact_size(vec2(TB_W, 28.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, 4.0, HOVER());
            }
            paint_icon(ui, rect.center(), "search", 20.0, TEXT2());
            tooltip_gc(ui, &resp);
            tooltip(ui, &resp, "Search the menus (Alt+/)");
            if resp.clicked() {
                app.run(&ctx, Action::SearchMenus);
                app.ui.popup_anchor = rect.into();
            }
            ui.add_space(3.4);
        }
        Tb::Undo => tb_btn(app, ui, "undo", Action::Undo, false),
        Tb::Redo => tb_btn(app, ui, "redo", Action::Redo, false),
        Tb::Print => tb_btn(app, ui, "print", Action::Print, false),
        Tb::Spell => tb_btn(app, ui, "spellcheck", Action::SpellCheck, false),
        Tb::Paint => tb_btn(app, ui, "format_paint", Action::PaintFormat, app.ed.paint_fmt.is_some()),
        Tb::Zoom => {
            let zt = if app.ui.fit_zoom { "Fit".to_string() } else { format!("{}%", (app.ed.zoom * 100.0).round()) };
            let zr = dropdown_button(ui, &zt, 74.0, "Zoom", ui_font(14.0), app.ui.popup == Some(Popup::Zoom));
            if zr.clicked() {
                open_popup(app, Popup::Zoom, zr.rect);
            }
        }
        Tb::Sep => toolbar_sep(ui),
        Tb::Style => {
            let sr = dropdown_button(ui, para.style.name(), 116.0, "Styles", ui_font(14.0), app.ui.popup == Some(Popup::Style));
            if sr.clicked() && !ed_ro {
                open_popup(app, Popup::Style, sr.rect);
            }
        }
        Tb::Font => {
            let fr = dropdown_button(ui, &rc.font, 91.0, "Font", ui_font(14.0), app.ui.popup == Some(Popup::Font));
            if fr.clicked() && !ed_ro {
                open_popup(app, Popup::Font, fr.rect);
            }
        }
        Tb::Size => {
            ui.add_space(2.4);
            tb_btn_w(app, ui, "remove", Action::SizeDown, 24.0);
            ui.add_space(4.0);
            let id = Id::unique("size_box");
            let mut txt = app.ui.size_text.clone().unwrap_or_else(|| fmt_size(rc.size));
            let resp = ui.add_sized(
                vec2(32.0, 26.0),
                egui::TextEdit::singleline(&mut txt).id(id).font(ui_font(14.0)).align(egui::Align2::CENTER_CENTER).margin(egui::Margin::symmetric(2, 4)).frame(egui::Frame::NONE),
            );
            ui.painter().rect_stroke(resp.rect, 4.0, if resp.has_focus() { Stroke::new(2.0, ACCENT()) } else { Stroke::new(1.0, TEXT2()) }, StrokeKind::Inside);
            tooltip_gc(ui, &resp);
            tooltip(ui, &resp, "Font size");
            if resp.has_focus() {
                app.ui.size_text = Some(txt.clone());
            }
            if resp.lost_focus() {
                if let Ok(v) = txt.trim().parse::<f32>() {
                    let v = v.clamp(1.0, 400.0);
                    if (v - rc.size).abs() > 0.01 {
                        app.ed.apply_char(now(&ctx), move |c| c.size = Some(v));
                    }
                }
                app.ui.size_text = None;
                ctx.memory_mut(|m| m.request_focus(app.canvas_id));
            }
            if resp.has_focus() {
                size_list(app, &ctx, resp.rect);
            }
            tb_btn_w(app, ui, "add", Action::SizeUp, 24.0);
        }
        Tb::Bold => tb_btn(app, ui, "format_bold", Action::Bold, rc.bold),
        Tb::Italic => tb_btn(app, ui, "format_italic", Action::Italic, rc.italic),
        Tb::Underline => tb_btn(app, ui, "format_underlined", Action::Underline, rc.underline),
        Tb::Color => {
            let open = app.ui.popup == Some(Popup::TextColor);
            let r = swatch_button(ui, "format_color_text", "Text color", open, !ed_ro, Some(to_c32(rc.color)));
            if r.clicked() {
                open_popup(app, Popup::TextColor, r.rect);
            }
        }
        Tb::Highlight => {
            let open = app.ui.popup == Some(Popup::Highlight);
            let r = swatch_button(ui, "ink_highlighter", "Highlight color", open, !ed_ro, rc.highlight.map(to_c32));
            if r.clicked() {
                open_popup(app, Popup::Highlight, r.rect);
            }
        }
        Tb::Link => tb_btn(app, ui, "link", Action::InsertLink, false),
        Tb::Comment => tb_btn(app, ui, "add_comment", Action::InsertComment, false),
        Tb::Image => tb_btn(app, ui, "image", Action::InsertImage, false),
        Tb::Align => {
            let al = match app.ed.doc.resolve_para(&para).align {
                Align::Left => "format_align_left",
                Align::Center => "format_align_center",
                Align::Right => "format_align_right",
                Align::Justify => "format_align_justify",
            };
            tb_drop(app, ui, al, "Align & indent", Popup::Align, false);
        }
        Tb::Spacing => {
            let open = app.ui.popup == Some(Popup::Spacing);
            let r = icon_button_sized(ui, "format_line_spacing", "Line & paragraph spacing", open, !ed_ro, vec2(TB_W, 28.0), 20.0);
            if r.clicked() {
                if open {
                    app.ui.popup = None;
                } else {
                    open_popup(app, Popup::Spacing, r.rect);
                }
            }
        }
        Tb::Check => bullet_split(app, ui, "checklist", Action::Checklist, Popup::Checklist, list_kind == Some(ListKind::Check)),
        Tb::Bullets => bullet_split(app, ui, "format_list_bulleted", Action::Bullets(255), Popup::Bullets, list_kind == Some(ListKind::Bullet)),
        Tb::Numbered => bullet_split(app, ui, "format_list_numbered", Action::Numbered(255), Popup::Numbered, list_kind == Some(ListKind::Numbered)),
        Tb::Outdent => tb_btn(app, ui, "format_indent_decrease", Action::IndentLess, false),
        Tb::Indent => tb_btn(app, ui, "format_indent_increase", Action::IndentMore, false),
        Tb::Clear => tb_btn(app, ui, "format_clear", Action::ClearFormatting, false),
    }
}

fn overflow_id() -> Id {
    Id::unique("tb_overflow")
}

fn toolbar(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let outer = ui.max_rect();
    let side = if outer.width() < 600.0 { 8.0 } else { 19.0 };
    let bar = Rect::from_min_max(pos2(outer.left() + side, outer.top() + 6.0), pos2(outer.right() - side - 2.0, outer.top() + 46.0));
    ui.painter().rect_filled(bar, CornerRadius::same(24), TOOLBAR_BG());
    // right side shrinks first: the mode pill drops its label below 1180pt
    let narrow = bar.width() < 1180.0;
    let right_w = if narrow { 116.0 } else { 193.0 };
    let inner = Rect::from_min_max(pos2(bar.left() + 6.0, bar.top() + 6.0), pos2(bar.right() - 6.0, bar.bottom() - 6.0));
    let total: f32 = TB_ITEMS.iter().map(|t| tb_width(*t)).sum();
    let room = bar.right() - right_w - 8.0 - inner.left();
    let mut shown = TB_ITEMS.len();
    if total > room {
        let mut acc = 0.0;
        shown = 0;
        for t in TB_ITEMS {
            if acc + tb_width(t) > room - (TB_W + 1.4) {
                break;
            }
            acc += tb_width(t);
            shown += 1;
        }
        while shown > 0 && TB_ITEMS[shown - 1] == Tb::Sep {
            shown -= 1;
        }
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut child;
    ui.spacing_mut().item_spacing = vec2(1.4, 0.0);
    for t in TB_ITEMS.iter().take(shown) {
        tb_draw(app, ui, *t);
    }
    let rest: Vec<usize> = (shown..TB_ITEMS.len()).filter(|i| !(*i == shown && TB_ITEMS[*i] == Tb::Sep)).collect();
    if !rest.is_empty() {
        let open = app.ui.popup == Some(Popup::BulletCtx);
        let r = icon_button_sized(ui, "more_vert", "More", open, true, vec2(TB_W, 28.0), 20.0);
        if r.clicked() {
            if open {
                app.ui.popup = None;
            } else {
                open_popup(app, Popup::BulletCtx, r.rect);
            }
        }
    }
    ctx.data_mut(|d| d.insert_temp(overflow_id(), rest));
    // right side: mode + collapse
    let right_x = bar.right() - 6.0;
    let mr = Rect::from_min_max(pos2(bar.right() - if narrow { 116.0 } else { 193.0 }, bar.top() + 6.0), pos2(bar.right() - 57.0, bar.bottom() - 6.0));
    let (mic, mlabel) = match app.ed.mode {
        Mode::Editing => ("edit", "Editing"),
        Mode::Suggesting => ("rate_review", "Suggesting"),
        Mode::Viewing => ("visibility", "Viewing"),
    };
    let mresp = ui.interact(mr, Id::unique("mode_btn"), Sense::click());
    let open = app.ui.popup == Some(Popup::Mode);
    let p = ui.painter();
    if open {
        p.rect_filled(mr, 4.0, ACCENT_SOFT());
    } else if mresp.hovered() {
        p.rect_filled(mr, 4.0, HOVER());
    }
    let mc = if app.ed.mode == Mode::Suggesting { SUGGEST } else { TEXT2() };
    paint_icon(ui, pos2(mr.left() + 16.0, mr.center().y), mic, 20.0, mc);
    if !narrow {
        ui.painter().text(pos2(mr.left() + 35.0, mr.center().y), Align2::LEFT_CENTER, mlabel, ui_font(14.0), if app.ed.mode == Mode::Suggesting { SUGGEST } else { TEXT() });
    }
    paint_icon(ui, pos2(mr.right() - 12.0, mr.center().y), "arrow_drop_down", 20.0, TEXT2());
    tooltip_gc(ui, &mresp);
    tooltip(ui, &mresp, "Editing mode");
    if mresp.clicked() {
        open_popup(app, Popup::Mode, mr);
    }
    let cr = Rect::from_center_size(pos2(right_x - 14.0, bar.center().y), vec2(TB_W, 28.0));
    let cresp = ui.interact(cr, Id::unique("collapse_btn"), Sense::click());
    if cresp.hovered() {
        ui.painter().rect_filled(cr, 4.0, HOVER());
    }
    paint_icon(ui, cr.center(), if app.ui.menus_hidden { "keyboard_arrow_down" } else { "keyboard_arrow_up" }, 20.0, TEXT2());
    tooltip_gc(ui, &cresp);
    tooltip(ui, &cresp, if app.ui.menus_hidden { "Show the menus (Ctrl+Shift+F)" } else { "Hide the menus (Ctrl+Shift+F)" });
    if cresp.clicked() {
        app.ui.menus_hidden = !app.ui.menus_hidden;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::F)) {
        app.ui.menus_hidden = !app.ui.menus_hidden;
    }
    if app.settings.show_equation_toolbar {
        equation_bar(app, ui, Rect::from_min_max(pos2(outer.left() + 8.0, bar.bottom() + 4.0), pos2(outer.right() - 8.0, bar.bottom() + 38.0)));
    }
}

fn bullet_split(app: &mut App, ui: &mut Ui, icon_name: &str, a: Action, p: Popup, active: bool) {
    let open = app.ui.popup == Some(p);
    let (rect, _) = ui.allocate_exact_size(vec2(43.0, 28.0), Sense::hover());
    let left = Rect::from_min_max(rect.min, pos2(rect.left() + 29.0, rect.bottom()));
    let right = Rect::from_min_max(pos2(rect.left() + 29.0, rect.top()), rect.max);
    let lr = ui.interact(left, ui.scope_id().with((icon_name, "l")), Sense::click());
    let rr = ui.interact(right, ui.scope_id().with((icon_name, "r")), Sense::click());
    if active {
        ui.painter().rect_filled(left, 4.0, ACCENT_SOFT());
    } else if lr.hovered() {
        ui.painter().rect_filled(left, 4.0, HOVER());
    }
    if open {
        ui.painter().rect_filled(right, 4.0, ACCENT_SOFT());
    } else if rr.hovered() {
        ui.painter().rect_filled(right, 4.0, HOVER());
    }
    paint_icon(ui, left.center(), icon_name, 20.0, if active { ACCENT_DARK() } else { TEXT2() });
    paint_icon(ui, right.center(), "arrow_drop_down", 18.0, TEXT2());
    tooltip_gc(ui, &lr);
    tooltip(ui, &lr, &format!("{} ({})", a.label(), a.shortcut()));
    tooltip_gc(ui, &rr);
    tooltip(ui, &rr, match p {
        Popup::Bullets => "Bulleted list menu",
        Popup::Checklist => "Checklist menu",
        _ => "Numbered list menu",
    });
    let ctx = ui.ctx().clone();
    if lr.clicked() {
        app.run(&ctx, a);
        ctx.memory_mut(|m| m.request_focus(app.canvas_id));
    }
    if rr.clicked() {
        if open {
            app.ui.popup = None;
        } else {
            open_popup(app, p, right);
        }
    }
}

fn fmt_size(s: f32) -> String {
    if (s - s.round()).abs() < 0.05 { format!("{}", s.round() as i32) } else { format!("{s:.1}") }
}

fn size_list(app: &mut App, ctx: &egui::Context, anchor: Rect) {
    let sizes = [8, 9, 10, 11, 12, 14, 18, 24, 30, 36, 48, 60, 72, 96];
    let mut picked = None;
    surface(ctx, Id::unique("size_list"), anchor.left_bottom() + vec2(-8.0, 4.0), 56.0, |ui| {
        for s in sizes {
            let (r, resp) = ui.allocate_exact_size(vec2(56.0, 28.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, 0.0, HOVER());
            }
            ui.painter().text(r.center(), Align2::CENTER_CENTER, s.to_string(), ui_font(14.0), TEXT());
            if resp.is_pointer_button_down_on() || resp.clicked() {
                picked = Some(s);
            }
        }
    });
    if let Some(s) = picked {
        app.ui.size_text = Some(s.to_string());
        let v = s as f32;
        app.ed.apply_char(now(ctx), move |c| c.size = Some(v));
        app.ui.size_text = None;
        ctx.memory_mut(|m| m.request_focus(app.canvas_id));
    }
}

fn equation_bar(app: &mut App, ui: &mut Ui, r: Rect) {
    let ctx = ui.ctx().clone();
    ui.painter().rect_filled(r, CornerRadius::same(18), TOOLBAR_BG());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 3.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut child;
    if outlined_button(ui, "New equation", Some("add")).clicked() {
        app.run(&ctx, Action::InsertEquation);
    }
    ui.add_space(8.0);
    for (i, g) in crate::equation::GROUPS.iter().enumerate() {
        let open = app.ui.popup == Some(Popup::Emoji) && app.ui.emoji_cat == 100 + i;
        let resp = dropdown_button(ui, g.icon, 74.0, g.name, ui_font(15.0), open);
        if resp.clicked() {
            open_popup(app, Popup::Emoji, resp.rect);
            app.ui.emoji_cat = 100 + i;
        }
    }
}

// ------------------------------------------------------------------ outline

fn outline(app: &mut App, ui: &mut Ui, r: Rect) {
    let ctx = ui.ctx().clone();
    // geometry measured from Docs: back arrow 28pt below the toolbar, "Document tabs" 51pt
    // further, 38pt tab pill 46pt below that, 36pt outline rows
    let w = (r.width() - 28.0).min(248.0);
    let x0 = r.left() + 14.0;
    let mut y = r.top() + 4.0;
    let p = ui.painter().clone();
    // header
    let br = Rect::from_center_size(pos2(r.left() + 32.0, r.top() + 20.0), vec2(36.0, 36.0));
    let bresp = ui.interact(br, Id::unique("outline_close"), Sense::click());
    if bresp.hovered() {
        p.circle_filled(br.center(), 18.0, HOVER());
    }
    paint_icon(ui, br.center(), "arrow_back", 22.0, TEXT2());
    tooltip_gc(ui, &bresp);
    tooltip(ui, &bresp, "Hide tabs & outlines");
    if bresp.clicked() {
        if app.ui.outline_overlay {
            app.ui.outline_overlay = false;
        } else {
            app.run(&ctx, Action::ToggleOutline);
        }
        return;
    }
    y += 59.0;
    p.text(pos2(r.left() + 26.0, y + 12.0), Align2::LEFT_CENTER, "Document tabs", ui_font_medium(14.0), TEXT2());
    let ar = Rect::from_center_size(pos2(r.left() + 234.0_f32.min(x0 + w - 14.0), y + 12.0), vec2(32.0, 32.0));
    let aresp = ui.interact(ar, Id::unique("tab_add"), Sense::click());
    if aresp.hovered() {
        p.circle_filled(ar.center(), 16.0, HOVER());
    }
    paint_icon(ui, ar.center(), "add", 22.0, TEXT2());
    tooltip_gc(ui, &aresp);
    tooltip(ui, &aresp, "Add tab");
    if aresp.clicked() && !app.ed.readonly() {
        app.run(&ctx, Action::InsertTab);
    }
    y += 27.2;
    let ntabs = app.ed.doc.tabs.len();
    let mut switch_to = None;
    for ti in 0..ntabs {
        let sel = ti == app.ed.tab;
        let rr = Rect::from_min_size(pos2(x0, y), vec2(w, 38.4));
        let resp = ui.interact(rr, Id::unique(("tab_row", ti)), Sense::click());
        if sel {
            p.rect_filled(rr, CornerRadius::same(19), ACCENT_SOFT());
        } else if resp.hovered() {
            p.rect_filled(rr, CornerRadius::same(19), HOVER());
        }
        let t = &app.ed.doc.tabs[ti];
        let indent = t.depth as f32 * 16.0;
        if let Some(e) = &t.emoji {
            p.text(pos2(rr.left() + 27.0 + indent, rr.center().y), Align2::CENTER_CENTER, e, ui_font(16.0), TEXT());
        } else {
            paint_icon(ui, pos2(rr.left() + 27.0 + indent, rr.center().y), "article", 20.0, TEXT2());
        }
        if let Some((ri, txt)) = &mut app.ui.tab_rename.clone().filter(|(i, _)| *i == ti) {
            let mut s = txt.clone();
            let te = ui.put(Rect::from_min_max(pos2(rr.left() + 46.0 + indent, rr.top() + 4.0), pos2(rr.right() - 8.0, rr.bottom() - 4.0)), egui::TextEdit::singleline(&mut s).font(ui_font(14.0)).id(Id::unique("tab_rename")));
            te.request_focus();
            if te.lost_focus() {
                let name = s.trim().to_string();
                if !name.is_empty() {
                    app.ed.begin(crate::editor::EditKind::Other, now(&ctx));
                    app.ed.doc.tabs[*ri].title = name;
                    app.ed.changed();
                }
                app.ui.tab_rename = None;
            } else {
                app.ui.tab_rename = Some((*ri, s));
            }
        } else {
            p.with_clip_rect(rr.shrink(2.0)).text(
                pos2(rr.left() + 46.5 + indent, rr.center().y),
                Align2::LEFT_CENTER,
                &t.title,
                if sel { ui_font_medium(14.0) } else { ui_font(14.0) },
                TEXT(),
            );
        }
        if resp.hovered() || sel {
            let mr = Rect::from_center_size(pos2(rr.right() - 27.0, rr.center().y), vec2(30.0, 30.0));
            let mresp = ui.interact(mr, Id::unique(("tab_more", ti)), Sense::click());
            if mresp.hovered() {
                p.circle_filled(mr.center(), 15.0, HOVER());
            }
            paint_icon(ui, mr.center(), "more_vert", 20.0, TEXT2());
            if mresp.clicked() {
                open_popup(app, Popup::TitleMenu, mr);
                app.ui.emoji_cat = ti;
            }
        }
        if resp.clicked() {
            switch_to = Some(ti);
        }
        if resp.double_clicked() && !app.ed.readonly() {
            app.ui.tab_rename = Some((ti, app.ed.doc.tabs[ti].title.clone()));
        }
        y += 38.4;
        if sel {
            // outline headings
            let items = app.ed.outline();
            if items.is_empty() {
                let g = ctx.fonts_mut(|f| f.layout("Headings you add to the document will appear here.".into(), ui_font(12.0), TEXT3(), (w - 40.0).max(60.0)));
                let gh = g.size().y;
                p.galley(pos2(rr.left() + 20.0, y + 6.0), g, TEXT3());
                y += gh + 16.0;
            }
            let cur_heading = {
                let caret = app.ed.sel.head;
                items.iter().filter(|(_, _, _, pos)| pos.p <= caret.p && caret.story == Story::Body).last().map(|x| x.0)
            };
            // Docs: a hairline guide at 41.6pt joins the headings; the current one gets a brand bar
            let min_lvl = items.iter().map(|x| x.1.max(1)).min().unwrap_or(1);
            let shown = items.len();
            let guide_x = r.left() + 41.6;
            let guide_h = (shown as f32 * 36.0).min((r.bottom() - y).max(0.0));
            if shown > 0 {
                p.line_segment([pos2(guide_x, y + 4.0), pos2(guide_x, y + guide_h - 4.0)], Stroke::new(1.0, DIVIDER()));
            }
            for (id, lvl, text, pos) in items {
                let ind = 50.0 + (lvl.max(1).saturating_sub(min_lvl) as f32) * 12.0;
                let hr = Rect::from_min_size(pos2(x0, y), vec2(w, 36.0));
                if hr.bottom() > r.bottom() {
                    break;
                }
                let hresp = ui.interact(hr, Id::unique(("heading", id)), Sense::click());
                if hresp.hovered() {
                    p.rect_filled(Rect::from_min_max(pos2(guide_x + 6.0, hr.top()), hr.max), CornerRadius::same(18), HOVER());
                }
                let is_cur = cur_heading == Some(id);
                if is_cur {
                    p.line_segment([pos2(guide_x, hr.top() + 8.0), pos2(guide_x, hr.bottom() - 8.0)], Stroke::new(2.0, ACCENT()));
                }
                p.with_clip_rect(Rect::from_min_max(hr.min, pos2(hr.right() - 8.0, hr.bottom()))).text(
                    pos2(hr.left() + ind, hr.center().y),
                    Align2::LEFT_CENTER,
                    text.trim(),
                    ui_font(14.0),
                    if is_cur { ACCENT_DARK() } else { TEXT2() },
                );
                if hresp.clicked() {
                    app.ed.set_caret(pos);
                    app.ed.want_scroll = true;
                    app.ui.scroll_to = None;
                    ctx.memory_mut(|m| m.request_focus(app.canvas_id));
                }
                y += 36.0;
            }
            y += 4.0;
        }
    }
    if let Some(ti) = switch_to {
        if ti != app.ed.tab {
            app.ed.tab = ti;
            let first = first_para(&app.ed.doc.tabs[ti].blocks).unwrap_or(PIdx::top(0));
            app.ed.set_caret(Pos { story: Story::Body, p: first, off: 0 });
            app.ui.scroll_to = Some(0.0);
        }
    }
}

/// Toolbar button whose glyph carries a colour swatch bar underneath
/// (text colour / highlight). The glyph is clipped above the bar so the
/// icon's own built-in dark bar never shows around the swatch.
fn swatch_button(ui: &mut Ui, glyph: &str, tip: &str, open: bool, enabled: bool, swatch: Option<Color32>) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(TB_W, 28.0), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    if open {
        p.rect_filled(rect, 4.0, ACCENT_SOFT());
    } else if resp.is_pointer_button_down_on() && enabled {
        p.rect_filled(rect, 4.0, PRESSED());
    } else if resp.hovered() && enabled {
        p.rect_filled(rect, 4.0, HOVER());
    }
    let col = if !enabled { DISABLED() } else if open { ACCENT_DARK() } else { TEXT2() };
    let c = rect.center();
    // Material glyphs at 20px: the built-in bar spans x ±8.33, y bottom-7.6..-4.3.
    let bar = Rect::from_min_max(pos2(c.x - 8.4, rect.bottom() - 7.7), pos2(c.x + 8.4, rect.bottom() - 4.2));
    let clip = Rect::from_min_max(rect.min, pos2(rect.right(), bar.top() - 0.6));
    p.with_clip_rect(clip.intersect(p.clip_rect())).text(c, Align2::CENTER_CENTER, icon(glyph), egui::FontId::new(20.0, crate::fonts::icon_family()), col);
    match swatch {
        Some(sc) if enabled => {
            p.rect_filled(bar, 1.0, sc);
            // keep very light colours (white, pale yellow) visible
            if sc.r() as u16 + sc.g() as u16 + sc.b() as u16 > 690 {
                p.rect_stroke(bar, 1.0, Stroke::new(1.0, DIVIDER()), egui::StrokeKind::Inside);
            }
        }
        Some(_) => {
            p.rect_filled(bar, 1.0, DISABLED());
        }
        None => {}
    }
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    tooltip_gc(ui, &resp);
    tooltip(ui, &resp, tip);
    resp
}

// ------------------------------------------------------------------ ruler

fn ruler_bar(app: &mut App, ui: &mut Ui, r: Rect) {
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, APP_BG());
    let layout = app.ed.layout.clone();
    let pi = app.ed.page_hint.unwrap_or(0).min(layout.pages.len().saturating_sub(1));
    let Some(pg) = layout.pages.get(pi) else { return };
    let view = &app.view;
    let left = view.to_screen(pi, 0.0, 0.0).x;
    let s = view.scale;
    let right = left + pg.w * s;
    // Band: grey margins, white writing area, hairline frame.
    let band = Rect::from_min_max(pos2(left, r.top() + 6.0), pos2(right, r.bottom() - 4.0));
    let content = Rect::from_min_max(pos2(left + pg.left * s, band.top()), pos2(left + pg.right * s, band.bottom()));
    let margin_fill = if is_dark() { Color32::from_rgb(0x30, 0x30, 0x3A) } else { Color32::from_rgb(0xEC, 0xEC, 0xF4) };
    p.rect_filled(band, 3.0, margin_fill);
    p.rect_filled(content, 0.0, SURFACE());
    p.rect_stroke(band, 3.0, Stroke::new(1.0, LIGHT_DIVIDER()), StrokeKind::Inside);
    // ticks every 1/8 inch, measured from the left margin like Docs
    let unit = 72.0 * s / 8.0;
    let origin_x = content.left();
    let tick = Color32::from_rgb(0xA2, 0xA4, 0xAE);
    let label_font = ui_font(9.5);
    let first = -((pg.left * s / unit).floor() as i32);
    let last = ((pg.w - pg.left) * s / unit).floor() as i32;
    let cy = band.center().y;
    // pixel-snap to keep 1px ticks crisp
    let ppp = ctx.pixels_per_point();
    let snap = |x: f32| ((x * ppp).floor() + 0.5) / ppp;
    for i in first..=last {
        let x = origin_x + i as f32 * unit;
        if x <= band.left() + 2.0 || x >= band.right() - 2.0 {
            continue;
        }
        if i % 8 == 0 {
            if i != 0 && x > band.left() + 8.0 && x < band.right() - 8.0 {
                p.text(pos2(x, cy + 0.5), Align2::CENTER_CENTER, (i / 8).abs().to_string(), label_font.clone(), TEXT3());
            }
        } else {
            let h = if i % 4 == 0 { 3.5 } else { 1.5 };
            let xs = snap(x);
            p.line_segment([pos2(xs, cy - h), pos2(xs, cy + h)], Stroke::new(1.0 / ppp, tick));
        }
    }
    // indent markers
    let para = app.ed.cur_para().cloned().unwrap_or_default();
    let rp = app.ed.doc.resolve_para(&para);
    let base_l = content.left();
    let il = base_l + rp.indent_left * s;
    let fl = il + rp.indent_first * s;
    let ir = content.right() - rp.indent_right * s;
    let hot = |id: u8| ctx.read_response(Id::unique(("ruler_h", id))).is_some_and(|rr| rr.hovered() || rr.dragged());
    let mcol = |id: u8| if hot(id) { ACCENT_DARK() } else { ACCENT() };
    let tri = |x: f32, col: Color32| {
        // downward triangle hanging from the band top, white rim for contrast
        let y = band.top() + 0.5;
        let pts = vec![pos2(x - 5.5, y), pos2(x + 5.5, y), pos2(x, y + 6.5)];
        egui::Shape::convex_polygon(pts, col, Stroke::new(1.0, Color32::WHITE))
    };
    // first-line indent bar sits just above the band; triangles hang below its top edge
    let fl_r = Rect::from_min_max(pos2(fl - 6.0, r.top() + 1.5), pos2(fl + 6.0, band.top() - 1.5));
    p.rect_filled(fl_r.expand(0.5), 1.5, SURFACE());
    p.rect_filled(fl_r, 1.5, mcol(1));
    p.add(tri(il, mcol(0)));
    p.add(tri(ir, mcol(2)));
    // interactions
    let t = now(&ctx);
    let handles = [
        (1u8, Rect::from_min_max(pos2(fl - 7.0, r.top()), pos2(fl + 7.0, band.top()))),
        (0u8, Rect::from_min_max(pos2(il - 7.0, band.top()), pos2(il + 7.0, band.top() + 8.0))),
        (2u8, Rect::from_min_max(pos2(ir - 7.0, band.top()), pos2(ir + 7.0, band.top() + 8.0))),
    ];
    for (which, hr) in handles {
        let resp = ui.interact(hr, Id::unique(("ruler_h", which)), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            let (name, v) = match which {
                0 => ("Left indent", rp.indent_left),
                1 => ("First line indent", rp.indent_first),
                _ => ("Right indent", rp.indent_right),
            };
            if resp.dragged() {
                tooltip(ui, &resp, &format!("{name}: {:.2} in", v / 72.0));
            } else {
                tooltip(ui, &resp, name);
            }
        }
        tooltip_gc(ui, &resp);
        if resp.dragged() && !app.ed.readonly() {
            if let Some(pp) = resp.interact_pointer_pos() {
                let snap = |v: f32| (v / 9.0).round() * 9.0;
                let x_pt = snap((pp.x - base_l) / s);
                let gx = match which {
                    0 => il,
                    1 => fl,
                    _ => ir,
                };
                p.with_clip_rect(ctx.content_rect()).add(egui::Shape::dashed_line(&[pos2(gx, band.bottom()), pos2(gx, ctx.content_rect().bottom())], Stroke::new(1.0, ACCENT()), 4.0, 3.0));
                match which {
                    0 => {
                        let v = clampf(x_pt, 0.0, (content.width() / s) - 36.0);
                        let first_abs = rp.indent_left + rp.indent_first;
                        app.ed.adjust_para(t, move |q| {
                            q.props.indent_left = Some(v);
                            q.props.indent_first = Some(first_abs - v);
                        });
                    }
                    1 => {
                        let v = x_pt - rp.indent_left;
                        app.ed.adjust_para(t, move |q| q.props.indent_first = Some(v));
                    }
                    _ => {
                        let v = clampf((content.right() - pp.x) / s, 0.0, content.width() / s - 36.0);
                        let v = (v / 9.0).round() * 9.0;
                        app.ed.adjust_para(t, move |q| q.props.indent_right = Some(v));
                    }
                }
            }
        }
        if resp.drag_stopped() {
            app.ed.break_coalesce();
        }
    }
    // margin drags
    for (lft, x) in [(true, content.left()), (false, content.right())] {
        let hr = Rect::from_min_max(pos2(x - 4.0, band.top() + 8.0), pos2(x + 4.0, band.bottom()));
        let resp = ui.interact(hr, Id::unique(("ruler_m", lft)), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeColumn);
            p.line_segment([pos2(x, band.top() + 1.0), pos2(x, band.bottom() - 1.0)], Stroke::new(2.0, ACCENT()));
            let mv = if lft { pg.left } else { pg.w - pg.right };
            tooltip(ui, &resp, &format!("{}: {:.2} in", if lft { "Left margin" } else { "Right margin" }, mv / 72.0));
        }
        tooltip_gc(ui, &resp);
        if resp.dragged() && !app.ed.readonly() {
            if let Some(pp) = resp.interact_pointer_pos() {
                let si = app.ed.current_section();
                let v = if lft { (pp.x - left) / s } else { (right - pp.x) / s };
                let v = clampf((v / 9.0).round() * 9.0, 0.0, pg.w / 2.0 - 36.0);
                app.ed.begin(crate::editor::EditKind::Adjust, t);
                let sec = app.ed.tab_mut().section_mut(si);
                if lft {
                    sec.margins.left = v;
                } else {
                    sec.margins.right = v;
                }
                app.ed.changed();
            }
        }
        if resp.drag_stopped() {
            app.ed.break_coalesce();
        }
    }
}

// ------------------------------------------------------------------ popups

fn popups(app: &mut App, ctx: &egui::Context) {
    let Some(pop) = app.ui.popup else { return };
    let anchor = *app.ui.popup_anchor;
    let below = anchor.left_bottom() + vec2(0.0, 4.0);
    let mut rects = Vec::new();
    let mut picked: Option<Action> = None;
    let mut close = false;
    let t = now(ctx);
    match pop {
        Popup::Menu(i) => {
            let ms = menus();
            if i >= MENU_MORE {
                let items: Vec<MI> = ms.into_iter().skip(i - MENU_MORE).map(|(n, items)| MI::Sub(n, None, items)).collect();
                picked = ui_popup::cascade(app, ctx, &items, anchor.left_bottom() + vec2(0.0, 2.0), 0, &mut rects);
            } else if let Some((_, items)) = ms.get(i) {
                picked = ui_popup::cascade(app, ctx, items, anchor.left_bottom() + vec2(0.0, 2.0), 0, &mut rects);
            }
        }
        Popup::Zoom => {
            rects.push(surface(ctx, Id::unique("zoom_pop"), below, 120.0, |ui| {
                for z in [50u16, 75, 90, 100, 125, 150, 200] {
                    let cur = (app.ed.zoom * 100.0).round() as u16 == z;
                    if row(ui, 120.0, RowOpts { icon: None, label: &format!("{z}%"), shortcut: "", checked: Some(cur), enabled: true, submenu: false, highlight: false }).clicked() {
                        picked = Some(Action::Zoom(z));
                    }
                }
                ui_popup::sep(ui, 120.0);
                if row(ui, 120.0, RowOpts { icon: None, label: "Fit", shortcut: "", checked: None, enabled: true, submenu: false, highlight: false }).clicked() {
                    let w = app.ui.canvas_rect.width() - 80.0;
                    let pw = app.ed.layout.pages.first().map(|p| p.w).unwrap_or(612.0) * 96.0 / 72.0;
                    picked = Some(Action::Zoom(((w / pw) * 100.0).clamp(25.0, 400.0) as u16));
                }
            }));
        }
        Popup::Style => {
            let styles = [StyleId::Normal, StyleId::Title, StyleId::Subtitle, StyleId::H1, StyleId::H2, StyleId::H3, StyleId::H4, StyleId::H5, StyleId::H6];
            let w = 300.0;
            let cur = app.ed.cur_para().map(|p| p.style).unwrap_or(StyleId::Normal);
            let sub_open = app.ui.menu_path.first().copied();
            let mut sub_anchor = None;
            rects.push(surface(ctx, Id::unique("style_pop"), below, w, |ui| {
                for (i, st) in styles.iter().enumerate() {
                    let def = app.ed.doc.styles.get(*st);
                    let size = def.char.size.unwrap_or(11.0).min(26.0) * 0.9 + 3.0;
                    let font = crate::fonts::FontKey::new(def.char.font.as_deref().unwrap_or("Arimo"), def.char.bold.unwrap_or(false), def.char.italic.unwrap_or(false)).family();
                    let color = def.char.color.map(to_c32).unwrap_or(TEXT());
                    let h = (size * 1.4 + 10.0).max(32.0);
                    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
                    if resp.hovered() || sub_open == Some(i) {
                        ui.painter().rect_filled(r, 0.0, HOVER());
                    }
                    if *st == cur {
                        paint_icon(ui, pos2(r.left() + 22.0, r.center().y), "check", 18.0, TEXT2());
                    }
                    ui.painter().with_clip_rect(r).text(pos2(r.left() + 44.0, r.center().y), Align2::LEFT_CENTER, st.name(), egui::FontId::new(size, font), color);
                    let ar = Rect::from_min_max(pos2(r.right() - 40.0, r.top()), r.max);
                    let aresp = ui.interact(ar, Id::unique(("style_arrow", i)), Sense::click());
                    paint_icon(ui, ar.center(), "arrow_right", 20.0, TEXT2());
                    if aresp.hovered() || aresp.clicked() {
                        app.ui.menu_path = vec![i];
                    }
                    if sub_open == Some(i) {
                        sub_anchor = Some((i, r));
                    }
                    if resp.clicked() && !aresp.hovered() {
                        picked = Some(Action::Style(*st));
                    }
                }
                ui_popup::sep(ui, w);
                let resp = row(ui, w, RowOpts { icon: None, label: "Options", shortcut: "", checked: None, enabled: true, submenu: true, highlight: sub_open == Some(99) });
                if resp.hovered() {
                    app.ui.menu_path = vec![99];
                }
                if sub_open == Some(99) {
                    sub_anchor = Some((99, resp.rect));
                }
            }));
            if let Some((i, rr)) = sub_anchor {
                let pos = pos2(rects[0].right() - 2.0, rr.top() - 6.0);
                let items: Vec<MI> = if i == 99 {
                    vec![MI::A(Action::SaveDefaultStyles), MI::A(Action::UseDefaultStyles), MI::A(Action::ResetStyles)]
                } else {
                    let st = styles[i];
                    vec![MI::L(Action::Style(st), "Apply"), MI::L(Action::UpdateStyle, "Update to match")]
                };
                // the cascade at depth 1 uses menu_path[1]
                let mut sub_rects = Vec::new();
                if let Some(a) = ui_popup::cascade(app, ctx, &items, pos, 1, &mut sub_rects) {
                    if a == Action::UpdateStyle && i != 99 {
                        // capture the paragraph's look before it takes the style
                        app.ed.update_style_to_match_as(styles[i], t);
                        close = true;
                    } else {
                        picked = Some(a);
                    }
                }
                rects.extend(sub_rects);
            }
        }
        Popup::Font => {
            let w = 220.0;
            let cur = app.ed.caret_char().font;
            rects.push(surface(ctx, Id::unique("font_pop"), below, w, |ui| {
                ui_popup::header(ui, w, "FONTS");
                for name in crate::fonts::FAMILIES {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 0.0, HOVER());
                    }
                    if cur == name {
                        paint_icon(ui, pos2(r.left() + 20.0, r.center().y), "check", 18.0, TEXT2());
                    }
                    ui.painter().text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, name, egui::FontId::new(15.0, crate::fonts::FontKey::new(name, false, false).family()), TEXT());
                    if resp.clicked() {
                        let n = name.to_string();
                        app.ed.apply_char(t, move |c| c.font = Some(n.clone()));
                        close = true;
                    }
                }
            }));
        }
        Popup::TextColor | Popup::Highlight => {
            let hl = pop == Popup::Highlight;
            rects.push(surface(ctx, Id::unique("color_pop"), below, 240.0, |ui| {
                if let Some(c) = color_palette(app, ui, if hl { ColorTarget::Highlight } else { ColorTarget::Text }) {
                    match c {
                        None => {
                            if hl {
                                app.ed.apply_char(t, |p| p.highlight = None);
                            } else {
                                app.ed.apply_char(t, |p| p.color = Some(Rgb::BLACK));
                            }
                        }
                        Some(rgb) => {
                            if hl {
                                app.ed.apply_char(t, move |p| p.highlight = Some(rgb));
                            } else {
                                app.ed.apply_char(t, move |p| p.color = Some(rgb));
                            }
                        }
                    }
                    close = true;
                }
            }));
        }
        Popup::Align => {
            let cur = app.ed.cur_para().map(|p| app.ed.doc.resolve_para(p).align).unwrap_or(Align::Left);
            rects.push(surface(ctx, Id::unique("align_pop"), below, 150.0, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    for (a, ic) in [(Align::Left, "format_align_left"), (Align::Center, "format_align_center"), (Align::Right, "format_align_right"), (Align::Justify, "format_align_justify")] {
                        let act = Action::Align(a);
                        if icon_button(ui, ic, &format!("{} ({})", act.label(), act.shortcut()), cur == a, true).clicked() {
                            picked = Some(act);
                        }
                    }
                    ui.add_space(6.0);
                });
            }));
        }
        Popup::Spacing => {
            let w = 260.0;
            let items = vec![
                MI::L(Action::LineSpacing(100), "Single"),
                MI::A(Action::LineSpacing(115)),
                MI::A(Action::LineSpacing(150)),
                MI::L(Action::LineSpacing(200), "Double"),
                MI::Sep,
                MI::A(Action::AddSpaceBefore),
                MI::A(Action::AddSpaceAfter),
                MI::Sep,
                MI::A(Action::CustomSpacing),
            ];
            let _ = w;
            picked = ui_popup::cascade(app, ctx, &items, below, 0, &mut rects);
        }
        Popup::Bullets | Popup::Numbered => {
            let numbered = pop == Popup::Numbered;
            rects.push(surface(ctx, Id::unique("list_pop"), below, 252.0, |ui| {
                let n = if numbered { crate::layout::NUMBER_PRESETS.len() } else { crate::layout::BULLET_PRESETS.len() };
                let cols = 3;
                for rowi in 0..n.div_ceil(cols) {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        for c in 0..cols {
                            let i = rowi * cols + c;
                            if i >= n {
                                break;
                            }
                            let (r, resp) = ui.allocate_exact_size(vec2(76.0, 84.0), Sense::click());
                            let pr = r.shrink(4.0);
                            ui.painter().rect(pr, 2.0, SURFACE(), Stroke::new(if resp.hovered() { 2.0 } else { 1.0 }, if resp.hovered() { ACCENT() } else { DIVIDER() }), StrokeKind::Inside);
                            for lv in 0..3 {
                                let y = pr.top() + 16.0 + lv as f32 * 22.0;
                                let x = pr.left() + 10.0 + lv as f32 * 10.0;
                                let label = if numbered {
                                    let mut counters = [0u32; 9];
                                    counters[..=lv].iter_mut().for_each(|c| *c = 1);
                                    crate::layout::number_label(i as u8, lv as u8, &counters)
                                } else {
                                    crate::layout::BULLET_PRESETS[i][lv].to_string()
                                };
                                ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, &label, egui::FontId::new(9.0, crate::fonts::FontKey::new("Arimo", false, false).family()), TEXT2());
                                ui.painter().line_segment([pos2(x + 18.0, y), pos2(pr.right() - 6.0, y)], Stroke::new(2.0, Color32::from_gray(200)));
                            }
                            if resp.clicked() {
                                picked = Some(if numbered { Action::Numbered(i as u8) } else { Action::Bullets(i as u8) });
                            }
                        }
                    });
                }
            }));
        }
        Popup::Mode => {
            let w = 300.0;
            rects.push(surface(ctx, Id::unique("mode_pop"), pos2(anchor.right() - w, anchor.bottom() + 4.0), w, |ui| {
                for (m, ic, title, desc, a) in [
                    (Mode::Editing, "edit", "Editing", "Edit document directly", Action::ModeEditing),
                    (Mode::Suggesting, "rate_review", "Suggesting", "Edits become suggestions", Action::ModeSuggesting),
                    (Mode::Viewing, "visibility", "Viewing", "Read or print final document", Action::ModeViewing),
                ] {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 56.0), Sense::click());
                    if app.ed.mode == m {
                        ui.painter().rect_filled(r, 0.0, ACCENT_SOFTER());
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 0.0, HOVER());
                    }
                    paint_icon(ui, pos2(r.left() + 28.0, r.center().y), ic, 22.0, TEXT2());
                    ui.painter().text(pos2(r.left() + 56.0, r.center().y - 9.0), Align2::LEFT_CENTER, title, ui_font_medium(14.0), TEXT());
                    ui.painter().text(pos2(r.left() + 56.0, r.center().y + 10.0), Align2::LEFT_CENTER, desc, ui_font(12.0), TEXT3());
                    if resp.clicked() {
                        picked = Some(a);
                    }
                }
            }));
        }
        Popup::Checklist => {
            let cur = app.ed.cur_para().and_then(|p| p.list.as_ref()).and_then(|l| app.ed.doc.lists.get(&l.list)).filter(|d| d.kind == ListKind::Check).map(|d| d.preset);
            rects.push(surface(ctx, Id::unique("check_pop"), below, 180.0, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    for preset in [0u8, 1] {
                        let (r, resp) = ui.allocate_exact_size(vec2(80.0, 84.0), Sense::click());
                        let pr = r.shrink(4.0);
                        let on = cur == Some(preset);
                        ui.painter().rect(pr, 2.0, SURFACE(), Stroke::new(if resp.hovered() || on { 2.0 } else { 1.0 }, if resp.hovered() || on { ACCENT() } else { DIVIDER() }), StrokeKind::Inside);
                        for k in 0..3 {
                            let y = pr.top() + 18.0 + k as f32 * 22.0;
                            let b = Rect::from_center_size(pos2(pr.left() + 14.0, y), vec2(9.0, 9.0));
                            ui.painter().rect_stroke(b, 1.5, Stroke::new(1.2, TEXT2()), StrokeKind::Inside);
                            let done = k == 0;
                            if done {
                                ui.painter().line_segment([b.left_center() + vec2(1.5, 0.0), b.center_bottom() + vec2(0.0, -2.0)], Stroke::new(1.4, TEXT2()));
                                ui.painter().line_segment([b.center_bottom() + vec2(0.0, -2.0), b.right_top() + vec2(-1.0, 2.0)], Stroke::new(1.4, TEXT2()));
                            }
                            let lc = if done { Color32::from_gray(225) } else { Color32::from_gray(200) };
                            ui.painter().line_segment([pos2(b.right() + 6.0, y), pos2(pr.right() - 8.0, y)], Stroke::new(2.0, lc));
                            if done && preset == 0 {
                                ui.painter().line_segment([pos2(b.right() + 4.0, y), pos2(pr.right() - 6.0, y)], Stroke::new(1.0, TEXT2()));
                            }
                        }
                        tooltip_gc(ui, &resp);
                        tooltip(ui, &resp, if preset == 0 { "Checklist with strikethrough" } else { "Checklist" });
                        if resp.clicked() {
                            let t = now(ctx);
                            app.ed.toggle_list(ListKind::Check, Some(preset), t);
                            app.ui.popup = None;
                            ctx.memory_mut(|m| m.request_focus(app.canvas_id));
                        }
                    }
                });
            }));
        }
        Popup::BulletCtx => {
            // Docs' toolbar overflow: the items that did not fit, as a second floating toolbar
            let rest: Vec<usize> = ctx.data(|d| d.get_temp(overflow_id())).unwrap_or_default();
            let full_w: f32 = rest.iter().map(|i| tb_width(TB_ITEMS[*i])).sum::<f32>() + 16.0;
            let maxw = (ctx.content_rect().width() - 16.0).max(120.0);
            let w = full_w.min(maxw);
            let x = (anchor.right() - w).clamp(8.0, (ctx.content_rect().right() - w - 8.0).max(8.0));
            rects.push(surface(ctx, Id::unique("tb_overflow_pop"), pos2(x, anchor.bottom() + 6.0), w, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.set_max_width(w - 16.0);
                    ui.spacing_mut().item_spacing = vec2(1.4, 6.0);
                    ui.add_space(8.0);
                    for i in rest {
                        // separators would dangle at wrapped row ends: use a gap instead
                        if TB_ITEMS[i] == Tb::Sep {
                            ui.add_space(6.0);
                        } else {
                            tb_draw(app, ui, TB_ITEMS[i]);
                        }
                    }
                });
            }));
        }
        Popup::SearchMenus => {
            let w = 420.0;
            let pos = if anchor.width() > 0.0 { below } else { pos2(ctx.content_rect().center().x - w / 2.0, 120.0) };
            rects.push(surface(ctx, Id::unique("search_pop"), pos, w, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    let resp = text_field(ui, &mut app.ui.search, w - 24.0, "Search the menus (Alt+/)");
                    if app.ui.frame <= app.ui.popup_opened_frame + 1 {
                        resp.request_focus();
                    }
                });
                ui.add_space(6.0);
                let q = app.ui.search.to_lowercase();
                let mut hits: Vec<(String, Action, String)> = crate::actions::flat_actions().into_iter().filter(|(path, _, l)| !q.is_empty() && (l.to_lowercase().contains(&q) || path.to_lowercase().contains(&q))).collect();
                hits.sort_by_key(|(_, _, l)| !l.to_lowercase().starts_with(&q));
                hits.dedup_by(|a, b| a.1 == b.1);
                let enter = ctx.input(|i| i.key_pressed(Key::Enter));
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (k, (path, a, l)) in hits.iter().take(30).enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 40.0), if app.enabled(a) { Sense::click() } else { Sense::hover() });
                        if resp.hovered() || (k == 0 && !q.is_empty()) {
                            ui.painter().rect_filled(r, 0.0, HOVER());
                        }
                        if let Some(ic) = a.icon() {
                            paint_icon(ui, pos2(r.left() + 24.0, r.center().y), ic, 18.0, TEXT2());
                        }
                        let col = if app.enabled(a) { TEXT() } else { DISABLED() };
                        ui.painter().text(pos2(r.left() + 48.0, r.center().y - 8.0), Align2::LEFT_CENTER, l, ui_font(14.0), col);
                        ui.painter().text(pos2(r.left() + 48.0, r.center().y + 10.0), Align2::LEFT_CENTER, path, ui_font(11.0), TEXT3());
                        let sc = a.shortcut().split(' ').next().unwrap_or("");
                        ui.painter().text(pos2(r.right() - 16.0, r.center().y), Align2::RIGHT_CENTER, sc, ui_font(12.0), TEXT3());
                        if resp.clicked() || (k == 0 && enter && app.enabled(a)) {
                            picked = Some(*a);
                        }
                    }
                    if !q.is_empty() && hits.is_empty() {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            label(ui, "No results", 13.0, TEXT3());
                        });
                        ui.add_space(8.0);
                    }
                });
            }));
        }
        Popup::Emoji => {
            rects.push(crate::ui_dialogs::emoji_popup(app, ctx, below));
        }
        Popup::TitleMenu => {
            let ti = app.ui.emoji_cat;
            let w = 220.0;
            rects.push(surface(ctx, Id::unique("tab_menu"), below, w, |ui| {
                let ro = app.ed.readonly();
                let mk = |ic, l| RowOpts { icon: Some(ic), label: l, shortcut: "", checked: None, enabled: !ro, submenu: false, highlight: false };
                if row(ui, w, mk("edit", "Rename")).clicked() {
                    app.ui.tab_rename = Some((ti, app.ed.doc.tabs.get(ti).map(|t| t.title.clone()).unwrap_or_default()));
                    close = true;
                }
                if row(ui, w, mk("content_copy", "Duplicate")).clicked() {
                    app.ed.begin(crate::editor::EditKind::Other, t);
                    if let Some(tab) = app.ed.doc.tabs.get(ti).cloned() {
                        let mut nt = tab;
                        nt.id = new_id();
                        nt.title = format!("Copy of {}", nt.title);
                        // the copy gets its own paragraph ids, with its heading links
                        // pointing at its own headings
                        let taken = crate::model::ops::doc_para_ids(&app.ed.doc);
                        let mut map = std::collections::HashMap::new();
                        nt.for_each_story_mut(&mut |b| {
                            crate::model::ops::for_each_para_mut(b, &mut |p| {
                                if taken.contains(&p.id) {
                                    let n = new_id();
                                    map.insert(p.id, n);
                                    p.id = n;
                                }
                            });
                            for blk in b.iter_mut() {
                                if let Block::Table(tb) = blk {
                                    tb.id = new_id();
                                }
                            }
                        });
                        nt.for_each_story_mut(&mut |b| crate::model::ops::remap_heading_links(b, &map));
                        app.ed.doc.tabs.insert(ti + 1, nt);
                    }
                    app.ed.changed();
                    close = true;
                }
                if row(ui, w, mk("subdirectory_arrow_right", "Make subtab")).clicked() {
                    app.ed.begin(crate::editor::EditKind::Other, t);
                    if ti > 0 {
                        let d = app.ed.doc.tabs[ti - 1].depth;
                        let tab = &mut app.ed.doc.tabs[ti];
                        tab.depth = (tab.depth + 1).min(d + 1).min(2);
                    }
                    app.ed.changed();
                    close = true;
                }
                if row(ui, w, mk("format_indent_decrease", "Promote tab")).clicked() {
                    app.ed.begin(crate::editor::EditKind::Other, t);
                    let tab = &mut app.ed.doc.tabs[ti];
                    tab.depth = tab.depth.saturating_sub(1);
                    app.ed.changed();
                    close = true;
                }
                if row(ui, w, mk("add_reaction", "Choose emoji")).clicked() {
                    app.ui.emoji_cat = 200 + ti;
                    app.ui.popup = Some(Popup::Emoji);
                }
                ui_popup::sep(ui, w);
                let can_del = app.ed.doc.tabs.len() > 1 && !ro;
                if row(ui, w, RowOpts { icon: Some("delete"), label: "Delete", shortcut: "", checked: None, enabled: can_del, submenu: false, highlight: false }).clicked() {
                    app.ed.begin(crate::editor::EditKind::Other, t);
                    app.ed.doc.tabs.remove(ti);
                    app.ed.tab = app.ed.tab.min(app.ed.doc.tabs.len() - 1);
                    let first = first_para(&app.ed.doc.tabs[app.ed.tab].blocks).unwrap_or(PIdx::top(0));
                    app.ed.sel = Selection::caret(Pos { story: Story::Body, p: first, off: 0 });
                    app.ed.changed();
                    close = true;
                }
            }));
        }
        _ => {}
    }
    if let Some(a) = picked {
        app.ui.popup = None;
        app.ui.menu_path.clear();
        app.run(ctx, a);
        if app.ui.dialog.is_none() && app.ui.popup.is_none() {
            ctx.memory_mut(|m| m.request_focus(app.canvas_id));
        }
        return;
    }
    if close {
        app.ui.popup = None;
        app.ui.menu_path.clear();
        ctx.memory_mut(|m| m.request_focus(app.canvas_id));
        return;
    }
    if app.ui.frame > app.ui.popup_opened_frame && ui_popup::pressed_outside(ctx, &rects, anchor) {
        // menu bar presses are handled by the bar itself
        let on_menubar = matches!(pop, Popup::Menu(_)) && ctx.input(|i| i.pointer.press_origin().map(|p| p.y < TITLE_H && p.y > 36.0).unwrap_or(false));
        if !on_menubar {
            app.ui.popup = None;
            app.ui.menu_path.clear();
        }
    }
}

/// Docs colour grid. Returns Some(None) for "reset", Some(Some(c)) for a colour.
pub fn color_palette(app: &mut App, ui: &mut Ui, target: ColorTarget) -> Option<Option<Rgb>> {
    let highlight = target == ColorTarget::Highlight;
    let mut out = None;
    let w = 240.0;
    ui.add_space(2.0);
    {
        let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 0.0, HOVER());
        }
        paint_icon(ui, pos2(r.left() + 22.0, r.center().y), "format_color_reset", 18.0, TEXT2());
        ui.painter().text(pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, if highlight { "None" } else { "Reset" }, ui_font(14.0), TEXT());
        if resp.clicked() {
            out = Some(None);
        }
    }
    ui_popup::sep(ui, w);
    let cell = 22.0;
    for (ri, rowc) in COLOR_GRID.iter().enumerate() {
        if ri == 2 {
            ui.add_space(6.0);
        }
        let (r, _) = ui.allocate_exact_size(vec2(w, cell), Sense::hover());
        for (ci, c) in rowc.iter().enumerate() {
            let cr = Rect::from_center_size(pos2(r.left() + 12.0 + ci as f32 * cell + cell / 2.0, r.center().y), vec2(18.0, 18.0));
            let resp = ui.interact(cr, Id::unique(("pal", ri, ci, highlight)), Sense::click());
            let col = rgb_u32(*c);
            ui.painter().circle_filled(cr.center(), 9.0, to_c32(col));
            if *c == 0xFFFFFF || ri == 0 && ci >= 7 {
                ui.painter().circle_stroke(cr.center(), 9.0, Stroke::new(1.0, LIGHT_DIVIDER()));
            }
            if resp.hovered() {
                ui.painter().circle_stroke(cr.center(), 10.5, Stroke::new(1.5, TEXT2()));
            }
            tooltip_gc(ui, &resp);
            tooltip(ui, &resp, &format!("#{:06X}", c));
            if resp.clicked() {
                out = Some(Some(col));
            }
        }
    }
    ui.add_space(8.0);
    ui_popup::sep(ui, w);
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        label_medium(ui, "CUSTOM", 11.0, TEXT3());
    });
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, cell + 4.0), Sense::hover());
    let pr = Rect::from_center_size(pos2(r.left() + 12.0 + cell / 2.0, r.center().y), vec2(20.0, 20.0));
    let presp = ui.interact(pr, Id::unique(("pal_plus", format!("{target:?}"))), Sense::click());
    ui.painter().circle_stroke(pr.center(), 10.0, Stroke::new(1.0, OUTLINE()));
    paint_icon(ui, pr.center(), "add", 16.0, TEXT2());
    tooltip_gc(ui, &presp);
    tooltip(ui, &presp, "Add a custom color");
    if presp.clicked() {
        let cur = match target {
            ColorTarget::Highlight => app.ed.caret_char().highlight.unwrap_or(Rgb(0xFF, 0xFF, 0x00)),
            ColorTarget::Text => app.ed.caret_char().color,
            ColorTarget::CellBg | ColorTarget::PageColor => Rgb::WHITE,
            _ => Rgb::BLACK,
        };
        let (h, s, v) = rgb_to_hsv(cur);
        app.ui.dialog = Some(Dialog::CustomColor { target, hex: format!("#{}", cur.hex()), h, s, v });
        app.ui.popup = None;
    }
    let customs: Vec<Rgb> = app.settings.recent_colors.iter().map(|c| Rgb(c.0, c.1, c.2)).collect();
    for (i, c) in customs.iter().take(9).enumerate() {
        let cr = Rect::from_center_size(pos2(r.left() + 12.0 + (i + 1) as f32 * cell + cell / 2.0, r.center().y), vec2(18.0, 18.0));
        let resp = ui.interact(cr, Id::unique(("pal_custom", i, highlight)), Sense::click());
        ui.painter().circle_filled(cr.center(), 9.0, to_c32(*c));
        if resp.hovered() {
            ui.painter().circle_stroke(cr.center(), 10.5, Stroke::new(1.5, TEXT2()));
        }
        if resp.clicked() {
            out = Some(Some(*c));
        }
    }
    ui.add_space(4.0);
    out
}

pub fn rgb_to_hsv(c: Rgb) -> (f32, f32, f32) {
    let (r, g, b) = (c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    (h, s, max)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> Rgb {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Rgb(((r + m) * 255.0).round() as u8, ((g + m) * 255.0).round() as u8, ((b + m) * 255.0).round() as u8)
}

pub fn show_toast(app: &mut App, ctx: &egui::Context) {
    let Some((msg, t0)) = app.ui.toast.clone() else { return };
    let t = now(ctx);
    if t - t0 > 4.0 {
        app.ui.toast = None;
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
    let screen = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("toast")));
    let g = painter.layout_no_wrap(msg, ui_font(14.0), Color32::WHITE);
    let size = g.size() + vec2(48.0, 28.0);
    let r = Rect::from_min_size(pos2(screen.left() + 24.0, screen.bottom() - 24.0 - size.y), size);
    painter.rect_filled(r, 4.0, Color32::from_rgb(0x32, 0x33, 0x36));
    painter.galley(r.min + vec2(24.0, 14.0), g, Color32::WHITE);
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;

    #[test]
    fn listed_shortcuts_are_bound() {
        let ctrl = Modifiers { ctrl: true, ..Modifiers::NONE };
        let ctrl_shift = Modifiers { ctrl: true, shift: true, ..Modifiers::NONE };
        let ctrl_alt = Modifiers { ctrl: true, alt: true, ..Modifiers::NONE };
        let alt_shift = Modifiers { alt: true, shift: true, ..Modifiers::NONE };
        assert_eq!(match_shortcut(Key::G, None, ctrl), Some(Action::FindNext));
        assert_eq!(match_shortcut(Key::G, None, ctrl_shift), Some(Action::FindPrev));
        assert_eq!(match_shortcut(Key::C, None, ctrl_alt), Some(Action::CopyFormat));
        assert_eq!(match_shortcut(Key::V, None, ctrl_alt), Some(Action::PasteFormat));
        assert_eq!(match_shortcut(Key::Space, None, ctrl), Some(Action::ClearFormatting));
        assert_eq!(match_shortcut(Key::ArrowUp, None, alt_shift), Some(Action::MoveParaUp));
        assert_eq!(match_shortcut(Key::ArrowDown, None, alt_shift), Some(Action::MoveParaDown));
    }
}
