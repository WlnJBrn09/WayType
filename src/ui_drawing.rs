//! Drawing editor (Insert › Drawing): shapes, lines, arrows, scribbles and text boxes.

use egui::{pos2, vec2, Align2, Color32, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};

use crate::app::{now, App};
use crate::drawing::{DrawingSpec, Shape, ShapeKind};
use crate::model::*;
use crate::theme::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Select,
    Line,
    Arrow,
    Scribble,
    Shape(ShapeKind),
    Text,
}

#[derive(Clone, Debug)]
pub enum DDrag {
    None,
    Create(usize),
    Move { idx: usize, start: (f32, f32), orig: Shape },
    Resize { idx: usize, handle: usize, orig: Shape },
}

#[derive(Clone, Debug)]
pub struct DrawState {
    pub spec: DrawingSpec,
    pub at: Option<Pos>,
    pub tool: Tool,
    pub selected: Option<usize>,
    pub drag: DDrag,
    pub undo: Vec<DrawingSpec>,
    pub redo: Vec<DrawingSpec>,
    pub editing_text: Option<usize>,
    /// the text being edited has an undo snapshot already
    text_snapped: bool,
    pub rev: u64,
    pub menu: Option<u8>,
}

impl DrawState {
    pub fn new(spec: Option<DrawingSpec>, at: Option<Pos>) -> DrawState {
        DrawState {
            spec: spec.unwrap_or_default(),
            at,
            tool: Tool::Select,
            selected: None,
            drag: DDrag::None,
            undo: vec![],
            redo: vec![],
            editing_text: None,
            text_snapped: false,
            rev: 1,
            menu: None,
        }
    }
    fn snapshot(&mut self) {
        self.undo.push(self.spec.clone());
        self.redo.clear();
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
    }
    fn bump(&mut self) {
        self.rev += 1;
    }
}

fn tool_btn(ui: &mut Ui, ds: &mut DrawState, t: Tool, icon_name: &str, tip: &str) {
    if icon_button(ui, icon_name, tip, ds.tool == t, true).clicked() {
        ds.tool = t;
        ds.selected = None;
        ds.editing_text = None;
    }
}

/// Returns Some(true) to save, Some(false) to cancel.
pub fn show(app: &mut App, ctx: &egui::Context, ds: &mut DrawState) -> Option<bool> {
    let screen = ctx.content_rect();
    let size = vec2((screen.width() - 80.0).min(1100.0), (screen.height() - 80.0).min(760.0));
    let rect = Rect::from_center_size(screen.center(), size);
    let mut result = None;
    egui::Area::new(Id::unique("drawing_dim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        let (_, _r) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(100));
    });
    egui::Area::new(Id::unique("drawing_dlg")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        ui.set_min_size(size);
        ui.set_max_size(size);
        let p = ui.painter().clone();
        shadow(&p, rect, 8.0);
        p.rect_filled(rect, 8.0, SURFACE());
        // title row
        let tr = Rect::from_min_size(rect.min, vec2(size.x, 56.0));
        p.text(pos2(tr.left() + 24.0, tr.center().y), Align2::LEFT_CENTER, "Drawing", ui_font(20.0), TEXT());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(tr.right() - 260.0, tr.top() + 10.0), pos2(tr.right() - 20.0, tr.bottom() - 10.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        if pill_button(&mut child, "Save and close", true, true).clicked() {
            result = Some(true);
        }
        if pill_button(&mut child, "Cancel", false, true).clicked() {
            result = Some(false);
        }
        // toolbar
        let bar = Rect::from_min_size(pos2(rect.left() + 16.0, tr.bottom()), vec2(size.x - 32.0, 40.0));
        p.rect_filled(bar, 20.0, TOOLBAR_BG());
        let mut tb = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(12.0, 6.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        tb.spacing_mut().item_spacing = vec2(2.0, 0.0);
        if icon_button(&mut tb, "undo", "Undo (Ctrl+Z)", false, !ds.undo.is_empty()).clicked() {
            if let Some(s) = ds.undo.pop() {
                ds.redo.push(std::mem::replace(&mut ds.spec, s));
                ds.selected = None;
                ds.bump();
            }
        }
        if icon_button(&mut tb, "redo", "Redo (Ctrl+Y)", false, !ds.redo.is_empty()).clicked() {
            if let Some(s) = ds.redo.pop() {
                ds.undo.push(std::mem::replace(&mut ds.spec, s));
                ds.selected = None;
                ds.bump();
            }
        }
        toolbar_sep(&mut tb);
        tool_btn(&mut tb, ds, Tool::Select, "arrow_selector_tool", "Select");
        tool_btn(&mut tb, ds, Tool::Line, "horizontal_rule", "Line");
        tool_btn(&mut tb, ds, Tool::Arrow, "arrow_right_alt", "Arrow");
        tool_btn(&mut tb, ds, Tool::Scribble, "gesture", "Scribble");
        toolbar_sep(&mut tb);
        for (k, ic) in [
            (ShapeKind::Rect, "rectangle"),
            (ShapeKind::RoundRect, "rounded_corner"),
            (ShapeKind::Ellipse, "circle"),
            (ShapeKind::Triangle, "change_history"),
            (ShapeKind::Diamond, "diamond"),
            (ShapeKind::Star, "star"),
        ] {
            tool_btn(&mut tb, ds, Tool::Shape(k), ic, k.name());
        }
        tool_btn(&mut tb, ds, Tool::Text, "text_fields", "Text box");
        toolbar_sep(&mut tb);
        // style controls for selection
        if let Some(i) = ds.selected.filter(|i| *i < ds.spec.shapes.len()) {
            let sh = ds.spec.shapes[i].clone();
            let mut changed: Option<Shape> = None;
            let swatch = |ui: &mut Ui, ic: &str, tip: &str, col: Option<Rgb>| -> egui::Response {
                let r = icon_button(ui, ic, tip, false, true);
                ui.painter().rect_filled(Rect::from_min_size(pos2(r.rect.center().x - 8.0, r.rect.bottom() - 5.0), vec2(16.0, 3.0)), 0.0, col.map(to_c32).unwrap_or(Color32::TRANSPARENT));
                r
            };
            let fill_r = swatch(&mut tb, "format_color_fill", "Fill color", sh.fill);
            let stroke_r = swatch(&mut tb, "border_color", "Border color", sh.stroke);
            if fill_r.clicked() {
                ds.menu = if ds.menu == Some(1) { None } else { Some(1) };
            }
            if stroke_r.clicked() {
                ds.menu = if ds.menu == Some(2) { None } else { Some(2) };
            }
            if icon_button(&mut tb, "line_weight", "Border weight", false, true).clicked() {
                ds.menu = if ds.menu == Some(3) { None } else { Some(3) };
            }
            if icon_button(&mut tb, "line_style", "Border dash", sh.dashed, true).clicked() {
                let mut s = sh.clone();
                s.dashed = !s.dashed;
                changed = Some(s);
            }
            if sh.kind == ShapeKind::Text || !sh.text.is_empty() {
                if icon_button(&mut tb, "format_bold", "Bold", sh.bold, true).clicked() {
                    let mut s = sh.clone();
                    s.bold = !s.bold;
                    changed = Some(s);
                }
                if icon_button(&mut tb, "text_increase", "Larger text", false, true).clicked() {
                    let mut s = sh.clone();
                    s.font_size = (s.font_size + 2.0).min(96.0);
                    changed = Some(s);
                }
                if icon_button(&mut tb, "text_decrease", "Smaller text", false, true).clicked() {
                    let mut s = sh.clone();
                    s.font_size = (s.font_size - 2.0).max(6.0);
                    changed = Some(s);
                }
            }
            if icon_button(&mut tb, "flip_to_front", "Bring to front", false, true).clicked() {
                ds.snapshot();
                let s = ds.spec.shapes.remove(i);
                ds.spec.shapes.push(s);
                ds.selected = Some(ds.spec.shapes.len() - 1);
                ds.bump();
            }
            if icon_button(&mut tb, "delete", "Delete", false, true).clicked() {
                ds.snapshot();
                ds.spec.shapes.remove(i);
                ds.selected = None;
                ds.bump();
            }
            // colour menus
            if let Some(m) = ds.menu {
                let anchor = match m {
                    1 => fill_r.rect,
                    2 => stroke_r.rect,
                    _ => stroke_r.rect.translate(vec2(30.0, 0.0)),
                };
                let mut pick: Option<Option<Rgb>> = None;
                let mut weight = None;
                crate::ui_popup::surface(ctx, Id::unique("draw_color"), anchor.left_bottom() + vec2(0.0, 4.0), 230.0, |ui| {
                    if m == 3 {
                        for w in [1.0f32, 2.0, 3.0, 4.0, 8.0, 12.0] {
                            let (r, resp) = ui.allocate_exact_size(vec2(160.0, 28.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(r, 0.0, HOVER());
                            }
                            ui.painter().text(pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, format!("{w} px"), ui_font(13.0), TEXT());
                            ui.painter().line_segment([pos2(r.left() + 64.0, r.center().y), pos2(r.right() - 12.0, r.center().y)], Stroke::new(w, TEXT()));
                            if resp.clicked() {
                                weight = Some(w);
                            }
                        }
                        return;
                    }
                    let (r, resp) = ui.allocate_exact_size(vec2(230.0, 28.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 0.0, HOVER());
                    }
                    ui.painter().text(pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, "Transparent", ui_font(13.0), TEXT());
                    if resp.clicked() {
                        pick = Some(None);
                    }
                    for (ri, rowc) in COLOR_GRID.iter().enumerate() {
                        let (r, _) = ui.allocate_exact_size(vec2(230.0, 21.0), Sense::hover());
                        for (ci, c) in rowc.iter().enumerate() {
                            let cr = Rect::from_center_size(pos2(r.left() + 14.0 + ci as f32 * 21.0 + 10.0, r.center().y), vec2(17.0, 17.0));
                            let resp = ui.interact(cr, Id::unique(("dpal", ri, ci)), Sense::click());
                            ui.painter().circle_filled(cr.center(), 8.5, to_c32(rgb_u32(*c)));
                            if *c == 0xFFFFFF {
                                ui.painter().circle_stroke(cr.center(), 8.5, Stroke::new(1.0, LIGHT_DIVIDER()));
                            }
                            if resp.clicked() {
                                pick = Some(Some(rgb_u32(*c)));
                            }
                        }
                    }
                });
                if let Some(c) = pick {
                    let mut s = sh.clone();
                    if m == 1 {
                        s.fill = c;
                    } else {
                        s.stroke = c;
                    }
                    changed = Some(s);
                    ds.menu = None;
                }
                if let Some(w) = weight {
                    let mut s = sh.clone();
                    s.stroke_w = w;
                    changed = Some(s);
                    ds.menu = None;
                }
            }
            if let Some(s) = changed {
                ds.snapshot();
                ds.spec.shapes[i] = s;
                ds.bump();
            }
        } else {
            ds.menu = None;
        }
        // canvas
        let area = Rect::from_min_max(pos2(rect.left() + 16.0, bar.bottom() + 12.0), pos2(rect.right() - 16.0, rect.bottom() - 16.0));
        canvas(app, ui, ctx, ds, area);
    });
    if ctx.input(|i| i.key_pressed(Key::Escape)) && ds.editing_text.is_none() {
        if ds.selected.is_some() {
            ds.selected = None;
        } else {
            result = Some(false);
        }
    }
    result
}

fn canvas(app: &mut App, ui: &mut Ui, ctx: &egui::Context, ds: &mut DrawState, area: Rect) {
    let p = ui.painter().clone();
    // checkerboard background like a transparent canvas
    p.rect_filled(area, 0.0, themed(Color32::from_gray(245), Color32::from_rgb(0x1D, 0x1D, 0x23)));
    let tile = 12.0;
    let painter = p.with_clip_rect(area);
    let mut y = area.top();
    let mut ri = 0;
    while y < area.bottom() {
        let mut x = area.left() + if ri % 2 == 0 { 0.0 } else { tile };
        while x < area.right() {
            painter.rect_filled(Rect::from_min_size(pos2(x, y), vec2(tile, tile)), 0.0, Color32::from_gray(232));
            x += tile * 2.0;
        }
        y += tile;
        ri += 1;
    }
    // drawing surface (spec size) at 1px = 1pt scale, centred
    let scale = ((area.width() - 40.0) / ds.spec.width).min((area.height() - 40.0) / ds.spec.height).min(1.6);
    let sw = ds.spec.width * scale;
    let sh = ds.spec.height * scale;
    let surf = Rect::from_center_size(area.center(), vec2(sw, sh));
    painter.rect_filled(surf, 0.0, ds.spec.background.map(to_c32).unwrap_or(Color32::WHITE));
    painter.rect_stroke(surf, 0.0, Stroke::new(1.0, DIVIDER()), StrokeKind::Outside);
    // rendered shapes texture
    let key = ds.rev;
    let need = app.ui.chart_tex.as_ref().map(|(k, _)| *k != key + 1_000_000).unwrap_or(true);
    if need {
        let mut spec = ds.spec.clone();
        if let Some(i) = ds.editing_text {
            if let Some(s) = spec.shapes.get_mut(i) {
                s.text.clear();
            }
        }
        spec.background = None;
        let ppp = ctx.pixels_per_point();
        let pm = spec.render(scale * ppp, false);
        let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
        let h = ctx.load_texture("drawing_preview", img, egui::TextureOptions::LINEAR);
        app.ui.chart_tex = Some((key + 1_000_000, h));
    }
    if let Some((_, h)) = &app.ui.chart_tex {
        painter.image(h.id(), surf, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    let to_pt = |sp: Pos2| -> (f32, f32) { ((sp.x - surf.left()) / scale, (sp.y - surf.top()) / scale) };
    let to_sc = |x: f32, y: f32| -> Pos2 { pos2(surf.left() + x * scale, surf.top() + y * scale) };
    let resp = ui.interact(area, Id::unique("draw_canvas"), Sense::click_and_drag());
    let hover = resp.hover_pos();
    if hover.is_some() && ds.tool != Tool::Select {
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    // selection handles
    let handle_rects = |s: &Shape| -> Vec<Pos2> {
        let (x, y, w, h) = s.bounds();
        let r = Rect::from_min_size(to_sc(x, y), vec2(w, h) * scale);
        crate::render::handle_points(r).to_vec()
    };
    if resp.drag_started() || (resp.is_pointer_button_down_on() && ctx.input(|i| i.pointer.primary_pressed())) {
        if let Some(pp) = ctx.input(|i| i.pointer.press_origin()) {
            let (x, y) = to_pt(pp);
            ds.menu = None;
            match ds.tool {
                Tool::Select => {
                    let mut done = false;
                    if let Some(i) = ds.selected.filter(|i| *i < ds.spec.shapes.len()) {
                        for (hi, hp) in handle_rects(&ds.spec.shapes[i]).iter().enumerate() {
                            if (pp - *hp).length() < 8.0 {
                                ds.snapshot();
                                ds.drag = DDrag::Resize { idx: i, handle: hi, orig: ds.spec.shapes[i].clone() };
                                done = true;
                                break;
                            }
                        }
                    }
                    if !done {
                        let hit = ds.spec.shapes.iter().rposition(|s| s.hit(x, y));
                        if hit != ds.editing_text || hit.is_none() {
                            ds.editing_text = None;
                        }
                        ds.selected = hit;
                        if let Some(i) = hit {
                            ds.snapshot();
                            ds.drag = DDrag::Move { idx: i, start: (x, y), orig: ds.spec.shapes[i].clone() };
                        }
                    }
                }
                _ => {
                    if !matches!(ds.drag, DDrag::Create(_)) {
                        ds.snapshot();
                        let kind = match ds.tool {
                            Tool::Line => ShapeKind::Line,
                            Tool::Arrow => ShapeKind::Arrow,
                            Tool::Scribble => ShapeKind::Scribble,
                            Tool::Shape(k) => k,
                            Tool::Text => ShapeKind::Text,
                            Tool::Select => ShapeKind::Rect,
                        };
                        let mut s = Shape::new(kind, x, y);
                        if kind == ShapeKind::Scribble {
                            s.points = vec![(x, y)];
                        }
                        ds.spec.shapes.push(s);
                        let i = ds.spec.shapes.len() - 1;
                        ds.selected = Some(i);
                        ds.drag = DDrag::Create(i);
                        ds.bump();
                    }
                }
            }
        }
    }
    if resp.dragged() {
        if let Some(pp) = resp.interact_pointer_pos() {
            let (x, y) = to_pt(pp);
            let shift = ctx.input(|i| i.modifiers.shift);
            match ds.drag.clone() {
                DDrag::Create(i) => {
                    if let Some(s) = ds.spec.shapes.get_mut(i) {
                        match s.kind {
                            ShapeKind::Scribble => s.points.push((x, y)),
                            ShapeKind::Line | ShapeKind::Arrow => {
                                let (sx, sy) = (s.x, s.y);
                                let (mut dx, mut dy) = (x - sx, y - sy);
                                if shift {
                                    if dx.abs() > dy.abs() * 2.0 {
                                        dy = 0.0;
                                    } else if dy.abs() > dx.abs() * 2.0 {
                                        dx = 0.0;
                                    }
                                }
                                s.w = dx;
                                s.h = dy;
                            }
                            _ => {
                                s.w = x - s.x;
                                s.h = if shift { (x - s.x).abs() * (y - s.y).signum() } else { y - s.y };
                            }
                        }
                    }
                    ds.bump();
                }
                DDrag::Move { idx, start, orig } => {
                    if let Some(s) = ds.spec.shapes.get_mut(idx) {
                        let (dx, dy) = (x - start.0, y - start.1);
                        s.x = orig.x + dx;
                        s.y = orig.y + dy;
                        s.points = orig.points.iter().map(|(px, py)| (px + dx, py + dy)).collect();
                    }
                    ds.bump();
                }
                DDrag::Resize { idx, handle, orig } => {
                    if let Some(s) = ds.spec.shapes.get_mut(idx) {
                        let (bx, by, bw, bh) = orig.bounds();
                        let (mut l, mut t, mut r, mut b) = (bx, by, bx + bw, by + bh);
                        match handle {
                            0 => {
                                l = x;
                                t = y;
                            }
                            1 => t = y,
                            2 => {
                                r = x;
                                t = y;
                            }
                            3 => r = x,
                            4 => {
                                r = x;
                                b = y;
                            }
                            5 => b = y,
                            6 => {
                                l = x;
                                b = y;
                            }
                            _ => l = x,
                        }
                        let (nw, nh) = ((r - l).max(4.0), (b - t).max(4.0));
                        if orig.kind == ShapeKind::Scribble {
                            let (sx, sy) = (nw / bw.max(1.0), nh / bh.max(1.0));
                            s.points = orig.points.iter().map(|(px, py)| (l + (px - bx) * sx, t + (py - by) * sy)).collect();
                        } else if matches!(orig.kind, ShapeKind::Line | ShapeKind::Arrow) {
                            let (sx, sy) = (nw / bw.max(1.0), nh / bh.max(1.0));
                            s.x = l + (orig.x - bx) * sx;
                            s.y = t + (orig.y - by) * sy;
                            s.w = orig.w * sx;
                            s.h = orig.h * sy;
                        } else {
                            s.x = l;
                            s.y = t;
                            s.w = nw;
                            s.h = nh;
                        }
                    }
                    ds.bump();
                }
                DDrag::None => {}
            }
        }
    }
    if resp.drag_stopped() || (ctx.input(|i| i.pointer.primary_released()) && !matches!(ds.drag, DDrag::None)) {
        if let DDrag::Create(i) = ds.drag {
            if let Some(s) = ds.spec.shapes.get_mut(i) {
                // normalise negative sizes for boxes
                if !matches!(s.kind, ShapeKind::Line | ShapeKind::Arrow | ShapeKind::Scribble) {
                    if s.w < 0.0 {
                        s.x += s.w;
                        s.w = -s.w;
                    }
                    if s.h < 0.0 {
                        s.y += s.h;
                        s.h = -s.h;
                    }
                    if s.w < 4.0 && s.h < 4.0 {
                        s.w = if s.kind == ShapeKind::Text { 160.0 } else { 96.0 };
                        s.h = if s.kind == ShapeKind::Text { 36.0 } else { 72.0 };
                    }
                }
                if s.kind == ShapeKind::Text {
                    // the snapshot taken when the box was made covers its first text
                    ds.editing_text = Some(i);
                    ds.text_snapped = true;
                }
            }
            ds.tool = Tool::Select;
            ds.bump();
        }
        ds.drag = DDrag::None;
    }
    if resp.double_clicked() {
        if let Some(i) = ds.selected {
            if !matches!(ds.spec.shapes[i].kind, ShapeKind::Line | ShapeKind::Arrow | ShapeKind::Scribble) {
                ds.editing_text = Some(i);
                ds.text_snapped = false;
                ds.bump();
            }
        }
    }
    // selection overlay
    if let Some(i) = ds.selected.filter(|i| *i < ds.spec.shapes.len()) {
        let s = &ds.spec.shapes[i];
        let (x, y, w, h) = s.bounds();
        let r = Rect::from_min_size(to_sc(x, y), vec2(w, h) * scale);
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, ACCENT()), StrokeKind::Middle);
        for hp in crate::render::handle_points(r) {
            painter.rect_filled(Rect::from_center_size(hp, vec2(8.0, 8.0)), 0.0, ACCENT());
        }
    }
    // inline text editing
    if let Some(i) = ds.editing_text.filter(|i| *i < ds.spec.shapes.len()) {
        let s = ds.spec.shapes[i].clone();
        let (x, y, w, h) = s.bounds();
        let r = Rect::from_min_size(to_sc(x, y), vec2(w, h) * scale).shrink(4.0);
        let mut text = s.text.clone();
        let font = egui::FontId::new(s.font_size * scale, crate::fonts::FontKey::new("Arimo", s.bold, false).family());
        let te = ui.put(r, egui::TextEdit::multiline(&mut text).font(font).text_color(to_c32(s.text_color)).align(egui::Align2::CENTER_CENTER).frame(egui::Frame::NONE).id(Id::unique(("draw_text", i))));
        te.request_focus();
        if text != s.text {
            // one undo step per text edit (a new text box's snapshot covers its first text)
            if !ds.text_snapped {
                ds.snapshot();
                ds.text_snapped = true;
            }
            ds.spec.shapes[i].text = text;
        }
        if te.lost_focus() {
            ds.text_snapped = false;
        }
        if te.lost_focus() {
            ds.editing_text = None;
            ds.bump();
        }
    } else if ctx.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) {
        if let Some(i) = ds.selected.filter(|i| *i < ds.spec.shapes.len()) {
            ds.snapshot();
            ds.spec.shapes.remove(i);
            ds.selected = None;
            ds.bump();
        }
    }
    if ds.editing_text.is_none() && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::Z)) {
        if let Some(s) = ds.undo.pop() {
            ds.redo.push(std::mem::replace(&mut ds.spec, s));
            ds.selected = None;
            ds.bump();
        }
    }
    let _ = now(ctx);
}

/// Render the drawing to PNG and insert (or replace) it in the document.
pub fn commit(app: &mut App, ctx: &egui::Context, ds: &DrawState) {
    let t = now(ctx);
    if ds.spec.shapes.is_empty() {
        return;
    }
    let (_, _, cw, ch) = ds.spec.content_bounds();
    let pm = ds.spec.render(2.0, true);
    let png = crate::raster::to_png(&pm);
    let Some((key, _, _)) = app.ed.doc.add_image(png) else { return };
    let spec = ds.spec.clone();
    match ds.at {
        Some(pos) => {
            app.ed.sel_image = Some(pos);
            app.ed.update_image(t, move |img| {
                img.key = key.clone();
                img.height = img.width * ch / cw.max(1.0);
                img.source = ImageSource::Drawing(spec.clone());
            });
        }
        None => {
            let maxw = app.ed.tab().sections()[app.ed.current_section()].1.content_width();
            let (mut w, mut h) = (cw, ch);
            if w > maxw {
                h *= maxw / w;
                w = maxw;
            }
            let mut obj = ImageObj::new(key, w, h);
            obj.source = ImageSource::Drawing(spec);
            app.ed.insert_run(Run::object(Inline::Image(obj), CharProps::default()), t);
        }
    }
}
