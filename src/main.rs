mod apps;
mod config;
mod history;
mod install;
mod updater;

use cpui::{
    App, AppControl, Appearance, Color, CursorIcon, IconName, Key, Options, Shortcut, Style, Theme,
    Ui, Window,
};
use cpui_desktop::{Acquired, Event, GlobalShortcuts, SingleInstance};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use apps::{AppEntry, load_apps};
use config::{AppConfig, UpdateMode};
use history::History;
use install::{APP_ID, InstallKind};
use updater::{CURRENT_VERSION, UpdateState, Updater};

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

struct Palette {
    bg: Color,
    surface: Color,
    footer: Color,
    row_hover: Color,
    row_selected: Color,
    row_selected_border: Color,
    badge_bg: Color,
    badge_selected_bg: Color,
    border: Color,
    text_muted: Color,
    accent: Color,
    success: Color,
    danger: Color,
}

impl Palette {
    const DARK: Palette = Palette {
        bg: Color::hex(0x141518),
        surface: Color::hex(0x1a1c21),
        footer: Color::hex(0x111215),
        row_hover: Color::hex(0x1c1f26),
        row_selected: Color::hex(0x252933),
        row_selected_border: Color::hex(0x363c4a),
        badge_bg: Color::hex(0x22252d),
        badge_selected_bg: Color::hex(0x303644),
        border: Color::hex(0x262932),
        text_muted: Color::hex(0x848a96),
        accent: Color::hex(0x60a5fa),
        success: Color::hex(0x34d399),
        danger: Color::hex(0xf87171),
    };
}

struct Launcher {
    instance: Option<SingleInstance>,
    shortcuts: Option<GlobalShortcuts>,
    registered_hotkey: Option<Shortcut>,
    hotkey_status: HotkeyStatus,
    config: AppConfig,
    autostart: bool,
    hotkey_draft: String,
    hotkey_error: Option<String>,
    updater: Updater,
    checked_on_boot: bool,
    pending_restart: Option<bool>,
    view: View,
    apps: Vec<AppEntry>,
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
        let history = History::load();
        let hotkey_draft = config.hotkey.clone();

        let mut launcher = Self {
            instance,
            shortcuts,
            registered_hotkey,
            hotkey_status,
            config,
            autostart,
            hotkey_draft,
            hotkey_error: None,
            updater: Updater::new(install_kind),
            checked_on_boot: false,
            pending_restart: None,
            view: View::Search,
            apps,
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
        self.refilter();
        self.need_focus = true;
        self.need_scroll = true;
        self.was_focused = false;
    }

    fn open_settings(&mut self) {
        self.view = View::Settings;
        self.hotkey_draft = self.config.hotkey.clone();
        self.hotkey_error = None;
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

    fn reload_apps(&mut self) {
        self.apps = load_apps();
        self.refilter();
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

    fn launch_at(&mut self, result_idx: usize, ui: &mut Ui<'_>) {
        if let Some(&app_idx) = self.results.get(result_idx) {
            let app = &self.apps[app_idx];
            self.history.record(&app.id);
            app.launch();
            self.was_focused = false;
            ui.hide_window();
        }
    }

    fn perform_restart(&mut self, app: &mut AppControl<'_>, start_hidden: bool) {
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
        let submit = ui.take_key(Key::Enter);
        let escape = ui.take_key(Key::Escape);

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
            self.launch_at(self.selected, ui);
            return;
        }

        let mut clicked_idx: Option<usize> = None;
        let mut go_settings = false;
        let mut trigger_update = false;
        let mut trigger_restart = false;

        // 1. Search bar
        ui.container(Style::row().w_fill().px(14).py(10).gap(10).items_center())
            .children(|ui| {
                ui.icon(IconName::Search).size(16).text_color(p.text_muted);

                let input = ui
                    .text_input(&mut self.query)
                    .placeholder("搜索应用")
                    .unframed()
                    .large()
                    .autofocus()
                    .w_fill()
                    .response();

                if std::mem::take(&mut self.need_focus) {
                    ui.focus(&input);
                }
                if input.changed() {
                    self.refilter();
                }

                if ui
                    .button("")
                    .icon(IconName::Settings)
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip("设置  Ctrl+,")
                    .clicked()
                {
                    go_settings = true;
                }
            });

        ui.separator();

        // 2. Results list
        if self.results.is_empty() {
            ui.container(
                Style::column()
                    .w_fill()
                    .h_fill()
                    .items_center()
                    .justify_center(),
            )
            .children(|ui| {
                ui.text("无匹配应用").muted();
            });
        } else {
            ui.container(Style::column().w_fill().h_fill().px(8).py(6))
                .children(|ui| {
                    let list_resp =
                        ui.list(self.results.len())
                            .row_height(46)
                            .fill()
                            .show(|ui, idx| {
                                let app = &self.apps[self.results[idx]];
                                let is_selected = idx == self.selected;

                                let mut row_style = Style::row()
                                    .w_fill()
                                    .h(42)
                                    .px(10)
                                    .gap(10)
                                    .rounded(8)
                                    .items_center()
                                    .justify_between()
                                    .bg(if is_selected { p.row_selected } else { p.bg });

                                if is_selected {
                                    row_style = row_style.border(1, p.row_selected_border);
                                }

                                let (_, resp) = ui
                                    .container(row_style)
                                    .hover(|s| if is_selected { s } else { s.bg(p.row_hover) })
                                    .children_with_response(|ui| {
                                        ui.container(Style::row().gap(10).items_center().w_fill())
                                            .children(|ui| {
                                                ui.container(
                                                    Style::row()
                                                        .w(26)
                                                        .h(26)
                                                        .rounded(6)
                                                        .items_center()
                                                        .justify_center()
                                                        .bg(if is_selected {
                                                            p.badge_selected_bg
                                                        } else {
                                                            p.badge_bg
                                                        }),
                                                )
                                                .children(|ui| {
                                                    if app.terminal {
                                                        ui.icon(IconName::Terminal)
                                                            .size(13)
                                                            .text_color(p.text_muted);
                                                    } else {
                                                        let initial = app_initial(&app.name);
                                                        ui.text(initial)
                                                            .text_sm()
                                                            .font_semibold()
                                                            .text_color(if is_selected {
                                                                Color::hex(0xf3f4f6)
                                                            } else {
                                                                p.text_muted
                                                            });
                                                    }
                                                });

                                                ui.container(Style::column().gap(1).w_fill())
                                                    .children(|ui| {
                                                        ui.text(&app.name).font_medium().truncate();
                                                        ui.text(&app.subtitle)
                                                            .text_sm()
                                                            .muted()
                                                            .truncate();
                                                    });
                                            });

                                        if is_selected {
                                            ui.kbd("↵");
                                        }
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

        // 3. Footer (draggable)
        ui.container(
            Style::row()
                .w_fill()
                .px(14)
                .py(7)
                .bg(p.footer)
                .items_center()
                .justify_between(),
        )
        .drag_window()
        .children(|ui| {
            match &self.updater.state {
                UpdateState::Available(info) => {
                    let label = format!("v{} 可用 · 更新", info.version);
                    if ui.button(label).ghost().small().clicked() {
                        trigger_update = true;
                    }
                }
                UpdateState::Downloading(_) => {
                    ui.container(Style::row().gap(6).items_center())
                        .children(|ui| {
                            ui.spinner().size(12);
                            ui.text("正在更新…").text_sm().muted();
                        });
                }
                UpdateState::ReadyToRestart(ver) => {
                    let label = format!("v{ver} 已就绪 · 重启生效");
                    if ui.button(label).ghost().small().clicked() {
                        trigger_restart = true;
                    }
                }
                _ => {
                    ui.container(Style::row().gap(6).items_center())
                        .children(|ui| {
                            ui.icon(IconName::Flame).size(13).text_color(p.text_muted);
                            ui.text("Flint").text_sm().muted();
                        });
                }
            }

            ui.container(Style::row().gap(12).items_center())
                .children(|ui| {
                    ui.container(Style::row().gap(5).items_center())
                        .children(|ui| {
                            ui.kbd("↵");
                            ui.text("打开").text_sm().muted();
                        });
                    ui.container(Style::row().gap(5).items_center())
                        .children(|ui| {
                            ui.kbd("Ctrl+,");
                            ui.text("设置").text_sm().muted();
                        });
                });
        });

        if go_settings {
            self.open_settings();
        } else if trigger_update {
            if let UpdateState::Available(info) = self.updater.state.clone() {
                self.updater.start_download(info, ui.waker());
            }
        } else if trigger_restart {
            self.pending_restart = Some(false);
            ui.waker().wake();
        } else if let Some(idx) = clicked_idx {
            self.launch_at(idx, ui);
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
        let mut check_now = false;
        let mut download_now = false;
        let mut restart_now = false;
        let mut reload_now = false;
        let mut quit_now = false;

        // 1. Settings header
        ui.container(
            Style::row()
                .w_fill()
                .px(14)
                .py(10)
                .items_center()
                .justify_between(),
        )
        .children(|ui| {
            ui.container(Style::row().gap(8).items_center())
                .children(|ui| {
                    if ui
                        .button("")
                        .icon(IconName::ArrowLeft)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip("返回  Esc")
                        .clicked()
                    {
                        go_back = true;
                    }
                    ui.text("设置").font_semibold();
                });

            ui.text(format!("v{CURRENT_VERSION}")).text_sm().muted();
        });

        ui.separator();

        // 2. Settings body
        ui.container(Style::column().w_fill().h_fill().px(16).py(12).gap(10))
            .children(|ui| {
                // Card A: Global Hotkey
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
                                    ui.text("全局快捷键").font_medium();
                                });

                            ui.container(Style::row().gap(8).items_center())
                                .children(|ui| {
                                    let display = format_hotkey(&self.config.hotkey);
                                    ui.kbd(display);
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
                                .placeholder("自定义，如 alt-space / ctrl-shift-k")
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

                // Card B: Autostart & Updates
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
                    // Row 1: Autostart
                    ui.container(Style::row().w_fill().items_center().justify_between())
                        .children(|ui| {
                            ui.container(Style::row().gap(8).items_center())
                                .children(|ui| {
                                    ui.icon(IconName::Zap).size(15).text_color(p.text_muted);
                                    ui.text("开机自启").font_medium();
                                });

                            if ui.switch(&mut self.autostart, "").response().changed() {
                                install::set_autostart(self.autostart);
                            }
                        });

                    ui.separator();

                    // Row 2: Update Mode
                    ui.container(Style::row().w_fill().items_center().justify_between())
                        .children(|ui| {
                            ui.container(Style::row().gap(8).items_center())
                                .children(|ui| {
                                    ui.icon(IconName::Download)
                                        .size(15)
                                        .text_color(p.text_muted);
                                    ui.text("更新方式").font_medium();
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
                                        self.updater.start_download(info, ui.waker());
                                    }
                                }
                            } else {
                                ui.badge("RPM · 手动授权");
                            }
                        });

                    // Row 3: Update Status & Action
                    ui.container(Style::row().w_fill().items_center().justify_between())
                        .children(|ui| {
                            match &self.updater.state {
                                UpdateState::Idle => {
                                    ui.text(format!("当前 v{CURRENT_VERSION}"))
                                        .text_sm()
                                        .muted();
                                }
                                UpdateState::Checking => {
                                    ui.container(Style::row().gap(6).items_center()).children(
                                        |ui| {
                                            ui.spinner().size(12);
                                            ui.text("检查中…").text_sm().muted();
                                        },
                                    );
                                }
                                UpdateState::UpToDate => {
                                    ui.container(Style::row().gap(6).items_center()).children(
                                        |ui| {
                                            ui.icon(IconName::Check).size(13).text_color(p.success);
                                            ui.text("已是最新").text_sm().muted();
                                        },
                                    );
                                }
                                UpdateState::Available(info) => {
                                    ui.text(format!("发现新版本 v{}", info.version))
                                        .text_sm()
                                        .text_color(p.accent);
                                }
                                UpdateState::Downloading(ver) => {
                                    ui.container(Style::row().gap(6).items_center()).children(
                                        |ui| {
                                            ui.spinner().size(12);
                                            ui.text(format!("正在更新 v{ver}…")).text_sm().muted();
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
                });
            });

        ui.separator();

        // 3. Settings footer
        ui.container(
            Style::row()
                .w_fill()
                .px(14)
                .py(7)
                .bg(p.footer)
                .items_center()
                .justify_between(),
        )
        .drag_window()
        .children(|ui| {
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    if ui.button("刷新应用").ghost().small().clicked() {
                        reload_now = true;
                    }
                    if ui
                        .button("退出")
                        .icon(IconName::Power)
                        .ghost()
                        .small()
                        .clicked()
                    {
                        quit_now = true;
                    }
                });

            ui.container(Style::row().gap(5).items_center())
                .children(|ui| {
                    ui.kbd("Esc");
                    ui.text("返回").text_sm().muted();
                });
        });

        if go_back {
            self.back_to_search();
        } else if let Some(preset) = apply_preset {
            self.apply_hotkey(&preset);
        } else if apply_draft {
            let draft = self.hotkey_draft.clone();
            self.apply_hotkey(&draft);
        } else if check_now {
            self.updater.start_check(ui.waker());
        } else if download_now {
            if let UpdateState::Available(info) = self.updater.state.clone() {
                self.updater.start_download(info, ui.waker());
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

        if !self.checked_on_boot {
            self.checked_on_boot = true;
            self.updater.start_check(waker.clone());
        }

        let auto_mode =
            self.config.update_mode == UpdateMode::Auto && self.updater.supports_silent_auto();
        self.updater.poll(auto_mode, &waker);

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
        let mut activation_token: Option<String> = None;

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

        if toggle {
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
        }
        if ui.shortcut_pressed(Shortcut::new(',').ctrl()) {
            match self.view {
                View::Search => self.open_settings(),
                View::Settings => self.back_to_search(),
            }
        }

        let p = &Palette::DARK;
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

fn flint_theme() -> Theme {
    Theme::dark().with_accent(Palette::DARK.accent)
}

fn window_options(start_hidden: bool) -> Options {
    let theme = flint_theme();
    Options::new("Flint")
        .app_id(APP_ID)
        .size(620, 440)
        .centered()
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(!start_hidden)
        .appearance(Appearance::Dark)
        .themes(theme, theme)
}

fn main() -> Result<(), cpui::Error> {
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
    let shortcuts = match GlobalShortcuts::new(APP_ID) {
        Ok(gs) => Some(gs),
        Err(err) => {
            eprintln!("[flint] GlobalShortcuts unavailable: {err}");
            None
        }
    };

    cpui::run(
        window_options(start_hidden),
        Launcher::new(instance, shortcuts, config),
    )
}
