//! Persistent user settings and the recent-documents list.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::StyleSheet;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recent {
    pub path: PathBuf,
    pub title: String,
    pub opened: i64,
    #[serde(default)]
    pub starred: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub author: String,
    pub recents: Vec<Recent>,
    pub show_ruler: bool,
    pub show_outline: bool,
    pub show_equation_toolbar: bool,
    pub spell_underline: bool,
    pub smart_quotes: bool,
    pub auto_capitalize: bool,
    pub auto_links: bool,
    pub auto_lists: bool,
    pub substitutions: bool,
    pub word_count_box: bool,
    pub personal_dict: Vec<String>,
    pub default_styles: Option<StyleSheet>,
    pub recent_colors: Vec<(u8, u8, u8)>,
    pub home_list_view: bool,
    #[serde(default)]
    pub default_section: Option<crate::model::Section>,
    #[serde(default)]
    pub default_pageless: Option<bool>,
    /// home screen: 0 = last opened by me, 1 = title
    #[serde(default)]
    pub home_sort: u8,
    #[serde(default)]
    pub home_hide_templates: bool,
    #[serde(default)]
    pub dark_mode: bool,
    /// Writing assistant (on-device language model)
    pub ai_autocorrect: bool,
    pub ai_predict: bool,
    pub ai_grammar: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let user = std::env::var("USER").unwrap_or_else(|_| "Me".into());
        let mut author = user.clone();
        if let Some(c) = author.get_mut(0..1) {
            c.make_ascii_uppercase();
        }
        Settings {
            author,
            recents: vec![],
            show_ruler: true,
            show_outline: true,
            show_equation_toolbar: false,
            spell_underline: true,
            smart_quotes: true,
            auto_capitalize: true,
            auto_links: true,
            auto_lists: true,
            substitutions: true,
            word_count_box: false,
            personal_dict: vec![],
            default_styles: None,
            recent_colors: vec![],
            home_list_view: false,
            default_section: None,
            default_pageless: None,
            home_sort: 0,
            home_hide_templates: false,
            dark_mode: false,
            ai_autocorrect: true,
            ai_predict: true,
            ai_grammar: true,
        }
    }
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("waytype")
}

pub fn docs_dir() -> PathBuf {
    let d = dirs::document_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))).join("WayType");
    let _ = std::fs::create_dir_all(&d);
    d
}

impl Settings {
    pub fn load() -> Settings {
        let p = config_dir().join("settings.json");
        std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let d = config_dir();
        let _ = std::fs::create_dir_all(&d);
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(d.join("settings.json"), s);
        }
    }
    pub fn touch_recent(&mut self, path: &std::path::Path, title: &str) {
        let starred = self.recents.iter().find(|r| r.path == path).map(|r| r.starred).unwrap_or(false);
        self.recents.retain(|r| r.path != path);
        self.recents.insert(0, Recent { path: path.to_path_buf(), title: title.to_string(), opened: chrono::Utc::now().timestamp(), starred });
        self.recents.truncate(60);
        self.save();
    }
    /// Whether any writing-assistant feature needs the language model.
    pub fn ai_any(&self) -> bool {
        self.ai_autocorrect || self.ai_predict || self.ai_grammar
    }
    pub fn prefs(&self) -> crate::editor::Prefs {
        crate::editor::Prefs {
            smart_quotes: self.smart_quotes,
            auto_capitalize: self.auto_capitalize,
            auto_links: self.auto_links,
            auto_lists: self.auto_lists,
            substitutions: self.substitutions,
            spellcheck: self.spell_underline,
            word_count_box: self.word_count_box,
        }
    }
}
