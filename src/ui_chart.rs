//! Chart editor: live preview + Setup (type, data grid) and Customize tabs.

use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, Ui};

use crate::app::{now, App};
use crate::chart::{ChartKind, ChartSpec, LegendPos, PieLabel, Series, PALETTE};
use crate::model::*;
use crate::theme::*;

fn color_row(ui: &mut Ui, id: Id, text: &str, c: &mut Rgb) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        label(ui, text, 13.0, TEXT2());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(56.0, 28.0), Sense::click());
            ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, OUTLINE()), egui::StrokeKind::Inside);
            ui.painter().rect_filled(Rect::from_center_size(pos2(r.left() + 18.0, r.center().y), vec2(18.0, 18.0)), 2.0, to_c32(*c));
            paint_icon(ui, pos2(r.right() - 14.0, r.center().y), "arrow_drop_down", 18.0, TEXT2());
            let open_id = id.with("open");
            let mut open = ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
            if resp.clicked() {
                open = !open;
            }
            if open {
                let rr = crate::ui_popup::surface(ui.ctx(), id.with("pop"), r.left_bottom() + vec2(-170.0, 4.0), 226.0, |ui| {
                    for (ri, rowc) in COLOR_GRID.iter().enumerate() {
                        let (rw, _) = ui.allocate_exact_size(vec2(226.0, 21.0), Sense::hover());
                        for (ci, v) in rowc.iter().enumerate() {
                            let cr = Rect::from_center_size(pos2(rw.left() + 12.0 + ci as f32 * 21.0 + 10.0, rw.center().y), vec2(17.0, 17.0));
                            let resp = ui.interact(cr, id.with((ri, ci)), Sense::click());
                            ui.painter().circle_filled(cr.center(), 8.5, to_c32(rgb_u32(*v)));
                            if *v == 0xFFFFFF {
                                ui.painter().circle_stroke(cr.center(), 8.5, Stroke::new(1.0, LIGHT_DIVIDER()));
                            }
                            if resp.clicked() {
                                *c = rgb_u32(*v);
                                changed = true;
                                open = false;
                            }
                        }
                    }
                });
                if crate::ui_popup::pressed_outside(ui.ctx(), &[rr], r) {
                    open = false;
                }
            }
            ui.data_mut(|d| d.insert_temp(open_id, open));
        });
    });
    changed
}

fn grid(ui: &mut Ui, spec: &mut ChartSpec) -> bool {
    let mut changed = false;
    let ncols = spec.series.len();
    let cw = 92.0;
    egui::ScrollArea::both().max_height(260.0).id_salt("chart_grid").show(ui, |ui| {
        egui::Grid::new("chart_data").spacing(vec2(2.0, 2.0)).show(ui, |ui| {
            // header row
            let (r, _) = ui.allocate_exact_size(vec2(cw, 26.0), Sense::hover());
            ui.painter().rect_filled(r, 0.0, themed(Color32::from_gray(240), Color32::from_rgb(0x2E, 0x2E, 0x36)));
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "Label", ui_font_medium(12.0), TEXT2());
            for s in spec.series.iter_mut() {
                let resp = ui.add_sized(vec2(cw, 26.0), egui::TextEdit::singleline(&mut s.name).font(ui_font_medium(12.0)).background_color(themed(Color32::from_gray(240), Color32::from_rgb(0x2E, 0x2E, 0x36))));
                changed |= resp.changed();
            }
            ui.end_row();
            for ri in 0..spec.categories.len() {
                let resp = ui.add_sized(vec2(cw, 26.0), egui::TextEdit::singleline(&mut spec.categories[ri]).font(ui_font(12.0)));
                changed |= resp.changed();
                for (si, s) in spec.series.iter_mut().enumerate() {
                    while s.values.len() <= ri {
                        s.values.push(0.0);
                    }
                    // keyed by position: renaming the series must not drop a half-typed value
                    let id = Id::unique(("cell_txt", ri, si));
                    let mut txt = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| crate::chart::fmt_value(s.values[ri]).replace(',', ""));
                    let resp = ui.add_sized(vec2(cw, 26.0), egui::TextEdit::singleline(&mut txt).font(ui_font(12.0)).align(egui::Align2::RIGHT_CENTER));
                    if resp.changed() {
                        if let Ok(v) = txt.trim().replace(',', "").parse::<f64>() {
                            if v.is_finite() && v.abs() <= crate::chart::MAX_VALUE {
                                s.values[ri] = v;
                                changed = true;
                            }
                        }
                    }
                    if resp.has_focus() {
                        ui.data_mut(|d| d.insert_temp(id, txt));
                    } else {
                        ui.data_mut(|d| d.remove::<String>(id));
                    }
                }
                ui.end_row();
            }
        });
    });
    let _ = ncols;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if outlined_button(ui, "Row", Some("add")).clicked() {
            spec.categories.push(format!("Item {}", spec.categories.len() + 1));
            for s in &mut spec.series {
                s.values.push(0.0);
            }
            changed = true;
        }
        if outlined_button(ui, "Row", Some("remove")).clicked() && spec.categories.len() > 1 {
            spec.categories.pop();
            for s in &mut spec.series {
                s.values.pop();
            }
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        if spec.kind != ChartKind::Pie && outlined_button(ui, "Series", Some("add")).clicked() {
            let n = spec.series.len();
            spec.series.push(Series { name: format!("Series {}", n + 1), values: vec![0.0; spec.categories.len()], color: PALETTE[n % PALETTE.len()] });
            changed = true;
        }
        if spec.series.len() > 1 && outlined_button(ui, "Series", Some("remove")).clicked() {
            spec.series.pop();
            changed = true;
        }
    });
    changed
}

/// Returns Some(true) to insert/update, Some(false) to cancel.
pub fn show(app: &mut App, ctx: &egui::Context, spec: &mut ChartSpec, tab: &mut usize, rev: &mut u64, editing: bool) -> Option<bool> {
    let screen = ctx.content_rect();
    let size = vec2((screen.width() - 80.0).min(1080.0), (screen.height() - 80.0).min(680.0));
    let rect = Rect::from_center_size(screen.center(), size);
    let mut result = None;
    egui::Area::new(Id::unique("chart_dim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(100));
    });
    egui::Area::new(Id::unique("chart_dlg")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        ui.set_min_size(size);
        ui.set_max_size(size);
        let p = ui.painter().clone();
        shadow(&p, rect, 8.0);
        p.rect_filled(rect, 8.0, SURFACE());
        p.text(pos2(rect.left() + 24.0, rect.top() + 30.0), Align2::LEFT_CENTER, if editing { "Edit chart" } else { "Insert chart" }, ui_font(20.0), TEXT());
        let side_w = 360.0;
        // preview
        let pr = Rect::from_min_max(pos2(rect.left() + 24.0, rect.top() + 64.0), pos2(rect.right() - side_w - 24.0, rect.bottom() - 72.0));
        p.rect_filled(pr, 4.0, themed(Color32::from_gray(246), Color32::from_rgb(0x1D, 0x1D, 0x23)));
        let aspect = 0.62;
        let pw = pr.width().min(pr.height() / aspect) - 24.0;
        let img_r = Rect::from_center_size(pr.center(), vec2(pw, pw * aspect));
        let need = app.ui.chart_tex.as_ref().map(|(k, _)| *k != *rev).unwrap_or(true);
        if need {
            let ppp = ctx.pixels_per_point();
            let pm = spec.render((img_r.width() * ppp) as u32, (img_r.height() * ppp) as u32);
            let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
            app.ui.chart_tex = Some((*rev, ctx.load_texture("chart_preview", img, egui::TextureOptions::LINEAR)));
        }
        if let Some((_, h)) = &app.ui.chart_tex {
            shadow(&p, img_r, 2.0);
            p.image(h.id(), img_r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        // side panel
        let sr = Rect::from_min_max(pos2(rect.right() - side_w, rect.top() + 56.0), pos2(rect.right() - 16.0, rect.bottom() - 72.0));
        let mut side = ui.new_child(egui::UiBuilder::new().max_rect(sr).layout(egui::Layout::top_down(egui::Align::Min)));
        side.horizontal(|ui| {
            for (i, l) in ["Setup", "Customize"].iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(110.0, 40.0), Sense::click());
                let sel = *tab == i;
                ui.painter().text(r.center(), Align2::CENTER_CENTER, *l, ui_font_medium(14.0), if sel { ACCENT_DARK() } else { TEXT2() });
                if sel {
                    ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + 16.0, r.bottom() - 3.0), pos2(r.right() - 16.0, r.bottom())), 2.0, ACCENT());
                }
                if resp.clicked() {
                    *tab = i;
                }
            }
        });
        let y = side.cursor().top();
        side.painter().line_segment([pos2(sr.left(), y), pos2(sr.right(), y)], Stroke::new(1.0, LIGHT_DIVIDER()));
        side.add_space(12.0);
        let mut changed = false;
        egui::ScrollArea::vertical().id_salt("chart_side").auto_shrink([false, false]).show(&mut side, |ui| {
            ui.set_width(sr.width() - 16.0);
            if *tab == 0 {
                label(ui, "Chart type", 12.0, TEXT3());
                let kinds = [ChartKind::Column, ChartKind::Bar, ChartKind::Line, ChartKind::Pie];
                let names: Vec<String> = kinds.iter().map(|k| k.name().to_string()).collect();
                if let Some(i) = select(ui, Id::unique("chart_kind"), spec.kind.name(), &names, sr.width() - 24.0) {
                    let was_pie = spec.kind == ChartKind::Pie;
                    spec.kind = kinds[i];
                    if spec.kind == ChartKind::Pie && !was_pie {
                        spec.series.truncate(1);
                        spec.legend = LegendPos::Labeled;
                    } else if was_pie && spec.kind != ChartKind::Pie {
                        spec.legend = LegendPos::Bottom;
                    }
                    changed = true;
                }
                ui.add_space(8.0);
                if spec.kind != ChartKind::Pie {
                    changed |= checkbox(ui, &mut spec.stacked, "Stacking").changed();
                }
                ui.add_space(10.0);
                label_medium(ui, "Data", 14.0, TEXT());
                ui.add_space(4.0);
                changed |= grid(ui, spec);
            } else {
                ui.collapsing(egui::RichText::new("Chart style").font(ui_font_medium(14.0)), |ui| {
                    changed |= color_row(ui, Id::unique("c_bg"), "Background color", &mut spec.background);
                    let mut bc = spec.border.unwrap_or(Rgb(0xDA, 0xDC, 0xE0));
                    let mut has_b = spec.border.is_some();
                    if checkbox(ui, &mut has_b, "Chart border").changed() {
                        spec.border = if has_b { Some(bc) } else { None };
                        changed = true;
                    }
                    if has_b && color_row(ui, Id::unique("c_border"), "Border color", &mut bc) {
                        spec.border = Some(bc);
                        changed = true;
                    }
                    let fams: Vec<String> = crate::fonts::FAMILIES.iter().map(|s| s.to_string()).collect();
                    label(ui, "Font", 12.0, TEXT3());
                    if let Some(i) = select(ui, Id::unique("c_font"), &spec.font, &fams, 220.0) {
                        spec.font = fams[i].clone();
                        changed = true;
                    }
                    changed |= checkbox(ui, &mut spec.maximize, "Maximize").changed();
                    if spec.kind == ChartKind::Pie {
                        changed |= checkbox(ui, &mut spec.three_d, "3D").changed();
                    }
                });
                ui.collapsing(egui::RichText::new("Chart & axis titles").font(ui_font_medium(14.0)), |ui| {
                    label(ui, "Title text", 12.0, TEXT3());
                    changed |= text_field(ui, &mut spec.title, 300.0, "Chart title").changed();
                    label(ui, "Subtitle", 12.0, TEXT3());
                    changed |= text_field(ui, &mut spec.subtitle, 300.0, "Subtitle").changed();
                    ui.horizontal(|ui| {
                        label(ui, "Size", 12.0, TEXT3());
                        changed |= ui.add(egui::DragValue::new(&mut spec.title_size).range(8.0..=36.0)).changed();
                        changed |= checkbox(ui, &mut spec.title_bold, "Bold").changed();
                        changed |= checkbox(ui, &mut spec.title_italic, "Italic").changed();
                    });
                    changed |= color_row(ui, Id::unique("c_title"), "Title color", &mut spec.title_color);
                    if spec.kind != ChartKind::Pie {
                        label(ui, "Horizontal axis title", 12.0, TEXT3());
                        changed |= text_field(ui, &mut spec.x_title, 300.0, "").changed();
                        label(ui, "Vertical axis title", 12.0, TEXT3());
                        changed |= text_field(ui, &mut spec.y_title, 300.0, "").changed();
                    }
                });
                if spec.kind == ChartKind::Pie {
                    ui.collapsing(egui::RichText::new("Pie chart").font(ui_font_medium(14.0)), |ui| {
                        let holes = [0.0f32, 0.25, 0.5, 0.75];
                        let names: Vec<String> = ["None", "25%", "50%", "75%"].iter().map(|s| s.to_string()).collect();
                        let cur = holes.iter().position(|h| (h - spec.donut).abs() < 0.01).unwrap_or(0);
                        label(ui, "Donut hole", 12.0, TEXT3());
                        if let Some(i) = select(ui, Id::unique("c_donut"), &names[cur], &names, 200.0) {
                            spec.donut = holes[i];
                            changed = true;
                        }
                        let labels = [PieLabel::None, PieLabel::Label, PieLabel::Value, PieLabel::Percentage, PieLabel::ValueAndPercentage];
                        let lnames: Vec<String> = ["None", "Label", "Value", "Percentage", "Value and percentage"].iter().map(|s| s.to_string()).collect();
                        let cur = labels.iter().position(|l| *l == spec.pie_label).unwrap_or(3);
                        label(ui, "Slice label", 12.0, TEXT3());
                        if let Some(i) = select(ui, Id::unique("c_plabel"), &lnames[cur], &lnames, 200.0) {
                            spec.pie_label = labels[i];
                            changed = true;
                        }
                        for i in 0..spec.categories.len() {
                            let mut c = spec.slice_color(i);
                            if color_row(ui, Id::unique(("c_slice", i)), &spec.categories[i].clone(), &mut c) {
                                while spec.slice_colors.len() <= i {
                                    spec.slice_colors.push(PALETTE[spec.slice_colors.len() % PALETTE.len()]);
                                }
                                spec.slice_colors[i] = c;
                                changed = true;
                            }
                            while spec.slice_distance.len() <= i {
                                spec.slice_distance.push(0.0);
                            }
                            let mut d = spec.slice_distance[i] * 100.0;
                            ui.horizontal(|ui| {
                                label(ui, "Distance from center", 12.0, TEXT3());
                                if ui.add(egui::Slider::new(&mut d, 0.0..=50.0).show_value(false)).changed() {
                                    spec.slice_distance[i] = d / 100.0;
                                    changed = true;
                                }
                            });
                        }
                    });
                } else {
                    ui.collapsing(egui::RichText::new("Series").font(ui_font_medium(14.0)), |ui| {
                        for (i, s) in spec.series.iter_mut().enumerate() {
                            let name = s.name.clone();
                            changed |= color_row(ui, Id::unique(("c_series", i)), &name, &mut s.color);
                        }
                    });
                    ui.collapsing(egui::RichText::new("Gridlines").font(ui_font_medium(14.0)), |ui| {
                        changed |= checkbox(ui, &mut spec.gridlines, "Major gridlines").changed();
                    });
                }
                ui.collapsing(egui::RichText::new("Legend").font(ui_font_medium(14.0)), |ui| {
                    let pos = [LegendPos::None, LegendPos::Top, LegendPos::Bottom, LegendPos::Right, LegendPos::Left, LegendPos::Labeled];
                    let names: Vec<String> = ["None", "Top", "Bottom", "Right", "Left", "Labeled"].iter().map(|s| s.to_string()).collect();
                    let cur = pos.iter().position(|p| *p == spec.legend).unwrap_or(2);
                    if let Some(i) = select(ui, Id::unique("c_legend"), &names[cur], &names, 200.0) {
                        spec.legend = pos[i];
                        changed = true;
                    }
                    ui.horizontal(|ui| {
                        changed |= checkbox(ui, &mut spec.label_bold, "Bold").changed();
                        changed |= checkbox(ui, &mut spec.label_italic, "Italic").changed();
                    });
                    changed |= color_row(ui, Id::unique("c_text"), "Text color", &mut spec.text_color);
                });
            }
        });
        if changed {
            *rev += 1;
        }
        // footer
        let fr = Rect::from_min_max(pos2(rect.left() + 24.0, rect.bottom() - 60.0), pos2(rect.right() - 24.0, rect.bottom() - 16.0));
        let mut foot = ui.new_child(egui::UiBuilder::new().max_rect(fr).layout(egui::Layout::right_to_left(egui::Align::Center)));
        if pill_button(&mut foot, if editing { "Update" } else { "Insert" }, true, true).clicked() {
            result = Some(true);
        }
        if pill_button(&mut foot, "Cancel", false, true).clicked() {
            result = Some(false);
        }
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        result = Some(false);
    }
    result
}

pub fn commit(app: &mut App, ctx: &egui::Context, spec: &ChartSpec, at: Option<Pos>) {
    let t = now(ctx);
    let (w, h) = (432.0f32, 267.0f32);
    let pm = spec.render((w * 2.0) as u32, (h * 2.0) as u32);
    let png = crate::raster::to_png(&pm);
    let Some((key, _, _)) = app.ed.doc.add_image(png) else { return };
    let spec = spec.clone();
    match at {
        Some(pos) => {
            app.ed.sel_image = Some(pos);
            app.ed.update_image(t, move |img| {
                img.key = key.clone();
                img.source = ImageSource::Chart(spec.clone());
            });
        }
        None => {
            let mut obj = ImageObj::new(key, w, h);
            obj.source = ImageSource::Chart(spec);
            app.ed.insert_run(Run::object(Inline::Image(obj), CharProps::default()), t);
        }
    }
}
