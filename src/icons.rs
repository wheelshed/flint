use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use cpui::{Bitmap, Waker};

const RENDER_SIZE: u32 = 56;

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
            let themes = detect_icon_themes();
            let roots = icon_roots();
            let mut decoded: HashMap<String, Option<Bitmap>> = HashMap::new();
            let mut loaded_any = false;

            for (app_id, icon_name) in items {
                let bmp = decoded
                    .entry(icon_name.clone())
                    .or_insert_with(|| {
                        resolve_icon_path(&icon_name, &roots, &themes).and_then(|p| decode_icon(&p))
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

fn icon_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(data_dir) = dirs::data_local_dir() {
        roots.push(data_dir.join("icons"));
    }
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".icons"));
    }
    roots.push(PathBuf::from("/usr/local/share/icons"));
    roots.push(PathBuf::from("/usr/share/icons"));
    roots
}

fn detect_icon_themes() -> Vec<String> {
    let mut themes: Vec<String> = Vec::new();
    #[cfg(target_os = "linux")]
    {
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
            if !name.is_empty() {
                themes.push(name);
            }
        }
    }

    for fallback in ["hicolor", "Papirus", "Adwaita", "breeze", "gnome"] {
        if !themes.iter().any(|t| t.eq_ignore_ascii_case(fallback)) {
            themes.push(fallback.to_string());
        }
    }
    themes
}

fn resolve_icon_path(icon_name: &str, roots: &[PathBuf], themes: &[String]) -> Option<PathBuf> {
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

    let png_subdirs = [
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
    let svg_subdirs = [
        "scalable/apps",
        "scalable/categories",
        "scalable/devices",
        "scalable/places",
        "apps/scalable",
    ];

    for theme in themes {
        for root in roots {
            let theme_dir = root.join(theme);
            if !theme_dir.is_dir() {
                continue;
            }
            for sub in &png_subdirs {
                let candidate = theme_dir.join(sub).join(format!("{stem}.png"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
            for sub in &svg_subdirs {
                let candidate = theme_dir.join(sub).join(format!("{stem}.svg"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    for dir in ["/usr/share/pixmaps", "/usr/share/icons"] {
        for ext in ["png", "svg"] {
            let candidate = Path::new(dir).join(format!("{stem}.{ext}"));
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
        "png" => Bitmap::from_png(&bytes).ok(),
        "svg" => render_svg_to_bitmap(&bytes, RENDER_SIZE),
        _ => None,
    }
}

fn render_svg_to_bitmap(bytes: &[u8], size: u32) -> Option<Bitmap> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(bytes, &opt).ok()?;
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

    Bitmap::from_rgba(size, size, rgba)
}
