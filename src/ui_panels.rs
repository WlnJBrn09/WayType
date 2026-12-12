//! Right-hand side panels (Image options, Citations, Table of contents, Building blocks,
//! Watermark, Comments, Suggestions).

use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, Ui};

use crate::actions::Action;
use crate::app::{now, App, ColorTarget, Dialog, Side};
use crate::editor::EditKind;
use crate::model::*;
use crate::theme::*;

fn panel_header(ui: &mut Ui, title: &str) -> bool {
    let mut close = false;
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        label(ui, title, 18.0, TEXT());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(12.0);
            if icon_button(ui, "close", "Close", false, true).clicked() {
                close = true;
            }
        });
    });
    ui.add_space(10.0);
    close
}

fn section(ui: &mut Ui, id: &str, title: &str, icon_name: &str, default_open: bool, add: impl FnOnce(&mut Ui)) {
    let sid = Id::unique(("panel_sec", id));
    let mut open = ui.data(|d| d.get_temp::<bool>(sid)).unwrap_or(default_open);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 0.0, HOVER());
    }
    paint_icon(ui, pos2(r.left() + 32.0, r.center().y), icon_name, 20.0, TEXT2());
    ui.painter().text(pos2(r.left() + 56.0, r.center().y), Align2::LEFT_CENTER, title, ui_font_medium(14.0), TEXT());
    paint_icon(ui, pos2(r.right() - 28.0, r.center().y), if open { "expand_less" } else { "expand_more" }, 22.0, TEXT2());
    if resp.clicked() {
        open = !open;
    }
    ui.data_mut(|d| d.insert_temp(sid, open));
    if open {
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - 24.0);
                add(ui);
            });
        });
        ui.add_space(10.0);
    }
    let y = ui.cursor().top();
    ui.painter().line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(1.0, LIGHT_DIVIDER()));
}

/// Slider row with label and value.
fn slider(ui: &mut Ui, text: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str) -> egui::Response {
    ui.horizontal(|ui| {
        label(ui, text, 13.0, TEXT2());
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = ui.available_width() - 70.0;
        ui.add(egui::Slider::new(v, range).show_value(false).trailing_fill(true))
            .union(ui.label(egui::RichText::new(format!("{:.0}{suffix}", *v)).font(ui_font(13.0)).color(TEXT2())))
    })
    .inner
}

pub fn show(app: &mut App, ui: &mut Ui, side: Side) {
    let r = ui.max_rect();
    ui.painter().rect_filled(r, 0.0, SURFACE());
    ui.painter().line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0, LIGHT_DIVIDER()));
    let title = match &side {
        Side::ImageOptions => "Image options",
        Side::Citations { .. } => "Citations",
        Side::Toc => "Table of contents",
        Side::BuildingBlocks => "Building blocks",
        Side::Watermark { .. } => "Watermark",
        Side::Comments => "All comments",
        Side::Suggestions => "Suggested edits",
    };
    if panel_header(ui, title) {
        app.ui.side = None;
        return;
    }
    // Viewing mode: panels that change the document are shown but can't be used
    // (the comment list stays usable for navigation; its edit controls check the mode).
    let ro = app.ed.readonly();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match side {
        Side::ImageOptions => {
            ui.add_enabled_ui(!ro, |ui| image_options(app, ui));
        }
        Side::Citations { form, editing } => {
            ui.add_enabled_ui(!ro, |ui| citations(app, ui, form, editing));
        }
        Side::Toc => {
            ui.add_enabled_ui(!ro, |ui| toc_panel(app, ui));
        }
        Side::BuildingBlocks => {
            ui.add_enabled_ui(!ro, |ui| blocks_panel(app, ui));
        }
        Side::Watermark { image } => {
            ui.add_enabled_ui(!ro, |ui| watermark(app, ui, image));
        }
        Side::Comments => comments(app, ui),
        Side::Suggestions => suggestions(app, ui),
    });
}

// ------------------------------------------------------------------ image options

fn image_options(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let t = now(&ctx);
    let Some(img) = app.ed.selected_image_obj() else {
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            label(ui, "Select an image to see its options.", 14.0, TEXT3());
        });
        return;
    };
    let mut m = img.clone();
    section(ui, "size", "Size & Rotation", "photo_size_select_large", true, |ui| {
        let mut w = m.width / 72.0;
        let mut h = m.height / 72.0;
        let mut lock = ui.data(|d| d.get_temp::<bool>(Id::unique("lock_ratio"))).unwrap_or(true);
        ui.horizontal(|ui| {
            label(ui, "Width", 13.0, TEXT2());
            let rw = ui.add(egui::DragValue::new(&mut w).speed(0.01).range(0.1..=22.0).suffix("\"").max_decimals(2));
            label(ui, "Height", 13.0, TEXT2());
            let rh = ui.add(egui::DragValue::new(&mut h).speed(0.01).range(0.1..=22.0).suffix("\"").max_decimals(2));
            if rw.changed() {
                if lock {
                    h = w * img.height / img.width.max(0.01);
                }
            }
            if rh.changed() && lock {
                w = h * img.width / img.height.max(0.01);
            }
        });
        checkbox(ui, &mut lock, "Lock aspect ratio");
        ui.data_mut(|d| d.insert_temp(Id::unique("lock_ratio"), lock));
        m.width = w * 72.0;
        m.height = h * 72.0;
        ui.add_space(6.0);
        slider(ui, "Angle", &mut m.rotation, 0.0..=360.0, "\u{00B0}");
        ui.horizontal(|ui| {
            if outlined_button(ui, "Rotate 90\u{00B0}", Some("rotate_right")).clicked() {
                m.rotation = (m.rotation + 90.0) % 360.0;
            }
        });
        ui.add_space(6.0);
        label(ui, "Crop (%)", 13.0, TEXT2());
        ui.horizontal(|ui| {
            for (i, n) in ["L", "T", "R", "B"].iter().enumerate() {
                label(ui, n, 12.0, TEXT3());
                let mut v = m.crop[i] * 100.0;
                if ui.add(egui::DragValue::new(&mut v).range(0.0..=45.0).speed(0.5).max_decimals(0)).changed() {
                    m.crop[i] = v / 100.0;
                }
            }
        });
    });
    section(ui, "wrap", "Text wrapping", "wrap_text", true, |ui| {
        for (wv, l) in [(Wrap::Inline, "In line with text"), (Wrap::WrapText, "Wrap text"), (Wrap::BreakText, "Break text"), (Wrap::Behind, "Behind text"), (Wrap::InFront, "In front of text")] {
            if radio(ui, m.wrap == wv, l).clicked() {
                m.wrap = wv;
                if wv == Wrap::Inline {
                    m.offset = (0.0, 0.0);
                }
            }
        }
        if m.wrap == Wrap::WrapText || m.wrap == Wrap::BreakText {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                label(ui, "Margin from text", 13.0, TEXT2());
                let mut mm = m.margin / 72.0;
                if ui.add(egui::DragValue::new(&mut mm).range(0.0..=2.0).speed(0.01).suffix("\"").max_decimals(2)).changed() {
                    m.margin = mm * 72.0;
                }
            });
        }
    });
    section(ui, "pos", "Position", "open_with", false, |ui| {
        if m.wrap == Wrap::Inline {
            label(ui, "Position options are available when the image isn't in line with text.", 13.0, TEXT3());
        } else {
            ui.horizontal(|ui| {
                let (mut x, mut y) = (m.offset.0 / 72.0, m.offset.1 / 72.0);
                label(ui, "X", 13.0, TEXT2());
                ui.add(egui::DragValue::new(&mut x).speed(0.01).suffix("\"").max_decimals(2));
                label(ui, "Y", 13.0, TEXT2());
                ui.add(egui::DragValue::new(&mut y).speed(0.01).suffix("\"").max_decimals(2));
                m.offset = (x * 72.0, y * 72.0);
            });
        }
    });
    section(ui, "recolor", "Recolor", "palette", false, |ui| {
        let opts: [(Recolor, &str); 9] = [
            (Recolor::None, "No recolor"),
            (Recolor::Grayscale, "Grayscale"),
            (Recolor::Sepia, "Sepia"),
            (Recolor::Light(Rgb(0x5A, 0x4F, 0xE0)), "Light 1"),
            (Recolor::Light(Rgb(0xEA, 0x43, 0x35)), "Light 2"),
            (Recolor::Light(Rgb(0x34, 0xA8, 0x53)), "Light 3"),
            (Recolor::Dark(Rgb(0x5A, 0x4F, 0xE0)), "Dark 1"),
            (Recolor::Dark(Rgb(0xEA, 0x43, 0x35)), "Dark 2"),
            (Recolor::Dark(Rgb(0x34, 0xA8, 0x53)), "Dark 3"),
        ];
        let names: Vec<String> = opts.iter().map(|o| o.1.to_string()).collect();
        let cur = opts.iter().find(|o| o.0 == m.recolor).map(|o| o.1).unwrap_or("Custom");
        if let Some(i) = select(ui, Id::unique("recolor_sel"), cur, &names, 260.0) {
            m.recolor = opts[i].0;
        }
    });
    section(ui, "adjust", "Adjustments", "tune", false, |ui| {
        let mut tr = (1.0 - m.opacity) * 100.0;
        if slider(ui, "Transparency", &mut tr, 0.0..=100.0, "%").changed() {
            m.opacity = 1.0 - tr / 100.0;
        }
        let mut b = m.brightness * 100.0;
        if slider(ui, "Brightness", &mut b, -100.0..=100.0, "").changed() {
            m.brightness = b / 100.0;
        }
        let mut c = m.contrast * 100.0;
        if slider(ui, "Contrast", &mut c, -100.0..=100.0, "").changed() {
            m.contrast = c / 100.0;
        }
        ui.add_space(6.0);
        if outlined_button(ui, "Reset", Some("restart_alt")).clicked() {
            m.opacity = 1.0;
            m.brightness = 0.0;
            m.contrast = 0.0;
            m.recolor = Recolor::None;
        }
    });
    section(ui, "alt", "Alt text", "short_text", false, |ui| {
        label(ui, "Description", 13.0, TEXT2());
        ui.add(egui::TextEdit::multiline(&mut m.alt_text).desired_width(ui.available_width()).desired_rows(3).font(ui_font(14.0)));
    });
    if m != img {
        let nm = m.clone();
        app.ed.adjust_image(t, move |i| *i = nm.clone());
    }
}

// ------------------------------------------------------------------ citations

fn citations(app: &mut App, ui: &mut Ui, form: Option<Box<CitationSource>>, editing: Option<u32>) {
    let ctx = ui.ctx().clone();
    let t = now(&ctx);
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        let fmts = [CitationFormat::Mla, CitationFormat::Apa, CitationFormat::Chicago];
        let names: Vec<String> = ["MLA (9th ed.)", "APA (7th ed.)", "Chicago (17th ed. author-date)"].iter().map(|s| s.to_string()).collect();
        let cur = fmts.iter().position(|f| *f == app.ed.doc.citation_format).unwrap_or(0);
        if let Some(i) = select(ui, Id::unique("cite_fmt"), &names[cur], &names, 296.0) {
            app.ed.begin(EditKind::Other, t);
            app.ed.doc.citation_format = fmts[i];
            app.ed.changed();
        }
    });
    ui.add_space(10.0);
    if let Some(mut f) = form {
        // source form
        let mut save = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.vertical(|ui| {
                let w = 296.0;
                label(ui, "Source type", 12.0, TEXT3());
                let kinds: Vec<String> = crate::citations::KINDS.iter().map(|s| s.to_string()).collect();
                if let Some(i) = select(ui, Id::unique("cite_kind"), &f.kind, &kinds, w) {
                    f.kind = kinds[i].clone();
                }
                ui.add_space(8.0);
                label(ui, "Contributors", 12.0, TEXT3());
                let mut remove = None;
                for (i, (first, last)) in f.contributors.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        text_field(ui, first, 120.0, "First name");
                        text_field(ui, last, 120.0, "Last name");
                        if icon_button(ui, "close", "Remove", false, true).clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    f.contributors.remove(i);
                }
                if ui.add(egui::Label::new(egui::RichText::new("+ Add contributor").font(ui_font_medium(13.0)).color(ACCENT_DARK())).sense(Sense::click())).clicked() {
                    f.contributors.push((String::new(), String::new()));
                }
                ui.add_space(8.0);
                let fields: Vec<(&str, &mut String)> = vec![
                    ("Title", &mut f.title),
                    (if f.kind == "Website" { "Website name" } else { "Journal / container" }, &mut f.container),
                    ("Publisher", &mut f.publisher),
                    ("URL", &mut f.url),
                    ("Date published", &mut f.published),
                    ("Date accessed", &mut f.accessed),
                    ("Volume", &mut f.volume),
                    ("Issue", &mut f.issue),
                    ("Pages", &mut f.pages),
                    ("City", &mut f.city),
                ];
                for (l, v) in fields {
                    text_field(ui, v, w, l);
                    ui.add_space(4.0);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if pill_button(ui, "Add citation source", true, !f.title.trim().is_empty()).clicked() {
                        save = true;
                    }
                    if pill_button(ui, "Cancel", false, true).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if save {
            app.ed.begin(EditKind::Other, t);
            match editing {
                Some(id) => {
                    if let Some(s) = app.ed.doc.citations.iter_mut().find(|s| s.id == id) {
                        *s = (*f).clone();
                    }
                }
                None => {
                    let mut s = (*f).clone();
                    s.id = app.ed.doc.citations.iter().map(|s| s.id).max().unwrap_or(0) + 1;
                    app.ed.doc.citations.push(s);
                }
            }
            app.ed.changed();
            app.ui.side = Some(Side::Citations { form: None, editing: None });
        } else if cancel {
            app.ui.side = Some(Side::Citations { form: None, editing: None });
        } else {
            app.ui.side = Some(Side::Citations { form: Some(f), editing });
        }
        return;
    }
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        if outlined_button(ui, "Add citation source", Some("add")).clicked() {
            let src = CitationSource { kind: "Website".into(), contributors: vec![(String::new(), String::new())], accessed: chrono::Local::now().format("%-d %b. %Y").to_string(), ..Default::default() };
            app.ui.side = Some(Side::Citations { form: Some(Box::new(src)), editing: None });
        }
    });
    ui.add_space(12.0);
    let fmt = app.ed.doc.citation_format;
    let srcs = app.ed.doc.citations.clone();
    if srcs.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.vertical(|ui| {
                label_medium(ui, "No sources yet", 14.0, TEXT());
                ui.add(egui::Label::new(egui::RichText::new("Add sources to cite them in your document, then insert a bibliography.").font(ui_font(13.0)).color(TEXT3())).wrap());
            });
        });
    }
    for s in &srcs {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 0.0, HOVER());
        }
        let who = s.contributors.first().map(|c| format!("{} {}", c.0, c.1)).unwrap_or_default();
        ui.painter().with_clip_rect(r).text(pos2(r.left() + 20.0, r.top() + 18.0), Align2::LEFT_CENTER, &s.title, ui_font_medium(14.0), TEXT());
        ui.painter().with_clip_rect(r).text(pos2(r.left() + 20.0, r.top() + 38.0), Align2::LEFT_CENTER, format!("{} \u{00B7} {}", s.kind, who.trim()), ui_font(12.0), TEXT3());
        let cite_r = Rect::from_min_size(pos2(r.left() + 20.0, r.top() + 48.0), vec2(48.0, 20.0));
        let cresp = ui.interact(cite_r, Id::unique(("cite", s.id)), Sense::click());
        ui.painter().text(cite_r.left_center(), Align2::LEFT_CENTER, "Cite", ui_font_medium(13.0), if cresp.hovered() { ACCENT() } else { ACCENT_DARK() });
        let edit_r = Rect::from_min_size(pos2(r.left() + 70.0, r.top() + 48.0), vec2(40.0, 20.0));
        let eresp = ui.interact(edit_r, Id::unique(("cite_edit", s.id)), Sense::click());
        ui.painter().text(edit_r.left_center(), Align2::LEFT_CENTER, "Edit", ui_font_medium(13.0), if eresp.hovered() { ACCENT() } else { ACCENT_DARK() });
        let del_r = Rect::from_min_size(pos2(r.left() + 116.0, r.top() + 48.0), vec2(50.0, 20.0));
        let dresp = ui.interact(del_r, Id::unique(("cite_del", s.id)), Sense::click());
        ui.painter().text(del_r.left_center(), Align2::LEFT_CENTER, "Delete", ui_font_medium(13.0), if dresp.hovered() { ERROR_RED } else { TEXT3() });
        if cresp.clicked() {
            let txt = crate::citations::in_text(s, fmt, "");
            app.ed.begin(EditKind::Other, t);
            let at = app.ed.delete_selection();
            if let Some(b) = app.ed.blocks_mut(at.story) {
                if let Some(p) = para_in_mut(b, at.p) {
                    // a space before the citation if needed
                    let prev = p.plain_text().chars().nth(at.off.saturating_sub(1));
                    let t2 = if at.off > 0 && prev.map(|c| !c.is_whitespace()).unwrap_or(false) { format!(" {txt}") } else { txt.clone() };
                    let props = p.run_at(at.off).map(|r| r.props.clone()).unwrap_or_default();
                    let n = t2.chars().count();
                    crate::model::ops::para_insert_runs(p, at.off, vec![Run::text(t2, props)]);
                    app.ed.sel = Selection::caret(Pos { off: at.off + n, ..at });
                }
            }
            app.ed.changed();
        }
        if eresp.clicked() {
            app.ui.side = Some(Side::Citations { form: Some(Box::new(s.clone())), editing: Some(s.id) });
        }
        if dresp.clicked() {
            app.ed.begin(EditKind::Other, t);
            app.ed.doc.citations.retain(|x| x.id != s.id);
            app.ed.changed();
        }
    }
    if !srcs.is_empty() {
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            let name = match fmt {
                CitationFormat::Mla => "Insert works cited",
                CitationFormat::Apa => "Insert references",
                CitationFormat::Chicago => "Insert bibliography",
            };
            if pill_button(ui, name, true, !app.ed.readonly()).clicked() {
                let blocks = crate::citations::bibliography(&app.ed.doc);
                app.ed.paste_fragment(blocks, t);
            }
        });
    }
}

// ------------------------------------------------------------------ table of contents

fn toc_panel(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let t = now(&ctx);
    let toc_bi = app.ed.sel_toc.or_else(|| app.ed.tab().blocks.iter().position(|b| matches!(b, Block::Toc(_))));
    let Some(bi) = toc_bi else {
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.vertical(|ui| {
                label(ui, "This document has no table of contents.", 14.0, TEXT3());
                ui.add_space(8.0);
                if pill_button(ui, "Insert table of contents", true, true).clicked() {
                    app.run(&ctx, Action::InsertToc(1));
                }
            });
        });
        return;
    };
    let Some(Block::Toc(toc)) = app.ed.tab().blocks.get(bi).cloned() else { return };
    let mut m = toc.clone();
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        ui.vertical(|ui| {
            label_medium(ui, "Formatting", 14.0, TEXT());
            ui.add_space(4.0);
            for (st, l) in [(TocStyle::PlainNumbers, "Plain text"), (TocStyle::Dotted, "Dotted"), (TocStyle::Links, "With blue links")] {
                if radio(ui, m.style == st, l).clicked() && m.style != st {
                    m.style = st;
                    // each style starts from its usual options
                    m.show_numbers = st != TocStyle::Links;
                    m.show_links = true;
                }
            }
            ui.add_space(10.0);
            checkbox(ui, &mut m.show_numbers, "Show page numbers");
            checkbox(ui, &mut m.show_links, "Use links");
            ui.add_space(10.0);
            label_medium(ui, "Levels", 14.0, TEXT());
            let names: Vec<String> = (1..=6).map(|i| format!("{i}")).collect();
            if let Some(i) = select(ui, Id::unique("toc_levels"), &m.levels.to_string(), &names, 120.0) {
                m.levels = i as u8 + 1;
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if outlined_button(ui, "Update", Some("refresh")).clicked() {
                    app.run(&ctx, Action::TocRefresh);
                }
                if outlined_button(ui, "Delete", Some("delete")).clicked() {
                    app.ed.begin(EditKind::Other, t);
                    app.ed.tab_mut().blocks.remove(bi);
                    app.ed.sel_toc = None;
                    app.ed.changed();
                    app.ed.fix_sel();
                }
            });
        });
    });
    if m != toc {
        app.ed.begin(EditKind::Other, t);
        if let Some(Block::Toc(tt)) = app.ed.tab_mut().blocks.get_mut(bi) {
            *tt = m;
        }
        app.ed.changed();
    }
}

// ------------------------------------------------------------------ building blocks

fn blocks_panel(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    for (i, (name, ic, _)) in crate::templates::BLOCKS.iter().enumerate() {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 0.0, HOVER());
        }
        paint_icon(ui, pos2(r.left() + 32.0, r.center().y), ic, 20.0, TEXT2());
        ui.painter().text(pos2(r.left() + 56.0, r.center().y), Align2::LEFT_CENTER, *name, ui_font(14.0), TEXT());
        if resp.clicked() {
            app.run(&ctx, Action::BuildingBlock(i as u8));
        }
    }
}

// ------------------------------------------------------------------ watermark

/// A new watermark as the panel starts it.
pub fn new_watermark() -> Watermark {
    Watermark { text: String::new(), image: None, opacity: 0.5, diagonal: true, font: "Arimo".into(), size: 72.0, color: Rgb(0x99, 0x99, 0x99), image_scale: 1.0 }
}

fn watermark(app: &mut App, ui: &mut Ui, image_tab: bool) {
    let ctx = ui.ctx().clone();
    let t = now(&ctx);
    let cur = app.ed.doc.watermark.clone();
    // tabs
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        for (i, l) in ["Image", "Text"].iter().enumerate() {
            let sel = (i == 0) == image_tab;
            let (r, resp) = ui.allocate_exact_size(vec2(148.0, 40.0), Sense::click());
            ui.painter().text(r.center(), Align2::CENTER_CENTER, *l, ui_font_medium(14.0), if sel { ACCENT_DARK() } else { TEXT2() });
            if sel {
                ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + 30.0, r.bottom() - 3.0), pos2(r.right() - 30.0, r.bottom())), 2.0, ACCENT());
            }
            if resp.clicked() {
                app.ui.side = Some(Side::Watermark { image: i == 0 });
            }
        }
    });
    ui.add_space(14.0);
    let mut wm = cur.clone().unwrap_or_else(new_watermark);
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        ui.vertical(|ui| {
            ui.set_width(296.0);
            if image_tab {
                if outlined_button(ui, if wm.image.is_some() { "Replace image" } else { "Select image" }, Some("image")).clicked() {
                    let d = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "gif", "bmp", "webp"]);
                    app.pick(&ctx, d, false, crate::filepick::Purpose::WatermarkImage);
                }
                if wm.image.is_some() {
                    ui.add_space(10.0);
                    let mut sc = wm.image_scale * 100.0;
                    if slider(ui, "Scale", &mut sc, 10.0..=300.0, "%").changed() {
                        wm.image_scale = sc / 100.0;
                    }
                    let mut faded = wm.opacity < 0.99;
                    if checkbox(ui, &mut faded, "Faded").changed() {
                        wm.opacity = if faded { 0.3 } else { 1.0 };
                    }
                }
            } else {
                label(ui, "Text", 12.0, TEXT3());
                text_field(ui, &mut wm.text, 296.0, "Enter text");
                ui.add_space(10.0);
                let fams: Vec<String> = crate::fonts::FAMILIES.iter().map(|s| s.to_string()).collect();
                ui.horizontal(|ui| {
                    if let Some(i) = select(ui, Id::unique("wm_font"), &wm.font, &fams, 170.0) {
                        wm.font = fams[i].clone();
                    }
                    ui.add(egui::DragValue::new(&mut wm.size).range(8.0..=200.0).suffix(" pt"));
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    label(ui, "Color", 13.0, TEXT2());
                    let (cr, cresp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                    ui.painter().circle_filled(cr.center(), 12.0, to_c32(wm.color));
                    ui.painter().circle_stroke(cr.center(), 12.0, Stroke::new(1.0, DIVIDER()));
                    if cresp.clicked() {
                        let (h, s, v) = crate::ui_chrome::rgb_to_hsv(wm.color);
                        app.ui.dialog = Some(Dialog::CustomColor { target: ColorTarget::Watermark, hex: format!("#{}", wm.color.hex()), h, s, v });
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if radio(ui, wm.diagonal, "Diagonal").clicked() {
                        wm.diagonal = true;
                    }
                    if radio(ui, !wm.diagonal, "Horizontal").clicked() {
                        wm.diagonal = false;
                    }
                });
                let mut op = (1.0 - wm.opacity) * 100.0;
                if slider(ui, "Transparency", &mut op, 0.0..=100.0, "%").changed() {
                    wm.opacity = 1.0 - op / 100.0;
                }
            }
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                if pill_button(ui, "Remove watermark", false, cur.is_some()).clicked() {
                    app.ed.begin(EditKind::Other, t);
                    app.ed.doc.watermark = None;
                    app.ed.changed();
                    wm = Watermark::default();
                }
                if pill_button(ui, "Done", true, true).clicked() {
                    app.ui.side = None;
                }
            });
        });
    });
    let has_content = !wm.text.trim().is_empty() || wm.image.is_some();
    let new = if has_content { Some(wm) } else { None };
    // clearing the text (with no image) removes the watermark
    if new != cur && !app.ed.readonly() {
        app.ed.begin(EditKind::Typing, t);
        app.ed.doc.watermark = new;
        app.ed.changed();
    }
}

// ------------------------------------------------------------------ comments list

fn comments(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let t = now(&ctx);
    let show_resolved_id = Id::unique("show_resolved");
    let mut show_resolved = ui.data(|d| d.get_temp::<bool>(show_resolved_id)).unwrap_or(false);
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        checkbox(ui, &mut show_resolved, "Show resolved");
    });
    ui.data_mut(|d| d.insert_temp(show_resolved_id, show_resolved));
    ui.add_space(8.0);
    let list: Vec<Comment> = app.ed.doc.comments.iter().filter(|c| show_resolved || !c.resolved).cloned().collect();
    if list.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.vertical(|ui| {
                label_medium(ui, "No comments yet", 14.0, TEXT());
                ui.add(egui::Label::new(egui::RichText::new("Select text and choose \u{201C}Add comment\u{201D} (Ctrl+Alt+M) to start a discussion.").font(ui_font(13.0)).color(TEXT3())).wrap());
            });
        });
    }
    for c in list {
        let w = ui.available_width() - 32.0;
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            let frame = egui::Frame::NONE.fill(if c.resolved { themed(Color32::from_gray(246), Color32::from_rgb(0x1D, 0x1D, 0x21)) } else { SURFACE_DIM() }).corner_radius(8).inner_margin(12.0);
            let resp = frame
                .show(ui, |ui| {
                    ui.set_width(w - 24.0);
                    ui.horizontal(|ui| {
                        label_medium(ui, &c.author, 13.0, TEXT());
                        label(ui, &nice_date(&c.date), 11.0, TEXT3());
                        if c.resolved {
                            label(ui, "Resolved", 11.0, SUGGEST);
                        }
                    });
                    if !c.quote.is_empty() {
                        let q: String = c.quote.chars().take(80).collect();
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(3.0, 18.0), Sense::hover());
                            ui.painter().rect_filled(r, 1.0, Color32::from_rgb(0xF4, 0xB4, 0x00));
                            label(ui, &q, 12.0, TEXT3());
                        });
                    }
                    ui.add(egui::Label::new(egui::RichText::new(&c.text).font(ui_font(14.0)).color(TEXT())).wrap());
                    if !c.replies.is_empty() {
                        label(ui, &format!("{} repl{}", c.replies.len(), if c.replies.len() == 1 { "y" } else { "ies" }), 12.0, ACCENT_DARK());
                    }
                    if c.resolved && !app.ed.readonly() {
                        if ui.add(egui::Label::new(egui::RichText::new("Re-open").font(ui_font_medium(13.0)).color(ACCENT_DARK())).sense(Sense::click())).clicked() {
                            app.ed.begin(EditKind::Other, t);
                            if let Some(cm) = app.ed.doc.comment_mut(c.id) {
                                cm.resolved = false;
                            }
                            app.ed.changed();
                        }
                    }
                })
                .response;
            let resp = ui.interact(resp.rect, Id::unique(("cmt_list", c.id)), Sense::click());
            if resp.clicked() {
                // the comment may be anchored in another tab, a header/footer or a footnote
                if let Some((ti, p)) = app.ed.comment_location(c.id) {
                    if ti != app.ed.tab {
                        app.ed.tab = ti;
                        app.ui.scroll_to = Some(0.0);
                    }
                    app.ed.set_caret(p);
                    app.ed.want_scroll = true;
                    app.ed.active_comment = Some(c.id);
                }
            }
        });
        ui.add_space(8.0);
    }
}

// ------------------------------------------------------------------ suggestions list

fn suggestions(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let t = now(&ctx);
    let revs = app.ed.all_revisions();
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        if pill_button(ui, "Accept all", true, !revs.is_empty() && !app.ed.readonly()).clicked() {
            app.run(&ctx, Action::AcceptAll);
        }
        if pill_button(ui, "Reject all", false, !revs.is_empty() && !app.ed.readonly()).clicked() {
            app.run(&ctx, Action::RejectAll);
        }
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        let mut sugg = app.ed.mode == crate::editor::Mode::Suggesting;
        if checkbox(ui, &mut sugg, "Suggest edits (track changes)").changed() {
            app.ed.mode = if sugg { crate::editor::Mode::Suggesting } else { crate::editor::Mode::Editing };
        }
    });
    ui.add_space(10.0);
    if revs.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            label(ui, "No suggested edits.", 14.0, TEXT3());
        });
        return;
    }
    let mut groups: Vec<(Revision, String, Pos)> = Vec::new();
    for (rv, txt, p) in revs {
        if let Some(g) = groups.iter_mut().find(|g| g.0.id == rv.id) {
            g.1.push_str(&txt);
        } else {
            groups.push((rv, txt, p));
        }
    }
    for (rv, txt, p) in groups {
        let w = ui.available_width() - 32.0;
        let mut act = None;
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            egui::Frame::NONE.fill(SURFACE_DIM()).corner_radius(8).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(w - 24.0);
                ui.horizontal(|ui| {
                    label_medium(ui, &rv.author, 13.0, TEXT());
                    label(ui, &nice_date(&rv.date), 11.0, TEXT3());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, "close", "Reject", false, !app.ed.readonly()).clicked() {
                            act = Some(false);
                        }
                        if icon_button(ui, "check", "Accept", false, !app.ed.readonly()).clicked() {
                            act = Some(true);
                        }
                        if icon_button(ui, "my_location", "Go to", false, true).clicked() {
                            app.ed.set_caret(p);
                            app.ed.want_scroll = true;
                        }
                    });
                });
                let verb = if rv.kind == RevKind::Insert { "Add" } else { "Delete" };
                let short: String = txt.chars().take(100).collect();
                ui.add(egui::Label::new(egui::RichText::new(format!("{verb}: \u{201C}{}\u{201D}", short.replace(OBJ, "\u{25A1}"))).font(ui_font(14.0)).color(TEXT())).wrap());
            });
        });
        if let Some(a) = act {
            app.ed.accept_revision(rv.id, a, t);
        }
        ui.add_space(8.0);
    }
}
