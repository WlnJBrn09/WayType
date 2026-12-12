//! Spell checking (Hunspell en_US via spellbook), loaded in the background.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

pub type SharedDict = Arc<OnceLock<spellbook::Dictionary>>;

pub struct Spell {
    dict: SharedDict,
    cache: HashMap<String, bool>,
    pub personal: HashSet<String>,
    pub ignored: HashSet<String>,
}

impl Spell {
    pub fn new(personal: Vec<String>) -> Spell {
        let dict: SharedDict = Arc::new(OnceLock::new());
        let d2 = dict.clone();
        std::thread::spawn(move || {
            let aff = include_str!("../assets/dict/en_US.aff");
            let dic = include_str!("../assets/dict/en_US.dic");
            if let Ok(d) = spellbook::Dictionary::new(aff, dic) {
                let _ = d2.set(d);
            }
        });
        Spell { dict, cache: HashMap::new(), personal: personal.into_iter().collect(), ignored: HashSet::new() }
    }

    pub fn ready(&self) -> bool {
        self.dict.get().is_some()
    }

    /// The dictionary, for looking words up off the UI thread.
    pub fn shared(&self) -> SharedDict {
        self.dict.clone()
    }

    /// True when the word is misspelled.
    pub fn misspelled(&mut self, word: &str) -> bool {
        if word.chars().count() < 2 || word.chars().any(|c| c.is_ascii_digit()) {
            return false;
        }
        let w = word.trim_matches(|c: char| c == '\'' || c == '\u{2019}');
        if w.is_empty() || self.personal.contains(&w.to_lowercase()) || self.ignored.contains(w) {
            return false;
        }
        if let Some(v) = self.cache.get(w) {
            return *v;
        }
        let Some(d) = self.dict.get() else { return false };
        let norm = w.replace('\u{2019}', "'");
        let bad = !d.check(&norm);
        if self.cache.len() > 50_000 {
            self.cache.clear();
        }
        self.cache.insert(w.to_string(), bad);
        bad
    }

    pub fn suggest(&self, word: &str) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(d) = self.dict.get() {
            d.suggest(&word.replace('\u{2019}', "'"), &mut out);
        }
        out.truncate(6);
        out
    }

    /// The form of a word `misspelled` looks up (surrounding apostrophes removed).
    fn key(word: &str) -> &str {
        word.trim_matches(|c: char| c == '\'' || c == '\u{2019}')
    }
    pub fn add_word(&mut self, word: &str) {
        let w = Self::key(word);
        self.personal.insert(w.to_lowercase());
        self.cache.remove(w);
    }
    pub fn ignore(&mut self, word: &str) {
        let w = Self::key(word);
        self.ignored.insert(w.to_string());
        self.cache.remove(w);
    }
}

