//! The document canvas: scrolling, painting, keyboard + mouse editing and in-canvas overlays.

use egui::{pos2, vec2, Align2, Color32, CornerRadius, Event, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui};

use crate::actions::Action;
use crate::app::{now, App, Dialog, Drag, Side};
use crate::editor::{EditKind, Mode};
use crate::model::ops::*;
use crate::model::*;
use crate::render::{self, hit_test, image_rect, PaintOpts, View, Zone};
use crate::theme::*;
use crate::ui_popup::{self, row, surface, RowOpts};

const CARD_W: f32 = 280.0;

fn hf_mode(app: &App) -> bool {
    matches!(app.ed.sel.head.story, Story::Header { .. } | Story::Footer { .. })
}

fn margin_cards(app: &App) -> bool {
    app.ui.new_comment.is_some() || app.ed.doc.comments.iter().any(|c| !c.resolved) || !app.ed.all_revisions().is_empty()
}

fn compute_view(app: &mut App, rect: Rect, left_reserved: f32) {
    let reserve = if margin_cards(app) { CARD_W + 40.0 } else { 0.0 };
    // tiled / narrow windows: at 100% or less, shrink the page to the window width (Docs' "Fit")
    let page_pt = app.ed.layout.pages.iter().map(|p| p.w).fold(0.0f32, f32::max);
    let room = rect.width() - left_reserved - reserve - 32.0;
    let zoom = if app.ed.zoom <= 1.0 && page_pt > 0.0 && page_pt * app.ed.zoom * 96.0 / 72.0 > room { clampf(room / (page_pt * 96.0 / 72.0), 0.4_f32.min(app.ed.zoom), app.ed.zoom) } else { app.ed.zoom };
    app.ui.fit_zoom = (zoom - app.ed.zoom).abs() > 0.001;
    let mut v = View::compute(&app.ed.layout, zoom, rect.width());
    let pw = page_pt * v.scale;
    let avail_l = left_reserved + 16.0;
    let avail_r = rect.width() - reserve - 16.0;
    // Docs centres the page in the whole window (less its 38pt right rail) and only moves it
    // right when the outline would otherwise overlap it.
    let mut left = ((rect.width() - reserve - 38.0 - pw) / 2.0).round();
    if left < avail_l {
        left = (((avail_l + avail_r) / 2.0) - pw / 2.0).round().max(avail_l);
    }
    if left < avail_l && pw + avail_l + reserve + 16.0 > rect.width() {
        left = (rect.width() - reserve - pw).max(avail_l.min((rect.width() - pw) / 2.0)).max(16.0);
    }
    if left + pw + reserve > rect.width() {
        left = left.min(rect.width() - pw - reserve).max(16.0);
    }
    for (i, l) in v.lefts.iter_mut().enumerate() {
        let w = app.ed.layout.pages[i].w * v.scale;
        *l = left + (pw - w) / 2.0;
    }
    v.total.x = (left + pw + reserve + 16.0).max(rect.width());
    app.ui.scroll_x = app.ui.scroll_x.clamp(0.0, (v.total.x - rect.width()).max(0.0));
    app.ui.scroll_y = app.ui.scroll_y.clamp(0.0, (v.total.y - rect.height()).max(0.0));
    v.origin = rect.min + vec2(-app.ui.scroll_x, -app.ui.scroll_y);
    app.view = v;
}

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect, left_reserved: f32) {
    let ctx = ui.ctx().clone();
    let t = now(&ctx);
    app.ui.canvas_rect = rect.into();
    let reserve = if margin_cards(app) { CARD_W + 40.0 } else { 0.0 };
    let pageless_px = (rect.width() - left_reserved - reserve - 96.0).max(300.0).min(1200.0 * app.ed.zoom);
    app.ensure_layout(&ctx, pageless_px);
    compute_view(app, rect, left_reserved);
    if let Some(y) = app.ui.scroll_to.take() {
        app.ui.scroll_y = y;
        compute_view(app, rect, left_reserved);
    }

    let resp = ui.interact(rect, app.canvas_id, Sense::click_and_drag());
    let focused = ctx.memory(|m| m.has_focus(app.canvas_id));
    if focused {
        ctx.memory_mut(|m| {
            m.set_focus_lock_filter(app.canvas_id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true })
        });
    } else if ctx.memory(|m| m.focused().is_none()) && app.ui.dialog.is_none() && app.ui.popup.is_none() && app.ui.title_edit.is_none() {
        ctx.memory_mut(|m| m.request_focus(app.canvas_id));
    }

    // ---------------------------------------------------------------- scrolling & zoom
    if resp.hovered() || resp.contains_pointer() {
        let (scroll, zoom, ctrl) = ctx.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.modifiers.ctrl));
        if ctrl && (zoom - 1.0).abs() > 0.001 {
            app.ed.zoom = (app.ed.zoom * zoom).clamp(0.25, 4.0);
        } else if scroll != egui::Vec2::ZERO {
            app.ui.scroll_y -= scroll.y;
            app.ui.scroll_x -= scroll.x;
            compute_view(app, rect, left_reserved);
        }
    }

    // ---------------------------------------------------------------- input
    let rev_before = app.ed.rev;
    let sel_before = app.ed.sel;
    // the small fix menu (double-click, Alt+Down) gives way to typing
    if app.ui.ctx_fix_only && app.ui.ctx_menu.is_some() {
        let typing = ctx.input(|i| {
            i.events.iter().any(|e| match e {
                Event::Text(_) | Event::Paste(_) => true,
                Event::Key { key, pressed: true, .. } => !matches!(key, Key::ArrowUp | Key::ArrowDown | Key::Enter | Key::Escape),
                _ => false,
            })
        });
        if typing {
            app.ui.ctx_menu = None;
            app.ui.ctx_grammar = None;
        }
    }
    // open dialogs, menus and popups take the keyboard
    if focused && app.ui.dialog.is_none() && app.ui.popup.is_none() && app.ui.ctx_menu.is_none() {
        keyboard(app, &ctx, rect);
    }
    app.ui.canvas_overlays_prev = std::mem::take(&mut app.ui.canvas_overlays);
    mouse(app, ui, &resp, rect);
    if app.ed.rev != rev_before || app.ed.sel != sel_before {
        app.ed.blink_t = t;
        if app.ed.rev != rev_before || matches!(app.ui.drag, Drag::None) {
            app.ed.want_scroll = true;
        }
        app.ensure_layout(&ctx, pageless_px);
        compute_view(app, rect, left_reserved);
    }
    // page hint follows caret
    if let Some(li) = app.ed.layout.line_of(&app.ed.sel.head, app.ed.page_hint) {
        app.ed.page_hint = Some(app.ed.layout.lines[li].page);
    }
    if app.ed.want_scroll {
        app.ed.want_scroll = false;
        if let Some(cr) = render::caret_rect(&app.ed, &app.view) {
            let vis = rect.shrink2(vec2(0.0, 40.0));
            if cr.top() < vis.top() {
                app.ui.scroll_y -= vis.top() - cr.top();
            } else if cr.bottom() > vis.bottom() {
                app.ui.scroll_y += cr.bottom() - vis.bottom();
            }
            compute_view(app, rect, left_reserved);
        }
    }

    crate::ai::tick(app, &ctx);

    // ---------------------------------------------------------------- paint
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, APP_BG());
    let caret_on = focused && ((t - app.ed.blink_t) % 1.06) < 0.53;
    if focused {
        let next = 0.53 - ((t - app.ed.blink_t) % 0.53);
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(next.max(0.02)));
    }
    let drag_image = match &app.ui.drag {
        Drag::ImageResize { cur, .. } | Drag::ImageMove { cur, .. } => Some((*cur, 0.0)),
        _ => None,
    };
    {
        let hf = hf_mode(app);
        let spell_on = app.settings.spell_underline;
        let App { ed, tex, spell, ui: uis, view, assist, .. } = app;
        let mut spell_fn = |w: &str| spell_on && spell.misspelled(w);
        let ghost = if focused { assist.ghost_for(ed) } else { None };
        let mut opts = PaintOpts { focused, caret_on, nonprinting: uis.nonprinting, spell: &mut spell_fn, hf_mode: hf, drag_image, grammar: Some(&assist.marks), ghost };
        render::paint_doc(ui, &painter, ed, view, rect, tex, &mut opts);
    }
    if !app.spell.ready() && app.settings.spell_underline {
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
    }
    // IME position
    if focused {
        if let Some(cr) = render::caret_rect(&app.ed, &app.view) {
            ctx.output_mut(|o| o.ime = Some(egui::output::IMEOutput { purpose: Default::default(), rect, cursor_rect: cr, should_interrupt_composition: false }));
        }
    }
    // paint-format cursor
    if app.ed.paint_fmt.is_some() && resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::Copy);
    } else if resp.hovered() {
        if let Some(p) = resp.hover_pos() {
            let hit = hit_test(&app.ed, &app.view, p, hf_mode(app));
            let icon = match &hit {
                Some(h) if h.image.is_some() => egui::CursorIcon::Default,
                Some(h) if h.check.is_some() || h.toc.is_some() => egui::CursorIcon::PointingHand,
                Some(h) if h.link.is_some() && ctx.input(|i| i.modifiers.ctrl) => egui::CursorIcon::PointingHand,
                _ => egui::CursorIcon::Text,
            };
            ctx.set_cursor_icon(icon);
        }
    }
    scrollbar(app, ui, rect, left_reserved);
    // ---------------------------------------------------------------- overlays
    hf_bar(app, ui, rect);
    empty_doc_chips(app, ui, rect);
    selection_actions(app, ui, rect);
    margin(app, ui, rect);
    image_toolbar(app, ui, rect);
    link_card(app, ui);
    link_editor(app, ui);
    find_bar(app, ui, rect);
    context_menu(app, &ctx);
    if app.settings.word_count_box {
        word_count_box(app, ui, rect);
    }
    if app.ed.layout.pages.len() > 1 && resp.hovered() {
        // page indicator while scrolling
        let scrolling = ctx.input(|i| i.smooth_scroll_delta().y.abs() > 0.1);
        if scrolling {
            app.ui.hover_link = None;
        }
    }
}

// ------------------------------------------------------------------ keyboard

fn next_cell(app: &mut App, back: bool, t: f64) {
    let ed = &mut app.ed;
    let Some((b, r, c)) = ed.cur_cell() else { return };
    let story = ed.sel.head.story;
    let Some(tb) = ed.table(story, b) else { return };
    let (rows, cols) = (tb.rows.len(), tb.ncols());
    let mut cells = Vec::new();
    for rr in 0..rows {
        for cc in 0..cols {
            if !tb.rows[rr].cells[cc].covered {
                cells.push((rr, cc));
            }
        }
    }
    let i = cells.iter().position(|x| *x == (r, c)).unwrap_or(0);
    let target = if back {
        if i == 0 {
            return;
        }
        cells[i - 1]
    } else if i + 1 >= cells.len() {
        if ed.readonly() {
            return;
        }
        // add a row at the end
        let tmpl = tb.rows[rows - 1].clone();
        ed.begin(EditKind::Other, t);
        if let Some(tm) = ed.table_mut(story, b) {
            tm.rows.push(TableRow { cells: tmpl.cells.iter().map(|c| Cell { bg: c.bg, v_align: c.v_align, ..Cell::default() }).collect(), min_height: tmpl.min_height });
        }
        ed.changed();
        (rows, 0)
    } else {
        cells[i + 1]
    };
    let cell_len = ed.table(story, b).and_then(|t| t.rows[target.0].cells[target.1].blocks.len().checked_sub(1)).unwrap_or(0);
    let last = PIdx::in_cell(b, target.0, target.1, cell_len);
    let start = Pos { story, p: PIdx::in_cell(b, target.0, target.1, 0), off: 0 };
    let end_len = ed.tab().para(story, last).map(|p| p.len()).unwrap_or(0);
    let end = Pos { story, p: last, off: end_len };
    ed.sel = Selection { anchor: start, head: end };
}

fn keyboard(app: &mut App, ctx: &egui::Context, rect: Rect) {
    let t = now(ctx);
    let events = ctx.input(|i| i.events.clone());
    let prefs = app.settings.prefs();
    let ro = app.ed.readonly();
    for e in events {
        match e {
            Event::Text(s) => {
                if ro || s.chars().all(|c| c.is_control()) {
                    continue;
                }
                if app.ed.sel_image.is_some() && app.ed.sel.is_caret() {
                    app.ed.sel_image = None;
                }
                app.ed.type_text(&s, t, &prefs);
                crate::ai::on_typed(app, &s);
            }
            Event::Ime(egui::ImeEvent::Commit(s)) => {
                if !ro && !s.is_empty() {
                    app.ed.type_text(&s, t, &prefs);
                }
            }
            Event::Copy => app.copy(ctx),
            Event::Cut => {
                if !ro {
                    app.run(ctx, Action::Cut);
                }
            }
            Event::Paste(s) => {
                if !ro {
                    let plain = ctx.input(|i| i.modifiers.shift);
                    app.paste(ctx, plain, Some(s));
                }
            }
            Event::Key { key, physical_key, pressed: true, modifiers: m, .. } => {
                if let Some(a) = crate::ui_chrome::match_shortcut(key, physical_key, m) {
                    app.run(ctx, a);
                    if app.ui.dialog.is_some() || ctx.memory(|mm| mm.focused()) != Some(app.canvas_id) {
                        break;
                    }
                    continue;
                }
                // predictive text: Tab takes it, Escape (below) dismisses it
                if key == Key::Tab && !ro && m.is_none() && crate::ai::accept_ghost(app, t) {
                    continue;
                }
                if key == Key::Escape && app.assist.ghost_for(&app.ed).is_some() {
                    app.assist.dismiss_ghost();
                    continue;
                }
                // Alt+Down on an underlined word opens its correction menu
                if key == Key::ArrowDown && m.alt && !m.shift && !m.ctrl && !ro && app.ed.sel_image.is_none() {
                    let h = app.ed.sel.head;
                    let before = Pos { off: h.off.saturating_sub(1), ..h };
                    if open_fix_menu(app, &h, true) || (h.off > 0 && open_fix_menu(app, &before, true)) {
                        break;
                    }
                }
                let ed = &mut app.ed;
                let word = m.ctrl || m.alt;
                match key {
                    Key::ArrowLeft | Key::ArrowRight => {
                        let dir = if key == Key::ArrowLeft { -1 } else { 1 };
                        if let Some(ip) = ed.sel_image.take() {
                            if !m.shift {
                                ed.sel = Selection::caret(if dir < 0 { ip } else { Pos { off: ip.off + 1, ..ip } });
                                continue;
                            }
                        }
                        ed.move_h(dir, word, m.shift);
                    }
                    Key::ArrowUp | Key::ArrowDown => {
                        let dir = if key == Key::ArrowUp { -1 } else { 1 };
                        ed.sel_image = None;
                        if m.ctrl {
                            ed.move_para_edge(dir, m.shift);
                        } else {
                            ed.move_v(dir, m.shift, None);
                        }
                    }
                    Key::Home | Key::End => {
                        ed.sel_image = None;
                        if m.ctrl {
                            ed.move_doc_edge(key == Key::End, m.shift);
                        } else {
                            ed.move_line_edge(key == Key::End, m.shift);
                        }
                    }
                    Key::PageUp | Key::PageDown => {
                        let h = rect.height() / app.view.scale * 0.9;
                        ed.move_v(if key == Key::PageUp { -1 } else { 1 }, m.shift, Some(h));
                        app.ui.scroll_y += if key == Key::PageUp { -rect.height() * 0.9 } else { rect.height() * 0.9 };
                    }
                    Key::Enter if !ro => {
                        if m.ctrl {
                            continue;
                        }
                        if m.shift {
                            ed.type_text("\u{000B}", t, &prefs);
                        } else {
                            ed.enter(t);
                        }
                    }
                    Key::Backspace if !ro => {
                        if ed.sel_image.is_some() && ed.sel.is_caret() {
                            app.delete_image(t);
                        } else {
                            ed.backspace(word, t);
                        }
                    }
                    Key::Delete if !ro => {
                        if m.shift {
                            app.run(ctx, Action::Cut);
                        } else if ed.sel_image.is_some() && ed.sel.is_caret() {
                            app.delete_image(t);
                        } else {
                            ed.delete_forward(word, t);
                        }
                    }
                    Key::Tab if !ro => {
                        if ed.cur_cell().is_some() && !m.ctrl {
                            next_cell(app, m.shift, t);
                        } else if ed.cur_para().map(|p| p.list.is_some()).unwrap_or(false) || (!ed.sel.is_caret() && ed.sel.anchor.p != ed.sel.head.p) {
                            ed.indent(if m.shift { -1 } else { 1 }, t);
                        } else if !m.shift {
                            ed.type_text("\t", t, &prefs);
                        }
                    }
                    Key::Escape => {
                        if hf_mode(app) {
                            let first = first_para(&app.ed.tab().blocks).unwrap_or(PIdx::top(0));
                            app.ed.set_caret(Pos { story: Story::Body, p: first, off: 0 });
                        }
                        app.ed.sel_image = None;
                        app.ed.paint_fmt = None;
                        app.ui.link_edit = None;
                        app.ui.hover_link = None;
                        if app.ed.show_find {
                            app.ed.show_find = false;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

// ------------------------------------------------------------------ mouse

fn apply_paint_format(app: &mut App, t: f64) {
    let Some((cp, pp, st, sticky)) = app.ed.paint_fmt.clone() else { return };
    if app.ed.sel.is_caret() {
        return;
    }
    let cp2 = cp.clone();
    app.ed.apply_char(t, move |c| *c = cp2.clone());
    let multi = app.ed.sel.anchor.p != app.ed.sel.head.p;
    if multi || app.ed.sel.ordered().0.off == 0 {
        app.ed.apply_para(t, |p| {
            p.style = st;
            p.props = pp.clone();
        });
    }
    if !sticky {
        app.ed.paint_fmt = None;
    }
}

fn mouse(app: &mut App, ui: &mut Ui, resp: &egui::Response, rect: Rect) {
    let ctx = ui.ctx().clone();
    let t = now(&ctx);
    let hf = hf_mode(app);
    let (pressed, released, down, pos, mods) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.primary_down(), i.pointer.interact_pos(), i.modifiers));
    let on_overlay = pos.map(|p| app.ui.canvas_overlays_prev.iter().any(|r| r.contains(p))).unwrap_or(false);
    let over = resp.hovered() && !on_overlay;
    let ro = app.ed.readonly();
    if pressed && over {
        let Some(p) = pos else { return };
        ctx.memory_mut(|m| m.request_focus(app.canvas_id));
        app.ui.link_edit = None;
        // click count
        let (lt, lp, lc) = app.ui.last_click;
        let count = if t - lt < 0.45 && (p - lp).length() < 5.0 { lc % 3 + 1 } else { 1 };
        app.ui.last_click = (t, p, count);
        // image handles
        if let Some(ip) = app.ed.sel_image {
            if let Some((pg, x, y, w, h)) = image_rect(&app.ed, &ip) {
                let r = Rect::from_min_size(app.view.to_screen(pg, x, y), vec2(w, h) * app.view.scale);
                let rot = pos2(r.center().x, r.top() - 22.0);
                if !ro && (p - rot).length() < 8.0 {
                    app.ui.drag = Drag::ImageRotate { center: r.center(), orig: app.ed.selected_image_obj().map(|i| i.rotation).unwrap_or(0.0) };
                    return;
                }
                for (hi, hp) in render::handle_points(r).iter().enumerate() {
                    if !ro && (p - *hp).length() < 8.0 {
                        app.ui.drag = Drag::ImageResize { handle: hi, start: p, orig: (r.left(), r.top(), r.width(), r.height()), cur: r };
                        return;
                    }
                }
            }
        }
        let Some(hit) = hit_test(&app.ed, &app.view, p, hf) else { return };
        if let Some(ip) = hit.image {
            app.ed.sel_image = Some(ip);
            app.ed.sel = Selection::caret(Pos { off: ip.off + 1, ..ip });
            if let Some((pg, x, y, w, h)) = image_rect(&app.ed, &ip) {
                let r = Rect::from_min_size(app.view.to_screen(pg, x, y), vec2(w, h) * app.view.scale);
                if !ro {
                    app.ui.drag = Drag::ImageMove { start: p, orig: (r.left(), r.top()), cur: r };
                }
            }
            if count == 2 {
                app.ui.side = Some(Side::ImageOptions);
            }
            return;
        }
        app.ed.sel_image = None;
        if let Some((story, pidx)) = hit.check {
            if !ro {
                app.ed.begin(EditKind::Other, t);
                if let Some(b) = app.ed.blocks_mut(story) {
                    if let Some(para) = para_in_mut(b, pidx) {
                        if let Some(l) = &mut para.list {
                            l.checked = !l.checked;
                        }
                    }
                }
                app.ed.changed();
            }
            return;
        }
        if hit.toc.is_some() {
            if let Some(l) = &hit.link {
                let l = l.clone();
                app.follow_link(&ctx, &l);
                app.ed.want_scroll = true;
            } else {
                app.ed.sel_toc = hit.toc;
                app.ui.side = Some(Side::Toc);
            }
            return;
        }
        app.ed.sel_toc = None;
        // header / footer zones
        if !app.ed.doc.pageless {
            if !hf && hit.zone != Zone::Body {
                if count >= 2 && !ro {
                    app.edit_hf(hit.zone == Zone::Header, t);
                    let hit2 = hit_test(&app.ed, &app.view, p, true);
                    if let Some(pp) = hit2.and_then(|h| h.pos) {
                        if matches!(pp.story, Story::Header { .. } | Story::Footer { .. }) {
                            app.ed.set_caret(pp);
                        }
                    }
                }
                return;
            }
            if hf && hit.zone == Zone::Body {
                if let Some(pp) = hit_test(&app.ed, &app.view, p, false).and_then(|h| h.pos) {
                    app.ed.set_caret(pp);
                }
                return;
            }
        }
        let Some(pp) = hit.pos else { return };
        if mods.ctrl {
            if let Some(l) = &hit.link {
                let l = l.clone();
                app.follow_link(&ctx, &l);
                return;
            }
        }
        match count {
            1 => {
                if mods.shift {
                    app.ed.sel.head = pp;
                } else {
                    app.ed.sel = Selection::caret(pp);
                    app.ed.page_hint = Some(hit.page);
                }
                app.ed.pending = None;
                app.ed.pref_x = None;
                app.ui.drag = Drag::Select;
            }
            2 => {
                let (a, b) = app.ed.word_at(&pp);
                app.ed.sel = Selection { anchor: a, head: b };
                // on an underlined word, offer the fix right away
                open_fix_menu(app, &pp, false);
            }
            _ => {
                let len = app.ed.para(&pp).map(|p| p.len()).unwrap_or(0);
                app.ed.sel = Selection { anchor: Pos { off: 0, ..pp }, head: Pos { off: len, ..pp } };
            }
        }
        app.ed.break_coalesce();
        // link card
        app.ui.hover_link = hit.link.clone().map(|l| (l, p));
    }
    // dragging
    if down {
        if let Some(p) = pos {
            match app.ui.drag.clone() {
                Drag::Select => {
                    // autoscroll
                    if p.y > rect.bottom() - 10.0 {
                        app.ui.scroll_y += ((p.y - rect.bottom() + 10.0) * 0.5).min(40.0);
                        ctx.request_repaint();
                    } else if p.y < rect.top() + 10.0 {
                        app.ui.scroll_y -= ((rect.top() + 10.0 - p.y) * 0.5).min(40.0);
                        ctx.request_repaint();
                    }
                    if let Some(h) = hit_test(&app.ed, &app.view, p, hf).and_then(|h| h.pos) {
                        if h.story == app.ed.sel.anchor.story {
                            // keep selection inside one container when crossing table borders
                            if h.p.block == app.ed.sel.anchor.p.block || (h.p.cell.is_none() && app.ed.sel.anchor.p.cell.is_none()) {
                                app.ed.sel.head = h;
                            } else if app.ed.sel.anchor.p.cell.is_none() || h.p.cell.is_none() {
                                app.ed.sel.head = Pos { p: PIdx::top(h.p.block as usize), off: if h > app.ed.sel.anchor { usize::MAX / 4 } else { 0 }, ..h };
                                app.ed.fix_sel();
                            }
                        }
                    }
                }
                Drag::ImageResize { handle, start, orig, .. } => {
                    let d = p - start;
                    let (mut x, mut y, mut w, mut h) = orig;
                    let aspect = orig.3 / orig.2.max(1.0);
                    match handle {
                        0 => {
                            x += d.x;
                            w -= d.x;
                            h = w * aspect;
                            y = orig.1 + orig.3 - h;
                        }
                        1 => {
                            y += d.y;
                            h -= d.y;
                        }
                        2 => {
                            w += d.x;
                            h = w * aspect;
                            y = orig.1 + orig.3 - h;
                        }
                        3 => w += d.x,
                        4 => {
                            w += d.x;
                            h = w * aspect;
                        }
                        5 => h += d.y,
                        6 => {
                            x += d.x;
                            w -= d.x;
                            h = w * aspect;
                        }
                        _ => {
                            x += d.x;
                            w -= d.x;
                        }
                    }
                    let cur = Rect::from_min_size(pos2(x, y), vec2(w.max(8.0), h.max(8.0)));
                    app.ui.drag = Drag::ImageResize { handle, start, orig, cur };
                    ctx.request_repaint();
                }
                Drag::ImageMove { start, orig, cur } => {
                    let d = p - start;
                    if d.length() > 3.0 {
                        let r = Rect::from_min_size(pos2(orig.0 + d.x, orig.1 + d.y), cur.size());
                        app.ui.drag = Drag::ImageMove { start, orig, cur: r };
                        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                    }
                }
                Drag::ImageRotate { center, .. } => {
                    let v = p - center;
                    let mut deg = v.x.atan2(-v.y).to_degrees();
                    if mods.shift {
                        deg = (deg / 15.0).round() * 15.0;
                    }
                    let deg = (deg + 360.0) % 360.0;
                    app.ed.adjust_image(t, move |img| img.rotation = deg);
                }
                _ => {}
            }
        }
    }
    if released {
        match std::mem::take(&mut app.ui.drag) {
            Drag::Select => {
                if app.ed.paint_fmt.is_some() {
                    apply_paint_format(app, t);
                }
            }
            Drag::ImageResize { cur, .. } => {
                let s = app.view.scale;
                let (w, h) = (cur.width() / s, cur.height() / s);
                app.ed.update_image(t, move |img| {
                    img.width = w;
                    img.height = h;
                });
            }
            Drag::ImageMove { start, cur, orig } => {
                let moved = (cur.left() - orig.0, cur.top() - orig.1);
                if moved.0.abs() > 3.0 || moved.1.abs() > 3.0 {
                    let wrap = app.ed.selected_image_obj().map(|i| i.wrap).unwrap_or(Wrap::Inline);
                    let s = app.view.scale;
                    if app.ed.readonly() {
                        // Viewing mode: images stay put
                    } else if wrap == Wrap::Inline {
                        // move inline image to the drop position
                        if let (Some(ip), Some(drop)) = (app.ed.sel_image, pos.and_then(|p| hit_test(&app.ed, &app.view, p, hf)).and_then(|h| h.pos)) {
                            let frag = slice(app.ed.blocks(ip.story), ip, Pos { off: ip.off + 1, ..ip });
                            if drop.story == ip.story && !(drop.p == ip.p && (drop.off == ip.off || drop.off == ip.off + 1)) {
                                app.ed.begin(EditKind::Other, t);
                                if let Some(b) = app.ed.blocks_mut(ip.story) {
                                    if let Some(p) = para_in_mut(b, ip.p) {
                                        para_delete(p, ip.off, ip.off + 1);
                                    }
                                }
                                let drop = if drop.p == ip.p && drop.off > ip.off { Pos { off: drop.off - 1, ..drop } } else { drop };
                                if let Some(Block::Para(fp)) = frag.into_iter().next() {
                                    if let Some(b) = app.ed.blocks_mut(drop.story) {
                                        if let Some(p) = para_in_mut(b, drop.p) {
                                            para_insert_runs(p, drop.off, fp.runs);
                                        }
                                    }
                                }
                                app.ed.changed();
                                app.ed.sel_image = Some(drop);
                                app.ed.sel = Selection::caret(Pos { off: drop.off + 1, ..drop });
                            }
                        }
                    } else {
                        let (dx, dy) = (moved.0 / s, moved.1 / s);
                        app.ed.update_image(t, move |img| {
                            img.offset.0 += dx;
                            img.offset.1 += dy;
                        });
                    }
                }
                let _ = start;
            }
            Drag::ImageRotate { .. } => app.ed.break_coalesce(),
            _ => {}
        }
    }
    // right click
    if resp.secondary_clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let hit = hit_test(&app.ed, &app.view, p, hf);
            let mut spell = None;
            app.ui.ctx_grammar = None;
            if let Some(h) = &hit {
                if let Some(ip) = h.image {
                    app.ed.sel_image = Some(ip);
                    app.ed.sel = Selection::caret(Pos { off: ip.off + 1, ..ip });
                } else if let Some(pp) = h.pos {
                    let (s, e) = app.ed.sel.ordered();
                    if app.ed.sel.is_caret() || pp < s || pp > e {
                        app.ed.sel = Selection::caret(pp);
                        app.ed.sel_image = None;
                    }
                    let (s, g) = fix_at(app, &pp);
                    spell = s;
                    app.ui.ctx_grammar = g;
                }
            }
            app.ui.ctx_menu = Some((p, spell));
            app.ui.ctx_fix_only = false;
            app.ui.ctx_key = None;
            app.ui.popup_opened_frame = app.ui.frame;
        }
    }
}

/// The spelling or grammar issue under a position: a misspelled word (start,
/// end, word), else a grammar mark. Spelling wins when both apply.
fn fix_at(app: &mut App, pp: &Pos) -> (Option<(Pos, Pos, String)>, Option<(Pos, crate::ai::Mark)>) {
    let (a, b) = app.ed.word_at(pp);
    if a != b && app.settings.spell_underline {
        let w = range_text(app.ed.blocks(a.story), a, b);
        let w = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_string();
        if !w.is_empty() && app.spell.misspelled(&w) {
            return (Some((a, b, w)), None);
        }
    }
    (None, app.assist.mark_at(pp).cloned().map(|m| (*pp, m)))
}

/// Open the correction menu under the underlined word at `pp`, if there is
/// one. `keyboard` highlights the first fix so Enter takes it.
fn open_fix_menu(app: &mut App, pp: &Pos, keyboard: bool) -> bool {
    let (spell, grammar) = fix_at(app, pp);
    if spell.is_none() && grammar.is_none() {
        return false;
    }
    let start = spell.as_ref().map(|s| s.0).or(grammar.as_ref().map(|g| Pos { off: g.1.a, ..*pp })).unwrap_or(*pp);
    let at = render::pos_rect(&app.ed, &app.view, &start).map(|r| r.left_bottom() + vec2(0.0, 2.0));
    let Some(at) = at else { return false };
    app.ui.ctx_menu = Some((at, spell));
    app.ui.ctx_grammar = grammar;
    app.ui.ctx_fix_only = true;
    app.ui.ctx_key = keyboard.then_some(0);
    app.ui.popup_opened_frame = app.ui.frame;
    app.ui.drag = Drag::None;
    true
}

// ------------------------------------------------------------------ scrollbar

fn scrollbar(app: &mut App, ui: &mut Ui, rect: Rect, _left: f32) {
    let total = app.view.total.y;
    if total <= rect.height() {
        return;
    }
    let track = Rect::from_min_max(pos2(rect.right() - 12.0, rect.top()), rect.max);
    let frac = rect.height() / total;
    let th = (track.height() * frac).max(32.0);
    let ty = track.top() + (track.height() - th) * (app.ui.scroll_y / (total - rect.height()));
    let thumb = Rect::from_min_size(pos2(track.left() + 3.0, ty), vec2(7.0, th));
    let resp = ui.interact(track, Id::unique("vscroll"), Sense::click_and_drag());
    let col = if resp.dragged() { Color32::from_gray(120) } else if resp.hovered() { Color32::from_gray(150) } else { Color32::from_gray(190) };
    ui.painter().rect_filled(thumb, CornerRadius::same(4), col);
    if resp.dragged() {
        app.ui.scroll_y += resp.drag_delta().y / frac;
    } else if resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            app.ui.scroll_y += if p.y < thumb.top() { -rect.height() } else { rect.height() };
        }
    }
    // page indicator while dragging
    if resp.dragged() {
        let pi = app.view.tops.iter().rposition(|t| *t <= app.ui.scroll_y + rect.height() / 2.0).unwrap_or(0);
        let txt = format!("{} of {}", pi + 1, app.ed.layout.pages.len());
        let g = ui.painter().layout_no_wrap(txt, ui_font_medium(13.0), Color32::WHITE);
        let r = Rect::from_min_size(pos2(track.left() - g.size().x - 28.0, thumb.center().y - 14.0), g.size() + vec2(20.0, 12.0));
        ui.painter().rect_filled(r, 4.0, TOOLTIP_BG());
        ui.painter().galley(r.min + vec2(10.0, 6.0), g, Color32::WHITE);
    }
}

// ------------------------------------------------------------------ header/footer bar

fn hf_bar(app: &mut App, ui: &mut Ui, rect: Rect) {
    let (Story::Header { section, kind } | Story::Footer { section, kind }) = app.ed.sel.head.story else { return };
    let header = matches!(app.ed.sel.head.story, Story::Header { .. });
    let ctx = ui.ctx().clone();
    let t = now(&ctx);
    let li = app.ed.layout.line_of(&app.ed.sel.head, app.ed.page_hint);
    let Some(l) = li.map(|i| &app.ed.layout.lines[i]) else { return };
    let page = l.page;
    let Some(pg) = app.ed.layout.pages.get(page) else { return };
    let y_pt = if header { pg.header_bottom.max(pg.content_top - 6.0) } else { pg.footer_top.min(pg.content_bottom + 6.0) };
    let left = app.view.to_screen(page, 0.0, y_pt);
    let right = app.view.to_screen(page, pg.w, y_pt);
    let y = left.y;
    if y < rect.top() - 30.0 || y > rect.bottom() + 30.0 {
        return;
    }
    let painter = ui.painter_at(rect);
    // dashed separator
    let mut x = left.x;
    while x < right.x {
        painter.line_segment([pos2(x, y), pos2((x + 6.0).min(right.x), y)], Stroke::new(1.0, Color32::from_gray(150)));
        x += 10.0;
    }
    let label = if header { if kind == HfKind::First { "First page header" } else { "Header" } } else if kind == HfKind::First { "First page footer" } else { "Footer" };
    let by = if header { y + 6.0 } else { y - 34.0 };
    let br = Rect::from_min_size(pos2(left.x + 8.0, by), vec2(right.x - left.x - 16.0, 28.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(br).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut child;
    ui.spacing_mut().item_spacing = vec2(12.0, 0.0);
    let g = ui.painter().layout_no_wrap(label.to_string(), ui_font(12.0), TEXT2());
    let (lr, _) = ui.allocate_exact_size(g.size() + vec2(12.0, 6.0), Sense::hover());
    ui.painter().rect_filled(lr, 3.0, themed(Color32::from_gray(240), Color32::from_rgb(0x2E, 0x2E, 0x36)));
    ui.painter().galley(lr.min + vec2(6.0, 3.0), g, TEXT2());
    // `section` owns the header/footer being edited (it may be inherited through "Link to
    // previous"); the page's own section is the one these options belong to.
    let owner = section as usize;
    let si = pg.section.min(app.ed.tab().sections().len().saturating_sub(1));
    let ro = app.ed.readonly();
    let mut diff = app.ed.tab().sections().get(si).map(|s| s.1.different_first).unwrap_or(false);
    if checkbox(ui, &mut diff, "Different first page").changed() && !ro {
        app.ed.begin(EditKind::Other, t);
        app.ed.tab_mut().section_mut(si).different_first = diff;
        app.ed.changed();
    }
    if si > 0 {
        let s = app.ed.tab().sections()[si].1.clone();
        let mut linked = if header { s.header_linked } else { s.footer_linked };
        if checkbox(ui, &mut linked, "Link to previous").changed() && !ro {
            app.ed.begin(EditKind::Other, t);
            let sec = app.ed.tab_mut().section_mut(si);
            if header {
                sec.header_linked = linked;
            } else {
                sec.footer_linked = linked;
            }
            app.ed.changed();
        }
    }
    if ui.add(egui::Label::new(egui::RichText::new("Options").font(ui_font_medium(13.0)).color(ACCENT_DARK())).sense(Sense::click())).clicked() {
        app.run(&ctx, Action::HeaderFooterOptions);
    }
    if ui.add(egui::Label::new(egui::RichText::new(if header { "Remove header" } else { "Remove footer" }).font(ui_font_medium(13.0)).color(ACCENT_DARK())).sense(Sense::click())).clicked() && !ro {
        app.ed.begin(EditKind::Other, t);
        *app.ed.tab_mut().section_mut(owner).hf_mut(header, kind) = None;
        let first = first_para(&app.ed.tab().blocks).unwrap_or(PIdx::top(0));
        app.ed.sel = Selection::caret(Pos { story: Story::Body, p: first, off: 0 });
        app.ed.changed();
    }
    app.ui.canvas_overlays.push(ui.min_rect());
}

// ------------------------------------------------------------------ margin cards

struct Card {
    y: f32,
    kind: CardKind,
}

enum CardKind {
    New,
    Comment(u32),
    Revision(u32),
}

fn margin(app: &mut App, ui: &mut Ui, rect: Rect) {
    if !margin_cards(app) {
        return;
    }
    let ctx = ui.ctx().clone();
    let t = now(&ctx);
    let layout = app.ed.layout.clone();
    let Some(pg0) = layout.pages.first() else { return };
    let x = app.view.to_screen(0, pg0.w, 0.0).x + 24.0;
    let mut cards: Vec<Card> = Vec::new();
    if app.ui.new_comment.is_some() {
        if let Some(r) = render::pos_rect(&app.ed, &app.view, &app.ed.sel.start()) {
            cards.push(Card { y: r.top(), kind: CardKind::New });
        }
    }
    for c in app.ed.doc.comments.iter().filter(|c| !c.resolved) {
        if let Some(p) = app.ed.comment_anchor(c.id) {
            if let Some(r) = render::pos_rect(&app.ed, &app.view, &p) {
                cards.push(Card { y: r.top(), kind: CardKind::Comment(c.id) });
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    // collected once per frame: each card looks up its own revision in it
    let all_revs = app.ed.all_revisions();
    for (rv, _, p) in all_revs.iter().cloned() {
        if seen.insert(rv.id) {
            if let Some(r) = render::pos_rect(&app.ed, &app.view, &p) {
                cards.push(Card { y: r.top(), kind: CardKind::Revision(rv.id) });
            }
        }
    }
    cards.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal));
    // stack without overlap; active card is pinned to its anchor
    let heights: Vec<f32> = cards.iter().map(|c| card_height(app, c)).collect();
    let active_i = cards.iter().position(|c| match c.kind {
        CardKind::New => true,
        CardKind::Comment(id) => app.ed.active_comment == Some(id),
        _ => false,
    });
    let mut ys: Vec<f32> = cards.iter().map(|c| c.y).collect();
    if let Some(ai) = active_i {
        for i in (0..ai).rev() {
            ys[i] = ys[i].min(ys[i + 1] - heights[i] - 8.0);
        }
        for i in ai + 1..ys.len() {
            ys[i] = ys[i].max(ys[i - 1] + heights[i - 1] + 8.0);
        }
    } else {
        for i in 1..ys.len() {
            ys[i] = ys[i].max(ys[i - 1] + heights[i - 1] + 8.0);
        }
    }
    let clip = rect;
    for (i, c) in cards.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, ys[i]), vec2(CARD_W, heights[i]));
        if r.bottom() < clip.top() || r.top() > clip.bottom() {
            continue;
        }
        let active = Some(i) == active_i;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(clip);
        let painter = child.painter().clone();
        if active {
            shadow(&painter, r, 8.0);
        }
        painter.rect(r, 8.0, if active { SURFACE() } else { SURFACE_DIM() }, Stroke::new(1.0, if active { Color32::TRANSPARENT } else { LIGHT_DIVIDER() }), StrokeKind::Inside);
        let inner = r.shrink(12.0);
        let mut ci = child.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
        match c.kind {
            CardKind::New => new_comment_card(app, &mut ci, t),
            CardKind::Comment(id) => comment_card(app, &mut ci, id, active, t),
            CardKind::Revision(id) => revision_card(app, &mut ci, id, t, &all_revs),
        }
        let bg = ui.interact(r, Id::unique(("card", i)), Sense::click());
        if bg.clicked() {
            if let CardKind::Comment(id) = c.kind {
                app.ed.active_comment = Some(id);
            }
        }
    }
}

fn card_height(app: &App, c: &Card) -> f32 {
    match c.kind {
        CardKind::New => 132.0,
        CardKind::Comment(id) => {
            let Some(cm) = app.ed.doc.comment(id) else { return 60.0 };
            let lines = |s: &str| (s.chars().count() as f32 / 34.0).ceil().max(1.0) + s.matches('\n').count() as f32;
            let mut h = 64.0 + lines(&cm.text) * 18.0;
            for r in &cm.replies {
                h += 48.0 + lines(&r.text) * 18.0;
            }
            if app.ed.active_comment == Some(id) {
                h += 52.0;
            }
            h
        }
        CardKind::Revision(_) => 92.0,
    }
}

fn avatar(ui: &mut Ui, name: &str, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let hash = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let cols = [Color32::from_rgb(0x2E, 0x7D, 0x6B), Color32::from_rgb(0x5A, 0x4F, 0xE0), Color32::from_rgb(0xC2, 0x18, 0x5B), Color32::from_rgb(0xE6, 0x7C, 0x00), Color32::from_rgb(0x00, 0x79, 0x6B)];
    ui.painter().circle_filled(r.center(), size / 2.0, cols[(hash as usize) % cols.len()]);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, name.chars().next().unwrap_or('?').to_uppercase().to_string(), ui_font_medium(size * 0.5), Color32::WHITE);
}

fn new_comment_card(app: &mut App, ui: &mut Ui, t: f64) {
    let author = app.settings.author.clone();
    ui.horizontal(|ui| {
        avatar(ui, &author, 32.0);
        label_medium(ui, &author, 14.0, TEXT());
    });
    ui.add_space(8.0);
    let Some((mut text, _)) = app.ui.new_comment.clone() else { return };
    let resp = ui.add(egui::TextEdit::multiline(&mut text).hint_text(egui::RichText::new("Comment or add others with @").font(ui_font(14.0)).color(TEXT3())).desired_width(CARD_W - 24.0).desired_rows(1).font(ui_font(14.0)).id(Id::unique("new_comment")));
    if !resp.has_focus() && app.ui.frame < app.ui.popup_opened_frame + 3 {
        resp.request_focus();
    }
    if resp.gained_focus() {
        app.ui.popup_opened_frame = 0;
    }
    ui.add_space(8.0);
    let mut submit = false;
    let mut cancel = false;
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if pill_button(ui, "Comment", true, !text.trim().is_empty()).clicked() {
                submit = true;
            }
            if pill_button(ui, "Cancel", false, true).clicked() {
                cancel = true;
            }
        });
    });
    if ui.ctx().input(|i| i.key_pressed(Key::Enter) && i.modifiers.ctrl) && !text.trim().is_empty() {
        submit = true;
    }
    if submit {
        let id = app.ed.add_comment(text.trim().to_string(), t);
        app.ed.active_comment = id;
        app.ui.new_comment = None;
    } else if cancel {
        app.ui.new_comment = None;
        ui.ctx().memory_mut(|m| m.request_focus(app.canvas_id));
    } else {
        app.ui.new_comment = Some((text, None));
    }
}

fn comment_card(app: &mut App, ui: &mut Ui, id: u32, active: bool, t: f64) {
    let Some(c) = app.ed.doc.comment(id).cloned() else { return };
    let mut resolve = false;
    let mut delete = false;
    ui.horizontal(|ui| {
        avatar(ui, &c.author, 32.0);
        ui.vertical(|ui| {
            label_medium(ui, &c.author, 14.0, TEXT());
            label(ui, &nice_date(&c.date), 12.0, TEXT3());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_button(ui, "more_vert", "More options", false, !app.ed.readonly()).clicked() {
                app.ui.edit_comment = Some((id, c.text.clone()));
            }
            if icon_button(ui, "check", "Mark as resolved and hide discussion", false, !app.ed.readonly()).clicked() {
                resolve = true;
            }
        });
    });
    ui.add_space(4.0);
    if let Some((eid, mut txt)) = app.ui.edit_comment.clone().filter(|(e, _)| *e == id) {
        ui.add(egui::TextEdit::multiline(&mut txt).desired_width(CARD_W - 24.0).desired_rows(2).font(ui_font(14.0)));
        ui.horizontal(|ui| {
            if pill_button(ui, "Save", true, true).clicked() {
                app.ed.begin(EditKind::Other, t);
                if let Some(cm) = app.ed.doc.comment_mut(eid) {
                    cm.text = txt.clone();
                }
                app.ed.changed();
                app.ui.edit_comment = None;
            } else if pill_button(ui, "Delete", false, true).clicked() {
                delete = true;
                app.ui.edit_comment = None;
            } else if pill_button(ui, "Cancel", false, true).clicked() {
                app.ui.edit_comment = None;
            } else {
                app.ui.edit_comment = Some((eid, txt.clone()));
            }
        });
    } else {
        ui.add(egui::Label::new(egui::RichText::new(&c.text).font(ui_font(14.0)).color(TEXT())).wrap());
    }
    for r in &c.replies {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            avatar(ui, &r.author, 28.0);
            ui.vertical(|ui| {
                label_medium(ui, &r.author, 13.0, TEXT());
                label(ui, &nice_date(&r.date), 11.0, TEXT3());
            });
        });
        ui.add(egui::Label::new(egui::RichText::new(&r.text).font(ui_font(14.0)).color(TEXT())).wrap());
    }
    if active && !app.ed.readonly() {
        ui.add_space(8.0);
        let mut txt = app.ui.reply_text.get(&id).cloned().unwrap_or_default();
        let resp = ui.add(egui::TextEdit::singleline(&mut txt).hint_text(egui::RichText::new("Reply or add others with @").font(ui_font(14.0)).color(TEXT3())).desired_width(CARD_W - 24.0).font(ui_font(14.0)));
        if resp.lost_focus() && ui.ctx().input(|i| i.key_pressed(Key::Enter)) && !txt.trim().is_empty() {
            app.ed.begin(EditKind::Other, t);
            let author = app.settings.author.clone();
            if let Some(cm) = app.ed.doc.comment_mut(id) {
                cm.replies.push(CommentReply { author, date: crate::editor::iso_now(), text: txt.trim().to_string() });
            }
            app.ed.changed();
            txt.clear();
        }
        app.ui.reply_text.insert(id, txt);
    }
    if (resolve || delete) && app.ed.readonly() {
        return;
    }
    if resolve {
        app.ed.begin(EditKind::Other, t);
        if let Some(cm) = app.ed.doc.comment_mut(id) {
            cm.resolved = true;
        }
        app.ed.changed();
    }
    if delete {
        app.ed.delete_comment(id, t);
    }
}

fn revision_card(app: &mut App, ui: &mut Ui, id: u32, t: f64, revs: &[(Revision, String, Pos)]) {
    let items: Vec<_> = revs.iter().filter(|(r, _, _)| r.id == id).collect();
    let Some((rv, _, _)) = items.first() else { return };
    let rv = rv.clone();
    let text: String = items.iter().map(|x| x.1.clone()).collect::<Vec<_>>().join("");
    let mut accept = None;
    ui.horizontal(|ui| {
        avatar(ui, &rv.author, 32.0);
        ui.vertical(|ui| {
            label_medium(ui, &rv.author, 14.0, TEXT());
            label(ui, &nice_date(&rv.date), 12.0, TEXT3());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let ro = app.ed.mode == Mode::Viewing;
            if icon_button(ui, "close", "Reject suggestion", false, !ro).clicked() {
                accept = Some(false);
            }
            if icon_button(ui, "check", "Accept suggestion", false, !ro).clicked() {
                accept = Some(true);
            }
        });
    });
    ui.add_space(4.0);
    let verb = if rv.kind == RevKind::Insert { "Add:" } else { "Delete:" };
    let short: String = text.chars().take(60).collect();
    ui.horizontal_wrapped(|ui| {
        label_medium(ui, verb, 14.0, TEXT());
        ui.add(egui::Label::new(egui::RichText::new(format!("\u{201C}{}{}\u{201D}", short.replace(OBJ, "\u{25A1}"), if text.chars().count() > 60 { "\u{2026}" } else { "" })).font(ui_font(14.0)).color(SUGGEST)).wrap());
    });
    if let Some(a) = accept {
        app.ed.accept_revision(id, a, t);
    }
}

// ------------------------------------------------------------------ image toolbar

/// Docs' starter chips on an empty document: Templates · Meeting notes · Email draft · More.
fn empty_doc_chips(app: &mut App, ui: &mut Ui, clip: Rect) {
    if app.ed.readonly() || app.ed.sel.head.story != Story::Body {
        return;
    }
    let blocks = &app.ed.tab().blocks;
    let empty = blocks.len() == 1 && matches!(&blocks[0], Block::Para(p) if p.runs.iter().all(|r| r.text.is_empty()));
    if !empty {
        return;
    }
    let Some(first) = first_para(blocks) else { return };
    let Some(cr) = render::pos_rect(&app.ed, &app.view, &Pos { story: Story::Body, p: first, off: 0 }) else { return };
    let ctx = ui.ctx().clone();
    let items: [(&str, &str); 4] = [("Templates", "article"), ("Meeting notes", "description"), ("Email draft", "forward_to_inbox"), ("More", "post_add")];
    // Docs: 28pt pills, 20pt icon at +21, 14pt label at +40, 12pt tail, 10pt apart
    let font = ui_font(14.0);
    // Docs centres the row on the page, in the top margin above the first line
    if app.ed.layout.pages.is_empty() {
        return;
    }
    let pr = app.view.page_rect(&app.ed.layout, 0);
    let widths: Vec<f32> = items.iter().map(|(l, _)| ctx.fonts_mut(|f| f.layout_no_wrap(l.to_string(), font.clone(), TEXT2()).size().x) + 52.0).collect();
    let total = widths.iter().sum::<f32>() + 10.0 * (items.len() - 1) as f32;
    let mut x = (pr.center().x - total / 2.0).max(pr.left() + 8.0);
    let cy = cr.center().y;
    let painter = ui.painter().with_clip_rect(clip);
    for (k, (label, icon_name)) in items.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, cy - 14.0), vec2(widths[k], 28.0));
        if r.right() > pr.right().min(clip.right()) - 8.0 {
            break;
        }
        let resp = ui.interact(r, Id::unique(("empty_chip", k)), Sense::click());
        app.ui.canvas_overlays.push(r);
        painter.rect_filled(r, CornerRadius::same(14), if resp.hovered() { themed(Color32::from_rgb(0xE3, 0xE5, 0xE8), Color32::from_rgb(0x3A, 0x3A, 0x44)) } else { themed(Color32::from_rgb(0xF1, 0xF3, 0xF4), Color32::from_rgb(0x2E, 0x2E, 0x36)) });
        paint_icon(ui, pos2(r.left() + 21.0, cy), icon_name, 20.0, TEXT2());
        painter.text(pos2(r.left() + 40.0, cy), Align2::LEFT_CENTER, *label, font.clone(), TEXT2());
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            match k {
                0 => app.ui.dialog = Some(Dialog::Templates),
                1 | 2 => {
                    let i = crate::templates::BLOCKS.iter().position(|b| b.0 == *label).unwrap_or(0);
                    app.run(&ctx, Action::BuildingBlock(i as u8));
                }
                _ => app.ui.side = Some(Side::BuildingBlocks),
            }
            ctx.memory_mut(|m| m.request_focus(app.canvas_id));
        }
        x = r.right() + 10.0;
    }
}

const REACTIONS: [&str; 6] = ["\u{1F44D}", "\u{2764}\u{FE0F}", "\u{1F602}", "\u{1F389}", "\u{1F440}", "\u{2705}"];

/// Docs' floating actions beside a selection: add comment, emoji reaction, suggest edits.
fn selection_actions(app: &mut App, ui: &mut Ui, clip: Rect) {
    let react_id = Id::unique("reaction_picker");
    if app.ed.sel.is_caret() || app.ed.sel_image.is_some() || app.ui.new_comment.is_some() || app.ed.sel.head.story != Story::Body || app.ed.mode == Mode::Viewing || !matches!(app.ui.drag, Drag::None) {
        ui.ctx().data_mut(|d| d.remove::<bool>(react_id));
        return;
    }
    let ctx = ui.ctx().clone();
    let Some(pg) = app.ed.layout.pages.first() else { return };
    let Some(hr) = render::pos_rect(&app.ed, &app.view, &app.ed.sel.head) else { return };
    let page_right = app.view.to_screen(hr_page(app), pg.w, 0.0).x;
    let w = 40.0;
    // beside the page, unless comment cards own that column: then just inside the page edge
    let x = if !margin_cards(app) && page_right + 16.0 + w < clip.right() - 8.0 { page_right + 16.0 } else { page_right - w - 12.0 };
    let bar = Rect::from_min_size(pos2(x, (hr.top() - 4.0).clamp(clip.top() + 4.0, (clip.bottom() - 120.0).max(clip.top() + 4.0))), vec2(w, 112.0));
    if !clip.intersects(bar) {
        return;
    }
    app.ui.canvas_overlays.push(bar);
    shadow(ui.painter(), bar, 20.0);
    ui.painter().rect_filled(bar, CornerRadius::same(20), SURFACE());
    let mut react_open: bool = ctx.data(|d| d.get_temp(react_id)).unwrap_or(false);
    let btns: [(&str, &str); 3] = [("add_comment", "Add comment (Ctrl+Alt+M)"), ("add_reaction", "Add emoji reaction"), ("rate_review", "Suggest edits")];
    for (k, (icon_name, tip)) in btns.iter().enumerate() {
        let c = pos2(bar.center().x, bar.top() + 20.0 + k as f32 * 36.0);
        let r = Rect::from_center_size(c, vec2(34.0, 34.0));
        let resp = ui.interact(r, Id::unique(("sel_action", k)), Sense::click());
        if resp.hovered() || (k == 1 && react_open) {
            ui.painter().circle_filled(c, 17.0, ACCENT_SOFT());
        }
        paint_icon(ui, c, icon_name, 20.0, ACCENT_DARK());
        tooltip_gc(ui, &resp);
        tooltip(ui, &resp, tip);
        if resp.clicked() {
            match k {
                0 => app.run(&ctx, Action::InsertComment),
                1 => react_open = !react_open,
                _ => {
                    app.run(&ctx, Action::ModeSuggesting);
                    ctx.memory_mut(|m| m.request_focus(app.canvas_id));
                }
            }
        }
    }
    if react_open {
        let anchor = pos2(bar.left() - 8.0, bar.top() + 38.0);
        let pw = REACTIONS.len() as f32 * 36.0 + 12.0;
        let pos = pos2((anchor.x - pw).max(clip.left() + 4.0), anchor.y);
        let mut picked = None;
        let r = surface(&ctx, Id::unique("reaction_pop"), pos, pw, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.spacing_mut().item_spacing.x = 0.0;
                for e in REACTIONS {
                    let (r, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().circle_filled(r.center(), 17.0, HOVER());
                    }
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, e, ui_font(20.0), TEXT());
                    if resp.clicked() {
                        picked = Some(e);
                    }
                }
            });
        });
        app.ui.canvas_overlays.push(r);
        if let Some(e) = picked {
            app.ed.add_comment(e.to_string(), now(&ctx));
            react_open = false;
            app.toast(&ctx, "Reaction added");
        } else if ctx.input(|i| i.pointer.any_pressed()) && !ctx.pointer_interact_pos().map(|p| r.contains(p) || bar.contains(p)).unwrap_or(false) {
            react_open = false;
        }
    }
    ctx.data_mut(|d| d.insert_temp(react_id, react_open));
}

fn hr_page(app: &App) -> usize {
    app.ed.layout.para_lines.get(&(app.ed.sel.head.story, app.ed.sel.head.p)).and_then(|v| v.first()).map(|&i| app.ed.layout.lines[i].page).unwrap_or(0)
}

fn image_toolbar(app: &mut App, ui: &mut Ui, clip: Rect) {
    let Some(ip) = app.ed.sel_image else { return };
    if !matches!(app.ui.drag, Drag::None) {
        return;
    }
    let Some((pg, x, y, w, h)) = image_rect(&app.ed, &ip) else { return };
    let Some(img) = app.ed.selected_image_obj() else { return };
    let ctx = ui.ctx().clone();
    let t = now(&ctx);
    let r = Rect::from_min_size(app.view.to_screen(pg, x, y), vec2(w, h) * app.view.scale);
    let bar_w = 336.0;
    let mut pos = pos2(r.left(), r.bottom() + 8.0);
    if pos.y + 40.0 > clip.bottom() {
        pos.y = r.top() - 48.0;
    }
    pos.x = clampf(pos.x, clip.left() + 8.0, clip.right() - bar_w - 8.0);
    if pos.y < clip.top() || pos.y > clip.bottom() {
        return;
    }
    let br = Rect::from_min_size(pos, vec2(bar_w, 40.0));
    app.ui.canvas_overlays.push(br);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(br).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let painter = child.painter().clone();
    shadow(&painter, br, 6.0);
    painter.rect_filled(br, 6.0, SURFACE());
    let ui = &mut child;
    ui.add_space(6.0);
    ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
    let ro = app.ed.readonly();
    for (wrap, ic, tip) in [
        (Wrap::Inline, "format_image_left", "In line"),
        (Wrap::WrapText, "wrap_text", "Wrap text"),
        (Wrap::BreakText, "vertical_align_center", "Break text"),
        (Wrap::Behind, "flip_to_back", "Behind text"),
        (Wrap::InFront, "flip_to_front", "In front of text"),
    ] {
        if icon_button_sized(ui, ic, tip, img.wrap == wrap, !ro, vec2(34.0, 32.0), 20.0).clicked() {
            app.ed.update_image(t, move |i| {
                i.wrap = wrap;
                if wrap == Wrap::Inline {
                    i.offset = (0.0, 0.0);
                }
            });
        }
    }
    toolbar_sep(ui);
    let edit_tip = match &img.source {
        ImageSource::Chart(_) => "Edit chart",
        ImageSource::Drawing(_) => "Edit drawing",
        ImageSource::Raster => "Edit image",
    };
    if icon_button_sized(ui, "edit", edit_tip, false, !ro, vec2(34.0, 32.0), 20.0).clicked() {
        match &img.source {
            ImageSource::Chart(spec) => {
                app.ui.dialog = Some(Dialog::Chart { spec: Box::new(spec.clone()), at: Some(ip), tab: 0, rev: 1 });
            }
            ImageSource::Drawing(d) => {
                app.ui.dialog = Some(Dialog::Drawing(Box::new(crate::ui_drawing::DrawState::new(Some(d.clone()), Some(ip)))));
            }
            ImageSource::Raster => app.ui.side = Some(Side::ImageOptions),
        }
    }
    if icon_button_sized(ui, "tune", "Image options", false, !ro, vec2(34.0, 32.0), 20.0).clicked() {
        app.ui.side = Some(Side::ImageOptions);
    }
    if icon_button_sized(ui, "delete", "Delete", false, !ro, vec2(34.0, 32.0), 20.0).clicked() {
        app.delete_image(t);
    }
}

// ------------------------------------------------------------------ links

fn link_card(app: &mut App, ui: &mut Ui) {
    if app.ui.link_edit.is_some() || !app.ed.sel.is_caret() {
        return;
    }
    let Some((url, _, _)) = app.ed.caret_link() else { return };
    let Some(cr) = render::caret_rect(&app.ed, &app.view) else { return };
    let ctx = ui.ctx().clone();
    let w = 340.0;
    let pos = cr.left_bottom() + vec2(-20.0, 8.0);
    let mut action = 0;
    surface(&ctx, Id::unique("link_card"), pos, w, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            paint_icon(ui, ui.cursor().min + vec2(10.0, 14.0), "public", 18.0, TEXT2());
            ui.add_space(26.0);
            let short: String = url.chars().take(36).collect();
            let resp = ui.add(egui::Label::new(egui::RichText::new(short).font(ui_font(14.0)).color(LINK()).underline()).sense(Sense::click()));
            if resp.clicked() {
                action = 1;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.0);
                if icon_button(ui, "link_off", "Remove link", false, !app.ed.readonly()).clicked() {
                    action = 3;
                }
                if icon_button(ui, "edit", "Edit link", false, !app.ed.readonly()).clicked() {
                    action = 2;
                }
                if icon_button(ui, "content_copy", "Copy link", false, true).clicked() {
                    action = 4;
                }
            });
        });
    });
    match action {
        1 => app.follow_link(&ctx, &url),
        2 => app.open_link_editor(&ctx),
        3 => app.run(&ctx, Action::RemoveLink),
        4 => {
            ctx.copy_text(url);
            app.toast(&ctx, "Link copied to clipboard");
        }
        _ => {}
    }
}

fn link_editor(app: &mut App, ui: &mut Ui) {
    let Some(mut le) = app.ui.link_edit.clone() else { return };
    let ctx = ui.ctx().clone();
    let w = 400.0;
    let mut apply = false;
    let mut cancel = false;
    let r = surface(&ctx, Id::unique("link_edit"), le.anchor + vec2(-20.0, 8.0), w, |ui| {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    paint_icon(ui, ui.cursor().min + vec2(10.0, 18.0), "text_fields", 18.0, TEXT2());
                    ui.add_space(28.0);
                    text_field(ui, &mut le.text, w - 80.0, "Text");
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    paint_icon(ui, ui.cursor().min + vec2(10.0, 18.0), "link", 18.0, TEXT2());
                    ui.add_space(28.0);
                    let resp = text_field(ui, &mut le.url, w - 80.0, "Search or paste a link");
                    if le.focus {
                        resp.request_focus();
                        le.focus = false;
                    }
                    if resp.lost_focus() && ui.ctx().input(|i| i.key_pressed(Key::Enter)) {
                        apply = true;
                    }
                });
                // bookmarks and headings in this document
                let q = le.url.to_lowercase();
                let heads = app.ed.outline();
                let marks = app.ed.bookmarks();
                if !heads.is_empty() || !marks.is_empty() {
                    ui.add_space(6.0);
                    label_medium(ui, "Headings and bookmarks", 12.0, TEXT3());
                    let mut shown = 0;
                    for (id, _, text, _) in heads.iter() {
                        if shown >= 5 || (!q.is_empty() && !text.to_lowercase().contains(&q)) {
                            continue;
                        }
                        shown += 1;
                        if row(ui, w - 40.0, RowOpts { icon: Some("title"), label: text.trim(), shortcut: "", checked: None, enabled: true, submenu: false, highlight: false }).clicked() {
                            le.url = format!("#heading={id}");
                            if le.text.is_empty() {
                                le.text = text.trim().to_string();
                            }
                            apply = true;
                        }
                    }
                    for (name, text) in marks.iter().take(3) {
                        if row(ui, w - 40.0, RowOpts { icon: Some("bookmark"), label: if text.is_empty() { name } else { text }, shortcut: "", checked: None, enabled: true, submenu: false, highlight: false }).clicked() {
                            le.url = format!("#bookmark={name}");
                            apply = true;
                        }
                    }
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(16.0);
                if pill_button(ui, "Apply", true, !le.url.trim().is_empty()).clicked() {
                    apply = true;
                }
                if pill_button(ui, "Cancel", false, true).clicked() {
                    cancel = true;
                }
            });
        });
        ui.add_space(4.0);
    });
    if apply {
        app.ui.link_edit = None;
        app.apply_link(&ctx, le);
        ctx.memory_mut(|m| m.request_focus(app.canvas_id));
    } else if cancel || ctx.input(|i| i.key_pressed(Key::Escape)) {
        app.ui.link_edit = None;
        ctx.memory_mut(|m| m.request_focus(app.canvas_id));
    } else if ui_popup::pressed_outside(&ctx, &[r], Rect::NOTHING) && !le.focus {
        app.ui.link_edit = None;
    } else {
        app.ui.link_edit = Some(le);
    }
}

// ------------------------------------------------------------------ find bar

fn find_bar(app: &mut App, ui: &mut Ui, rect: Rect) {
    if !app.ed.show_find {
        return;
    }
    let ctx = ui.ctx().clone();
    let w = 380.0;
    let r = Rect::from_min_size(pos2(rect.right() - w - 28.0, rect.top() + 12.0), vec2(w, 48.0));
    app.ui.canvas_overlays.push(r);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 6.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    shadow(child.painter(), r, 8.0);
    child.painter().rect_filled(r, 8.0, SURFACE());
    let ui = &mut child;
    let id = Id::unique("find_box");
    let before = app.ed.find.query.clone();
    let resp = ui.add_sized(vec2(190.0, 30.0), egui::TextEdit::singleline(&mut app.ed.find.query).id(id).hint_text(egui::RichText::new("Find in document").font(ui_font(14.0)).color(TEXT3())).font(ui_font(14.0)).frame(egui::Frame::NONE));
    if app.ed.find.query != before {
        app.ed.run_find();
        if !app.ed.find.matches.is_empty() {
            app.ed.find_step(0);
        }
    }
    let n = app.ed.find.matches.len();
    let txt = if n == 0 { "0 of 0".to_string() } else { format!("{} of {}", app.ed.find.current + 1, n) };
    label(ui, &txt, 13.0, TEXT3());
    if (resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter))) || icon_button(ui, "keyboard_arrow_down", "Next", false, n > 0).clicked() {
        let back = ctx.input(|i| i.modifiers.shift);
        app.ed.find_step(if back { -1 } else { 1 });
        app.ed.want_scroll = true;
        resp.request_focus();
    }
    if icon_button(ui, "keyboard_arrow_up", "Previous", false, n > 0).clicked() {
        app.ed.find_step(-1);
        app.ed.want_scroll = true;
    }
    if icon_button(ui, "more_vert", "Find and replace (Ctrl+H)", false, true).clicked() {
        app.ed.show_find = false;
        app.ui.dialog = Some(Dialog::FindReplace);
    }
    if icon_button(ui, "close", "Close", false, true).clicked() || (resp.has_focus() && ctx.input(|i| i.key_pressed(Key::Escape))) {
        app.ed.show_find = false;
        app.ed.find.matches.clear();
        ctx.memory_mut(|m| m.request_focus(app.canvas_id));
    }
}

// ------------------------------------------------------------------ word count box

fn word_count_box(app: &mut App, ui: &mut Ui, rect: Rect) {
    let (w, c, _) = app.ed.word_count(!app.ed.sel.is_caret());
    let (tw, _, _) = app.ed.word_count(false);
    let text = if app.ed.sel.is_caret() { format!("{tw} words") } else { format!("{w} of {tw} words") };
    let _ = c;
    let g = ui.painter().layout_no_wrap(text, ui_font_medium(13.0), TEXT());
    let r = Rect::from_min_size(pos2(rect.left() + 24.0, rect.bottom() - 52.0), g.size() + vec2(40.0, 20.0));
    let resp = ui.interact(r, Id::unique("wc_box"), Sense::click());
    app.ui.canvas_overlays.push(r);
    shadow(ui.painter(), r, 6.0);
    ui.painter().rect_filled(r, 6.0, SURFACE());
    ui.painter().galley(r.min + vec2(14.0, 10.0), g, TEXT());
    paint_icon(ui, pos2(r.right() - 14.0, r.center().y), "arrow_drop_down", 18.0, TEXT2());
    if resp.clicked() {
        app.ui.dialog = Some(Dialog::WordCount);
    }
}

// ------------------------------------------------------------------ context menu

fn context_menu(app: &mut App, ctx: &egui::Context) {
    let Some((pos, spell)) = app.ui.ctx_menu.clone() else { return };
    let grammar = app.ui.ctx_grammar.clone();
    let mut grammar_fix = false;
    let mut grammar_ignore = false;
    let w = 300.0;
    let mut picked: Option<Action> = None;
    let mut replace: Option<String> = None;
    let mut add_word = false;
    let mut ignore = false;
    let t = now(ctx);
    let in_table = app.ed.cur_cell().is_some();
    let on_image = app.ed.sel_image.is_some();
    let link = app.ed.caret_link();
    let has_sel = !app.ed.sel.is_caret() || on_image;
    let fix_only = app.ui.ctx_fix_only;
    // keyboard: Up/Down walk the fix rows, Enter takes one
    // spelling suggestions in the model's order (it takes a moment: the menu waits
    // for it rather than jump around), else the dictionary's
    let sugg: Vec<String> = match &spell {
        Some((a, b, word)) => {
            crate::ai::ask_sorted(app, *a, *b, word, t);
            match crate::ai::sorted_for(app, *a, word, t) {
                Ok(Some(l)) if !l.is_empty() => l.into_iter().take(5).collect(),
                Ok(_) => app.spell.suggest(word).into_iter().take(5).collect(),
                Err(()) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(30));
                    return;
                }
            }
        }
        None => Vec::new(),
    };
    let n_fix = spell.as_ref().map(|_| sugg.len() + 2).unwrap_or(0) + grammar.as_ref().map(|_| 2).unwrap_or(0);
    // (not on the frame it opened: the Alt+Down that opened it is still queued)
    let fresh = app.ui.frame <= app.ui.popup_opened_frame;
    let (up, down, enter) = if fresh { (false, false, false) } else { ctx.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
            i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) || i.consume_key(egui::Modifiers::ALT, Key::ArrowDown),
            i.consume_key(egui::Modifiers::NONE, Key::Enter),
        )
    }) };
    if n_fix > 0 && (up || down) {
        app.ui.ctx_key = Some(match (app.ui.ctx_key, down) {
            (None, true) => 0,
            (None, false) => n_fix - 1,
            (Some(k), true) => (k + 1) % n_fix,
            (Some(k), false) => (k + n_fix - 1) % n_fix,
        });
    }
    let key_sel = app.ui.ctx_key.filter(|k| *k < n_fix);
    let mut k = 0usize;
    let mut fix_row = |ui: &mut Ui, icon: Option<&'static str>, label: &str| -> bool {
        let hl = key_sel == Some(k);
        k += 1;
        let resp = row(ui, w, RowOpts { icon, label, shortcut: "", checked: None, enabled: true, submenu: false, highlight: hl });
        resp.clicked() || (hl && enter)
    };
    let r = surface(ctx, Id::unique("ctx_menu"), pos, w, |ui| {
        let mut item = |ui: &mut Ui, a: Action, label: Option<&str>| {
            let l = label.map(|s| s.to_string()).unwrap_or_else(|| a.label());
            let resp = row(ui, w, RowOpts { icon: a.icon(), label: &l, shortcut: a.shortcut(), checked: None, enabled: app.enabled(&a), submenu: false, highlight: false });
            if resp.clicked() {
                picked = Some(a);
            }
        };
        if spell.is_some() {
            if sugg.is_empty() {
                ui_popup::header(ui, w, "No spelling suggestions");
            }
            for s in &sugg {
                if fix_row(ui, None, s) {
                    replace = Some(s.clone());
                }
            }
            if fix_row(ui, Some("library_add"), "Add to dictionary") {
                add_word = true;
            }
            if fix_row(ui, Some("block"), "Ignore") {
                ignore = true;
            }
            if !fix_only {
                ui_popup::sep(ui, w);
            }
        }
        if let Some((_, m)) = &grammar {
            ui_popup::header(ui, w, "Grammar suggestion");
            if fix_row(ui, Some("spellcheck"), &m.with) {
                grammar_fix = true;
            }
            if fix_row(ui, Some("block"), "Ignore") {
                grammar_ignore = true;
            }
            if !fix_only {
                ui_popup::sep(ui, w);
            }
        }
        if fix_only {
            return;
        }
        item(ui, Action::Cut, None);
        item(ui, Action::Copy, None);
        item(ui, Action::Paste, None);
        item(ui, Action::PastePlain, None);
        if has_sel {
            item(ui, Action::Delete, None);
        }
        ui_popup::sep(ui, w);
        if on_image {
            item(ui, Action::ImageOptions, None);
            item(ui, Action::AltText, None);
            item(ui, Action::ReplaceImage, None);
            item(ui, Action::ResetImage, None);
            ui_popup::sep(ui, w);
        }
        if in_table {
            for a in [Action::RowAbove, Action::RowBelow, Action::ColLeft, Action::ColRight] {
                item(ui, a, None);
            }
            ui_popup::sep(ui, w);
            for a in [Action::DeleteRow, Action::DeleteCol, Action::DeleteTable] {
                item(ui, a, None);
            }
            ui_popup::sep(ui, w);
            for a in [Action::DistributeRows, Action::DistributeCols, Action::MergeCells, Action::UnmergeCells, Action::SortAsc, Action::SortDesc] {
                item(ui, a, None);
            }
            item(ui, Action::TableProperties, None);
            ui_popup::sep(ui, w);
        }
        item(ui, Action::InsertComment, None);
        if link.is_some() {
            item(ui, Action::OpenLink, None);
            item(ui, Action::InsertLink, Some("Edit link"));
            item(ui, Action::RemoveLink, None);
        } else {
            item(ui, Action::InsertLink, None);
        }
        if app.ed.cur_para().map(|p| p.style.heading_level().is_some()).unwrap_or(false) {
            item(ui, Action::CopyHeadingLink, None);
        }
        if app.ed.mode == Mode::Editing && !app.ed.all_revisions().is_empty() {
            item(ui, Action::ReviewSuggestions, None);
        }
        ui_popup::sep(ui, w);
        item(ui, Action::ClearFormatting, None);
    });
    if let Some(a) = picked {
        app.ui.ctx_menu = None;
        app.run(ctx, a);
        ctx.memory_mut(|m| m.request_focus(app.canvas_id));
        return;
    }
    if let (Some(s), Some((a, b, _))) = (replace, spell.clone()) {
        app.ed.sel = Selection { anchor: a, head: b };
        let prefs = crate::editor::Prefs::default();
        app.ed.type_text(&s, t, &prefs);
        app.ui.ctx_menu = None;
        ctx.memory_mut(|mm| mm.request_focus(app.canvas_id));
        return;
    }
    if let Some((at, m)) = grammar.filter(|_| grammar_fix || grammar_ignore) {
        if grammar_fix {
            crate::ai::apply_mark(app, at, &m, t);
        } else {
            app.assist.ignored.insert(m.sentence.clone());
        }
        app.ui.ctx_menu = None;
        app.ui.ctx_grammar = None;
        ctx.memory_mut(|mm| mm.request_focus(app.canvas_id));
        return;
    }
    if add_word || ignore {
        if let Some((_, _, w)) = spell {
            if add_word {
                app.spell.add_word(&w);
                app.settings.personal_dict.push(w.to_lowercase());
                app.settings.save();
            } else {
                app.spell.ignore(&w);
            }
        }
        app.ui.ctx_menu = None;
        ctx.memory_mut(|mm| mm.request_focus(app.canvas_id));
        return;
    }
    if app.ui.frame > app.ui.popup_opened_frame && (ui_popup::pressed_outside(ctx, &[r], Rect::NOTHING) || ctx.input(|i| i.key_pressed(Key::Escape))) {
        app.ui.ctx_menu = None;
        ctx.memory_mut(|mm| mm.request_focus(app.canvas_id));
    }
}
