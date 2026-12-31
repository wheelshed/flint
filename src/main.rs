mod apps;
mod clipboard;
mod config;
mod history;
mod icons;
mod install;
mod proxy;
mod updater;
mod x11_windows;

use std::collections::HashMap;

use cpui::{
    App, AppControl, Bitmap, Color, CursorIcon, FontSet, FontSpec, Gradient, IconName, Key,
    KeyCode, Options, Scrollbar, Shortcut, Style, Theme, Ui, Window,
};
use cpui_desktop::{
    Acquired, Event, GlobalShortcuts, SingleInstance, Tray, TrayEvent, TrayItem, TrayMenu,
};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use apps::{AppEntry, load_apps};
use clipboard::{ClipFilter, ClipKind, ClipboardStore};
use config::{AppConfig, ThemeMode, UpdateMode};
use history::History;
use install::{APP_ID, InstallKind};
use updater::{CURRENT_VERSION, DownloadStage, UpdateState, Updater};

const ICON_PNG: &[u8] = include_bytes!("../assets/flint-64.png");
const BUILTIN_CLIPBOARD_ID: &str = "flint:clipboard";

/// Panel geometry aligned with Switchblade (`design.blood`: 750×460, 56/44 bars, 12/7/19 spine)
/// and Tinycast (`Theme.swift`: 750×475, 56 header, 0.18 top margin).
const PANEL_W: f32 = 750.0;
const PANEL_H: f32 = 460.0;
const HEADER_H: f32 = 54.0;
const FOOTER_H: f32 = 44.0;
const INSET_OUTER: f32 = 12.0;
const PAD_INNER: f32 = 7.0;
const SPINE_X: f32 = INSET_OUTER + PAD_INNER; // 19px optical spine
/// Exact Switchblade concentric row geometry: 36px pill around 22px icon -> 7px equidistant pad
/// and 5px icon radius + 7px pad = 12px pill radius.
const ROW_SLOT_H: f32 = 39.0;
const ROW_PILL_H: f32 = 36.0;
const ROW_ICON_SIZE: f32 = 22.0;
const CLIP_ROW_SLOT_H: f32 = 38.0;
const CLIP_ROW_PILL_H: f32 = 36.0;
const CLIP_ICON_SIZE: f32 = 22.0;
/// Switchblade `view_clipboard.blood`: fixed preview card height so metadata keeps breathing room above footer.
const CLIP_PREVIEW_H: f32 = 216.0;
/// 4-step integer typography scale tuned for 1× Linux CJK legibility (matching CPUI's 14px Linux body)
/// plus 16px search bar; 11px is reserved strictly for ASCII keycaps.
const TYPE_HEADER: f32 = 16.0;
const TYPE_TITLE: f32 = 15.0;
const TYPE_ROW: f32 = 14.0;
const TYPE_META: f32 = 12.0;
const TYPE_MICRO: f32 = 11.0;
/// Switchblade `design.blood`: left split list column width in Clipboard History.
const CLIP_SPLIT_X: f32 = 330.0;
/// Soft scroll feather masks (prevents hard-clipped half glyphs at the bottom edge).
const SCROLL_FADE_TOP: f32 = 18.0;
const SCROLL_FADE_BOT: f32 = 22.0;
/// Tinycast `HoverArming.swift`: deliberate pointer movement threshold in logical pixels.
const HOVER_ARM_SLOP: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Search,
    Clipboard,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MatchOrigin {
    Name,
    Cmd,
    Sub,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum HotkeyStatus {
    Active,
    Taken,
    Unavailable,
}

/// Winc eye-care design tokens («Winc 夜航» dark / «Winc 晴昼» light), sourced from `DEEIX-AI/Winc`.
#[derive(Clone, Copy)]
struct Palette {
    bg: Color,
    surface: Color,
    settings_card: Color,
    row_hover: Color,
    row_selected: Color,
    pill_hover: Color,
    chip_active: Color,
    chip_active_border: Color,
    clip_badge_bg: Color,
    clip_badge_sel_bg: Color,
    clip_badge_fg: Color,
    kbd_bg: Color,
    border: Color,
    divider: Color,
    text: Color,
    text_muted: Color,
    text_dim: Color,
    accent: Color,
    success: Color,
    danger: Color,
    syn_kw: Color,
    syn_type: Color,
    syn_str: Color,
    syn_num: Color,
    syn_comment: Color,
    badge_tones: [(Color, Color); 6],
}

impl Palette {
    /// «Winc 夜航» high-clarity dark calibration — keeps Winc's cool slate-blue identity and
    /// OKLCH syntax hues while deepening surface anchors and raising text contrast for 1× LCDs.
    const DARK: Palette = Palette {
        bg: Color::hex(0x12151a),
        surface: Color::hex(0x0d1015),
        settings_card: Color::hex(0x1a1e26),
        row_hover: Color::hex(0x1f242d),
        row_selected: Color::hex(0x213a61),
        pill_hover: Color::hex(0x222731),
        chip_active: Color::hex(0x1e3354),
        chip_active_border: Color::hex(0x3a5f99),
        clip_badge_bg: Color::hex(0x212630),
        clip_badge_sel_bg: Color::hex(0x2d4b7a),
        clip_badge_fg: Color::hex(0xedf1f7),
        kbd_bg: Color::hex(0x1f242d),
        border: Color::hex(0x2c323e),
        divider: Color::hex(0x272d38),
        text: Color::hex(0xf1f4f9),
        text_muted: Color::hex(0xb2bac8),
        text_dim: Color::hex(0x8891a2),
        accent: Color::hex(0x7eb6ff),
        success: Color::hex(0x63d1ad),
        danger: Color::hex(0xf58a8a),
        syn_kw: Color::hex(0xe59d65),
        syn_type: Color::hex(0x74e3df),
        syn_str: Color::hex(0x82c499),
        syn_num: Color::hex(0xd09bd2),
        syn_comment: Color::hex(0x949eae),
        badge_tones: [
            (Color::hex(0x86c5ee), Color::hex(0x14171d)),
            (Color::hex(0x9ad3a2), Color::hex(0x14171d)),
            (Color::hex(0xc4a8f2), Color::hex(0x14171d)),
            (Color::hex(0xf5b07e), Color::hex(0x14171d)),
            (Color::hex(0xf2949f), Color::hex(0x14171d)),
            (Color::hex(0x7dd3cb), Color::hex(0x14171d)),
        ],
    };

    /// «Winc 晴昼» — cool mist-white light ground (#FBFBFC) with sky-blue selection (#DAE3F5)
    /// and high-contrast ink syntax colors.
    const LIGHT: Palette = Palette {
        bg: Color::hex(0xfbfbfc),
        surface: Color::hex(0xf5f6f8),
        settings_card: Color::hex(0xf5f6f8),
        row_hover: Color::hex(0xf0f1f4),
        row_selected: Color::hex(0xdae3f5),
        pill_hover: Color::hex(0xedeef2),
        chip_active: Color::hex(0xe5edfa),
        chip_active_border: Color::hex(0xb8ccef),
        clip_badge_bg: Color::hex(0xeceef2),
        clip_badge_sel_bg: Color::hex(0xc7d7f0),
        clip_badge_fg: Color::hex(0x5c6370),
        kbd_bg: Color::hex(0xeeeff3),
        border: Color::hex(0xe4e6eb),
        divider: Color::hex(0xebedf1),
        text: Color::hex(0x24272e),
        text_muted: Color::hex(0x5c6370),
        text_dim: Color::hex(0x9aa0ab),
        accent: Color::hex(0x2b66d2),
        success: Color::hex(0x16805f),
        danger: Color::hex(0xc2373a),
        syn_kw: Color::hex(0xa43e3a),
        syn_type: Color::hex(0x156686),
        syn_str: Color::hex(0x1d691a),
        syn_num: Color::hex(0x58309d),
        syn_comment: Color::hex(0x6b717d),
        badge_tones: [
            (Color::hex(0x2e86c7), Color::hex(0xffffff)),
            (Color::hex(0x3e9c58), Color::hex(0xffffff)),
            (Color::hex(0x8454d4), Color::hex(0xffffff)),
            (Color::hex(0xde7333), Color::hex(0xffffff)),
            (Color::hex(0xd9475d), Color::hex(0xffffff)),
            (Color::hex(0x1f948c), Color::hex(0xffffff)),
        ],
    };

    fn for_dark(dark: bool) -> &'static Palette {
        if dark { &Self::DARK } else { &Self::LIGHT }
    }

    fn badge_colors(&self, key: &str) -> (Color, Color) {
        let hash = key.bytes().fold(0usize, |acc, b| {
            acc.wrapping_mul(31).wrapping_add(b as usize)
        });
        self.badge_tones[hash % self.badge_tones.len()]
    }
}

struct Launcher {
    instance: Option<SingleInstance>,
    shortcuts: Option<GlobalShortcuts>,
    wakers_bound: bool,
    tray: Option<Tray>,
    tray_tried: bool,
    registered_hotkey: Option<Shortcut>,
    hotkey_status: HotkeyStatus,
    config: AppConfig,
    autostart: bool,
    hotkey_draft: String,
    hotkey_error: Option<String>,
    proxy_draft: String,
    proxy_summary: Option<String>,
    updater: Updater,
    checked_on_boot: bool,
    pending_restart: Option<bool>,
    view: View,
    apps: Vec<AppEntry>,
    icons: icons::IconLoader,
    icons_requested: bool,
    running_xids: HashMap<String, u32>,
    clipboard: ClipboardStore,
    clip_query: String,
    clip_filter: ClipFilter,
    clip_results: Vec<usize>,
    clip_selected: usize,
    clip_need_focus: bool,
    clip_need_scroll: bool,
    history: History,
    matcher: Matcher,
    query: String,
    results: Vec<(usize, MatchOrigin)>,
    selected: usize,
    need_focus: bool,
    need_scroll: bool,
    need_place: bool,
    last_auto_pos: Option<(f32, f32)>,
    hover_armed: bool,
    hover_anchor: Option<(f32, f32)>,
    was_focused: bool,
    suppress_paste_once: bool,
}

impl Launcher {
    fn new(
        instance: Option<SingleInstance>,
        shortcuts: Option<GlobalShortcuts>,
        config: AppConfig,
    ) -> Self {
        let mut registered_hotkey = None;
        let hotkey_status = match &shortcuts {
            None => HotkeyStatus::Unavailable,
            Some(gs) => match parse_global_hotkey(&config.hotkey) {
                Some(sc) => match gs.register(sc, "Toggle Flint") {
                    Ok(()) => {
                        registered_hotkey = Some(sc);
                        HotkeyStatus::Active
                    }
                    Err(cpui_desktop::Error::Taken) => HotkeyStatus::Taken,
                    Err(_) => HotkeyStatus::Unavailable,
                },
                None => HotkeyStatus::Unavailable,
            },
        };

        let install_kind = install::detect_install_kind();
        let autostart = install::is_autostart_enabled();
        let apps = load_all_entries();
        let clipboard = ClipboardStore::load();
        let history = History::load();
        let hotkey_draft = config.hotkey.clone();
        let proxy_draft = config.proxy.clone();
        let proxy_summary = proxy::resolve(&config.proxy).summary;

        let mut launcher = Self {
            instance,
            shortcuts,
            wakers_bound: false,
            tray: None,
            tray_tried: false,
            registered_hotkey,
            hotkey_status,
            config,
            autostart,
            hotkey_draft,
            hotkey_error: None,
            proxy_draft,
            proxy_summary,
            updater: Updater::new(install_kind),
            checked_on_boot: false,
            pending_restart: None,
            view: View::Search,
            apps,
            icons: icons::IconLoader::new(),
            icons_requested: false,
            running_xids: HashMap::new(),
            clipboard,
            clip_query: String::new(),
            clip_filter: ClipFilter::All,
            clip_results: Vec::new(),
            clip_selected: 0,
            clip_need_focus: false,
            clip_need_scroll: false,
            history,
            matcher: Matcher::new(Config::DEFAULT),
            query: String::new(),
            results: Vec::new(),
            selected: 0,
            need_focus: true,
            need_scroll: false,
            need_place: true,
            last_auto_pos: None,
            hover_armed: true,
            hover_anchor: None,
            was_focused: false,
            suppress_paste_once: false,
        };
        launcher.refresh_running_windows();
        launcher.refilter();
        launcher.refilter_clips();
        launcher
    }

    fn refresh_running_windows(&mut self) {
        let windows = x11_windows::list_open_windows();
        self.running_xids.clear();
        for app in &self.apps {
            if let Some(xid) = x11_windows::find_matching_window(&windows, app) {
                self.running_xids.insert(app.id.clone(), xid);
            }
        }
    }

    fn prepare_show(&mut self) {
        self.view = View::Search;
        self.query.clear();
        self.refresh_running_windows();
        self.refilter();
        self.need_focus = true;
        self.need_scroll = true;
        self.need_place = true;
        self.hover_armed = false;
        self.hover_anchor = None;
        self.was_focused = false;
    }

    /// Places the launcher horizontally centered in the upper third of the active monitor's
    /// work area, preserving user-dragged positions that remain on screen
    /// (Switchblade `panel_placement.h:15-21`, Tinycast `PalettePlacement.swift`).
    fn place_window(&mut self, ui: &mut Ui<'_>) {
        if !std::mem::take(&mut self.need_place) {
            return;
        }
        let Some(monitor) = ui.window_monitor() else {
            return;
        };
        let work = monitor.work_area;
        let free_x = (work.w - PANEL_W).max(0.0);
        let free_y = (work.h - PANEL_H).max(0.0);
        let auto_x = work.x + (free_x / 2.0).round();
        let auto_y = work.y + (free_y * 0.40).min(work.h * 0.20).round();

        if let (Some((prev_x, prev_y)), Some((cur_x, cur_y))) =
            (self.last_auto_pos, ui.window_position())
        {
            let moved = (cur_x - prev_x).abs() > 1.0 || (cur_y - prev_y).abs() > 1.0;
            let cx = cur_x + PANEL_W * 0.5;
            let cy = cur_y + PANEL_H * 0.5;
            let in_work =
                cx >= work.x && cx <= work.x + work.w && cy >= work.y && cy <= work.y + work.h;
            if moved && in_work {
                let clamped_x = cur_x.clamp(work.x, work.x + free_x);
                let clamped_y = cur_y.clamp(work.y, work.y + free_y);
                if (clamped_x - cur_x).abs() > 0.5 || (clamped_y - cur_y).abs() > 0.5 {
                    ui.set_window_position(clamped_x, clamped_y);
                }
                return;
            }
        }

        self.last_auto_pos = Some((auto_x, auto_y));
        ui.set_window_position(auto_x, auto_y);
    }

    /// Tinycast `HoverArming.swift` + `ArmedHover.swift`: re-arm row hover only after
    /// deliberate pointer motion (> 3 logical px) so keyboard navigation never clashes with
    /// a stationary cursor sitting over the list.
    fn update_hover_arming(&mut self, pointer: Option<(f32, f32)>) {
        let Some(pos) = pointer else {
            return;
        };
        if self.hover_armed {
            return;
        }
        match self.hover_anchor {
            None => self.hover_anchor = Some(pos),
            Some((ax, ay)) => {
                if (pos.0 - ax).hypot(pos.1 - ay) > HOVER_ARM_SLOP {
                    self.hover_armed = true;
                    self.hover_anchor = None;
                }
            }
        }
    }

    fn disarm_hover(&mut self, pointer: Option<(f32, f32)>) {
        self.hover_armed = false;
        self.hover_anchor = pointer;
    }

    fn open_clipboard(&mut self) {
        self.view = View::Clipboard;
        self.clip_query.clear();
        self.clip_filter = ClipFilter::All;
        self.refilter_clips();
        self.clip_selected = 0;
        self.clip_need_focus = true;
        self.clip_need_scroll = true;
        self.hover_armed = false;
        self.hover_anchor = None;
    }

    fn refilter_clips(&mut self) {
        self.clip_results = self
            .clipboard
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                self.clip_filter.matches(item) && item.matches_query(&self.clip_query)
            })
            .map(|(idx, _)| idx)
            .collect();
        if self.clip_results.is_empty() {
            self.clip_selected = 0;
        } else {
            self.clip_selected = self.clip_selected.min(self.clip_results.len() - 1);
        }
    }

    fn move_clip_selection(&mut self, delta: isize) {
        if self.clip_results.is_empty() {
            self.clip_selected = 0;
            return;
        }
        let len = self.clip_results.len() as isize;
        self.clip_selected = (self.clip_selected as isize + delta).clamp(0, len - 1) as usize;
        self.clip_need_scroll = true;
    }

    fn copy_selected_clip(&mut self, ui: &mut Ui<'_>) {
        let Some(&idx) = self.clip_results.get(self.clip_selected) else {
            return;
        };
        let item = self.clipboard.items[idx].clone();
        match item.kind {
            ClipKind::Image => {
                if let Some(img) = self.clipboard.load_image_for_copy(&item) {
                    ui.copy_image(img);
                } else {
                    return;
                }
            }
            _ => {
                ui.copy_text(&item.text);
            }
        }
        self.clipboard.mark_copied(item.id);
        self.clipboard.release_cached_bitmaps();
        self.refilter_clips();
        self.was_focused = false;
        ui.hide_window();
    }

    fn open_settings(&mut self) {
        self.clipboard.release_cached_bitmaps();
        self.view = View::Settings;
        self.hotkey_draft = self.config.hotkey.clone();
        self.hotkey_error = None;
        self.proxy_draft = self.config.proxy.clone();
        self.proxy_summary = proxy::resolve(&self.config.proxy).summary;
        self.autostart = install::is_autostart_enabled();
    }

    fn back_to_search(&mut self) {
        self.clipboard.release_cached_bitmaps();
        self.view = View::Search;
        self.need_focus = true;
    }

    fn apply_hotkey(&mut self, raw: &str) {
        let normalized = raw.trim().to_lowercase();
        let Some(new_sc) = parse_global_hotkey(&normalized) else {
            self.hotkey_error = Some("需包含修饰键（如 alt-space）或 F1–F12".into());
            return;
        };

        if self.registered_hotkey == Some(new_sc) {
            self.config.hotkey = normalized.clone();
            self.hotkey_draft = normalized;
            self.config.save();
            self.hotkey_status = HotkeyStatus::Active;
            self.hotkey_error = None;
            return;
        }

        let Some(gs) = &self.shortcuts else {
            self.config.hotkey = normalized.clone();
            self.hotkey_draft = normalized;
            self.config.save();
            self.hotkey_status = HotkeyStatus::Unavailable;
            self.hotkey_error = Some("当前桌面不支持全局注册".into());
            return;
        };

        match gs.register(new_sc, "Toggle Flint") {
            Ok(()) => {
                if let Some(old) = self.registered_hotkey.replace(new_sc) {
                    gs.unregister(old);
                }
                self.config.hotkey = normalized.clone();
                self.hotkey_draft = normalized;
                self.config.save();
                self.hotkey_status = HotkeyStatus::Active;
                self.hotkey_error = None;
            }
            Err(cpui_desktop::Error::Taken) => {
                self.hotkey_error = Some("已被占用".into());
            }
            Err(cpui_desktop::Error::Unsupported) => {
                self.hotkey_error = Some("不支持该按键".into());
            }
            Err(_) => {
                self.hotkey_error = Some("注册失败".into());
            }
        }
    }

    fn apply_proxy(&mut self, waker: cpui::Waker) {
        self.config.proxy = self.proxy_draft.trim().to_string();
        self.proxy_draft = self.config.proxy.clone();
        self.config.save();
        self.proxy_summary = proxy::resolve(&self.config.proxy).summary;
        self.updater.start_check(self.config.proxy.clone(), waker);
    }

    fn reload_apps(&mut self) {
        self.apps = load_all_entries();
        self.icons.cache.clear();
        self.icons_requested = false;
        self.refresh_running_windows();
        self.refilter();
    }

    fn request_icons(&mut self, waker: cpui::Waker) {
        if self.icons_requested {
            return;
        }
        self.icons_requested = true;
        let items: Vec<(String, String)> = self
            .apps
            .iter()
            .filter_map(|a| {
                a.icon_name
                    .as_ref()
                    .map(|icon| (a.id.clone(), icon.clone()))
            })
            .collect();
        self.icons.load_for(items, waker);
    }

    fn refilter(&mut self) {
        let q = self.query.trim();
        let mut scored: Vec<(usize, MatchOrigin, u32)> = if q.is_empty() {
            self.apps
                .iter()
                .enumerate()
                .map(|(idx, app)| (idx, MatchOrigin::Name, self.history.frecency(&app.id)))
                .collect()
        } else {
            // Tiered field scoring (Switchblade `results_rank.blood`):
            // Title / pinyin matches strictly outrank command matches, which outrank description hits.
            const TIER_NAME: u32 = 20_000;
            const TIER_CMD: u32 = 10_000;
            const PREFIX_BONUS: u32 = 4_000;

            let q_lower = q.to_lowercase();
            let pattern = Pattern::parse(q, CaseMatching::Ignore, Normalization::Smart);
            let mut utf32_buf = Vec::new();
            self.apps
                .iter()
                .enumerate()
                .filter_map(|(idx, app)| {
                    let mut best: Option<(MatchOrigin, u32)> = None;

                    utf32_buf.clear();
                    if let Some(s) = pattern.score(
                        Utf32Str::new(&app.name_key, &mut utf32_buf),
                        &mut self.matcher,
                    ) {
                        let prefix = if app
                            .name_key
                            .split_whitespace()
                            .any(|tok| tok.to_lowercase().starts_with(&q_lower))
                        {
                            PREFIX_BONUS
                        } else {
                            0
                        };
                        best = Some((
                            MatchOrigin::Name,
                            TIER_NAME.saturating_add(prefix).saturating_add(s),
                        ));
                    }

                    if best.is_none() {
                        utf32_buf.clear();
                        if let Some(s) = pattern.score(
                            Utf32Str::new(&app.cmd_key, &mut utf32_buf),
                            &mut self.matcher,
                        ) {
                            let prefix = if app.bin_name.to_lowercase().starts_with(&q_lower) {
                                PREFIX_BONUS / 2
                            } else {
                                0
                            };
                            best = Some((
                                MatchOrigin::Cmd,
                                TIER_CMD.saturating_add(prefix).saturating_add(s),
                            ));
                        }
                    }

                    if best.is_none() {
                        utf32_buf.clear();
                        if let Some(s) = pattern.score(
                            Utf32Str::new(&app.sub_key, &mut utf32_buf),
                            &mut self.matcher,
                        ) {
                            best = Some((MatchOrigin::Sub, s));
                        }
                    }

                    // Multi-token fallback across name + command + subtitle (e.g. "wechat 通讯").
                    if best.is_none() && q.contains(char::is_whitespace) {
                        let combined = format!("{} {} {}", app.name_key, app.cmd_key, app.sub_key);
                        utf32_buf.clear();
                        if let Some(s) = pattern
                            .score(Utf32Str::new(&combined, &mut utf32_buf), &mut self.matcher)
                        {
                            best = Some((MatchOrigin::Sub, s));
                        }
                    }

                    let (origin, field_score) = best?;
                    let bonus = self.history.frecency(&app.id) / 4;
                    Some((idx, origin, field_score.saturating_add(bonus)))
                })
                .collect()
        };

        scored.sort_by(|(a_idx, _, a_score), (b_idx, _, b_score)| {
            b_score
                .cmp(a_score)
                .then_with(|| self.apps[*a_idx].name.cmp(&self.apps[*b_idx].name))
        });

        self.results = scored
            .into_iter()
            .map(|(idx, origin, _)| (idx, origin))
            .collect();
        self.selected = 0;
        self.need_scroll = true;
    }

    fn move_selection(&mut self, delta: isize) {
        if self.results.is_empty() {
            self.selected = 0;
            return;
        }
        let len = self.results.len() as isize;
        self.selected = (self.selected as isize + delta).clamp(0, len - 1) as usize;
        self.need_scroll = true;
    }

    fn launch_at(&mut self, result_idx: usize, force_new: bool, ui: &mut Ui<'_>) {
        if let Some(&(app_idx, _)) = self.results.get(result_idx) {
            let app = &self.apps[app_idx];
            if app.id == BUILTIN_CLIPBOARD_ID {
                self.history.record(&app.id);
                self.open_clipboard();
                return;
            }
            self.history.record(&app.id);
            let activated = !force_new
                && self
                    .running_xids
                    .get(&app.id)
                    .copied()
                    .is_some_and(x11_windows::activate_window);
            if !activated {
                app.launch();
            }
            self.was_focused = false;
            ui.hide_window();
        }
    }

    fn perform_restart(&mut self, app: &mut AppControl<'_>, start_hidden: bool) {
        // Schedule detached relaunch waiter after `cpui::run` exits cleanly (Winc `relaunch.rs`).
        updater::request_relaunch(start_hidden);
        app.quit();
    }

    fn ui_search(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let pointer = ui.input().pointer;
        self.update_hover_arming(pointer);

        let move_down = ui.take_key(Key::Down)
            || ui.shortcut_pressed(Shortcut::new('j').ctrl())
            || ui.shortcut_pressed(Shortcut::new('n').ctrl());
        let move_up = ui.take_key(Key::Up)
            || ui.shortcut_pressed(Shortcut::new('k').ctrl())
            || ui.shortcut_pressed(Shortcut::new('p').ctrl());
        let page_down = ui.take_key(Key::PageDown);
        let page_up = ui.take_key(Key::PageUp);
        let shift_held = ui.input().shift;
        let submit = ui.take_key(Key::Enter);
        let escape = ui.take_key(Key::Escape);
        let edit_cmd = capture_input_edit_cmd(ui);

        if move_down {
            self.move_selection(1);
            self.disarm_hover(pointer);
        } else if move_up {
            self.move_selection(-1);
            self.disarm_hover(pointer);
        } else if page_down {
            self.move_selection(8);
            self.disarm_hover(pointer);
        } else if page_up {
            self.move_selection(-8);
            self.disarm_hover(pointer);
        }

        if escape {
            if !self.query.is_empty() {
                self.query.clear();
                self.refilter();
                self.need_focus = true;
            } else {
                self.was_focused = false;
                ui.hide_window();
                return;
            }
        }

        let mut clicked_idx: Option<usize> = None;
        let mut trigger_launch_selected = submit;
        let mut clear_query = false;
        let mut go_settings = false;
        let mut trigger_update = false;
        let mut trigger_restart = false;

        // 1. Seamless Switchblade top search bar (54px, 16px CJK-balanced type locked on SPINE_X)
        let search_theme = search_input_theme(ui);
        let suppress_paste = std::mem::take(&mut self.suppress_paste_once);
        ui.container(
            Style::row()
                .w_fill()
                .h(HEADER_H)
                .px(SPINE_X)
                .gap(10)
                .items_center(),
        )
        .drag_window()
        .children(|ui| {
            let prev_query = suppress_paste.then(|| self.query.clone());
            let input = ui.with_theme(search_theme, |ui| {
                ui.text_input(&mut self.query)
                    .placeholder("搜索应用")
                    .unframed()
                    .large()
                    .autofocus()
                    .w_fill()
                    .response()
            });

            if let Some(prev) = prev_query {
                self.query = prev;
            }
            if std::mem::take(&mut self.need_focus) {
                ui.focus(&input);
            }
            let mut query_changed = !suppress_paste && input.changed();
            if let Some(cmd) = edit_cmd {
                query_changed |= apply_input_edit_cmd(ui, &input, &self.query, cmd);
            }
            if query_changed {
                self.refilter();
            }
        });

        if trigger_launch_selected && !self.results.is_empty() {
            self.launch_at(self.selected, shift_held, ui);
            return;
        }

        // 2. Results list (quiet section label on empty query + zero-border concentric pill)
        if self.results.is_empty() {
            let (title, hint) = if self.query.trim().is_empty() {
                ("未发现应用", "按 Ctrl+R 重新扫描系统应用目录")
            } else {
                ("无匹配应用", "换个关键词，或按 Esc 清空搜索")
            };
            empty_state(ui, p, IconName::Search, title, hint);
        } else {
            let section = if !self.query.trim().is_empty() {
                "结果"
            } else if !self.history.is_empty() || !self.running_xids.is_empty() {
                "常用"
            } else {
                "应用"
            };
            ui.container(Style::row().w_fill().h(22).px(SPINE_X).items_center())
                .children(|ui| {
                    ui.text(section)
                        .text_size(TYPE_META)
                        .font_medium()
                        .text_color(p.text_muted);
                });

            ui.container(Style::column().w_fill().h_fill().px(INSET_OUTER))
                .children(|ui| {
                    let list_resp = ui
                        .list(self.results.len())
                        .row_height(ROW_SLOT_H)
                        .scrollbar(Scrollbar::Never)
                        .fill()
                        .show(|ui, idx| {
                            let (app_idx, origin) = self.results[idx];
                            let app = &self.apps[app_idx];
                            let is_selected = idx == self.selected;
                            let is_running = self.running_xids.contains_key(&app.id);
                            let hover_armed = self.hover_armed;
                            let (badge_bg, badge_fg) = p.badge_colors(&app.id);
                            // Keep list quiet like Switchblade/Tinycast: only show a secondary
                            // hint when the match came from command or description, showing the
                            // exact field that explained why the row matched.
                            let secondary_hint = match origin {
                                MatchOrigin::Name => None,
                                MatchOrigin::Cmd
                                    if !app.bin_name.eq_ignore_ascii_case(&app.name) =>
                                {
                                    Some(app.bin_name.as_str())
                                }
                                MatchOrigin::Cmd | MatchOrigin::Sub => Some(app.subtitle.as_str()),
                            };

                            let row_style = Style::row()
                                .w_fill()
                                .h(ROW_PILL_H)
                                .px(PAD_INNER)
                                .gap(10)
                                .rounded(6)
                                .items_center()
                                .justify_between()
                                .bg(if is_selected { p.row_selected } else { p.bg });

                            let (_, resp) =
                                ui.container(Style::row().w_fill().h(ROW_SLOT_H).items_center())
                                    .children(|ui| {
                                        ui.container(row_style)
                                            .hover(|s| {
                                                if is_selected || !hover_armed {
                                                    s
                                                } else {
                                                    s.bg(p.row_hover)
                                                }
                                            })
                                            .children_with_response(|ui| {
                                                ui.container(
                                                    Style::row().gap(10).items_center().w_fill(),
                                                )
                                                .children(|ui| {
                                                    // Concentric 22px icon centered in 36px pill (7px pad all around)
                                                    ui.container(
                                                        Style::row()
                                                            .w(ROW_ICON_SIZE)
                                                            .h(ROW_PILL_H)
                                                            .items_center()
                                                            .justify_center(),
                                                    )
                                                    .children(|ui| {
                                                        if let Some(bmp) = self.icons.get(&app.id) {
                                                            ui.image(bmp)
                                                                .size(ROW_ICON_SIZE, ROW_ICON_SIZE);
                                                        } else {
                                                            ui.container(
                                                                Style::row()
                                                                    .w(ROW_ICON_SIZE)
                                                                    .h(ROW_ICON_SIZE)
                                                                    .rounded(5)
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .bg(badge_bg),
                                                            )
                                                            .children(|ui| {
                                                                if app.id == BUILTIN_CLIPBOARD_ID {
                                                                    ui.icon(IconName::Clipboard)
                                                                        .size(12)
                                                                        .text_color(badge_fg);
                                                                } else if app.terminal {
                                                                    ui.icon(IconName::Terminal)
                                                                        .size(12)
                                                                        .text_color(badge_fg);
                                                                } else {
                                                                    ui.text(app_initial(&app.name))
                                                                        .text_size(11)
                                                                        .font_medium()
                                                                        .text_color(badge_fg);
                                                                }
                                                            });
                                                        }

                                                        if is_running {
                                                            ui.container(
                                                                Style::row()
                                                                    .absolute()
                                                                    .left(0)
                                                                    .right(0)
                                                                    .bottom(1)
                                                                    .justify_center(),
                                                            )
                                                            .children(|ui| {
                                                                ui.container(
                                                                    Style::row()
                                                                        .w(3)
                                                                        .h(3)
                                                                        .rounded(1.5)
                                                                        .bg(p.text_muted),
                                                                )
                                                                .children(|_| {});
                                                            });
                                                        }
                                                    });

                                                    // Clean Regular weight title matching Switchblade (`weight: 0`)
                                                    ui.container(
                                                        Style::row()
                                                            .gap(8)
                                                            .items_baseline()
                                                            .w_fill(),
                                                    )
                                                    .children(|ui| {
                                                        ui.text(&app.name)
                                                            .text_size(TYPE_ROW)
                                                            .text_color(p.text);
                                                        if let Some(hint) = secondary_hint {
                                                            ui.text(hint)
                                                                .text_size(TYPE_META)
                                                                .text_color(p.text_muted)
                                                                .truncate();
                                                        }
                                                    });
                                                });
                                            })
                                    });

                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if resp.clicked() {
                                clicked_idx = Some(idx);
                            }
                        });

                    if std::mem::take(&mut self.need_scroll) && !self.results.is_empty() {
                        ui.scroll_to_row(&list_resp, self.selected);
                    }

                    // Pointer-transparent fade masks when more rows exist above/below
                    let (has_above, has_below) = match ui.scroll_metrics(&list_resp) {
                        Some(m) => (m.offset > 2.0, m.offset < m.max_offset() - 2.0),
                        None => (false, self.results.len() > 8),
                    };
                    if has_above {
                        ui.container(
                            Style::row()
                                .absolute()
                                .left(0)
                                .right(0)
                                .top(0)
                                .h(SCROLL_FADE_TOP)
                                .bg_gradient(Gradient::linear(180.0, p.bg, p.bg.alpha(0.0))),
                        )
                        .children(|_| {});
                    }
                    if has_below {
                        ui.container(
                            Style::row()
                                .absolute()
                                .left(0)
                                .right(0)
                                .bottom(0)
                                .h(SCROLL_FADE_BOT)
                                .bg_gradient(Gradient::linear(180.0, p.bg.alpha(0.0), p.bg)),
                        )
                        .children(|_| {});
                    }
                });
        }

        // 3. Minimal floating footer on the same unified surface (44px, Switchblade FOOTER_H)
        ui.container(
            Style::row()
                .w_fill()
                .h(FOOTER_H)
                .px(INSET_OUTER)
                .bg(p.bg)
                .items_center()
                .justify_between(),
        )
        .drag_window()
        .children(|ui| {
            match &self.updater.state {
                UpdateState::Available(info) => {
                    let label = format!("更新 v{}", info.version);
                    ui.container(Style::row().pl(6).items_center())
                        .children(|ui| {
                            if footer_update_pill(
                                ui,
                                p,
                                &label,
                                IconName::Download,
                                false,
                                &format!("发现新版本 v{}，点击下载更新", info.version),
                            ) {
                                trigger_update = true;
                            }
                        });
                }
                UpdateState::Downloading {
                    version,
                    progress,
                    stage,
                } => {
                    let (label, tip) = match stage {
                        DownloadStage::Downloading => match progress {
                            Some(pct) => (
                                format!("下载 {pct}%"),
                                format!("正在下载 v{version}（{pct}%）"),
                            ),
                            None => ("下载中…".to_string(), format!("正在下载 v{version}…")),
                        },
                        DownloadStage::Verifying => (
                            "校验中…".to_string(),
                            format!("正在校验 v{version} SHA-256"),
                        ),
                        DownloadStage::Installing => {
                            ("安装中…".to_string(), format!("正在安装 v{version}"))
                        }
                    };
                    ui.container(Style::row().pl(6).items_center())
                        .children(|ui| {
                            if *stage == DownloadStage::Downloading
                                && let Some(pct) = *progress
                            {
                                let mut pt = ui.theme();
                                pt.font_size = TYPE_META;
                                ui.with_theme(pt, |ui| {
                                    update_progress_button(ui, p, 84.0, 24.0, pct, &label, &tip);
                                });
                            } else {
                                let (_, resp) = ui
                                    .container(
                                        Style::row()
                                            .h(24)
                                            .px(9)
                                            .gap(6)
                                            .rounded(6)
                                            .bg(p.surface)
                                            .border(1, p.border)
                                            .items_center(),
                                    )
                                    .children_with_response(|ui| {
                                        ui.spinner().size(11);
                                        ui.text(&label)
                                            .text_size(TYPE_META)
                                            .text_color(p.text_muted);
                                    });
                                if resp.hovered() {
                                    ui.tooltip(&resp, &tip);
                                }
                            }
                        });
                }
                UpdateState::ReadyToRestart(ver) => {
                    ui.container(Style::row().pl(6).items_center())
                        .children(|ui| {
                            if footer_update_pill(
                                ui,
                                p,
                                "重启更新",
                                IconName::Refresh,
                                true,
                                &format!("v{ver} 已就绪，点击重启生效"),
                            ) {
                                trigger_restart = true;
                            }
                        });
                }
                UpdateState::Error(err) if self.updater.retry_available().is_some() => {
                    ui.container(Style::row().pl(6).items_center())
                        .children(|ui| {
                            if footer_retry_pill(ui, p, err) {
                                trigger_update = true;
                            }
                        });
                }
                _ => {
                    ui.container(Style::row().h(28).pl(5).gap(6).items_center())
                        .children(|ui| {
                            ui.icon(IconName::Flame).size(14).text_color(p.text_dim);
                            if !self.query.is_empty() {
                                ui.text(format!("{} 项", self.results.len()))
                                    .text_size(TYPE_META)
                                    .text_color(p.text_muted);
                            }
                        });
                }
            }

            let selected_running = self
                .results
                .get(self.selected)
                .and_then(|&(i, _)| self.apps.get(i))
                .is_some_and(|app| self.running_xids.contains_key(&app.id));

            ui.container(Style::row().gap(10).items_center())
                .children(|ui| {
                    if !self.results.is_empty() {
                        let action_label = if selected_running { "切换" } else { "打开" };
                        if footer_action(ui, p, action_label, &["↵"], None, Some(p.text)) {
                            trigger_launch_selected = true;
                        }
                    } else if !self.query.is_empty()
                        && footer_action(ui, p, "清空", &["Esc"], None, None)
                    {
                        clear_query = true;
                    }
                    if footer_action(ui, p, "设置", &["Ctrl", ","], None, None) {
                        go_settings = true;
                    }
                });
        });

        if clear_query {
            self.query.clear();
            self.refilter();
            self.need_focus = true;
        } else if go_settings {
            self.open_settings();
        } else if trigger_update {
            let info = match &self.updater.state {
                UpdateState::Available(info) => Some(info.clone()),
                _ => self.updater.retry_available(),
            };
            if let Some(info) = info {
                self.updater
                    .start_download(info, self.config.proxy.clone(), ui.waker());
            }
        } else if trigger_restart {
            self.pending_restart = Some(false);
            ui.waker().wake();
        } else if trigger_launch_selected {
            self.launch_at(self.selected, shift_held, ui);
        } else if let Some(idx) = clicked_idx {
            self.launch_at(idx, shift_held, ui);
        }
    }

    /// Split-pane Clipboard History modeled directly after Switchblade
    /// (`site/assets/clipboard.webp`, `view_clipboard.blood`, `CLIP_SPLIT_X = 330`).
    fn ui_clipboard(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let pointer = ui.input().pointer;
        self.update_hover_arming(pointer);

        let move_down = ui.take_key(Key::Down)
            || ui.shortcut_pressed(Shortcut::new('j').ctrl())
            || ui.shortcut_pressed(Shortcut::new('n').ctrl());
        let move_up = ui.take_key(Key::Up) || ui.shortcut_pressed(Shortcut::new('k').ctrl());
        let page_down = ui.take_key(Key::PageDown);
        let page_up = ui.take_key(Key::PageUp);
        let shift_held = ui.input().shift;
        let cycle_filter = ui.take_key(Key::Tab);
        let back_on_empty = self.clip_query.is_empty() && ui.take_key(Key::Backspace);
        let pin_shortcut = ui.shortcut_pressed(Shortcut::new('p').ctrl());
        let delete_shortcut = ui.shortcut_pressed(Shortcut::new('d').ctrl());
        let copy_shortcut = ui.input().shortcuts.contains(&Shortcut::new('c').ctrl());
        let submit = ui.take_key(Key::Enter);
        let escape = ui.take_key(Key::Escape);
        let edit_cmd = capture_input_edit_cmd(ui);

        if move_down {
            self.move_clip_selection(1);
            self.disarm_hover(pointer);
        } else if move_up {
            self.move_clip_selection(-1);
            self.disarm_hover(pointer);
        } else if page_down {
            self.move_clip_selection(8);
            self.disarm_hover(pointer);
        } else if page_up {
            self.move_clip_selection(-8);
            self.disarm_hover(pointer);
        }

        if back_on_empty {
            self.back_to_search();
            return;
        }

        if cycle_filter {
            self.clip_filter = if shift_held {
                self.clip_filter.prev()
            } else {
                self.clip_filter.next()
            };
            self.clip_selected = 0;
            self.clip_need_scroll = true;
            self.refilter_clips();
        }

        if escape {
            if !self.clip_query.is_empty() {
                self.clip_query.clear();
                self.refilter_clips();
                self.clip_need_focus = true;
            } else {
                self.back_to_search();
                return;
            }
        }

        let mut go_back = false;
        let mut clear_clip_query = false;
        let mut selected_filter: Option<ClipFilter> = None;
        let mut clicked_row: Option<usize> = None;
        let mut double_clicked_row: Option<usize> = None;
        let mut trigger_pin = pin_shortcut;
        let mut trigger_delete = delete_shortcut;
        let mut trigger_copy = submit;

        // 1. Header (54px, ChevronLeft ink locked to SPINE_X + 16px search field)
        let search_theme = search_input_theme(ui);
        let suppress_paste = std::mem::take(&mut self.suppress_paste_once);
        ui.container(
            Style::row()
                .w_fill()
                .h(HEADER_H)
                .pl(8)
                .pr(SPINE_X)
                .gap(8)
                .items_center(),
        )
        .drag_window()
        .children(|ui| {
            let (_, back_resp) = ui
                .container(
                    Style::row()
                        .w(28)
                        .h(28)
                        .rounded(8)
                        .items_center()
                        .justify_center(),
                )
                .hover(|s| s.bg(p.pill_hover))
                .children_with_response(|ui| {
                    ui.icon(IconName::ChevronLeft)
                        .size(16)
                        .text_color(p.text_muted);
                });
            if back_resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if back_resp.clicked() {
                go_back = true;
            }

            let prev_query = suppress_paste.then(|| self.clip_query.clone());
            let input = ui.with_theme(search_theme, |ui| {
                ui.text_input(&mut self.clip_query)
                    .placeholder("搜索剪贴板")
                    .unframed()
                    .large()
                    .autofocus()
                    .w_fill()
                    .response()
            });

            if let Some(prev) = prev_query {
                self.clip_query = prev;
            }
            if std::mem::take(&mut self.clip_need_focus) {
                ui.focus(&input);
            }
            // Ctrl+C copies the selected clip unless the user has text selected in the search box.
            if copy_shortcut
                && ui
                    .text_selection(&input)
                    .is_none_or(|sel| sel.range().is_empty())
            {
                trigger_copy = true;
            }
            let mut changed = !suppress_paste && input.changed();
            if let Some(cmd) = edit_cmd {
                changed |= apply_input_edit_cmd(ui, &input, &self.clip_query, cmd);
            }
            if changed {
                self.clip_selected = 0;
                self.clip_need_scroll = true;
                self.refilter_clips();
            }
        });

        if trigger_copy {
            self.copy_selected_clip(ui);
            return;
        }

        // 2. Borderless filter chips bar + item count (Switchblade `view_clipboard.blood`, locked to SPINE_X)
        ui.container(
            Style::row()
                .w_fill()
                .h(34)
                .px(SPINE_X)
                .pb(10)
                .items_center()
                .justify_between(),
        )
        .children(|ui| {
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    for filter in ClipFilter::ALL {
                        let active = filter == self.clip_filter;
                        let mut style = Style::row()
                            .h(24)
                            .px(10)
                            .rounded(6)
                            .items_center()
                            .justify_center();
                        if active {
                            style = style.bg(p.chip_active).border(1, p.chip_active_border);
                        }
                        let (_, resp) = ui
                            .container(style)
                            .hover(|s| if active { s } else { s.bg(p.row_hover) })
                            .children_with_response(|ui| {
                                let t = ui
                                    .text(filter.label())
                                    .text_size(TYPE_META)
                                    .text_color(if active { p.text } else { p.text_muted });
                                if active {
                                    t.font_medium();
                                }
                            });
                        if resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if resp.clicked() {
                            selected_filter = Some(filter);
                        }
                    }
                });

            ui.text(format!("{} 项", self.clip_results.len()))
                .text_size(TYPE_META)
                .text_color(p.text_muted);
        });

        // 3. Split pane when results exist; single centered empty state (no stray divider) otherwise
        let selected = self.clip_results.get(self.clip_selected).copied();
        let bitmap = selected.and_then(|idx| self.clipboard.bitmap_for(idx));
        let selected_item = selected.and_then(|idx| self.clipboard.items.get(idx));
        let selected_id = selected_item.map(|item| item.id);

        if let Some(item) = selected_item {
            ui.container(Style::row().w_fill().h_fill()).children(|ui| {
                // Left list column (`CLIP_SPLIT_X = 330`)
                ui.container(Style::column().w(CLIP_SPLIT_X).h_fill().px(INSET_OUTER))
                    .children(|ui| {
                        let list_resp = ui
                            .list(self.clip_results.len())
                            .row_height(CLIP_ROW_SLOT_H)
                            .scrollbar(Scrollbar::Never)
                            .fill()
                            .show(|ui, idx| {
                                let item = &self.clipboard.items[self.clip_results[idx]];
                                let is_selected = idx == self.clip_selected;
                                let hover_armed = self.hover_armed;

                                let row_style = Style::row()
                                    .w_fill()
                                    .h(CLIP_ROW_PILL_H)
                                    .px(PAD_INNER)
                                    .gap(9)
                                    .rounded(6)
                                    .items_center()
                                    .justify_between()
                                    .bg(if is_selected { p.row_selected } else { p.bg });

                                let (_, resp) = ui
                                    .container(
                                        Style::row().w_fill().h(CLIP_ROW_SLOT_H).items_center(),
                                    )
                                    .children(|ui| {
                                        ui.container(row_style)
                                            .hover(|s| {
                                                if is_selected || !hover_armed {
                                                    s
                                                } else {
                                                    s.bg(p.row_hover)
                                                }
                                            })
                                            .children_with_response(|ui| {
                                                ui.container(
                                                    Style::row().gap(9).items_center().w_fill(),
                                                )
                                                .children(|ui| {
                                                    // Unified neutral circular glyph badge matching Switchblade `clipboard.png`
                                                    let icon = match item.kind {
                                                        ClipKind::Link => IconName::Link,
                                                        ClipKind::Image => IconName::Image,
                                                        ClipKind::Code => IconName::Code,
                                                        ClipKind::Text => IconName::FileText,
                                                    };
                                                    let badge_bg = if is_selected {
                                                        p.clip_badge_sel_bg
                                                    } else {
                                                        p.clip_badge_bg
                                                    };
                                                    ui.container(
                                                        Style::row()
                                                            .w(CLIP_ICON_SIZE)
                                                            .h(CLIP_ICON_SIZE)
                                                            .rounded(CLIP_ICON_SIZE * 0.5)
                                                            .items_center()
                                                            .justify_center()
                                                            .bg(badge_bg),
                                                    )
                                                    .children(|ui| {
                                                        ui.icon(icon)
                                                            .size(12)
                                                            .text_color(p.clip_badge_fg);
                                                    });

                                                    ui.text(item.list_title())
                                                        .text_size(TYPE_ROW)
                                                        .text_color(p.text)
                                                        .truncate()
                                                        .w_fill();
                                                });

                                                if item.pinned {
                                                    ui.icon(IconName::Pin)
                                                        .size(11)
                                                        .text_color(p.text_muted);
                                                }
                                            })
                                    });

                                if resp.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if resp.double_clicked() {
                                    double_clicked_row = Some(idx);
                                } else if resp.clicked() {
                                    clicked_row = Some(idx);
                                }
                            });

                        if std::mem::take(&mut self.clip_need_scroll)
                            && !self.clip_results.is_empty()
                        {
                            ui.scroll_to_row(&list_resp, self.clip_selected);
                        }

                        let (has_above, has_below) = match ui.scroll_metrics(&list_resp) {
                            Some(m) => (m.offset > 2.0, m.offset < m.max_offset() - 2.0),
                            None => (false, self.clip_results.len() > 8),
                        };
                        if has_above {
                            ui.container(
                                Style::row()
                                    .absolute()
                                    .left(0)
                                    .right(0)
                                    .top(0)
                                    .h(SCROLL_FADE_TOP)
                                    .bg_gradient(Gradient::linear(180.0, p.bg, p.bg.alpha(0.0))),
                            )
                            .children(|_| {});
                        }
                        if has_below {
                            ui.container(
                                Style::row()
                                    .absolute()
                                    .left(0)
                                    .right(0)
                                    .bottom(0)
                                    .h(SCROLL_FADE_BOT)
                                    .bg_gradient(Gradient::linear(180.0, p.bg.alpha(0.0), p.bg)),
                            )
                            .children(|_| {});
                        }
                    });

                // Quiet 1px split-pane divider aligned with the top of the first pill and preview card
                ui.container(Style::column().w(1).h_fill().pt(1).pb(4))
                    .children(|ui| {
                        ui.container(Style::column().w(1).h_fill().bg(p.divider))
                            .children(|_| {});
                    });

                // Right preview & metadata pane: top flush with first row pill (`pt(1)` = (38 - 36)/2)
                ui.container(
                    Style::column()
                        .w_fill()
                        .h_fill()
                        .pl(16)
                        .pr(SPINE_X)
                        .pt(1)
                        .pb(6)
                        .gap(14),
                )
                .children(|ui| {
                    // Preview card (Winc recessed surface with 8px card radius and 1px border)
                    ui.container(
                        Style::column()
                            .w_fill()
                            .h(CLIP_PREVIEW_H)
                            .p(16)
                            .rounded(8)
                            .bg(p.surface)
                            .border(1, p.border),
                    )
                    .children(|ui| {
                        if item.kind == ClipKind::Image {
                            if let Some(bmp) = &bitmap {
                                let (bw, bh) = bmp.size();
                                let (bw, bh) = (bw as f32, bh as f32);
                                // Exact inner box inside preview card:
                                // w = PANEL_W(750) - border(2) - CLIP_SPLIT_X(330) - div(1) - pl(16) - pr(19) - p(16)*2 = 350
                                // h = CLIP_PREVIEW_H(216) - border(2) - p(16)*2 = 182
                                let scale = (350.0_f32 / bw.max(1.0))
                                    .min(182.0_f32 / bh.max(1.0))
                                    .min(1.0_f32);
                                let dw = (bw * scale).max(24.0);
                                let dh = (bh * scale).max(24.0);
                                ui.container(
                                    Style::column()
                                        .w_fill()
                                        .h_fill()
                                        .items_center()
                                        .justify_center(),
                                )
                                .children(|ui| {
                                    ui.image(bmp).size(dw, dh);
                                });
                            } else {
                                ui.container(
                                    Style::column()
                                        .w_fill()
                                        .h_fill()
                                        .items_center()
                                        .justify_center(),
                                )
                                .children(|ui| {
                                    ui.text("图片无法加载")
                                        .text_size(TYPE_META)
                                        .text_color(p.text_muted);
                                });
                            }
                        } else {
                            let end = item
                                .text
                                .char_indices()
                                .nth(4000)
                                .map_or(item.text.len(), |(i, _)| i);
                            let preview = &item.text[..end];
                            ui.key(item.id, |ui| {
                                ui.scroll()
                                    .scrollbar(Scrollbar::Hover)
                                    .style(Style::column().w_fill().h_fill())
                                    .children(|ui| {
                                        if item.kind == ClipKind::Code {
                                            render_highlighted_code(ui, p, preview);
                                        } else {
                                            ui.text(preview)
                                                .w_fill()
                                                .text_size(TYPE_META)
                                                .line_height(19)
                                                .text_color(p.text);
                                        }
                                    });
                            });
                        }
                    });

                    // Quiet 2-column metadata rows (exact Switchblade pattern: flush with preview card edges)
                    let type_val = if item.pinned {
                        format!("{} · 已固定", item.kind.label())
                    } else {
                        item.kind.label().to_string()
                    };
                    ui.container(Style::column().w_fill().gap(9))
                        .children(|ui| {
                            if let Some(host) = item.link_host() {
                                clip_meta_row(ui, p, "域名", host);
                                clip_meta_row(ui, p, "类型", &type_val);
                                clip_meta_row(ui, p, "时间", &item.relative_time());
                            } else {
                                clip_meta_row(ui, p, "类型", &type_val);
                                clip_meta_row(ui, p, "大小", &item.size_label());
                                clip_meta_row(ui, p, "时间", &item.relative_time());
                            }
                        });
                });
            });
        } else {
            let (title, hint) = if self.clipboard.items.is_empty() {
                ("暂无剪贴板记录", "复制任意文本或图片后将自动记录")
            } else {
                ("无匹配记录", "切换分类、换个关键词，或按 Esc 清空搜索")
            };
            empty_state(ui, p, IconName::Clipboard, title, hint);
        }

        // 4. Unified floating footer (44px, Switchblade FOOTER_H)
        ui.container(
            Style::row()
                .w_fill()
                .h(FOOTER_H)
                .px(INSET_OUTER)
                .bg(p.bg)
                .items_center()
                .justify_between(),
        )
        .drag_window()
        .children(|ui| {
            ui.container(Style::row().h(28).pl(6).pr(PAD_INNER).gap(6).items_center())
                .children(|ui| {
                    ui.icon(IconName::Clipboard)
                        .size(13)
                        .text_color(p.text_muted);
                    ui.text("剪贴板")
                        .text_size(TYPE_META)
                        .text_color(p.text_muted);
                });

            ui.container(Style::row().gap(10).items_center())
                .children(|ui| {
                    if let Some(item) = selected_item {
                        let pin_label = if item.pinned {
                            "取消固定"
                        } else {
                            "固定"
                        };
                        if footer_action(ui, p, pin_label, &["Ctrl", "P"], None, None) {
                            trigger_pin = true;
                        }
                        if footer_action(ui, p, "删除", &["Ctrl", "D"], None, None) {
                            trigger_delete = true;
                        }
                        if footer_action(ui, p, "复制", &["↵"], None, Some(p.text)) {
                            trigger_copy = true;
                        }
                    } else if !self.clip_query.is_empty() {
                        if footer_action(ui, p, "清空", &["Esc"], None, None) {
                            clear_clip_query = true;
                        }
                    } else if footer_action(ui, p, "返回", &["Esc"], None, None) {
                        go_back = true;
                    }
                });
        });

        if go_back {
            self.back_to_search();
        } else if clear_clip_query {
            self.clip_query.clear();
            self.clip_selected = 0;
            self.clip_need_scroll = true;
            self.clip_need_focus = true;
            self.refilter_clips();
        } else if let Some(filter) = selected_filter {
            self.clip_filter = filter;
            self.clip_selected = 0;
            self.clip_need_scroll = true;
            self.clip_need_focus = true;
            self.refilter_clips();
        } else if let Some(idx) = double_clicked_row {
            self.clip_selected = idx;
            self.copy_selected_clip(ui);
        } else if let Some(idx) = clicked_row {
            self.clip_selected = idx;
        } else if trigger_copy {
            self.copy_selected_clip(ui);
        } else if trigger_pin {
            if let Some(id) = selected_id {
                self.clipboard.toggle_pin(id);
                self.refilter_clips();
                if let Some(new_pos) = self
                    .clip_results
                    .iter()
                    .position(|&i| self.clipboard.items[i].id == id)
                {
                    self.clip_selected = new_pos;
                    self.clip_need_scroll = true;
                }
            }
        } else if trigger_delete && let Some(id) = selected_id {
            self.clipboard.delete(id);
            self.refilter_clips();
        }
    }

    /// Grouped 2-column form layout modeled after Tinycast `GeneralSettingsView` / macOS Settings.
    fn ui_settings(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        if ui.take_key(Key::Escape) {
            self.back_to_search();
            return;
        }
        let edit_cmd = capture_input_edit_cmd(ui);

        let mut go_back = false;
        let mut apply_draft = false;
        let mut apply_proxy = false;
        let mut check_now = false;
        let mut download_now = false;
        let mut restart_now = false;
        let mut reload_now = false;
        let mut quit_now = false;

        // 1. Header (54px, ChevronLeft ink aligned on SPINE_X)
        ui.container(
            Style::row()
                .w_fill()
                .h(HEADER_H)
                .pl(8)
                .pr(SPINE_X)
                .items_center()
                .justify_between(),
        )
        .drag_window()
        .children(|ui| {
            ui.container(Style::row().gap(8).items_center())
                .children(|ui| {
                    let (_, back_resp) = ui
                        .container(
                            Style::row()
                                .w(28)
                                .h(28)
                                .rounded(8)
                                .items_center()
                                .justify_center(),
                        )
                        .hover(|s| s.bg(p.pill_hover))
                        .children_with_response(|ui| {
                            ui.icon(IconName::ChevronLeft)
                                .size(16)
                                .text_color(p.text_muted);
                        });
                    if back_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if back_resp.clicked() {
                        go_back = true;
                    }

                    ui.text("设置")
                        .text_size(TYPE_TITLE)
                        .font_semibold()
                        .text_color(p.text);
                });
        });

        // 2. Single-page Settings: Winc 28px controls, symmetrical 3-row cards, generous margins
        let ctrl_theme = settings_ctrl_theme(ui);
        ui.with_theme(ctrl_theme, |ui| {
            ui.scroll()
                .scrollbar(Scrollbar::Never)
                .style(
                    Style::column()
                        .w_fill()
                        .h_fill()
                        .px(28)
                        .pt(8)
                        .pb(10)
                        .gap(18),
                )
                .children(|ui| {
                    // Section 1: 通用
                    ui.container(Style::column().w_fill().gap(7))
                        .children(|ui| {
                            ui.container(Style::row().px(2)).children(|ui| {
                                ui.text("通用")
                                    .text_size(TYPE_META)
                                    .font_semibold()
                                    .text_color(p.text_muted);
                            });

                            ui.container(
                                Style::column()
                                    .w_fill()
                                    .px(16)
                                    .rounded(8)
                                    .bg(p.settings_card)
                                    .border(1, p.border),
                            )
                            .children(|ui| {
                                // Row 1: Global Hotkey
                                card_row(ui, "全局快捷键", |ui| {
                                    if let Some(err) = &self.hotkey_error {
                                        ui.text(err).text_size(TYPE_META).text_color(p.danger);
                                    } else {
                                        let (dot_color, dot_tip) = match self.hotkey_status {
                                            HotkeyStatus::Active => (p.success, "全局快捷键已生效"),
                                            HotkeyStatus::Taken => {
                                                (p.danger, "快捷键已被其他程序占用")
                                            }
                                            HotkeyStatus::Unavailable => {
                                                (p.text_dim, "当前桌面不支持全局快捷键")
                                            }
                                        };
                                        let (_, dot_resp) = ui
                                            .container(
                                                Style::row().w(6).h(6).rounded(3).bg(dot_color),
                                            )
                                            .children_with_response(|_| {});
                                        if dot_resp.hovered() {
                                            ui.tooltip(&dot_resp, dot_tip);
                                        }
                                    }
                                    let mut input_theme = ui.theme();
                                    if self.hotkey_error.is_some() {
                                        input_theme.border = p.danger;
                                        input_theme.border_strong = p.danger;
                                        input_theme.ring = p.danger.alpha(0.35);
                                    }
                                    let resp = ui.with_theme(input_theme, |ui| {
                                        ui.text_input(&mut self.hotkey_draft)
                                            .placeholder("alt-space")
                                            .w(156)
                                            .response()
                                    });
                                    let mut edited = resp.changed();
                                    if resp.focused()
                                        && let Some(cmd) = edit_cmd
                                    {
                                        edited |= apply_input_edit_cmd(
                                            ui,
                                            &resp,
                                            &self.hotkey_draft,
                                            cmd,
                                        );
                                    }
                                    if edited {
                                        self.hotkey_error = None;
                                    }
                                    if resp.submitted() {
                                        apply_draft = true;
                                    }
                                    let valid =
                                        parse_global_hotkey(self.hotkey_draft.trim()).is_some();
                                    let unchanged = self
                                        .hotkey_draft
                                        .trim()
                                        .eq_ignore_ascii_case(&self.config.hotkey);
                                    let can_apply = valid && !unchanged;
                                    let clicked = if can_apply {
                                        ui.button("应用").primary().clicked()
                                    } else {
                                        ui.button("应用").outline().disabled(true).clicked()
                                    };
                                    if clicked {
                                        apply_draft = true;
                                    }
                                });

                                inset_divider(ui, p);

                                // Row 2: Appearance (native CPUI segmented control with recessed dark track)
                                card_row(ui, "外观模式", |ui| {
                                    let mut mode = self.config.theme;
                                    let mut seg_theme = ui.theme();
                                    if seg_theme.is_dark() {
                                        seg_theme.muted = p.surface;
                                    }
                                    let changed = ui.with_theme(seg_theme, |ui| {
                                        ui.segmented(&mut mode).aria_label("外观模式").children(
                                            |g| {
                                                g.item(ThemeMode::System, "跟随系统");
                                                g.item(ThemeMode::Light, "浅色");
                                                g.item(ThemeMode::Dark, "深色");
                                            },
                                        )
                                    });
                                    if changed {
                                        self.config.theme = mode;
                                        self.config.save();
                                        ui.set_appearance(mode.into());
                                    }
                                });

                                inset_divider(ui, p);

                                // Row 3: Launch at login
                                card_row(ui, "开机自启", |ui| {
                                    ui.container(Style::row().w(36).items_center()).children(
                                        |ui| {
                                            if ui
                                                .switch(&mut self.autostart, "")
                                                .aria_label("开机自启")
                                                .response()
                                                .changed()
                                            {
                                                install::set_autostart(self.autostart);
                                            }
                                        },
                                    );
                                });
                            });
                        });

                    // Section 2: 软件更新与网络
                    ui.container(Style::column().w_fill().gap(7))
                        .children(|ui| {
                            ui.container(Style::row().px(2)).children(|ui| {
                                ui.text("软件更新与网络")
                                    .text_size(TYPE_META)
                                    .font_semibold()
                                    .text_color(p.text_muted);
                            });

                            ui.container(
                                Style::column()
                                    .w_fill()
                                    .px(16)
                                    .rounded(8)
                                    .bg(p.settings_card)
                                    .border(1, p.border),
                            )
                            .children(|ui| {
                                // Row 1: Single-line version + button-integrated update status & progress
                                ui.container(
                                    Style::row().w_fill().h(44).items_center().justify_between(),
                                )
                                .children(|ui| {
                                    ui.container(Style::row().gap(8).items_center()).children(
                                        |ui| {
                                            ui.text("当前版本")
                                                .text_size(TYPE_ROW)
                                                .text_color(p.text);
                                            ui.text(format!("v{CURRENT_VERSION}"))
                                                .text_size(13)
                                                .text_color(p.text_muted);
                                        },
                                    );

                                    ui.container(Style::row().gap(8).items_center()).children(
                                        |ui| match &self.updater.state {
                                            UpdateState::Idle => {
                                                if ui.button("检查更新").outline().clicked() {
                                                    check_now = true;
                                                }
                                            }
                                            UpdateState::Checking => {
                                                ui.button("检查中…").outline().loading(true);
                                            }
                                            UpdateState::UpToDate => {
                                                let mut muted_btn = ui.theme();
                                                muted_btn.foreground = p.text_muted;
                                                let resp = ui.with_theme(muted_btn, |ui| {
                                                    ui.button("已是最新")
                                                        .outline()
                                                        .tooltip("点击重新检查更新")
                                                        .response()
                                                });
                                                if resp.clicked() {
                                                    check_now = true;
                                                }
                                            }
                                            UpdateState::Available(info) => {
                                                let label = format!("更新 v{}", info.version);
                                                let tip =
                                                    format!("点击下载并安装 v{}", info.version);
                                                if ui
                                                    .button(&label)
                                                    .primary()
                                                    .tooltip(tip)
                                                    .clicked()
                                                {
                                                    download_now = true;
                                                }
                                            }
                                            UpdateState::Downloading {
                                                version,
                                                progress,
                                                stage,
                                            } => match stage {
                                                DownloadStage::Downloading => match *progress {
                                                    Some(pct) => {
                                                        update_progress_button(
                                                            ui,
                                                            p,
                                                            96.0,
                                                            28.0,
                                                            pct,
                                                            &format!("下载 {pct}%"),
                                                            &format!(
                                                                "正在下载 v{version}（{pct}%）"
                                                            ),
                                                        );
                                                    }
                                                    None => {
                                                        ui.button("下载中…")
                                                            .outline()
                                                            .loading(true)
                                                            .tooltip(format!(
                                                                "正在下载 v{version}…"
                                                            ));
                                                    }
                                                },
                                                DownloadStage::Verifying => {
                                                    ui.button("校验中…")
                                                        .outline()
                                                        .loading(true)
                                                        .tooltip(format!(
                                                            "正在校验 v{version} SHA-256"
                                                        ));
                                                }
                                                DownloadStage::Installing => {
                                                    ui.button("安装中…")
                                                        .outline()
                                                        .loading(true)
                                                        .tooltip(format!("正在安装 v{version}"));
                                                }
                                            },
                                            UpdateState::ReadyToRestart(ver) => {
                                                let tip = format!("v{ver} 已就绪，点击重启生效");
                                                if ui
                                                    .button("重启更新")
                                                    .primary()
                                                    .tooltip(tip)
                                                    .clicked()
                                                {
                                                    restart_now = true;
                                                }
                                            }
                                            UpdateState::Error(err) => {
                                                ui.text(err)
                                                    .text_size(TYPE_META)
                                                    .text_color(p.danger);
                                                if ui.button("重试").outline().clicked() {
                                                    if self.updater.retry_available().is_some() {
                                                        download_now = true;
                                                    } else {
                                                        check_now = true;
                                                    }
                                                }
                                            }
                                        },
                                    );
                                });

                                inset_divider(ui, p);

                                // Row 2: Auto-update switch
                                card_row(ui, "自动静默更新", |ui| {
                                    if self.updater.kind == InstallKind::UserWritable {
                                        let mut auto_on =
                                            self.config.update_mode == UpdateMode::Auto;
                                        ui.container(Style::row().w(36).items_center()).children(
                                            |ui| {
                                                if ui
                                                    .switch(&mut auto_on, "")
                                                    .aria_label("自动静默更新")
                                                    .response()
                                                    .changed()
                                                {
                                                    let mode = if auto_on {
                                                        UpdateMode::Auto
                                                    } else {
                                                        UpdateMode::Manual
                                                    };
                                                    self.config.update_mode = mode;
                                                    self.config.save();
                                                    if mode == UpdateMode::Auto
                                                        && let UpdateState::Available(info) =
                                                            self.updater.state.clone()
                                                    {
                                                        self.updater.start_download(
                                                            info,
                                                            self.config.proxy.clone(),
                                                            ui.waker(),
                                                        );
                                                    }
                                                }
                                            },
                                        );
                                    } else {
                                        ui.text("RPM 包管理器托管")
                                            .text_size(TYPE_META)
                                            .text_color(p.text_dim);
                                    }
                                });

                                inset_divider(ui, p);

                                // Row 3: Proxy
                                card_row(ui, "网络代理", |ui| {
                                    let placeholder =
                                        self.proxy_summary.as_deref().unwrap_or("跟随系统");
                                    let resp = ui
                                        .text_input(&mut self.proxy_draft)
                                        .placeholder(placeholder)
                                        .w(244)
                                        .response();
                                    if resp.focused()
                                        && let Some(cmd) = edit_cmd
                                    {
                                        apply_input_edit_cmd(ui, &resp, &self.proxy_draft, cmd);
                                    }
                                    if resp.submitted() {
                                        apply_proxy = true;
                                    }
                                    let unchanged = self.proxy_draft.trim() == self.config.proxy;
                                    let clicked = if unchanged {
                                        ui.button("保存").outline().disabled(true).clicked()
                                    } else {
                                        ui.button("保存").primary().clicked()
                                    };
                                    if clicked {
                                        apply_proxy = true;
                                    }
                                });
                            });
                        });
                });
        });

        // 3. Same unified floating footer (44px, Switchblade FOOTER_H)
        ui.container(
            Style::row()
                .w_fill()
                .h(FOOTER_H)
                .px(INSET_OUTER)
                .bg(p.bg)
                .items_center()
                .justify_between(),
        )
        .drag_window()
        .children(|ui| {
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    if footer_action(ui, p, "刷新应用", &[], Some(IconName::Refresh), None) {
                        reload_now = true;
                    }
                    if footer_action(ui, p, "退出", &[], Some(IconName::Power), None) {
                        quit_now = true;
                    }
                });

            if footer_action(ui, p, "返回", &["Esc"], None, None) {
                go_back = true;
            }
        });

        if go_back {
            self.back_to_search();
        } else if apply_draft {
            let draft = self.hotkey_draft.clone();
            self.apply_hotkey(&draft);
        } else if apply_proxy {
            self.apply_proxy(ui.waker());
        } else if check_now {
            self.updater
                .start_check(self.config.proxy.clone(), ui.waker());
        } else if download_now {
            let info = match &self.updater.state {
                UpdateState::Available(info) => Some(info.clone()),
                _ => self.updater.retry_available(),
            };
            if let Some(info) = info {
                self.updater
                    .start_download(info, self.config.proxy.clone(), ui.waker());
            }
        } else if restart_now {
            self.pending_restart = Some(false);
            ui.waker().wake();
        } else if reload_now {
            self.reload_apps();
            self.back_to_search();
        } else if quit_now {
            ui.quit();
        }
    }
}

impl App for Launcher {
    fn update(&mut self, app: &mut AppControl<'_>) {
        let waker = app.waker();

        if !self.tray_tried {
            self.tray_tried = true;
            if let Some(icon) = app_icon() {
                match Tray::new(APP_ID, &icon) {
                    Ok(tray) => {
                        tray.wake_with(waker.clone());
                        tray.set_tooltip("Flint");
                        tray.set_menu(
                            &TrayMenu::new()
                                .item(TrayItem::new("toggle", "打开 Flint"))
                                .item(TrayItem::new("clipboard", "剪贴板历史"))
                                .item(TrayItem::new("settings", "设置…"))
                                .separator()
                                .item(TrayItem::new("reload", "刷新应用"))
                                .item(TrayItem::new("update", "检查更新"))
                                .separator()
                                .item(TrayItem::new("quit", "退出")),
                        );
                        self.tray = Some(tray);
                    }
                    Err(err) => eprintln!("[flint] Tray unavailable: {err}"),
                }
            }
        }

        if !self.checked_on_boot {
            self.checked_on_boot = true;
            self.updater
                .maybe_auto_check(self.config.proxy.clone(), waker.clone());
        }

        self.request_icons(waker.clone());
        self.icons.poll();
        self.clipboard.start_watcher(waker.clone());
        if self.clipboard.poll() {
            self.refilter_clips();
        }

        let auto_mode =
            self.config.update_mode == UpdateMode::Auto && self.updater.supports_silent_auto();
        self.updater.poll(auto_mode, &self.config.proxy, &waker);

        if let Some(start_hidden) = self.pending_restart.take() {
            self.perform_restart(app, start_hidden);
            return;
        }

        if auto_mode
            && matches!(self.updater.state, UpdateState::ReadyToRestart(_))
            && !app.is_window_visible(Window::MAIN)
        {
            self.perform_restart(app, true);
            return;
        }

        let mut toggle = false;
        let mut open_clipboard = false;
        let mut open_settings = false;
        let mut activation_token: Option<String> = None;

        let tray_events: Vec<_> = self.tray.iter().flat_map(Tray::events).collect();
        for event in tray_events {
            match event {
                TrayEvent::Clicked => toggle = true,
                TrayEvent::Menu(id) if id == "toggle" => toggle = true,
                TrayEvent::Menu(id) if id == "clipboard" => open_clipboard = true,
                TrayEvent::Menu(id) if id == "settings" => open_settings = true,
                TrayEvent::Menu(id) if id == "reload" => self.reload_apps(),
                TrayEvent::Menu(id) if id == "update" => {
                    self.updater
                        .start_check(self.config.proxy.clone(), waker.clone());
                    open_settings = true;
                }
                TrayEvent::Menu(id) if id == "quit" => {
                    app.quit();
                    return;
                }
                _ => {}
            }
        }

        if !self.wakers_bound {
            self.wakers_bound = true;
            if let Some(instance) = &self.instance {
                instance.wake_with(waker.clone());
            }
            if let Some(shortcuts) = &self.shortcuts {
                shortcuts.wake_with(waker.clone());
            }
        }

        if let Some(instance) = &self.instance {
            for activation in instance.activations() {
                toggle = true;
                if let Some(tok) = activation.activation_token() {
                    activation_token = Some(tok.to_string());
                }
            }
        }

        if let Some(shortcuts) = &self.shortcuts {
            for event in shortcuts.events() {
                if let Event::Pressed(_) = event {
                    toggle = true;
                }
            }
        }

        if open_settings {
            self.open_settings();
            self.was_focused = false;
            app.focus_window(Window::MAIN);
        } else if open_clipboard {
            self.open_clipboard();
            self.need_place = true;
            self.was_focused = false;
            app.focus_window(Window::MAIN);
        } else if toggle {
            if app.is_window_visible(Window::MAIN) {
                self.clipboard.release_cached_bitmaps();
                self.was_focused = false;
                app.hide_window(Window::MAIN);
            } else {
                self.prepare_show();
                self.updater
                    .maybe_auto_check(self.config.proxy.clone(), app.waker());
                app.focus_window_with_token(Window::MAIN, activation_token.as_deref());
            }
        }

        if app.windows().is_empty() {
            app.quit();
        }
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.place_window(ui);

        let focused = ui.window_focused();
        // Auto-hide on focus loss in palette views (Search & Clipboard), never in Settings.
        if self.view != View::Settings && self.was_focused && !focused {
            self.clipboard.release_cached_bitmaps();
            self.was_focused = false;
            ui.hide_window();
            if self.config.update_mode == UpdateMode::Auto
                && self.updater.supports_silent_auto()
                && matches!(self.updater.state, UpdateState::ReadyToRestart(_))
            {
                ui.waker().wake();
            }
            return;
        }
        self.was_focused = focused;

        if ui.shortcut_pressed(Shortcut::new('q').ctrl()) {
            ui.quit();
            return;
        }
        if ui.shortcut_pressed(Shortcut::new('r').ctrl()) {
            self.reload_apps();
            self.request_icons(ui.waker());
        }
        // Check `ui.input().shortcuts` directly because CPUI 0.4.3's `pastes()` matches Ctrl+V
        // without excluding Shift, causing focused text inputs to claim Ctrl+Shift+V and paste.
        if ui
            .input()
            .shortcuts
            .contains(&Shortcut::new('v').ctrl().shift())
        {
            self.suppress_paste_once = true;
            match self.view {
                View::Clipboard => self.back_to_search(),
                _ => self.open_clipboard(),
            }
        }
        if ui.shortcut_pressed(Shortcut::new(',').ctrl()) {
            match self.view {
                View::Settings => self.back_to_search(),
                _ => self.open_settings(),
            }
        }

        let p = Palette::for_dark(ui.theme().is_dark());
        ui.container(
            Style::column()
                .w_fill()
                .h_fill()
                .p(1)
                .bg(p.bg)
                .border(1, p.border),
        )
        .children(|ui| match self.view {
            View::Search => self.ui_search(ui, p),
            View::Clipboard => self.ui_clipboard(ui, p),
            View::Settings => self.ui_settings(ui, p),
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputEditCmd {
    DeleteWordBack,
    DeleteWordForward,
    ClearToStart,
    SelectAll,
}

fn capture_input_edit_cmd(ui: &mut Ui<'_>) -> Option<InputEditCmd> {
    let has = |sc: Shortcut| ui.input().shortcuts.contains(&sc);

    if has(Shortcut::new(Key::Backspace).ctrl())
        || has(Shortcut::new(Key::Backspace).alt())
        || has(Shortcut::new('w').ctrl())
    {
        ui.take_key(Key::Backspace);
        return Some(InputEditCmd::DeleteWordBack);
    }
    if has(Shortcut::new(Key::Delete).ctrl()) || has(Shortcut::new(Key::Delete).alt()) {
        ui.take_key(Key::Delete);
        return Some(InputEditCmd::DeleteWordForward);
    }
    if has(Shortcut::new('u').ctrl()) {
        return Some(InputEditCmd::ClearToStart);
    }
    if has(Shortcut::new('l').ctrl()) {
        return Some(InputEditCmd::SelectAll);
    }
    None
}

fn apply_input_edit_cmd(
    ui: &mut Ui<'_>,
    input: &cpui::Response,
    text: &str,
    cmd: InputEditCmd,
) -> bool {
    let sel = ui
        .text_selection(input)
        .map(|s| s.range())
        .unwrap_or(text.len()..text.len());
    let start = sel.start.min(text.len());
    let end = sel.end.min(text.len());

    match cmd {
        InputEditCmd::SelectAll => {
            ui.focus(input);
            ui.select_text(input, 0..text.len());
            false
        }
        InputEditCmd::ClearToStart => {
            let del_end = if start != end { end } else { start };
            if del_end == 0 {
                return false;
            }
            ui.replace_text(input, 0..del_end, "");
            true
        }
        InputEditCmd::DeleteWordBack => {
            let range = if start != end {
                start..end
            } else {
                prev_word_boundary(text, start)..start
            };
            if range.is_empty() {
                return false;
            }
            ui.replace_text(input, range, "");
            true
        }
        InputEditCmd::DeleteWordForward => {
            let range = if start != end {
                start..end
            } else {
                end..next_word_boundary(text, end)
            };
            if range.is_empty() {
                return false;
            }
            ui.replace_text(input, range, "");
            true
        }
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn prev_word_boundary(text: &str, pos: usize) -> usize {
    let prefix = &text[..pos.min(text.len())];
    let mut chars = prefix.char_indices().rev().peekable();
    while let Some(&(_, c)) = chars.peek() {
        if is_word_char(c) {
            break;
        }
        chars.next();
    }
    let mut boundary = 0;
    for (idx, c) in chars {
        if !is_word_char(c) {
            boundary = idx + c.len_utf8();
            break;
        }
    }
    boundary
}

fn next_word_boundary(text: &str, pos: usize) -> usize {
    let pos = pos.min(text.len());
    let suffix = &text[pos..];
    let mut chars = suffix.char_indices().peekable();
    while let Some(&(_, c)) = chars.peek() {
        if is_word_char(c) {
            break;
        }
        chars.next();
    }
    for (idx, c) in chars {
        if !is_word_char(c) {
            return pos + idx;
        }
    }
    text.len()
}

fn load_all_entries() -> Vec<AppEntry> {
    let mut entries = load_apps();
    entries.push(AppEntry {
        id: BUILTIN_CLIPBOARD_ID.to_string(),
        name: "剪贴板历史".to_string(),
        subtitle: "搜索并复用最近复制的文本与图片".to_string(),
        bin_name: "clipboard".to_string(),
        icon_name: None,
        startup_wm_class: None,
        exec: Vec::new(),
        working_dir: None,
        terminal: false,
        name_key: "剪贴板历史 剪贴板 jiantiebanlishi jiantieban jtb".to_string(),
        cmd_key: "clipboard clip cb history".to_string(),
        sub_key: "搜索并复用最近复制的文本与图片".to_string(),
    });
    entries.sort_by_key(|a| a.name.to_lowercase());
    entries
}

fn search_input_theme(ui: &Ui<'_>) -> Theme {
    let mut t = ui.theme();
    // `TextInput::large()` renders at `theme.font_size + 1.0` -> 16.0px (visually balanced for CJK).
    t.font_size = TYPE_HEADER - 1.0;
    t
}

/// Winc-aligned Settings control proportions (`SETTINGS_CONTROL_H = 28px`, 13px control text,
/// preserving CPUI `Size::Medium` horizontal padding of 10px for inputs/segments and 14px for buttons).
fn settings_ctrl_theme(ui: &Ui<'_>) -> Theme {
    let mut t = ui.theme();
    t.control_height = 28.0;
    t.font_size = 13.0;
    t
}

fn update_progress_button(
    ui: &mut Ui<'_>,
    p: &Palette,
    width: f32,
    height: f32,
    pct: u8,
    label: &str,
    tip: &str,
) {
    let t = ui.theme();
    let fill_w = ((width - 2.0) * f32::from(pct.min(100)) / 100.0).max(0.0);
    let fill_col = t.accent.alpha(if t.is_dark() { 0.34 } else { 0.18 });
    let (_, resp) = ui
        .container(
            Style::stack()
                .w(width)
                .h(height)
                .rounded(t.radius)
                .bg(t.surface)
                .border(1, t.accent.alpha(if t.is_dark() { 0.48 } else { 0.38 }))
                .overflow_hidden(),
        )
        .children_with_response(|ui| {
            if fill_w > 0.5 {
                ui.container(Style::row().w(fill_w).h_fill().bg(fill_col))
                    .children(|_| {});
            }
            ui.container(
                Style::row()
                    .w_fill()
                    .h_fill()
                    .items_center()
                    .justify_center(),
            )
            .children(|ui| {
                ui.text(label)
                    .text_size(t.font_size)
                    .font_medium()
                    .text_color(p.accent);
            });
        });
    if resp.hovered() {
        ui.tooltip(&resp, tip);
    }
}

fn footer_update_pill(
    ui: &mut Ui<'_>,
    p: &Palette,
    label: &str,
    icon: IconName,
    solid: bool,
    tip: &str,
) -> bool {
    let t = ui.theme();
    let (bg, hover_bg, border, fg) = if solid {
        (t.accent, t.accent_hover, t.accent, t.accent_foreground)
    } else {
        (
            t.accent.alpha(if t.is_dark() { 0.18 } else { 0.10 }),
            t.accent.alpha(if t.is_dark() { 0.28 } else { 0.18 }),
            t.accent.alpha(if t.is_dark() { 0.42 } else { 0.32 }),
            p.accent,
        )
    };
    let (_, resp) = ui
        .container(
            Style::row()
                .h(24)
                .px(9)
                .gap(5)
                .rounded(6)
                .bg(bg)
                .border(1, border)
                .items_center(),
        )
        .hover(move |s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.icon(icon).size(12).text_color(fg);
            ui.text(label)
                .text_size(TYPE_META)
                .font_medium()
                .text_color(fg);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
        ui.tooltip(&resp, tip);
    }
    resp.clicked()
}

fn footer_retry_pill(ui: &mut Ui<'_>, p: &Palette, err: &str) -> bool {
    let dark = ui.theme().is_dark();
    let bg = p.danger.alpha(if dark { 0.16 } else { 0.10 });
    let hover_bg = p.danger.alpha(if dark { 0.26 } else { 0.18 });
    let border = p.danger.alpha(if dark { 0.42 } else { 0.32 });
    let (_, resp) = ui
        .container(
            Style::row()
                .h(24)
                .px(9)
                .gap(5)
                .rounded(6)
                .bg(bg)
                .border(1, border)
                .items_center(),
        )
        .hover(move |s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.text("重试更新")
                .text_size(TYPE_META)
                .font_medium()
                .text_color(p.danger);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
        ui.tooltip(&resp, err);
    }
    resp.clicked()
}

fn card_row(ui: &mut Ui<'_>, label: &str, control: impl FnOnce(&mut Ui<'_>)) {
    ui.container(Style::row().w_fill().h(44).items_center().justify_between())
        .children(|ui| {
            ui.text(label).text_size(TYPE_ROW);
            ui.container(Style::row().gap(8).items_center())
                .children(control);
        });
}

fn inset_divider(ui: &mut Ui<'_>, p: &Palette) {
    ui.container(Style::row().w_fill().h(1).bg(p.divider))
        .children(|_| {});
}

fn render_highlighted_code(ui: &mut Ui<'_>, p: &Palette, code: &str) {
    ui.rich_text::<()>(|t| {
        let bytes = code.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let ch = code[i..].chars().next().unwrap();
            // Line comment `// ...` or `# ...` (not inside word)
            if code[i..].starts_with("//")
                || (ch == '#' && (i == 0 || bytes[i - 1] == b'\n' || bytes[i - 1] == b' '))
            {
                let end = code[i..].find('\n').map_or(bytes.len(), |n| i + n);
                t.text(&code[i..end]).mono().text_color(p.syn_comment);
                i = end;
                continue;
            }
            // Quoted string `"..."` or `'...'`
            if ch == '"' || ch == '\'' {
                let quote = ch;
                let mut end = i + ch.len_utf8();
                let mut escaped = false;
                while end < bytes.len() {
                    let c = code[end..].chars().next().unwrap();
                    end += c.len_utf8();
                    if escaped {
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == quote || c == '\n' {
                        break;
                    }
                }
                t.text(&code[i..end]).mono().text_color(p.syn_str);
                i = end;
                continue;
            }
            // Identifier / keyword / type
            if ch.is_ascii_alphabetic() || ch == '_' {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let word = &code[start..i];
                let color = if is_code_keyword(word) {
                    p.syn_kw
                } else if is_code_type(word) {
                    p.syn_type
                } else {
                    p.text
                };
                t.text(word).mono().text_color(color);
                continue;
            }
            // Number literal
            if ch.is_ascii_digit() {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
                {
                    i += 1;
                }
                t.text(&code[start..i]).mono().text_color(p.syn_num);
                continue;
            }
            // Run of non-token punctuation / whitespace
            let start = i;
            i += ch.len_utf8();
            while i < bytes.len() {
                let next = code[i..].chars().next().unwrap();
                if next.is_ascii_alphanumeric()
                    || next == '_'
                    || next == '"'
                    || next == '\''
                    || next == '#'
                    || code[i..].starts_with("//")
                {
                    break;
                }
                i += next.len_utf8();
            }
            t.text(&code[start..i]).mono().text_color(p.text);
        }
    })
    .w_fill()
    .text_size(12.0)
    .line_height(19);
}

fn is_code_keyword(word: &str) -> bool {
    matches!(
        word,
        "fn" | "let"
            | "mut"
            | "pub"
            | "const"
            | "static"
            | "struct"
            | "enum"
            | "impl"
            | "trait"
            | "type"
            | "use"
            | "mod"
            | "if"
            | "else"
            | "match"
            | "for"
            | "while"
            | "loop"
            | "return"
            | "break"
            | "continue"
            | "async"
            | "await"
            | "in"
            | "as"
            | "where"
            | "def"
            | "class"
            | "import"
            | "from"
            | "function"
            | "var"
            | "export"
            | "SELECT"
            | "FROM"
            | "WHERE"
            | "ORDER"
            | "BY"
            | "LIMIT"
            | "JOIN"
            | "AND"
            | "OR"
    )
}

fn is_code_type(word: &str) -> bool {
    matches!(
        word,
        "u8" | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "f32"
            | "f64"
            | "bool"
            | "char"
            | "str"
            | "String"
            | "Vec"
            | "Option"
            | "Result"
            | "Self"
            | "true"
            | "false"
            | "None"
            | "Some"
            | "Ok"
            | "Err"
    )
}

/// Centered full-panel empty state modeled after Switchblade (`clipboard-empty-dark.png`)
/// with Winc card badge (`44×44, r=8`) + title + muted helper copy.
fn empty_state(ui: &mut Ui<'_>, p: &Palette, icon: IconName, title: &str, hint: &str) {
    ui.container(
        Style::column()
            .w_fill()
            .h_fill()
            .gap(10)
            .pb(12)
            .items_center()
            .justify_center(),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .w(44)
                .h(44)
                .rounded(8)
                .bg(p.settings_card)
                .border(1, p.border)
                .items_center()
                .justify_center(),
        )
        .children(|ui| {
            ui.icon(icon).size(20).text_color(p.text_muted);
        });

        ui.container(Style::column().gap(4).items_center())
            .children(|ui| {
                ui.text(title)
                    .text_size(TYPE_ROW)
                    .font_medium()
                    .text_color(p.text);
                ui.text(hint).text_size(TYPE_META).text_color(p.text_muted);
            });
    });
}

fn clip_meta_row(ui: &mut Ui<'_>, p: &Palette, label: &str, value: &str) {
    ui.container(Style::row().w_fill().items_center().justify_between())
        .children(|ui| {
            ui.text(label).text_size(TYPE_META).text_color(p.text_muted);
            ui.text(value).text_size(TYPE_META).text_color(p.text);
        });
}

/// Keycap chip matching CPUI `ui.kbd` geometry (`r = 4`, crisp 1px rim, UI sans 11px).
fn keycap(ui: &mut Ui<'_>, p: &Palette, key: &str) {
    let single_glyph = key.chars().count() == 1;
    let mut box_style = Style::row()
        .h(20)
        .rounded(4)
        .items_center()
        .justify_center()
        .bg(p.kbd_bg)
        .border(1, p.border);
    if single_glyph {
        box_style = box_style.w(20);
    } else {
        box_style = box_style.px(6);
    }
    // Optical lift for baseline-anchored punctuation like `,` inside a square keycap.
    if key == "," || key == "." {
        box_style = box_style.pb(3);
    }
    ui.container(box_style).children(|ui| {
        ui.text(key).text_size(TYPE_MICRO).text_color(p.text_muted);
    });
}

fn footer_action(
    ui: &mut Ui<'_>,
    p: &Palette,
    label: &str,
    keys: &[&str],
    icon: Option<IconName>,
    text_color: Option<Color>,
) -> bool {
    let emphasized = text_color.is_some();
    let color = text_color.unwrap_or(p.text_muted);
    let (_, resp) = ui
        .container(
            Style::row()
                .h(28)
                .px(PAD_INNER)
                .gap(6)
                .rounded(7)
                .items_center()
                .justify_center(),
        )
        .hover(|s| s.bg(p.pill_hover))
        .children_with_response(|ui| {
            if let Some(ic) = icon {
                ui.icon(ic).size(13).text_color(color);
            }
            let t = ui.text(label).text_size(TYPE_META).text_color(color);
            if emphasized {
                t.font_medium();
            } else {
                drop(t);
            }
            if !keys.is_empty() {
                ui.container(Style::row().gap(3).items_center())
                    .children(|ui| {
                        for &k in keys {
                            keycap(ui, p, k);
                        }
                    });
            }
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn parse_global_hotkey(raw: &str) -> Option<Shortcut> {
    let sc = Shortcut::parse(raw.trim())?;
    let is_fn_key = matches!(
        sc.key,
        KeyCode::Named(
            Key::F1
                | Key::F2
                | Key::F3
                | Key::F4
                | Key::F5
                | Key::F6
                | Key::F7
                | Key::F8
                | Key::F9
                | Key::F10
                | Key::F11
                | Key::F12
        )
    );
    if is_fn_key || sc.mods.ctrl || sc.mods.alt || sc.mods.cmd {
        Some(sc)
    } else {
        None
    }
}

fn app_initial(name: &str) -> String {
    name.chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "·".to_string())
}

fn flint_themes() -> (Theme, Theme) {
    let mut light = Theme::light()
        .with_accent(Color::hex(0x2b66d2))
        .with_font_size(14.0);
    light.background = Palette::LIGHT.bg;
    light.foreground = Palette::LIGHT.text;
    light.surface = Color::hex(0xffffff);
    light.muted = Color::hex(0xe6e8ee);
    light.muted_foreground = Palette::LIGHT.text_muted;
    light.secondary = Color::hex(0xeeeff3);
    light.secondary_foreground = Palette::LIGHT.text;
    light.border = Color::hex(0xd9dce2);
    light.border_strong = Color::hex(0xcbd0d9);
    light.accent_foreground = Color::hex(0xffffff);
    light.danger = Palette::LIGHT.danger;
    light.success = Palette::LIGHT.success;

    let mut dark = Theme::dark()
        .with_accent(Color::hex(0x3f78d8))
        .with_font_size(14.0);
    dark.background = Palette::DARK.bg;
    dark.foreground = Palette::DARK.text;
    dark.surface = Color::hex(0x232934);
    // Keep `muted` slightly lighter than `surface` (matching CPUI's `Theme::dark`) so Outline
    // and Ghost buttons lift on hover instead of darkening; Segmented overrides its track locally.
    dark.muted = Color::hex(0x2c3341);
    dark.muted_foreground = Palette::DARK.text_muted;
    dark.secondary = Color::hex(0x232934);
    dark.secondary_foreground = Palette::DARK.text;
    dark.border = Color::hex(0x38404f);
    dark.border_strong = Color::hex(0x4d576b);
    dark.accent_foreground = Color::hex(0xffffff);
    dark.danger = Palette::DARK.danger;
    dark.success = Palette::DARK.success;
    dark.disabled_opacity = 0.62;

    (light, dark)
}

/// Font configuration aligned with Winc (`appearance.rs::font_set`):
/// leave `fonts.ui` empty by default so `cpui-render` uses the full Linux fontconfig
/// `sans-serif:lang=zh-cn` chain (identical to Winc on the same machine), and only override
/// when the user explicitly sets `font` in `config.toml` or `FLINT_FONT`.
fn flint_fonts(custom_font: &str) -> FontSet {
    let mut fonts = FontSet::default();
    let env_font = std::env::var("FLINT_FONT").unwrap_or_default();
    let chosen = if !env_font.trim().is_empty() {
        env_font.trim()
    } else {
        custom_font.trim()
    };
    if !chosen.is_empty() {
        for part in chosen.split(',') {
            let name = part.trim();
            if !name.is_empty() {
                fonts.ui.push(FontSpec::Name(name.to_string()));
            }
        }
    }
    fonts.cjk_language = (!cfg!(test)).then(|| "zh-cn".to_string());
    fonts
}

fn print_font_diagnostics(config: &AppConfig) {
    println!("flint {CURRENT_VERSION} font diagnostics");
    println!(
        "  config.font: {}",
        if config.font.trim().is_empty() {
            "(default -> fontconfig / system)"
        } else {
            config.font.trim()
        }
    );
    #[cfg(target_os = "linux")]
    {
        for pattern in [
            "sans-serif",
            "sans-serif:lang=zh-cn",
            "Source Han Sans CN",
            "PingFang SC",
        ] {
            let out = std::process::Command::new("fc-match")
                .args(["-f", "%{family} | %{style} | %{file}\n", pattern])
                .output();
            match out {
                Ok(o) if o.status.success() => {
                    println!(
                        "  fc-match {pattern}: {}",
                        String::from_utf8_lossy(&o.stdout).trim()
                    );
                }
                _ => println!("  fc-match {pattern}: (unavailable)"),
            }
        }
    }
}

fn app_icon() -> Option<Bitmap> {
    Bitmap::from_png(ICON_PNG).ok()
}

fn window_options(start_hidden: bool, config: &AppConfig) -> Options {
    let (light, dark) = flint_themes();
    let mut opts = Options::new("Flint")
        .app_id(APP_ID)
        .size(PANEL_W, PANEL_H)
        .centered()
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(!start_hidden)
        .appearance(config.theme.into())
        .themes(light, dark)
        .fonts(flint_fonts(&config.font));
    if let Some(icon) = app_icon() {
        opts = opts.icon(icon);
    }
    opts
}

#[cfg(target_os = "linux")]
fn bypass_cpui_x11_xim_bug() {
    let orig = std::env::var("XMODIFIERS").ok();
    apps::save_original_xmodifiers(orig);
    // SAFETY: called at the very start of `main` before spawning any threads.
    unsafe {
        std::env::set_var("XMODIFIERS", "@im=none");
    }
}

fn main() -> Result<(), cpui::Error> {
    #[cfg(target_os = "linux")]
    bypass_cpui_x11_xim_bug();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("flint {CURRENT_VERSION}");
        return Ok(());
    }
    if args.iter().any(|a| a == "--fonts") {
        let config = AppConfig::load();
        print_font_diagnostics(&config);
        return Ok(());
    }
    if args.iter().any(|a| a == "--install") {
        if let Err(err) = install::run_user_install() {
            eprintln!("[flint] {err}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--uninstall") {
        install::run_user_uninstall();
        return Ok(());
    }

    let start_hidden = args.iter().any(|a| a == "--hidden");

    let instance = match SingleInstance::acquire(APP_ID) {
        Ok(Acquired::Held(inst)) => Some(inst),
        Ok(Acquired::Forwarded) => return Ok(()),
        Err(err) => {
            eprintln!("[flint] SingleInstance unavailable: {err}");
            None
        }
    };

    let config = AppConfig::load();
    let opts = window_options(start_hidden, &config);
    let shortcuts = match GlobalShortcuts::new(APP_ID) {
        Ok(gs) => Some(gs),
        Err(err) => {
            eprintln!("[flint] GlobalShortcuts unavailable: {err}");
            None
        }
    };

    let res = cpui::run(opts, Launcher::new(instance, shortcuts, config));
    updater::relaunch_after_exit();
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{Context, Input, Offscreen};

    #[test]
    fn search_input_accepts_typing_and_filters() {
        let demo_apps = vec![
            AppEntry {
                id: "google-chrome".into(),
                name: "Google Chrome".into(),
                subtitle: "Web Browser".into(),
                bin_name: "google-chrome".into(),
                icon_name: None,
                startup_wm_class: Some("Google-chrome".into()),
                exec: vec!["google-chrome".into()],
                working_dir: None,
                terminal: false,
                name_key: "Google Chrome".into(),
                cmd_key: "google-chrome".into(),
                sub_key: "Web Browser".into(),
            },
            AppEntry {
                id: "wechat".into(),
                name: "微信 WeChat".into(),
                subtitle: "即时通讯".into(),
                bin_name: "wechat".into(),
                icon_name: None,
                startup_wm_class: Some("wechat".into()),
                exec: vec!["wechat".into()],
                working_dir: None,
                terminal: false,
                name_key: "微信 WeChat weixin wx".into(),
                cmd_key: "wechat".into(),
                sub_key: "即时通讯".into(),
            },
            AppEntry {
                id: "noisy-desc".into(),
                name: "System Monitor".into(),
                subtitle: "Check Google Chrome memory usage".into(),
                bin_name: "htop".into(),
                icon_name: None,
                startup_wm_class: None,
                exec: vec!["htop".into()],
                working_dir: None,
                terminal: false,
                name_key: "System Monitor".into(),
                cmd_key: "htop".into(),
                sub_key: "Check Google Chrome memory usage".into(),
            },
        ];

        let mut app = Launcher {
            instance: None,
            shortcuts: None,
            wakers_bound: true,
            tray: None,
            tray_tried: true,
            registered_hotkey: None,
            hotkey_status: HotkeyStatus::Active,
            config: AppConfig::default(),
            autostart: false,
            hotkey_draft: "alt-space".into(),
            hotkey_error: None,
            proxy_draft: String::new(),
            proxy_summary: None,
            updater: Updater::new(InstallKind::UserWritable),
            checked_on_boot: true,
            pending_restart: None,
            view: View::Search,
            apps: demo_apps,
            icons: icons::IconLoader::new(),
            icons_requested: true,
            running_xids: HashMap::new(),
            clipboard: ClipboardStore::from_items_for_test(Vec::new()),
            clip_query: String::new(),
            clip_filter: ClipFilter::All,
            clip_results: Vec::new(),
            clip_selected: 0,
            clip_need_focus: false,
            clip_need_scroll: false,
            history: History::default(),
            matcher: Matcher::new(Config::DEFAULT),
            query: String::new(),
            results: vec![(0, MatchOrigin::Name), (1, MatchOrigin::Name)],
            selected: 0,
            need_focus: true,
            need_scroll: false,
            need_place: false,
            last_auto_pos: None,
            hover_armed: true,
            hover_anchor: None,
            was_focused: false,
            suppress_paste_once: false,
        };

        let mut target = Offscreen::new(PANEL_W, PANEL_H, 1.0).expect("offscreen");
        let (light, dark) = flint_themes();
        let mut ctx = Context::new(dark);
        ctx.set_themes(light, dark);
        ctx.set_window_focused(true);

        ctx.frame(&mut target, &mut app);
        ctx.input = Input::default();
        ctx.input.text.push_str("wx");
        ctx.frame(&mut target, &mut app);

        assert_eq!(app.query, "wx");
        assert_eq!(app.results, vec![(1, MatchOrigin::Name)]);

        // Title match must outrank description-only match and tag its match origin accurately.
        app.query = "chrome".into();
        app.refilter();
        assert_eq!(app.results.first().copied(), Some((0, MatchOrigin::Name)));
        assert_eq!(app.results.get(1).copied(), Some((2, MatchOrigin::Sub)));

        // Command-only match tags MatchOrigin::Cmd.
        app.query = "htop".into();
        app.refilter();
        assert_eq!(app.results, vec![(2, MatchOrigin::Cmd)]);

        // Multi-token cross-field query ("wechat 通讯") still matches.
        app.query = "wechat 通讯".into();
        app.refilter();
        assert_eq!(app.results, vec![(1, MatchOrigin::Sub)]);
    }

    #[test]
    fn ctrl_backspace_deletes_previous_word() {
        assert_eq!(prev_word_boundary("google chrome", 13), 7);
        assert_eq!(prev_word_boundary("google chrome  ", 15), 7);
        assert_eq!(prev_word_boundary("google-chrome", 13), 7);
        assert_eq!(prev_word_boundary("google", 6), 0);
        assert_eq!(next_word_boundary("google chrome", 0), 6);
        assert_eq!(next_word_boundary("google chrome", 6), 13);

        let mut app = Launcher {
            instance: None,
            shortcuts: None,
            wakers_bound: true,
            tray: None,
            tray_tried: true,
            registered_hotkey: None,
            hotkey_status: HotkeyStatus::Active,
            config: AppConfig::default(),
            autostart: false,
            hotkey_draft: "alt-space".into(),
            hotkey_error: None,
            proxy_draft: String::new(),
            proxy_summary: None,
            updater: Updater::new(InstallKind::UserWritable),
            checked_on_boot: true,
            pending_restart: None,
            view: View::Search,
            apps: Vec::new(),
            icons: icons::IconLoader::new(),
            icons_requested: true,
            running_xids: HashMap::new(),
            clipboard: ClipboardStore::from_items_for_test(Vec::new()),
            clip_query: String::new(),
            clip_filter: ClipFilter::All,
            clip_results: Vec::new(),
            clip_selected: 0,
            clip_need_focus: false,
            clip_need_scroll: false,
            history: History::default(),
            matcher: Matcher::new(Config::DEFAULT),
            query: "google chrome".into(),
            results: Vec::new(),
            selected: 0,
            need_focus: true,
            need_scroll: false,
            need_place: false,
            last_auto_pos: None,
            hover_armed: true,
            hover_anchor: None,
            was_focused: false,
            suppress_paste_once: false,
        };

        let mut target = Offscreen::new(PANEL_W, PANEL_H, 1.0).expect("offscreen");
        let (light, dark) = flint_themes();
        let mut ctx = Context::new(dark);
        ctx.set_themes(light, dark);
        ctx.set_window_focused(true);
        ctx.frame(&mut target, &mut app);

        ctx.input = Input::default();
        ctx.input
            .push_shortcut(Shortcut::new(Key::Backspace).ctrl());
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.query, "google ");

        ctx.input = Input::default();
        ctx.input.push_shortcut(Shortcut::new('w').ctrl());
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.query, "");

        ctx.input = Input::default();
        ctx.input.text.push_str("hello world");
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.query, "hello world");

        ctx.input = Input::default();
        ctx.input.push_shortcut(Shortcut::new('u').ctrl());
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.query, "");

        // Ctrl+Shift+V switches to clipboard even while search input is focused and suppresses leaked paste.
        ctx.input = Input::default();
        ctx.input.push_shortcut(Shortcut::new('v').ctrl().shift());
        ctx.input.text.push_str("pasted-clipboard-text");
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.view, View::Clipboard);
        assert_eq!(app.clip_query, "");

        // Shift+Tab cycles filters backward; Tab cycles forward.
        ctx.input = Input::default();
        ctx.input.shift = true;
        ctx.input.keys.push(Key::Tab);
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.clip_filter, ClipFilter::Images);

        // Backspace on an empty clipboard query returns to Search (Switchblade `app_back.blood`).
        ctx.input = Input::default();
        ctx.input.keys.push(Key::Backspace);
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.view, View::Search);
    }

    #[test]
    fn global_hotkey_requires_modifier_except_fn_keys() {
        assert!(parse_global_hotkey("alt-space").is_some());
        assert!(parse_global_hotkey("ctrl-shift-k").is_some());
        assert!(parse_global_hotkey("f12").is_some());
        assert!(parse_global_hotkey("a").is_none());
        assert!(parse_global_hotkey("space").is_none());
        assert!(parse_global_hotkey("shift-a").is_none());
    }

    #[test]
    #[ignore]
    fn export_assets_and_previews() {
        use resvg::tiny_skia::{IntSize, Pixmap, PixmapPaint, Transform};

        // 1. Rasterize assets/flint.svg -> assets/flint-64.png and legibility sheet (16/22/32/64px)
        let svg_bytes = std::fs::read("assets/flint.svg").expect("read flint.svg");
        let opt = resvg::usvg::Options::default();
        let resolvers = resvg::usvg::Resolvers::default();
        let tree = resvg::usvg::Tree::from_data(&svg_bytes, &opt, &resolvers).expect("parse svg");

        let render_svg = |sz: u32| -> Pixmap {
            let mut pm = Pixmap::new(sz, sz).unwrap();
            let s = sz as f32 / tree.size().width();
            resvg::render(&tree, Transform::from_scale(s, s), &mut pm.as_mut());
            pm
        };
        render_svg(64)
            .save_png("assets/flint-64.png")
            .expect("save flint-64.png");

        // Build 2x crisp preview sheet on light taskbar (#d5d6d8) & dark taskbar (#18191d)
        let mut sheet = Pixmap::new(420, 180).unwrap();
        let sizes = [16u32, 22, 32, 64];
        for (row, (r, g, b)) in [(213u8, 214, 216), (24u8, 25, 29)].iter().enumerate() {
            let y0 = (row as u32) * 90;
            for y in y0..(y0 + 90) {
                for x in 0..420 {
                    let i = ((y * 420 + x) * 4) as usize;
                    sheet.data_mut()[i] = *r;
                    sheet.data_mut()[i + 1] = *g;
                    sheet.data_mut()[i + 2] = *b;
                    sheet.data_mut()[i + 3] = 255;
                }
            }
            let mut x = 28i32;
            for &sz in &sizes {
                let icon = render_svg(sz);
                let y = y0 as i32 + (90 - sz as i32) / 2;
                sheet.draw_pixmap(
                    x,
                    y,
                    icon.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                x += sz as i32 + 36;
            }
        }
        if let Ok(sheet_path) = std::env::var("FLINT_ICON_SHEET") {
            if let Some(parent) = std::path::Path::new(&sheet_path).parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            sheet.save_png(sheet_path).expect("save icon sheet");
        }

        // 2. Render 2x dark & light screenshots of Search, Clipboard, and Settings
        let save_snap = |target: &Offscreen, path: &str| {
            let snap = target.snapshot();
            let mut rgba = Vec::with_capacity(snap.pixels.len() * 4);
            for &px in &snap.pixels {
                rgba.push(((px >> 16) & 0xff) as u8);
                rgba.push(((px >> 8) & 0xff) as u8);
                rgba.push((px & 0xff) as u8);
                rgba.push(255);
            }
            let pm = Pixmap::from_vec(rgba, IntSize::from_wh(snap.width, snap.height).unwrap())
                .expect("pixmap");
            pm.save_png(path).expect("save png");
        };

        let make_app = |view: View| -> Launcher {
            let demo_apps = vec![
                AppEntry {
                    id: "google-chrome".into(),
                    name: "Google Chrome".into(),
                    subtitle: "Web Browser".into(),
                    bin_name: "google-chrome".into(),
                    icon_name: None,
                    startup_wm_class: None,
                    exec: vec!["google-chrome".into()],
                    working_dir: None,
                    terminal: false,
                    name_key: "Google Chrome".into(),
                    cmd_key: "google-chrome".into(),
                    sub_key: "Web Browser".into(),
                },
                AppEntry {
                    id: "winc".into(),
                    name: "Winc".into(),
                    subtitle: "CPU-rendered code editor".into(),
                    bin_name: "winc".into(),
                    icon_name: None,
                    startup_wm_class: None,
                    exec: vec!["winc".into()],
                    working_dir: None,
                    terminal: false,
                    name_key: "Winc".into(),
                    cmd_key: "winc".into(),
                    sub_key: "CPU-rendered code editor".into(),
                },
                AppEntry {
                    id: "wechat".into(),
                    name: "微信 WeChat".into(),
                    subtitle: "即时通讯".into(),
                    bin_name: "wechat".into(),
                    icon_name: None,
                    startup_wm_class: None,
                    exec: vec!["wechat".into()],
                    working_dir: None,
                    terminal: false,
                    name_key: "微信 WeChat weixin wx".into(),
                    cmd_key: "wechat".into(),
                    sub_key: "即时通讯".into(),
                },
                AppEntry {
                    id: "terminal".into(),
                    name: "终端 Terminal".into(),
                    subtitle: "命令行终端".into(),
                    bin_name: "gnome-terminal".into(),
                    icon_name: None,
                    startup_wm_class: None,
                    exec: vec!["gnome-terminal".into()],
                    working_dir: None,
                    terminal: true,
                    name_key: "终端 Terminal zhongduan zd".into(),
                    cmd_key: "gnome-terminal".into(),
                    sub_key: "命令行终端".into(),
                },
                AppEntry {
                    id: "vscode".into(),
                    name: "Visual Studio Code".into(),
                    subtitle: "Code Editing".into(),
                    bin_name: "code".into(),
                    icon_name: None,
                    startup_wm_class: None,
                    exec: vec!["code".into()],
                    working_dir: None,
                    terminal: false,
                    name_key: "Visual Studio Code".into(),
                    cmd_key: "code".into(),
                    sub_key: "Code Editing".into(),
                },
                AppEntry {
                    id: "files".into(),
                    name: "文件管理器".into(),
                    subtitle: "浏览本地与网络文件".into(),
                    bin_name: "nautilus".into(),
                    icon_name: None,
                    startup_wm_class: None,
                    exec: vec!["nautilus".into()],
                    working_dir: None,
                    terminal: false,
                    name_key: "文件管理器 wenjianguanliqi wjglq".into(),
                    cmd_key: "nautilus".into(),
                    sub_key: "浏览本地与网络文件".into(),
                },
                AppEntry {
                    id: "firefox".into(),
                    name: "Firefox".into(),
                    subtitle: "Mozilla Firefox".into(),
                    bin_name: "firefox".into(),
                    icon_name: None,
                    startup_wm_class: None,
                    exec: vec!["firefox".into()],
                    working_dir: None,
                    terminal: false,
                    name_key: "Firefox".into(),
                    cmd_key: "firefox".into(),
                    sub_key: "Mozilla Firefox".into(),
                },
                AppEntry {
                    id: "settings".into(),
                    name: "系统设置".into(),
                    subtitle: "显示、网络、键盘与快捷键".into(),
                    bin_name: "gnome-control-center".into(),
                    icon_name: None,
                    startup_wm_class: None,
                    exec: vec!["gnome-control-center".into()],
                    working_dir: None,
                    terminal: false,
                    name_key: "系统设置 xitongshezhi xtsz".into(),
                    cmd_key: "gnome-control-center".into(),
                    sub_key: "显示、网络、键盘与快捷键".into(),
                },
                AppEntry {
                    id: "obs".into(),
                    name: "OBS Studio".into(),
                    subtitle: "录屏与推流".into(),
                    bin_name: "obs".into(),
                    icon_name: None,
                    startup_wm_class: None,
                    exec: vec!["obs".into()],
                    working_dir: None,
                    terminal: false,
                    name_key: "OBS Studio".into(),
                    cmd_key: "obs".into(),
                    sub_key: "录屏与推流".into(),
                },
                AppEntry {
                    id: "gimp".into(),
                    name: "GIMP".into(),
                    subtitle: "图像编辑器".into(),
                    bin_name: "gimp".into(),
                    icon_name: None,
                    startup_wm_class: None,
                    exec: vec!["gimp".into()],
                    working_dir: None,
                    terminal: false,
                    name_key: "GIMP".into(),
                    cmd_key: "gimp".into(),
                    sub_key: "图像编辑器".into(),
                },
            ];

            let mut running = HashMap::new();
            running.insert("google-chrome".into(), 1);
            running.insert("winc".into(), 2);

            let mut clip_store = ClipboardStore::from_items_for_test(Vec::new());
            clip_store.record_text("fc-match sans-serif:lang=zh-cn".into());
            clip_store.record_text("SELECT id, name, updated_at FROM builds LIMIT 20;".into());
            clip_store.record_text("https://github.com/DEEIX-AI/cpui".into());
            clip_store.record_text("http://127.0.0.1:7897 代理地址备忘".into());
            clip_store.record_text("git log --oneline --graph --decorate -n 20".into());
            clip_store.record_text("下午三点半在 402 会议室同步一下云桌面构建方案".into());
            clip_store.record_text(
                "curl -fsSL https://raw.githubusercontent.com/wheelshed/flint/main/install.sh | sh"
                    .into(),
            );
            clip_store.record_text("https://github.com/wheelshed/flint/releases/latest".into());
            clip_store.record_text(
                "fn clamp_u64(v: u64, lo: u64, hi: u64) -> u64 {\n    if v < lo { lo } else if v > hi { hi } else { v }\n}".into(),
            );
            if let Some(first) = clip_store.items.first().map(|i| i.id) {
                clip_store.toggle_pin(first);
            }

            let mut updater = Updater::new(InstallKind::UserWritable);
            updater.state = UpdateState::UpToDate;

            let mut app = Launcher {
                instance: None,
                shortcuts: None,
                wakers_bound: true,
                tray: None,
                tray_tried: true,
                registered_hotkey: None,
                hotkey_status: HotkeyStatus::Active,
                config: AppConfig {
                    theme: ThemeMode::Dark,
                    ..AppConfig::default()
                },
                autostart: true,
                hotkey_draft: "alt-space".into(),
                hotkey_error: None,
                proxy_draft: String::new(),
                proxy_summary: Some("系统代理 · http://127.0.0.1:7897".into()),
                updater,
                checked_on_boot: true,
                pending_restart: None,
                view,
                apps: demo_apps,
                icons: icons::IconLoader::new(),
                icons_requested: true,
                running_xids: running,
                clipboard: clip_store,
                clip_query: String::new(),
                clip_filter: ClipFilter::All,
                clip_results: Vec::new(),
                clip_selected: 0,
                clip_need_focus: view == View::Clipboard,
                clip_need_scroll: false,
                history: History::default(),
                matcher: Matcher::new(Config::DEFAULT),
                query: String::new(),
                results: (0..10).map(|i| (i, MatchOrigin::Name)).collect(),
                selected: 1,
                need_focus: view == View::Search,
                need_scroll: false,
                need_place: false,
                last_auto_pos: None,
                hover_armed: false,
                hover_anchor: None,
                was_focused: false,
                suppress_paste_once: false,
            };
            app.refilter_clips();
            app
        };

        for (dark, suffix) in [(true, "dark"), (false, "light")] {
            for (view, name) in [
                (View::Search, "search"),
                (View::Clipboard, "clipboard"),
                (View::Settings, "settings"),
            ] {
                let mut app = make_app(view);
                app.config.theme = if dark {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                };
                let (light, dark_theme) = flint_themes();
                let mut target =
                    Offscreen::with_fonts(PANEL_W, PANEL_H, 2.0, &flint_fonts("")).expect("off");
                let mut ctx = Context::new(if dark { dark_theme } else { light });
                ctx.set_themes(light, dark_theme);
                ctx.set_appearance(if dark {
                    cpui::Appearance::Dark
                } else {
                    cpui::Appearance::Light
                });
                ctx.set_window_focused(true);
                ctx.frame(&mut target, &mut app);
                ctx.frame(&mut target, &mut app);
                save_snap(&target, &format!("assets/{name}-{suffix}.png"));

                if let Ok(extra_dir) = std::env::var("FLINT_EXTRA_PREVIEWS") {
                    let _ = std::fs::create_dir_all(&extra_dir);
                    let mut target_1x =
                        Offscreen::with_fonts(PANEL_W, PANEL_H, 1.0, &flint_fonts("")).expect("1x");
                    ctx.frame(&mut target_1x, &mut app);
                    save_snap(&target_1x, &format!("{extra_dir}/{name}-{suffix}-1x.png"));
                }
            }

            if let Ok(extra_dir) = std::env::var("FLINT_EXTRA_PREVIEWS") {
                let _ = std::fs::create_dir_all(&extra_dir);
                for (name, view, query, clip_query) in [
                    ("search-query", View::Search, "win", ""),
                    ("search-empty", View::Search, "zzzznoapp", ""),
                    ("clipboard-empty", View::Clipboard, "", "zzzznoclip"),
                ] {
                    let mut app = make_app(view);
                    app.config.theme = if dark {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    };
                    if !query.is_empty() {
                        app.query = query.into();
                        app.refilter();
                    }
                    if !clip_query.is_empty() {
                        app.clip_query = clip_query.into();
                        app.refilter_clips();
                    }
                    let (light, dark_theme) = flint_themes();
                    let mut target = Offscreen::with_fonts(PANEL_W, PANEL_H, 2.0, &flint_fonts(""))
                        .expect("off");
                    let mut ctx = Context::new(if dark { dark_theme } else { light });
                    ctx.set_themes(light, dark_theme);
                    ctx.set_appearance(if dark {
                        cpui::Appearance::Dark
                    } else {
                        cpui::Appearance::Light
                    });
                    ctx.set_window_focused(true);
                    ctx.frame(&mut target, &mut app);
                    ctx.frame(&mut target, &mut app);
                    save_snap(&target, &format!("{extra_dir}/{name}-{suffix}.png"));
                }

                // Render key update states (Available, Downloading 42%, ReadyToRestart, Error)
                let demo_release = updater::ReleaseInfo {
                    version: "0.17.0".into(),
                    tarball_url: None,
                    sha256_url: None,
                    rpm_url: None,
                    rpm_sha256_url: None,
                };
                for (name, view, state) in [
                    (
                        "settings-available",
                        View::Settings,
                        UpdateState::Available(demo_release.clone()),
                    ),
                    (
                        "settings-downloading",
                        View::Settings,
                        UpdateState::Downloading {
                            version: "0.17.0".into(),
                            progress: Some(42),
                            stage: DownloadStage::Downloading,
                        },
                    ),
                    (
                        "settings-ready",
                        View::Settings,
                        UpdateState::ReadyToRestart("0.17.0".into()),
                    ),
                    (
                        "settings-error",
                        View::Settings,
                        UpdateState::Error("无法连接 GitHub".into()),
                    ),
                    (
                        "search-downloading",
                        View::Search,
                        UpdateState::Downloading {
                            version: "0.17.0".into(),
                            progress: Some(42),
                            stage: DownloadStage::Downloading,
                        },
                    ),
                    (
                        "search-ready",
                        View::Search,
                        UpdateState::ReadyToRestart("0.17.0".into()),
                    ),
                ] {
                    let mut app = make_app(view);
                    app.config.theme = if dark {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    };
                    app.updater.state = state;
                    let (light, dark_theme) = flint_themes();
                    let mut target = Offscreen::with_fonts(PANEL_W, PANEL_H, 2.0, &flint_fonts(""))
                        .expect("off");
                    let mut ctx = Context::new(if dark { dark_theme } else { light });
                    ctx.set_themes(light, dark_theme);
                    ctx.set_appearance(if dark {
                        cpui::Appearance::Dark
                    } else {
                        cpui::Appearance::Light
                    });
                    ctx.set_window_focused(true);
                    ctx.frame(&mut target, &mut app);
                    ctx.frame(&mut target, &mut app);
                    save_snap(&target, &format!("{extra_dir}/{name}-{suffix}.png"));
                }
            }
        }
    }
}
