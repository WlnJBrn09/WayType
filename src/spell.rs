//! Spell checking (Hunspell en_US via spellbook), loaded in the background.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

pub struct Spell {
    dict: Arc<Mutex<Option<spellbook::Dictionary>>>,
    cache: HashMap<String, bool>,
    pub personal: HashSet<String>,
    pub ignored: HashSet<String>,
}

impl Spell {
    pub fn new(personal: Vec<String>) -> Spell {
        let dict = Arc::new(Mutex::new(None));
        let d2 = dict.clone();
        std::thread::spawn(move || {
            let aff = include_str!("../assets/dict/en_US.aff");
            let dic = include_str!("../assets/dict/en_US.dic");
            if let Ok(d) = spellbook::Dictionary::new(aff, dic) {
                *d2.lock().unwrap() = Some(d);
            }
        });
        Spell { dict, cache: HashMap::new(), personal: personal.into_iter().collect(), ignored: HashSet::new() }
    }

    pub fn ready(&self) -> bool {
        self.dict.lock().map(|d| d.is_some()).unwrap_or(false)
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
        let Ok(guard) = self.dict.lock() else { return false };
        let Some(d) = guard.as_ref() else { return false };
        let norm = w.replace('\u{2019}', "'");
        let bad = !d.check(&norm);
        drop(guard);
        if self.cache.len() > 50_000 {
            self.cache.clear();
        }
        self.cache.insert(w.to_string(), bad);
        bad
    }

    pub fn suggest(&self, word: &str) -> Vec<String> {
        let mut out = Vec::new();
        if let Ok(g) = self.dict.lock() {
            if let Some(d) = g.as_ref() {
                d.suggest(&word.replace('\u{2019}', "'"), &mut out);
            }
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
