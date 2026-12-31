use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};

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
    pub working_dir: Option<String>,
    pub terminal: bool,
    /// Tier 1 match haystack: display name + full pinyin + pinyin initials
    pub name_key: String,
    /// Tier 2 match haystack: command basename + desktop entry id
    pub cmd_key: String,
    /// Tier 3 match haystack: localized comment / generic name + pinyin initials
    pub sub_key: String,
}

impl AppEntry {
    pub fn launch(&self) {
        let Some((program, args)) = self.exec.split_first() else {
            return;
        };

        if self.terminal {
            launch_in_terminal(program, args, self.working_dir.as_deref());
            return;
        }

        let mut cmd = Command::new(program);
        restore_child_env(&mut cmd);
        detach_process_group(&mut cmd);
        if let Some(dir) = &self.working_dir {
            cmd.current_dir(dir);
        }
        if let Ok(child) = cmd
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            track_child(child);
        }
    }
}

fn track_child(child: Child) {
    static CHILDREN: OnceLock<Mutex<Vec<Child>>> = OnceLock::new();
    let lock = CHILDREN.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut list) = lock.lock() {
        list.retain_mut(|c| !matches!(c.try_wait(), Ok(Some(_)) | Err(_)));
        list.push(child);
    }
}

pub fn load_apps() -> Vec<AppEntry> {
    let locales = preferred_locales();
    let entries = freedesktop_desktop_entry::desktop_entries(&locales);
    let current_desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let current_exe_canon = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok());

    let mut seen_ids = HashSet::new();
    let mut seen = HashSet::new();
    let mut apps = Vec::new();

    for entry in entries {
        // Respect Desktop Entry ID shadowing: a higher-priority entry (e.g. ~/.local) with
        // Hidden=true or NoDisplay=true hides lower-priority /usr/share entries of the same ID.
        if !seen_ids.insert(entry.id().to_string()) {
            continue;
        }
        if entry.no_display() || entry.hidden() {
            continue;
        }
        if matches!(entry.type_(), Some(t) if t != "Application") {
            continue;
        }
        if !desktop_should_show(
            entry.only_show_in().as_deref(),
            entry.not_show_in().as_deref(),
            &current_desktop,
        ) {
            continue;
        }
        if let Some(try_exec) = entry.try_exec()
            && !executable_exists(try_exec)
        {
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

        let startup_wm_class = entry
            .startup_wm_class()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        if is_self_desktop_entry(
            entry.id(),
            startup_wm_class.as_deref(),
            bin,
            current_exe_canon.as_deref(),
        ) {
            continue;
        }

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
        let (sub_py_full, sub_py_init) = extract_pinyin(&subtitle);

        let id = entry.id().to_string();
        let name_key = format!("{name} {name_py_full} {name_py_init}");
        let cmd_key = format!("{bin_name} {id}");
        let sub_key = format!("{subtitle} {sub_py_full} {sub_py_init}");

        let icon_name = entry
            .icon()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let working_dir = entry
            .path()
            .map(str::trim)
            .filter(|s| !s.is_empty() && Path::new(s).is_dir())
            .map(String::from);

        apps.push(AppEntry {
            id,
            name,
            subtitle,
            bin_name,
            icon_name,
            startup_wm_class,
            exec,
            working_dir,
            terminal: entry.terminal(),
            name_key,
            cmd_key,
            sub_key,
        });
    }

    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Desktop Entry Spec 1.5 Section 6 (`OnlyShowIn` / `NotShowIn`),
/// matching Switchblade `libs/gui2/linux/os_linux_desktop.h:85-97`.
fn desktop_should_show(
    only_in: Option<&[&str]>,
    not_in: Option<&[&str]>,
    cur_desktop: &str,
) -> bool {
    let has_only = only_in.is_some_and(|list| !list.is_empty());
    for cur in cur_desktop.split(':').filter(|s| !s.is_empty()) {
        if let Some(list) = only_in
            && list.contains(&cur)
        {
            return true;
        }
        if let Some(list) = not_in
            && list.contains(&cur)
        {
            return false;
        }
    }
    !has_only
}

/// Excludes Flint's own `.desktop` entry from the launcher list while keeping
/// `flint.desktop` visible in the system application menu (`NoDisplay=false`),
/// matching Ulauncher's `app_mode.py` self-exclusion pattern.
fn is_self_desktop_entry(
    desktop_id: &str,
    startup_wm_class: Option<&str>,
    exec_bin: &str,
    current_exe_canon: Option<&Path>,
) -> bool {
    let app_id = crate::install::APP_ID;
    if desktop_id.eq_ignore_ascii_case(app_id) {
        return true;
    }
    if startup_wm_class.is_some_and(|cls| cls.trim().eq_ignore_ascii_case(app_id)) {
        return true;
    }
    if let Some(self_exe) = current_exe_canon {
        let bin_path = Path::new(exec_bin);
        let candidate = if bin_path.is_absolute() {
            Some(bin_path.to_path_buf())
        } else if exec_bin.eq_ignore_ascii_case("flint")
            || self_exe.file_name().is_some_and(|f| f == exec_bin)
        {
            resolve_executable_path(exec_bin)
        } else {
            None
        };
        if let Some(path) = candidate
            && let Ok(canon) = std::fs::canonicalize(path)
            && canon == self_exe
        {
            return true;
        }
    }
    false
}

fn executable_exists(try_exec: &str) -> bool {
    try_exec.trim().is_empty() || resolve_executable_path(try_exec).is_some()
}

fn resolve_executable_path(cmd: &str) -> Option<PathBuf> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return is_executable_file(path).then(|| path.to_path_buf());
    }
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|dir| dir.join(trimmed))
        .find(|candidate| is_executable_file(candidate))
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    true
}

fn preferred_locales() -> Vec<String> {
    let mut locales: Vec<String> = Vec::new();
    let push = |locales: &mut Vec<String>, loc: &str| {
        let loc = loc.trim();
        if !loc.is_empty()
            && !loc.eq_ignore_ascii_case("C")
            && !loc.eq_ignore_ascii_case("POSIX")
            && !locales.iter().any(|l| l == loc)
        {
            locales.push(loc.to_string());
        }
    };
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(raw) = std::env::var(key) {
            let base = raw.split(['.', '@']).next().unwrap_or_default();
            push(&mut locales, base);
            if let Some((lang, _)) = base.split_once('_') {
                push(&mut locales, lang);
            }
            if !locales.is_empty() {
                break;
            }
        }
    }
    for fallback in ["zh_CN", "zh", "en"] {
        push(&mut locales, fallback);
    }
    locales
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

fn launch_in_terminal(program: &str, args: &[String], working_dir: Option<&str>) {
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
        if let Some(dir) = working_dir {
            cmd.current_dir(dir);
        }
        let spawned = cmd
            .arg(flag)
            .arg(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();

        if let Ok(child) = spawned {
            track_child(child);
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_only_show_in_and_not_show_in_order() {
        assert!(desktop_should_show(None, None, "Nde"));
        assert!(!desktop_should_show(Some(&["GNOME", "KDE"]), None, "Nde"));
        assert!(desktop_should_show(Some(&["GNOME", "Nde"]), None, "Nde"));
        assert!(!desktop_should_show(None, Some(&["Nde"]), "Nde"));
        assert!(desktop_should_show(
            Some(&["GNOME"]),
            Some(&["KDE"]),
            "GNOME:KDE"
        ));
    }

    #[test]
    fn excludes_self_desktop_entry() {
        let self_exe = std::env::current_exe()
            .ok()
            .and_then(|p| std::fs::canonicalize(p).ok());

        // Standard installed desktop ID
        assert!(is_self_desktop_entry(
            crate::install::APP_ID,
            None,
            "/usr/bin/flint",
            None
        ));
        // Custom desktop filename with Flint's StartupWMClass
        assert!(is_self_desktop_entry(
            "flint",
            Some(crate::install::APP_ID),
            "/usr/local/bin/flint",
            None
        ));
        // Custom desktop entry pointing directly to the running binary
        if let Some(exe) = self_exe.as_deref() {
            assert!(is_self_desktop_entry(
                "custom-launcher",
                None,
                &exe.to_string_lossy(),
                Some(exe)
            ));
        }
        // Unrelated apps remain visible
        assert!(!is_self_desktop_entry(
            "org.mozilla.firefox",
            Some("firefox"),
            "/usr/bin/firefox",
            self_exe.as_deref()
        ));
        assert!(!is_self_desktop_entry(
            "flint-notes",
            Some("flint-notes"),
            "/usr/bin/flint-notes",
            self_exe.as_deref()
        ));
    }
}
