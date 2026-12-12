//! On-device language model (LiquidAI LFM2.5-230M, GGUF via llama.cpp) for the writing
//! assistant: ranking spelling corrections, predictive text and grammar checking.
//!
//! The model runs on one background thread. The UI hands it jobs and picks up results
//! without ever waiting on it; a newer job of the same kind replaces an older one that
//! hasn't started yet, so a busy model never falls behind the typing.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

pub const MODEL_FILE: &str = "LFM2.5-230M-Q8_0.gguf";
pub const MODEL_URL: &str = "https://huggingface.co/LiquidAI/LFM2.5-230M-GGUF/resolve/main/LFM2.5-230M-Q8_0.gguf";
pub const MODEL_SIZE: u64 = 246_598_496;

pub fn model_path() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("waytype").join("models").join(MODEL_FILE)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// No model file on disk.
    Missing,
    /// Downloading; bytes so far.
    Downloading(u64),
    Loading,
    Ready,
    Failed(String),
}

/// A misspelled word to correct: the text around it, and the dictionary to ask for
/// candidates (looked up on the worker; it takes a few milliseconds).
pub struct RankJob {
    pub id: u64,
    pub before: String,
    pub after: String,
    pub word: String,
    pub dict: crate::spell::SharedDict,
}

pub struct RankResult {
    pub id: u64,
    /// The dictionary's suggestions.
    pub cands: Vec<String>,
    /// Log-probability of each candidate in context, same order as `cands`.
    pub scores: Vec<f32>,
    /// Log-probability of the word as typed.
    pub original: f32,
}

pub struct CompleteJob {
    pub id: u64,
    pub context: String,
}

pub struct CompleteResult {
    pub id: u64,
    pub text: String,
}

#[derive(Default)]
struct Queue {
    rank: VecDeque<RankJob>,
    complete: Option<CompleteJob>,
    /// Sentences waiting for a grammar check, most important first.
    grammar: VecDeque<String>,
    load: bool,
    quit: bool,
}

#[derive(Default)]
struct Results {
    rank: Vec<RankResult>,
    complete: Option<CompleteResult>,
    /// Checked sentences: the corrected sentence, or None when it's fine.
    grammar: HashMap<String, Option<String>>,
    /// Bumped whenever a grammar result arrives.
    grammar_gen: u64,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    results: Mutex<Results>,
    status: Mutex<Status>,
    repaint: Mutex<Option<egui::Context>>,
}

impl Shared {
    fn set_status(&self, s: Status) {
        *self.status.lock().unwrap() = s;
        self.repaint();
    }
    fn repaint(&self) {
        if let Some(c) = self.repaint.lock().unwrap().as_ref() {
            c.request_repaint();
        }
    }
}

pub struct Lm {
    shared: Arc<Shared>,
}

impl Lm {
    /// Start the worker. The model loads right away when it's on disk and `enabled`.
    pub fn new(enabled: bool) -> Lm {
        let have = model_path().exists();
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue { load: have && enabled, ..Default::default() }),
            wake: Condvar::new(),
            results: Mutex::new(Results::default()),
            status: Mutex::new(if have { Status::Loading } else { Status::Missing }),
            repaint: Mutex::new(None),
        });
        let s2 = shared.clone();
        std::thread::Builder::new().name("waytype-lm".into()).spawn(move || worker(s2)).ok();
        Lm { shared }
    }

    pub fn set_repaint(&self, ctx: &egui::Context) {
        let mut r = self.shared.repaint.lock().unwrap();
        if r.is_none() {
            *r = Some(ctx.clone());
        }
    }

    pub fn status(&self) -> Status {
        self.shared.status.lock().unwrap().clone()
    }

    pub fn ready(&self) -> bool {
        self.status() == Status::Ready
    }

    /// Load the model if it's on disk and not loaded yet.
    pub fn load(&self) {
        if matches!(self.status(), Status::Ready | Status::Downloading(_)) {
            return;
        }
        if model_path().exists() {
            self.shared.set_status(Status::Loading);
            self.shared.queue.lock().unwrap().load = true;
            self.shared.wake.notify_one();
        } else {
            self.shared.set_status(Status::Missing);
        }
    }

    /// Download the model from Hugging Face with curl, then load it.
    pub fn download(&self) {
        if matches!(self.status(), Status::Downloading(_) | Status::Ready | Status::Loading) {
            return;
        }
        self.shared.set_status(Status::Downloading(0));
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let dest = model_path();
            let part = dest.with_extension("gguf.part");
            if let Some(d) = dest.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let child = std::process::Command::new("curl").args(["-sSfL", "--retry", "2", "-o"]).arg(&part).arg(MODEL_URL).stderr(std::process::Stdio::piped()).spawn();
            let mut child = match child {
                Ok(c) => c,
                Err(e) => return shared.set_status(Status::Failed(format!("Couldn't run curl: {e}"))),
            };
            loop {
                match child.try_wait() {
                    Ok(Some(st)) => {
                        let size = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
                        if st.success() && size == MODEL_SIZE && std::fs::rename(&part, &dest).is_ok() {
                            shared.set_status(Status::Loading);
                            shared.queue.lock().unwrap().load = true;
                            shared.wake.notify_one();
                        } else {
                            let mut err = String::new();
                            if let Some(mut e) = child.stderr.take() {
                                use std::io::Read;
                                let _ = e.read_to_string(&mut err);
                            }
                            let _ = std::fs::remove_file(&part);
                            let msg = if err.trim().is_empty() { "Download failed".to_string() } else { format!("Download failed: {}", err.trim()) };
                            shared.set_status(Status::Failed(msg));
                        }
                        return;
                    }
                    Ok(None) => {
                        let size = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
                        shared.set_status(Status::Downloading(size));
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    }
                    Err(e) => return shared.set_status(Status::Failed(e.to_string())),
                }
            }
        });
    }

    pub fn rank(&self, job: RankJob) {
        let mut q = self.shared.queue.lock().unwrap();
        q.rank.push_back(job);
        while q.rank.len() > 4 {
            q.rank.pop_front();
        }
        drop(q);
        self.shared.wake.notify_one();
    }

    /// Ask for a continuation, replacing any request that hasn't started.
    pub fn complete(&self, job: CompleteJob) {
        self.shared.queue.lock().unwrap().complete = Some(job);
        self.shared.wake.notify_one();
    }

    pub fn cancel_complete(&self) {
        self.shared.queue.lock().unwrap().complete = None;
    }

    /// Replace the sentences waiting for a grammar check.
    pub fn set_grammar_queue(&self, sentences: Vec<String>) {
        let mut q = self.shared.queue.lock().unwrap();
        q.grammar = sentences.into();
        drop(q);
        self.shared.wake.notify_one();
    }

    pub fn take_rank(&self) -> Vec<RankResult> {
        std::mem::take(&mut self.shared.results.lock().unwrap().rank)
    }

    pub fn take_complete(&self) -> Option<CompleteResult> {
        self.shared.results.lock().unwrap().complete.take()
    }

    /// The grammar check of a sentence: None = not checked yet, Some(None) = fine,
    /// Some(Some(fix)) = the corrected sentence.
    pub fn grammar(&self, sentence: &str) -> Option<Option<String>> {
        self.shared.results.lock().unwrap().grammar.get(sentence).cloned()
    }

    /// Run `f` with the grammar cache locked (for scanning many sentences at once).
    pub fn with_grammar<R>(&self, f: impl FnOnce(&HashMap<String, Option<String>>) -> R) -> R {
        f(&self.shared.results.lock().unwrap().grammar)
    }

    pub fn grammar_gen(&self) -> u64 {
        self.shared.results.lock().unwrap().grammar_gen
    }
}

impl Drop for Lm {
    fn drop(&mut self) {
        self.shared.queue.lock().unwrap().quit = true;
        self.shared.wake.notify_one();
    }
}

// ------------------------------------------------------------------ worker

enum Job {
    Rank(RankJob),
    Complete(CompleteJob),
    Grammar(String),
}

fn worker(shared: Arc<Shared>) {
    use llama_cpp_2::llama_backend::LlamaBackend;
    use llama_cpp_2::model::LlamaModel;
    use llama_cpp_2::model::params::LlamaModelParams;

    // wait until asked to load
    {
        let mut q = shared.queue.lock().unwrap();
        while !q.load && !q.quit {
            q = shared.wake.wait(q).unwrap();
        }
        if q.quit {
            return;
        }
    }
    let mut backend = match LlamaBackend::init() {
        Ok(b) => b,
        Err(e) => return shared.set_status(Status::Failed(e.to_string())),
    };
    backend.void_logs();
    let model = loop {
        match LlamaModel::load_from_file(&backend, model_path(), &LlamaModelParams::default()) {
            Ok(m) => break m,
            Err(e) => {
                shared.set_status(Status::Failed(format!("Couldn't load the model: {e}")));
                // wait for another load request (e.g. after a fresh download)
                let mut q = shared.queue.lock().unwrap();
                q.load = false;
                while !q.load && !q.quit {
                    q = shared.wake.wait(q).unwrap();
                }
                if q.quit {
                    return;
                }
            }
        }
    };
    let mut eng = match Engine::new(&backend, &model) {
        Ok(e) => e,
        Err(e) => return shared.set_status(Status::Failed(e)),
    };
    shared.set_status(Status::Ready);

    loop {
        let job = {
            let mut q = shared.queue.lock().unwrap();
            loop {
                if q.quit {
                    return;
                }
                if let Some(j) = q.rank.pop_front() {
                    break Job::Rank(j);
                }
                if let Some(j) = q.complete.take() {
                    break Job::Complete(j);
                }
                if let Some(s) = q.grammar.pop_front() {
                    break Job::Grammar(s);
                }
                q = shared.wake.wait(q).unwrap();
            }
        };
        match job {
            Job::Rank(j) => {
                let mut cands = Vec::new();
                if let Some(d) = j.dict.get() {
                    d.suggest(&straight_quotes(&j.word), &mut cands);
                }
                cands.retain(|c| !c.eq_ignore_ascii_case(&j.word) && !c.contains('-'));
                cands.truncate(6);
                let (original, scores) = if cands.is_empty() {
                    (0.0, Vec::new())
                } else {
                    let mut words = vec![j.word.as_str()];
                    words.extend(cands.iter().map(String::as_str));
                    let mut s = eng.score_words(&j.before, &words, &j.after);
                    let original = s.remove(0);
                    (original, s)
                };
                shared.results.lock().unwrap().rank.push(RankResult { id: j.id, cands, scores, original });
            }
            Job::Complete(j) => {
                let text = eng.complete(&j.context);
                shared.results.lock().unwrap().complete = Some(CompleteResult { id: j.id, text });
            }
            Job::Grammar(s) => {
                if shared.results.lock().unwrap().grammar.contains_key(&s) {
                    continue;
                }
                let fix = eng.grammar(&s);
                let mut r = shared.results.lock().unwrap();
                if r.grammar.len() > 20_000 {
                    r.grammar.clear();
                }
                r.grammar.insert(s, fix);
                r.grammar_gen += 1;
            }
        }
        shared.repaint();
    }
}

// ------------------------------------------------------------------ inference

use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::token::LlamaToken;

const N_CTX: u32 = 2048;
/// Sequences the context holds at once: the shared text plus one per candidate word.
const N_SEQ: u32 = 8;

struct Engine<'m> {
    model: &'m LlamaModel,
    ctx: LlamaContext<'m>,
    batch: LlamaBatch<'static>,
}

fn log_softmax(logits: &[f32], t: usize) -> f32 {
    let m = logits.iter().copied().fold(f32::MIN, f32::max);
    let s: f32 = logits.iter().map(|x| (x - m).exp()).sum();
    logits[t] - m - s.ln()
}

fn argmax(logits: &[f32]) -> usize {
    let mut best = 0;
    for (i, &v) in logits.iter().enumerate() {
        if v > logits[best] {
            best = i;
        }
    }
    best
}

/// Few-shot prompts for grammar correction. Two differently worded prompts catch
/// different mistakes; both answer "copy it exactly" for correct sentences.
const GRAMMAR_SHOTS: [&str; 2] = [
    "Fix grammar mistakes. If the sentence is correct, copy it exactly.\n\nInput: He go to the store yesterday.\nOutput: He went to the store yesterday.\n\nInput: The weather is lovely today.\nOutput: The weather is lovely today.\n\nInput: Their are many reasons to stay.\nOutput: There are many reasons to stay.\n\nInput: We was planning to leave early, but the train were late.\nOutput: We were planning to leave early, but the train was late.\n\nInput: I enjoy reading books on rainy afternoons.\nOutput: I enjoy reading books on rainy afternoons.\n\nInput: She have finished her homework.\nOutput: She has finished her homework.\n\n",
    "Fix grammar mistakes. If the sentence is correct, copy it exactly.\n\nInput: He go to the store yesterday.\nOutput: He went to the store yesterday.\n\nInput: The weather is lovely today.\nOutput: The weather is lovely today.\n\nInput: Their are many reasons to stay, and its not too late.\nOutput: There are many reasons to stay, and it's not too late.\n\nInput: We was planning to leave early, but the trains was late.\nOutput: We were planning to leave early, but the trains were late.\n\nInput: I enjoy reading books on rainy afternoons.\nOutput: I enjoy reading books on rainy afternoons.\n\nInput: You should of told me you was coming, your always welcome.\nOutput: You should have told me you were coming, you're always welcome.\n\nInput: The new policy takes effect at the start of next month.\nOutput: The new policy takes effect at the start of next month.\n\nInput: She have two brother and they both plays soccer.\nOutput: She has two brothers and they both play soccer.\n\nInput: My manager will review the proposal before we send it out.\nOutput: My manager will review the proposal before we send it out.\n\nInput: He can runs faster than me.\nOutput: He can run faster than me.\n\n",
];

impl<'m> Engine<'m> {
    fn new(backend: &llama_cpp_2::llama_backend::LlamaBackend, model: &'m LlamaModel) -> Result<Engine<'m>, String> {
        use llama_cpp_2::context::params::LlamaContextParams;
        let threads = std::thread::available_parallelism().map(|n| n.get() / 2).unwrap_or(2).clamp(1, 6) as i32;
        let params = LlamaContextParams::default().with_n_ctx(std::num::NonZeroU32::new(N_CTX)).with_n_batch(N_CTX).with_n_threads(threads).with_n_threads_batch(threads).with_n_seq_max(N_SEQ).with_kv_unified(true);
        let ctx = model.new_context(backend, params).map_err(|e| format!("Couldn't start the model: {e}"))?;
        Ok(Engine { model, ctx, batch: LlamaBatch::new(N_CTX as usize, N_SEQ as i32) })
    }

    fn tokens(&self, text: &str) -> Vec<LlamaToken> {
        let mut v = vec![self.model.vocab().bos()];
        v.extend(self.model.vocab().tokenize(text.as_bytes(), false, false));
        v
    }

    /// Evaluate `toks` from scratch; logits for every position when `all`, else the last.
    fn eval(&mut self, toks: &[LlamaToken], all: bool) -> bool {
        self.ctx.clear_kv_cache();
        self.batch.clear();
        let n = toks.len();
        for (i, t) in toks.iter().enumerate() {
            if self.batch.add(*t, i as i32, &[0], all || i + 1 == n).is_err() {
                return false;
            }
        }
        self.ctx.decode(&mut self.batch).is_ok()
    }

    /// Total log-probability of `text` (after BOS).
    fn score(&mut self, text: &str) -> f32 {
        let toks = self.tokens(text);
        if toks.len() > N_CTX as usize || !self.eval(&toks, true) {
            return f32::MIN;
        }
        (1..toks.len()).map(|i| log_softmax(self.ctx.get_logits_ith(i as i32 - 1), toks[i].0 as usize)).sum()
    }

    /// Log-probability of `word` followed by `after`, given `before`.
    fn score_word(&mut self, before: &str, word: &str, after: &str) -> f32 {
        let before = before.trim_end();
        let (text, skip) = if before.is_empty() { (format!("{word}{after}"), 1) } else { (format!("{before} {word}{after}"), self.tokens(before).len()) };
        let toks = self.tokens(&text);
        if toks.len() > N_CTX as usize || !self.eval(&toks, true) {
            return f32::MIN;
        }
        (skip.max(1)..toks.len()).map(|i| log_softmax(self.ctx.get_logits_ith(i as i32 - 1), toks[i].0 as usize)).sum()
    }

    /// `score_word` for several words in the same place. The text before them is read
    /// once and each word continues it in its own sequence, all in one batch.
    fn score_words(&mut self, before: &str, words: &[&str], after: &str) -> Vec<f32> {
        let slow = |eng: &mut Self| words.iter().map(|w| eng.score_word(before, w, after)).collect();
        let before = before.trim_end();
        if before.is_empty() || words.is_empty() || words.len() >= N_SEQ as usize {
            return slow(self);
        }
        let pre = self.tokens(before);
        let mut suf = Vec::new();
        for w in words {
            let toks = self.tokens(&format!("{before} {w}{after}"));
            // the words must not change how the text before them splits into tokens
            if toks.len() <= pre.len() || toks[..pre.len()] != pre[..] {
                return slow(self);
            }
            suf.push(toks[pre.len()..].to_vec());
        }
        if pre.len() + suf.iter().map(Vec::len).sum::<usize>() > N_CTX as usize || !self.eval(&pre, false) {
            return slow(self);
        }
        let first = self.ctx.get_logits_ith(pre.len() as i32 - 1).to_vec();
        for k in 1..=words.len() {
            if self.ctx.copy_kv_cache_seq(0, k as i32, None, None).is_err() {
                return slow(self);
            }
        }
        self.batch.clear();
        let mut starts = Vec::new();
        for (k, sf) in suf.iter().enumerate() {
            starts.push(self.batch.n_tokens());
            for (j, t) in sf.iter().enumerate() {
                if self.batch.add(*t, (pre.len() + j) as i32, &[k as i32 + 1], true).is_err() {
                    return slow(self);
                }
            }
        }
        if self.ctx.decode(&mut self.batch).is_err() {
            return slow(self);
        }
        suf.iter()
            .zip(starts)
            .map(|(sf, st)| log_softmax(&first, sf[0].0 as usize) + (1..sf.len()).map(|j| log_softmax(self.ctx.get_logits_ith(st + j as i32 - 1), sf[j].0 as usize)).sum::<f32>())
            .collect()
    }

    /// Greedy generation after `toks`, stopping at a newline, `max` tokens, or (with
    /// `min_lp`) the first token the model is unsure about.
    fn generate(&mut self, toks: &[LlamaToken], max: usize, min_lp: Option<f32>) -> String {
        if toks.len() + max > N_CTX as usize || !self.eval(toks, false) {
            return String::new();
        }
        let vocab = self.model.vocab();
        let mut out = Vec::new();
        let mut pos = toks.len() as i32;
        for _ in 0..max {
            let logits = self.ctx.get_logits_ith(self.batch.n_tokens() - 1);
            let best = argmax(logits);
            if min_lp.is_some_and(|m| log_softmax(logits, best) < m) {
                break;
            }
            let tok = LlamaToken(best as i32);
            if vocab.is_eog(tok) {
                break;
            }
            let piece = vocab.token_to_piece(tok, false, None);
            if let Some(nl) = piece.iter().position(|&b| b == b'\n') {
                out.extend_from_slice(&piece[..nl]);
                break;
            }
            out.extend_from_slice(&piece);
            self.batch.clear();
            if self.batch.add(tok, pos, &[0], true).is_err() || self.ctx.decode(&mut self.batch).is_err() {
                break;
            }
            pos += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// A short continuation of `context`, or "" when the model has no confident guess.
    fn complete(&mut self, context: &str) -> String {
        let trailing_space = context.ends_with(char::is_whitespace);
        let ctx_text = context.trim_end();
        if ctx_text.is_empty() {
            return String::new();
        }
        let toks = self.tokens(ctx_text);
        let out = self.generate(&toks, 10, Some(-1.6));
        // stop at the end of the sentence
        let mut text = String::new();
        for ch in out.chars() {
            text.push(ch);
            if ".!?".contains(ch) {
                break;
            }
        }
        if trailing_space {
            // the caret is after a space: the continuation must start a new word
            match text.strip_prefix(' ') {
                Some(t) => text = t.to_string(),
                None => return String::new(),
            }
        }
        // drop a dangling partial word the model stopped in the middle of
        if !text.ends_with(|c: char| ".!?,;:".contains(c)) && text.split_whitespace().count() > 1 && out.chars().count() > text.chars().count() {
            if let Some(i) = text.rfind(' ') {
                text.truncate(i);
            }
        }
        let text = text.trim_end().to_string();
        if text.chars().filter(|c| c.is_alphanumeric()).count() < 2 { String::new() } else { text }
    }

    /// The corrected sentence (with straight quotes), or None when the sentence is fine
    /// (or no fix is convincing).
    fn grammar(&mut self, sentence: &str) -> Option<String> {
        let sentence = straight_quotes(sentence);
        let sentence = sentence.as_str();
        let mut cands: Vec<String> = Vec::new();
        for shots in GRAMMAR_SHOTS {
            let prompt = format!("{shots}Input: {sentence}\nOutput:");
            let toks = self.tokens(&prompt);
            let out = self.generate(&toks, 96, None).trim().to_string();
            if out != sentence && !out.is_empty() && !cands.contains(&out) && small_edit(sentence, &out) {
                cands.push(out);
            }
        }
        if cands.is_empty() {
            return None;
        }
        // keep a fix only if the model finds it clearly more natural than the original
        let base = self.score(sentence);
        let mut best: Option<(String, f32)> = None;
        for c in cands {
            let gain = self.score(&c) - base;
            if gain >= 1.0 && best.as_ref().is_none_or(|b| gain > b.1) {
                best = Some((c, gain));
            }
        }
        best.map(|b| b.0)
    }
}

/// Curly quotes and apostrophes as plain ASCII (the model handles those far better).
pub fn straight_quotes(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' => '\'',
            '\u{201C}' | '\u{201D}' => '"',
            c => c,
        })
        .collect()
}

/// A correction worth showing changes at most three words (and at most a third of the
/// sentence), and doesn't merely delete words: anything bigger is a rewrite.
fn small_edit(a: &str, b: &str) -> bool {
    let x: Vec<&str> = a.split_whitespace().collect();
    let y: Vec<&str> = b.split_whitespace().collect();
    let edits = word_diff(&x, &y);
    if edits.is_empty() {
        return false;
    }
    let changed: usize = edits.iter().map(|e| (e.1 - e.0).max(e.3 - e.2)).sum();
    let pure_delete = edits.iter().any(|e| e.3 == e.2);
    changed <= 3 && changed * 3 <= x.len().max(1) && !pure_delete
}

/// Word-level diff: (a_start, a_end, b_start, b_end) for each changed stretch.
pub fn word_diff<T: PartialEq>(x: &[T], y: &[T]) -> Vec<(usize, usize, usize, usize)> {
    let (n, m) = (x.len(), y.len());
    let mut d = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            d[i][j] = if x[i] == y[j] { d[i + 1][j + 1] + 1 } else { d[i + 1][j].max(d[i][j + 1]) };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut start: Option<(usize, usize)> = None;
    while i < n || j < m {
        if i < n && j < m && x[i] == y[j] {
            if let Some((a, b)) = start.take() {
                out.push((a, i, b, j));
            }
            i += 1;
            j += 1;
            continue;
        }
        if start.is_none() {
            start = Some((i, j));
        }
        if j < m && (i == n || d[i][j + 1] >= d[i + 1][j]) {
            j += 1;
        } else {
            i += 1;
        }
    }
    if let Some((a, b)) = start {
        out.push((a, n, b, m));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_finds_changes() {
        let a: Vec<&str> = "She don't like it when people is late.".split(' ').collect();
        let b: Vec<&str> = "She doesn't like it when people are late.".split(' ').collect();
        assert_eq!(word_diff(&a, &b), vec![(1, 2, 1, 2), (6, 7, 6, 7)]);
        let c: Vec<&str> = "I could of done it.".split(' ').collect();
        let d: Vec<&str> = "I could have done it.".split(' ').collect();
        assert_eq!(word_diff(&c, &d), vec![(2, 3, 2, 3)]);
        assert!(small_edit("He go to school every day.", "He goes to school every day."));
        assert!(!small_edit("Your the best friend I ever had.", "Your best friend I ever had."));
        assert!(!small_edit("It is fine.", "It is fine."));
    }

    /// Needs the downloaded model: `cargo test --release model_smoke -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn model_smoke() {
        use llama_cpp_2::llama_backend::LlamaBackend;
        use llama_cpp_2::model::params::LlamaModelParams;
        let mut be = LlamaBackend::init().unwrap();
        be.void_logs();
        let model = LlamaModel::load_from_file(&be, model_path(), &LlamaModelParams::default()).unwrap();
        let mut eng = Engine::new(&be, &model).unwrap();
        for c in ["I went to the store to buy some bread and milk. Thank you for your email. I will get back to you", "The meeting has been moved to next", "Photosynthesis is the process by which ", "Dear Sam,\nI hope this email finds you", "In conclusion, the results suggest"] {
            let t = std::time::Instant::now();
            println!("COMPLETE {c:?} -> {:?} ({:?})", eng.complete(c), t.elapsed());
        }
        let s1 = eng.score_word("I went to the store to buy some", "bread", " and");
        let s2 = eng.score_word("I went to the store to buy some", "broad", " and");
        assert!(s1 > s2 + 3.0, "{s1} vs {s2}");
        // sorting a menu's worth of suggestions: "Their" first, and quick
        let before = "We met the neighbours yesterday afternoon at the park near the school. ".repeat(4);
        let t = std::time::Instant::now();
        let cands = ["Shier", "Thieu", "Their", "Tier", "Trier", "Thine"];
        let scores = eng.score_words(&before, &cands, " dog was very friendly.");
        let fast = t.elapsed();
        let slow: Vec<f32> = cands.iter().map(|c| eng.score_word(&before, c, " dog was very friendly.")).collect();
        let best = (0..cands.len()).max_by(|a, b| scores[*a].total_cmp(&scores[*b])).unwrap();
        println!("RANK {:?} best={} ({:?}); one by one {:?} ({:?})", scores, cands[best], fast, slow, t.elapsed() - fast);
        assert_eq!(cands[best], "Their");
        for (a, b) in scores.iter().zip(&slow) {
            assert!((a - b).abs() < 0.05, "{scores:?} vs {slow:?}");
        }
        assert_eq!(eng.grammar("There is many people here.").as_deref(), Some("There are many people here."));
        assert_eq!(eng.grammar("The museum is closed on Mondays."), None);
    }
}
