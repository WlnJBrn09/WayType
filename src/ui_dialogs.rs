//! Modal dialogs and the emoji / symbol pickers.

use egui::{pos2, vec2, Align2, Color32, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};

use crate::app::{now, parse_in, App, ColorTarget, Dialog, Screen};
use crate::editor::EditKind;
use crate::model::*;
use crate::theme::*;

/// Show a centred modal. Returns (inner, close requested).
fn modal<R>(ctx: &egui::Context, id: &str, title: &str, width: f32, body: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique(("dim", id))).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(90));
    });
    let aid = Id::unique(("modal", id));
    let prev = ctx.memory(|m| m.area_rect(aid));
    let size = prev.map(|r| r.size()).unwrap_or(vec2(width, 200.0));
    let pos = pos2((screen.center().x - size.x / 2.0).max(8.0), (screen.center().y - size.y / 2.0).max(8.0));
    let mut close = false;
    let mut out = None;
    let shown = egui::Area::new(aid).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
        // the area lays out within last frame's size: let the dialog grow (Preferences
        // switching to a taller tab, a list getting longer) instead of clipping it there
        ui.set_max_height(screen.height());
        if let Some(r) = prev {
            shadow(ui.painter(), r, 8.0);
        }
        // small / tiled windows: the dialog shrinks to the window and its body scrolls
        let fit_w = width.min(screen.width() - 16.0).max(200.0);
        let (mx, my) = if fit_w < width { (14i8, 14i8) } else { (24, 20) };
        egui::Frame::NONE.fill(SURFACE()).corner_radius(8).inner_margin(egui::Margin { left: mx, right: mx, top: my, bottom: my }).show(ui, |ui| {
            ui.set_width(fit_w - 2.0 * mx as f32);
            ui.horizontal(|ui| {
                label(ui, title, 22.0, TEXT());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, "close", "Close", false, true).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(14.0);
            let max_h = (screen.height() - 16.0 - 2.0 * my as f32 - 50.0).max(80.0);
            egui::ScrollArea::both().id_salt(("modal_body", id)).max_height(max_h).max_width(fit_w - 2.0 * mx as f32).auto_shrink([true, true]).show(ui, |ui| {
                ui.set_min_width(fit_w - 2.0 * mx as f32);
                ui.set_max_width(fit_w - 2.0 * mx as f32);
                out = Some(body(ui));
            });
        });
    });
    // size changed (window resized, content grew): lay out once more so the centring and the
    // body's scroll extent settle instead of showing last frame's geometry
    if prev.map(|r| (r.size() - shown.response.rect.size()).length() > 0.5).unwrap_or(true) {
        ctx.request_repaint();
    }
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        close = true;
    }
    (out.unwrap(), close)
}

/// Right-aligned footer buttons. Returns index of the clicked button (primary is last).
fn footer(ui: &mut Ui, buttons: &[(&str, bool)]) -> Option<usize> {
    let mut clicked = None;
    ui.add_space(18.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (i, (l, primary)) in buttons.iter().enumerate().rev() {
                if pill_button(ui, l, *primary, true).clicked() {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked
}

fn field(ui: &mut Ui, text: &str, v: &mut String, w: f32) -> egui::Response {
    ui.vertical(|ui| {
        label(ui, text, 12.0, TEXT3());
        text_field(ui, v, w, "")
    })
    .inner
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(d) = app.ui.dialog.clone() else { return };
    let t = now(ctx);
    let mut keep: Option<Dialog> = Some(d.clone());
    let disc = std::mem::discriminant(&d);
    match d {
        Dialog::PageSetup { mut pageless, mut apply, mut landscape, mut size, mut color, mut m } => {
            let (res, close) = modal(ctx, "page_setup", "Page setup", 560.0, |ui| {
                ui.horizontal(|ui| {
                    for (i, l) in ["Pages", "Pageless"].iter().enumerate() {
                        let sel = (i == 1) == pageless;
                        let (r, resp) = ui.allocate_exact_size(vec2(120.0, 36.0), Sense::click());
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, *l, ui_font_medium(14.0), if sel { ACCENT_DARK() } else { TEXT2() });
                        if sel {
                            ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + 20.0, r.bottom() - 3.0), pos2(r.right() - 20.0, r.bottom())), 2.0, ACCENT());
                        }
                        if resp.clicked() {
                            pageless = i == 1;
                        }
                    }
                });
                ui.add_space(14.0);
                if pageless {
                    ui.add(egui::Label::new(egui::RichText::new("Pageless removes page breaks. Images and tables can be wider, and headers, footers, page numbers and watermarks are hidden.").font(ui_font(14.0)).color(TEXT2())).wrap());
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        label(ui, "Background color", 14.0, TEXT2());
                        color_swatch(app, ui, &mut color, ColorTarget::PageColor);
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            label_medium(ui, "Apply to", 13.0, TEXT());
                            let names: Vec<String> = ["Whole document", "This section", "This point forward"].iter().map(|s| s.to_string()).collect();
                            if let Some(i) = select(ui, Id::unique("ps_apply"), &names[apply], &names, 230.0) {
                                apply = i;
                            }
                            ui.add_space(12.0);
                            label_medium(ui, "Orientation", 13.0, TEXT());
                            if radio(ui, !landscape, "Portrait").clicked() {
                                landscape = false;
                            }
                            if radio(ui, landscape, "Landscape").clicked() {
                                landscape = true;
                            }
                            ui.add_space(12.0);
                            label_medium(ui, "Paper size", 13.0, TEXT());
                            let names: Vec<String> = PAPER_SIZES.iter().map(|(n, w, h)| format!("{n} ({} x {})", crate::app::fmt_in(*w), crate::app::fmt_in(*h))).collect();
                            if let Some(i) = select(ui, Id::unique("ps_size"), &names[size], &names, 230.0) {
                                size = i;
                            }
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                label_medium(ui, "Page color", 13.0, TEXT());
                                color_swatch(app, ui, &mut color, ColorTarget::PageColor);
                            });
                        });
                        ui.add_space(30.0);
                        ui.vertical(|ui| {
                            label_medium(ui, "Margins (inches)", 13.0, TEXT());
                            for (i, n) in ["Top", "Bottom", "Left", "Right"].iter().enumerate() {
                                field(ui, n, &mut m[i], 120.0);
                            }
                        });
                    });
                }
                footer(ui, &[("Set as default", false), ("Cancel", false), ("OK", true)])
            });
            if close || res == Some(1) {
                keep = None;
            } else if res == Some(0) || res == Some(2) {
                let ed = &mut app.ed;
                ed.begin(EditKind::Other, t);
                ed.doc.pageless = pageless;
                ed.doc.page_color = color;
                let (pw, ph) = (PAPER_SIZES[size].1, PAPER_SIZES[size].2);
                let margins: Vec<Option<f32>> = m.iter().map(|s| parse_in(s)).collect();
                let cur = ed.current_section();
                let count = ed.tab().section_count();
                let targets: Vec<usize> = match apply {
                    1 => vec![cur],
                    2 => (cur..count).collect(),
                    _ => (0..count).collect(),
                };
                for si in targets {
                    let s = ed.tab_mut().section_mut(si);
                    s.size = PageSize { w: pw, h: ph };
                    s.landscape = landscape;
                    if let Some(v) = margins[0] {
                        s.margins.top = clampf(v, 0.0, ph / 2.0 - 36.0);
                    }
                    if let Some(v) = margins[1] {
                        s.margins.bottom = clampf(v, 0.0, ph / 2.0 - 36.0);
                    }
                    if let Some(v) = margins[2] {
                        s.margins.left = clampf(v, 0.0, pw / 2.0 - 36.0);
                    }
                    if let Some(v) = margins[3] {
                        s.margins.right = clampf(v, 0.0, pw / 2.0 - 36.0);
                    }
                }
                ed.changed();
                if res == Some(0) {
                    let si = app.ed.current_section();
                    let mut sec = app.ed.tab().sections()[si].1.clone();
                    sec.header = None;
                    sec.footer = None;
                    sec.header_first = None;
                    sec.footer_first = None;
                    app.settings.default_section = Some(sec);
                    app.settings.default_pageless = Some(pageless);
                    app.settings.save();
                    app.toast(ctx, "Page setup saved as default for new documents");
                }
                keep = None;
            } else {
                keep = Some(Dialog::PageSetup { pageless, apply, landscape, size, color, m });
            }
        }
        Dialog::PageNumbers { mut header, mut first, mut start, mut cont } => {
            let (res, close) = modal(ctx, "page_numbers", "Page numbers", 400.0, |ui| {
                label_medium(ui, "Position", 13.0, TEXT());
                if radio(ui, header, "Header").clicked() {
                    header = true;
                }
                if radio(ui, !header, "Footer").clicked() {
                    header = false;
                }
                checkbox(ui, &mut first, "Show on first page");
                ui.add_space(10.0);
                label_medium(ui, "Numbering", 13.0, TEXT());
                if radio(ui, cont, "Continue from previous section").clicked() {
                    cont = true;
                }
                ui.horizontal(|ui| {
                    if radio(ui, !cont, "Start at").clicked() {
                        cont = false;
                    }
                    text_field(ui, &mut start, 70.0, "1");
                });
                footer(ui, &[("Cancel", false), ("Apply", true)])
            });
            if close || res == Some(0) {
                keep = None;
            } else if res == Some(1) {
                app.insert_page_numbers(header, !first, Some(if cont { None } else { start.trim().parse().ok() }), t);
                keep = None;
            } else {
                keep = Some(Dialog::PageNumbers { header, first, start, cont });
            }
        }
        Dialog::HfFormat { mut header, footer: mut fo, mut diff_first } => {
            let (res, close) = modal(ctx, "hf_format", "Headers & footers", 420.0, |ui| {
                label_medium(ui, "Margins (inches)", 13.0, TEXT());
                ui.horizontal(|ui| {
                    field(ui, "Header", &mut header, 150.0);
                    field(ui, "Footer", &mut fo, 150.0);
                });
                ui.add_space(10.0);
                label_medium(ui, "Layout", 13.0, TEXT());
                checkbox(ui, &mut diff_first, "Different first page");
                footer(ui, &[("Cancel", false), ("Apply", true)])
            });
            if close || res == Some(0) {
                keep = None;
            } else if res == Some(1) {
                let si = app.ed.current_section();
                app.ed.begin(EditKind::Other, t);
                let s = app.ed.tab_mut().section_mut(si);
                if let Some(v) = parse_in(&header) {
                    s.header_margin = v.max(0.0);
                }
                if let Some(v) = parse_in(&fo) {
                    s.footer_margin = v.max(0.0);
                }
                s.different_first = diff_first;
                app.ed.changed();
                keep = None;
            } else {
                keep = Some(Dialog::HfFormat { header, footer: fo, diff_first });
            }
        }
        Dialog::CustomColor { target, mut hex, mut h, mut s, mut v } => {
            let (res, close) = modal(ctx, "custom_color", "Custom color", 360.0, |ui| {
                // saturation/value square
                let (sq, resp) = ui.allocate_exact_size(vec2(312.0, 180.0), Sense::click_and_drag());
                let hue = crate::ui_chrome::hsv_to_rgb(h, 1.0, 1.0);
                let mut mesh = egui::Mesh::default();
                let i0 = mesh.vertices.len() as u32;
                mesh.colored_vertex(sq.left_top(), Color32::WHITE);
                mesh.colored_vertex(sq.right_top(), to_c32(hue));
                mesh.colored_vertex(sq.right_bottom(), Color32::BLACK);
                mesh.colored_vertex(sq.left_bottom(), Color32::BLACK);
                mesh.add_triangle(i0, i0 + 1, i0 + 2);
                mesh.add_triangle(i0, i0 + 2, i0 + 3);
                ui.painter().add(egui::Shape::mesh(mesh));
                let mp = pos2(sq.left() + s * sq.width(), sq.top() + (1.0 - v) * sq.height());
                ui.painter().circle_stroke(mp, 7.0, Stroke::new(2.0, Color32::WHITE));
                if let Some(pp) = resp.interact_pointer_pos() {
                    if resp.dragged() || resp.clicked() {
                        s = ((pp.x - sq.left()) / sq.width()).clamp(0.0, 1.0);
                        v = 1.0 - ((pp.y - sq.top()) / sq.height()).clamp(0.0, 1.0);
                        hex = format!("#{}", crate::ui_chrome::hsv_to_rgb(h, s, v).hex());
                    }
                }
                ui.add_space(10.0);
                // hue bar
                let (hb, hresp) = ui.allocate_exact_size(vec2(312.0, 14.0), Sense::click_and_drag());
                for i in 0..62 {
                    let x0 = hb.left() + i as f32 * hb.width() / 62.0;
                    let c = crate::ui_chrome::hsv_to_rgb(i as f32 * 360.0 / 62.0, 1.0, 1.0);
                    ui.painter().rect_filled(Rect::from_min_max(pos2(x0, hb.top()), pos2(x0 + hb.width() / 62.0 + 1.0, hb.bottom())), 0.0, to_c32(c));
                }
                let hx = hb.left() + h / 360.0 * hb.width();
                ui.painter().circle(pos2(hx, hb.center().y), 9.0, to_c32(hue), Stroke::new(2.0, Color32::WHITE));
                if let Some(pp) = hresp.interact_pointer_pos() {
                    if hresp.dragged() || hresp.clicked() {
                        h = ((pp.x - hb.left()) / hb.width()).clamp(0.0, 0.999) * 360.0;
                        hex = format!("#{}", crate::ui_chrome::hsv_to_rgb(h, s, v).hex());
                    }
                }
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let c = crate::ui_chrome::hsv_to_rgb(h, s, v);
                    let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 16.0, to_c32(c));
                    let resp = field(ui, "Hex", &mut hex, 140.0);
                    if resp.changed() {
                        if let Some(c) = Rgb::from_hex(&hex) {
                            let (hh, ss, vv) = crate::ui_chrome::rgb_to_hsv(c);
                            h = hh;
                            s = ss;
                            v = vv;
                        }
                    }
                });
                footer(ui, &[("Cancel", false), ("OK", true)])
            });
            if close || res == Some(0) {
                // back to the dialog that opened the picker, if any
                keep = app.ui.dialog_parent.take();
            } else if res == Some(1) {
                let c = Rgb::from_hex(&hex).unwrap_or_else(|| crate::ui_chrome::hsv_to_rgb(h, s, v));
                app.settings.recent_colors.retain(|x| *x != (c.0, c.1, c.2));
                app.settings.recent_colors.insert(0, (c.0, c.1, c.2));
                app.settings.recent_colors.truncate(9);
                app.settings.save();
                keep = match app.ui.dialog_parent.take() {
                    Some(parent) => Some(give_color(parent, target, c)),
                    None => {
                        apply_color(app, target, c, t);
                        None
                    }
                };
            } else {
                keep = Some(Dialog::CustomColor { target, hex, h, s, v });
            }
        }
        Dialog::FindReplace => {
            let mut close_now = false;
            let (_, close) = modal(ctx, "find_replace", "Find and replace", 480.0, |ui| {
                let ed = &mut app.ed;
                let before = (ed.find.query.clone(), ed.find.match_case, ed.find.regex);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        label(ui, "Find", 12.0, TEXT3());
                        let r = text_field(ui, &mut ed.find.query, 300.0, "");
                        if ui.ctx().input(|i| i.key_pressed(Key::Enter)) && r.lost_focus() {
                            ed.find_step(1);
                            ed.want_scroll = true;
                        }
                    });
                    let n = ed.find.matches.len();
                    let txt = if n == 0 { "0 of 0".into() } else { format!("{} of {}", ed.find.current + 1, n) };
                    ui.add_space(8.0);
                    label(ui, &txt, 13.0, TEXT3());
                });
                ui.add_space(6.0);
                label(ui, "Replace with", 12.0, TEXT3());
                text_field(ui, &mut ed.find.replace, 300.0, "");
                ui.add_space(8.0);
                checkbox(ui, &mut ed.find.match_case, "Match case");
                checkbox(ui, &mut ed.find.regex, "Match using regular expressions");
                if (ed.find.query.clone(), ed.find.match_case, ed.find.regex) != before {
                    ed.run_find();
                }
                let n = ed.find.matches.len();
                ui.add_space(14.0);
                let mut toast = None;
                ui.horizontal(|ui| {
                    if pill_button(ui, "Replace", false, n > 0 && !ed.readonly()).clicked() {
                        ed.replace_current(t);
                    }
                    if pill_button(ui, "Replace all", false, n > 0 && !ed.readonly()).clicked() {
                        let k = ed.replace_all(t);
                        ed.run_find();
                        toast = Some((format!("Replaced {k} occurrence{}", if k == 1 { "" } else { "s" }), t));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if pill_button(ui, "Next", true, n > 0).clicked() {
                            ed.find_step(1);
                            ed.want_scroll = true;
                        }
                        if pill_button(ui, "Previous", false, n > 0).clicked() {
                            ed.find_step(-1);
                            ed.want_scroll = true;
                        }
                    });
                });
                if toast.is_some() {
                    app.ui.toast = toast;
                }
                ui.add_space(6.0);
                if ui.add(egui::Label::new(egui::RichText::new("Done").font(ui_font_medium(14.0)).color(ACCENT_DARK())).sense(Sense::click())).clicked() {
                    close_now = true;
                }
            });
            if close || close_now {
                app.ed.find.matches.clear();
                keep = None;
            }
        }
        Dialog::WordCount => {
            let (w, c, ns) = app.ed.word_count(!app.ed.sel.is_caret());
            let pages = app.ed.layout.pages.len();
            let mut show_box = app.settings.word_count_box;
            let (res, close) = modal(ctx, "word_count", "Word count", 380.0, |ui| {
                egui::Grid::new("wc_grid").num_columns(2).spacing(vec2(60.0, 10.0)).show(ui, |ui| {
                    for (l, v) in [("Pages", pages), ("Words", w), ("Characters", c), ("Characters excluding spaces", ns)] {
                        label(ui, l, 14.0, TEXT());
                        label(ui, &format_thousands(v), 14.0, TEXT());
                        ui.end_row();
                    }
                });
                ui.add_space(12.0);
                checkbox(ui, &mut show_box, "Display word count while typing");
                footer(ui, &[("OK", true)])
            });
            if show_box != app.settings.word_count_box {
                app.settings.word_count_box = show_box;
                app.settings.save();
            }
            if close || res.is_some() {
                keep = None;
            }
        }
        Dialog::Shortcuts { mut search, mut section } => {
            let (_, close) = modal(ctx, "shortcuts", "Keyboard shortcuts", 760.0, |ui| {
                text_field(ui, &mut search, 712.0, "Search keyboard shortcuts");
                ui.add_space(10.0);
                let secs = crate::actions::shortcut_sections();
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(200.0);
                        for (i, (n, _)) in secs.iter().enumerate() {
                            let (r, resp) = ui.allocate_exact_size(vec2(196.0, 34.0), Sense::click());
                            if i == section && search.is_empty() {
                                ui.painter().rect_filled(r, 17.0, ACCENT_SOFT());
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r, 17.0, HOVER());
                            }
                            ui.painter().text(pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, *n, ui_font(14.0), TEXT());
                            if resp.clicked() {
                                section = i;
                                search.clear();
                            }
                        }
                    });
                    ui.add_space(12.0);
                    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        ui.set_width(480.0);
                        let q = search.to_lowercase();
                        for (si, (n, items)) in secs.iter().enumerate() {
                            if q.is_empty() && si != section {
                                continue;
                            }
                            let rows: Vec<_> = items.iter().filter(|(l, k)| q.is_empty() || l.to_lowercase().contains(&q) || k.to_lowercase().contains(&q)).collect();
                            if rows.is_empty() {
                                continue;
                            }
                            label_medium(ui, n, 14.0, TEXT());
                            ui.add_space(4.0);
                            for (l, k) in rows {
                                let (r, _) = ui.allocate_exact_size(vec2(470.0, 30.0), Sense::hover());
                                ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, *l, ui_font(14.0), TEXT());
                                ui.painter().text(pos2(r.right(), r.center().y), Align2::RIGHT_CENTER, *k, ui_font(13.0), TEXT2());
                                ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, LIGHT_DIVIDER()));
                            }
                            ui.add_space(10.0);
                        }
                    });
                });
            });
            keep = if close { None } else { Some(Dialog::Shortcuts { search, section }) };
        }
        Dialog::SpecialChars { mut search, mut cat } => {
            let mut insert: Option<String> = None;
            let (_, close) = modal(ctx, "special_chars", "Insert special characters", 560.0, |ui| {
                let names: Vec<String> = SPECIAL.iter().map(|(n, _)| n.to_string()).collect();
                ui.horizontal(|ui| {
                    if let Some(i) = select(ui, Id::unique("sc_cat"), &names[cat], &names, 220.0) {
                        cat = i;
                    }
                    text_field(ui, &mut search, 260.0, "Search (paste a character or code like 2192)");
                });
                ui.add_space(10.0);
                let chars: Vec<char> = if search.trim().is_empty() {
                    SPECIAL[cat].1.chars().collect()
                } else {
                    let q = search.trim().trim_start_matches("U+").trim_start_matches("u+");
                    if let Some(c) = u32::from_str_radix(q, 16).ok().and_then(char::from_u32).filter(|_| q.len() >= 2) {
                        vec![c]
                    } else {
                        SPECIAL.iter().flat_map(|(n, s)| if n.to_lowercase().contains(&search.to_lowercase()) { s.chars().collect::<Vec<_>>() } else { search.chars().filter(|c| s.contains(*c)).collect() }).collect()
                    }
                };
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    let per_row = 12;
                    for row in chars.chunks(per_row) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                            for c in row {
                                let (r, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
                                ui.painter().rect(r, 2.0, if resp.hovered() { ACCENT_SOFTER() } else { SURFACE() }, Stroke::new(1.0, LIGHT_DIVIDER()), StrokeKind::Inside);
                                ui.painter().text(r.center(), Align2::CENTER_CENTER, c.to_string(), egui::FontId::new(20.0, crate::fonts::FontKey::new("Arimo", false, false).family()), TEXT());
                                tooltip_gc(ui, &resp);
                                tooltip(ui, &resp, &format!("U+{:04X}", *c as u32));
                                if resp.clicked() {
                                    insert = Some(c.to_string());
                                }
                            }
                        });
                    }
                });
            });
            if let Some(s) = insert {
                let prefs = crate::editor::Prefs::default();
                app.ed.type_text(&s, t, &prefs);
            }
            keep = if close { None } else { Some(Dialog::SpecialChars { search, cat }) };
        }
        Dialog::TableInsert => {
            let id = Id::unique("tbl_ins");
            let (mut rows, mut cols): (String, String) = ctx.data(|d| d.get_temp(id)).unwrap_or(("3".into(), "3".into()));
            let (res, close) = modal(ctx, "table_insert", "Insert table", 360.0, |ui| {
                ui.horizontal(|ui| {
                    field(ui, "Columns", &mut cols, 130.0);
                    field(ui, "Rows", &mut rows, 130.0);
                });
                footer(ui, &[("Cancel", false), ("Insert", true)])
            });
            ctx.data_mut(|d| d.insert_temp(id, (rows.clone(), cols.clone())));
            if close || res == Some(0) {
                keep = None;
            } else if res == Some(1) {
                let r = rows.trim().parse::<usize>().unwrap_or(3).clamp(1, 100);
                let c = cols.trim().parse::<usize>().unwrap_or(3).clamp(1, 20);
                keep = None;
                app.ui.dialog = None;
                app.insert_table(r, c, t);
            }
        }
        Dialog::TableProps { mut border_color, mut border_w, mut bg, mut valign, mut col_w, mut row_h, mut pad, mut align, mut pin } => {
            let (res, close) = modal(ctx, "table_props", "Table properties", 520.0, |ui| {
                egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
                    label_medium(ui, "Rows", 14.0, TEXT());
                    field(ui, "Minimum row height (inches)", &mut row_h, 200.0);
                    checkbox(ui, &mut pin, "Pin header row");
                    ui.add_space(10.0);
                    label_medium(ui, "Columns", 14.0, TEXT());
                    field(ui, "Column width (inches)", &mut col_w, 200.0);
                    ui.add_space(10.0);
                    label_medium(ui, "Alignment", 14.0, TEXT());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            label(ui, "Cell vertical alignment", 12.0, TEXT3());
                            let opts = [VAlign::Top, VAlign::Middle, VAlign::Bottom];
                            let names: Vec<String> = ["Top", "Middle", "Bottom"].iter().map(|s| s.to_string()).collect();
                            let cur = opts.iter().position(|o| *o == valign).unwrap_or(0);
                            if let Some(i) = select(ui, Id::unique("tp_valign"), &names[cur], &names, 180.0) {
                                valign = opts[i];
                            }
                        });
                        ui.vertical(|ui| {
                            label(ui, "Table alignment", 12.0, TEXT3());
                            let opts = [Align::Left, Align::Center, Align::Right];
                            let names: Vec<String> = ["Left", "Center", "Right"].iter().map(|s| s.to_string()).collect();
                            let cur = opts.iter().position(|o| *o == align).unwrap_or(0);
                            if let Some(i) = select(ui, Id::unique("tp_align"), &names[cur], &names, 180.0) {
                                align = opts[i];
                            }
                        });
                    });
                    ui.add_space(10.0);
                    label_medium(ui, "Color", 14.0, TEXT());
                    ui.horizontal(|ui| {
                        label(ui, "Table border", 13.0, TEXT2());
                        color_swatch(app, ui, &mut border_color, ColorTarget::Border);
                        text_field(ui, &mut border_w, 60.0, "pt");
                        label(ui, "pt", 13.0, TEXT3());
                    });
                    ui.horizontal(|ui| {
                        label(ui, "Cell background color", 13.0, TEXT2());
                        let mut c = bg.unwrap_or(Rgb::WHITE);
                        if color_swatch(app, ui, &mut c, ColorTarget::CellBg) {
                            bg = if c == Rgb::WHITE { None } else { Some(c) };
                        }
                    });
                    ui.add_space(10.0);
                    label_medium(ui, "Cell padding", 14.0, TEXT());
                    field(ui, "Padding (inches)", &mut pad, 200.0);
                });
                footer(ui, &[("Cancel", false), ("OK", true)])
            });
            if close || res == Some(0) {
                keep = None;
            } else if res == Some(1) {
                if let Some((b, r, c)) = app.ed.cur_cell() {
                    let story = app.ed.sel.head.story;
                    // apply bg to all selected cells
                    let (s, e) = app.ed.sel.ordered();
                    // a selection reaching into another table only applies to this cell
                    let (r0, c0, r1, c1) = match (s.p.cell, e.p.cell) {
                        (Some((ra, ca, _)), Some((rb, cb, _))) if s.p.block as usize == b && e.p.block as usize == b && s.story == e.story => {
                            (ra.min(rb) as usize, ca.min(cb) as usize, ra.max(rb) as usize, ca.max(cb) as usize)
                        }
                        _ => (r, c, r, c),
                    };
                    app.ed.begin(EditKind::Other, t);
                    if let Some(tb) = app.ed.table_mut(story, b) {
                        let r1 = r1.min(tb.rows.len().saturating_sub(1));
                        let c1 = c1.min(tb.ncols().saturating_sub(1));
                        tb.border_color = border_color;
                        if let Ok(v) = border_w.trim().parse::<f32>() {
                            tb.border_width = v.clamp(0.0, 6.0);
                        }
                        tb.align = align;
                        tb.pinned_header_rows = if pin { tb.pinned_header_rows.max(1) } else { 0 };
                        if let Some(v) = parse_in(&pad) {
                            tb.cell_padding = v.clamp(0.0, 72.0);
                        }
                        let total = tb.width();
                        if let Some(v) = parse_in(&col_w) {
                            for cc in c0..=c1 {
                                if let Some(w) = tb.col_widths.get_mut(cc) {
                                    *w = clampf(v, 18.0, total);
                                }
                            }
                        }
                        for rr in r0..=r1 {
                            if let (Some(v), Some(row)) = (parse_in(&row_h), tb.rows.get_mut(rr)) {
                                row.min_height = v.max(0.0);
                            }
                            for cc in c0..=c1 {
                                if let Some(cell) = tb.rows.get_mut(rr).and_then(|row| row.cells.get_mut(cc)) {
                                    cell.bg = bg;
                                    cell.v_align = valign;
                                }
                            }
                        }
                    }
                    app.ed.changed();
                }
                keep = None;
            } else {
                keep = Some(Dialog::TableProps { border_color, border_w, bg, valign, col_w, row_h, pad, align, pin });
            }
        }
        Dialog::Print { mut range, mut custom, mut dest, printers, mut scale } => {
            let pages = app.ed.layout.pages.len();
            let (res, close) = modal(ctx, "print", "Print", 860.0, |ui| {
                let mut out = None;
                ui.horizontal_top(|ui| {
                    // preview
                    let (pr, _) = ui.allocate_exact_size(vec2(460.0, 520.0), Sense::hover());
                    ui.painter().rect_filled(pr, 4.0, themed(Color32::from_gray(240), Color32::from_rgb(0x2E, 0x2E, 0x36)));
                    print_preview(app, ui, pr, ctx);
                    ui.add_space(20.0);
                    ui.vertical(|ui| {
                        ui.set_width(300.0);
                        label_medium(ui, "Destination", 13.0, TEXT());
                        let mut names = vec!["Save as PDF".to_string()];
                        names.extend(printers.iter().cloned());
                        if let Some(i) = select(ui, Id::unique("pr_dest"), &names[dest.min(names.len() - 1)], &names, 290.0) {
                            dest = i;
                        }
                        ui.add_space(12.0);
                        label_medium(ui, "Pages", 13.0, TEXT());
                        if radio(ui, range == 0, &format!("All ({pages})")).clicked() {
                            range = 0;
                        }
                        ui.horizontal(|ui| {
                            if radio(ui, range == 1, "Custom").clicked() {
                                range = 1;
                            }
                            if text_field(ui, &mut custom, 150.0, "e.g. 1-5, 8").gained_focus() {
                                range = 1;
                            }
                        });
                        ui.add_space(12.0);
                        if dest > 0 {
                            label_medium(ui, "Scale", 13.0, TEXT());
                            ui.add(egui::Slider::new(&mut scale, 0.5..=1.5).show_value(true));
                        }
                        ui.add_space(30.0);
                        out = footer(ui, &[("Cancel", false), (if dest == 0 { "Save" } else { "Print" }, true)]);
                    });
                });
                out
            });
            if close || res == Some(0) {
                keep = None;
            } else if res == Some(1) {
                let sel = if range == 1 { parse_ranges(&custom, pages) } else { (1..=pages).collect() };
                if sel.is_empty() {
                    // don't quietly print everything for a range that names no page
                    app.toast(ctx, format!("Enter pages between 1 and {pages}, like 1-5, 8"));
                    keep = Some(Dialog::Print { range, custom, dest, printers, scale });
                } else {
                    keep = None;
                    app.ui.dialog = None;
                    do_print(app, ctx, dest, &printers, sel, scale);
                }
            } else {
                keep = Some(Dialog::Print { range, custom, dest, printers, scale });
            }
        }
        Dialog::Templates => {
            let mut pick: Option<usize> = None;
            let (_, close) = modal(ctx, "templates", "Template gallery", 940.0, |ui| {
                egui::ScrollArea::vertical().max_height(560.0).show(ui, |ui| {
                    let mut cats: Vec<&str> = crate::templates::TEMPLATES.iter().map(|t| t.category).collect();
                    cats.dedup();
                    let mut seen = std::collections::HashSet::new();
                    for cat in cats {
                        if !seen.insert(cat) {
                            continue;
                        }
                        label_medium(ui, cat, 15.0, TEXT());
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(18.0, 18.0);
                            for (i, tpl) in crate::templates::TEMPLATES.iter().enumerate() {
                                if tpl.category != cat {
                                    continue;
                                }
                                if crate::ui_home::template_card(app, ui, i, 150.0).clicked() {
                                    pick = Some(i);
                                }
                            }
                        });
                        ui.add_space(16.0);
                    }
                });
            });
            if let Some(i) = pick {
                let doc = crate::templates::build_template(i);
                keep = None;
                app.ui.dialog = None;
                app.leave_doc(ctx, crate::filepick::AfterSave::NewDoc(Box::new(doc)));
            } else if close {
                keep = None;
            }
        }
        Dialog::Preferences { mut tab } => {
            let mut s = app.ui.prefs_draft.take().unwrap_or_else(|| app.settings.clone());
            let lm_status = app.assist.lm.status();
            let mut download = false;
            let (res, close) = modal(ctx, "prefs", "Preferences", 560.0, |ui| {
                ui.horizontal(|ui| {
                    for (i, l) in ["General", "Substitutions", "Writing assistant"].iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(130.0, 36.0), Sense::click());
                        let sel = tab == i;
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, *l, ui_font_medium(14.0), if sel { ACCENT_DARK() } else { TEXT2() });
                        if sel {
                            ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + 20.0, r.bottom() - 3.0), pos2(r.right() - 20.0, r.bottom())), 2.0, ACCENT());
                        }
                        if resp.clicked() {
                            tab = i;
                        }
                    }
                });
                ui.add_space(14.0);
                if tab == 0 {
                    field(ui, "Your name (used for comments and suggestions)", &mut s.author, 300.0);
                    ui.add_space(10.0);
                    checkbox(ui, &mut s.auto_capitalize, "Automatically capitalize words");
                    checkbox(ui, &mut s.smart_quotes, "Use smart quotes");
                    checkbox(ui, &mut s.auto_links, "Automatically detect links");
                    checkbox(ui, &mut s.auto_lists, "Automatically detect lists");
                    checkbox(ui, &mut s.spell_underline, "Show spelling suggestions");
                    checkbox(ui, &mut s.word_count_box, "Show word count while typing");
                    checkbox(ui, &mut s.show_ruler, "Show ruler");
                } else if tab == 2 {
                    use crate::lm::Status;
                    label_medium(ui, "LFM2.5-230M language model", 14.0, TEXT());
                    let (line, color) = match &lm_status {
                        Status::Ready => ("Ready. It runs on this computer: nothing you type leaves it.".to_string(), SUGGEST),
                        Status::Loading => ("Loading\u{2026}".to_string(), TEXT2()),
                        Status::Missing => (format!("Not downloaded yet ({} MB).", crate::lm::MODEL_SIZE / 1_000_000), TEXT2()),
                        Status::Downloading(n) => (format!("Downloading\u{2026} {}%", n * 100 / crate::lm::MODEL_SIZE.max(1)), TEXT2()),
                        Status::Failed(e) => (e.clone(), ERROR_RED),
                    };
                    ui.add(egui::Label::new(egui::RichText::new(line).font(ui_font(13.0)).color(color)).wrap());
                    if matches!(lm_status, Status::Missing | Status::Failed(_)) {
                        ui.add_space(6.0);
                        if pill_button(ui, "Download model", true, true).clicked() {
                            download = true;
                        }
                    }
                    if matches!(lm_status, Status::Downloading(_) | Status::Loading) {
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
                    }
                    ui.add_space(12.0);
                    checkbox(ui, &mut s.ai_autocorrect, "Automatically correct spelling");
                    checkbox(ui, &mut s.ai_predict, "Show predictive text (press Tab to accept)");
                    checkbox(ui, &mut s.ai_grammar, "Show grammar suggestions");
                } else {
                    checkbox(ui, &mut s.substitutions, "Automatic substitution");
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        egui::Grid::new("subs").num_columns(2).spacing(vec2(40.0, 6.0)).show(ui, |ui| {
                            label_medium(ui, "Replace", 13.0, TEXT2());
                            label_medium(ui, "With", 13.0, TEXT2());
                            ui.end_row();
                            for (a, b) in crate::editor::SUBSTITUTIONS {
                                label(ui, a, 14.0, TEXT());
                                label(ui, b, 14.0, TEXT());
                                ui.end_row();
                            }
                        });
                    });
                }
                footer(ui, &[("Cancel", false), ("OK", true)])
            });
            if download {
                app.assist.lm.download();
            }
            if close || res == Some(0) {
                keep = None;
            } else if res == Some(1) {
                app.ed.author = s.author.clone();
                app.settings = s;
                app.settings.save();
                if app.settings.ai_any() {
                    app.assist.lm.load();
                }
                keep = None;
            } else {
                keep = Some(Dialog::Preferences { tab });
                app.ui.prefs_draft = Some(s);
            }
        }
        Dialog::CustomSpacing { mut line, mut before, mut after } => {
            let (res, close) = modal(ctx, "custom_spacing", "Custom spacing", 400.0, |ui| {
                label_medium(ui, "Line spacing", 13.0, TEXT());
                text_field(ui, &mut line, 120.0, "1.15");
                ui.add_space(10.0);
                label_medium(ui, "Paragraph spacing", 13.0, TEXT());
                ui.horizontal(|ui| {
                    field(ui, "Before (pt)", &mut before, 140.0);
                    field(ui, "After (pt)", &mut after, 140.0);
                });
                footer(ui, &[("Cancel", false), ("Apply", true)])
            });
            if close || res == Some(0) {
                keep = None;
            } else if res == Some(1) {
                let (l, b, a) = (line.trim().parse::<f32>().ok(), before.trim().parse::<f32>().ok(), after.trim().parse::<f32>().ok());
                app.ed.apply_para(t, |p| {
                    if let Some(l) = l {
                        p.props.line_spacing = Some(l.clamp(0.5, 5.0));
                    }
                    if let Some(b) = b {
                        p.props.space_before = Some(b.clamp(0.0, 200.0));
                    }
                    if let Some(a) = a {
                        p.props.space_after = Some(a.clamp(0.0, 200.0));
                    }
                });
                keep = None;
            } else {
                keep = Some(Dialog::CustomSpacing { line, before, after });
            }
        }
        Dialog::IndentOptions { mut left, mut right, mut special, mut by } => {
            let (res, close) = modal(ctx, "indent", "Indentation options", 440.0, |ui| {
                label_medium(ui, "Indentation (inches)", 13.0, TEXT());
                ui.horizontal(|ui| {
                    field(ui, "Left", &mut left, 150.0);
                    field(ui, "Right", &mut right, 150.0);
                });
                ui.add_space(8.0);
                label_medium(ui, "Special indent", 13.0, TEXT());
                ui.horizontal(|ui| {
                    let names: Vec<String> = ["None", "First line", "Hanging"].iter().map(|s| s.to_string()).collect();
                    if let Some(i) = select(ui, Id::unique("ind_special"), &names[special], &names, 160.0) {
                        special = i;
                    }
                    if special > 0 {
                        text_field(ui, &mut by, 100.0, "0.5");
                    }
                });
                footer(ui, &[("Cancel", false), ("Apply", true)])
            });
            if close || res == Some(0) {
                keep = None;
            } else if res == Some(1) {
                let (l, r, b) = (parse_in(&left), parse_in(&right), parse_in(&by).unwrap_or(36.0));
                app.ed.apply_para(t, |p| {
                    if let Some(l) = l {
                        p.props.indent_left = Some(l.max(0.0));
                    }
                    if let Some(r) = r {
                        p.props.indent_right = Some(r.max(0.0));
                    }
                    p.props.indent_first = Some(match special {
                        1 => b,
                        2 => -b,
                        _ => 0.0,
                    });
                });
                keep = None;
            } else {
                keep = Some(Dialog::IndentOptions { left, right, special, by });
            }
        }
        Dialog::About => {
            let (res, close) = modal(ctx, "about", "About WayType", 460.0, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
                    crate::logo::paint(ui.painter(), r);
                    ui.vertical(|ui| {
                        label(ui, "WayType", 26.0, TEXT());
                        label(ui, &format!("Version {}", env!("CARGO_PKG_VERSION")), 13.0, TEXT3());
                    });
                });
                ui.add_space(12.0);
                ui.add(egui::Label::new(egui::RichText::new("A native word processor. Documents are saved as .docx, and can be exported to PDF, OpenDocument, Markdown and plain text.").font(ui_font(14.0)).color(TEXT2())).wrap());
                ui.add_space(10.0);
                ui.add(egui::Label::new(egui::RichText::new("Fonts: Arimo, Roboto, Open Sans, Lato, STIX Two Text and OpenMono Kinky (SIL Open Font License / Apache 2.0). Icons: Material Symbols (Apache 2.0). Spelling: SCOWL / Hunspell en_US. Writing assistant: LiquidAI LFM2.5-230M (LFM Open License v1.0), run with llama.cpp (MIT).").font(ui_font(12.0)).color(TEXT3())).wrap());
                footer(ui, &[("OK", true)])
            });
            if close || res.is_some() {
                keep = None;
            }
        }
        Dialog::Details => {
            let (res, close) = modal(ctx, "details", "Document details", 480.0, |ui| {
                let loc = app.ed.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "Not saved yet".into());
                let meta = app.ed.path.as_ref().and_then(|p| std::fs::metadata(p).ok());
                let fmt_t = |t: Option<std::time::SystemTime>| t.map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%b %-d, %Y, %-I:%M %p").to_string()).unwrap_or_else(|| "\u{2014}".into());
                let size = meta.as_ref().map(|m| format!("{:.1} KB", m.len() as f64 / 1024.0)).unwrap_or_else(|| "\u{2014}".into());
                let (w, _, _) = app.ed.word_count(false);
                egui::Grid::new("details").num_columns(2).spacing(vec2(30.0, 10.0)).show(ui, |ui| {
                    for (k, v) in [
                        ("Location", loc),
                        ("Owner", app.settings.author.clone()),
                        ("Modified", fmt_t(meta.as_ref().and_then(|m| m.modified().ok()))),
                        ("Created", fmt_t(meta.as_ref().and_then(|m| m.created().ok()))),
                        ("Size", size),
                        ("Tabs", app.ed.doc.tabs.len().to_string()),
                        ("Words", format_thousands(w)),
                    ] {
                        label(ui, k, 13.0, TEXT3());
                        ui.add(egui::Label::new(egui::RichText::new(v).font(ui_font(14.0)).color(TEXT())).wrap());
                        ui.end_row();
                    }
                });
                footer(ui, &[("OK", true)])
            });
            if close || res.is_some() {
                keep = None;
            }
        }
        Dialog::Chart { mut spec, at, mut tab, mut rev } => {
            match crate::ui_chart::show(app, ctx, &mut spec, &mut tab, &mut rev, at.is_some()) {
                Some(true) => {
                    crate::ui_chart::commit(app, ctx, &spec, at);
                    keep = None;
                }
                Some(false) => keep = None,
                None => keep = Some(Dialog::Chart { spec, at, tab, rev }),
            }
            if keep.is_none() {
                app.ui.chart_tex = None;
            }
        }
        Dialog::Drawing(mut ds) => {
            match crate::ui_drawing::show(app, ctx, &mut ds) {
                Some(true) => {
                    crate::ui_drawing::commit(app, ctx, &ds);
                    keep = None;
                }
                Some(false) => keep = None,
                None => keep = Some(Dialog::Drawing(ds)),
            }
            if keep.is_none() {
                app.ui.chart_tex = None;
            }
        }
        Dialog::Equation { mut src, at } => {
            let (res, close) = modal(ctx, "equation", "Equation", 600.0, |ui| {
                let resp = text_field(ui, &mut src, 552.0, "Type an equation, e.g. x^2 + \\frac{1}{2} \\le \\sqrt{y}");
                if !resp.has_focus() && src.is_empty() {
                    resp.request_focus();
                }
                ui.add_space(10.0);
                let (pr, _) = ui.allocate_exact_size(vec2(552.0, 64.0), Sense::hover());
                ui.painter().rect(pr, 4.0, themed(Color32::from_gray(248), Color32::from_rgb(0x1D, 0x1D, 0x23)), Stroke::new(1.0, LIGHT_DIVIDER()), StrokeKind::Inside);
                ui.painter().text(pr.center(), Align2::CENTER_CENTER, crate::equation::display_text(&src), egui::FontId::new(22.0, crate::fonts::FontKey::new("STIX Two Text", false, true).family()), TEXT());
                ui.add_space(10.0);
                for g in crate::equation::GROUPS {
                    label(ui, g.name, 12.0, TEXT3());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                        for (sym, cmd) in g.items {
                            let (r, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(r, 4.0, HOVER());
                            }
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, *sym, egui::FontId::new(16.0, crate::fonts::FontKey::new("STIX Two Text", false, false).family()), TEXT());
                            tooltip_gc(ui, &resp);
                            tooltip(ui, &resp, cmd);
                            if resp.clicked() {
                                if !src.is_empty() && !src.ends_with(' ') {
                                    src.push(' ');
                                }
                                src.push_str(cmd);
                                src.push(' ');
                            }
                        }
                    });
                }
                footer(ui, &[("Cancel", false), (if at.is_some() { "Update" } else { "Insert" }, true)])
            });
            if close || res == Some(0) {
                keep = None;
            } else if res == Some(1) {
                if !src.trim().is_empty() {
                    let s = src.trim().to_string();
                    match at {
                        Some(pos) => {
                            app.ed.begin(EditKind::Other, t);
                            if let Some(b) = app.ed.blocks_mut(pos.story) {
                                if let Some(p) = para_in_mut(b, pos.p) {
                                    let (ri, _) = p.locate(pos.off + 1);
                                    if let Some(r) = p.runs.get_mut(ri) {
                                        r.inline = Some(Box::new(Inline::Equation(s)));
                                    }
                                }
                            }
                            app.ed.changed();
                        }
                        None => app.ed.insert_run(Run::object(Inline::Equation(s), CharProps::default()), t),
                    }
                }
                keep = None;
            } else {
                keep = Some(Dialog::Equation { src, at });
            }
        }
        Dialog::AltText { mut title, mut desc } => {
            let (res, close) = modal(ctx, "alt_text", "Alt text", 480.0, |ui| {
                ui.add(egui::Label::new(egui::RichText::new("Alt text is accessed by screen readers for people who might be unable to see the image.").font(ui_font(13.0)).color(TEXT2())).wrap());
                ui.add_space(10.0);
                field(ui, "Title", &mut title, 432.0);
                ui.add_space(6.0);
                label(ui, "Description", 12.0, TEXT3());
                ui.add(egui::TextEdit::multiline(&mut desc).desired_width(432.0).desired_rows(4).font(ui_font(14.0)));
                footer(ui, &[("Cancel", false), ("OK", true)])
            });
            if close || res == Some(0) {
                keep = None;
            } else if res == Some(1) {
                let (tt, dd) = (title.clone(), desc.clone());
                app.ed.update_image(t, move |i| {
                    i.alt_title = tt.clone();
                    i.alt_text = dd.clone();
                });
                keep = None;
            } else {
                keep = Some(Dialog::AltText { title, desc });
            }
        }
        Dialog::Borders { mut top, mut bottom, mut left, mut right, mut width, mut color, mut bg, mut pad } => {
            let (res, close) = modal(ctx, "borders", "Borders and shading", 480.0, |ui| {
                label_medium(ui, "Position", 13.0, TEXT());
                ui.horizontal(|ui| {
                    for (v, ic, tip) in [(&mut top, "border_top", "Top"), (&mut bottom, "border_bottom", "Bottom"), (&mut left, "border_left", "Left"), (&mut right, "border_right", "Right")] {
                        if icon_button(ui, ic, tip, *v, true).clicked() {
                            *v = !*v;
                        }
                    }
                    if icon_button(ui, "border_outer", "All", top && bottom && left && right, true).clicked() {
                        let all = !(top && bottom && left && right);
                        top = all;
                        bottom = all;
                        left = all;
                        right = all;
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    field(ui, "Border width (pt)", &mut width, 140.0);
                    field(ui, "Padding (pt)", &mut pad, 140.0);
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    label(ui, "Border color", 13.0, TEXT2());
                    color_swatch(app, ui, &mut color, ColorTarget::Border);
                    ui.add_space(20.0);
                    label(ui, "Background color", 13.0, TEXT2());
                    let mut c = bg.unwrap_or(Rgb::WHITE);
                    if color_swatch(app, ui, &mut c, ColorTarget::CellBg) {
                        bg = if c == Rgb::WHITE { None } else { Some(c) };
                    }
                });
                footer(ui, &[("Reset", false), ("Cancel", false), ("Apply", true)])
            });
            if close || res == Some(1) {
                keep = None;
            } else if res == Some(0) {
                app.ed.apply_para(t, |p| {
                    p.props.border = None;
                    p.props.shading = None;
                });
                keep = None;
            } else if res == Some(2) {
                let w = width.trim().parse::<f32>().unwrap_or(1.0).clamp(0.25, 6.0);
                let pd = pad.trim().parse::<f32>().unwrap_or(4.0).clamp(0.0, 36.0);
                let any = top || bottom || left || right;
                let border = ParaBorder { top, bottom, left, right, color, width: w, padding: pd };
                app.ed.apply_para(t, |p| {
                    p.props.border = if any { Some(border.clone()) } else { None };
                    p.props.shading = bg;
                });
                keep = None;
            } else {
                keep = Some(Dialog::Borders { top, bottom, left, right, width, color, bg, pad });
            }
        }
        Dialog::Rename { mut text } => {
            let (res, close) = modal(ctx, "rename", "Rename", 420.0, |ui| {
                text_field(ui, &mut text, 372.0, "Document name");
                footer(ui, &[("Cancel", false), ("OK", true)])
            });
            if close || res == Some(0) {
                keep = None;
            } else if res == Some(1) {
                app.ed.begin(EditKind::Other, t);
                app.ed.doc.title = text.trim().to_string();
                app.ed.changed();
                keep = None;
            } else {
                keep = Some(Dialog::Rename { text });
            }
        }
        Dialog::SpellCheck { word, sugg, grammar } => {
            let mut next = false;
            let is_grammar = grammar.is_some();
            // spelling suggestions in the model's order once it has sorted them
            let sugg = match &word {
                Some((a, b, w)) if !is_grammar => {
                    crate::ai::ask_sorted(app, *a, *b, w, t);
                    match crate::ai::sorted_for(app, *a, w, t) {
                        Ok(Some(l)) if !l.is_empty() => l,
                        Err(()) => {
                            ctx.request_repaint_after(std::time::Duration::from_millis(30));
                            sugg
                        }
                        _ => sugg,
                    }
                }
                _ => sugg,
            };
            let none_msg = if app.settings.ai_grammar && app.assist.lm.ready() { "No spelling or grammar issues found" } else { "No spelling errors found" };
            let (res, close) = modal(ctx, "spell", "Spelling and grammar", 420.0, |ui| {
                let mut out = None;
                match &word {
                    None => {
                        ui.horizontal(|ui| {
                            paint_icon(ui, ui.cursor().min + vec2(12.0, 12.0), "check_circle", 22.0, SUGGEST);
                            ui.add_space(30.0);
                            label(ui, none_msg, 15.0, TEXT());
                        });
                        out = footer(ui, &[("OK", true)]).map(|_| 100);
                    }
                    Some((_, _, w)) => {
                        label(ui, if is_grammar { "Grammar: change" } else { "Change" }, 12.0, TEXT3());
                        ui.horizontal(|ui| {
                            label_medium(ui, w, 16.0, if is_grammar { GRAMMAR_BLUE } else { ERROR_RED });
                        });
                        ui.add_space(6.0);
                        label(ui, "Suggestions", 12.0, TEXT3());
                        if sugg.is_empty() {
                            label(ui, "No suggestions", 14.0, TEXT3());
                        }
                        for (i, s) in sugg.iter().enumerate() {
                            if ui.add(egui::Label::new(egui::RichText::new(s).font(ui_font_medium(15.0)).color(ACCENT_DARK())).sense(Sense::click())).clicked() {
                                out = Some(i);
                            }
                        }
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if pill_button(ui, "Ignore", false, true).clicked() {
                                out = Some(200);
                            }
                            if !is_grammar && pill_button(ui, "Add to dictionary", false, true).clicked() {
                                out = Some(201);
                            }
                            if !sugg.is_empty() && pill_button(ui, "Accept", true, true).clicked() {
                                out = Some(0);
                            }
                        });
                    }
                }
                out
            });
            if close || res == Some(100) {
                keep = None;
            } else if let (Some(i), Some((a, b, w))) = (res, word.clone()) {
                if i < 100 {
                    if let Some(s) = sugg.get(i) {
                        app.ed.sel = Selection { anchor: a, head: b };
                        let prefs = crate::editor::Prefs::default();
                        app.ed.type_text(s, t, &prefs);
                    }
                } else if i == 200 {
                    match &grammar {
                        Some(sentence) => {
                            app.assist.ignored.insert(sentence.clone());
                        }
                        None => app.spell.ignore(&w),
                    }
                } else if i == 201 {
                    app.spell.add_word(&w);
                    app.settings.personal_dict.push(w.to_lowercase());
                    app.settings.save();
                }
                next = true;
            }
            if next {
                app.ui.dialog = None;
                app.next_spelling();
                return;
            }
        }
        Dialog::ConfirmClose { then } => {
            let title = app.ed.doc.title.clone();
            let (res, close) = modal(ctx, "confirm_close", "Save changes?", 440.0, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(format!("Do you want to save the changes you made to \u{201C}{title}\u{201D}?")).font(ui_font(14.0)).color(TEXT2())).wrap());
                footer(ui, &[("Don't save", false), ("Cancel", false), ("Save", true)])
            });
            if close || res == Some(1) {
                keep = None;
            } else if res == Some(0) || res == Some(2) {
                keep = None;
                let after = then;
                if res == Some(2) {
                    // saves now, or after the file dialog closes
                    app.save_then(ctx, false, after);
                } else {
                    app.ed.mark_saved();
                    app.after_save(ctx, after);
                }
            }
        }
        Dialog::Message { title, body } => {
            let (res, close) = modal(ctx, "message", &title, 460.0, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(&body).font(ui_font(14.0)).color(TEXT2())).wrap());
                footer(ui, &[("OK", true)])
            });
            if close || res.is_some() {
                keep = None;
            }
        }
        Dialog::Columns { mut n, mut gap } => {
            let (res, close) = modal(ctx, "columns", "Columns", 380.0, |ui| {
                ui.horizontal(|ui| {
                    for k in 1..=3usize {
                        if radio(ui, n == k, &format!("{k}")).clicked() {
                            n = k;
                        }
                    }
                });
                field(ui, "Spacing (inches)", &mut gap, 140.0);
                footer(ui, &[("Cancel", false), ("Apply", true)])
            });
            if close || res == Some(0) {
                keep = None;
            } else if res == Some(1) {
                let si = app.ed.current_section();
                app.ed.begin(EditKind::Other, t);
                let s = app.ed.tab_mut().section_mut(si);
                s.columns = n as u8;
                if let Some(v) = parse_in(&gap) {
                    s.column_gap = v;
                }
                app.ed.changed();
                keep = None;
            } else {
                keep = Some(Dialog::Columns { n, gap });
            }
        }
    }
    // a different dialog opened from inside this one (custom colour, an error message, ...)
    // replaces it instead of being overwritten
    let replaced = app.ui.dialog.as_ref().map(|nd| std::mem::discriminant(nd) != disc).unwrap_or(false);
    if replaced {
        // the custom colour picker hands its colour back to this dialog
        if matches!(app.ui.dialog, Some(Dialog::CustomColor { target: ColorTarget::Border | ColorTarget::CellBg, .. })) {
            app.ui.dialog_parent = keep;
        }
        return;
    }
    if app.ui.dialog.is_some() || keep.is_none() {
        let was_open = app.ui.dialog.is_some();
        app.ui.dialog = keep;
        if was_open && app.ui.dialog.is_none() && app.screen == Screen::Editor {
            ctx.memory_mut(|m| m.request_focus(app.canvas_id));
        }
    }
}

fn format_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Colour swatch that opens the colour grid. Returns true when changed.
fn color_swatch(app: &mut App, ui: &mut Ui, c: &mut Rgb, target: ColorTarget) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(48.0, 30.0), Sense::click());
    ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, OUTLINE()), StrokeKind::Inside);
    ui.painter().circle_filled(pos2(r.left() + 15.0, r.center().y), 9.0, to_c32(*c));
    ui.painter().circle_stroke(pos2(r.left() + 15.0, r.center().y), 9.0, Stroke::new(1.0, LIGHT_DIVIDER()));
    paint_icon(ui, pos2(r.right() - 13.0, r.center().y), "arrow_drop_down", 18.0, TEXT2());
    let id = Id::unique(("swatch", format!("{target:?}")));
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if resp.clicked() {
        open = !open;
    }
    let mut changed = false;
    if open {
        let rr = crate::ui_popup::surface(ui.ctx(), id.with("pop"), r.left_bottom() + vec2(0.0, 4.0), 240.0, |ui| {
            if let Some(v) = crate::ui_chrome::color_palette(app, ui, target) {
                *c = v.unwrap_or(match target {
                    ColorTarget::PageColor | ColorTarget::CellBg => Rgb::WHITE,
                    _ => Rgb::BLACK,
                });
                changed = true;
            }
        });
        if changed || crate::ui_popup::pressed_outside(ui.ctx(), &[rr], r) {
            open = false;
        }
    }
    ui.data_mut(|d| d.insert_temp(id, open));
    changed
}

fn apply_color(app: &mut App, target: ColorTarget, c: Rgb, t: f64) {
    match target {
        ColorTarget::Text => app.ed.apply_char(t, move |p| p.color = Some(c)),
        ColorTarget::Highlight => app.ed.apply_char(t, move |p| p.highlight = Some(c)),
        ColorTarget::PageColor => {
            app.ed.begin(EditKind::Other, t);
            app.ed.doc.page_color = c;
            app.ed.changed();
        }
        ColorTarget::Watermark => {
            app.ed.begin(EditKind::Other, t);
            if let Some(w) = &mut app.ed.doc.watermark {
                w.color = c;
            }
            app.ed.changed();
        }
        // these colour a dialog's fields: see `give_color`
        ColorTarget::CellBg | ColorTarget::Border => {}
    }
}

/// Put a colour picked in the custom colour dialog into the dialog that asked for it.
fn give_color(mut d: Dialog, target: ColorTarget, c: Rgb) -> Dialog {
    match (&mut d, target) {
        (Dialog::TableProps { border_color, .. }, ColorTarget::Border) | (Dialog::Borders { color: border_color, .. }, ColorTarget::Border) => *border_color = c,
        (Dialog::TableProps { bg, .. }, ColorTarget::CellBg) | (Dialog::Borders { bg, .. }, ColorTarget::CellBg) => *bg = if c == Rgb::WHITE { None } else { Some(c) },
        _ => {}
    }
    d
}

fn parse_ranges(s: &str, max: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for part in s.split(',') {
        let part = part.trim();
        if let Some((a, b)) = part.split_once('-') {
            if let (Ok(a), Ok(b)) = (a.trim().parse::<usize>(), b.trim().parse::<usize>()) {
                // only the pages that exist (a huge typed range mustn't loop forever)
                for p in a.min(b).max(1)..=b.max(a).min(max) {
                    out.push(p);
                }
            }
        } else if let Ok(p) = part.parse::<usize>() {
            if p >= 1 && p <= max {
                out.push(p);
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn print_preview(app: &mut App, ui: &mut Ui, r: Rect, ctx: &egui::Context) {
    let layout = app.ed.layout.clone();
    if layout.pages.is_empty() {
        return;
    }
    let pw = layout.pages[0].w;
    let scale = (r.width() - 80.0) / pw;
    let mut view = crate::render::View::default();
    view.scale = scale;
    let mut y = 20.0;
    for p in &layout.pages {
        view.tops.push(y);
        view.lefts.push((r.width() - p.w * scale) / 2.0);
        y += p.h * scale + 16.0;
    }
    view.total = vec2(r.width(), y);
    let sid = Id::unique("print_scroll");
    let mut sy: f32 = ctx.data(|d| d.get_temp(sid)).unwrap_or(0.0);
    let resp = ui.interact(r, sid.with("i"), Sense::hover());
    if resp.hovered() {
        sy -= ctx.input(|i| i.smooth_scroll_delta().y);
    }
    sy = sy.clamp(0.0, (y - r.height()).max(0.0));
    ctx.data_mut(|d| d.insert_temp(sid, sy));
    view.origin = r.min + vec2(0.0, -sy);
    let painter = ui.painter_at(r);
    let saved_sel = app.ed.sel;
    let saved_img = app.ed.sel_image.take();
    let mut no_spell = |_: &str| false;
    let mut opts = crate::render::PaintOpts { focused: false, caret_on: false, nonprinting: false, spell: &mut no_spell, hf_mode: false, drag_image: None, grammar: None, ghost: None };
    // hide selection and find highlights in the preview
    app.ed.sel = Selection::caret(app.ed.sel.head);
    let find = std::mem::take(&mut app.ed.find.matches);
    crate::render::paint_doc(ui, &painter, &app.ed, &view, r, &mut app.tex, &mut opts);
    app.ed.find.matches = find;
    app.ed.sel = saved_sel;
    app.ed.sel_image = saved_img;
}

fn do_print(app: &mut App, ctx: &egui::Context, dest: usize, printers: &[String], pages: Vec<usize>, scale: f32) {
    // scaling is offered for printers only
    let scale = if dest == 0 { 1.0 } else { scale };
    let bytes = match crate::io::pdf::write_pages(&app.ed.doc, &mut app.measure, ctx, Some(app.ed.tab), Some(&pages), scale) {
        Ok(b) => b,
        Err(e) => {
            app.ui.dialog = Some(Dialog::Message { title: "Print failed".into(), body: e });
            return;
        }
    };
    if dest == 0 {
        let name = crate::app::sanitize(&app.ed.doc.title);
        let dir = dirs::download_dir().unwrap_or_else(crate::settings::docs_dir);
        let d = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_directory(dir).set_file_name(format!("{name}.pdf"));
        app.pick(ctx, d, true, crate::filepick::Purpose::PrintPdf(bytes));
    } else if let Some(printer) = printers.get(dest - 1) {
        match crate::io::pdf::send_to_printer(printer, &bytes) {
            Ok(()) => app.toast(ctx, format!("Sent to {printer}")),
            Err(e) => app.ui.dialog = Some(Dialog::Message { title: "Print failed".into(), body: e }),
        }
    }
}

// ------------------------------------------------------------------ special characters

const SPECIAL: &[(&str, &str)] = &[
    ("Arrows", "\u{2190}\u{2191}\u{2192}\u{2193}\u{2194}\u{2195}\u{2196}\u{2197}\u{2198}\u{2199}\u{21D0}\u{21D1}\u{21D2}\u{21D3}\u{21D4}\u{21A9}\u{21AA}\u{21BA}\u{21BB}\u{2794}\u{279C}\u{27A4}\u{2B05}\u{2B06}\u{2B07}\u{27F5}\u{27F6}\u{27F7}"),
    ("Math", "\u{00B1}\u{00D7}\u{00F7}\u{2212}\u{2213}\u{221A}\u{221B}\u{221E}\u{2248}\u{2260}\u{2261}\u{2264}\u{2265}\u{2211}\u{220F}\u{222B}\u{2202}\u{2207}\u{2206}\u{2200}\u{2203}\u{2205}\u{2208}\u{2209}\u{2229}\u{222A}\u{2282}\u{2283}\u{2286}\u{2287}\u{2227}\u{2228}\u{00AC}\u{2234}\u{2235}\u{00B0}\u{2032}\u{2033}\u{2030}\u{00BC}\u{00BD}\u{00BE}\u{2153}\u{2154}\u{00B9}\u{00B2}\u{00B3}"),
    ("Currency", "$\u{00A2}\u{00A3}\u{00A4}\u{00A5}\u{20AC}\u{20B9}\u{20BD}\u{20A9}\u{20AA}\u{20AB}\u{20B1}\u{20BA}\u{20BF}\u{0E3F}\u{20A6}\u{20B4}"),
    ("Punctuation", "\u{2018}\u{2019}\u{201C}\u{201D}\u{2026}\u{2013}\u{2014}\u{2022}\u{00B7}\u{00A7}\u{00B6}\u{2020}\u{2021}\u{00A9}\u{00AE}\u{2122}\u{00AB}\u{00BB}\u{2039}\u{203A}\u{00BF}\u{00A1}\u{2030}\u{2032}\u{2033}\u{203D}\u{2116}"),
    ("Latin", "\u{00C0}\u{00C1}\u{00C2}\u{00C3}\u{00C4}\u{00C5}\u{00C6}\u{00C7}\u{00C8}\u{00C9}\u{00CA}\u{00CB}\u{00CC}\u{00CD}\u{00CE}\u{00CF}\u{00D1}\u{00D2}\u{00D3}\u{00D4}\u{00D5}\u{00D6}\u{00D8}\u{00D9}\u{00DA}\u{00DB}\u{00DC}\u{00DD}\u{00DF}\u{00E0}\u{00E1}\u{00E2}\u{00E3}\u{00E4}\u{00E5}\u{00E6}\u{00E7}\u{00E8}\u{00E9}\u{00EA}\u{00EB}\u{00EC}\u{00ED}\u{00EE}\u{00EF}\u{00F1}\u{00F2}\u{00F3}\u{00F4}\u{00F5}\u{00F6}\u{00F8}\u{00F9}\u{00FA}\u{00FB}\u{00FC}\u{00FD}\u{00FF}\u{0152}\u{0153}\u{0160}\u{0161}\u{017D}\u{017E}"),
    ("Greek", "\u{0391}\u{0392}\u{0393}\u{0394}\u{0395}\u{0396}\u{0397}\u{0398}\u{0399}\u{039A}\u{039B}\u{039C}\u{039D}\u{039E}\u{039F}\u{03A0}\u{03A1}\u{03A3}\u{03A4}\u{03A5}\u{03A6}\u{03A7}\u{03A8}\u{03A9}\u{03B1}\u{03B2}\u{03B3}\u{03B4}\u{03B5}\u{03B6}\u{03B7}\u{03B8}\u{03B9}\u{03BA}\u{03BB}\u{03BC}\u{03BD}\u{03BE}\u{03BF}\u{03C0}\u{03C1}\u{03C3}\u{03C4}\u{03C5}\u{03C6}\u{03C7}\u{03C8}\u{03C9}"),
    ("Shapes", "\u{25A0}\u{25A1}\u{25AA}\u{25AB}\u{25B2}\u{25B3}\u{25BC}\u{25BD}\u{25C6}\u{25C7}\u{25CB}\u{25CF}\u{25CE}\u{25D0}\u{25D1}\u{2605}\u{2606}\u{2610}\u{2611}\u{2612}\u{2713}\u{2714}\u{2717}\u{2718}\u{2660}\u{2663}\u{2665}\u{2666}\u{2756}"),
];

// ------------------------------------------------------------------ emoji

const EMOJI: &[(&str, &str, &str)] = &[
    ("mood", "Smileys", "😀😃😄😁😆😅😂🤣😊😇🙂🙃😉😌😍🥰😘😗😙😚😋😛😝😜🤪🤨🧐🤓😎🥳😏😒😞😔😟😕🙁😣😖😫😩🥺😢😭😤😠😡🤯😳🥵🥶😱😨😰😥😓🤗🤔🤭🤫🤥😶😐😑😬🙄😯😦😧😮😲🥱😴🤤😪😵🤐🥴🤢🤮🤧😷🤒🤕"),
    ("waving_hand", "People", "👋🤚🖐✋🖖👌🤌🤏✌🤞🤟🤘🤙👈👉👆🖕👇☝👍👎✊👊🤛🤜👏🙌👐🤲🤝🙏✍💅🤳💪🦾🧠👀👁👅👄👶🧒👦👧🧑👱👨🧔👩🧓👴👵"),
    ("pets", "Animals & nature", "🐶🐱🐭🐹🐰🦊🐻🐼🐨🐯🦁🐮🐷🐸🐵🐔🐧🐦🐤🦆🦅🦉🦇🐺🐗🐴🦄🐝🐛🦋🐌🐞🐜🌵🎄🌲🌳🌴🌱🌿☘🍀🍁🍂🍃🌺🌻🌹🌷🌼🌸💐🌙⭐🌟✨⚡🔥🌈☀⛅☁❄☃🌊"),
    ("restaurant", "Food & drink", "🍏🍎🍐🍊🍋🍌🍉🍇🍓🫐🍈🍒🍑🥭🍍🥥🥝🍅🍆🥑🥦🥬🥒🌶🌽🥕🧄🧅🥔🍠🥐🥯🍞🥖🥨🧀🥚🍳🧈🥞🧇🥓🥩🍗🍖🌭🍔🍟🍕🥪🌮🌯🥗🍝🍜🍲🍣🍱🥟🍤🍙🍚🍘🍥🍦🍰🎂🍮🍭🍬🍫🍿🍩🍪☕🍵🍺🍷🥂🍹"),
    ("directions_car", "Travel & places", "🚗🚕🚙🚌🚎🏎🚓🚑🚒🚐🛻🚚🚛🚜🏍🛵🚲🛴🚨🚔🚍🚘🚖✈🛫🛬🚀🛸🚁⛵🚤🛳⛴🚢⚓🗺🗽🗼🏰🏯🏟🎡🎢🎠⛲⛱🏖🏝🏜🌋⛰🏔🗻🏕⛺🏠🏡🏘🏚🏗🏭🏢🏬🏣🏤🏥🏦🏨🏪🏫🏩💒🏛⛪🕌🕍"),
    ("sports_soccer", "Activities", "⚽🏀🏈⚾🥎🎾🏐🏉🥏🎱🪀🏓🏸🏒🏑🥍🏏🥅⛳🪁🏹🎣🤿🥊🥋🎽🛹🛼🛷⛸🥌🎿⛷🏂🪂🏋🤼🤸⛹🤺🤾🏌🏇🧘🏄🏊🤽🚣🧗🚵🚴🏆🥇🥈🥉🏅🎖🏵🎗🎫🎟🎪🎭🎨🎬🎤🎧🎼🎹🥁🎷🎺🎸🪕🎻🎲♟🎯🎳🎮🎰🧩"),
    ("lightbulb", "Objects", "⌚📱💻⌨🖥🖨🖱🖲💽💾💿📀📼📷📸📹🎥📽🎞📞☎📟📠📺📻🎙🎚🎛🧭⏱⏲⏰🕰⌛⏳📡🔋🔌💡🔦🕯🧯💸💵💴💶💷💰💳💎⚖🔧🔨⚒🛠⛏🔩⚙🧱⛓🧲🔫💣🧨🪓🔪🗡⚔🛡🚬⚰🏺🔮📿🧿💈⚗🔭🔬📝✏✒🖋🖊📌📍📎🖇📏📐✂🗃🗄🗑🔒🔓🔑🗝📚📖🔖🏷📰🗞📓📔📒📕📗📘📙"),
    ("emoji_symbols", "Symbols", "❤🧡💛💚💙💜🖤🤍🤎💔❣💕💞💓💗💖💘💝💟☮✝☪🕉☸✡🔯🕎☯☦🛐⛎♈♉♊♋♌♍♎♏♐♑♒♓🆔⚛🉑☢☣📴📳🈶🈚🈸🈺🈷✴🆚💮🉐㊙㊗🈴🈵🈹🈲🅰🅱🆎🆑🅾🆘❌⭕🛑⛔📛🚫💯💢♨🚷🚯🚳🚱🔞📵🚭❗❕❓❔‼⁉🔅🔆〽⚠🚸🔱⚜🔰♻✅🈯💹❇✳❎🌐💠Ⓜ🌀💤"),
    ("flag", "Flags", "🏁🚩🎌🏴🏳🏳️‍🌈🏴‍☠️🇺🇸🇬🇧🇨🇦🇦🇺🇩🇪🇫🇷🇪🇸🇮🇹🇯🇵🇰🇷🇨🇳🇮🇳🇧🇷🇲🇽🇳🇱🇸🇪🇳🇴🇫🇮🇩🇰🇮🇪🇵🇱🇵🇹🇬🇷🇹🇷🇺🇦🇿🇦🇳🇬🇰🇪🇪🇬🇦🇷🇨🇱🇨🇴🇵🇪🇳🇿🇸🇬🇹🇭🇻🇳🇵🇭🇮🇩🇲🇾"),
];

/// Emoji picker (Insert › Emoji), equation symbol menus and tab emoji chooser.
pub fn emoji_popup(app: &mut App, ctx: &egui::Context, pos: Pos2) -> Rect {
    let t = now(ctx);
    let mode = app.ui.emoji_cat;
    // equation symbol group
    if (100..200).contains(&mode) {
        let g = &crate::equation::GROUPS[(mode - 100).min(crate::equation::GROUPS.len() - 1)];
        let mut pick = None;
        let r = crate::ui_popup::surface(ctx, Id::unique("eq_syms"), pos, 300.0, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.set_width(296.0);
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                for (sym, cmd) in g.items {
                    let (r, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 4.0, HOVER());
                    }
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, *sym, egui::FontId::new(17.0, crate::fonts::FontKey::new("STIX Two Text", false, false).family()), TEXT());
                    tooltip_gc(ui, &resp);
                    tooltip(ui, &resp, cmd);
                    if resp.clicked() {
                        pick = Some((sym.to_string(), cmd.to_string()));
                    }
                }
            });
        });
        if let Some((sym, cmd)) = pick {
            if let Some(Dialog::Equation { src, .. }) = &mut app.ui.dialog {
                src.push_str(&cmd);
                src.push(' ');
            } else {
                let prefs = crate::editor::Prefs::default();
                app.ed.type_text(&sym, t, &prefs);
            }
            app.ui.popup = None;
        }
        return r;
    }
    let tab_emoji = mode >= 200;
    let cat = if tab_emoji { 0 } else { mode.min(EMOJI.len() - 1) };
    let mut pick: Option<String> = None;
    let w = 360.0;
    let r = crate::ui_popup::surface(ctx, Id::unique("emoji_pop"), pos, w, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for (i, (ic, name, _)) in EMOJI.iter().enumerate() {
                let sel = i == cat;
                if icon_button(ui, ic, name, sel, true).clicked() {
                    app.ui.emoji_cat = if tab_emoji { mode } else { i };
                    if tab_emoji {
                        ui.ctx().data_mut(|d| d.insert_temp(Id::unique("tab_emoji_cat"), i));
                    }
                }
            }
        });
        let cat = if tab_emoji { ui.ctx().data(|d| d.get_temp::<usize>(Id::unique("tab_emoji_cat"))).unwrap_or(0) } else { cat };
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            label_medium(ui, EMOJI[cat].1, 12.0, TEXT3());
        });
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.set_width(w - 12.0);
                ui.add_space(6.0);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let mut buf = String::new();
                let mut items = Vec::new();
                for g in unicode_segmentation::UnicodeSegmentation::graphemes(EMOJI[cat].2, true) {
                    buf.clear();
                    buf.push_str(g);
                    items.push(buf.clone());
                }
                for e in items {
                    let (r, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 6.0, HOVER());
                    }
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, &e, egui::FontId::proportional(22.0), TEXT());
                    if resp.clicked() {
                        pick = Some(e);
                    }
                }
            });
        });
        if tab_emoji {
            ui.add_space(4.0);
            if ui.add(egui::Label::new(egui::RichText::new("   Remove emoji").font(ui_font_medium(13.0)).color(ACCENT_DARK())).sense(Sense::click())).clicked() {
                pick = Some(String::new());
            }
            ui.add_space(4.0);
        }
    });
    if let Some(e) = pick {
        if tab_emoji {
            let ti = mode - 200;
            app.ed.begin(EditKind::Other, t);
            if let Some(tab) = app.ed.doc.tabs.get_mut(ti) {
                tab.emoji = if e.is_empty() { None } else { Some(e) };
            }
            app.ed.changed();
        } else {
            let prefs = crate::editor::Prefs::default();
            app.ed.type_text(&e, t, &prefs);
        }
        app.ui.popup = None;
    }
    r
}
