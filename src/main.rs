mod apps;
mod history;

use cpui::{
    App, AppControl, Appearance, CursorIcon, Key, Options, Shortcut, Style, Ui, Window,
};
use cpui_desktop::{Acquired, Event, GlobalShortcuts, SingleInstance};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use apps::{AppEntry, load_apps};
use history::History;

const APP_ID: &str = "io.github.wheelshed.flint";
const DEFAULT_HOTKEY: &str = "alt-space";

struct Launcher {
    instance: Option<SingleInstance>,
    shortcuts: Option<GlobalShortcuts>,
    apps: Vec<AppEntry>,
    history: History,
    matcher: Matcher,
    query: String,
    /// Indices into `self.apps`, sorted by match score + frecency.
    results: Vec<usize>,
    selected: usize,
    need_focus: bool,
    need_scroll: bool,
    was_focused: bool,
}

impl Launcher {
    fn new(instance: Option<SingleInstance>, shortcuts: Option<GlobalShortcuts>) -> Self {
        let apps = load_apps();
        let history = History::load();
        let mut launcher = Self {
            instance,
            shortcuts,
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
        self.query.clear();
        self.refilter();
        self.need_focus = true;
        self.need_scroll = true;
        self.was_focused = false;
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
}

impl App for Launcher {
    fn update(&mut self, app: &mut AppControl<'_>) {
        let mut toggle = false;
        let mut activation_token: Option<String> = None;

        if let Some(instance) = &self.instance {
            instance.wake_with(app.waker());
            for activation in instance.activations() {
                toggle = true;
                if let Some(tok) = activation.activation_token() {
                    activation_token = Some(tok.to_string());
                }
            }
        }

        if let Some(shortcuts) = &self.shortcuts {
            shortcuts.wake_with(app.waker());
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
        // Blur-to-hide: once the window has gained focus, clicking outside hides it.
        let focused = ui.window_focused();
        if self.was_focused && !focused {
            self.was_focused = false;
            ui.hide_window();
            return;
        }
        self.was_focused = focused;

        // Intercept navigation/action keys BEFORE text_input claims editing keys.
        let move_down = ui.take_key(Key::Down)
            || ui.shortcut_pressed(Shortcut::new('j').ctrl())
            || ui.shortcut_pressed(Shortcut::new('n').ctrl());
        let move_up = ui.take_key(Key::Up)
            || ui.shortcut_pressed(Shortcut::new('k').ctrl())
            || ui.shortcut_pressed(Shortcut::new('p').ctrl());
        let submit = ui.take_key(Key::Enter);
        let escape = ui.take_key(Key::Escape);

        if ui.shortcut_pressed(Shortcut::new('q').ctrl()) {
            ui.quit();
            return;
        }
        if ui.shortcut_pressed(Shortcut::new('r').ctrl()) {
            self.reload_apps();
        }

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

        let theme = ui.theme();
        let mut clicked_idx: Option<usize> = None;

        ui.container(
            Style::column()
                .w_fill()
                .h_fill()
                .bg(theme.background)
                .border(1, theme.border_strong),
        )
        .children(|ui| {
            // 1. Search bar
            ui.container(Style::row().w_fill().px(14).py(10).items_center())
                .children(|ui| {
                    let input = ui
                        .text_input(&mut self.query)
                        .placeholder("Search apps (name / pinyin / cmd)...")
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
                    ui.text("No matching applications").muted();
                });
            } else {
                let list_resp = ui
                    .list(self.results.len())
                    .row_height(48)
                    .fill()
                    .show(|ui, idx| {
                        let app = &self.apps[self.results[idx]];
                        let is_selected = idx == self.selected;

                        let row_style = Style::row()
                            .w_fill()
                            .h(48)
                            .px(16)
                            .gap(12)
                            .items_center()
                            .justify_between()
                            .bg(if is_selected {
                                theme.selection
                            } else {
                                theme.background
                            });

                        let (_, resp) = ui
                            .container(row_style)
                            .hover(|s| {
                                if is_selected {
                                    s
                                } else {
                                    s.bg(theme.muted)
                                }
                            })
                            .children_with_response(|ui| {
                                ui.container(Style::column().gap(2).w_fill()).children(|ui| {
                                    ui.text(&app.name).font_medium().truncate();
                                    ui.text(&app.subtitle).text_sm().muted().truncate();
                                });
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
            }

            ui.separator();

            // 3. Minimal footer (drag here if you want to move the window)
            ui.container(
                Style::row()
                    .w_fill()
                    .px(14)
                    .py(7)
                    .items_center()
                    .justify_between(),
            )
            .drag_window()
            .children(|ui| {
                ui.text("↑↓ / ^J^K 选择   ↵ 启动   Esc 隐藏   ^R 刷新   ^Q 退出")
                    .text_sm()
                    .muted();
                ui.text(format!("{}/{}", self.results.len(), self.apps.len()))
                    .text_sm()
                    .muted();
            });
        });

        if let Some(idx) = clicked_idx {
            self.launch_at(idx, ui);
        }
    }
}

fn window_options() -> Options {
    Options::new("Flint")
        .app_id(APP_ID)
        .size(620, 430)
        .centered()
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .appearance(Appearance::Dark)
}

fn main() -> Result<(), cpui::Error> {
    let instance = match SingleInstance::acquire(APP_ID) {
        Ok(Acquired::Held(inst)) => Some(inst),
        Ok(Acquired::Forwarded) => return Ok(()),
        Err(err) => {
            eprintln!("[flint] SingleInstance unavailable: {err}");
            None
        }
    };

    let hotkey_str =
        std::env::var("FLINT_HOTKEY").unwrap_or_else(|_| DEFAULT_HOTKEY.to_string());
    let shortcuts = match GlobalShortcuts::new(APP_ID) {
        Ok(gs) => {
            if let Some(shortcut) = Shortcut::parse(&hotkey_str) {
                if let Err(err) = gs.register(shortcut, "Toggle Flint") {
                    eprintln!(
                        "[flint] failed to register hotkey '{hotkey_str}': {err}\n\
                         Tip: bind your desktop shortcut to run `flint` directly (SingleInstance will toggle it)."
                    );
                }
            } else {
                eprintln!("[flint] invalid FLINT_HOTKEY='{hotkey_str}'");
            }
            Some(gs)
        }
        Err(err) => {
            eprintln!(
                "[flint] GlobalShortcuts unavailable: {err}\n\
                 Tip: bind your desktop shortcut to run `flint` directly."
            );
            None
        }
    };

    cpui::run(window_options(), Launcher::new(instance, shortcuts))
}
