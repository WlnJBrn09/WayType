//! Top-level application: screens, state, action dispatch and file handling.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui::{Id, Pos2, Rect};

use crate::actions::{Action, Fmt};
use crate::chart::ChartSpec;
use crate::editor::{Editor, Mode};
use crate::fonts::MeasureCache;
use crate::layout::{layout_tab, LayoutOpts};
use crate::model::ops::*;
use crate::model::*;
use crate::render::{TexCache, View};
use crate::settings::Settings;
use crate::spell::Spell;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Home,
    Editor,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Popup {
    Menu(usize),
    Style,
    Font,
    Zoom,
    TextColor,
    Highlight,
    Align,
    Spacing,
    Checklist,
    Bullets,
    Numbered,
    TableGrid,
    Image,
    Mode,
    Emoji,
    SearchMenus,
    ImageMargin,
    ImageMove,
    HfOptions,
    TocOptions,
    BulletCtx,
    TitleMenu,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorTarget {
    Text,
    Highlight,
    PageColor,
    /// table / paragraph background in the dialog that opened the picker
    CellBg,
    /// border colour in the dialog that opened the picker
    Border,
    Watermark,
}

#[derive(Clone, Debug)]
pub enum Dialog {
    PageSetup { pageless: bool, apply: usize, landscape: bool, size: usize, color: Rgb, m: [String; 4] },
    PageNumbers { header: bool, first: bool, start: String, cont: bool },
    HfFormat { header: String, footer: String, diff_first: bool },
    CustomColor { target: ColorTarget, hex: String, h: f32, s: f32, v: f32 },
    FindReplace,
    WordCount,
    Shortcuts { search: String, section: usize },
    SpecialChars { search: String, cat: usize },
    TableInsert,
    TableProps { border_color: Rgb, border_w: String, bg: Option<Rgb>, valign: VAlign, col_w: String, row_h: String, pad: String, align: Align, pin: bool },
    Print { range: usize, custom: String, dest: usize, printers: Vec<String>, scale: f32 },
    Templates,
    Preferences { tab: usize },
    CustomSpacing { line: String, before: String, after: String },
    IndentOptions { left: String, right: String, special: usize, by: String },
    About,
    Details,
    Chart { spec: Box<ChartSpec>, at: Option<Pos>, tab: usize, rev: u64 },
    Drawing(Box<crate::ui_drawing::DrawState>),
    Equation { src: String, at: Option<Pos> },
    AltText { title: String, desc: String },
    Borders { top: bool, bottom: bool, left: bool, right: bool, width: String, color: Rgb, bg: Option<Rgb>, pad: String },
    Rename { text: String },
    /// `grammar`: the sentence, when the issue is a grammar suggestion rather than a spelling.
    SpellCheck { word: Option<(Pos, Pos, String)>, sugg: Vec<String>, grammar: Option<String> },
    ConfirmClose { then: crate::filepick::AfterSave },
    Message { title: String, body: String },
    Columns { n: usize, gap: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Side {
    ImageOptions,
    Citations { form: Option<Box<CitationSource>>, editing: Option<u32> },
    Toc,
    BuildingBlocks,
    Watermark { image: bool },
    Comments,
    Suggestions,
}

#[derive(Clone, Debug)]
pub struct LinkEdit {
    pub text: String,
    pub url: String,
    pub range: Option<(Pos, Pos)>,
    pub anchor: Pos2,
    pub focus: bool,
}

#[derive(Clone, Debug, Default)]
pub enum Drag {
    #[default]
    None,
    Select,
    ImageResize { handle: usize, start: Pos2, orig: (f32, f32, f32, f32), cur: Rect },
    ImageMove { start: Pos2, orig: (f32, f32), cur: Rect },
    ImageRotate { center: Pos2, orig: f32 },
    RulerIndent { which: u8 },
    RulerMargin { left: bool },
    ColResize { story: Story, block: usize, col: usize, start_x: f32, orig: Vec<f32> },
}

/// `Rect` with a `Default` (nothing), so `UiState` can derive `Default`.
#[derive(Clone, Copy, Debug)]
pub struct DRect(pub Rect);
impl Default for DRect {
    fn default() -> Self {
        DRect(Rect::NOTHING)
    }
}
impl std::ops::Deref for DRect {
    type Target = Rect;
    fn deref(&self) -> &Rect {
        &self.0
    }
}
impl From<Rect> for DRect {
    fn from(r: Rect) -> Self {
        DRect(r)
    }
}

#[derive(Default)]
pub struct UiState {
    /// a dialog waiting under the custom colour picker it opened (gets the colour back)
    pub dialog_parent: Option<Dialog>,
    /// screen rects of overlays drawn inside the canvas layer (this frame / last frame):
    /// presses inside them belong to the overlay, not the document
    pub canvas_overlays: Vec<egui::Rect>,
    /// The page is shrunk to fit a narrow window.
    pub fit_zoom: bool,
    /// The outline is open as a floating panel because the window is too narrow to dock it.
    pub outline_overlay: bool,
    pub canvas_overlays_prev: Vec<egui::Rect>,
    pub popup: Option<Popup>,
    pub popup_anchor: DRect,
    pub popup_rect: DRect,
    pub popup_opened_frame: u64,
    pub menu_path: Vec<usize>,
    pub dialog: Option<Dialog>,
    pub side: Option<Side>,
    pub title_edit: Option<String>,
    pub toast: Option<(String, f64)>,
    pub ctx_menu: Option<(Pos2, Option<(Pos, Pos, String)>)>,
    /// grammar suggestion under the right-click: (paragraph position, mark)
    pub ctx_grammar: Option<(Pos, crate::ai::Mark)>,
    /// the menu shows only the spelling/grammar fix (double-click, Alt+Down)
    pub ctx_fix_only: bool,
    /// keyboard-highlighted fix row in the menu
    pub ctx_key: Option<usize>,
    pub full_screen: bool,
    pub menus_hidden: bool,
    pub link_edit: Option<LinkEdit>,
    pub drag: Drag,
    pub search: String,
    pub size_text: Option<String>,
    pub new_comment: Option<(String, Option<u32>)>,
    pub reply_text: HashMap<u32, String>,
    pub edit_comment: Option<(u32, String)>,
    pub custom_colors: Vec<Rgb>,
    pub color_target: Option<ColorTarget>,
    pub emoji_cat: usize,
    pub grid_hover: (usize, usize),
    pub tab_rename: Option<(usize, String)>,
    pub frame: u64,
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub scroll_to: Option<f32>,
    pub canvas_rect: DRect,
    pub last_click: (f64, Pos2, u32),
    pub hover_link: Option<(String, Pos2)>,
    pub chart_tex: Option<(u64, egui::TextureHandle)>,
    pub thumb_tex: HashMap<String, egui::TextureHandle>,
    pub outline_collapsed: bool,
    pub nonprinting: bool,
    pub prefs_draft: Option<Settings>,
}

pub struct App {
    pub screen: Screen,
    pub ed: Editor,
    pub settings: Settings,
    pub measure: MeasureCache,
    pub tex: TexCache,
    pub view: View,
    pub spell: Spell,
    pub assist: crate::ai::Assist,
    pub ui: UiState,
    pub clip: Option<Clip>,
    pub canvas_id: Id,
    pub thumbs: HashMap<PathBuf, Option<std::sync::Arc<crate::ui_home::Thumb>>>,
    pub quit_requested: bool,
    /// a native file dialog running on its own thread
    pub picker: Option<crate::filepick::Pending>,
    #[cfg(debug_assertions)]
    pub automation: crate::automation::Automation,
}

pub fn now(ctx: &egui::Context) -> f64 {
    ctx.input(|i| i.time)
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> App {
        crate::fonts::install(&cc.egui_ctx);
        let settings = Settings::load();
        crate::theme::set_dark(settings.dark_mode);
        crate::theme::apply_style(&cc.egui_ctx);
        let spell = Spell::new(settings.personal_dict.clone());
        let assist = crate::ai::Assist::new(settings.ai_any());
        let author = settings.author.clone();
        let mut app = App {
            screen: Screen::Home,
            ed: Editor::new(Document::new(), None, author),
            settings,
            measure: MeasureCache::default(),
            tex: TexCache::default(),
            view: View::default(),
            spell,
            assist,
            ui: UiState::default(),
            clip: None,
            canvas_id: Id::unique("wt_canvas"),
            thumbs: HashMap::new(),
            quit_requested: false,
            picker: None,
            #[cfg(debug_assertions)]
            automation: crate::automation::Automation::from_env(),
        };
        if let Some(p) = open {
            app.open_path(&p);
        }
        app
    }

    pub fn toast(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.ui.toast = Some((msg.into(), now(ctx)));
    }

    // ------------------------------------------------------------ documents

    pub fn new_doc(&mut self, doc: Document) {
        let mut doc = doc;
        if let Some(st) = &self.settings.default_styles {
            if doc.styles == StyleSheet::default() {
                doc.styles = st.clone();
            }
        }
        if let Some(sec) = &self.settings.default_section {
            if doc.tabs.len() == 1 && doc.tabs[0].first_section == Section::default() {
                doc.tabs[0].first_section = sec.clone();
            }
        }
        if let Some(pl) = self.settings.default_pageless {
            doc.pageless = pl;
        }
        self.ed = Editor::new(doc, None, self.settings.author.clone());
        self.ed.rev = 2;
        self.ed.mark_unsaved();
        self.screen = Screen::Editor;
        self.ui.side = None;
        self.ui.dialog = None;
        self.ui.popup = None;
        self.ui.scroll_to = Some(0.0);
    }

    pub fn open_dialog(&mut self, ctx: &egui::Context) {
        let d = rfd::FileDialog::new()
            .add_filter("Documents", &["docx", "odt", "md", "markdown", "txt"])
            .add_filter("Word", &["docx"])
            .add_filter("OpenDocument", &["odt"])
            .add_filter("Markdown", &["md", "markdown"])
            .add_filter("Text", &["txt"])
            .set_directory(crate::settings::docs_dir());
        self.pick(ctx, d, false, crate::filepick::Purpose::Open);
    }

    /// Start a native file dialog unless one is already open.
    pub fn pick(&mut self, ctx: &egui::Context, d: rfd::FileDialog, save: bool, purpose: crate::filepick::Purpose) {
        if self.picker.is_none() {
            self.picker = Some(crate::filepick::spawn(d, save, purpose, ctx));
        }
    }

    /// Deliver the result of a finished file dialog.
    fn poll_picker(&mut self, ctx: &egui::Context) {
        use crate::filepick::{with_ext, Purpose};
        let Some(res) = self.picker.as_ref().and_then(|p| p.poll()) else { return };
        let purpose = self.picker.take().unwrap().purpose;
        let Some(path) = res else { return };
        match purpose {
            Purpose::Open => self.leave_doc(ctx, crate::filepick::AfterSave::Open(path)),
            Purpose::SaveAs(then) => {
                if self.save_to(ctx, with_ext(path, "docx")) {
                    self.after_save(ctx, then);
                }
            }
            Purpose::Download(fmt) => {
                let p = with_ext(path, fmt.ext());
                match crate::io::save(&self.ed.doc, &p, fmt, &mut self.measure, ctx) {
                    Ok(()) => self.toast(ctx, format!("Downloaded {}", p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default())),
                    Err(e) => self.ui.dialog = Some(Dialog::Message { title: "Download failed".into(), body: e.to_string() }),
                }
            }
            Purpose::PrintPdf(bytes) => match std::fs::write(with_ext(path, "pdf"), bytes) {
                Ok(()) => self.toast(ctx, "Saved PDF"),
                Err(e) => self.ui.dialog = Some(Dialog::Message { title: "Couldn't save PDF".into(), body: e.to_string() }),
            },
            Purpose::InsertImage { t, replace } => match std::fs::read(&path) {
                Ok(bytes) => self.insert_image_bytes(bytes, t, replace),
                Err(e) => self.ui.dialog = Some(Dialog::Message { title: "Couldn't insert image".into(), body: e.to_string() }),
            },
            Purpose::WatermarkImage => {
                let added = std::fs::read(&path).ok().and_then(|b| self.ed.doc.add_image(b));
                match added {
                    Some((k, _, _)) => {
                        self.ed.begin(crate::editor::EditKind::Other, now(ctx));
                        let mut wm = self.ed.doc.watermark.clone().unwrap_or_else(crate::ui_panels::new_watermark);
                        wm.image = Some(k);
                        self.ed.doc.watermark = Some(wm);
                        self.ed.changed();
                    }
                    None => self.ui.dialog = Some(Dialog::Message { title: "Couldn't use image".into(), body: format!("{} isn't an image WayType can read.", path.display()) }),
                }
            }
        }
    }

    pub fn after_save(&mut self, ctx: &egui::Context, then: crate::filepick::AfterSave) {
        use crate::filepick::AfterSave;
        match then {
            AfterSave::Nothing => {}
            AfterSave::Home => self.screen = Screen::Home,
            AfterSave::Quit => {
                self.quit_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            AfterSave::Open(p) => self.open_path(&p),
            AfterSave::NewDoc(d) => self.new_doc(*d),
        }
    }

    /// Leave the open document, then do `then`: saves a document that has a file, asks
    /// about an unsaved one with content, and stays put when saving fails.
    pub fn leave_doc(&mut self, ctx: &egui::Context, then: crate::filepick::AfterSave) {
        if self.screen == Screen::Editor && self.ed.dirty() {
            if self.ed.path.is_some() {
                if !self.save(ctx, false) {
                    return;
                }
            } else if !self.ed.doc.is_blank() {
                self.ui.dialog = Some(Dialog::ConfirmClose { then });
                return;
            }
        }
        self.after_save(ctx, then);
    }

    pub fn open_path(&mut self, p: &Path) {
        match crate::io::open(p) {
            Ok(doc) => {
                let title = doc.title.clone();
                self.ed = Editor::new(doc, if crate::io::is_native(p) { Some(p.to_path_buf()) } else { None }, self.settings.author.clone());
                self.screen = Screen::Editor;
                self.ui.side = None;
                self.ui.dialog = None;
                self.ui.scroll_to = Some(0.0);
                if crate::io::is_native(p) {
                    self.settings.touch_recent(p, &title);
                }
            }
            Err(e) => {
                self.ui.dialog = Some(Dialog::Message { title: "Couldn't open file".into(), body: format!("{}\n\n{}", p.display(), e) });
            }
        }
    }

    /// Save to the current path. Returns true on success; false when it failed or a
    /// file dialog had to be opened (the save then finishes when it closes).
    pub fn save(&mut self, ctx: &egui::Context, ask: bool) -> bool {
        self.save_then(ctx, ask, crate::filepick::AfterSave::Nothing)
    }

    pub fn save_then(&mut self, ctx: &egui::Context, ask: bool, then: crate::filepick::AfterSave) -> bool {
        if ask || self.ed.path.is_none() {
            let name = sanitize(&self.ed.doc.title);
            let d = rfd::FileDialog::new().add_filter("Word document", &["docx"]).set_directory(crate::settings::docs_dir()).set_file_name(format!("{name}.docx"));
            self.pick(ctx, d, true, crate::filepick::Purpose::SaveAs(then));
            return false;
        }
        let path = self.ed.path.clone().unwrap();
        if self.save_to(ctx, path) {
            self.after_save(ctx, then);
            true
        } else {
            false
        }
    }

    fn save_to(&mut self, ctx: &egui::Context, path: PathBuf) -> bool {
        let fmt = crate::io::fmt_of(&path).unwrap_or(Fmt::Docx);
        match crate::io::save(&self.ed.doc, &path, fmt, &mut self.measure, ctx) {
            Ok(()) => {
                if fmt == Fmt::Docx {
                    self.ed.path = Some(path.clone());
                    self.ed.mark_saved();
                    self.ed.last_saved_msg = "Saved to disk".into();
                    let title = self.ed.doc.title.clone();
                    self.settings.touch_recent(&path, &title);
                    self.thumbs.remove(&path);
                    self.toast(ctx, "Saved");
                } else {
                    self.toast(ctx, format!("Saved {}", path.display()));
                }
                true
            }
            Err(e) => {
                self.ui.dialog = Some(Dialog::Message { title: "Couldn't save".into(), body: e.to_string() });
                false
            }
        }
    }

    pub fn download(&mut self, ctx: &egui::Context, fmt: Fmt) {
        let base = sanitize(&self.ed.doc.title);
        let dir = dirs::download_dir().unwrap_or_else(crate::settings::docs_dir);
        let d = rfd::FileDialog::new().add_filter(fmt.label(), &[fmt.ext()]).set_directory(dir).set_file_name(format!("{base}.{}", fmt.ext()));
        self.pick(ctx, d, true, crate::filepick::Purpose::Download(fmt));
    }

    // ------------------------------------------------------------ layout

    pub fn ensure_layout(&mut self, ctx: &egui::Context, pageless_width: f32) {
        let pw = if self.ed.doc.pageless { (pageless_width / (self.ed.zoom * 96.0 / 72.0)) as u32 } else { 0 };
        let key = (self.ed.rev, self.ed.tab, pw);
        if key == self.ed.layout_key {
            return;
        }
        self.ed.fix_sel();
        let mut prev = self.ed.layout.heading_pages.clone();
        let opts_pw = pw as f32;
        for _pass in 0..2 {
            let opts = LayoutOpts { pageless: self.ed.doc.pageless, pageless_width: opts_pw, prev_heading_pages: prev.clone() };
            let cache = &mut self.measure;
            let doc = &self.ed.doc;
            let tab = self.ed.tab;
            let lay = ctx.fonts_mut(|f| {
                let mut m = crate::fonts::EguiMeasure { fonts: f, cache };
                layout_tab(doc, tab, &mut m, &opts)
            });
            let again = lay.has_toc && lay.heading_pages != prev;
            prev = lay.heading_pages.clone();
            self.ed.layout = std::sync::Arc::new(lay);
            if !again {
                break;
            }
        }
        self.measure.clear_if_big();
        self.ed.layout_key = key;
    }

    // ------------------------------------------------------------ actions

    pub fn enabled(&self, a: &Action) -> bool {
        use Action::*;
        let ed = &self.ed;
        let ro = ed.readonly();
        match a {
            Undo => ed.can_undo() && !ro,
            Redo => ed.can_redo() && !ro,
            Copy => !ed.sel.is_caret() || ed.sel_image.is_some(),
            Cut | Delete => (!ed.sel.is_caret() || ed.sel_image.is_some()) && !ro,
            RowAbove | RowBelow | ColLeft | ColRight | DeleteRow | DeleteCol | DeleteTable | DistributeRows | DistributeCols | SortAsc | SortDesc | PinHeader | TableProperties => {
                ed.cur_cell().is_some() && !ro
            }
            MergeCells => ed.cur_cell().is_some() && !ed.sel.is_caret() && ed.sel.anchor.p.cell != ed.sel.head.p.cell && !ro,
            UnmergeCells => ed.cur_cell().is_some() && !ro,
            ImageOptions => ed.sel_image.is_some(),
            AltText | ReplaceImage | ResetImage => ed.sel_image.is_some() && !ro,
            AcceptAll | RejectAll => !ed.all_revisions().is_empty() && !ro,
            OpenLink => ed.caret_link().is_some(),
            RemoveLink => ed.caret_link().is_some() && !ro,
            Columns(_) => !ro,
            _ => !ro || matches!(a, New | NewFromTemplate | Open | MakeCopy | Download(_) | EmailAttachment | CopyFilePath | ShowInFolder | Print | Home | ModeEditing | ModeSuggesting | ModeViewing | ToggleOutline | TogglePrintLayout | ToggleRuler | ToggleNonPrinting | ToggleDarkMode | FullScreen | Zoom(_) | WordCount | Shortcuts | About | SearchMenus | Find | Copy | SelectAll | DocDetails | Preferences | ShowComments | ToggleEquationToolbar | CopyFormat | FindNext | FindPrev),
        }
    }

    pub fn checked(&self, a: &Action) -> Option<bool> {
        use Action::*;
        let ed = &self.ed;
        Some(match a {
            ModeEditing => ed.mode == Mode::Editing,
            ModeSuggesting => ed.mode == Mode::Suggesting,
            ModeViewing => ed.mode == Mode::Viewing,
            ToggleOutline => self.settings.show_outline,
            TogglePrintLayout => !ed.doc.pageless,
            ToggleRuler => self.settings.show_ruler,
            ToggleNonPrinting => self.nonprinting(),
            ToggleDarkMode => self.settings.dark_mode,
            ToggleEquationToolbar => self.settings.show_equation_toolbar,
            ToggleSpellUnderline => self.settings.spell_underline,
            ToggleGrammarUnderline => self.settings.ai_grammar,
            FullScreen => self.ui.full_screen,
            KeepWithNext => ed.cur_para().and_then(|p| p.props.keep_with_next).unwrap_or(false),
            PinHeader => ed.cur_cell().and_then(|(b, _, _)| ed.table(ed.sel.head.story, b)).map(|t| t.pinned_header_rows > 0).unwrap_or(false),
            Style(s) => ed.cur_para().map(|p| p.style == *s).unwrap_or(false),
            Align(al) => ed.cur_para().map(|p| ed.doc.resolve_para(p).align == *al).unwrap_or(false),
            LineSpacing(v) => ed.cur_para().map(|p| ((ed.doc.resolve_para(p).line_spacing * 100.0).round() as u16) == *v).unwrap_or(false),
            Columns(n) => ed.tab().sections().get(ed.current_section()).map(|s| s.1.columns.max(1) == *n).unwrap_or(false),
            _ => return None,
        })
    }

    pub fn nonprinting(&self) -> bool {
        self.ui.nonprinting
    }

    pub fn run(&mut self, ctx: &egui::Context, a: Action) {
        use Action::*;
        let t = now(ctx);
        self.ui.popup = None;
        self.ui.ctx_menu = None;
        if !self.enabled(&a) && !matches!(a, Zoom(_)) {
            return;
        }
        let ed = &mut self.ed;
        match a {
            New => self.leave_doc(ctx, crate::filepick::AfterSave::NewDoc(Box::new(Document::new()))),
            NewFromTemplate => self.ui.dialog = Some(Dialog::Templates),
            Open => self.open_dialog(ctx),
            Save => {
                self.save(ctx, false);
            }
            SaveAs => {
                self.save(ctx, true);
            }
            MakeCopy => {
                let mut d = self.ed.doc.clone();
                d.title = format!("Copy of {}", d.title);
                self.leave_doc(ctx, crate::filepick::AfterSave::NewDoc(Box::new(d)));
                if self.ui.dialog.is_none() {
                    self.toast(ctx, "Copy created");
                }
            }
            Download(f) => self.download(ctx, f),
            EmailAttachment | CopyFilePath | ShowInFolder => {
                if self.ed.path.is_none() || self.ed.dirty() {
                    if !self.save(ctx, self.ed.path.is_none()) {
                        self.toast(ctx, "Save the document first");
                        return;
                    }
                }
                let Some(p) = self.ed.path.clone() else { return };
                match a {
                    EmailAttachment => {
                        let ok = std::process::Command::new("xdg-email").arg("--subject").arg(&self.ed.doc.title).arg("--attach").arg(&p).spawn().is_ok();
                        self.toast(ctx, if ok { "Opening your email app\u{2026}" } else { "No email app found" });
                    }
                    CopyFilePath => {
                        ctx.copy_text(p.display().to_string());
                        self.toast(ctx, "File path copied");
                    }
                    _ => {
                        if let Some(d) = p.parent() {
                            let _ = std::process::Command::new("xdg-open").arg(d).spawn();
                        }
                    }
                }
            }
            Rename => self.ui.title_edit = Some(self.ed.doc.title.clone()),
            PageSetup => self.open_page_setup(),
            Print => {
                let printers = crate::io::pdf::printers();
                self.ui.dialog = Some(Dialog::Print { range: 0, custom: String::new(), dest: 0, printers, scale: 1.0 });
            }
            Home => self.leave_doc(ctx, crate::filepick::AfterSave::Home),
            DocDetails => self.ui.dialog = Some(Dialog::Details),
            Undo => ed.undo(),
            Redo => ed.redo(),
            Cut => {
                self.copy(ctx);
                let ed = &mut self.ed;
                if ed.sel_image.is_some() && ed.sel.is_caret() {
                    self.delete_image(t);
                } else {
                    ed.begin(crate::editor::EditKind::Other, t);
                    ed.delete_selection();
                    ed.changed();
                }
            }
            Copy => self.copy(ctx),
            Paste => self.paste(ctx, false, None),
            PastePlain => self.paste(ctx, true, None),
            SelectAll => ed.select_all(),
            Delete => {
                if ed.sel_image.is_some() && ed.sel.is_caret() {
                    self.delete_image(t);
                } else {
                    ed.delete_forward(false, t);
                }
            }
            Find => {
                ed.show_find = true;
                if !ed.sel.is_caret() {
                    let s = ed.selected_text();
                    if !s.contains('\n') {
                        ed.find.query = s;
                    }
                }
                ed.run_find();
                ctx.memory_mut(|m| m.request_focus(Id::unique("find_box")));
            }
            FindReplace => {
                if !ed.sel.is_caret() {
                    let s = ed.selected_text();
                    if !s.contains('\n') {
                        ed.find.query = s;
                    }
                }
                ed.run_find();
                self.ui.dialog = Some(Dialog::FindReplace);
            }
            ModeEditing => ed.mode = Mode::Editing,
            ModeSuggesting => ed.mode = Mode::Suggesting,
            ModeViewing => ed.mode = Mode::Viewing,
            ToggleOutline => {
                self.settings.show_outline = !self.settings.show_outline;
                self.settings.save();
            }
            TogglePrintLayout => {
                ed.begin(crate::editor::EditKind::Other, t);
                ed.doc.pageless = !ed.doc.pageless;
                ed.changed();
            }
            ToggleRuler => {
                self.settings.show_ruler = !self.settings.show_ruler;
                self.settings.save();
            }
            ToggleNonPrinting => self.ui.nonprinting = !self.ui.nonprinting,
            ToggleDarkMode => {
                self.settings.dark_mode = !self.settings.dark_mode;
                self.settings.save();
                crate::theme::set_dark(self.settings.dark_mode);
                crate::theme::apply_style(ctx);
            }
            ToggleEquationToolbar => {
                self.settings.show_equation_toolbar = !self.settings.show_equation_toolbar;
                self.settings.save();
            }
            FullScreen => {
                self.ui.full_screen = !self.ui.full_screen;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.ui.full_screen));
            }
            Zoom(z) => {
                ed.zoom = z as f32 / 100.0;
                ed.want_scroll = true;
            }
            InsertImage => self.insert_image_dialog(ctx, t, false),
            InsertTable(r, c) => {
                if r == 0 {
                    self.ui.dialog = Some(Dialog::TableInsert);
                } else {
                    self.insert_table(r as usize, c as usize, t);
                }
            }
            InsertDrawing => self.ui.dialog = Some(Dialog::Drawing(Box::new(crate::ui_drawing::DrawState::new(None, None)))),
            InsertChart(k) => self.ui.dialog = Some(Dialog::Chart { spec: Box::new(ChartSpec::sample(k)), at: None, tab: 0, rev: 1 }),
            InsertHRule => {
                let props = CharProps::default();
                ed.insert_run(Run::object(Inline::HRule, props), t);
            }
            InsertEmoji => self.ui.popup = Some(Popup::Emoji),
            InsertFootnote => self.insert_footnote(t),
            BuildingBlock(i) => {
                if let Some((_, _, f)) = crate::templates::BLOCKS.get(i as usize) {
                    let blocks = f(&mut self.ed.doc);
                    self.ed.paste_fragment(blocks, t);
                }
            }
            SpecialChars => self.ui.dialog = Some(Dialog::SpecialChars { search: String::new(), cat: 0 }),
            InsertEquation => self.ui.dialog = Some(Dialog::Equation { src: String::new(), at: None }),
            InsertTab => {
                ed.begin(crate::editor::EditKind::Other, t);
                let n = ed.doc.tabs.len() + 1;
                ed.doc.tabs.push(DocTab::new(&format!("Tab {n}")));
                ed.tab = ed.doc.tabs.len() - 1;
                ed.set_caret(Pos::body(0, 0));
                ed.changed();
                self.settings.show_outline = true;
            }
            Watermark => self.ui.side = Some(Side::Watermark { image: false }),
            InsertHeader => self.edit_hf(true, t),
            InsertFooter => self.edit_hf(false, t),
            PageNumbers(style) => self.insert_page_numbers(style < 2, style % 2 == 1, None, t),
            PageCount => ed.insert_run(Run::object(Inline::PageCount, CharProps::default()), t),
            PageNumberOptions => {
                let first = !ed.tab().first_section.different_first;
                self.ui.dialog = Some(Dialog::PageNumbers { header: false, first, start: "1".into(), cont: true });
            }
            PageBreak => ed.insert_run(Run::object(Inline::PageBreak, CharProps::default()), t),
            ColumnBreak => ed.insert_run(Run::object(Inline::ColumnBreak, CharProps::default()), t),
            SectionBreakNext | SectionBreakCont => {
                if ed.sel.head.story == Story::Body {
                    let sec = ed.tab().sections()[ed.current_section()].1.clone();
                    let mut ns = sec.clone();
                    ns.header_linked = true;
                    ns.footer_linked = true;
                    ns.header = None;
                    ns.footer = None;
                    ns.header_first = None;
                    ns.footer_first = None;
                    ns.page_start = None;
                    let kind = if a == SectionBreakNext { BreakKind::NextPage } else { BreakKind::Continuous };
                    ed.insert_block(Block::SectionBreak(SectionBreak { kind, section: ns }), t);
                }
            }
            InsertLink => self.open_link_editor(ctx),
            InsertComment => {
                if ed.sel.is_caret() {
                    let (a, b) = ed.word_at(&ed.sel.head);
                    if a != b {
                        ed.sel = Selection { anchor: a, head: b };
                    }
                }
                if !ed.sel.is_caret() {
                    self.ui.new_comment = Some((String::new(), None));
                }
            }
            InsertBookmark => {
                let name = format!("bm{:x}", new_id() & 0xffffff);
                ed.insert_run(Run::object(Inline::Bookmark(name), CharProps::default()), t);
                self.toast(ctx, "Bookmark added");
            }
            InsertToc(i) => {
                let style = match i {
                    0 => TocStyle::PlainNumbers,
                    1 => TocStyle::Dotted,
                    _ => TocStyle::Links,
                };
                if ed.sel.head.story == Story::Body {
                    ed.insert_block(Block::Toc(Toc { id: new_id(), style, show_numbers: style != TocStyle::Links, show_links: true, levels: 3 }), t);
                }
            }
            Bold => ed.toggle(t, |c| c.bold, |p, v| p.bold = Some(v)),
            Italic => ed.toggle(t, |c| c.italic, |p, v| p.italic = Some(v)),
            Underline => ed.toggle(t, |c| c.underline, |p, v| p.underline = Some(v)),
            Strike => ed.toggle(t, |c| c.strike, |p, v| p.strike = Some(v)),
            Superscript => ed.toggle(t, |c| c.vert == VertAlign::Super, |p, v| p.vert = Some(if v { VertAlign::Super } else { VertAlign::Baseline })),
            Subscript => ed.toggle(t, |c| c.vert == VertAlign::Sub, |p, v| p.vert = Some(if v { VertAlign::Sub } else { VertAlign::Baseline })),
            SizeUp | SizeDown => {
                let cur = ed.caret_char().size;
                let nv = step_size(cur, a == SizeUp);
                ed.apply_char(t, move |c| c.size = Some(nv));
            }
            CapsLower | CapsUpper | CapsTitle => self.change_case(a, t),
            Style(s) => ed.set_style(s, t),
            UpdateStyle => ed.update_style_to_match(t),
            SaveDefaultStyles => {
                self.settings.default_styles = Some(self.ed.doc.styles.clone());
                self.settings.save();
                self.toast(ctx, "Saved as your default styles");
            }
            UseDefaultStyles => {
                if let Some(st) = self.settings.default_styles.clone() {
                    self.ed.begin(crate::editor::EditKind::Other, t);
                    self.ed.doc.styles = st;
                    self.ed.changed();
                }
            }
            ResetStyles => {
                ed.begin(crate::editor::EditKind::Other, t);
                ed.doc.styles = StyleSheet::default();
                ed.changed();
            }
            Align(al) => ed.apply_para(t, |p| p.props.align = Some(al)),
            IndentMore => ed.indent(1, t),
            IndentLess => ed.indent(-1, t),
            IndentOptions => {
                let p = ed.cur_para().cloned().unwrap_or_default();
                let rp = ed.doc.resolve_para(&p);
                let special = if rp.indent_first > 0.0 { 1 } else if rp.indent_first < 0.0 { 2 } else { 0 };
                self.ui.dialog = Some(Dialog::IndentOptions { left: fmt_in(rp.indent_left), right: fmt_in(rp.indent_right), special, by: fmt_in(rp.indent_first.abs()) });
            }
            LineSpacing(v) => ed.apply_para(t, |p| p.props.line_spacing = Some(v as f32 / 100.0)),
            CustomSpacing => {
                let p = ed.cur_para().cloned().unwrap_or_default();
                let rp = ed.doc.resolve_para(&p);
                self.ui.dialog = Some(Dialog::CustomSpacing { line: format!("{:.2}", rp.line_spacing), before: format!("{}", rp.space_before), after: format!("{}", rp.space_after) });
            }
            AddSpaceBefore => ed.apply_para(t, |p| p.props.space_before = Some(if p.props.space_before.unwrap_or(0.0) > 0.0 { 0.0 } else { 10.0 })),
            AddSpaceAfter => ed.apply_para(t, |p| p.props.space_after = Some(if p.props.space_after.unwrap_or(0.0) > 0.0 { 0.0 } else { 10.0 })),
            KeepWithNext => ed.apply_para(t, |p| p.props.keep_with_next = Some(!p.props.keep_with_next.unwrap_or(false))),
            Columns(n) => {
                let si = ed.current_section();
                ed.begin(crate::editor::EditKind::Other, t);
                ed.tab_mut().section_mut(si).columns = n;
                ed.changed();
                if n > 1 {
                    self.toast(ctx, "Columns are kept in the file; WayType shows them as a single column");
                }
            }
            Bullets(p) => ed.toggle_list(ListKind::Bullet, if p == 255 { None } else { Some(p) }, t),
            Numbered(p) => ed.toggle_list(ListKind::Numbered, if p == 255 { None } else { Some(p) }, t),
            Checklist => ed.toggle_list(ListKind::Check, None, t),
            RestartNumbering => {
                if let Some(li) = ed.cur_para().and_then(|p| p.list.clone()) {
                    let kind = ed.doc.lists.get(&li.list).map(|d| d.kind).unwrap_or(ListKind::Numbered);
                    let preset = ed.doc.lists.get(&li.list).map(|d| d.preset).unwrap_or(0);
                    ed.begin(crate::editor::EditKind::Other, t);
                    let nid = ed.doc.new_list(kind, preset);
                    let pos = ed.sel.head;
                    // this paragraph and following ones of the same list
                    let blocks = ed.blocks(pos.story).to_vec();
                    let all = all_paras(&blocks);
                    if let Some(b) = ed.blocks_mut(pos.story) {
                        for pi in all.into_iter().filter(|p| *p >= pos.p) {
                            if let Some(p) = para_in_mut(b, pi) {
                                if let Some(l) = &mut p.list {
                                    if l.list == li.list {
                                        l.list = nid;
                                    }
                                }
                            }
                        }
                    }
                    ed.changed();
                }
            }
            HeaderFooterOptions => {
                let s = ed.tab().sections()[ed.current_section()].1.clone();
                self.ui.dialog = Some(Dialog::HfFormat { header: fmt_in(s.header_margin), footer: fmt_in(s.footer_margin), diff_first: s.different_first });
            }
            ToggleOrientation => {
                let si = ed.current_section();
                ed.begin(crate::editor::EditKind::Other, t);
                let s = ed.tab_mut().section_mut(si);
                s.landscape = !s.landscape;
                ed.changed();
            }
            TableProperties => self.open_table_props(),
            ImageOptions => self.ui.side = Some(Side::ImageOptions),
            AltText => {
                if let Some(img) = ed.selected_image_obj() {
                    self.ui.dialog = Some(Dialog::AltText { title: img.alt_title.clone(), desc: img.alt_text.clone() });
                }
            }
            ReplaceImage => self.insert_image_dialog(ctx, t, true),
            ResetImage => ed.update_image(t, |img| {
                img.opacity = 1.0;
                img.brightness = 0.0;
                img.contrast = 0.0;
                img.recolor = Recolor::None;
                img.rotation = 0.0;
                img.crop = [0.0; 4];
            }),
            ClearFormatting => ed.clear_formatting(t),
            BordersShading => {
                let p = ed.cur_para().cloned().unwrap_or_default();
                let b = p.props.border.clone().unwrap_or(ParaBorder { top: false, bottom: false, left: false, right: false, color: Rgb::BLACK, width: 1.0, padding: 4.0 });
                self.ui.dialog = Some(Dialog::Borders { top: b.top, bottom: b.bottom, left: b.left, right: b.right, width: format!("{}", b.width), color: b.color, bg: p.props.shading, pad: format!("{}", b.padding) });
            }
            PaintFormat => {
                if ed.paint_fmt.is_some() {
                    ed.paint_fmt = None;
                } else {
                    let p = ed.cur_para().cloned().unwrap_or_default();
                    ed.paint_fmt = Some((caret_format(ed), p.props.clone(), p.style, false));
                }
            }
            CopyFormat => {
                ed.copied_fmt = Some(caret_format(ed));
                self.toast(ctx, "Text formatting copied".to_string());
            }
            PasteFormat => {
                if let Some(cp) = ed.copied_fmt.clone() {
                    ed.apply_char(t, move |c| *c = cp.clone());
                }
            }
            FindNext | FindPrev => {
                if ed.find.query.is_empty() {
                    self.run(ctx, Find);
                } else {
                    ed.find_step(if a == FindNext { 1 } else { -1 });
                }
            }
            MoveParaUp => ed.move_paras(-1, t),
            MoveParaDown => ed.move_paras(1, t),
            SpellCheck => self.next_spelling(),
            ToggleSpellUnderline => {
                self.settings.spell_underline = !self.settings.spell_underline;
                self.settings.save();
            }
            ToggleGrammarUnderline => {
                self.settings.ai_grammar = !self.settings.ai_grammar;
                self.settings.save();
                if self.settings.ai_grammar {
                    self.assist.lm.load();
                }
            }
            WordCount => self.ui.dialog = Some(Dialog::WordCount),
            Citations => self.ui.side = Some(Side::Citations { form: None, editing: None }),
            Preferences => self.ui.dialog = Some(Dialog::Preferences { tab: 0 }),
            AcceptAll => ed.accept_all(true, t),
            RejectAll => ed.accept_all(false, t),
            ReviewSuggestions => self.ui.side = Some(Side::Suggestions),
            Shortcuts => self.ui.dialog = Some(Dialog::Shortcuts { search: String::new(), section: 0 }),
            About => self.ui.dialog = Some(Dialog::About),
            SearchMenus => {
                self.ui.search.clear();
                self.ui.popup = Some(Popup::SearchMenus);
                self.ui.popup_opened_frame = self.ui.frame;
            }
            RowAbove | RowBelow | ColLeft | ColRight | DeleteRow | DeleteCol | DeleteTable | MergeCells | UnmergeCells | DistributeRows | DistributeCols | SortAsc | SortDesc | PinHeader => {
                crate::table_ops::run(self, a, t)
            }
            ShowComments => self.ui.side = Some(Side::Comments),
            OpenLink => {
                if let Some((l, _, _)) = ed.caret_link() {
                    self.follow_link(ctx, &l);
                }
            }
            RemoveLink => {
                if let Some((_, s, e)) = ed.caret_link() {
                    ed.begin(crate::editor::EditKind::Other, t);
                    if let Some(b) = ed.blocks_mut(s.story) {
                        apply_runs(b, s, e, &|r: &mut Run| {
                            r.link = None;
                        });
                    }
                    ed.changed();
                }
            }
            CopyHeadingLink => {
                if let Some(p) = ed.cur_para() {
                    let id = p.id;
                    ctx.copy_text(format!("#heading={id}"));
                    self.toast(ctx, "Heading link copied");
                }
            }
            TocRefresh => {
                ed.rev += 1;
                self.toast(ctx, "Table of contents updated");
            }
        }
    }

    pub fn open_page_setup(&mut self) {
        let ed = &self.ed;
        let s = ed.tab().sections()[ed.current_section()].1.clone();
        let (w, h) = (s.size.w.min(s.size.h), s.size.w.max(s.size.h));
        let size = PAPER_SIZES.iter().position(|(_, pw, ph)| (pw - w).abs() < 1.5 && (ph - h).abs() < 1.5).unwrap_or(0);
        self.ui.dialog = Some(Dialog::PageSetup {
            pageless: ed.doc.pageless,
            apply: 0,
            landscape: s.landscape,
            size,
            color: ed.doc.page_color,
            m: [fmt_in(s.margins.top), fmt_in(s.margins.bottom), fmt_in(s.margins.left), fmt_in(s.margins.right)],
        });
    }

    pub fn open_table_props(&mut self) {
        let ed = &self.ed;
        if let Some((b, r, c)) = ed.cur_cell() {
            if let Some(t) = ed.table(ed.sel.head.story, b) {
                let cell = &t.rows[r].cells[c];
                self.ui.dialog = Some(Dialog::TableProps {
                    border_color: t.border_color,
                    border_w: format!("{}", t.border_width),
                    bg: cell.bg,
                    valign: cell.v_align,
                    col_w: fmt_in(t.col_widths.get(c).copied().unwrap_or(72.0)),
                    row_h: fmt_in(t.rows[r].min_height),
                    pad: format!("{:.3}", t.cell_padding / 72.0),
                    align: t.align,
                    pin: t.pinned_header_rows > 0,
                });
            }
        }
    }

    fn change_case(&mut self, a: Action, t: f64) {
        let ed = &mut self.ed;
        if ed.sel.is_caret() {
            let (s, e) = ed.word_at(&ed.sel.head);
            ed.sel = Selection { anchor: s, head: e };
        }
        let (s, e) = ed.sel.ordered();
        let head_is_end = ed.sel.head == e;
        ed.begin(crate::editor::EditKind::Other, t);
        let title = a == Action::CapsTitle;
        let upper = a == Action::CapsUpper;
        let mut new_end = e;
        if let Some(b) = ed.blocks_mut(s.story) {
            for pi in paras_between(b, s.p, e.p) {
                let Some(p) = para_in_mut(b, pi) else { continue };
                let a0 = if pi == s.p { s.off } else { 0 };
                let b0 = if pi == e.p { e.off } else { p.len() };
                let before = p.len();
                // title case: a word starts after whitespace, also across run boundaries
                let prev = if a0 == 0 { None } else { p.raw_text().chars().nth(a0 - 1) };
                let start = std::cell::Cell::new(prev.map(|c| c.is_whitespace()).unwrap_or(true));
                para_apply_char(p, a0, b0, &|r: &mut Run| {
                    if r.inline.is_some() {
                        return;
                    }
                    r.text = if title {
                        let mut out = String::new();
                        for ch in r.text.chars() {
                            if start.get() && ch.is_alphabetic() {
                                out.extend(ch.to_uppercase());
                                start.set(false);
                            } else {
                                out.extend(ch.to_lowercase());
                                start.set(ch.is_whitespace());
                            }
                        }
                        out
                    } else if upper {
                        r.text.to_uppercase()
                    } else {
                        r.text.to_lowercase()
                    };
                });
                // case mapping can change the length ("ß" -> "SS")
                if pi == e.p {
                    new_end.off = (e.off + p.len()).saturating_sub(before);
                }
            }
        }
        ed.sel = if head_is_end { Selection { anchor: s, head: new_end } } else { Selection { anchor: new_end, head: s } };
        ed.changed();
    }

    pub fn insert_table(&mut self, r: usize, c: usize, t: f64) {
        let width = {
            let ed = &self.ed;
            let si = ed.current_section();
            ed.tab().sections()[si].1.content_width()
        };
        let table = Table::new(r, c, width);
        let ed = &mut self.ed;
        let story = ed.sel.head.story;
        ed.insert_block(Block::Table(table), t);
        // place caret into the first cell
        let pos = ed.sel.head;
        if pos.p.block > 0 {
            let tb = pos.p.block as usize - 1;
            if matches!(ed.blocks(story).get(tb), Some(Block::Table(_))) {
                ed.set_caret(Pos { story, p: PIdx::in_cell(tb, 0, 0, 0), off: 0 });
            }
        }
    }

    pub fn insert_image_dialog(&mut self, ctx: &egui::Context, t: f64, replace: bool) {
        let d = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "gif", "bmp", "webp", "tif", "tiff"]);
        self.pick(ctx, d, false, crate::filepick::Purpose::InsertImage { t, replace });
    }

    pub fn insert_image_bytes(&mut self, bytes: Vec<u8>, t: f64, replace: bool) {
        let ed = &mut self.ed;
        let Some((key, w, h)) = ed.doc.add_image(bytes) else { return };
        let maxw = ed.tab().sections()[ed.current_section()].1.content_width();
        let mut iw = w as f32 * 0.75;
        let mut ih = h as f32 * 0.75;
        if iw > maxw {
            ih *= maxw / iw;
            iw = maxw;
        }
        if replace && ed.sel_image.is_some() {
            let (ow, _) = ed.selected_image_obj().map(|i| (i.width, i.height)).unwrap_or((iw, ih));
            ed.update_image(t, move |img| {
                img.key = key;
                img.height = ow * h as f32 / w.max(1) as f32;
                img.width = ow;
                img.source = ImageSource::Raster;
            });
            return;
        }
        let obj = ImageObj::new(key, iw, ih);
        let pos = ed.sel.start();
        ed.insert_run(Run::object(Inline::Image(obj), CharProps::default()), t);
        ed.sel_image = Some(pos);
        ed.sel = Selection::caret(Pos { off: pos.off + 1, ..pos });
    }

    pub fn delete_image(&mut self, t: f64) {
        let ed = &mut self.ed;
        if ed.readonly() {
            return;
        }
        // the selection must still point at an image (it may be stale after an undo)
        if ed.selected_image_obj().is_none() {
            ed.sel_image = None;
            return;
        }
        if let Some(pos) = ed.sel_image.take() {
            ed.begin(crate::editor::EditKind::Other, t);
            ed.sel = Selection { anchor: pos, head: Pos { off: pos.off + 1, ..pos } };
            ed.delete_selection();
            ed.sel = Selection::caret(pos);
            ed.changed();
        }
    }

    fn insert_footnote(&mut self, t: f64) {
        let ed = &mut self.ed;
        if ed.sel.head.story != Story::Body {
            return;
        }
        ed.begin(crate::editor::EditKind::Other, t);
        let id = ed.doc.next_footnote;
        ed.doc.next_footnote += 1;
        let mut fp = Paragraph::new(StyleId::Normal);
        fp.mark.size = Some(10.0);
        ed.tab_mut().footnotes.insert(id, vec![Block::Para(fp)]);
        let pos = ed.delete_selection();
        if let Some(b) = ed.blocks_mut(Story::Body) {
            if let Some(p) = para_in_mut(b, pos.p) {
                para_insert_runs(p, pos.off, vec![Run::object(Inline::FootnoteRef(id), CharProps::default())]);
            }
        }
        ed.changed();
        ed.set_caret(Pos { story: Story::Footnote(id), p: PIdx::top(0), off: 0 });
    }

    pub fn edit_hf(&mut self, header: bool, t: f64) {
        let ed = &mut self.ed;
        let si = ed.current_section();
        let page_first = ed.layout.pages.get(ed.page_hint.unwrap_or(0)).map(|p| p.first_of_section).unwrap_or(false);
        let sec = ed.tab().sections()[si].1.clone();
        let kind = if sec.different_first && page_first { HfKind::First } else { HfKind::Default };
        // find owning section (link to previous)
        let mut owner = si;
        loop {
            let s = &ed.tab().sections()[owner].1;
            if s.hf(header, kind).is_some() || owner == 0 || !(if header { s.header_linked } else { s.footer_linked }) {
                break;
            }
            owner -= 1;
        }
        if ed.tab().sections()[owner].1.hf(header, kind).is_none() {
            ed.begin(crate::editor::EditKind::Other, t);
            *ed.tab_mut().section_mut(owner).hf_mut(header, kind) = Some(HeaderFooter::empty());
            ed.changed();
        }
        let story = if header { Story::Header { section: owner as u16, kind } } else { Story::Footer { section: owner as u16, kind } };
        let len = ed.tab().para(story, PIdx::top(0)).map(|p| p.len()).unwrap_or(0);
        ed.set_caret(Pos { story, p: PIdx::top(0), off: len });
    }

    /// Add a page number to the header/footer that the current section shows (keeping
    /// what's already there). `page_start`: `Some(v)` also sets the section's first number.
    pub fn insert_page_numbers(&mut self, header: bool, skip_first: bool, page_start: Option<Option<u32>>, t: f64) {
        let ed = &mut self.ed;
        if ed.readonly() {
            return;
        }
        let si = ed.current_section();
        // the section whose header/footer this one shows (link to previous)
        let mut owner = si;
        loop {
            let s = &ed.tab().sections()[owner].1;
            if s.hf(header, HfKind::Default).is_some() || owner == 0 || !(if header { s.header_linked } else { s.footer_linked }) {
                break;
            }
            owner -= 1;
        }
        ed.begin(crate::editor::EditKind::Other, t);
        fn add_number(hf: &mut Option<HeaderFooter>) {
            let hf = hf.get_or_insert_with(HeaderFooter::empty);
            let mut has = false;
            for_each_para(&hf.blocks, &mut |p| has |= p.runs.iter().any(|r| matches!(r.inline.as_deref(), Some(Inline::PageNumber))));
            if has {
                return;
            }
            let num = Run::object(Inline::PageNumber, CharProps::default());
            match hf.blocks.as_mut_slice() {
                [Block::Para(p)] if p.is_empty() => {
                    p.props.align = Some(Align::Right);
                    p.runs.push(num);
                }
                _ => {
                    let mut p = Paragraph::new(StyleId::Normal);
                    p.props.align = Some(Align::Right);
                    p.runs.push(num);
                    hf.blocks.push(Block::Para(p));
                }
            }
        }
        {
            let sec = ed.tab_mut().section_mut(owner);
            add_number(sec.hf_mut(header, HfKind::Default));
            if skip_first {
                sec.different_first = true;
                sec.hf_mut(header, HfKind::First).get_or_insert_with(HeaderFooter::empty);
            } else if sec.different_first {
                add_number(sec.hf_mut(header, HfKind::First));
            }
        }
        if let Some(start) = page_start {
            ed.tab_mut().section_mut(si).page_start = start;
        }
        ed.changed();
    }

    pub fn open_link_editor(&mut self, ctx: &egui::Context) {
        let ed = &self.ed;
        let (range, text, url) = if let Some((l, s, e)) = ed.caret_link() {
            let t = range_text(ed.blocks(s.story), s, e);
            (Some((s, e)), t, l)
        } else if !ed.sel.is_caret() {
            let (s, e) = ed.sel.ordered();
            (Some((s, e)), ed.selected_text(), String::new())
        } else {
            (None, String::new(), String::new())
        };
        let anchor = crate::render::caret_rect(ed, &self.view).map(|r| r.left_bottom()).unwrap_or(ctx.content_rect().center());
        self.ui.link_edit = Some(LinkEdit { text, url, range, anchor, focus: true });
    }

    pub fn apply_link(&mut self, ctx: &egui::Context, le: LinkEdit) {
        let t = now(ctx);
        let url = normalize_url(&le.url);
        let ed = &mut self.ed;
        match le.range {
            Some((s, e)) => {
                ed.begin(crate::editor::EditKind::Other, t);
                let cur = range_text(ed.blocks(s.story), s, e);
                if !le.text.is_empty() && le.text != cur {
                    let tmpl = ed.para(&s).and_then(|p| p.run_at(s.off + 1)).filter(|r| r.inline.is_none()).cloned().unwrap_or_default();
                    ed.sel = Selection { anchor: s, head: e };
                    let at = ed.delete_selection();
                    let mut r = Run { text: le.text.clone(), inline: None, rev: None, ..tmpl };
                    r.link = if url.is_empty() { None } else { Some(url.clone()) };
                    if ed.mode == Mode::Suggesting {
                        let id = ed.doc.next_rev;
                        ed.doc.next_rev += 1;
                        r.rev = Some(Revision { id, kind: RevKind::Insert, author: ed.author.clone(), date: crate::editor::iso_now() });
                    }
                    if let Some(p) = ed.tab_mut().para_mut(at.story, at.p) {
                        para_insert_runs(p, at.off, vec![r]);
                    }
                    ed.sel = Selection::caret(Pos { off: at.off + le.text.chars().count(), ..at });
                } else if let Some(b) = ed.blocks_mut(s.story) {
                    let u = url.clone();
                    apply_runs(b, s, e, &move |r: &mut Run| r.link = if u.is_empty() { None } else { Some(u.clone()) });
                }
                ed.changed();
            }
            None => {
                if url.is_empty() {
                    return;
                }
                let text = if le.text.is_empty() { le.url.clone() } else { le.text.clone() };
                ed.begin(crate::editor::EditKind::Other, t);
                let pos = ed.sel.head;
                let props = ed.para(&pos).and_then(|p| p.run_at(pos.off)).map(|r| r.props.clone()).unwrap_or_default();
                let mut r = Run::text(text.clone(), props);
                r.link = Some(url);
                if let Some(b) = ed.blocks_mut(pos.story) {
                    if let Some(p) = para_in_mut(b, pos.p) {
                        para_insert_runs(p, pos.off, vec![r]);
                    }
                }
                ed.sel = Selection::caret(Pos { off: pos.off + text.chars().count(), ..pos });
                ed.changed();
            }
        }
    }

    pub fn follow_link(&mut self, ctx: &egui::Context, link: &str) {
        if let Some(id) = link.strip_prefix("#heading=") {
            if let Ok(id) = id.parse::<u64>() {
                if let Some(p) = self.ed.heading_pos(id) {
                    self.ed.set_caret(p);
                    return;
                }
            }
        }
        if let Some(name) = link.strip_prefix("#bookmark=") {
            if let Some(p) = self.ed.bookmark_pos(name) {
                self.ed.set_caret(p);
                return;
            }
        }
        if link.starts_with('#') {
            return;
        }
        ctx.open_url(egui::OpenUrl::new_tab(link));
    }

    pub fn copy(&mut self, ctx: &egui::Context) {
        let ed = &self.ed;
        let frag = if ed.sel_image.is_some() && ed.sel.is_caret() {
            let pos = ed.sel_image.unwrap();
            slice(ed.blocks(pos.story), pos, Pos { off: pos.off + 1, ..pos })
        } else {
            ed.selected_fragment()
        };
        let text = if ed.sel.is_caret() { String::new() } else { ed.selected_text() };
        let mut images = std::collections::BTreeMap::new();
        for b in &frag {
            collect_image_keys(b, &mut |k| {
                if let Some(d) = ed.doc.images.get(k) {
                    images.insert(k.to_string(), d.clone());
                }
            });
        }
        let footnotes = footnote_refs(&frag).into_iter().filter_map(|id| ed.tab().footnotes.get(&id).map(|b| (id, b.clone()))).collect();
        let html = crate::io::html::fragment_html(&self.ed.doc, &frag);
        self.clip = Some(Clip { text: text.clone(), frag, images, footnotes });
        let ok = arboard::Clipboard::new().map(|mut cb| cb.set_html(html, Some(text.clone())).is_ok() || cb.set_text(text.clone()).is_ok()).unwrap_or(false);
        if !ok {
            ctx.copy_text(text);
        }
    }

    /// Paste: internal rich content when it matches the system clipboard, else text/image.
    pub fn paste(&mut self, ctx: &egui::Context, plain: bool, event_text: Option<String>) {
        if self.ed.readonly() {
            return;
        }
        let t = now(ctx);
        let sys_text = event_text.or_else(|| arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok()));
        if let Some(Clip { text: txt, frag, images, footnotes }) = self.clip.clone() {
            // Our copy is still current when the system clipboard holds its text. With no
            // text there (an image copied elsewhere, or no clipboard access) only an
            // object-only copy of ours, whose text is empty, still counts.
            let same = match sys_text.as_deref() {
                Some(s) => s.replace("\r\n", "\n") == txt.replace("\r\n", "\n"),
                None => txt.is_empty() && !Self::clipboard_has_image(),
            };
            if same && !frag.is_empty() {
                if plain {
                    self.ed.paste_plain(&txt, t);
                } else {
                    for (k, d) in images {
                        self.ed.doc.images.entry(k).or_insert(d);
                    }
                    let mut frag = frag;
                    let taken = doc_para_ids(&self.ed.doc);
                    renumber_ids(&mut frag, &taken);
                    // pasted footnote references get their own copy of the footnote body
                    let refs = footnote_refs(&frag);
                    let mut map = std::collections::HashMap::new();
                    let mut bodies = Vec::new();
                    if self.ed.sel.head.story == Story::Body {
                        for id in refs {
                            if map.contains_key(&id) {
                                continue;
                            }
                            let nid = self.ed.doc.next_footnote + map.len() as u32;
                            let mut body = footnotes.get(&id).cloned().unwrap_or_else(|| {
                                let mut p = Paragraph::new(StyleId::Normal);
                                p.mark.size = Some(10.0);
                                vec![Block::Para(p)]
                            });
                            renumber_ids(&mut body, &taken);
                            map.insert(id, nid);
                            bodies.push((nid, body));
                        }
                        remap_footnotes(&mut frag, &map);
                    } else {
                        // footnotes only live in the body: drop the references
                        for_each_para_mut(&mut frag, &mut |p| {
                            p.runs.retain(|r| !matches!(r.inline.as_deref(), Some(Inline::FootnoteRef(_))));
                        });
                    }
                    self.ed.paste_fragment(frag, t);
                    if !bodies.is_empty() {
                        // part of the paste's undo step (paste_fragment just recorded it)
                        self.ed.doc.next_footnote += bodies.len() as u32;
                        for (id, b) in bodies {
                            self.ed.tab_mut().footnotes.insert(id, b);
                        }
                        self.ed.changed();
                    }
                }
                return;
            }
        }
        if let Some(s) = &sys_text {
            if !s.is_empty() {
                self.ed.paste_plain(s, t);
                return;
            }
        }
        // image on the clipboard
        if let Ok(mut cb) = arboard::Clipboard::new() {
            if let Ok(img) = cb.get_image() {
                if let Some(buf) = image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned()) {
                    let mut png = Vec::new();
                    if image::DynamicImage::ImageRgba8(buf).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).is_ok() {
                        self.insert_image_bytes(png, t, false);
                    }
                }
            }
        }
    }

    fn clipboard_has_image() -> bool {
        arboard::Clipboard::new().ok().map(|mut c| c.get_image().is_ok()).unwrap_or(false)
    }

    pub fn next_spelling(&mut self) {
        crate::ai::refresh_marks(self);
        // find the next misspelled word after the caret
        let ed = &self.ed;
        let start = ed.sel.end();
        // every paragraph of every story (body, headers/footers, footnotes), in order
        let all: Vec<(Story, PIdx)> = ed.tab().stories().into_iter().flat_map(|s| all_paras(ed.blocks(s)).into_iter().map(move |p| (s, p))).collect();
        let first = all.iter().position(|(s, p)| *s == start.story && *p >= start.p).unwrap_or(0);
        let mut found = None;
        'outer: for pass in 0..2 {
            let range = if pass == 0 { first..all.len() } else { 0..(first + 1).min(all.len()) };
            for (story, pi) in &all[range] {
                let (story, pi) = (*story, pi);
                let Some(p) = para_in(ed.blocks(story), *pi) else { continue };
                let chars: Vec<char> = p.raw_text().chars().collect();
                let skip_before = |a: usize| pass == 0 && story == start.story && *pi == start.p && a < start.off;
                let mut spelling = None;
                let mut i = 0;
                while i < chars.len() {
                    if chars[i].is_alphabetic() {
                        let a = i;
                        while i < chars.len() && (chars[i].is_alphabetic() || chars[i] == '\'' || chars[i] == '\u{2019}') {
                            i += 1;
                        }
                        if skip_before(a) {
                            continue;
                        }
                        let w: String = chars[a..i].iter().collect();
                        if self.spell.misspelled(&w) {
                            spelling = Some((a, i, w));
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                // a grammar suggestion earlier in the paragraph comes first
                let grammar = self.assist.marks.get(&(story, *pi)).and_then(|ms| ms.iter().filter(|m| !skip_before(m.a)).min_by_key(|m| m.a)).cloned();
                match (spelling, grammar) {
                    (Some((a, _, _)), Some(m)) if m.a < a => {
                        found = Some((Pos { story, p: *pi, off: m.a }, Pos { story, p: *pi, off: m.b }, m.orig.clone(), Some(m)));
                        break 'outer;
                    }
                    (Some((a, b, w)), _) => {
                        found = Some((Pos { story, p: *pi, off: a }, Pos { story, p: *pi, off: b }, w, None));
                        break 'outer;
                    }
                    (None, Some(m)) => {
                        found = Some((Pos { story, p: *pi, off: m.a }, Pos { story, p: *pi, off: m.b }, m.orig.clone(), Some(m)));
                        break 'outer;
                    }
                    (None, None) => {}
                }
            }
        }
        match found {
            Some((a, b, w, mark)) => {
                let (sugg, grammar) = match mark {
                    Some(m) => (vec![m.with], Some(m.sentence)),
                    None => (self.spell.suggest(&w), None),
                };
                self.ed.sel = Selection { anchor: a, head: b };
                self.ed.want_scroll = true;
                self.ui.dialog = Some(Dialog::SpellCheck { word: Some((a, b, w)), sugg, grammar });
            }
            None => self.ui.dialog = Some(Dialog::SpellCheck { word: None, sugg: vec![], grammar: None }),
        }
    }

    pub fn image_obj_at(&self, pos: &Pos) -> Option<ImageObj> {
        let p = self.ed.para(pos)?;
        let (ri, _) = p.locate(pos.off + 1);
        match p.runs.get(ri)?.inline.as_deref()? {
            Inline::Image(i) => Some(i.clone()),
            _ => None,
        }
    }
}

/// Rich content copied inside WayType.
#[derive(Clone)]
pub struct Clip {
    /// Plain text put on the system clipboard (to tell whether it still holds our copy).
    pub text: String,
    pub frag: Vec<Block>,
    pub images: std::collections::BTreeMap<String, ImageData>,
    /// Bodies of the footnotes referenced in `frag`.
    pub footnotes: std::collections::BTreeMap<u32, Vec<Block>>,
}

pub fn collect_image_keys(b: &Block, f: &mut dyn FnMut(&str)) {
    match b {
        Block::Para(p) => {
            for r in &p.runs {
                if let Some(i) = &r.inline {
                    if let Inline::Image(img) = &**i {
                        f(&img.key);
                    }
                }
            }
        }
        Block::Table(t) => {
            for r in &t.rows {
                for c in &r.cells {
                    for b in &c.blocks {
                        collect_image_keys(b, f);
                    }
                }
            }
        }
        _ => {}
    }
}

pub fn step_size(cur: f32, up: bool) -> f32 {
    let sizes = [6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 18.0, 24.0, 30.0, 36.0, 48.0, 60.0, 72.0, 96.0];
    if up {
        sizes.iter().copied().find(|s| *s > cur + 0.01).unwrap_or(cur + 1.0).min(400.0)
    } else {
        sizes.iter().rev().copied().find(|s| *s < cur - 0.01).unwrap_or((cur - 1.0).max(1.0))
    }
}

pub fn fmt_in(pt: f32) -> String {
    let v = pt / 72.0;
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn parse_in(s: &str) -> Option<f32> {
    s.trim().trim_end_matches('"').trim().parse::<f32>().ok().map(|v| v * 72.0)
}

pub fn normalize_url(u: &str) -> String {
    let u = u.trim();
    if u.is_empty() || u.starts_with('#') || u.contains("://") || u.starts_with("mailto:") {
        return u.to_string();
    }
    if u.contains('@') && !u.contains('/') {
        return format!("mailto:{u}");
    }
    format!("https://{u}")
}

pub fn sanitize(s: &str) -> String {
    let t: String = s.chars().map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let t = t.trim().to_string();
    if t.is_empty() { "Untitled document".into() } else { t }
}

impl eframe::App for App {
    #[cfg(debug_assertions)]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.automation.hook(ctx, raw);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.ui.frame += 1;
        self.tex.gc();
        self.poll_picker(&ctx);
        let title = match self.screen {
            Screen::Home => "WayType".to_string(),
            Screen::Editor => format!("{}{} - WayType", if self.ed.dirty() { "\u{2022} " } else { "" }, self.ed.doc.title),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        if ctx.input(|i| i.viewport().close_requested()) && self.screen == Screen::Editor && self.ed.dirty() && !self.quit_requested {
            if self.ed.path.is_some() {
                if !self.save(&ctx, false) {
                    // keep the window: the failure is reported in a dialog
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
            } else if !self.ed.doc.is_blank() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.ui.dialog = Some(Dialog::ConfirmClose { then: crate::filepick::AfterSave::Quit });
            }
        }
        // dropped files
        let dropped: Vec<egui::DroppedFileHandle> = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            let p = f.path().to_path_buf();
            if !p.as_os_str().is_empty() {
                let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                if ["png", "jpg", "jpeg", "gif", "bmp", "webp"].contains(&ext.as_str()) && self.screen == Screen::Editor {
                    if let Ok(b) = std::fs::read(&p) {
                        self.insert_image_bytes(b, now(&ctx), false);
                    }
                } else {
                    self.leave_doc(&ctx, crate::filepick::AfterSave::Open(p));
                    break;
                }
            }
        }
        match self.screen {
            Screen::Home => crate::ui_home::show(self, ui),
            Screen::Editor => {
                crate::ui_chrome::global_shortcuts(self, &ctx);
                crate::ui_chrome::show(self, ui);
            }
        }
        crate::ui_dialogs::show(self, &ctx);
        crate::ui_chrome::show_toast(self, &ctx);
    }

    fn on_exit(&mut self) {
        self.settings.save();
    }
}

/// The caret's complete text formatting, as explicit properties.
fn caret_format(ed: &crate::editor::Editor) -> CharProps {
    let rc = ed.caret_char();
    CharProps {
        font: Some(rc.font),
        size: Some(rc.size),
        bold: Some(rc.bold),
        italic: Some(rc.italic),
        underline: Some(rc.underline),
        strike: Some(rc.strike),
        color: Some(rc.color),
        highlight: rc.highlight,
        vert: Some(rc.vert),
    }
}
