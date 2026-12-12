//! Editing state and commands for one open document.

use std::path::PathBuf;
use std::sync::Arc;

use unicode_segmentation::UnicodeSegmentation;

use crate::layout::{DocLayout, LineKind};
use crate::model::ops::*;
use crate::model::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Editing,
    Suggesting,
    Viewing,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditKind {
    Typing,
    Deleting,
    /// Continuous adjustment (dragging a handle, slider or ruler marker): every frame of
    /// one gesture folds into a single undo step.
    Adjust,
    Other,
}

#[derive(Clone)]
struct Snap {
    doc: Document,
    sel: Selection,
    tab: usize,
    /// Content state id the snapshot had (for "unsaved changes" tracking).
    state: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Prefs {
    pub smart_quotes: bool,
    pub auto_capitalize: bool,
    pub auto_links: bool,
    pub auto_lists: bool,
    pub substitutions: bool,
    pub spellcheck: bool,
    pub word_count_box: bool,
}

pub struct FindState {
    pub query: String,
    pub replace: String,
    pub match_case: bool,
    pub regex: bool,
    pub matches: Vec<(Pos, Pos)>,
    pub current: usize,
    pub rev: u64,
}

pub struct Editor {
    pub doc: Document,
    pub path: Option<PathBuf>,
    pub tab: usize,
    pub sel: Selection,
    pub page_hint: Option<usize>,
    pub pending: Option<CharProps>,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    last_kind: EditKind,
    last_time: f64,
    /// Caret position right after the last typing/deleting edit. The word touching it is
    /// still being written, so spelling leaves it alone until the caret moves on (space,
    /// punctuation, a click or an arrow key).
    pub typed_at: Option<Pos>,
    /// Bumped on every change (cache key; never goes back).
    pub rev: u64,
    /// Identity of the current content: restored by undo/redo, so undoing back to the
    /// saved state makes the document clean again.
    state: u64,
    saved_state: u64,
    next_state: u64,
    pub layout: Arc<DocLayout>,
    pub layout_key: (u64, usize, u32),
    pub zoom: f32,
    pub mode: Mode,
    pub pref_x: Option<f32>,
    pub want_scroll: bool,
    pub blink_t: f64,
    pub sel_image: Option<Pos>,
    pub sel_toc: Option<usize>,
    pub paint_fmt: Option<(CharProps, ParaProps, StyleId, bool)>,
    /// text formatting copied with Ctrl+Alt+C
    pub copied_fmt: Option<CharProps>,
    pub author: String,
    pub active_comment: Option<u32>,
    pub find: FindState,
    pub show_find: bool,
    pub last_saved_msg: String,
}

/// Automatic substitutions applied while typing (Tools › Preferences › Substitutions).
pub const SUBSTITUTIONS: [(&str, &str); 14] = [
    ("(c)", "\u{00A9}"),
    ("(r)", "\u{00AE}"),
    ("(tm)", "\u{2122}"),
    ("-->", "\u{2192}"),
    ("<--", "\u{2190}"),
    ("--", "\u{2014}"),
    ("1/2", "\u{00BD}"),
    ("1/4", "\u{00BC}"),
    ("3/4", "\u{00BE}"),
    ("...", "\u{2026}"),
    ("!=", "\u{2260}"),
    ("<=", "\u{2264}"),
    (">=", "\u{2265}"),
    ("=>", "\u{21D2}"),
];

pub fn now_string() -> String {
    chrono::Local::now().format("%-I:%M %p %b %-d").to_string()
}

pub fn iso_now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

impl Editor {
    pub fn new(doc: Document, path: Option<PathBuf>, author: String) -> Editor {
        let first = first_para(&doc.tabs[0].blocks).unwrap_or(PIdx::top(0));
        Editor {
            doc,
            path,
            tab: 0,
            sel: Selection::caret(Pos { story: Story::Body, p: first, off: 0 }),
            page_hint: None,
            pending: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last_kind: EditKind::Other,
            last_time: 0.0,
            typed_at: None,
            rev: 1,
            state: 1,
            saved_state: 1,
            next_state: 2,
            layout: Arc::new(DocLayout::default()),
            layout_key: (0, usize::MAX, 0),
            zoom: 1.0,
            mode: Mode::Editing,
            pref_x: None,
            want_scroll: true,
            blink_t: 0.0,
            sel_image: None,
            sel_toc: None,
            paint_fmt: None,
            copied_fmt: None,
            author,
            active_comment: None,
            find: FindState { query: String::new(), replace: String::new(), match_case: false, regex: false, matches: vec![], current: 0, rev: 0 },
            show_find: false,
            last_saved_msg: String::new(),
        }
    }

    pub fn dirty(&self) -> bool {
        self.state != self.saved_state
    }
    /// The current content is what's on disk.
    pub fn mark_saved(&mut self) {
        self.saved_state = self.state;
    }
    /// Force the "unsaved changes" state (e.g. a fresh document that was never saved).
    pub fn mark_unsaved(&mut self) {
        self.saved_state = 0;
    }

    pub fn tab(&self) -> &DocTab {
        &self.doc.tabs[self.tab.min(self.doc.tabs.len() - 1)]
    }
    pub fn tab_mut(&mut self) -> &mut DocTab {
        let t = self.tab.min(self.doc.tabs.len() - 1);
        &mut self.doc.tabs[t]
    }
    pub fn blocks(&self, s: Story) -> &[Block] {
        self.tab().story_blocks(s).map(|v| v.as_slice()).unwrap_or(&[])
    }
    pub fn blocks_mut(&mut self, s: Story) -> Option<&mut Vec<Block>> {
        self.tab_mut().story_blocks_mut(s)
    }
    pub fn para(&self, pos: &Pos) -> Option<&Paragraph> {
        self.tab().para(pos.story, pos.p)
    }
    pub fn cur_para(&self) -> Option<&Paragraph> {
        self.para(&self.sel.head)
    }
    /// Move the selected paragraphs past the block above (dir < 0) or below (Alt+Shift+Up/Down).
    pub fn move_paras(&mut self, dir: i32, now: f64) {
        if self.readonly() {
            return;
        }
        let (a, b) = self.sel.ordered();
        let same_container = a.story == b.story
            && match (a.p.cell, b.p.cell) {
                (None, None) => true,
                (Some((r1, c1, _)), Some((r2, c2, _))) => a.p.block == b.p.block && r1 == r2 && c1 == c2,
                _ => false,
            };
        if !same_container {
            return;
        }
        let idx = |p: PIdx| p.cell.map(|c| c.2 as usize).unwrap_or(p.block as usize);
        let (i0, i1) = (idx(a.p), idx(b.p));
        let len = match self.blocks_mut(a.story) {
            Some(blocks) => match a.p.cell {
                None => blocks.len(),
                Some(_) => crate::model::ops::container_mut(blocks, a.p).map(|(v, _)| v.len()).unwrap_or(0),
            },
            None => 0,
        };
        if (dir < 0 && i0 == 0) || (dir > 0 && i1 + 1 >= len) || i1 >= len {
            return;
        }
        self.begin(EditKind::Other, now);
        let story = a.story;
        let cell_p = a.p;
        let moved = {
            let Some(blocks) = self.blocks_mut(story) else { return };
            let v: &mut Vec<Block> = match cell_p.cell {
                None => blocks,
                Some(_) => match crate::model::ops::container_mut(blocks, cell_p) {
                    Some((v, _)) => v,
                    None => return,
                },
            };
            if dir < 0 {
                let other = v.remove(i0 - 1);
                v.insert(i1, other);
            } else {
                let other = v.remove(i1 + 1);
                v.insert(i0, other);
            }
            true
        };
        if moved {
            let shift = |mut p: Pos| {
                match &mut p.p.cell {
                    Some(c) => c.2 = (c.2 as i64 + dir as i64) as u32,
                    None => p.p.block = (p.p.block as i64 + dir as i64) as u32,
                }
                p
            };
            self.sel = Selection { anchor: shift(self.sel.anchor), head: shift(self.sel.head) };
            self.changed();
            self.want_scroll = true;
        }
    }

    pub fn readonly(&self) -> bool {
        self.mode == Mode::Viewing
    }

    // ------------------------------------------------------------ undo

    /// Record an undo point before a modification.
    pub fn begin(&mut self, kind: EditKind, now: f64) {
        let window = if kind == EditKind::Adjust { 0.5 } else { 1.5 };
        let coalesce = kind != EditKind::Other && kind == self.last_kind && now - self.last_time < window;
        if !coalesce {
            self.undo.push(Snap { doc: self.doc.clone(), sel: self.sel, tab: self.tab, state: self.state });
            if self.undo.len() > 300 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_kind = kind;
        self.last_time = now;
    }
    pub fn changed(&mut self) {
        self.typed_at = (matches!(self.last_kind, EditKind::Typing | EditKind::Deleting) && self.sel.is_caret()).then_some(self.sel.head);
        self.rev += 1;
        self.state = self.next_state;
        self.next_state += 1;
        self.want_scroll = true;
        self.sel_toc = None;
    }
    pub fn break_coalesce(&mut self) {
        self.last_kind = EditKind::Other;
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.redo.push(Snap { doc: self.doc.clone(), sel: self.sel, tab: self.tab, state: self.state });
            self.restore(s);
        }
    }
    pub fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push(Snap { doc: self.doc.clone(), sel: self.sel, tab: self.tab, state: self.state });
            self.restore(s);
        }
    }
    fn restore(&mut self, s: Snap) {
        self.doc = s.doc;
        self.sel = s.sel;
        self.tab = s.tab;
        self.changed();
        self.state = s.state;
        self.last_kind = EditKind::Other;
        self.typed_at = None;
        self.sel_image = None;
        self.sel_toc = None;
        self.pending = None;
        self.fix_sel();
    }

    /// Clamp the selection to valid positions.
    pub fn fix_sel(&mut self) {
        self.tab = self.tab.min(self.doc.tabs.len() - 1);
        let fix = |ed: &Editor, p: Pos| -> Pos {
            let blocks = ed.blocks(p.story);
            if blocks.is_empty() {
                let f = first_para(&ed.tab().blocks).unwrap_or(PIdx::top(0));
                return Pos { story: Story::Body, p: f, off: 0 };
            }
            match para_in(blocks, p.p) {
                Some(para) => Pos { off: p.off.min(para.len()), ..p },
                None => {
                    let all = all_paras(blocks);
                    let q = all.iter().rev().find(|x| **x <= p.p).or(all.first()).copied().unwrap_or(PIdx::top(0));
                    let len = para_in(blocks, q).map(|x| x.len()).unwrap_or(0);
                    Pos { story: p.story, p: q, off: if q < p.p { len } else { 0 } }
                }
            }
        };
        let a = fix(self, self.sel.anchor);
        let h = fix(self, self.sel.head);
        self.sel = Selection { anchor: if a.story == h.story { a } else { h }, head: h };
        if h.story == Story::Body {
            self.page_hint = None;
        }
        // an image selection must still point at an image
        if let Some(ip) = self.sel_image {
            if self.selected_image_obj().is_none() || ip.story != h.story {
                self.sel_image = None;
            }
        }
    }

    pub fn set_caret(&mut self, p: Pos) {
        self.sel = Selection::caret(p);
        self.pending = None;
        self.sel_image = None;
        self.pref_x = None;
        self.want_scroll = true;
        self.break_coalesce();
    }

    // ------------------------------------------------------------ queries

    /// Character formatting at the caret (for toolbar state).
    pub fn caret_char(&self) -> ResolvedChar {
        let pos = if self.sel.is_caret() { self.sel.head } else { self.sel.start() };
        let Some(p) = self.para(&pos) else { return self.doc.styles.finish_char(&self.doc.styles.normal().char) };
        let run_props = if self.sel.is_caret() {
            p.run_at(pos.off).filter(|r| r.inline.is_none()).map(|r| r.props.clone())
        } else {
            // first char of the selection
            p.run_at(pos.off + 1).map(|r| r.props.clone())
        };
        let mut c = run_props.unwrap_or_else(|| p.mark.clone());
        if let Some(pend) = &self.pending {
            c = c.merged(pend);
        }
        self.doc.resolve_char(p, Some(&c))
    }

    pub fn caret_link(&self) -> Option<(String, Pos, Pos)> {
        let pos = self.sel.head;
        let p = self.para(&pos)?;
        let mut acc = 0;
        let mut found: Option<(usize, usize, String)> = None;
        let mut runs: Vec<(usize, usize, Option<String>)> = Vec::new();
        for r in &p.runs {
            runs.push((acc, acc + r.len(), r.link.clone()));
            acc += r.len();
        }
        for (i, (a, b, l)) in runs.iter().enumerate() {
            if let Some(l) = l {
                if pos.off >= *a && pos.off <= *b && (pos.off > *a || i == 0 || pos.off == *a && pos.off < *b) {
                    // expand to adjacent runs with the same link
                    let mut s = *a;
                    let mut e = *b;
                    for (a2, b2, l2) in runs.iter().rev() {
                        if l2.as_deref() == Some(l) && *b2 == s {
                            s = *a2;
                        }
                    }
                    for (a2, b2, l2) in runs.iter() {
                        if l2.as_deref() == Some(l) && *a2 == e {
                            e = *b2;
                        }
                    }
                    if pos.off > s && pos.off < e || pos.off == s && pos.off < e && s == *a {
                        found = Some((s, e, l.clone()));
                        break;
                    }
                }
            }
        }
        let (s, e, l) = found?;
        Some((l, Pos { off: s, ..pos }, Pos { off: e, ..pos }))
    }

    /// Comment ids at the caret.
    pub fn caret_comments(&self) -> Vec<u32> {
        let pos = self.sel.head;
        self.para(&pos).and_then(|p| p.run_at(pos.off).map(|r| r.comments.clone())).unwrap_or_default()
    }

    // ------------------------------------------------------------ typing

    fn insert_props(&self, pos: &Pos) -> (CharProps, Option<String>) {
        let Some(p) = self.para(pos) else { return (CharProps::default(), None) };
        let before = p.run_at(pos.off).filter(|_| pos.off > 0 || p.runs.first().map(|r| r.inline.is_none()).unwrap_or(false));
        let mut props = before.filter(|r| r.inline.is_none()).map(|r| r.props.clone()).unwrap_or_else(|| p.mark.clone());
        if p.is_empty() {
            props = p.mark.clone();
        }
        // link continues only when typing strictly inside it
        let link = before.and_then(|r| r.link.clone()).filter(|l| {
            let (ri, inner) = p.locate(pos.off);
            p.runs.get(ri).map(|r| r.link.as_deref() == Some(l) && inner < r.len()).unwrap_or(false)
                || p.runs.get(ri + 1).map(|r| r.link.as_deref() == Some(l) && inner == p.runs[ri].len()).unwrap_or(false)
        });
        if let Some(pend) = &self.pending {
            props = props.merged(pend);
        }
        (props, link)
    }

    fn new_rev(&mut self, kind: RevKind) -> Option<Revision> {
        if self.mode != Mode::Suggesting {
            return None;
        }
        let id = self.doc.next_rev;
        self.doc.next_rev += 1;
        Some(Revision { id, kind, author: self.author.clone(), date: iso_now() })
    }

    pub fn delete_selection(&mut self) -> Pos {
        let (s, e) = self.sel.ordered();
        if s == e {
            return s;
        }
        if self.mode == Mode::Suggesting {
            self.suggest_delete(s, e);
            self.sel = Selection::caret(s);
            return s;
        }
        let story = s.story;
        let p = match self.blocks_mut(story) {
            Some(b) => delete_range(b, s, e),
            None => s,
        };
        self.sel = Selection::caret(p);
        p
    }

    fn suggest_delete(&mut self, s: Pos, e: Pos) {
        let rev = self.new_rev(RevKind::Delete);
        let author = self.author.clone();
        if let Some(b) = self.blocks_mut(s.story) {
            // remove own insertions, mark everything else deleted
            let rev2 = rev.clone();
            apply_runs(b, s, e, &move |r: &mut Run| {
                let own_ins = r.rev.as_ref().map(|v| v.kind == RevKind::Insert && v.author == author).unwrap_or(false);
                if own_ins {
                    r.text.clear();
                } else if r.rev.as_ref().map(|v| v.kind != RevKind::Delete).unwrap_or(true) {
                    r.rev = rev2.clone();
                }
            });
            for pi in paras_between(b, s.p, e.p) {
                if let Some(p) = para_in_mut(b, pi) {
                    p.normalize();
                }
            }
        }
    }

    pub fn type_text(&mut self, text: &str, now: f64, prefs: &Prefs) {
        if self.readonly() || text.is_empty() {
            return;
        }
        if self.sel_image.is_some() && self.sel.is_caret() {
            self.sel_image = None;
        }
        self.begin(EditKind::Typing, now);
        let pos = self.delete_selection();
        let (props, link) = self.insert_props(&pos);
        let rev = self.new_rev(RevKind::Insert);
        let mut run = Run::text(text, props);
        run.link = link;
        run.rev = rev;
        let n = run.len();
        if let Some(b) = self.blocks_mut(pos.story) {
            if let Some(p) = para_in_mut(b, pos.p) {
                para_insert_runs(p, pos.off, vec![run]);
            }
        }
        self.sel = Selection::caret(Pos { off: pos.off + n, ..pos });
        self.pending = None;
        self.pref_x = None;
        self.changed();
        if text.chars().count() == 1 {
            self.autocorrect(text.chars().next().unwrap(), prefs);
        }
        self.typed_at = self.sel.is_caret().then_some(self.sel.head);
    }

    fn autocorrect(&mut self, ch: char, prefs: &Prefs) {
        let pos = self.sel.head;
        let Some(p) = self.para(&pos) else { return };
        let raw: Vec<char> = p.raw_text().chars().collect();
        let off = pos.off;
        if off == 0 || off > raw.len() {
            return;
        }
        let before: String = raw[..off].iter().collect();
        // smart quotes
        if prefs.smart_quotes && (ch == '"' || ch == '\'') {
            let prev = if off >= 2 { raw[off - 2] } else { ' ' };
            let opening = prev.is_whitespace() || "([{\u{2014}-".contains(prev) || off == 1;
            let rep = match (ch, opening) {
                ('"', true) => "\u{201C}",
                ('"', false) => "\u{201D}",
                ('\'', true) => "\u{2018}",
                _ => "\u{2019}",
            };
            self.replace_back(1, rep);
            return;
        }
        if prefs.substitutions {
            for (from, to) in SUBSTITUTIONS {
                if (ch == ' ' && before.ends_with(&format!("{from} "))) || (ch != ' ' && before.ends_with(from) && !from.ends_with('-') && from != "1/2") {
                    let extra = if ch == ' ' { 1 } else { 0 };
                    let n = from.chars().count() + extra;
                    let rep = if extra == 1 { format!("{to} ") } else { to.to_string() };
                    self.replace_back(n, &rep);
                    return;
                }
            }
        }
        if ch == ' ' {
            // auto lists
            if prefs.auto_lists && p.list.is_none() && off == before.chars().count() {
                let t = before.as_str();
                let kind = match t {
                    "* " | "- " => Some((ListKind::Bullet, 0u8)),
                    "1. " => Some((ListKind::Numbered, 0)),
                    "1) " => Some((ListKind::Numbered, 1)),
                    "a. " => Some((ListKind::Numbered, 3)),
                    "[] " | "[ ] " => Some((ListKind::Check, 0)),
                    _ => None,
                };
                if let Some((k, preset)) = kind {
                    if off == t.chars().count() && p.raw_text().chars().count() >= off {
                        let n = t.chars().count();
                        self.replace_back(n, "");
                        let id = self.doc.new_list(k, preset);
                        let s = self.sel.head;
                        if let Some(p) = self.tab_mut().para_mut(s.story, s.p) {
                            p.list = Some(ListItem { list: id, level: 0, checked: false });
                        }
                        return;
                    }
                }
            }
            // auto links
            if prefs.auto_links {
                // `before` ends with the space just typed
                let head = &before[..before.len() - ch.len_utf8()];
                let word_start = head.rfind(char::is_whitespace).map(|i| i + head[i..].chars().next().map_or(1, char::len_utf8)).unwrap_or(0);
                let word = &head[word_start..];
                let is_url = word.starts_with("http://") || word.starts_with("https://") || (word.starts_with("www.") && word.len() > 6);
                if is_url {
                    let wn = word.chars().count();
                    let url = if word.starts_with("www.") { format!("https://{word}") } else { word.to_string() };
                    let s = Pos { off: off - 1 - wn, ..pos };
                    let e = Pos { off: off - 1, ..pos };
                    if let Some(b) = self.blocks_mut(pos.story) {
                        apply_runs(b, s, e, &|r: &mut Run| r.link = Some(url.clone()));
                    }
                }
            }
        }
        // auto capitalize "i" and first letter of sentence
        if prefs.auto_capitalize && (ch == ' ') && off >= 2 {
            let chars: Vec<char> = before.chars().collect();
            let n = chars.len();
            // " i " -> " I "
            if n >= 3 && chars[n - 2] == 'i' && chars[n - 3].is_whitespace() {
                self.replace_at(off - 2, "I");
            } else if n == 2 && chars[0] == 'i' {
                self.replace_at(0, "I");
            }
            // first letter of a sentence
            let wstart = chars[..n - 1].iter().rposition(|c| c.is_whitespace()).map(|i| i + 1).unwrap_or(0);
            if wstart < n - 1 && chars[wstart].is_lowercase() && chars[wstart..n - 1].iter().all(|c| c.is_alphabetic()) {
                let mut k = wstart;
                while k > 0 && chars[k - 1].is_whitespace() {
                    k -= 1;
                }
                let sentence_start = k == 0 || ".!?".contains(chars[k - 1]);
                if sentence_start && (wstart == 0 || k < wstart) {
                    let up: String = chars[wstart].to_uppercase().collect();
                    if up.chars().count() == 1 {
                        self.replace_at(wstart, &up);
                    }
                }
            }
        }
    }

    /// Replace the `n` chars before the caret with `with`.
    fn replace_back(&mut self, n: usize, with: &str) {
        let pos = self.sel.head;
        if pos.off < n {
            return;
        }
        let (_, end) = self.replace_range(pos, pos.off - n, pos.off, with);
        self.sel = Selection::caret(Pos { off: end, ..pos });
        self.changed();
    }

    /// Replace chars [at.off, end) of a paragraph with `with`, if they still read `expect`,
    /// as an undo step of its own (autocorrect and grammar fixes). The selection stays on
    /// the same text. Returns whether the text was replaced.
    pub fn apply_fix(&mut self, at: Pos, end: usize, expect: &str, with: &str, now: f64) -> bool {
        if self.readonly() {
            return false;
        }
        let Some(p) = self.para(&at) else { return false };
        let raw: Vec<char> = p.raw_text().chars().collect();
        if at.off > end || end > raw.len() || raw[at.off..end].iter().collect::<String>() != expect {
            return false;
        }
        let (sel, typed) = (self.sel, self.typed_at);
        let old_len = raw.len() as isize;
        self.begin(EditKind::Other, now);
        self.replace_range(at, at.off, end, with);
        let delta = self.para(&at).map(|p| p.len() as isize).unwrap_or(old_len) - old_len;
        let shift = |q: Pos| if q.story == at.story && q.p == at.p && q.off >= end { Pos { off: (q.off as isize + delta).max(0) as usize, ..q } } else { q };
        self.sel = Selection { anchor: shift(sel.anchor), head: shift(sel.head) };
        self.changed();
        self.typed_at = typed.map(shift);
        self.break_coalesce();
        true
    }

    /// Replace the char at `off` (before the caret) with `ch`, keeping the caret after it.
    fn replace_at(&mut self, off: usize, ch: &str) {
        let pos = self.sel.head;
        let old_len = self.para(&pos).map(|p| p.len()).unwrap_or(0);
        self.replace_range(pos, off, off + 1, ch);
        let new_len = self.para(&pos).map(|p| p.len()).unwrap_or(0);
        let caret = (pos.off + new_len).saturating_sub(old_len);
        self.sel = Selection::caret(Pos { off: caret, ..pos });
        self.changed();
    }

    /// Replace chars [a,b) of the paragraph at `at` with `with`, keeping the replaced run's
    /// formatting, link, comments and revision. In Suggesting mode text that isn't the
    /// author's own pending insertion is marked deleted and the replacement is a tracked
    /// insertion. Returns the range of the inserted text.
    fn replace_range(&mut self, at: Pos, a: usize, b: usize, with: &str) -> (usize, usize) {
        let tmpl = self.para(&at).and_then(|p| p.run_at(a + 1)).filter(|r| r.inline.is_none()).cloned().unwrap_or_default();
        let author = self.author.clone();
        let own = |r: &Run| matches!(&r.rev, Some(v) if v.kind == RevKind::Insert && v.author == author);
        let all_own = self.para(&at).map(|p| para_slice(p, a, b).iter().all(own)).unwrap_or(true);
        let wn = with.chars().count();
        if self.mode == Mode::Suggesting && !all_own {
            let before = self.para(&at).map(|p| p.len()).unwrap_or(0);
            self.suggest_delete(Pos { off: a, ..at }, Pos { off: b, ..at });
            let after = self.para(&at).map(|p| p.len()).unwrap_or(0);
            let ins = b - (before - after).min(b - a);
            if !with.is_empty() {
                let mut run = Run { text: with.to_string(), rev: self.new_rev(RevKind::Insert), ..tmpl };
                run.inline = None;
                if let Some(p) = self.tab_mut().para_mut(at.story, at.p) {
                    para_insert_runs(p, ins, vec![run]);
                }
            }
            return (ins, ins + wn);
        }
        let run = Run { text: with.to_string(), inline: None, ..tmpl };
        if let Some(p) = self.tab_mut().para_mut(at.story, at.p) {
            para_delete(p, a, b);
            if !with.is_empty() {
                para_insert_runs(p, a, vec![run]);
            }
        }
        (a, a + wn)
    }

    pub fn insert_run(&mut self, run: Run, now: f64) {
        if self.readonly() {
            return;
        }
        self.begin(EditKind::Other, now);
        let pos = self.delete_selection();
        let mut run = run;
        if run.rev.is_none() {
            run.rev = self.new_rev(RevKind::Insert);
        }
        if let Some(b) = self.blocks_mut(pos.story) {
            if let Some(p) = para_in_mut(b, pos.p) {
                para_insert_runs(p, pos.off, vec![run]);
            }
        }
        self.sel = Selection::caret(Pos { off: pos.off + 1, ..pos });
        self.changed();
    }

    pub fn enter(&mut self, now: f64) {
        if self.readonly() {
            return;
        }
        self.begin(EditKind::Other, now);
        let pos = self.delete_selection();
        // Enter on an empty list item ends the list
        if let Some(p) = self.para(&pos) {
            if p.list.is_some() && p.is_empty() {
                let lvl = p.list.as_ref().map(|l| l.level).unwrap_or(0);
                if let Some(p) = self.tab_mut().para_mut(pos.story, pos.p) {
                    if lvl > 0 {
                        if let Some(l) = &mut p.list {
                            l.level -= 1;
                        }
                    } else {
                        p.list = None;
                        p.props.indent_left = None;
                        p.props.indent_first = None;
                    }
                }
                self.changed();
                return;
            }
        }
        let np = match self.blocks_mut(pos.story) {
            Some(b) => split_para(b, pos),
            None => pos,
        };
        self.sel = Selection::caret(np);
        self.pending = None;
        self.changed();
    }

    pub fn backspace(&mut self, word: bool, now: f64) {
        if self.readonly() {
            return;
        }
        if !self.sel.is_caret() {
            self.begin(EditKind::Deleting, now);
            self.delete_selection();
            self.changed();
            return;
        }
        let pos = self.sel.head;
        if pos.off == 0 {
            let Some(p) = self.para(&pos) else { return };
            // remove list / indent first, like Docs
            if p.list.is_some() {
                self.begin(EditKind::Other, now);
                if let Some(p) = self.tab_mut().para_mut(pos.story, pos.p) {
                    p.list = None;
                    p.props.indent_left = None;
                    p.props.indent_first = None;
                }
                self.changed();
                return;
            }
            if p.props.indent_left.unwrap_or(0.0) > 0.0 {
                self.begin(EditKind::Other, now);
                if let Some(p) = self.tab_mut().para_mut(pos.story, pos.p) {
                    p.props.indent_left = Some((p.props.indent_left.unwrap_or(0.0) - TAB_STOP).max(0.0));
                }
                self.changed();
                return;
            }
            // merge with previous paragraph (same container only)
            let blocks = self.blocks(pos.story);
            let Some(prev) = prev_para(blocks, pos.p) else { return };
            if self.mode == Mode::Suggesting {
                // paragraph joins can't be tracked as suggestions: just step back
                let plen = para_in(blocks, prev).map(|p| p.len()).unwrap_or(0);
                self.set_caret(Pos { p: prev, off: plen, ..pos });
                return;
            }
            let same_container = prev.block == pos.p.block && prev.cell.map(|c| (c.0, c.1)) == pos.p.cell.map(|c| (c.0, c.1))
                || prev.cell.is_none() && pos.p.cell.is_none() && prev.block + 1 == pos.p.block;
            if !same_container {
                // previous block is a table/toc/section break: delete an empty paragraph or the toc/break
                let bi = pos.p.block as usize;
                if pos.p.cell.is_none() && bi > 0 {
                    let prev_block = &self.blocks(pos.story)[bi - 1];
                    if matches!(prev_block, Block::Toc(_) | Block::SectionBreak(_)) {
                        self.begin(EditKind::Other, now);
                        if let Some(b) = self.blocks_mut(pos.story) {
                            b.remove(bi - 1);
                        }
                        self.sel = Selection::caret(Pos { p: PIdx::top(bi - 1), off: 0, ..pos });
                        self.changed();
                        return;
                    }
                }
                let plen = para_in(self.blocks(pos.story), prev).map(|p| p.len()).unwrap_or(0);
                self.set_caret(Pos { p: prev, off: plen, ..pos });
                return;
            }
            let plen = para_in(blocks, prev).map(|p| p.len()).unwrap_or(0);
            self.begin(EditKind::Deleting, now);
            let s = Pos { p: prev, off: plen, ..pos };
            if let Some(b) = self.blocks_mut(pos.story) {
                // keep the style of the previous paragraph unless it's empty
                let prev_empty = para_in(b, prev).map(|p| p.is_empty()).unwrap_or(false);
                let cur = para_in(b, pos.p).cloned();
                delete_range(b, s, pos);
                if prev_empty {
                    if let (Some(cur), Some(p)) = (cur, para_in_mut(b, prev)) {
                        p.style = cur.style;
                        p.props = cur.props;
                        p.list = cur.list;
                    }
                }
            }
            self.sel = Selection::caret(s);
            self.changed();
            return;
        }
        let n = if word { self.word_left_dist(&pos) } else { self.grapheme_left_dist(&pos) };
        self.begin(EditKind::Deleting, now);
        self.sel = Selection { anchor: pos, head: Pos { off: pos.off - n, ..pos } };
        self.delete_selection();
        self.changed();
    }

    pub fn delete_forward(&mut self, word: bool, now: f64) {
        if self.readonly() {
            return;
        }
        if !self.sel.is_caret() {
            self.begin(EditKind::Deleting, now);
            self.delete_selection();
            self.changed();
            return;
        }
        let pos = self.sel.head;
        let Some(p) = self.para(&pos) else { return };
        if pos.off >= p.len() {
            let Some(next) = next_para(self.blocks(pos.story), pos.p) else { return };
            let same = next.block == pos.p.block && next.cell.map(|c| (c.0, c.1)) == pos.p.cell.map(|c| (c.0, c.1))
                || next.cell.is_none() && pos.p.cell.is_none() && next.block == pos.p.block + 1;
            if !same {
                return;
            }
            if self.mode == Mode::Suggesting {
                // paragraph joins can't be tracked as suggestions: just step forward
                self.set_caret(Pos { p: next, off: 0, ..pos });
                return;
            }
            self.begin(EditKind::Deleting, now);
            if let Some(b) = self.blocks_mut(pos.story) {
                delete_range(b, pos, Pos { p: next, off: 0, ..pos });
            }
            self.changed();
            return;
        }
        let n = if word { self.word_right_dist(&pos) } else { self.grapheme_right_dist(&pos) };
        self.begin(EditKind::Deleting, now);
        self.sel = Selection { anchor: pos, head: Pos { off: pos.off + n, ..pos } };
        self.delete_selection();
        self.sel = Selection::caret(pos);
        if self.mode == Mode::Suggesting {
            self.sel = Selection::caret(Pos { off: pos.off + n, ..pos });
        }
        self.changed();
    }

    // ------------------------------------------------------------ movement

    fn text_of(&self, pos: &Pos) -> Vec<char> {
        self.para(pos).map(|p| p.raw_text().chars().collect()).unwrap_or_default()
    }

    fn grapheme_left_dist(&self, pos: &Pos) -> usize {
        let s: String = self.text_of(pos).into_iter().take(pos.off).collect();
        s.graphemes(true).next_back().map(|g| g.chars().count()).unwrap_or(1).max(1)
    }
    fn grapheme_right_dist(&self, pos: &Pos) -> usize {
        let s: String = self.text_of(pos).into_iter().skip(pos.off).collect();
        s.graphemes(true).next().map(|g| g.chars().count()).unwrap_or(1).max(1)
    }
    fn word_left_dist(&self, pos: &Pos) -> usize {
        let t = self.text_of(pos);
        let mut i = pos.off.min(t.len());
        while i > 0 && t[i - 1].is_whitespace() {
            i -= 1;
        }
        let alnum = i > 0 && t[i - 1].is_alphanumeric();
        while i > 0 && !t[i - 1].is_whitespace() && (t[i - 1].is_alphanumeric() == alnum) {
            i -= 1;
        }
        (pos.off - i).max(1)
    }
    fn word_right_dist(&self, pos: &Pos) -> usize {
        let t = self.text_of(pos);
        let mut i = pos.off;
        let alnum = i < t.len() && t[i].is_alphanumeric();
        while i < t.len() && !t[i].is_whitespace() && t[i].is_alphanumeric() == alnum {
            i += 1;
        }
        while i < t.len() && t[i].is_whitespace() {
            i += 1;
        }
        (i - pos.off).max(1)
    }

    pub fn word_at(&self, pos: &Pos) -> (Pos, Pos) {
        let t = self.text_of(pos);
        let mut a = pos.off.min(t.len());
        let mut b = a;
        let is_w = |c: char| c.is_alphanumeric() || c == '\'' || c == '_';
        if a < t.len() && is_w(t[a]) || a > 0 && is_w(t[a - 1]) {
            while a > 0 && is_w(t[a - 1]) {
                a -= 1;
            }
            while b < t.len() && is_w(t[b]) {
                b += 1;
            }
        } else if a < t.len() {
            b = a + 1;
        }
        (Pos { off: a, ..*pos }, Pos { off: b, ..*pos })
    }

    fn move_to(&mut self, p: Pos, extend: bool) {
        if extend {
            self.sel.head = p;
        } else {
            self.sel = Selection::caret(p);
        }
        self.pending = None;
        self.sel_image = None;
        self.want_scroll = true;
        self.break_coalesce();
    }

    pub fn move_h(&mut self, dir: i32, word: bool, extend: bool) {
        self.pref_x = None;
        if !extend && !self.sel.is_caret() {
            let p = if dir < 0 { self.sel.start() } else { self.sel.end() };
            self.move_to(p, false);
            return;
        }
        let pos = self.sel.head;
        let len = self.para(&pos).map(|p| p.len()).unwrap_or(0);
        let np = if dir < 0 {
            if pos.off == 0 {
                match prev_para(self.blocks(pos.story), pos.p) {
                    Some(pp) => Pos { p: pp, off: para_in(self.blocks(pos.story), pp).map(|p| p.len()).unwrap_or(0), ..pos },
                    None => pos,
                }
            } else {
                let n = if word { self.word_left_dist(&pos) } else { self.grapheme_left_dist(&pos) };
                Pos { off: pos.off - n, ..pos }
            }
        } else if pos.off >= len {
            match next_para(self.blocks(pos.story), pos.p) {
                Some(np) => Pos { p: np, off: 0, ..pos },
                None => pos,
            }
        } else {
            let n = if word { self.word_right_dist(&pos) } else { self.grapheme_right_dist(&pos) };
            Pos { off: (pos.off + n).min(len), ..pos }
        };
        self.move_to(np, extend);
    }

    pub fn move_line_edge(&mut self, end: bool, extend: bool) {
        let pos = self.sel.head;
        if let Some(li) = self.layout.line_of(&pos, self.page_hint) {
            let l = &self.layout.lines[li];
            let off = if end {
                if l.last_in_para { l.end } else { l.end.saturating_sub(1).max(l.start) }
            } else {
                l.start
            };
            self.move_to(Pos { off, ..pos }, extend);
        }
    }

    pub fn move_doc_edge(&mut self, end: bool, extend: bool) {
        let pos = self.sel.head;
        let blocks = self.blocks(pos.story);
        let p = if end { last_para(blocks) } else { first_para(blocks) };
        if let Some(p) = p {
            let off = if end { para_in(blocks, p).map(|x| x.len()).unwrap_or(0) } else { 0 };
            self.move_to(Pos { p, off, ..pos }, extend);
        }
    }

    pub fn move_para_edge(&mut self, dir: i32, extend: bool) {
        let pos = self.sel.head;
        if dir < 0 {
            if pos.off > 0 {
                self.move_to(Pos { off: 0, ..pos }, extend);
            } else if let Some(pp) = prev_para(self.blocks(pos.story), pos.p) {
                self.move_to(Pos { p: pp, off: 0, ..pos }, extend);
            }
        } else {
            let len = self.para(&pos).map(|p| p.len()).unwrap_or(0);
            if pos.off < len {
                self.move_to(Pos { off: len, ..pos }, extend);
            } else if let Some(np) = next_para(self.blocks(pos.story), pos.p) {
                let l = para_in(self.blocks(pos.story), np).map(|p| p.len()).unwrap_or(0);
                self.move_to(Pos { p: np, off: l, ..pos }, extend);
            }
        }
    }

    /// Vertical movement using the layout. `dy` in points (positive = down), or by lines.
    pub fn move_v(&mut self, dir: i32, extend: bool, page_jump: Option<f32>) {
        let pos = self.sel.head;
        let layout = self.layout.clone();
        let Some(li) = layout.line_of(&pos, self.page_hint) else { return };
        let cur = &layout.lines[li];
        let x = self.pref_x.unwrap_or_else(|| cur.x_of(pos.off));
        // top of each page in one continuous column (prefix sums, not a sum per line)
        let mut tops = Vec::with_capacity(layout.pages.len() + 1);
        let mut acc = 0.0f32;
        for p in &layout.pages {
            tops.push(acc);
            acc += p.h + 12.0;
        }
        tops.push(acc);
        let page_y = |pg: usize| -> f32 { tops[pg.min(tops.len() - 1)] };
        let cy = page_y(cur.page) + cur.y + cur.h / 2.0;
        let target_y = cy + dir as f32 * page_jump.unwrap_or(0.0);
        let mut best: Option<(usize, f32)> = None;
        for (i, l) in layout.lines.iter().enumerate() {
            if l.story != pos.story || l.kind != LineKind::Para || i == li {
                continue;
            }
            if self.tab().para(l.story, l.pidx).is_none() {
                continue;
            }
            let ly = page_y(l.page) + l.y + l.h / 2.0;
            let ok = if page_jump.is_some() {
                if dir > 0 { ly > cy } else { ly < cy }
            } else if dir > 0 {
                ly > cy + 0.5
            } else {
                ly < cy - 0.5
            };
            if !ok {
                continue;
            }
            let dy = if page_jump.is_some() { (ly - target_y).abs() } else { (ly - cy).abs() };
            let xin = x >= l.area_l - 1.0 && x <= l.area_r + 1.0;
            let score = dy + if xin { 0.0 } else { 2000.0 };
            if best.map(|b| score < b.1).unwrap_or(true) {
                best = Some((i, score));
            }
        }
        match best {
            Some((i, _)) => {
                let l = &layout.lines[i];
                let off = l.off_at(x);
                let np = Pos { story: l.story, p: l.pidx, off };
                self.page_hint = Some(l.page);
                self.move_to(np, extend);
                self.pref_x = Some(x);
            }
            None => {
                if dir < 0 {
                    self.move_to(Pos { off: 0, ..pos }, extend);
                } else {
                    let len = self.para(&pos).map(|p| p.len()).unwrap_or(0);
                    self.move_to(Pos { off: len, ..pos }, extend);
                }
            }
        }
    }

    pub fn select_all(&mut self) {
        let story = self.sel.head.story;
        let blocks = self.blocks(story);
        if let (Some(a), Some(b)) = (first_para(blocks), last_para(blocks)) {
            let len = para_in(blocks, b).map(|p| p.len()).unwrap_or(0);
            self.sel = Selection { anchor: Pos { story, p: a, off: 0 }, head: Pos { story, p: b, off: len } };
        }
    }

    // ------------------------------------------------------------ formatting

    fn range_or_word(&self) -> Option<(Pos, Pos)> {
        if !self.sel.is_caret() {
            return Some(self.sel.ordered());
        }
        None
    }

    /// Apply a character property change to the selection or pending caret format.
    pub fn apply_char(&mut self, now: f64, f: impl Fn(&mut CharProps) + 'static) {
        if self.readonly() {
            return;
        }
        match self.range_or_word() {
            Some((s, e)) => {
                self.begin(EditKind::Other, now);
                if let Some(b) = self.blocks_mut(s.story) {
                    apply_runs(b, s, e, &|r: &mut Run| f(&mut r.props));
                    // paragraph marks of fully selected paragraphs follow along
                    let ps = paras_between(b, s.p, e.p);
                    for pi in ps {
                        if let Some(p) = para_in_mut(b, pi) {
                            if p.is_empty() || (pi != s.p || s.off == 0) && (pi != e.p || e.off >= p.len()) {
                                f(&mut p.mark);
                            }
                        }
                    }
                }
                self.changed();
            }
            None => {
                let pos = self.sel.head;
                let empty = self.para(&pos).map(|p| p.is_empty()).unwrap_or(false);
                if empty {
                    self.begin(EditKind::Other, now);
                    if let Some(p) = self.tab_mut().para_mut(pos.story, pos.p) {
                        f(&mut p.mark);
                    }
                    self.changed();
                } else {
                    let mut pend = self.pending.take().unwrap_or_default();
                    // seed from current format so toggles work
                    let cur = self.caret_char();
                    let mut probe = CharProps {
                        font: Some(cur.font.clone()),
                        size: Some(cur.size),
                        bold: Some(cur.bold),
                        italic: Some(cur.italic),
                        underline: Some(cur.underline),
                        strike: Some(cur.strike),
                        color: Some(cur.color),
                        highlight: cur.highlight,
                        vert: Some(cur.vert),
                    };
                    f(&mut probe);
                    // keep only what changed
                    let base = CharProps {
                        font: Some(cur.font.clone()),
                        size: Some(cur.size),
                        bold: Some(cur.bold),
                        italic: Some(cur.italic),
                        underline: Some(cur.underline),
                        strike: Some(cur.strike),
                        color: Some(cur.color),
                        highlight: cur.highlight,
                        vert: Some(cur.vert),
                    };
                    macro_rules! diff {
                        ($f:ident) => {
                            if probe.$f != base.$f {
                                pend.$f = probe.$f.clone();
                            }
                        };
                    }
                    diff!(font);
                    diff!(size);
                    diff!(bold);
                    diff!(italic);
                    diff!(underline);
                    diff!(strike);
                    diff!(color);
                    diff!(vert);
                    if probe.highlight != base.highlight {
                        pend.highlight = probe.highlight;
                    }
                    self.pending = Some(pend);
                }
            }
        }
    }

    /// Is a boolean char property set across the whole selection?
    pub fn all_have(&self, f: impl Fn(&ResolvedChar) -> bool) -> bool {
        if self.sel.is_caret() {
            return f(&self.caret_char());
        }
        let (s, e) = self.sel.ordered();
        let blocks = self.blocks(s.story);
        let mut all = true;
        let mut any = false;
        for pi in paras_between(blocks, s.p, e.p) {
            if let Some(p) = para_in(blocks, pi) {
                let a = if pi == s.p { s.off } else { 0 };
                let b = if pi == e.p { e.off } else { p.len() };
                let mut acc = 0;
                for r in &p.runs {
                    let l = r.len();
                    if acc + l > a && acc < b && r.inline.is_none() {
                        any = true;
                        if !f(&self.doc.resolve_char(p, Some(&r.props))) {
                            all = false;
                        }
                    }
                    acc += l;
                }
            }
        }
        any && all
    }

    pub fn toggle(&mut self, now: f64, get: fn(&ResolvedChar) -> bool, set: fn(&mut CharProps, bool)) {
        let on = !self.all_have(get);
        self.apply_char(now, move |c| set(c, on));
    }

    pub fn apply_para(&mut self, now: f64, f: impl FnMut(&mut Paragraph)) {
        if self.readonly() {
            return;
        }
        self.begin(EditKind::Other, now);
        self.apply_para_nosnap(f);
        self.changed();
    }

    /// [`Self::apply_para`] for continuous adjustments (ruler drags): one undo step per gesture.
    pub fn adjust_para(&mut self, now: f64, f: impl FnMut(&mut Paragraph)) {
        if self.readonly() {
            return;
        }
        self.begin(EditKind::Adjust, now);
        self.apply_para_nosnap(f);
        self.changed();
    }

    /// [`Self::apply_para`] without its own undo point (the caller made one).
    fn apply_para_nosnap(&mut self, mut f: impl FnMut(&mut Paragraph)) {
        let (s, e) = self.sel.ordered();
        if let Some(b) = self.blocks_mut(s.story) {
            apply_paras(b, s, e, &mut f);
        }
    }

    pub fn set_style(&mut self, st: StyleId, now: f64) {
        self.apply_para(now, |p| {
            p.style = st;
            // clear direct size/font so the style shows
            for r in &mut p.runs {
                r.props.size = None;
                r.props.font = None;
                r.props.bold = None;
                r.props.color = None;
                r.props.italic = None;
                r.props.underline = None;
            }
            p.mark = CharProps::default();
        });
    }

    /// "Update 'Heading 1' to match": take the caret formatting into the style definition.
    pub fn update_style_to_match(&mut self, now: f64) {
        let Some(st) = self.cur_para().map(|p| p.style) else { return };
        self.update_style_to_match_as(st, now);
    }

    /// "Update '<style>' to match": the style takes the caret formatting and the caret
    /// paragraph takes the style.
    pub fn update_style_to_match_as(&mut self, st: StyleId, now: f64) {
        if self.readonly() {
            return;
        }
        let Some(p) = self.cur_para().cloned() else { return };
        let rc = self.caret_char();
        self.begin(EditKind::Other, now);
        if p.style != st {
            let pos = self.sel.head;
            if let Some(q) = self.tab_mut().para_mut(pos.story, pos.p) {
                q.style = st;
            }
        }
        let def = self.doc.styles.defs.entry(st).or_insert(StyleDef { char: CharProps::default(), para: ParaProps::default() });
        def.char.font = Some(rc.font.clone());
        def.char.size = Some(rc.size);
        def.char.bold = Some(rc.bold);
        def.char.italic = Some(rc.italic);
        def.char.underline = Some(rc.underline);
        def.char.color = Some(rc.color);
        def.char.highlight = rc.highlight;
        let props = p.props.clone();
        def.para = def.para.merged(&ParaProps { align: props.align, line_spacing: props.line_spacing, space_before: props.space_before, space_after: props.space_after, ..Default::default() });
        // strip direct formatting from all paragraphs of this style
        for t in &mut self.doc.tabs {
            t.for_each_story_mut(&mut |b| for_each_para_mut(b, &mut |q| {
                if q.style == st {
                    for r in &mut q.runs {
                        r.props = CharProps { highlight: r.props.highlight, vert: r.props.vert, strike: r.props.strike, ..Default::default() };
                    }
                    q.mark = CharProps::default();
                }
            }));
        }
        self.changed();
    }

    pub fn clear_formatting(&mut self, now: f64) {
        if self.sel.is_caret() {
            self.pending = Some(CharProps {
                font: None,
                size: None,
                bold: Some(false),
                italic: Some(false),
                underline: Some(false),
                strike: Some(false),
                color: None,
                highlight: None,
                vert: Some(VertAlign::Baseline),
            });
            self.apply_para(now, |p| {
                p.props = ParaProps::default();
            });
            return;
        }
        self.begin(EditKind::Other, now);
        let (s, e) = self.sel.ordered();
        if let Some(b) = self.blocks_mut(s.story) {
            apply_runs(b, s, e, &|r: &mut Run| r.props = CharProps::default());
            apply_paras(b, s, e, &mut |p: &mut Paragraph| {
                p.props = ParaProps::default();
                p.mark = CharProps::default();
            });
        }
        self.changed();
    }

    pub fn indent(&mut self, delta: i32, now: f64) {
        self.apply_para(now, |p| {
            if p.list.is_some() {
                if let Some(l) = &mut p.list {
                    l.level = (l.level as i32 + delta).clamp(0, 8) as u8;
                }
            } else {
                let v = (p.props.indent_left.unwrap_or(0.0) + TAB_STOP * delta as f32).max(0.0);
                p.props.indent_left = Some(v);
            }
        });
    }

    pub fn toggle_list(&mut self, kind: ListKind, preset: Option<u8>, now: f64) {
        if self.readonly() {
            return;
        }
        let cur = self.cur_para().and_then(|p| p.list.clone());
        let same_kind = cur.as_ref().and_then(|l| self.doc.lists.get(&l.list)).map(|d| d.kind == kind).unwrap_or(false);
        if same_kind && preset.is_none() {
            self.apply_para(now, |p| {
                p.list = None;
                p.props.indent_left = None;
                p.props.indent_first = None;
            });
            return;
        }
        // one undo point covering both the list definition and the paragraphs
        self.begin(EditKind::Other, now);
        let id = match (&cur, same_kind) {
            (Some(l), true) => {
                if let (Some(pr), Some(def)) = (preset, self.doc.lists.get_mut(&l.list)) {
                    def.preset = pr;
                }
                l.list
            }
            _ => {
                // join with the list of the previous paragraph if same kind
                let pos = self.sel.start();
                let prev = prev_para(self.blocks(pos.story), pos.p).and_then(|pp| para_in(self.blocks(pos.story), pp)).and_then(|p| p.list.clone());
                match prev {
                    Some(l) if self.doc.lists.get(&l.list).map(|d| d.kind == kind && preset.map(|x| x == d.preset).unwrap_or(true)).unwrap_or(false) => l.list,
                    _ => self.doc.new_list(kind, preset.unwrap_or(0)),
                }
            }
        };
        self.apply_para_nosnap(|p| {
            let level = p.list.as_ref().map(|l| l.level).unwrap_or(0);
            p.list = Some(ListItem { list: id, level, checked: false });
            p.props.indent_left = None;
            p.props.indent_first = None;
        });
        // a list definition no paragraph uses any more is dropped
        let used: std::collections::HashSet<u32> = {
            let mut u = std::collections::HashSet::new();
            for t in &self.doc.tabs {
                t.for_each_story(&mut |b| for_each_para(b, &mut |p| {
                    if let Some(l) = &p.list {
                        u.insert(l.list);
                    }
                }));
            }
            u
        };
        self.doc.lists.retain(|k, _| used.contains(k));
        self.changed();
    }

    // ------------------------------------------------------------ clipboard

    pub fn selected_fragment(&self) -> Vec<Block> {
        let (s, e) = self.sel.ordered();
        slice(self.blocks(s.story), s, e)
    }

    pub fn selected_text(&self) -> String {
        let (s, e) = self.sel.ordered();
        range_text(self.blocks(s.story), s, e)
    }

    pub fn paste_fragment(&mut self, frag: Vec<Block>, now: f64) {
        if self.readonly() {
            return;
        }
        self.begin(EditKind::Other, now);
        let pos = self.delete_selection();
        let mut frag = frag;
        if self.mode == Mode::Suggesting {
            let rev = self.new_rev(RevKind::Insert);
            for b in frag.iter_mut() {
                if let Block::Para(p) = b {
                    for r in &mut p.runs {
                        r.rev = rev.clone();
                    }
                }
            }
        }
        if pos.story != Story::Body {
            frag.retain(|b| matches!(b, Block::Para(_)));
        }
        let np = match self.blocks_mut(pos.story) {
            Some(b) => insert_fragment(b, pos, frag),
            None => pos,
        };
        self.sel = Selection::caret(np);
        self.changed();
    }

    pub fn paste_plain(&mut self, text: &str, now: f64) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let lines: Vec<&str> = text.split('\n').collect();
        if lines.len() <= 1 {
            let (props, _) = self.insert_props(&self.sel.start());
            self.paste_fragment(vec![Block::Para(Paragraph { runs: vec![Run::text(text.clone(), props)], ..Paragraph::new(StyleId::Normal) })], now);
            return;
        }
        let (props, _) = self.insert_props(&self.sel.start());
        let frag = lines
            .iter()
            .map(|l| {
                let mut p = Paragraph::new(StyleId::Normal);
                if !l.is_empty() {
                    p.runs.push(Run::text(*l, props.clone()));
                }
                Block::Para(p)
            })
            .collect();
        self.paste_fragment(frag, now);
    }

    pub fn insert_block(&mut self, block: Block, now: f64) {
        if self.readonly() {
            return;
        }
        self.begin(EditKind::Other, now);
        let pos = self.delete_selection();
        let story = pos.story;
        let np = match self.blocks_mut(story) {
            Some(b) => crate::model::ops::insert_block(b, pos, block),
            None => pos,
        };
        self.sel = Selection::caret(np);
        self.changed();
    }

    // ------------------------------------------------------------ find

    pub fn run_find(&mut self) {
        let q = self.find.query.clone();
        self.find.matches.clear();
        if q.is_empty() {
            return;
        }
        let re = if self.find.regex {
            regex::RegexBuilder::new(&q).case_insensitive(!self.find.match_case).build().ok()
        } else {
            regex::RegexBuilder::new(&regex::escape(&q)).case_insensitive(!self.find.match_case).build().ok()
        };
        let Some(re) = re else { return };
        let mut out = Vec::new();
        for story in self.all_stories() {
            for pi in all_paras(self.blocks(story)) {
                if let Some(p) = para_in(self.blocks(story), pi) {
                    let raw = p.raw_text();
                    for m in re.find_iter(&raw) {
                        if m.start() == m.end() {
                            continue;
                        }
                        let a = raw[..m.start()].chars().count();
                        let b = a + raw[m.start()..m.end()].chars().count();
                        out.push((Pos { story, p: pi, off: a }, Pos { story, p: pi, off: b }));
                    }
                }
            }
        }
        self.find.matches = out;
        let head = self.sel.start();
        self.find.current = self.find.matches.iter().position(|(a, _)| *a >= head).unwrap_or(0);
        self.find.rev = self.rev;
    }

    pub fn all_stories(&self) -> Vec<Story> {
        let mut v = vec![Story::Body];
        for (i, (_, s)) in self.tab().sections().iter().enumerate() {
            for kind in [HfKind::Default, HfKind::First] {
                if s.hf(true, kind).is_some() {
                    v.push(Story::Header { section: i as u16, kind });
                }
                if s.hf(false, kind).is_some() {
                    v.push(Story::Footer { section: i as u16, kind });
                }
            }
        }
        for id in self.tab().footnotes.keys() {
            v.push(Story::Footnote(*id));
        }
        v
    }

    pub fn find_step(&mut self, dir: i32) {
        if self.find.rev != self.rev {
            self.run_find();
        }
        let n = self.find.matches.len();
        if n == 0 {
            return;
        }
        self.find.current = ((self.find.current as i32 + dir).rem_euclid(n as i32)) as usize;
        let (a, b) = self.find.matches[self.find.current];
        self.sel = Selection { anchor: a, head: b };
        self.want_scroll = true;
    }

    pub fn replace_current(&mut self, now: f64) {
        if self.find.rev != self.rev {
            self.run_find();
        }
        if self.find.matches.is_empty() {
            return;
        }
        let i = self.find.current.min(self.find.matches.len() - 1);
        let (a, b) = self.find.matches[i];
        self.sel = Selection { anchor: a, head: b };
        let rep = self.find.replace.clone();
        let prefs = Prefs::default();
        if rep.is_empty() {
            self.begin(EditKind::Other, now);
            self.delete_selection();
            self.changed();
        } else {
            self.break_coalesce();
            self.type_text(&rep, now, &prefs);
            self.break_coalesce();
        }
        self.run_find();
        if !self.find.matches.is_empty() {
            self.find.current = i.min(self.find.matches.len() - 1);
            let (a, b) = self.find.matches[self.find.current];
            self.sel = Selection { anchor: a, head: b };
        }
    }

    pub fn replace_all(&mut self, now: f64) -> usize {
        self.run_find();
        let n = self.find.matches.len();
        if n == 0 {
            return 0;
        }
        if self.readonly() {
            return 0;
        }
        self.begin(EditKind::Other, now);
        let rep = self.find.replace.clone();
        // replace from the end so earlier offsets stay valid
        let matches: Vec<(Pos, Pos)> = self.find.matches.iter().rev().cloned().collect();
        for (a, b) in matches {
            if a.p == b.p {
                self.replace_range(a, a.off, b.off, &rep);
            }
        }
        self.changed();
        self.fix_sel();
        self.run_find();
        n
    }

    // ------------------------------------------------------------ revisions

    /// Accept or reject the runs of revisions matching `which` in `blocks`.
    fn resolve_revs(blocks: &mut [Block], accept: bool, which: &dyn Fn(u32) -> bool) {
        for_each_para_mut(blocks, &mut |p| {
            for r in &mut p.runs {
                if let Some(rv) = &r.rev {
                    if which(rv.id) {
                        let keep = (rv.kind == RevKind::Insert) == accept;
                        if keep {
                            r.rev = None;
                        } else {
                            r.text.clear();
                        }
                    }
                }
            }
            p.normalize();
        });
    }

    pub fn accept_revision(&mut self, id: u32, accept: bool, now: f64) {
        if self.readonly() {
            return;
        }
        self.begin(EditKind::Other, now);
        for t in &mut self.doc.tabs {
            t.for_each_story_mut(&mut |b| Self::resolve_revs(b, accept, &|r| r == id));
        }
        self.changed();
        self.fix_sel();
    }

    /// Suggestions in the current tab (body, headers/footers and footnotes), one entry per
    /// revision id and story.
    pub fn all_revisions(&self) -> Vec<(Revision, String, Pos)> {
        let mut out: Vec<(Revision, String, Pos)> = Vec::new();
        for story in self.tab().stories() {
            let blocks = self.blocks(story);
            for pi in all_paras(blocks) {
                if let Some(p) = para_in(blocks, pi) {
                    let mut off = 0;
                    for r in &p.runs {
                        if let Some(rv) = &r.rev {
                            if let Some(e) = out.iter_mut().find(|e| e.0.id == rv.id && e.2.story == story) {
                                e.1.push_str(&r.text);
                            } else {
                                out.push((rv.clone(), r.text.clone(), Pos { story, p: pi, off }));
                            }
                        }
                        off += r.len();
                    }
                }
            }
        }
        out
    }

    /// Accept/reject every suggestion listed by [`Self::all_revisions`] (the current tab).
    pub fn accept_all(&mut self, accept: bool, now: f64) {
        if self.readonly() {
            return;
        }
        let ids: std::collections::HashSet<u32> = self.all_revisions().iter().map(|r| r.0.id).collect();
        if ids.is_empty() {
            return;
        }
        self.begin(EditKind::Other, now);
        self.tab_mut().for_each_story_mut(&mut |b| Self::resolve_revs(b, accept, &|r| ids.contains(&r)));
        self.changed();
        self.fix_sel();
    }

    // ------------------------------------------------------------ comments

    pub fn add_comment(&mut self, text: String, now: f64) -> Option<u32> {
        let (s, e) = if self.sel.is_caret() { self.word_at(&self.sel.head) } else { self.sel.ordered() };
        if s == e {
            return None;
        }
        self.begin(EditKind::Other, now);
        let id = self.doc.next_comment;
        self.doc.next_comment += 1;
        let quote = range_text(self.blocks(s.story), s, e);
        if let Some(b) = self.blocks_mut(s.story) {
            apply_runs(b, s, e, &|r: &mut Run| {
                if !r.comments.contains(&id) {
                    r.comments.push(id);
                }
            });
        }
        self.doc.comments.push(Comment { id, author: self.author.clone(), date: iso_now(), text, replies: vec![], resolved: false, quote });
        self.active_comment = Some(id);
        self.changed();
        Some(id)
    }

    pub fn delete_comment(&mut self, id: u32, now: f64) {
        self.begin(EditKind::Other, now);
        self.doc.comments.retain(|c| c.id != id);
        for t in &mut self.doc.tabs {
            t.for_each_story_mut(&mut |b| strip_comment(b, id));
        }
        self.changed();
    }

    /// Location of the first anchor of a comment in the current tab.
    pub fn comment_anchor(&self, id: u32) -> Option<Pos> {
        self.comment_location(id).filter(|(t, _)| *t == self.tab).map(|(_, p)| p)
    }

    /// Tab and position of the first anchor of a comment, searching every tab and story
    /// (current tab first).
    pub fn comment_location(&self, id: u32) -> Option<(usize, Pos)> {
        let cur = self.tab.min(self.doc.tabs.len() - 1);
        let order = std::iter::once(cur).chain((0..self.doc.tabs.len()).filter(move |t| *t != cur));
        for ti in order {
            let tab = &self.doc.tabs[ti];
            for story in tab.stories() {
                let Some(blocks) = tab.story_blocks(story) else { continue };
                for pi in all_paras(blocks) {
                    if let Some(p) = para_in(blocks, pi) {
                        let mut off = 0;
                        for r in &p.runs {
                            if r.comments.contains(&id) {
                                return Some((ti, Pos { story, p: pi, off }));
                            }
                            off += r.len();
                        }
                    }
                }
            }
        }
        None
    }

    // ------------------------------------------------------------ misc helpers

    /// Image object currently selected.
    pub fn selected_image_obj(&self) -> Option<ImageObj> {
        let pos = self.sel_image?;
        let p = self.para(&pos)?;
        let (ri, inner) = p.locate(pos.off + 1);
        let r = p.runs.get(ri)?;
        let _ = inner;
        match r.inline.as_deref()? {
            Inline::Image(img) => Some(img.clone()),
            _ => None,
        }
    }

    /// Change the selected image (one undo step).
    pub fn update_image(&mut self, now: f64, f: impl FnOnce(&mut ImageObj)) {
        self.change_image(EditKind::Other, now, f);
    }

    /// Change the selected image continuously (slider or handle drag): the frames of one
    /// gesture make a single undo step.
    pub fn adjust_image(&mut self, now: f64, f: impl FnOnce(&mut ImageObj)) {
        self.change_image(EditKind::Adjust, now, f);
    }

    fn change_image(&mut self, kind: EditKind, now: f64, f: impl FnOnce(&mut ImageObj)) {
        if self.readonly() {
            return;
        }
        let Some(pos) = self.sel_image else { return };
        self.begin(kind, now);
        if let Some(p) = self.tab_mut().para_mut(pos.story, pos.p) {
            let (ri, _) = p.locate(pos.off + 1);
            if let Some(r) = p.runs.get_mut(ri) {
                if let Some(inl) = r.inline.as_deref_mut() {
                    if let Inline::Image(img) = inl {
                        f(img);
                    }
                }
            }
        }
        self.changed();
    }

    /// Current table cell under the caret: (block, row, col).
    pub fn cur_cell(&self) -> Option<(usize, usize, usize)> {
        let p = self.sel.head.p;
        p.cell.map(|(r, c, _)| (p.block as usize, r as usize, c as usize))
    }

    pub fn table_mut(&mut self, story: Story, block: usize) -> Option<&mut Table> {
        match self.blocks_mut(story)?.get_mut(block)? {
            Block::Table(t) => Some(t),
            _ => None,
        }
    }

    pub fn table(&self, story: Story, block: usize) -> Option<&Table> {
        match self.blocks(story).get(block)? {
            Block::Table(t) => Some(t),
            _ => None,
        }
    }

    pub fn word_count(&self, selection_only: bool) -> (usize, usize, usize) {
        let text = if selection_only && !self.sel.is_caret() { self.selected_text() } else { self.doc.all_text(Some(self.tab)) };
        let words = text.unicode_words().count();
        let chars = text.chars().filter(|c| *c != '\n' && *c != OBJ).count();
        let no_spaces = text.chars().filter(|c| !c.is_whitespace() && *c != OBJ).count();
        (words, chars, no_spaces)
    }

    pub fn outline(&self) -> Vec<(u64, u8, String, Pos)> {
        let mut v = Vec::new();
        for (bi, b) in self.tab().blocks.iter().enumerate() {
            if let Block::Para(p) = b {
                if let Some(l) = p.style.outline_level() {
                    let t = p.plain_text();
                    if !t.trim().is_empty() {
                        v.push((p.id, if p.style == StyleId::Title { 0 } else { l }, t, Pos::body(bi, 0)));
                    }
                }
            }
        }
        v
    }

    pub fn heading_pos(&self, id: u64) -> Option<Pos> {
        for (ti, t) in self.doc.tabs.iter().enumerate() {
            if ti != self.tab {
                continue;
            }
            for pi in all_paras(&t.blocks) {
                if let Some(p) = para_in(&t.blocks, pi) {
                    if p.id == id {
                        return Some(Pos { story: Story::Body, p: pi, off: 0 });
                    }
                }
            }
        }
        None
    }

    pub fn bookmark_pos(&self, name: &str) -> Option<Pos> {
        for pi in all_paras(&self.tab().blocks) {
            if let Some(p) = para_in(&self.tab().blocks, pi) {
                let mut off = 0;
                for r in &p.runs {
                    if let Some(inl) = &r.inline {
                        if let Inline::Bookmark(b) = &**inl {
                            if b == name {
                                return Some(Pos { story: Story::Body, p: pi, off });
                            }
                        }
                    }
                    off += r.len();
                }
            }
        }
        None
    }

    pub fn bookmarks(&self) -> Vec<(String, String)> {
        let mut v = Vec::new();
        for pi in all_paras(&self.tab().blocks) {
            if let Some(p) = para_in(&self.tab().blocks, pi) {
                for r in &p.runs {
                    if let Some(inl) = &r.inline {
                        if let Inline::Bookmark(b) = &**inl {
                            let t = p.plain_text();
                            v.push((b.clone(), if t.is_empty() { "Bookmark".into() } else { t.chars().take(40).collect() }));
                        }
                    }
                }
            }
        }
        v
    }

    pub fn current_section(&self) -> usize {
        let p = self.sel.head;
        match p.story {
            Story::Header { section, .. } | Story::Footer { section, .. } => section as usize,
            _ => self.tab().section_of_block(p.p.block as usize),
        }
    }
}
