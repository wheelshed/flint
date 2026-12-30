use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const APP_ID: &str = "io.github.wheelshed.flint";
const ICON_SVG: &str = include_str!("../assets/flint.svg");
const SYSTEM_AUTOSTART: &str = "/etc/xdg/autostart/io.github.wheelshed.flint.desktop";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    /// Binary lives in a user-writable directory (e.g. ~/.local/bin/flint).
    UserWritable,
    /// Binary lives in a root-owned system directory (e.g. /usr/bin/flint via RPM).
    SystemPackage,
}

pub fn detect_install_kind() -> InstallKind {
    let Ok(exe) = crate::updater::current_program() else {
        return InstallKind::UserWritable;
    };
    let Some(dir) = exe.parent() else {
        return InstallKind::UserWritable;
    };

    let probe = dir.join(format!(".flint.write-probe.{}", std::process::id()));
    match fs::write(&probe, b"") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            InstallKind::UserWritable
        }
        Err(_) => InstallKind::SystemPackage,
    }
}

fn user_autostart_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("autostart")
        .join(format!("{APP_ID}.desktop"))
}

fn user_desktop_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("applications")
        .join(format!("{APP_ID}.desktop"))
}

fn user_icon_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("icons/hicolor/scalable/apps")
        .join(format!("{APP_ID}.svg"))
}

fn user_bin_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".local/bin/flint")
}

pub fn is_autostart_enabled() -> bool {
    let user_path = user_autostart_path();
    if let Ok(content) = fs::read_to_string(&user_path) {
        let disabled = content.lines().any(|line| {
            let t = line.trim();
            t.eq_ignore_ascii_case("Hidden=true")
                || t.eq_ignore_ascii_case("X-GNOME-Autostart-enabled=false")
        });
        return !disabled;
    }
    Path::new(SYSTEM_AUTOSTART).exists()
}

pub fn set_autostart(enabled: bool) {
    let user_path = user_autostart_path();
    let system_exists = Path::new(SYSTEM_AUTOSTART).exists();

    if enabled {
        let exe = crate::updater::current_program().unwrap_or_else(|_| user_bin_path());
        if let Some(parent) = user_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let content = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Flint\n\
             Comment=Start Flint in background\n\
             Exec={} --hidden\n\
             Icon={APP_ID}\n\
             Terminal=false\n\
             X-GNOME-Autostart-enabled=true\n\
             NoDisplay=true\n",
            exe.display()
        );
        let _ = fs::write(&user_path, content);
    } else if system_exists {
        // Override /etc/xdg/autostart entry per XDG Autostart spec (no sudo required).
        if let Some(parent) = user_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let content = "[Desktop Entry]\n\
             Type=Application\n\
             Name=Flint\n\
             Hidden=true\n\
             X-GNOME-Autostart-enabled=false\n";
        let _ = fs::write(&user_path, content);
    } else {
        let _ = fs::remove_file(&user_path);
    }
}

/// User-level installation (no sudo): copies binary to ~/.local/bin/flint,
/// installs app icon + desktop menu entry + autostart, and starts Flint detached.
pub fn run_user_install() -> Result<(), String> {
    let current = std::env::current_exe().map_err(|e| format!("无法获取当前路径: {e}"))?;
    let target_bin = user_bin_path();

    if let Some(parent) = target_bin.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }

    let same_file = fs::canonicalize(&current).ok() == fs::canonicalize(&target_bin).ok();
    if !same_file {
        let staged = target_bin.with_extension("install.tmp");
        fs::copy(&current, &staged).map_err(|e| format!("复制二进制失败: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755));
        }
        fs::rename(&staged, &target_bin).map_err(|e| format!("安装二进制失败: {e}"))?;
    }

    let icon_path = user_icon_path();
    if let Some(parent) = icon_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&icon_path, ICON_SVG).map_err(|e| format!("写入图标失败: {e}"))?;

    let desktop_path = user_desktop_path();
    if let Some(parent) = desktop_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let desktop_entry = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Flint\n\
         GenericName=Application Launcher\n\
         Comment=Minimal CPU-rendered keyboard launcher\n\
         Exec={}\n\
         Icon={APP_ID}\n\
         Terminal=false\n\
         Categories=Utility;\n\
         StartupNotify=false\n\
         StartupWMClass={APP_ID}\n",
        target_bin.display()
    );
    fs::write(&desktop_path, desktop_entry).map_err(|e| format!("写入桌面入口失败: {e}"))?;

    let autostart_path = user_autostart_path();
    if let Some(parent) = autostart_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let autostart_entry = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Flint\n\
         Comment=Start Flint in background\n\
         Exec={} --hidden\n\
         Icon={APP_ID}\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n\
         NoDisplay=true\n",
        target_bin.display()
    );
    fs::write(&autostart_path, autostart_entry).map_err(|e| format!("写入开机自启失败: {e}"))?;

    if let Some(apps_dir) = desktop_path.parent() {
        let _ = Command::new("update-desktop-database")
            .arg(apps_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    // Spawn installed binary detached so closing the terminal will not kill Flint.
    let mut cmd = Command::new(&target_bin);
    crate::apps::restore_child_env(&mut cmd);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let _ = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    println!("Flint 已安装到 {}", target_bin.display());
    println!("  应用图标与菜单: {}", desktop_path.display());
    println!("  开机自启已开启: {}", autostart_path.display());
    println!("  已在后台启动（可安全关闭此终端）");
    Ok(())
}

pub fn run_user_uninstall() {
    for path in [
        user_bin_path(),
        user_desktop_path(),
        user_autostart_path(),
        user_icon_path(),
    ] {
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
    }
    println!(
        "已移除用户态 Flint 安装文件（配置与历史保留在 ~/.config/flint 和 ~/.local/share/flint）。"
    );
}
