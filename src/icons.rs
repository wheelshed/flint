use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use cpui::{Bitmap, Waker};

const RENDER_SIZE: u32 = 56;
/// Reject pathological PNG icons (matching Switchblade `ICON_MAX_PNG_DIM = 4096u`).
const MAX_PNG_DIM: u32 = 4096;

pub struct IconLoader {
    tx: Sender<(String, Bitmap)>,
    rx: Receiver<(String, Bitmap)>,
    pub cache: HashMap<String, Bitmap>,
}

impl IconLoader {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            cache: HashMap::new(),
        }
    }

    pub fn load_for(&self, items: Vec<(String, String)>, waker: Waker) {
        if items.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let (roots, pixmaps) = icon_roots();
            let themes = detect_icon_themes(&roots);
            let search_dirs = collect_theme_search_dirs(&roots, &themes);
            let mut decoded: HashMap<String, Option<Bitmap>> = HashMap::new();
            let mut loaded_any = false;

            for (app_id, icon_name) in items {
                let bmp = decoded
                    .entry(icon_name.clone())
                    .or_insert_with(|| {
                        resolve_icon_path(&icon_name, &search_dirs, &roots, &pixmaps)
                            .and_then(|p| decode_icon(&p))
                    })
                    .clone();

                if let Some(bitmap) = bmp {
                    let _ = tx.send((app_id, bitmap));
                    loaded_any = true;
                }
            }

            if loaded_any {
                waker.wake();
            }
        });
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok((app_id, bitmap)) = self.rx.try_recv() {
            self.cache.insert(app_id, bitmap);
            changed = true;
        }
        changed
    }

    pub fn get(&self, app_id: &str) -> Option<&Bitmap> {
        self.cache.get(app_id)
    }
}

/// Icon search roots following Switchblade (`libs/gui2/linux/icon_linux.c`).
fn icon_roots() -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut roots = Vec::new();
    let mut pixmaps = Vec::new();

    let add_dir = |list: &mut Vec<PathBuf>, dir: PathBuf| {
        if dir.is_dir() && !list.contains(&dir) {
            list.push(dir);
        }
    };

    if let Some(data_dir) = dirs::data_local_dir() {
        add_dir(&mut roots, data_dir.join("icons"));
        add_dir(&mut pixmaps, data_dir.join("pixmaps"));
    }
    if let Some(home) = dirs::home_dir() {
        add_dir(&mut roots, home.join(".icons"));
        add_dir(
            &mut roots,
            home.join(".local/share/flatpak/exports/share/icons"),
        );
    }
    let xdg_dirs =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    for entry in xdg_dirs.split(':').filter(|s| !s.is_empty()) {
        let base = Path::new(entry);
        add_dir(&mut roots, base.join("icons"));
        add_dir(&mut pixmaps, base.join("pixmaps"));
    }
    add_dir(&mut roots, PathBuf::from("/usr/share/icons"));
    add_dir(
        &mut roots,
        PathBuf::from("/var/lib/flatpak/exports/share/icons"),
    );
    add_dir(&mut pixmaps, PathBuf::from("/usr/share/pixmaps"));
    (roots, pixmaps)
}

/// Discovers active and installed icon themes matching Switchblade (`icon_linux.c`):
/// GTK 4/3 `settings.ini`, KDE `kdeglobals`, GNOME `gsettings`, common defaults,
/// plus any installed theme directory containing `index.theme`.
fn detect_icon_themes(roots: &[PathBuf]) -> Vec<String> {
    let mut themes: Vec<String> = Vec::new();
    let mut push_theme = |name: &str| {
        let name = name.trim();
        if !name.is_empty()
            && themes.len() < 32
            && !themes.iter().any(|t| t.eq_ignore_ascii_case(name))
        {
            themes.push(name.to_string());
        }
    };

    #[cfg(target_os = "linux")]
    {
        if let Some(cfg_dir) = dirs::config_dir() {
            for rel in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
                if let Some(name) = read_gtk_icon_theme(&cfg_dir.join(rel)) {
                    push_theme(&name);
                }
            }
            if let Some(name) = read_kde_icon_theme(&cfg_dir.join("kdeglobals")) {
                push_theme(&name);
            }
        }
        if let Ok(out) = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "icon-theme"])
            .output()
            && out.status.success()
        {
            let name = String::from_utf8_lossy(&out.stdout)
                .trim()
                .trim_matches('\'')
                .trim_matches('"')
                .to_string();
            push_theme(&name);
        }
    }

    for fallback in [
        "Papirus-Dark",
        "Papirus",
        "Adwaita",
        "breeze-dark",
        "breeze",
        "Yaru",
        "gnome",
        "hicolor",
    ] {
        push_theme(fallback);
    }

    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if name_str.starts_with('.') || name_str == "default" {
                continue;
            }
            if entry.path().join("index.theme").is_file() {
                push_theme(name_str);
            }
        }
    }
    themes
}

#[cfg(target_os = "linux")]
fn read_gtk_icon_theme(path: &Path) -> Option<String> {
    let content = fs::read_to_string(path).ok()?;
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("gtk-icon-theme-name")
            && let Some((_, val)) = rest.split_once('=')
        {
            let val = val.trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn read_kde_icon_theme(path: &Path) -> Option<String> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_icons = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_icons = trimmed == "[Icons]";
        } else if in_icons && let Some(val) = trimmed.strip_prefix("Theme=") {
            let val = val.trim();
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

struct ThemeSearchDirs {
    png_dirs: Vec<PathBuf>,
    svg_dirs: Vec<PathBuf>,
}

/// Pre-resolves existing theme icon subdirectories once per batch so resolving 100+ app icons
/// does not repeat thousands of redundant `stat` syscalls on slow virtual filesystems.
fn collect_theme_search_dirs(roots: &[PathBuf], themes: &[String]) -> Vec<ThemeSearchDirs> {
    const PNG_SUBDIRS: [&str; 12] = [
        "48x48/apps",
        "64x64/apps",
        "128x128/apps",
        "32x32/apps",
        "256x256/apps",
        "48x48/categories",
        "48x48/devices",
        "48x48/places",
        "64x64/places",
        "apps/48",
        "apps/64",
        "apps/32",
    ];
    const SVG_SUBDIRS: [&str; 5] = [
        "scalable/apps",
        "scalable/categories",
        "scalable/devices",
        "scalable/places",
        "apps/scalable",
    ];

    let mut result = Vec::new();
    for theme in themes {
        let mut png_dirs = Vec::new();
        let mut svg_dirs = Vec::new();
        for root in roots {
            let theme_dir = root.join(theme);
            if !theme_dir.is_dir() {
                continue;
            }
            for sub in PNG_SUBDIRS {
                let d = theme_dir.join(sub);
                if d.is_dir() {
                    png_dirs.push(d);
                }
            }
            for sub in SVG_SUBDIRS {
                let d = theme_dir.join(sub);
                if d.is_dir() {
                    svg_dirs.push(d);
                }
            }
        }
        if !png_dirs.is_empty() || !svg_dirs.is_empty() {
            result.push(ThemeSearchDirs { png_dirs, svg_dirs });
        }
    }
    result
}

fn resolve_icon_path(
    icon_name: &str,
    search_dirs: &[ThemeSearchDirs],
    roots: &[PathBuf],
    pixmaps: &[PathBuf],
) -> Option<PathBuf> {
    let name = icon_name.trim();
    if name.is_empty() {
        return None;
    }

    let direct = Path::new(name);
    if direct.is_absolute() && direct.is_file() {
        return Some(direct.to_path_buf());
    }

    // Strip extension if the desktop entry included `.png` / `.svg`
    let stem = name
        .strip_suffix(".png")
        .or_else(|| name.strip_suffix(".svg"))
        .unwrap_or(name);

    let png_name = format!("{stem}.png");
    let svg_name = format!("{stem}.svg");

    for group in search_dirs {
        for dir in &group.png_dirs {
            let candidate = dir.join(&png_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        for dir in &group.svg_dirs {
            let candidate = dir.join(&svg_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    for dir in pixmaps.iter().chain(roots.iter()) {
        for file in [&png_name, &svg_name] {
            let candidate = dir.join(file);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

pub fn decode_icon(path: &Path) -> Option<Bitmap> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    let bytes = fs::read(path).ok()?;

    match ext.as_str() {
        "png" => decode_png_scaled(&bytes, RENDER_SIZE),
        "svg" => render_svg_to_bitmap(&bytes, RENDER_SIZE),
        _ => None,
    }
}

/// Decodes a PNG icon and downscales oversized sources (e.g. 256×256 / 512×512) to `max_size`
/// so resident icon cache memory stays bounded (~12 KB per icon max).
fn decode_png_scaled(bytes: &[u8], max_size: u32) -> Option<Bitmap> {
    let (w, h) = parse_png_dimensions(bytes)?;
    if w == 0 || h == 0 || w > MAX_PNG_DIM || h > MAX_PNG_DIM {
        return None;
    }

    if w <= max_size && h <= max_size {
        return Bitmap::from_png(bytes).ok();
    }

    let Ok(src) = resvg::tiny_skia::Pixmap::decode_png(bytes) else {
        return (w <= 512 && h <= 512)
            .then(|| Bitmap::from_png(bytes).ok())
            .flatten();
    };
    let scale = (max_size as f32 / w as f32).min(max_size as f32 / h as f32);
    let tw = ((w as f32 * scale).round() as u32).clamp(1, max_size);
    let th = ((h as f32 * scale).round() as u32).clamp(1, max_size);

    let mut dst = resvg::tiny_skia::Pixmap::new(tw, th)?;
    let paint = resvg::tiny_skia::PixmapPaint {
        opacity: 1.0,
        blend_mode: resvg::tiny_skia::BlendMode::Source,
        quality: resvg::tiny_skia::FilterQuality::Bilinear,
    };
    let transform =
        resvg::tiny_skia::Transform::from_scale(tw as f32 / w as f32, th as f32 / h as f32);
    dst.draw_pixmap(0, 0, src.as_ref(), &paint, transform, None);

    pixmap_to_bitmap(dst)
}

fn parse_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    // PNG signature (8) + IHDR length (4) + "IHDR" (4) + width (4) + height (4) = 24 bytes
    if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((w, h))
}

fn render_svg_to_bitmap(bytes: &[u8], size: u32) -> Option<Bitmap> {
    let opt = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_data(bytes, &opt, &resolvers).ok()?;
    let tree_size = tree.size();
    let w = tree_size.width();
    let h = tree_size.height();
    if w <= 0.0 || h <= 0.0 {
        return None;
    }

    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let scale = (size as f32 / w).min(size as f32 / h);
    let dx = (size as f32 - w * scale) * 0.5;
    let dy = (size as f32 - h * scale) * 0.5;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(dx, dy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    pixmap_to_bitmap(pixmap)
}

fn pixmap_to_bitmap(pixmap: resvg::tiny_skia::Pixmap) -> Option<Bitmap> {
    let w = pixmap.width();
    let h = pixmap.height();
    // Convert premultiplied RGBA from tiny-skia into straight RGBA for cpui::Bitmap.
    let mut rgba = pixmap.take();
    let (chunks, _) = rgba.as_chunks_mut::<4>();
    for px in chunks {
        let a = px[3];
        if a > 0 && a < 255 {
            let af = f32::from(a) / 255.0;
            px[0] = (f32::from(px[0]) / af).round().min(255.0) as u8;
            px[1] = (f32::from(px[1]) / af).round().min(255.0) as u8;
            px[2] = (f32::from(px[2]) / af).round().min(255.0) as u8;
        }
    }

    Bitmap::from_rgba(w, h, rgba)
}
