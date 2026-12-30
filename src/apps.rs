use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use pinyin::ToPinyin;

static ORIG_XMODIFIERS: OnceLock<Option<String>> = OnceLock::new();

/// Saves original `XMODIFIERS` before Flint disables XIM for itself so child apps
/// launched by Flint keep full input-method support (e.g. Fcitx).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn save_original_xmodifiers(val: Option<String>) {
    let _ = ORIG_XMODIFIERS.set(val);
}

pub(crate) fn restore_child_env(cmd: &mut Command) {
    if let Some(orig) = ORIG_XMODIFIERS.get() {
        match orig {
            Some(val) => {
                cmd.env("XMODIFIERS", val);
            }
            None => {
                cmd.env_remove("XMODIFIERS");
            }
        }
    }
}

fn detach_process_group(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = cmd;
}

#[derive(Debug, Clone)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub bin_name: String,
    pub icon_name: Option<String>,
    pub startup_wm_class: Option<String>,
    pub exec: Vec<String>,
    pub terminal: bool,
    /// Precomputed haystack: display name + full pinyin + initials + command basename + subtitle
    pub search_key: String,
}

impl AppEntry {
    pub fn launch(&self) {
        let Some((program, args)) = self.exec.split_first() else {
            return;
        };

        if self.terminal {
            launch_in_terminal(program, args);
            return;
        }

        let mut cmd = Command::new(program);
        restore_child_env(&mut cmd);
        detach_process_group(&mut cmd);
        let _ = cmd
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

pub fn load_apps() -> Vec<AppEntry> {
    let locales = vec!["zh_CN".to_string(), "zh".to_string(), "en".to_string()];
    let entries = freedesktop_desktop_entry::desktop_entries(&locales);

    let mut seen = HashSet::new();
    let mut apps = Vec::new();

    for entry in entries {
        if entry.no_display() {
            continue;
        }

        let Some(name) = entry.name(&locales).map(|s| s.trim().to_string()) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }

        let Ok(exec) = entry.parse_exec() else {
            continue;
        };
        let Some(bin) = exec.first() else {
            continue;
        };

        let bin_name = Path::new(bin)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(bin)
            .to_string();

        let dedup_key = (name.to_lowercase(), bin_name.to_lowercase());
        if !seen.insert(dedup_key) {
            continue;
        }

        let subtitle = entry
            .comment(&locales)
            .or_else(|| entry.generic_name(&locales))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != &name)
            .unwrap_or_else(|| bin_name.clone());

        let (name_py_full, name_py_init) = extract_pinyin(&name);
        let (_, sub_py_init) = extract_pinyin(&subtitle);

        let search_key =
            format!("{name} {name_py_full} {name_py_init} {bin_name} {subtitle} {sub_py_init}");

        let icon_name = entry
            .icon()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let startup_wm_class = entry
            .startup_wm_class()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        apps.push(AppEntry {
            id: entry.id().to_string(),
            name,
            subtitle,
            bin_name,
            icon_name,
            startup_wm_class,
            exec,
            terminal: entry.terminal(),
            search_key,
        });
    }

    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

fn extract_pinyin(input: &str) -> (String, String) {
    let mut full = String::new();
    let mut initials = String::new();

    for py in input.to_pinyin().flatten() {
        let plain = py.plain();
        full.push_str(plain);
        if let Some(first) = plain.chars().next() {
            initials.push(first);
        }
    }

    (full, initials)
}

fn launch_in_terminal(program: &str, args: &[String]) {
    let candidates = [
        std::env::var("TERMINAL").ok(),
        Some("x-terminal-emulator".to_string()),
        Some("gnome-terminal".to_string()),
        Some("xfce4-terminal".to_string()),
        Some("konsole".to_string()),
        Some("xterm".to_string()),
    ];

    for term in candidates.into_iter().flatten() {
        let flag = if term.contains("gnome-terminal") {
            "--"
        } else {
            "-e"
        };
        let mut cmd = Command::new(&term);
        restore_child_env(&mut cmd);
        detach_process_group(&mut cmd);
        let spawned = cmd
            .arg(flag)
            .arg(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();

        if spawned.is_ok() {
            return;
        }
    }
}
