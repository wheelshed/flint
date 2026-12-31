use std::collections::HashMap;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

use cpui::{Bitmap, ClipboardImage, Waker};
use serde::{Deserialize, Serialize};

const MAX_ITEMS: usize = 200;
/// Cap decoded preview bitmaps held in memory while browsing Clipboard History.
const MAX_CACHED_BITMAPS: usize = 4;
/// Covers the preview pane at 2×; copying still reads the original PNG from disk.
const PREVIEW_EDGE: u32 = 768;
/// Bound secret-pattern scanning to the leading 64 KB (Switchblade `CLIP_SECRET_SCAN_MAX_BYTES`).
const SECRET_SCAN_MAX_BYTES: usize = 65_536;
#[cfg(target_os = "linux")]
const MAX_TEXT_BYTES: usize = 512 * 1024;
#[cfg(target_os = "linux")]
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipKind {
    Text,
    Link,
    Code,
    Image,
}

impl ClipKind {
    pub fn label(self) -> &'static str {
        match self {
            ClipKind::Text => "文本",
            ClipKind::Link => "链接",
            ClipKind::Code => "代码",
            ClipKind::Image => "图片",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipFilter {
    All,
    Pinned,
    Links,
    Code,
    Images,
}

impl ClipFilter {
    /// 5 filter chips matching Switchblade (`view_clipboard.blood`: All, Pinned, Links, Code, Images).
    pub const ALL: [ClipFilter; 5] = [
        ClipFilter::All,
        ClipFilter::Pinned,
        ClipFilter::Links,
        ClipFilter::Code,
        ClipFilter::Images,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ClipFilter::All => "全部",
            ClipFilter::Pinned => "已固定",
            ClipFilter::Links => "链接",
            ClipFilter::Code => "代码",
            ClipFilter::Images => "图片",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ClipFilter::All => ClipFilter::Pinned,
            ClipFilter::Pinned => ClipFilter::Links,
            ClipFilter::Links => ClipFilter::Code,
            ClipFilter::Code => ClipFilter::Images,
            ClipFilter::Images => ClipFilter::All,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            ClipFilter::All => ClipFilter::Images,
            ClipFilter::Pinned => ClipFilter::All,
            ClipFilter::Links => ClipFilter::Pinned,
            ClipFilter::Code => ClipFilter::Links,
            ClipFilter::Images => ClipFilter::Code,
        }
    }

    pub fn matches(self, item: &ClipItem) -> bool {
        match self {
            ClipFilter::All => true,
            ClipFilter::Pinned => item.pinned,
            ClipFilter::Links => item.kind == ClipKind::Link,
            ClipFilter::Code => item.kind == ClipKind::Code,
            ClipFilter::Images => item.kind == ClipKind::Image,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipItem {
    pub id: u64,
    pub kind: ClipKind,
    pub text: String,
    pub image_file: Option<String>,
    pub image_size: Option<(u32, u32)>,
    pub byte_len: usize,
    #[serde(default)]
    pub line_count: usize,
    #[serde(default)]
    pub char_count: usize,
    pub hash: u64,
    pub pinned: bool,
    pub copied_at: u64,
}

impl ClipItem {
    /// Single-line title shown in the left list column (bounded scan so huge clips stay O(1)).
    pub fn list_title(&self) -> String {
        if self.kind == ClipKind::Image {
            if let Some((w, h)) = self.image_size {
                return format!("图片 · {w}×{h}");
            }
            return "图片".to_string();
        }
        let scan_end = self.text.floor_char_boundary(self.text.len().min(1024));
        let collapsed: String = self.text[..scan_end]
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .take(3)
            .collect::<Vec<_>>()
            .join(" ");
        if collapsed.is_empty() {
            "(空白)".to_string()
        } else {
            truncate_chars(&collapsed, 72)
        }
    }

    /// Hostname extracted from a `ClipKind::Link` URL (Switchblade `view_clipboard.blood`).
    pub fn link_host(&self) -> Option<&str> {
        if self.kind != ClipKind::Link {
            return None;
        }
        let trimmed = self.text.trim();
        let after_scheme = trimmed.split_once("://")?.1;
        let authority = after_scheme.split(['/', '?', '#']).next()?;
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let host = if host_port.starts_with('[') {
            host_port.split_once(']')?.0.trim_start_matches('[')
        } else {
            host_port.split(':').next()?
        };
        let host = host.strip_prefix("www.").unwrap_or(host);
        (!host.is_empty()).then_some(host)
    }

    pub fn size_label(&self) -> String {
        if self.kind == ClipKind::Image {
            let kb = format_bytes(self.byte_len);
            if let Some((w, h)) = self.image_size {
                return format!("{w} × {h} · {kb}");
            }
            return kb;
        }
        let lines = if self.line_count > 0 {
            self.line_count
        } else {
            self.text.lines().count().max(1)
        };
        let chars = if self.char_count > 0 {
            self.char_count
        } else {
            self.text.chars().count()
        };
        if lines > 1 {
            format!("{lines} 行 · {chars} 字符")
        } else {
            format!("{chars} 字符")
        }
    }

    pub fn relative_time(&self) -> String {
        let now = now_secs();
        let diff = now.saturating_sub(self.copied_at);
        match diff {
            0..=45 => "刚刚".to_string(),
            46..=3_599 => format!("{} 分钟前", (diff / 60).max(1)),
            3_600..=86_399 => format!("{} 小时前", diff / 3_600),
            _ => format!("{} 天前", diff / 86_400),
        }
    }

    pub fn matches_query(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        if self.kind == ClipKind::Image {
            let title = self.list_title().to_lowercase();
            return title.contains(&q) || "image png tupian tp 图片".contains(&q);
        }
        let hay = self.text.to_lowercase();
        q.split_whitespace().all(|tok| hay.contains(tok))
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
enum ClipEvent {
    Text(String),
    Image(Vec<u8>),
}

pub struct ClipboardStore {
    dir: PathBuf,
    pub items: Vec<ClipItem>,
    next_id: u64,
    bitmaps: HashMap<u64, Bitmap>,
    last_self_hash: Option<u64>,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    tx: Sender<ClipEvent>,
    rx: Receiver<ClipEvent>,
    watcher_started: bool,
}

impl ClipboardStore {
    pub fn load() -> Self {
        let dir = clipboard_dir();
        let history_path = dir.join("history.json");
        let mut items: Vec<ClipItem> = fs::read_to_string(&history_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // Drop image entries whose PNG file is missing on disk.
        items.retain(|it| {
            if it.kind == ClipKind::Image {
                it.image_file
                    .as_ref()
                    .is_some_and(|f| dir.join(f).is_file())
            } else {
                !it.text.trim().is_empty()
            }
        });
        for it in &mut items {
            if it.kind != ClipKind::Image && (it.line_count == 0 || it.char_count == 0) {
                it.line_count = it.text.lines().count().max(1);
                it.char_count = it.text.chars().count();
            }
        }
        sort_items(&mut items);
        let next_id = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        let (tx, rx) = mpsc::channel();
        Self {
            dir,
            items,
            next_id,
            bitmaps: HashMap::new(),
            last_self_hash: None,
            tx,
            rx,
            watcher_started: false,
        }
    }

    #[cfg(test)]
    pub fn from_items_for_test(mut items: Vec<ClipItem>) -> Self {
        sort_items(&mut items);
        let next_id = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        let (tx, rx) = mpsc::channel();
        Self {
            dir: std::env::temp_dir().join(format!(
                "flint-clip-test-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            )),
            items,
            next_id,
            bitmaps: HashMap::new(),
            last_self_hash: None,
            tx,
            rx,
            watcher_started: true,
        }
    }

    pub fn start_watcher(&mut self, waker: Waker) {
        if self.watcher_started {
            return;
        }
        self.watcher_started = true;
        #[cfg(target_os = "linux")]
        {
            let tx = self.tx.clone();
            std::thread::Builder::new()
                .name("flint-clipboard".into())
                .spawn(move || linux_watcher::run(tx, waker))
                .ok();
        }
        #[cfg(not(target_os = "linux"))]
        let _ = waker;
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                ClipEvent::Text(text) => changed |= self.record_text(text),
                ClipEvent::Image(png) => changed |= self.record_image(png),
            }
        }
        if changed {
            self.save();
        }
        changed
    }

    pub fn record_text(&mut self, text: String) -> bool {
        if text.trim().is_empty() || looks_like_secret(&text) {
            return false;
        }
        let hash = fnv1a_64(text.as_bytes());
        if self.last_self_hash == Some(hash) {
            self.last_self_hash = None;
            return false;
        }
        let now = now_secs();
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|it| it.kind != ClipKind::Image && it.hash == hash && it.text == text)
        {
            existing.copied_at = now;
            sort_items(&mut self.items);
            return true;
        }

        let kind = classify_text(&text);
        let byte_len = text.len();
        let line_count = text.lines().count().max(1);
        let char_count = text.chars().count();
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(ClipItem {
            id,
            kind,
            text,
            image_file: None,
            image_size: None,
            byte_len,
            line_count,
            char_count,
            hash,
            pinned: false,
            copied_at: now,
        });
        sort_items(&mut self.items);
        self.evict_excess();
        true
    }

    pub fn record_image(&mut self, png: Vec<u8>) -> bool {
        if png.is_empty() {
            return false;
        }
        let hash = fnv1a_64(&png);
        if self.last_self_hash == Some(hash) {
            self.last_self_hash = None;
            return false;
        }
        let now = now_secs();
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|it| it.kind == ClipKind::Image && it.hash == hash)
        {
            existing.copied_at = now;
            sort_items(&mut self.items);
            return true;
        }

        // Parse PNG header for dimensions without decoding full RGBA into resident RAM.
        let Some(size) = parse_png_size(&png) else {
            return false;
        };
        let id = self.next_id;
        self.next_id += 1;
        let filename = format!("{id}.png");
        if ensure_private_dir(&self.dir).is_err() {
            return false;
        }
        if private_file(&self.dir.join(&filename))
            .and_then(|mut file| file.write_all(&png))
            .is_err()
        {
            return false;
        }
        self.items.push(ClipItem {
            id,
            kind: ClipKind::Image,
            text: String::new(),
            image_file: Some(filename),
            image_size: Some(size),
            byte_len: png.len(),
            line_count: 0,
            char_count: 0,
            hash,
            pinned: false,
            copied_at: now,
        });
        sort_items(&mut self.items);
        self.evict_excess();
        true
    }

    pub fn toggle_pin(&mut self, id: u64) -> bool {
        let Some(item) = self.items.iter_mut().find(|it| it.id == id) else {
            return false;
        };
        item.pinned = !item.pinned;
        sort_items(&mut self.items);
        self.save();
        true
    }

    pub fn delete(&mut self, id: u64) -> bool {
        let Some(pos) = self.items.iter().position(|it| it.id == id) else {
            return false;
        };
        let removed = self.items.remove(pos);
        self.bitmaps.remove(&removed.id);
        if let Some(file) = removed.image_file {
            let _ = fs::remove_file(self.dir.join(file));
        }
        self.save();
        true
    }

    pub fn mark_copied(&mut self, id: u64) {
        if let Some(item) = self.items.iter_mut().find(|it| it.id == id) {
            self.last_self_hash = Some(item.hash);
            item.copied_at = now_secs();
            sort_items(&mut self.items);
            self.save();
        }
    }

    pub fn load_image_for_copy(&self, item: &ClipItem) -> Option<ClipboardImage> {
        let file = item.image_file.as_ref()?;
        let bytes = fs::read(self.dir.join(file)).ok()?;
        ClipboardImage::from_png(bytes)
    }

    pub fn bitmap_for(&mut self, idx: usize) -> Option<Bitmap> {
        let item = self.items.get(idx)?;
        if item.kind != ClipKind::Image {
            return None;
        }
        let id = item.id;
        if !self.bitmaps.contains_key(&id) {
            if self.bitmaps.len() >= MAX_CACHED_BITMAPS {
                self.bitmaps.clear();
            }
            let file = item.image_file.as_ref()?;
            let bytes = fs::read(self.dir.join(file)).ok()?;
            // Scale large screenshots down to preview resolution before caching in RAM.
            let (w, h, pixels) = cpui_render::png::decode(&bytes, 64 * 1024 * 1024).ok()?;
            let edge = w.max(h);
            let bmp = if edge > PREVIEW_EDGE {
                let scaled = |side: u32| ((side * PREVIEW_EDGE + edge / 2) / edge).max(1);
                let size = (scaled(w), scaled(h));
                let rgba = cpui_render::scale_rgba(&pixels, w, (0, 0, w, h), size);
                Bitmap::from_rgba(size.0, size.1, rgba)?
            } else {
                Bitmap::from_rgba(w, h, pixels)?
            };
            self.bitmaps.insert(id, bmp);
        }
        self.bitmaps.get(&id).cloned()
    }

    /// Drops decoded preview bitmaps when leaving Clipboard History or hiding the window
    /// so background resident memory stays flat.
    pub fn release_cached_bitmaps(&mut self) {
        self.bitmaps.clear();
    }

    fn evict_excess(&mut self) {
        while self.items.len() > MAX_ITEMS {
            // Remove oldest unpinned entry from the tail.
            if let Some(pos) = self.items.iter().rposition(|it| !it.pinned) {
                let removed = self.items.remove(pos);
                self.bitmaps.remove(&removed.id);
                if let Some(file) = removed.image_file {
                    let _ = fs::remove_file(self.dir.join(file));
                }
            } else {
                break;
            }
        }
    }

    fn save(&self) {
        if ensure_private_dir(&self.dir).is_err() {
            return;
        }
        let path = self.dir.join("history.json");
        let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
        let Ok(file) = private_file(&tmp) else {
            return;
        };
        let mut writer = BufWriter::new(file);
        if serde_json::to_writer(&mut writer, &self.items).is_err()
            || writer.flush().is_err()
            || fs::rename(&tmp, &path).is_err()
        {
            let _ = fs::remove_file(&tmp);
        }
    }
}

fn ensure_private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn private_file(path: &std::path::Path) -> std::io::Result<fs::File> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(file)
}

fn parse_png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if w == 0 || h == 0 || w > 16_384 || h > 16_384 {
        return None;
    }
    Some((w, h))
}

/// High-confidence secret detector modeled after Switchblade (`src/clipboard/clip_secrets.blood`).
/// Skips PEM private keys and common high-entropy API tokens so secrets never hit plaintext history.
pub fn looks_like_secret(text: &str) -> bool {
    let scan_end = text.floor_char_boundary(text.len().min(SECRET_SCAN_MAX_BYTES));
    let slice = &text[..scan_end];

    if slice.contains("-----BEGIN ") && slice.contains(" PRIVATE KEY-----") {
        return true;
    }

    for token in slice.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')) {
        if token.len() < 20 {
            continue;
        }
        if let Some(rest) = token
            .strip_prefix("ghp_")
            .or_else(|| token.strip_prefix("gho_"))
            .or_else(|| token.strip_prefix("ghu_"))
            .or_else(|| token.strip_prefix("ghs_"))
            && rest.len() >= 30
            && has_varied_chars(rest)
        {
            return true;
        }
        if let Some(rest) = token.strip_prefix("github_pat_")
            && rest.len() >= 40
            && has_varied_chars(rest)
        {
            return true;
        }
        if let Some(rest) = token
            .strip_prefix("sk-proj-")
            .or_else(|| token.strip_prefix("sk-ant-"))
            && rest.len() >= 24
            && has_varied_chars(rest)
        {
            return true;
        }
        if token.len() == 20
            && token.starts_with("AKIA")
            && token[4..]
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            && has_varied_chars(&token[4..])
        {
            return true;
        }
    }

    false
}

fn has_varied_chars(s: &str) -> bool {
    let mut seen = [false; 128];
    let mut distinct = 0usize;
    for b in s.bytes() {
        let idx = usize::from(b);
        if idx < 128 && !seen[idx] {
            seen[idx] = true;
            distinct += 1;
            if distinct >= 6 {
                return true;
            }
        }
    }
    false
}

pub fn classify_text(text: &str) -> ClipKind {
    let trimmed = text.trim();
    if !trimmed.contains(char::is_whitespace)
        && (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
    {
        return ClipKind::Link;
    }
    let code_markers = [
        "fn ", "pub ", "let ", "const ", "import ", "def ", "class ", "struct ", "SELECT ", "git ",
        "curl ", "docker ", "#!/", "=>", "::", "->",
    ];
    let has_braces = trimmed.contains('{') && trimmed.contains('}');
    let has_marker = code_markers.iter().any(|m| trimmed.contains(m));
    if has_braces || has_marker {
        return ClipKind::Code;
    }
    ClipKind::Text
}

fn sort_items(items: &mut [ClipItem]) {
    items.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.copied_at.cmp(&a.copied_at))
            .then_with(|| b.id.cmp(&a.id))
    });
}

fn clipboard_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("flint")
        .join("clipboard")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(c);
    }
    out
}

fn format_bytes(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", (bytes + 512) / 1024)
    } else {
        format!("{bytes} B")
    }
}

/// Event-driven X11 `CLIPBOARD` watcher using `XFixes` (`SET_SELECTION_OWNER`),
/// with ICCCM `owner + TIMESTAMP` polling fallback (Switchblade `os_linux_clip_watch.h`),
/// `INCR` chunked transfer (matching `cpui/src/platform/linux.rs`), and
/// `x-kde-passwordManagerHint` privacy filtering (Switchblade `clip_secrets.blood`).
#[cfg(target_os = "linux")]
mod linux_watcher {
    use std::sync::mpsc::Sender;
    use std::time::{Duration, Instant};

    use cpui::Waker;
    use x11rb::CURRENT_TIME;
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
    use x11rb::protocol::xproto::{
        Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, Property, Window,
        WindowClass,
    };
    use x11rb::rust_connection::RustConnection;

    use super::{ClipEvent, MAX_IMAGE_BYTES, MAX_TEXT_BYTES};

    struct Atoms {
        clipboard: Atom,
        targets: Atom,
        utf8_string: Atom,
        text_plain_utf8: Atom,
        string: Atom,
        image_png: Atom,
        incr: Atom,
        property: Atom,
        timestamp: Atom,
        kde_secret: Atom,
        concealed_secret: Atom,
        ns_concealed: Atom,
        ns_transient: Atom,
    }

    impl Atoms {
        fn intern(conn: &RustConnection) -> Option<Self> {
            let get = |name: &[u8]| -> Option<Atom> {
                conn.intern_atom(false, name)
                    .ok()?
                    .reply()
                    .ok()
                    .map(|r| r.atom)
            };
            Some(Self {
                clipboard: get(b"CLIPBOARD")?,
                targets: get(b"TARGETS")?,
                utf8_string: get(b"UTF8_STRING")?,
                text_plain_utf8: get(b"text/plain;charset=utf-8")?,
                string: AtomEnum::STRING.into(),
                image_png: get(b"image/png")?,
                incr: get(b"INCR")?,
                property: get(b"FLINT_CLIP_DATA")?,
                timestamp: get(b"TIMESTAMP")?,
                kde_secret: get(b"x-kde-passwordManagerHint")?,
                concealed_secret: get(b"application/x-nspasteboard-concealed")?,
                ns_concealed: get(b"org.nspasteboard.ConcealedType")?,
                ns_transient: get(b"org.nspasteboard.TransientType")?,
            })
        }
    }

    pub fn run(tx: Sender<ClipEvent>, waker: Waker) {
        let Ok((conn, screen_num)) = RustConnection::connect(None) else {
            return;
        };
        let Some(screen) = conn.setup().roots.get(screen_num) else {
            return;
        };
        let Some(atoms) = Atoms::intern(&conn) else {
            return;
        };
        let Ok(win) = conn.generate_id() else {
            return;
        };
        let aux = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        if conn
            .create_window(
                0,
                win,
                screen.root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_ONLY,
                0,
                &aux,
            )
            .is_err()
        {
            return;
        }
        let _ = conn.flush();

        // Try XFixes event-driven mode first (0% idle CPU).
        let use_xfixes = conn
            .xfixes_query_version(5, 0)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some()
            && conn
                .xfixes_select_selection_input(
                    win,
                    atoms.clipboard,
                    SelectionEventMask::SET_SELECTION_OWNER,
                )
                .is_ok()
            && conn.flush().is_ok();

        if use_xfixes {
            while let Ok(ev) = conn.wait_for_event() {
                if let Event::XfixesSelectionNotify(notify) = ev
                    && notify.selection == atoms.clipboard
                    && notify.owner != x11rb::NONE
                    && notify.owner != win
                {
                    let mut retry = true;
                    while retry {
                        retry = false;
                        if let Some(item) = capture_clipboard(&conn, win, &atoms, &mut retry) {
                            if tx.send(item).is_err() {
                                return;
                            }
                            waker.wake();
                        }
                    }
                }
            }
        } else {
            // Fallback: ICCCM owner + TIMESTAMP check every 700ms.
            let mut last_owner: Window = 0;
            let mut last_ts: u32 = 0;
            loop {
                std::thread::sleep(Duration::from_millis(700));
                let owner = conn
                    .get_selection_owner(atoms.clipboard)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .map(|r| r.owner)
                    .unwrap_or(0);
                if owner == 0 || owner == win {
                    continue;
                }
                let ts = query_timestamp(&conn, win, &atoms).unwrap_or(0);
                if owner != last_owner || (ts != 0 && ts != last_ts) {
                    last_owner = owner;
                    if ts != 0 {
                        last_ts = ts;
                    }
                    let mut unused_retry = false;
                    if let Some(item) = capture_clipboard(&conn, win, &atoms, &mut unused_retry) {
                        if tx.send(item).is_err() {
                            return;
                        }
                        waker.wake();
                    }
                }
            }
        }
    }

    fn query_timestamp(conn: &RustConnection, win: Window, atoms: &Atoms) -> Option<u32> {
        let mut ignored = false;
        let bytes = request_selection(conn, win, atoms, atoms.timestamp, 16, &mut ignored)?;
        if bytes.len() >= 4 {
            Some(u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        } else {
            None
        }
    }

    fn capture_clipboard(
        conn: &RustConnection,
        win: Window,
        atoms: &Atoms,
        owner_changed: &mut bool,
    ) -> Option<ClipEvent> {
        let targets_raw =
            request_selection(conn, win, atoms, atoms.targets, 64 * 1024, owner_changed)?;
        let targets: Vec<Atom> = targets_raw
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_ne_bytes)
            .collect();

        // Skip password manager secrets (KeePassXC / Bitwarden / KDE / NSPasteboard conventions).
        if targets.contains(&atoms.kde_secret)
            || targets.contains(&atoms.concealed_secret)
            || targets.contains(&atoms.ns_concealed)
            || targets.contains(&atoms.ns_transient)
        {
            return None;
        }

        if targets.contains(&atoms.image_png)
            && let Some(png) = request_selection(
                conn,
                win,
                atoms,
                atoms.image_png,
                MAX_IMAGE_BYTES,
                owner_changed,
            )
            && png.starts_with(b"\x89PNG")
        {
            return Some(ClipEvent::Image(png));
        }

        let text_target = if targets.contains(&atoms.utf8_string) {
            Some(atoms.utf8_string)
        } else if targets.contains(&atoms.text_plain_utf8) {
            Some(atoms.text_plain_utf8)
        } else if targets.contains(&atoms.string) {
            Some(atoms.string)
        } else {
            None
        }?;

        let raw = request_selection(conn, win, atoms, text_target, MAX_TEXT_BYTES, owner_changed)?;
        let text = String::from_utf8(raw).ok()?;
        if text.trim().is_empty() {
            return None;
        }
        Some(ClipEvent::Text(text))
    }

    fn request_selection(
        conn: &RustConnection,
        win: Window,
        atoms: &Atoms,
        target: Atom,
        max_bytes: usize,
        owner_changed: &mut bool,
    ) -> Option<Vec<u8>> {
        let _ = conn.delete_property(win, atoms.property);
        conn.convert_selection(win, atoms.clipboard, target, atoms.property, CURRENT_TIME)
            .ok()?;
        conn.flush().ok()?;

        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            if Instant::now() >= deadline {
                return None;
            }
            match conn.poll_for_event().ok()? {
                Some(Event::SelectionNotify(ev))
                    if ev.selection == atoms.clipboard && ev.target == target =>
                {
                    if ev.property == x11rb::NONE {
                        return None;
                    }
                    break;
                }
                Some(Event::XfixesSelectionNotify(notify))
                    if notify.selection == atoms.clipboard
                        && notify.owner != x11rb::NONE
                        && notify.owner != win =>
                {
                    *owner_changed = true;
                }
                Some(_) => continue,
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }

        let reply = conn
            .get_property(
                true,
                win,
                atoms.property,
                AtomEnum::ANY,
                0,
                (max_bytes / 4) as u32,
            )
            .ok()?
            .reply()
            .ok()?;

        if reply.type_ == atoms.incr {
            let mut buf = Vec::new();
            let mut chunk_deadline = Instant::now() + Duration::from_millis(800);
            loop {
                if Instant::now() >= chunk_deadline {
                    return None;
                }
                match conn.poll_for_event().ok()? {
                    Some(Event::PropertyNotify(ev))
                        if ev.window == win
                            && ev.atom == atoms.property
                            && ev.state == Property::NEW_VALUE =>
                    {
                        let part = conn
                            .get_property(
                                true,
                                win,
                                atoms.property,
                                AtomEnum::ANY,
                                0,
                                (max_bytes / 4) as u32,
                            )
                            .ok()?
                            .reply()
                            .ok()?;
                        if part.bytes_after > 0 {
                            return None;
                        }
                        if part.value.is_empty() {
                            return Some(buf);
                        }
                        if buf.len() + part.value.len() > max_bytes {
                            return None;
                        }
                        buf.extend_from_slice(&part.value);
                        chunk_deadline = Instant::now() + Duration::from_millis(800);
                    }
                    Some(Event::XfixesSelectionNotify(notify))
                        if notify.selection == atoms.clipboard
                            && notify.owner != x11rb::NONE
                            && notify.owner != win =>
                    {
                        *owner_changed = true;
                    }
                    Some(_) => continue,
                    None => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        }

        if reply.bytes_after > 0 || reply.value.len() > max_bytes {
            return None;
        }
        Some(reply.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_links_code_and_plain_text() {
        assert_eq!(
            classify_text("https://github.com/wheelshed/flint"),
            ClipKind::Link
        );
        assert_eq!(
            classify_text("fn main() { println!(\"hi\"); }"),
            ClipKind::Code
        );
        assert_eq!(classify_text("git log --oneline -n 20"), ClipKind::Code);
        assert_eq!(classify_text("今天下午三点开会"), ClipKind::Text);

        let mut store = ClipboardStore::from_items_for_test(Vec::new());
        store.record_text("https://www.github.com:443/wheelshed/flint?tab=readme".into());
        assert_eq!(store.items[0].link_host(), Some("github.com"));
        assert_eq!(ClipFilter::All.prev(), ClipFilter::Images);
        assert_eq!(ClipFilter::Images.next(), ClipFilter::All);
    }

    #[test]
    fn deduplicates_and_preserves_pin_order() {
        let mut store = ClipboardStore::from_items_for_test(Vec::new());
        assert!(store.record_text("first note".into()));
        assert!(store.record_text("https://example.com".into()));
        let first_id = store
            .items
            .iter()
            .find(|i| i.text == "first note")
            .unwrap()
            .id;
        assert!(store.toggle_pin(first_id));
        assert_eq!(store.items[0].text, "first note");
        assert!(store.items[0].pinned);

        // Re-copying an existing item deduplicates instead of creating a second row.
        assert!(store.record_text("first note".into()));
        assert_eq!(store.items.len(), 2);
        assert!(store.items[0].pinned);
    }

    #[test]
    fn batched_history_keeps_original_png_and_bounds_preview() {
        let mut store = ClipboardStore::from_items_for_test(Vec::new());
        let image = resvg::tiny_skia::Pixmap::new(1920, 1080)
            .unwrap()
            .encode_png()
            .unwrap();
        store.tx.send(ClipEvent::Text("demo".into())).unwrap();
        store.tx.send(ClipEvent::Image(image.clone())).unwrap();
        assert!(store.poll());
        let saved: Vec<ClipItem> =
            serde_json::from_slice(&fs::read(store.dir.join("history.json")).unwrap()).unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].image_size, Some((1920, 1080)));
        assert_eq!(saved[1].text, "demo");
        assert_eq!(store.bitmap_for(0).unwrap().size(), (768, 432));
        assert_eq!(
            store.load_image_for_copy(&saved[0]).unwrap().into_png(),
            image
        );
        store.release_cached_bitmaps();
        assert!(store.bitmaps.is_empty());
        assert!(store.delete(saved[0].id));
        assert!(
            !store
                .dir
                .join(saved[0].image_file.as_ref().unwrap())
                .exists()
        );
    }

    #[test]
    fn skips_high_confidence_secrets_without_false_positives() {
        assert!(looks_like_secret(
            "-----BEGIN OPENSSH PRIVATE KEY-----\nabcdef\n-----END OPENSSH PRIVATE KEY-----"
        ));
        assert!(looks_like_secret(
            "ghp_a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8"
        ));
        assert!(looks_like_secret("AKIAIOSFODNN7EXAMPLE"));
        assert!(!looks_like_secret("AKIA0000000000000000"));
        assert!(!looks_like_secret("fn main() { println!(\"hello\"); }"));
        assert!(!looks_like_secret("https://github.com/wheelshed/flint"));
    }
}
