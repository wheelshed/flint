use std::fs;
use std::path::PathBuf;

use cpui::Appearance;
use serde::{Deserialize, Serialize};

pub const DEFAULT_HOTKEY: &str = "alt-space";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateMode {
    #[default]
    Manual,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl From<ThemeMode> for Appearance {
    fn from(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::System => Appearance::System,
            ThemeMode::Light => Appearance::Light,
            ThemeMode::Dark => Appearance::Dark,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub hotkey: String,
    pub update_mode: UpdateMode,
    pub theme: ThemeMode,
    /// Optional explicit proxy URL (e.g. `http://127.0.0.1:7897` or `socks5h://127.0.0.1:1080`).
    /// When empty, Flint automatically follows env vars and Linux desktop system proxy settings.
    pub proxy: String,
    /// Optional preferred UI font family name (e.g. `Source Han Sans CN`, `LXGW WenKai`).
    pub font: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            hotkey: DEFAULT_HOTKEY.to_string(),
            update_mode: UpdateMode::Manual,
            theme: ThemeMode::System,
            proxy: String::new(),
            font: String::new(),
        }
    }
}

impl AppConfig {
    pub fn load() -> Self {
        let path = config_path();
        let mut cfg: AppConfig = fs::read_to_string(&path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default();

        if let Ok(env_hotkey) = std::env::var("FLINT_HOTKEY") {
            let trimmed = env_hotkey.trim();
            if !trimmed.is_empty() {
                cfg.hotkey = trimmed.to_string();
            }
        }
        cfg
    }

    pub fn save(&self) {
        let path = config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(content) = toml::to_string_pretty(self) {
            let tmp = path.with_extension(format!("toml.tmp.{}", std::process::id()));
            if fs::write(&tmp, content).is_ok() && fs::rename(&tmp, &path).is_err() {
                let _ = fs::remove_file(&tmp);
            }
        }
    }
}

fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("flint")
        .join("config.toml")
}
