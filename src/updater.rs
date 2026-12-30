use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};

use cpui::Waker;
use serde::Deserialize;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/wheelshed/flint/releases/latest";
const ASSET_TARBALL: &str = "flint-linux-x86_64.tar.gz";
const ASSET_SHA256: &str = "flint-linux-x86_64.tar.gz.sha256";

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: String,
    pub tarball_url: String,
    pub sha256_url: Option<String>,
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
    pub state: UpdateState,
}

impl Updater {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            state: UpdateState::Idle,
        }
    }

    pub fn start_check(&mut self, waker: Waker) {
        if matches!(
            self.state,
            UpdateState::Checking | UpdateState::Downloading(_) | UpdateState::ReadyToRestart(_)
        ) {
            return;
        }
        self.state = UpdateState::Checking;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = fetch_latest_release();
            let _ = tx.send(UpdateMsg::Checked(res));
            waker.wake();
        });
    }

    pub fn start_download(&mut self, info: ReleaseInfo, waker: Waker) {
        if matches!(
            self.state,
            UpdateState::Downloading(_) | UpdateState::ReadyToRestart(_)
        ) {
            return;
        }
        let version = info.version.clone();
        self.state = UpdateState::Downloading(version);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = download_and_replace(&info);
            let _ = tx.send(UpdateMsg::Installed(res));
            waker.wake();
        });
    }

    /// Drains background messages. Returns `true` if a new release became available
    /// or finished installing.
    pub fn poll(&mut self, auto_download: bool, waker: &Waker) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.rx.try_recv() {
            changed = true;
            match msg {
                UpdateMsg::Checked(Ok(Some(info))) => {
                    if auto_download {
                        self.start_download(info, waker.clone());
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

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

fn fetch_latest_release() -> Result<Option<ReleaseInfo>, String> {
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "6",
            "--max-time",
            "15",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: flint",
            LATEST_RELEASE_API,
        ])
        .output()
        .map_err(|_| "未找到 curl".to_string())?;

    if !output.status.success() {
        return Err("无法连接 GitHub".to_string());
    }

    let release: GhRelease =
        serde_json::from_slice(&output.stdout).map_err(|_| "解析版本失败".to_string())?;
    let remote = release.tag_name.trim_start_matches('v').to_string();

    if !is_newer(&remote, CURRENT_VERSION) {
        return Ok(None);
    }

    let tarball_url = release
        .assets
        .iter()
        .find(|a| a.name == ASSET_TARBALL)
        .map(|a| a.browser_download_url.clone())
        .ok_or_else(|| "未找到 Linux 安装包".to_string())?;

    let sha256_url = release
        .assets
        .iter()
        .find(|a| a.name == ASSET_SHA256)
        .map(|a| a.browser_download_url.clone());

    Ok(Some(ReleaseInfo {
        version: remote,
        tarball_url,
        sha256_url,
    }))
}

fn download_and_replace(info: &ReleaseInfo) -> Result<String, String> {
    let current_exe =
        std::env::current_exe().map_err(|_| "无法定位当前程序路径".to_string())?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| "无效的程序目录".to_string())?;

    let tmp_dir = std::env::temp_dir().join(format!("flint-update-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).map_err(|_| "创建临时目录失败".to_string())?;

    let result = (|| -> Result<String, String> {
        let tar_path = tmp_dir.join(ASSET_TARBALL);
        curl_download(&info.tarball_url, &tar_path)?;

        if let Some(sha_url) = &info.sha256_url {
            let sha_path = tmp_dir.join(ASSET_SHA256);
            curl_download(sha_url, &sha_path)?;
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

        // Stage next to current_exe so rename is atomic on the same filesystem.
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

fn curl_download(url: &str, dest: &Path) -> Result<(), String> {
    let status = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "8",
            "--max-time",
            "120",
            "-o",
            dest.to_str().unwrap_or_default(),
            url,
        ])
        .status()
        .map_err(|_| "下载失败".to_string())?;

    if !status.success() {
        return Err("下载失败".to_string());
    }
    Ok(())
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
    let clean = s.trim().trim_start_matches('v').split('-').next().unwrap_or("");
    let mut parts = clean.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

pub fn spawn_restarted(start_hidden: bool) -> std::io::Result<()> {
    let exe: PathBuf = std::env::current_exe()?;
    let mut cmd = Command::new(exe);
    if start_hidden {
        cmd.arg("--hidden");
    }
    cmd.spawn()?;
    Ok(())
}
