//! Popup surfaces: dropdown frames, menu rows, cascading menus.

use egui::{pos2, vec2, Align2, CornerRadius, Id, Pos2, Rect, Sense, Stroke, Ui};

use crate::actions::{Action, MI};
use crate::app::App;
use crate::theme::*;

/// Docs menu metrics: 32pt rows, icon centred 21pt in, label at 38pt, 17pt separators.
pub const ROW_H: f32 = 32.0;

/// Show a floating white surface at `pos`. Returns its rect.
pub fn surface(ctx: &egui::Context, id: Id, pos: Pos2, min_w: f32, add: impl FnOnce(&mut Ui)) -> Rect {
    let screen = ctx.content_rect();
    let prev = ctx.memory(|m| m.area_rect(id));
    let mut p = pos;
    if let Some(r) = prev {
        if p.x + r.width() > screen.right() - 4.0 {
            p.x = (screen.right() - r.width() - 4.0).max(4.0);
        }
        if p.y + r.height() > screen.bottom() - 4.0 {
            p.y = (screen.bottom() - r.height() - 4.0).max(4.0);
        }
    }
    let resp = egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(p).constrain(false).show(ctx, |ui| {
        let frame = egui::Frame::NONE.fill(SURFACE()).corner_radius(CornerRadius::same(4)).inner_margin(egui::Margin::symmetric(0, 6)).stroke(Stroke::new(1.0, LIGHT_DIVIDER()));
        if let Some(r) = prev {
            shadow(ui.painter(), r, 4.0);
        }
        frame.show(ui, |ui| {
            ui.set_min_width(min_w);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            add(ui);
        });
    });
    resp.response.rect
}

pub struct RowOpts<'a> {
    pub icon: Option<&'a str>,
    pub label: &'a str,
    pub shortcut: &'a str,
    pub checked: Option<bool>,
    pub enabled: bool,
    pub submenu: bool,
    pub highlight: bool,
}

pub fn row(ui: &mut Ui, w: f32, o: RowOpts) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW_H), if o.enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    if o.highlight {
        p.rect_filled(rect, 0.0, PRESSED());
    } else if resp.hovered() && o.enabled {
        p.rect_filled(rect, 0.0, HOVER());
    }
    let col = if o.enabled { TEXT() } else { DISABLED() };
    let icol = if o.enabled { TEXT2() } else { DISABLED() };
    if o.checked == Some(true) {
        paint_icon(ui, pos2(rect.left() + 21.0, rect.center().y), "check", 18.0, icol);
    } else if let Some(i) = o.icon {
        paint_icon(ui, pos2(rect.left() + 21.0, rect.center().y), i, 18.0, icol);
    }
    p.text(pos2(rect.left() + 38.0, rect.center().y), Align2::LEFT_CENTER, o.label, ui_font(14.0), col);
    if o.submenu {
        paint_icon(ui, pos2(rect.right() - 20.0, rect.center().y), "arrow_right", 20.0, icol);
    } else if !o.shortcut.is_empty() {
        let sc = o.shortcut.split(' ').next().unwrap_or("");
        p.text(pos2(rect.right() - 18.0, rect.center().y), Align2::RIGHT_CENTER, sc, ui_font(13.0), if o.enabled { TEXT3() } else { DISABLED() });
    }
    if o.enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
    }
    resp
}

pub fn sep(ui: &mut Ui, w: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, 17.0), Sense::hover());
    ui.painter().line_segment([pos2(rect.left(), rect.center().y), pos2(rect.right(), rect.center().y)], Stroke::new(1.0, LIGHT_DIVIDER()));
}

pub fn header(ui: &mut Ui, w: f32, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
    ui.painter().text(pos2(rect.left() + 16.0, rect.center().y), Align2::LEFT_CENTER, text, ui_font_medium(12.0), TEXT3());
}

fn text_w(ctx: &egui::Context, s: &str, size: f32) -> f32 {
    ctx.fonts_mut(|f| f.layout_no_wrap(s.to_string(), ui_font(size), TEXT()).size().x)
}

fn menu_width(ctx: &egui::Context, items: &[MI], depth: usize) -> f32 {
    // top-level menus are as wide as Docs' (File: 322pt); submenus hug their content
    let mut w: f32 = if depth == 0 { 322.0 } else { 200.0 };
    for it in items {
        let (l, sc) = match it {
            MI::A(a) => (a.label(), a.shortcut().split(' ').next().unwrap_or("").to_string()),
            MI::L(a, l) => (l.to_string(), a.shortcut().split(' ').next().unwrap_or("").to_string()),
            MI::Sub(n, _, _) => (n.to_string(), "  ".into()),
            MI::Sep => continue,
        };
        w = w.max(38.0 + text_w(ctx, &l, 14.0) + 40.0 + if sc.is_empty() { 0.0 } else { text_w(ctx, &sc, 13.0) + 8.0 });
    }
    w.min(420.0)
}

/// Draw one cascading menu level. Returns a picked action. Adds every surface rect to `rects`.
pub fn cascade(app: &mut App, ctx: &egui::Context, items: &[MI], pos: Pos2, depth: usize, rects: &mut Vec<Rect>) -> Option<Action> {
    let w = menu_width(ctx, items, depth).min(ctx.content_rect().width() - 8.0);
    let mut picked = None;
    let mut sub_open: Option<(usize, Rect)> = None;
    let open_idx = app.ui.menu_path.get(depth).copied();
    let id = Id::unique(("wt_menu", depth));
    let r = surface(ctx, id, pos, w, |ui| {
        for (i, it) in items.iter().enumerate() {
            match it {
                MI::Sep => sep(ui, w),
                MI::A(a) | MI::L(a, _) => {
                    let label = match it {
                        MI::L(_, l) => l.to_string(),
                        _ => a.label(),
                    };
                    let is_table = *a == Action::InsertTable(0, 0);
                    let resp = row(
                        ui,
                        w,
                        RowOpts {
                            icon: a.icon(),
                            label: &label,
                            shortcut: a.shortcut(),
                            checked: app.checked(a),
                            enabled: app.enabled(a),
                            submenu: is_table,
                            highlight: is_table && open_idx == Some(i),
                        },
                    );
                    if resp.hovered() {
                        app.ui.menu_path.truncate(depth);
                        if is_table {
                            app.ui.menu_path.push(i);
                        }
                    }
                    if is_table && open_idx == Some(i) {
                        sub_open = Some((i, resp.rect));
                    }
                    if resp.clicked() && !is_table {
                        picked = Some(*a);
                    }
                }
                MI::Sub(name, icon, _) => {
                    let resp = row(ui, w, RowOpts { icon: *icon, label: name, shortcut: "", checked: None, enabled: true, submenu: true, highlight: open_idx == Some(i) });
                    if resp.hovered() || resp.clicked() {
                        if open_idx != Some(i) {
                            app.ui.menu_path.truncate(depth);
                            app.ui.menu_path.push(i);
                        }
                    }
                    if app.ui.menu_path.get(depth) == Some(&i) {
                        sub_open = Some((i, resp.rect));
                    }
                }
            }
        }
    });
    rects.push(r);
    if let Some((i, rr)) = sub_open {
        let p = pos2(r.right() - 2.0, rr.top() - 6.0);
        match &items[i] {
            MI::Sub(_, _, sub) => {
                if let Some(a) = cascade(app, ctx, sub, p, depth + 1, rects) {
                    picked = Some(a);
                }
            }
            MI::A(Action::InsertTable(..)) => {
                if let Some((r, c)) = table_grid(app, ctx, p, rects) {
                    picked = Some(Action::InsertTable(r as u8, c as u8));
                }
            }
            _ => {}
        }
    }
    picked
}

/// Docs-style table size picker grid.
pub fn table_grid(app: &mut App, ctx: &egui::Context, pos: Pos2, rects: &mut Vec<Rect>) -> Option<(usize, usize)> {
    let mut picked = None;
    let (gr, gc) = app.ui.grid_hover;
    let rows = (gr + 2).clamp(5, 20);
    let cols = (gc + 2).clamp(5, 20);
    let cell = 18.0;
    let w = cols as f32 * cell + 24.0;
    let r = surface(ctx, Id::unique("wt_table_grid"), pos, w, |ui| {
        ui.add_space(6.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(w, rows as f32 * cell + 4.0), Sense::click());
        let origin = rect.min + vec2(12.0, 2.0);
        if let Some(hp) = resp.hover_pos() {
            let c = ((hp.x - origin.x) / cell).floor().clamp(0.0, 19.0) as usize;
            let r = ((hp.y - origin.y) / cell).floor().clamp(0.0, 19.0) as usize;
            app.ui.grid_hover = (r, c);
        }
        let (hr, hc) = app.ui.grid_hover;
        for r in 0..rows {
            for c in 0..cols {
                let cr = Rect::from_min_size(origin + vec2(c as f32 * cell, r as f32 * cell), vec2(cell - 3.0, cell - 3.0));
                let on = r <= hr && c <= hc;
                ui.painter().rect(
                    cr,
                    1.0,
                    if on { ACCENT_SOFT() } else { SURFACE() },
                    Stroke::new(1.0, if on { ACCENT() } else { DIVIDER() }),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if resp.clicked() {
            picked = Some((hr + 1, hc + 1));
        }
        let (lr, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
        ui.painter().text(lr.center(), Align2::CENTER_CENTER, format!("{} x {}", hc + 1, hr + 1), ui_font(13.0), TEXT2());
    });
    rects.push(r);
    picked
}

/// Returns true when a press happened outside all `rects` (and the anchor).
pub fn pressed_outside(ctx: &egui::Context, rects: &[Rect], anchor: Rect) -> bool {
    ctx.input(|i| {
        if !i.pointer.any_pressed() {
            return false;
        }
        let Some(p) = i.pointer.press_origin().or(i.pointer.interact_pos()) else { return false };
        !rects.iter().any(|r| r.contains(p)) && !anchor.contains(p)
    })
}
