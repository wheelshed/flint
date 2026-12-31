use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct EntryStats {
    count: u32,
    last_used: u64,
}

#[derive(Debug, Default)]
pub struct History {
    path: PathBuf,
    entries: HashMap<String, EntryStats>,
}

impl History {
    pub fn load() -> Self {
        let path = history_path();
        let entries = fs::read_to_string(&path)
            .ok()
            .and_then(|content| serde_json::from_str(&content).ok())
            .unwrap_or_default();

        Self { path, entries }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn record(&mut self, id: &str) {
        let now = now_secs();
        let stats = self.entries.entry(id.to_string()).or_default();
        stats.count = stats.count.saturating_add(1);
        stats.last_used = now;
        self.save();
    }

    /// Frequency + recency score used for empty-query ranking and tie-breaking.
    pub fn frecency(&self, id: &str) -> u32 {
        let Some(stats) = self.entries.get(id) else {
            return 0;
        };

        let age = now_secs().saturating_sub(stats.last_used);
        let recency_bonus = match age {
            0..=3_600 => 200,          // within 1 hour
            3_601..=86_400 => 120,     // within 24 hours
            86_401..=604_800 => 60,    // within 7 days
            604_801..=2_592_000 => 20, // within 30 days
            _ => 0,
        };

        let freq_bonus = stats.count.saturating_mul(25).min(500);
        freq_bonus + recency_bonus
    }

    fn save(&self) {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.entries) {
            let tmp = self
                .path
                .with_extension(format!("json.tmp.{}", std::process::id()));
            if fs::write(&tmp, json).is_ok() && fs::rename(&tmp, &self.path).is_err() {
                let _ = fs::remove_file(&tmp);
            }
        }
    }
}

fn history_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("flint")
        .join("history.json")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
