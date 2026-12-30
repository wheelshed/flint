mod apps;
mod config;
mod history;
mod icons;
mod install;
mod proxy;
mod updater;
mod x11_windows;

use cpui::{
    App, AppControl, Bitmap, Color, CursorIcon, FontSet, FontSpec, IconName, Key, Options,
    Shortcut, Style, Theme, Ui, Window,
};
use cpui_desktop::{
    Acquired, Event, GlobalShortcuts, SingleInstance, Tray, TrayEvent, TrayItem, TrayMenu,
};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use apps::{AppEntry, load_apps};
use config::{AppConfig, ThemeMode, UpdateMode};
use history::History;
use install::{APP_ID, InstallKind};
use updater::{CURRENT_VERSION, UpdateState, Updater};

const ICON_PNG: &[u8] = include_bytes!("../assets/flint-64.png");
const HOTKEY_PRESETS: &[(&str, &str)] = &[
    ("alt-space", "Alt+Space"),
    ("ctrl-space", "Ctrl+Space"),
    ("ctrl-shift-space", "Ctrl+Shift+Space"),
    ("alt-k", "Alt+K"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Search,
    Settings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum HotkeyStatus {
    Active,
    Taken,
    Unavailable,
}

/// Curated Light (Winc Day) & Dark (Winc Night) palettes with WCAG-AAA text contrast.
#[derive(Clone, Copy)]
struct Palette {
    bg: Color,
    surface: Color,
    footer: Color,
    footer_hover: Color,
    kbd_bg: Color,
    row_hover: Color,
    row_selected: Color,
    border: Color,
    text: Color,
    text_muted: Color,
    accent: Color,
    success: Color,
    danger: Color,
    /// Soft tinted badge backgrounds & foregrounds (6 harmonious hues).
    badge_tones: [(Color, Color); 6],
}

impl Palette {
    const DARK: Palette = Palette {
        bg: Color::hex(0x141519),
        surface: Color::hex(0x1a1c22),
        footer: Color::hex(0x111216),
        footer_hover: Color::hex(0x232630),
        kbd_bg: Color::hex(0x1c1f27),
        row_hover: Color::hex(0x1c1f27),
        row_selected: Color::hex(0x252833),
        border: Color::hex(0x252832),
        text: Color::hex(0xe4e7ee),
        text_muted: Color::hex(0x88909e),
        accent: Color::hex(0x78aef2),
        success: Color::hex(0x5fbfa0),
        danger: Color::hex(0xf07f7f),
        badge_tones: [
            (Color::hex(0x1e2c42), Color::hex(0x7fb4f5)),
            (Color::hex(0x1c312c), Color::hex(0x63c9a9)),
            (Color::hex(0x2d243a), Color::hex(0xc196e0)),
            (Color::hex(0x34281d), Color::hex(0xe2b06f)),
            (Color::hex(0x362228), Color::hex(0xee8d9e)),
            (Color::hex(0x1d2e35), Color::hex(0x68cfd1)),
        ],
    };

    const LIGHT: Palette = Palette {
        bg: Color::hex(0xfcfcfd),
        surface: Color::hex(0xf3f4f7),
        footer: Color::hex(0xf5f6f9),
        footer_hover: Color::hex(0xe6e9f0),
        kbd_bg: Color::hex(0xebedf2),
        row_hover: Color::hex(0xf1f3f7),
        row_selected: Color::hex(0xe8eef8),
        border: Color::hex(0xe2e5ec),
        text: Color::hex(0x1f2329),
        text_muted: Color::hex(0x636b78),
        accent: Color::hex(0x2b66d2),
        success: Color::hex(0x16805f),
        danger: Color::hex(0xc2373a),
        badge_tones: [
            (Color::hex(0xe2ecfc), Color::hex(0x255ec0)),
            (Color::hex(0xdff3ec), Color::hex(0x147557)),
            (Color::hex(0xeee7fa), Color::hex(0x6d3ea8)),
            (Color::hex(0xf8eedc), Color::hex(0x9a5d10)),
            (Color::hex(0xfbe6ea), Color::hex(0xb83652)),
            (Color::hex(0xdfeff4), Color::hex(0x0f6d7a)),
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
    open_windows: Vec<x11_windows::OpenWindow>,
    history: History,
    matcher: Matcher,
    query: String,
    results: Vec<usize>,
    selected: usize,
    need_focus: bool,
    need_scroll: bool,
    was_focused: bool,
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
            Some(gs) => match Shortcut::parse(&config.hotkey) {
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
        let apps = load_apps();
        let open_windows = x11_windows::list_open_windows();
        let history = History::load();
        let hotkey_draft = config.hotkey.clone();
        let proxy_draft = config.proxy.clone();
        let proxy_summary = proxy::resolve(&config.proxy).summary;

        let mut launcher = Self {
            instance,
            shortcuts,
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
            open_windows,
            history,
            matcher: Matcher::new(Config::DEFAULT),
            query: String::new(),
            results: Vec::new(),
            selected: 0,
            need_focus: true,
            need_scroll: false,
            was_focused: false,
        };
        launcher.refilter();
        launcher
    }

    fn prepare_show(&mut self) {
        self.view = View::Search;
        self.query.clear();
        self.open_windows = x11_windows::list_open_windows();
        self.refilter();
        self.need_focus = true;
        self.need_scroll = true;
        self.was_focused = false;
    }

    fn open_settings(&mut self) {
        self.view = View::Settings;
        self.hotkey_draft = self.config.hotkey.clone();
        self.hotkey_error = None;
        self.proxy_draft = self.config.proxy.clone();
        self.proxy_summary = proxy::resolve(&self.config.proxy).summary;
        self.autostart = install::is_autostart_enabled();
    }

    fn back_to_search(&mut self) {
        self.view = View::Search;
        self.need_focus = true;
    }

    fn apply_hotkey(&mut self, raw: &str) {
        let normalized = raw.trim().to_lowercase();
        let Some(new_sc) = Shortcut::parse(&normalized) else {
            self.hotkey_error = Some("格式无效，如 alt-space".into());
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
                self.hotkey_error = Some("已被系统或其他应用占用".into());
            }
            Err(cpui_desktop::Error::Unsupported) => {
                self.hotkey_error = Some("不支持该按键组合".into());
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
        self.apps = load_apps();
        self.icons.cache.clear();
        self.icons_requested = false;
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
        let mut scored: Vec<(usize, u32)> = if q.is_empty() {
            self.apps
                .iter()
                .enumerate()
                .map(|(idx, app)| (idx, self.history.frecency(&app.id)))
                .collect()
        } else {
            let pattern = Pattern::parse(q, CaseMatching::Ignore, Normalization::Smart);
            let mut utf32_buf = Vec::new();
            self.apps
                .iter()
                .enumerate()
                .filter_map(|(idx, app)| {
                    utf32_buf.clear();
                    let haystack = Utf32Str::new(&app.search_key, &mut utf32_buf);
                    let fuzzy = pattern.score(haystack, &mut self.matcher)?;
                    let bonus = self.history.frecency(&app.id) / 4;
                    Some((idx, fuzzy.saturating_add(bonus)))
                })
                .collect()
        };

        scored.sort_by(|(a_idx, a_score), (b_idx, b_score)| {
            b_score
                .cmp(a_score)
                .then_with(|| self.apps[*a_idx].name.cmp(&self.apps[*b_idx].name))
        });

        self.results = scored.into_iter().map(|(idx, _)| idx).collect();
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
        if let Some(&app_idx) = self.results.get(result_idx) {
            let app = &self.apps[app_idx];
            self.history.record(&app.id);
            let activated = !force_new
                && x11_windows::find_matching_window(&self.open_windows, app)
                    .is_some_and(x11_windows::activate_window);
            if !activated {
                app.launch();
            }
            self.was_focused = false;
            ui.hide_window();
        }
    }

    fn perform_restart(&mut self, app: &mut AppControl<'_>, start_hidden: bool) {
        drop(self.tray.take());
        drop(self.shortcuts.take());
        drop(self.instance.take());
        if updater::spawn_restarted(start_hidden).is_ok() {
            app.quit();
        }
    }

    fn ui_search(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let move_down = ui.take_key(Key::Down)
            || ui.shortcut_pressed(Shortcut::new('j').ctrl())
            || ui.shortcut_pressed(Shortcut::new('n').ctrl());
        let move_up = ui.take_key(Key::Up)
            || ui.shortcut_pressed(Shortcut::new('k').ctrl())
            || ui.shortcut_pressed(Shortcut::new('p').ctrl());
        let shift_held = ui.input().shift;
        let submit = ui.take_key(Key::Enter);
        let escape = ui.take_key(Key::Escape);
        let edit_cmd = capture_input_edit_cmd(ui);

        if move_down {
            self.move_selection(1);
        } else if move_up {
            self.move_selection(-1);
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

        if submit {
            self.launch_at(self.selected, shift_held, ui);
            return;
        }

        let mut clicked_idx: Option<usize> = None;
        let mut trigger_launch_selected = false;
        let mut go_settings = false;
        let mut trigger_update = false;
        let mut trigger_restart = false;

        // 1. Clean uncluttered search bar (fixed 54px height, matched with Settings header)
        ui.container(Style::row().w_fill().h(54).px(18).gap(10).items_center())
            .children(|ui| {
                let input = ui
                    .text_input(&mut self.query)
                    .placeholder("搜索应用…")
                    .unframed()
                    .large()
                    .autofocus()
                    .w_fill()
                    .response();

                if std::mem::take(&mut self.need_focus) {
                    ui.focus(&input);
                }
                let mut query_changed = input.changed();
                if let Some(cmd) = edit_cmd {
                    query_changed |= apply_input_edit_cmd(ui, &input, &mut self.query, cmd);
                }
                if query_changed {
                    self.refilter();
                }

                if !self.query.is_empty() {
                    ui.text(format!("{}", self.results.len()))
                        .text_sm()
                        .text_color(p.text_muted);
                }
            });

        ui.separator();

        // 2. Compact single-line results list (Switchblade / Vicinae style)
        if self.results.is_empty() {
            ui.container(
                Style::column()
                    .w_fill()
                    .h_fill()
                    .items_center()
                    .justify_center(),
            )
            .children(|ui| {
                ui.text("无匹配应用").text_color(p.text_muted);
            });
        } else {
            ui.container(Style::column().w_fill().h_fill().px(8).py(6))
                .children(|ui| {
                    let list_resp =
                        ui.list(self.results.len())
                            .row_height(40)
                            .fill()
                            .show(|ui, idx| {
                                let app = &self.apps[self.results[idx]];
                                let is_selected = idx == self.selected;
                                let is_running =
                                    x11_windows::find_matching_window(&self.open_windows, app)
                                        .is_some();
                                let (badge_bg, badge_fg) = p.badge_colors(&app.id);

                                let row_style = Style::row()
                                    .w_fill()
                                    .h(38)
                                    .px(10)
                                    .gap(10)
                                    .rounded(8)
                                    .items_center()
                                    .justify_between()
                                    .bg(if is_selected { p.row_selected } else { p.bg });

                                let (_, resp) = ui
                                    .container(Style::row().w_fill().h(40).items_center())
                                    .children(|ui| {
                                        ui.container(row_style)
                                            .hover(
                                                |s| {
                                                    if is_selected { s } else { s.bg(p.row_hover) }
                                                },
                                            )
                                            .children_with_response(|ui| {
                                                ui.container(
                                                    Style::row().gap(10).items_center().w_fill(),
                                                )
                                                .children(|ui| {
                                                    // 24x24 real app icon or softly tinted fallback badge
                                                    if let Some(bmp) = self.icons.get(&app.id) {
                                                        ui.image(bmp).size(24, 24);
                                                    } else {
                                                        ui.container(
                                                            Style::row()
                                                                .w(24)
                                                                .h(24)
                                                                .rounded(6)
                                                                .items_center()
                                                                .justify_center()
                                                                .bg(badge_bg),
                                                        )
                                                        .children(|ui| {
                                                            if app.terminal {
                                                                ui.icon(IconName::Terminal)
                                                                    .size(13)
                                                                    .text_color(badge_fg);
                                                            } else {
                                                                ui.text(app_initial(&app.name))
                                                                    .text_size(12)
                                                                    .line_height(12)
                                                                    .font_semibold()
                                                                    .text_color(badge_fg);
                                                            }
                                                        });
                                                    }

                                                    // Single-line: title + inline muted subtitle on shared baseline
                                                    ui.container(
                                                        Style::row()
                                                            .gap(8)
                                                            .items_baseline()
                                                            .w_fill(),
                                                    )
                                                    .children(|ui| {
                                                        ui.text(&app.name)
                                                            .font_medium()
                                                            .text_color(p.text);
                                                        ui.text(&app.subtitle)
                                                            .text_sm()
                                                            .text_color(p.text_muted)
                                                            .truncate();
                                                    });
                                                });

                                                if is_running {
                                                    ui.container(
                                                        Style::row().gap(5).items_center(),
                                                    )
                                                    .children(|ui| {
                                                        ui.container(
                                                            Style::row()
                                                                .w(6)
                                                                .h(6)
                                                                .rounded(3)
                                                                .bg(p.success),
                                                        )
                                                        .children(|_| {});
                                                        ui.text("运行中")
                                                            .text_size(12)
                                                            .line_height(12)
                                                            .text_color(p.text_muted);
                                                    });
                                                }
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
                });
        }

        ui.separator();

        // 3. Unified clickable Footer Action Bar (fixed 40px height, pixel-centered items)
        ui.container(
            Style::row()
                .w_fill()
                .h(40)
                .px(10)
                .bg(p.footer)
                .items_center()
                .justify_between(),
        )
        .drag_window()
        .children(|ui| {
            match &self.updater.state {
                UpdateState::Available(info) => {
                    let label = format!("v{} 可用 · 更新", info.version);
                    if footer_action(
                        ui,
                        p,
                        &label,
                        None,
                        Some(IconName::Download),
                        Some(p.accent),
                    ) {
                        trigger_update = true;
                    }
                }
                UpdateState::Downloading(_) => {
                    ui.container(Style::row().px(6).gap(6).items_center())
                        .children(|ui| {
                            ui.spinner().size(12);
                            ui.text("正在更新…").text_sm().text_color(p.text_muted);
                        });
                }
                UpdateState::ReadyToRestart(ver) => {
                    let label = format!("v{ver} 已就绪 · 重启");
                    if footer_action(ui, p, &label, None, Some(IconName::Check), Some(p.success)) {
                        trigger_restart = true;
                    }
                }
                _ => {
                    ui.container(Style::row().px(6).gap(6).items_center())
                        .children(|ui| {
                            ui.icon(IconName::Flame).size(13).text_color(p.accent);
                            ui.text("Flint").text_sm().text_color(p.text_muted);
                        });
                }
            }

            let selected_running = self
                .results
                .get(self.selected)
                .and_then(|&i| self.apps.get(i))
                .is_some_and(|app| {
                    x11_windows::find_matching_window(&self.open_windows, app).is_some()
                });

            ui.container(Style::row().gap(4).items_center())
                .children(|ui| {
                    if !self.results.is_empty() {
                        let action_label = if selected_running { "切换" } else { "打开" };
                        if footer_action(ui, p, action_label, Some("↵"), None, Some(p.text)) {
                            trigger_launch_selected = true;
                        }
                        ui.container(Style::row().w(1).h(14).bg(p.border))
                            .children(|_| {});
                    }
                    if footer_action(ui, p, "设置", Some("Ctrl+,"), None, None) {
                        go_settings = true;
                    }
                });
        });

        if go_settings {
            self.open_settings();
        } else if trigger_update {
            if let UpdateState::Available(info) = self.updater.state.clone() {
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

    fn ui_settings(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        if ui.take_key(Key::Escape) {
            self.back_to_search();
            return;
        }

        let mut go_back = false;
        let mut apply_preset: Option<String> = None;
        let mut apply_draft = false;
        let mut apply_proxy = false;
        let mut check_now = false;
        let mut download_now = false;
        let mut restart_now = false;
        let mut reload_now = false;
        let mut quit_now = false;

        // 1. Header (same 54px height as Search bar so the divider stays stationary)
        ui.container(
            Style::row()
                .w_fill()
                .h(54)
                .px(10)
                .items_center()
                .justify_between(),
        )
        .children(|ui| {
            let (_, back_resp) = ui
                .container(Style::row().h(30).px(8).gap(8).rounded(6).items_center())
                .hover(|s| s.bg(p.footer_hover))
                .children_with_response(|ui| {
                    ui.icon(IconName::ArrowLeft).size(15).text_color(p.text);
                    ui.text("设置")
                        .font_semibold()
                        .line_height(15)
                        .text_color(p.text);
                });
            if back_resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if back_resp.clicked() {
                go_back = true;
            }

            ui.container(Style::row().px(8).items_center())
                .children(|ui| {
                    ui.text(format!("v{CURRENT_VERSION}"))
                        .text_size(12)
                        .line_height(12)
                        .text_color(p.text_muted);
                });
        });

        ui.separator();

        // 2. Scrollable settings body
        ui.scroll()
            .style(Style::column().w_fill().h_fill().px(16).py(12).gap(10))
            .children(|ui| {
                // Card 1: Appearance & Startup
                ui.container(
                    Style::column()
                        .w_fill()
                        .p(12)
                        .gap(10)
                        .rounded(10)
                        .bg(p.surface)
                        .border(1, p.border),
                )
                .children(|ui| {
                    ui.container(Style::row().w_fill().items_center().justify_between())
                        .children(|ui| {
                            let theme_icon = if ui.theme().is_dark() {
                                IconName::Moon
                            } else {
                                IconName::Sun
                            };
                            ui.container(Style::row().gap(8).items_center())
                                .children(|ui| {
                                    ui.icon(theme_icon).size(15).text_color(p.text_muted);
                                    ui.text("外观").font_medium().text_color(p.text);
                                });
                            let mut mode = self.config.theme;
                            if ui.segmented(&mut mode).small().children(|s| {
                                s.item(ThemeMode::System, "跟随系统");
                                s.item(ThemeMode::Light, "浅色");
                                s.item(ThemeMode::Dark, "深色");
                            }) {
                                self.config.theme = mode;
                                self.config.save();
                                ui.set_appearance(mode.into());
                            }
                        });

                    ui.separator();

                    ui.container(Style::row().w_fill().items_center().justify_between())
                        .children(|ui| {
                            ui.container(Style::row().gap(8).items_center())
                                .children(|ui| {
                                    ui.icon(IconName::Zap).size(15).text_color(p.text_muted);
                                    ui.text("开机自启").font_medium().text_color(p.text);
                                });

                            if ui.switch(&mut self.autostart, "").response().changed() {
                                install::set_autostart(self.autostart);
                            }
                        });
                });

                // Card 2: Global Hotkey
                ui.container(
                    Style::column()
                        .w_fill()
                        .p(12)
                        .gap(9)
                        .rounded(10)
                        .bg(p.surface)
                        .border(1, p.border),
                )
                .children(|ui| {
                    ui.container(Style::row().w_fill().items_center().justify_between())
                        .children(|ui| {
                            ui.container(Style::row().gap(8).items_center())
                                .children(|ui| {
                                    ui.icon(IconName::Keyboard)
                                        .size(15)
                                        .text_color(p.text_muted);
                                    ui.text("全局快捷键").font_medium().text_color(p.text);
                                });

                            ui.container(Style::row().gap(8).items_center())
                                .children(|ui| {
                                    keycap(ui, p, &format_hotkey(&self.config.hotkey));
                                    match self.hotkey_status {
                                        HotkeyStatus::Active => {
                                            ui.badge("已生效").success();
                                        }
                                        HotkeyStatus::Taken => {
                                            ui.badge("被占用").danger();
                                        }
                                        HotkeyStatus::Unavailable => {
                                            ui.badge("系统绑定").warning();
                                        }
                                    }
                                });
                        });

                    ui.container(Style::row().w_fill().gap(6).items_center())
                        .children(|ui| {
                            for &(value, label) in HOTKEY_PRESETS {
                                let active = self.config.hotkey.eq_ignore_ascii_case(value);
                                let btn = ui.button(label).small();
                                let clicked = if active {
                                    btn.primary().clicked()
                                } else {
                                    btn.outline().clicked()
                                };
                                if clicked {
                                    apply_preset = Some(value.to_string());
                                }
                            }
                        });

                    ui.container(Style::row().w_fill().gap(8).items_center())
                        .children(|ui| {
                            let resp = ui
                                .text_input(&mut self.hotkey_draft)
                                .placeholder("自定义，如 alt-space")
                                .small()
                                .w_fill()
                                .response();
                            if resp.submitted() {
                                apply_draft = true;
                            }
                            let valid = Shortcut::parse(self.hotkey_draft.trim()).is_some();
                            let unchanged = self
                                .hotkey_draft
                                .trim()
                                .eq_ignore_ascii_case(&self.config.hotkey);
                            if ui
                                .button("应用")
                                .small()
                                .outline()
                                .disabled(!valid || unchanged)
                                .clicked()
                            {
                                apply_draft = true;
                            }
                        });

                    if let Some(err) = &self.hotkey_error {
                        ui.text(err).text_sm().text_color(p.danger);
                    }
                });

                // Card 3: Updates & Proxy
                ui.container(
                    Style::column()
                        .w_fill()
                        .p(12)
                        .gap(10)
                        .rounded(10)
                        .bg(p.surface)
                        .border(1, p.border),
                )
                .children(|ui| {
                    ui.container(Style::row().w_fill().items_center().justify_between())
                        .children(|ui| {
                            ui.container(Style::row().gap(8).items_center())
                                .children(|ui| {
                                    ui.icon(IconName::Download)
                                        .size(15)
                                        .text_color(p.text_muted);
                                    ui.text("更新").font_medium().text_color(p.text);
                                });

                            if self.updater.kind == InstallKind::UserWritable {
                                let mut mode = self.config.update_mode;
                                if ui.segmented(&mut mode).small().children(|s| {
                                    s.item(UpdateMode::Manual, "手动确认");
                                    s.item(UpdateMode::Auto, "自动更新");
                                }) {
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
                            } else {
                                ui.badge("RPM · 授权更新");
                            }
                        });

                    ui.container(Style::row().w_fill().items_center().justify_between())
                        .children(|ui| {
                            match &self.updater.state {
                                UpdateState::Idle => {
                                    ui.text(format!("当前 v{CURRENT_VERSION}"))
                                        .text_sm()
                                        .text_color(p.text_muted);
                                }
                                UpdateState::Checking => {
                                    ui.container(Style::row().gap(6).items_center()).children(
                                        |ui| {
                                            ui.spinner().size(12);
                                            ui.text("检查中…").text_sm().text_color(p.text_muted);
                                        },
                                    );
                                }
                                UpdateState::UpToDate => {
                                    ui.container(Style::row().gap(6).items_center()).children(
                                        |ui| {
                                            ui.icon(IconName::Check).size(13).text_color(p.success);
                                            ui.text("已是最新").text_sm().text_color(p.text_muted);
                                        },
                                    );
                                }
                                UpdateState::Available(info) => {
                                    ui.text(format!("发现 v{}", info.version))
                                        .text_sm()
                                        .text_color(p.accent);
                                }
                                UpdateState::Downloading(ver) => {
                                    ui.container(Style::row().gap(6).items_center()).children(
                                        |ui| {
                                            ui.spinner().size(12);
                                            ui.text(format!("正在更新 v{ver}…"))
                                                .text_sm()
                                                .text_color(p.text_muted);
                                        },
                                    );
                                }
                                UpdateState::ReadyToRestart(ver) => {
                                    ui.text(format!("v{ver} 已就绪"))
                                        .text_sm()
                                        .text_color(p.success);
                                }
                                UpdateState::Error(err) => {
                                    ui.text(err).text_sm().text_color(p.danger);
                                }
                            }

                            match &self.updater.state {
                                UpdateState::Available(_) => {
                                    if ui.button("立即更新").small().primary().clicked() {
                                        download_now = true;
                                    }
                                }
                                UpdateState::ReadyToRestart(_) => {
                                    if ui.button("重启生效").small().primary().clicked() {
                                        restart_now = true;
                                    }
                                }
                                UpdateState::Checking | UpdateState::Downloading(_) => {
                                    ui.button("检查更新").small().outline().disabled(true);
                                }
                                _ => {
                                    if ui.button("检查更新").small().outline().clicked() {
                                        check_now = true;
                                    }
                                }
                            }
                        });

                    ui.separator();

                    // Proxy row (auto-detected summary + optional custom override)
                    ui.container(Style::row().w_fill().gap(8).items_center())
                        .children(|ui| {
                            let placeholder = self
                                .proxy_summary
                                .as_deref()
                                .unwrap_or("代理（留空自动跟随系统）");
                            let resp = ui
                                .text_input(&mut self.proxy_draft)
                                .placeholder(placeholder)
                                .small()
                                .w_fill()
                                .response();
                            if resp.submitted() {
                                apply_proxy = true;
                            }
                            let unchanged = self.proxy_draft.trim() == self.config.proxy;
                            if ui
                                .button("保存")
                                .small()
                                .outline()
                                .disabled(unchanged)
                                .clicked()
                            {
                                apply_proxy = true;
                            }
                        });
                });
            });

        ui.separator();

        // 3. Unified clickable Settings Footer (same 40px height as Search footer)
        ui.container(
            Style::row()
                .w_fill()
                .h(40)
                .px(10)
                .bg(p.footer)
                .items_center()
                .justify_between(),
        )
        .drag_window()
        .children(|ui| {
            ui.container(Style::row().gap(4).items_center())
                .children(|ui| {
                    if footer_action(ui, p, "刷新应用", None, None, None) {
                        reload_now = true;
                    }
                    ui.container(Style::row().w(1).h(14).bg(p.border))
                        .children(|_| {});
                    if footer_action(ui, p, "退出", None, Some(IconName::Power), None) {
                        quit_now = true;
                    }
                });

            if footer_action(ui, p, "返回", Some("Esc"), None, None) {
                go_back = true;
            }
        });

        if go_back {
            self.back_to_search();
        } else if let Some(preset) = apply_preset {
            self.apply_hotkey(&preset);
        } else if apply_draft {
            let draft = self.hotkey_draft.clone();
            self.apply_hotkey(&draft);
        } else if apply_proxy {
            self.apply_proxy(ui.waker());
        } else if check_now {
            self.updater
                .start_check(self.config.proxy.clone(), ui.waker());
        } else if download_now {
            if let UpdateState::Available(info) = self.updater.state.clone() {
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
                .start_check(self.config.proxy.clone(), waker.clone());
        }

        self.request_icons(waker.clone());
        self.icons.poll();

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
        let mut open_settings = false;
        let mut activation_token: Option<String> = None;

        let tray_events: Vec<_> = self.tray.iter().flat_map(Tray::events).collect();
        for event in tray_events {
            match event {
                TrayEvent::Clicked => toggle = true,
                TrayEvent::Menu(id) if id == "toggle" => toggle = true,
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

        if let Some(instance) = &self.instance {
            instance.wake_with(waker.clone());
            for activation in instance.activations() {
                toggle = true;
                if let Some(tok) = activation.activation_token() {
                    activation_token = Some(tok.to_string());
                }
            }
        }

        if let Some(shortcuts) = &self.shortcuts {
            shortcuts.wake_with(waker);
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
        } else if toggle {
            if app.is_window_visible(Window::MAIN) {
                self.was_focused = false;
                app.hide_window(Window::MAIN);
            } else {
                self.prepare_show();
                app.focus_window_with_token(Window::MAIN, activation_token.as_deref());
            }
        }

        if app.windows().is_empty() {
            app.quit();
        }
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        let focused = ui.window_focused();
        if self.was_focused && !focused {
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
        if ui.shortcut_pressed(Shortcut::new(',').ctrl()) {
            match self.view {
                View::Search => self.open_settings(),
                View::Settings => self.back_to_search(),
            }
        }

        let p = Palette::for_dark(ui.theme().is_dark());
        ui.container(
            Style::column()
                .w_fill()
                .h_fill()
                .bg(p.bg)
                .border(1, p.border),
        )
        .children(|ui| match self.view {
            View::Search => self.ui_search(ui, p),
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

/// Captures common readline/OS editing shortcuts that `cpui 0.4.3`'s `text_input`
/// does not handle natively (notably `Ctrl+Backspace`, `Ctrl+W`, `Ctrl+U`, `Ctrl+Delete`).
/// Reads `ui.input().shortcuts` directly because `text_input` claims `KeySet::EDITING`
/// (which includes `Backspace`/`Delete`) and would otherwise hide `Ctrl+Backspace` from
/// `ui.shortcut_pressed`.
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
    text: &mut String,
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
            text.drain(0..del_end);
            ui.select_text(input, 0..0);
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
            let caret = range.start;
            text.drain(range);
            ui.select_text(input, caret..caret);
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
            let caret = range.start;
            text.drain(range);
            ui.select_text(input, caret..caret);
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
    // Skip whitespace/separators immediately left of the cursor
    while let Some(&(_, c)) = chars.peek() {
        if is_word_char(c) {
            break;
        }
        chars.next();
    }
    // Skip the word itself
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

fn keycap(ui: &mut Ui<'_>, p: &Palette, key: &str) {
    ui.container(
        Style::row()
            .h(20)
            .px(6)
            .rounded(4)
            .items_center()
            .justify_center()
            .bg(p.kbd_bg)
            .border(1, p.border),
    )
    .children(|ui| {
        ui.text(key)
            .mono()
            .text_size(11)
            .line_height(11)
            .text_color(p.text_muted);
    });
}

fn footer_action(
    ui: &mut Ui<'_>,
    p: &Palette,
    label: &str,
    kbd: Option<&str>,
    icon: Option<IconName>,
    text_color: Option<Color>,
) -> bool {
    let color = text_color.unwrap_or(p.text_muted);
    let (_, resp) = ui
        .container(
            Style::row()
                .h(28)
                .px(8)
                .gap(6)
                .rounded(6)
                .items_center()
                .justify_center(),
        )
        .hover(|s| s.bg(p.footer_hover))
        .children_with_response(|ui| {
            if let Some(ic) = icon {
                ui.icon(ic).size(13).text_color(color);
            }
            ui.text(label)
                .text_size(12)
                .line_height(12)
                .text_color(color);
            if let Some(key) = kbd {
                keycap(ui, p, key);
            }
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn app_initial(name: &str) -> String {
    name.chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "·".to_string())
}

fn format_hotkey(raw: &str) -> String {
    Shortcut::parse(raw)
        .map(|s| s.to_string())
        .unwrap_or_else(|| raw.to_string())
}

fn flint_themes() -> (Theme, Theme) {
    (
        Theme::light()
            .with_accent(Palette::LIGHT.accent)
            .with_font_size(13.5),
        Theme::dark()
            .with_accent(Palette::DARK.accent)
            .with_font_size(13.5),
    )
}

fn flint_fonts(custom_font: &str) -> FontSet {
    let mut fonts = FontSet::default();
    let custom = custom_font.trim();
    if !custom.is_empty() {
        fonts.ui.push(FontSpec::Name(custom.to_string()));
    }
    for name in [
        "Source Han Sans CN",
        "Noto Sans CJK SC",
        "PingFang SC",
        "Microsoft YaHei UI",
        "WenQuanYi Micro Hei",
    ] {
        fonts.ui.push(FontSpec::Name(name.into()));
    }
    for name in [
        "Maple Mono NF CN",
        "Sarasa Mono SC",
        "JetBrains Mono",
        "SF Mono",
        "DejaVu Sans Mono",
    ] {
        fonts.mono.push(FontSpec::Name(name.into()));
    }
    fonts.cjk_language = Some("zh-CN".into());
    fonts
}

fn app_icon() -> Option<Bitmap> {
    Bitmap::from_png(ICON_PNG).ok()
}

/// 54px search + 1px sep + 12px list pad + 9*40px rows + 1px sep + 40px footer + 2px border = 470px.
fn window_options(start_hidden: bool, config: &AppConfig) -> Options {
    let (light, dark) = flint_themes();
    let mut opts = Options::new("Flint")
        .app_id(APP_ID)
        .size(680, 470)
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

/// Workaround for `cpui 0.4.3`'s synchronous X11 XIM key forwarding bug under Fcitx,
/// which swallows all keystrokes in `text_input`. Must run before any thread is spawned.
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

    cpui::run(opts, Launcher::new(instance, shortcuts, config))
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
                terminal: false,
                search_key: "Google Chrome google-chrome Web Browser".into(),
            },
            AppEntry {
                id: "wechat".into(),
                name: "微信 WeChat".into(),
                subtitle: "即时通讯".into(),
                bin_name: "wechat".into(),
                icon_name: None,
                startup_wm_class: Some("wechat".into()),
                exec: vec!["wechat".into()],
                terminal: false,
                search_key: "微信 WeChat weixin wx wechat".into(),
            },
        ];

        let mut app = Launcher {
            instance: None,
            shortcuts: None,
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
            open_windows: Vec::new(),
            history: History::default(),
            matcher: Matcher::new(Config::DEFAULT),
            query: String::new(),
            results: vec![0, 1],
            selected: 0,
            need_focus: true,
            need_scroll: false,
            was_focused: false,
        };

        let mut target = Offscreen::new(640.0, 480.0, 1.0).expect("offscreen");
        let (light, dark) = flint_themes();
        let mut ctx = Context::new(dark);
        ctx.set_themes(light, dark);
        ctx.set_window_focused(true);

        // First frame focuses the search text_input
        ctx.frame(&mut target, &mut app);
        // Second frame delivers typed text "wx"
        ctx.input = Input::default();
        ctx.input.text.push_str("wx");
        ctx.frame(&mut target, &mut app);

        assert_eq!(app.query, "wx");
        assert_eq!(app.results, vec![1]);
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
            open_windows: Vec::new(),
            history: History::default(),
            matcher: Matcher::new(Config::DEFAULT),
            query: "google chrome".into(),
            results: Vec::new(),
            selected: 0,
            need_focus: true,
            need_scroll: false,
            was_focused: false,
        };

        let mut target = Offscreen::new(640.0, 480.0, 1.0).expect("offscreen");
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
    }
}
