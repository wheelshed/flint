use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, SystemTime};

use cpui::Waker;

use crate::install::InstallKind;
use crate::proxy::{self, ProxyConfig};

/// Minimum wall-clock interval between automatic background update checks (handles VM suspend/resume).
const AUTO_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 3600);

/// Pending relaunch mode after `cpui::run` exits:
/// `0` = none, `1` = relaunch visible, `2` = relaunch `--hidden`.
static RELAUNCH_MODE: AtomicU8 = AtomicU8::new(0);

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_URL: &str = "https://github.com/wheelshed/flint/releases/latest";
const RELEASE_DOWNLOAD_BASE: &str = "https://github.com/wheelshed/flint/releases/download";
const ASSET_TARBALL: &str = "flint-linux-x86_64.tar.gz";
const ASSET_SHA256: &str = "flint-linux-x86_64.tar.gz.sha256";
const ASSET_RPM: &str = "flint-linux-x86_64.rpm";
const ASSET_RPM_SHA256: &str = "flint-linux-x86_64.rpm.sha256";

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: String,
    pub tarball_url: Option<String>,
    pub sha256_url: Option<String>,
    pub rpm_url: Option<String>,
    pub rpm_sha256_url: Option<String>,
}

#[derive(Debug, Clone)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading(String),
    ReadyToRestart(String),
    Error(String),
}

pub enum UpdateMsg {
    Checked(Result<Option<ReleaseInfo>, String>),
    Installed(Result<String, String>),
}

pub struct Updater {
    tx: Sender<UpdateMsg>,
    rx: Receiver<UpdateMsg>,
    pub kind: InstallKind,
    pub state: UpdateState,
    last_checked: Option<SystemTime>,
}

impl Updater {
    pub fn new(kind: InstallKind) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            kind,
            state: UpdateState::Idle,
            last_checked: None,
        }
    }

    pub fn supports_silent_auto(&self) -> bool {
        self.kind == InstallKind::UserWritable
    }

    /// Triggers a background update check if none has run yet or more than 6 hours have elapsed.
    pub fn maybe_auto_check(&mut self, custom_proxy: String, waker: Waker) {
        if matches!(
            self.state,
            UpdateState::Checking
                | UpdateState::Available(_)
                | UpdateState::Downloading(_)
                | UpdateState::ReadyToRestart(_)
        ) {
            return;
        }
        let due = self.last_checked.is_none_or(|t| {
            SystemTime::now()
                .duration_since(t)
                .unwrap_or(AUTO_CHECK_INTERVAL)
                >= AUTO_CHECK_INTERVAL
        });
        if due {
            self.start_check(custom_proxy, waker);
        }
    }

    pub fn start_check(&mut self, custom_proxy: String, waker: Waker) {
        if matches!(
            self.state,
            UpdateState::Checking | UpdateState::Downloading(_) | UpdateState::ReadyToRestart(_)
        ) {
            return;
        }
        self.last_checked = Some(SystemTime::now());
        self.state = UpdateState::Checking;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let proxy_cfg = proxy::resolve(&custom_proxy);
            let res = fetch_latest_release(&proxy_cfg);
            let _ = tx.send(UpdateMsg::Checked(res));
            waker.wake();
        });
    }

    pub fn start_download(&mut self, info: ReleaseInfo, custom_proxy: String, waker: Waker) {
        if matches!(
            self.state,
            UpdateState::Downloading(_) | UpdateState::ReadyToRestart(_)
        ) {
            return;
        }
        let version = info.version.clone();
        let kind = self.kind;
        self.state = UpdateState::Downloading(version);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let proxy_cfg = proxy::resolve(&custom_proxy);
            let res = match kind {
                InstallKind::UserWritable => download_and_replace_tarball(&info, &proxy_cfg),
                InstallKind::SystemPackage => download_and_install_rpm(&info, &proxy_cfg),
            };
            let _ = tx.send(UpdateMsg::Installed(res));
            waker.wake();
        });
    }

    pub fn poll(&mut self, auto_download: bool, custom_proxy: &str, waker: &Waker) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.rx.try_recv() {
            changed = true;
            match msg {
                UpdateMsg::Checked(Ok(Some(info))) => {
                    if auto_download && self.supports_silent_auto() {
                        self.start_download(info, custom_proxy.to_string(), waker.clone());
                    } else {
                        self.state = UpdateState::Available(info);
                    }
                }
                UpdateMsg::Checked(Ok(None)) => {
                    self.state = UpdateState::UpToDate;
                }
                UpdateMsg::Checked(Err(err)) => {
                    self.state = UpdateState::Error(err);
                }
                UpdateMsg::Installed(Ok(ver)) => {
                    self.state = UpdateState::ReadyToRestart(ver);
                }
                UpdateMsg::Installed(Err(err)) => {
                    self.state = UpdateState::Error(err);
                }
            }
        }
        changed
    }
}

/// Checks the latest version via `github.com/.../releases/latest` redirect instead of
/// `api.github.com`, avoiding the 60 req/hr unauthenticated IP rate limit on shared proxies.
fn fetch_latest_release(proxy_cfg: &ProxyConfig) -> Result<Option<ReleaseInfo>, String> {
    let mut cmd = Command::new("curl");
    proxy_cfg.apply_to(&mut cmd);
    let output = cmd
        .args([
            "-fsSLI",
            "--connect-timeout",
            "8",
            "--max-time",
            "20",
            "-o",
            "/dev/null",
            "-w",
            "%{url_effective}",
            LATEST_RELEASE_URL,
        ])
        .output()
        .map_err(|_| "未找到 curl".to_string())?;

    if !output.status.success() {
        return Err(describe_curl_error(output.status.code()));
    }

    let final_url = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let tag = final_url
        .rsplit_once("/releases/tag/")
        .map(|(_, t)| t.trim_end_matches('/').to_string())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "未找到发布版本".to_string())?;

    let remote = tag.trim_start_matches('v').to_string();
    if !is_newer(&remote, CURRENT_VERSION) {
        return Ok(None);
    }

    Ok(Some(ReleaseInfo {
        version: remote,
        tarball_url: Some(format!("{RELEASE_DOWNLOAD_BASE}/{tag}/{ASSET_TARBALL}")),
        sha256_url: Some(format!("{RELEASE_DOWNLOAD_BASE}/{tag}/{ASSET_SHA256}")),
        rpm_url: Some(format!("{RELEASE_DOWNLOAD_BASE}/{tag}/{ASSET_RPM}")),
        rpm_sha256_url: Some(format!("{RELEASE_DOWNLOAD_BASE}/{tag}/{ASSET_RPM_SHA256}")),
    }))
}

fn download_and_replace_tarball(
    info: &ReleaseInfo,
    proxy_cfg: &ProxyConfig,
) -> Result<String, String> {
    let tarball_url = info
        .tarball_url
        .as_deref()
        .ok_or_else(|| "缺少 tar.gz 安装包".to_string())?;
    let current_exe = current_program().map_err(|_| "无法定位当前程序路径".to_string())?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| "无效的程序目录".to_string())?;

    let base_tmp = dirs::cache_dir()
        .map(|d| d.join("flint"))
        .unwrap_or_else(std::env::temp_dir);
    let tmp_dir = base_tmp.join(format!("update-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).map_err(|_| "创建临时目录失败".to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp_dir, fs::Permissions::from_mode(0o700));
    }

    let result = (|| -> Result<String, String> {
        let tar_path = tmp_dir.join(ASSET_TARBALL);
        curl_download(tarball_url, &tar_path, proxy_cfg)?;

        if let Some(sha_url) = &info.sha256_url {
            let sha_path = tmp_dir.join(ASSET_SHA256);
            curl_download(sha_url, &sha_path, proxy_cfg)?;
            verify_sha256(&tmp_dir, &sha_path)?;
        }

        let untar = Command::new("tar")
            .args(["-xzf", ASSET_TARBALL])
            .current_dir(&tmp_dir)
            .status()
            .map_err(|_| "解压失败".to_string())?;
        if !untar.success() {
            return Err("解压失败".to_string());
        }

        let extracted = tmp_dir.join("flint");
        if !extracted.exists() {
            return Err("压缩包缺少 flint".to_string());
        }

        let staged = exe_dir.join(format!(".flint.new.{}", std::process::id()));
        fs::copy(&extracted, &staged).map_err(|_| "无写入权限".to_string())?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755));
        }

        fs::rename(&staged, &current_exe).map_err(|_| {
            let _ = fs::remove_file(&staged);
            "替换文件失败".to_string()
        })?;

        Ok(info.version.clone())
    })();

    let _ = fs::remove_dir_all(&tmp_dir);
    result
}

fn download_and_install_rpm(info: &ReleaseInfo, proxy_cfg: &ProxyConfig) -> Result<String, String> {
    let rpm_url = info
        .rpm_url
        .as_deref()
        .ok_or_else(|| "缺少 RPM 安装包".to_string())?;

    let tmp_dir = std::env::temp_dir().join(format!("flint-rpm-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).map_err(|_| "创建临时目录失败".to_string())?;

    let result = (|| -> Result<String, String> {
        let rpm_path = tmp_dir.join(ASSET_RPM);
        curl_download(rpm_url, &rpm_path, proxy_cfg)?;

        if let Some(sha_url) = &info.rpm_sha256_url {
            let sha_path = tmp_dir.join(ASSET_RPM_SHA256);
            curl_download(sha_url, &sha_path, proxy_cfg)?;
            verify_sha256(&tmp_dir, &sha_path)?;
        }

        let rpm_str = rpm_path.to_str().unwrap_or_default();
        let status = Command::new("pkexec")
            .args(["dnf", "install", "-y", rpm_str])
            .status()
            .or_else(|_| {
                Command::new("pkexec")
                    .args(["rpm", "-Uvh", rpm_str])
                    .status()
            })
            .map_err(|_| "需手动执行 sudo dnf install".to_string())?;

        if !status.success() {
            return Err("授权取消或安装失败".to_string());
        }
        Ok(info.version.clone())
    })();

    let _ = fs::remove_dir_all(&tmp_dir);
    result
}

fn curl_download(url: &str, dest: &Path, proxy_cfg: &ProxyConfig) -> Result<(), String> {
    let mut cmd = Command::new("curl");
    proxy_cfg.apply_to(&mut cmd);
    let status = cmd
        .args([
            "-fsSL",
            "--connect-timeout",
            "10",
            "--max-time",
            "120",
            "-o",
            dest.to_str().unwrap_or_default(),
            url,
        ])
        .status()
        .map_err(|_| "下载失败".to_string())?;

    if !status.success() {
        return Err(describe_curl_error(status.code()));
    }
    Ok(())
}

fn describe_curl_error(code: Option<i32>) -> String {
    match code {
        Some(5) => "无法解析代理".into(),
        Some(6) => "无法解析域名".into(),
        Some(7) => "连接失败（请检查代理）".into(),
        Some(22) => "GitHub 访问失败".into(),
        Some(28) => "连接超时".into(),
        Some(35 | 60) => "TLS 证书错误".into(),
        Some(56) => "代理连接中断".into(),
        _ => "无法连接 GitHub".into(),
    }
}

fn verify_sha256(dir: &Path, sha_file: &Path) -> Result<(), String> {
    let status = Command::new("sha256sum")
        .arg("-c")
        .arg(sha_file)
        .current_dir(dir)
        .output()
        .map_err(|_| "缺少 sha256sum".to_string())?;

    if !status.status.success() {
        return Err("SHA256 校验失败".to_string());
    }
    Ok(())
}

fn is_newer(remote: &str, local: &str) -> bool {
    parse_semver(remote) > parse_semver(local)
}

fn parse_semver(s: &str) -> (u64, u64, u64) {
    let clean = s
        .trim()
        .trim_start_matches('v')
        .split('-')
        .next()
        .unwrap_or("");
    let mut parts = clean.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// Returns the path to the current executable, stripping Linux's ` (deleted)` suffix
/// when the binary on disk has been atomically replaced (matching Winc's `current_program`).
pub fn current_program() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        if let Some(path) = exe.as_os_str().as_bytes().strip_suffix(b" (deleted)") {
            let path = Path::new(std::ffi::OsStr::from_bytes(path));
            if !exe.exists() && path.exists() {
                return Ok(path.to_path_buf());
            }
        }
    }
    Ok(exe)
}

/// Schedules a clean relaunch once the event loop exits (matching Winc's `relaunch.rs`).
pub fn request_relaunch(start_hidden: bool) {
    RELAUNCH_MODE.store(if start_hidden { 2 } else { 1 }, Ordering::Relaxed);
}

/// Spawns a detached waiter after `cpui::run` returns so the old process releases
/// `SingleInstance`, `Tray`, and X11 grabs completely before the new binary starts.
pub fn relaunch_after_exit() {
    let mode = RELAUNCH_MODE.swap(0, Ordering::Relaxed);
    if mode == 0 {
        return;
    }
    let start_hidden = mode == 2;
    if let Err(err) = spawn_relaunch_waiter(start_hidden) {
        eprintln!("[flint] 无法重启: {err}");
    }
}

#[cfg(unix)]
fn spawn_relaunch_waiter(start_hidden: bool) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;

    let program = current_program()?;
    let script = if start_hidden {
        r#"while kill -0 "$1" 2>/dev/null; do sleep 0.15; done; exec "$2" --hidden"#
    } else {
        r#"while kill -0 "$1" 2>/dev/null; do sleep 0.15; done; exec "$2""#
    };

    let mut cmd = Command::new("/bin/sh");
    crate::apps::restore_child_env(&mut cmd);
    cmd.args(["-c", script, "sh"])
        .arg(std::process::id().to_string())
        .arg(program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    Ok(())
}

#[cfg(not(unix))]
fn spawn_relaunch_waiter(start_hidden: bool) -> std::io::Result<()> {
    let program = current_program()?;
    let mut cmd = Command::new(program);
    if start_hidden {
        cmd.arg("--hidden");
    }
    cmd.spawn()?;
    Ok(())
}
