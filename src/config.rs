// Configuración persistente (en %APPDATA%\Barrendero\config.json).
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::util::data_dir;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct IncludeFolder {
    pub path: String,
    pub recursive: bool,
    pub remove_subdirs: bool,
    /// Extensiones separadas por comas (vacío = todos los archivos).
    pub exts: String,
}

impl Default for IncludeFolder {
    fn default() -> Self {
        Self { path: String::new(), recursive: true, remove_subdirs: true, exts: String::new() }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct HistoryEntry {
    pub date: String,
    pub freed: u64,
    pub files: u64,
    pub auto: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub dark: bool,
    /// Elementos de limpieza marcados/desmarcados por el usuario (id -> activo).
    pub selected: HashMap<String, bool>,
    pub temp_older_24h: bool,
    pub secure_delete: bool,
    pub confirm_clean: bool,
    pub includes: Vec<IncludeFolder>,
    pub exclusions: Vec<String>,
    pub total_freed: u64,
    pub history: Vec<HistoryEntry>,
    pub reg_categories: HashMap<String, bool>,
    pub dup_folders: Vec<String>,
    /// Webs cuyas cookies no se borran nunca (p. ej. "google.com").
    pub keep_cookies: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            dark: true,
            selected: HashMap::new(),
            temp_older_24h: true,
            secure_delete: false,
            confirm_clean: true,
            includes: Vec::new(),
            exclusions: Vec::new(),
            total_freed: 0,
            history: Vec::new(),
            reg_categories: HashMap::new(),
            dup_folders: Vec::new(),
            keep_cookies: Vec::new(),
        }
    }
}

impl Config {
    fn path() -> std::path::PathBuf {
        data_dir().join("config.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = Self::path().with_extension("tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, Self::path());
            }
        }
    }

    pub fn is_on(&self, id: &str, default: bool) -> bool {
        self.selected.get(id).copied().unwrap_or(default)
    }

    pub fn set_on(&mut self, id: &str, on: bool) {
        self.selected.insert(id.to_string(), on);
    }

    pub fn add_history(&mut self, freed: u64, files: u64, auto: bool) {
        self.total_freed += freed;
        self.history.insert(0, HistoryEntry { date: crate::util::now_str(), freed, files, auto });
        self.history.truncate(100);
    }
}
