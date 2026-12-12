//! Writing assistant: autocorrect, predictive text and grammar suggestions, powered by the
//! on-device language model in `lm`. Everything here runs on the UI thread and only talks
//! to the model through its job queue, so typing never waits for it.

use std::collections::{HashMap, HashSet};

use crate::app::{now, App};
use crate::lm::{CompleteJob, Lm, RankJob};
use crate::model::*;

/// A grammar suggestion over chars [a, b) of a paragraph.
#[derive(Clone, Debug)]
pub struct Mark {
    pub a: usize,
    pub b: usize,
    /// The text that was checked there (to verify before replacing).
    pub orig: String,
    pub with: String,
    /// The sentence it belongs to (the key for "Ignore").
    pub sentence: String,
}

pub type Marks = HashMap<(Story, PIdx), Vec<Mark>>;

/// Predictive text shown after the caret.
#[derive(Clone, Debug)]
pub struct Ghost {
    pub at: Pos,
    pub rev: u64,
    pub text: String,
}

struct PendingFix {
    at: Pos,
    end: usize,
    word: String,
}

/// Spelling suggestions for one misspelled word, sorted by the model for the
/// correction menu and the spelling dialog.
struct Sorted {
    at: Pos,
    word: String,
    id: u64,
    asked: f64,
    /// Best first; None until the model answers.
    list: Option<Vec<String>>,
}

pub struct Assist {
    pub lm: Lm,
    next_id: u64,
    fixes: HashMap<u64, PendingFix>,
    sorted: Option<Sorted>,
    /// The completion asked for: (job id, document rev, caret).
    ghost_req: Option<(u64, u64, Pos)>,
    pub ghost: Option<Ghost>,
    seen_rev: u64,
    rev_time: f64,
    /// What the grammar marks were computed for: (rev, results generation, tab, ignored count).
    marks_key: Option<(u64, u64, usize, usize)>,
    /// (rev, tab, caret paragraph) whose nearby sentences were last handed to the model.
    queued_rev: Option<(u64, usize, (Story, PIdx))>,
    pub marks: Marks,
    pub ignored: HashSet<String>,
}

impl Assist {
    pub fn new(enabled: bool) -> Assist {
        Assist {
            lm: Lm::new(enabled),
            next_id: 1,
            fixes: HashMap::new(),
            sorted: None,
            ghost_req: None,
            ghost: None,
            seen_rev: 0,
            rev_time: 0.0,
            marks_key: None,
            queued_rev: None,
            marks: HashMap::new(),
            ignored: HashSet::new(),
        }
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// The grammar mark under a position, if any.
    pub fn mark_at(&self, pos: &Pos) -> Option<&Mark> {
        self.marks.get(&(pos.story, pos.p))?.iter().find(|m| pos.off >= m.a && pos.off <= m.b)
    }

    /// Predictive text to paint at the caret, if it's still current.
    pub fn ghost_for(&self, ed: &crate::editor::Editor) -> Option<&str> {
        let g = self.ghost.as_ref()?;
        (g.rev == ed.rev && ed.sel.is_caret() && ed.sel.head == g.at && ed.sel_image.is_none()).then_some(g.text.as_str())
    }

    pub fn dismiss_ghost(&mut self) {
        self.ghost = None;
        self.lm.cancel_complete();
    }
}

/// Text of a paragraph usable as model context: object characters become spaces.
fn clean(chars: &[char]) -> String {
    chars.iter().map(|&c| if c == '\u{FFFC}' || c.is_control() { ' ' } else { c }).collect()
}

fn is_word_char(c: char) -> bool {
    c.is_alphabetic() || c == '\'' || c == '\u{2019}'
}

// ------------------------------------------------------------------ autocorrect

/// Called after text was typed at the caret: when it finished a misspelled word, ask the
/// model which spelling suggestion fits the sentence.
pub fn on_typed(app: &mut App, typed: &str) {
    let mut it = typed.chars();
    let (Some(ch), None) = (it.next(), it.next()) else { return };
    if !app.settings.ai_autocorrect || !app.assist.lm.ready() || !app.spell.ready() || is_word_char(ch) || ch.is_numeric() {
        return;
    }
    let ed = &app.ed;
    if !ed.sel.is_caret() {
        return;
    }
    let head = ed.sel.head;
    let Some(p) = ed.para(&head) else { return };
    let chars: Vec<char> = p.raw_text().chars().collect();
    if head.off == 0 || head.off > chars.len() {
        return;
    }
    // the word that ends right before the char just typed (which sits at head.off - 1)
    let mut we = head.off - 1;
    let mut ws = we;
    while ws > 0 && is_word_char(chars[ws - 1]) {
        ws -= 1;
    }
    // without quotes/apostrophes around it
    while we > ws && !chars[we - 1].is_alphabetic() {
        we -= 1;
    }
    while ws < we && !chars[ws].is_alphabetic() {
        ws += 1;
    }
    if ws >= we || (ws > 0 && (chars[ws - 1].is_alphanumeric() || chars[ws - 1] == '@' || chars[ws - 1] == '/' || chars[ws - 1] == '.')) {
        return;
    }
    let word: String = chars[ws..we].iter().collect();
    let letters = word.chars().filter(|c| c.is_alphabetic()).count();
    // leave short words, acronyms and CamelCase alone
    if letters < 3 || word.chars().skip(1).any(char::is_uppercase) {
        return;
    }
    // links are left alone
    if p.run_at(ws + 1).is_some_and(|r| r.link.is_some()) {
        return;
    }
    if !app.spell.misspelled(&word) {
        return;
    }
    let (before, after) = around(&chars, ws, we);
    let at = Pos { off: ws, ..head };
    let id = app.assist.id();
    app.assist.lm.rank(RankJob { id, before, after, word: word.clone(), dict: app.spell.shared() });
    app.assist.fixes.insert(id, PendingFix { at, end: we, word });
}

/// The text before and after a word, as model context.
fn around(chars: &[char], ws: usize, we: usize) -> (String, String) {
    let lo = ws.saturating_sub(300);
    (clean(&chars[lo..ws]), clean(&chars[we..(we + 80).min(chars.len())]))
}

/// Edit distance counting a swap of two neighbouring letters as one edit
/// (optimal string alignment), ignoring case.
fn typo_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.to_lowercase().chars().collect();
    let b: Vec<char> = b.to_lowercase().chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[a.len()][b.len()]
}

/// Whether autocorrect may turn `typed` into `cand` on its own: only a slip of a
/// letter or two (one for short words), never a different word.
fn small_typo(typed: &str, cand: &str) -> bool {
    let max = if typed.chars().count() <= 4 { 1 } else { 2 };
    typo_distance(typed, cand) <= max
}

/// Ask the model to sort the spelling suggestions for the misspelled word at
/// `a..b`. Cheap to call every frame: it asks once per word.
pub fn ask_sorted(app: &mut App, a: Pos, b: Pos, word: &str, t: f64) {
    if !app.assist.lm.ready() || app.assist.sorted.as_ref().is_some_and(|s| s.at == a && s.word == word) {
        return;
    }
    let Some(p) = app.ed.para(&a) else { return };
    let chars: Vec<char> = p.raw_text().chars().collect();
    if a.off > b.off || b.off > chars.len() {
        return;
    }
    let (before, after) = around(&chars, a.off, b.off);
    let id = app.assist.id();
    app.assist.lm.rank(RankJob { id, before, after, word: word.to_string(), dict: app.spell.shared() });
    app.assist.sorted = Some(Sorted { at: a, word: word.to_string(), id, asked: t, list: None });
}

/// The model's order for the word at `a`: Some(list) when sorted, None when there
/// is nothing to wait for (use the dictionary's order), or Err while the model is
/// still working on it (briefly).
pub fn sorted_for(app: &App, a: Pos, word: &str, t: f64) -> Result<Option<Vec<String>>, ()> {
    match &app.assist.sorted {
        Some(s) if s.at == a && s.word == word => match &s.list {
            Some(l) => Ok(Some(l.iter().map(|c| match_case(word, c)).collect())),
            None if t - s.asked < 0.6 && app.assist.lm.ready() => Err(()),
            None => Ok(None),
        },
        _ => Ok(None),
    }
}

/// Keep the capitalisation the word was typed with.
fn match_case(typed: &str, cand: &str) -> String {
    let first_upper = typed.chars().next().is_some_and(char::is_uppercase);
    if first_upper && cand.chars().next().is_some_and(char::is_lowercase) {
        let mut c = cand.chars();
        return c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
    }
    cand.to_string()
}

fn apply_rankings(app: &mut App, t: f64) {
    for r in app.assist.lm.take_rank() {
        if let Some(s) = app.assist.sorted.as_mut().filter(|s| s.id == r.id) {
            let mut order: Vec<usize> = (0..r.cands.len()).collect();
            order.sort_by(|a, b| r.scores[*b].total_cmp(&r.scores[*a]));
            s.list = Some(order.into_iter().map(|i| r.cands[i].clone()).collect());
            continue;
        }
        let Some(f) = app.assist.fixes.remove(&r.id) else { continue };
        let mut order: Vec<usize> = (0..r.scores.len()).collect();
        order.sort_by(|a, b| r.scores[*b].total_cmp(&r.scores[*a]));
        let Some(&best) = order.first() else { continue };
        let s1 = r.scores[best];
        let s2 = order.get(1).map(|&i| r.scores[i]).unwrap_or(f32::MIN);
        // only when the model is sure: well ahead of the typo and of the runner-up
        if s1 - r.original < 4.0 || s1 - s2 < 2.5 {
            continue;
        }
        // and only for a slip of a letter or two, never a different word
        if !small_typo(&f.word, &r.cands[best]) {
            continue;
        }
        let with = match_case(&f.word, &r.cands[best]);
        app.ed.apply_fix(f.at, f.end, &f.word, &with, t);
    }
    if app.assist.fixes.len() > 32 {
        app.assist.fixes.clear();
    }
}

// ------------------------------------------------------------------ predictive text

/// Up to ~600 chars of text before the caret (this paragraph and the ones before it).
fn context_before(app: &App, head: &Pos) -> Option<String> {
    let ed = &app.ed;
    let p = ed.para(head)?;
    let chars: Vec<char> = p.raw_text().chars().collect();
    if head.off != chars.len() {
        return None; // only at the end of a paragraph
    }
    let mine = clean(&chars);
    let trimmed = mine.trim_end();
    if trimmed.split_whitespace().count() < 2 || trimmed.ends_with(|c: char| ".!?:;".contains(c)) || mine.ends_with("  ") {
        return None;
    }
    if !trimmed.chars().last().is_some_and(|c| c.is_alphanumeric() || c == ',' || c == '\'' || c == '\u{2019}') {
        return None;
    }
    let mut ctx = mine;
    if ctx.chars().count() < 600 {
        let paras = all_paras(ed.blocks(head.story));
        if let Some(i) = paras.iter().position(|q| *q == head.p) {
            for q in paras[..i].iter().rev() {
                let Some(pp) = para_in(ed.blocks(head.story), *q) else { break };
                let txt = clean(&pp.raw_text().chars().collect::<Vec<_>>());
                if txt.trim().is_empty() {
                    continue;
                }
                ctx = format!("{}\n{ctx}", txt.trim_end());
                if ctx.chars().count() >= 600 {
                    break;
                }
            }
        }
    }
    let n = ctx.chars().count();
    Some(if n > 800 { ctx.chars().skip(n - 800).collect() } else { ctx })
}

fn predict(app: &mut App, ctx: &egui::Context, t: f64) {
    if let Some(r) = app.assist.lm.take_complete() {
        if let Some((id, rev, at)) = app.assist.ghost_req {
            if id == r.id && rev == app.ed.rev && app.ed.sel.is_caret() && app.ed.sel.head == at && !r.text.is_empty() {
                app.assist.ghost = Some(Ghost { at, rev, text: r.text });
            }
        }
    }
    if app.assist.ghost.is_some() && app.assist.ghost_for(&app.ed).is_none() {
        app.assist.ghost = None;
    }
    let ed = &app.ed;
    let focused = ctx.memory(|m| m.focused()) == Some(app.canvas_id);
    let wanted = app.settings.ai_predict && app.assist.lm.ready() && focused && !ed.readonly() && ed.sel.is_caret() && ed.sel_image.is_none() && ed.typed_at == Some(ed.sel.head) && app.ui.ctx_menu.is_none();
    if !wanted {
        app.assist.ghost = None;
        return;
    }
    let head = ed.sel.head;
    if app.assist.ghost_req.is_some_and(|(_, rev, at)| rev == ed.rev && at == head) {
        return; // already asked for this exact state
    }
    // wait for a short pause in typing
    let idle = t - app.assist.rev_time;
    if idle < 0.2 {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(0.2 - idle + 0.01));
        return;
    }
    let rev = ed.rev;
    let id = app.assist.id();
    app.assist.ghost_req = Some((id, rev, head));
    if let Some(context) = context_before(app, &head) {
        app.assist.lm.complete(CompleteJob { id, context });
    }
}

// ------------------------------------------------------------------ grammar

/// Sentences of a paragraph worth checking: (start, end) char ranges.
fn sentences(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        if ".!?".contains(chars[i]) {
            let mut e = i + 1;
            while e < chars.len() && "\"'\u{201D}\u{2019})]".contains(chars[e]) {
                e += 1;
            }
            if e == chars.len() || chars[e].is_whitespace() {
                out.push((start, e));
                start = e;
                i = e;
                continue;
            }
        }
        i += 1;
    }
    if start < chars.len() {
        out.push((start, chars.len()));
    }
    // trim surrounding space
    out.into_iter()
        .filter_map(|(mut a, mut b)| {
            while a < b && chars[a].is_whitespace() {
                a += 1;
            }
            while b > a && chars[b - 1].is_whitespace() {
                b -= 1;
            }
            (a < b).then_some((a, b))
        })
        .collect()
}

fn checkable(s: &[char]) -> bool {
    let words = s.iter().collect::<String>().split_whitespace().count();
    let ends = s.iter().rev().find(|c| !"\"'\u{201D}\u{2019})]".contains(**c)).is_some_and(|c| ".!?".contains(*c));
    (4..=60).contains(&words) && ends && !s.iter().any(|c| *c == '\u{FFFC}' || c.is_control())
}

/// Word spans (char offsets) of a sentence split on whitespace.
fn word_spans(s: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if s[i].is_whitespace() {
            i += 1;
            continue;
        }
        let a = i;
        while i < s.len() && !s[i].is_whitespace() {
            i += 1;
        }
        out.push((a, i));
    }
    out
}

/// Turn a corrected sentence into marks over the original.
fn marks_for(orig: &[char], fixed: &str, base: usize, spell: &mut crate::spell::Spell) -> Vec<Mark> {
    let spans = word_spans(orig);
    // compared with straight quotes, as the model saw it
    let ow: Vec<String> = spans.iter().map(|(a, b)| crate::lm::straight_quotes(&orig[*a..*b].iter().collect::<String>())).collect();
    let nw: Vec<&str> = fixed.split_whitespace().collect();
    let ows: Vec<&str> = ow.iter().map(String::as_str).collect();
    let sentence: String = orig.iter().collect();
    let curly = sentence.contains('\u{2019}');
    let mut out = Vec::new();
    for (i0, i1, j0, j1) in crate::lm::word_diff(&ows, &nw) {
        let new = nw[j0..j1].join(" ");
        let (wa, wb, with) = if i0 < i1 {
            (i0, i1, new)
        } else if i0 > 0 {
            (i0 - 1, i0, format!("{} {new}", ows[i0 - 1]))
        } else if !ows.is_empty() {
            (0, 1, format!("{new} {}", ows[0]))
        } else {
            continue;
        };
        // a misspelled word is the spell checker's business
        let typo = ows[wa..wb].iter().any(|w| {
            let bare = w.trim_matches(|c: char| !c.is_alphanumeric());
            !bare.is_empty() && spell.misspelled(bare)
        });
        if typo {
            continue;
        }
        let (a, b) = (spans[wa].0, spans[wb - 1].1);
        let with = if curly { with.replace('\'', "\u{2019}") } else { with };
        out.push(Mark { a: base + a, b: base + b, orig: orig[a..b].iter().collect(), with, sentence: sentence.clone() });
    }
    out
}

fn grammar(app: &mut App, ctx: Option<&egui::Context>, t: f64) {
    if !app.settings.ai_grammar || !app.assist.lm.ready() {
        app.assist.marks.clear();
        app.assist.marks_key = None;
        return;
    }
    let ed = &app.ed;
    let results_gen = app.assist.lm.grammar_gen();
    let key = (ed.rev, results_gen, ed.tab, app.assist.ignored.len());
    let idle = t - app.assist.rev_time;
    let queue_key = (ed.rev, ed.tab, (ed.sel.head.story, ed.sel.head.p));
    let want_queue = app.assist.queued_rev != Some(queue_key);
    let queue_now = want_queue && idle >= 0.8;
    if let (true, false, Some(ctx)) = (want_queue, queue_now, ctx) {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(0.8 - idle + 0.01));
    }
    // nothing changed, or only waiting for a pause before queueing
    if app.assist.marks_key == Some(key) && !queue_now {
        return;
    }
    // the sentence being typed is left alone until the caret moves on
    let typing = ed.typed_at.filter(|p| ed.sel.is_caret() && *p == ed.sel.head);
    let caret = ed.sel.head;
    let mut marks: Marks = HashMap::new();
    // unchecked sentences with their paragraph's distance from the caret
    let mut todo: Vec<(usize, String)> = Vec::new();
    let mut ordinal = 0usize;
    let mut caret_ordinal = 0usize;
    let mut found: Vec<((Story, PIdx), Vec<char>, usize, String)> = Vec::new();
    app.assist.lm.with_grammar(|cache| {
        for story in ed.tab().stories() {
            let blocks = ed.blocks(story);
            for pi in all_paras(blocks) {
                ordinal += 1;
                if story == caret.story && pi == caret.p {
                    caret_ordinal = ordinal;
                }
                let Some(p) = para_in(blocks, pi) else { continue };
                if p.runs.iter().any(|r| r.rev.as_ref().is_some_and(|v| v.kind == RevKind::Delete)) {
                    continue;
                }
                let chars: Vec<char> = p.raw_text().chars().collect();
                for (a, b) in sentences(&chars) {
                    if typing.is_some_and(|tp| tp.story == story && tp.p == pi && tp.off >= a && tp.off <= b) {
                        continue;
                    }
                    let s = &chars[a..b];
                    if !checkable(s) {
                        continue;
                    }
                    let key: String = s.iter().collect();
                    match cache.get(&key) {
                        Some(Some(fix)) => found.push(((story, pi), s.to_vec(), a, fix.clone())),
                        Some(None) => {}
                        None => todo.push((ordinal, key)),
                    }
                }
            }
        }
    });
    for (k, s, a, fix) in found {
        let sentence: String = s.iter().collect();
        if app.assist.ignored.contains(&sentence) {
            continue;
        }
        let ms = marks_for(&s, &fix, a, &mut app.spell);
        if !ms.is_empty() {
            marks.entry(k).or_default().extend(ms);
        }
    }
    app.assist.marks = marks;
    app.assist.marks_key = Some(key);
    if queue_now {
        // the caret's paragraph and what follows first, then what's above
        // nearest the caret first (what follows it before what's above); the rest waits
        // until the caret gets near it, so a long document doesn't keep the CPU busy
        todo.sort_by_key(|(o, _)| if *o >= caret_ordinal { (o - caret_ordinal) * 2 } else { (caret_ordinal - o) * 2 + 1 });
        let mut seen = HashSet::new();
        let queue: Vec<String> = todo.into_iter().map(|t| t.1).filter(|s| seen.insert(s.clone())).take(40).collect();
        app.assist.lm.set_grammar_queue(queue);
        app.assist.queued_rev = Some(queue_key);
    }
}

/// Per-frame upkeep while a document is open.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let t = now(ctx);
    if app.ed.rev != app.assist.seen_rev {
        app.assist.seen_rev = app.ed.rev;
        app.assist.rev_time = t;
    }
    if !app.settings.ai_any() {
        app.assist.ghost = None;
        app.assist.marks.clear();
        return;
    }
    app.assist.lm.set_repaint(ctx);
    apply_rankings(app, t);
    predict(app, ctx, t);
    grammar(app, Some(ctx), t);
}

/// Bring the grammar marks up to date with the document right now (after an edit made
/// outside the canvas, before reading them).
pub fn refresh_marks(app: &mut App) {
    if app.ed.rev != app.assist.seen_rev {
        app.assist.seen_rev = app.ed.rev;
    }
    let t = app.assist.rev_time;
    grammar(app, None, t);
}

/// Accept the predictive text at the caret. Returns false when there was none.
pub fn accept_ghost(app: &mut App, t: f64) -> bool {
    let Some(text) = app.assist.ghost_for(&app.ed).map(str::to_string) else { return false };
    app.assist.ghost = None;
    app.ed.break_coalesce();
    let prefs = crate::editor::Prefs::default();
    app.ed.type_text(&text, t, &prefs);
    app.ed.break_coalesce();
    true
}

/// Apply a grammar suggestion.
pub fn apply_mark(app: &mut App, at: Pos, m: &Mark, t: f64) {
    app.ed.apply_fix(Pos { off: m.a, ..at }, m.b, &m.orig, &m.with, t);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_sentences() {
        let c: Vec<char> = "He go home. She was \"late.\" Then  what? ok".chars().collect();
        let s: Vec<String> = sentences(&c).into_iter().map(|(a, b)| c[a..b].iter().collect()).collect();
        assert_eq!(s, vec!["He go home.", "She was \"late.\"", "Then  what?", "ok"]);
        assert!(checkable(&"There is many people here.".chars().collect::<Vec<_>>()));
        assert!(!checkable(&"Introduction to things".chars().collect::<Vec<_>>()));
    }

    #[test]
    fn autocorrect_only_fixes_slips() {
        assert!(small_typo("brwad", "bread"));
        assert!(small_typo("recieve", "receive"));
        assert!(small_typo("questoins", "questions"));
        assert!(small_typo("tommorow", "tomorrow"));
        assert!(small_typo("Teh", "the"));
        assert!(!small_typo("blorptastic", "microplastics"));
        assert!(!small_typo("thru", "three"));
        assert!(small_typo("frm", "from"));
    }

    #[test]
    fn case_is_kept() {
        assert_eq!(match_case("Teh", "the"), "The");
        assert_eq!(match_case("recieve", "receive"), "receive");
    }
}
