mod git_account;
mod local;
mod sync;
mod window;
use super::*;
use crate::i18n::Language;
use crate::storage::Provider;
use crate::{auth, zotero};
use dialog::menu_item;
use gpui_component::{
    IndexPath, Selectable as _, Sizable as _,
    button::{ButtonRounded, ButtonVariants as _},
    select::{SearchableVec, Select, SelectEvent, SelectState},
    switch::Switch,
};
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "visual-tests")]
pub(crate) use window::settings_scene;
pub(crate) use window::{SettingsWindow, current, is_open_for, open_from_picker, open_github};
fn tabs() -> [(&'static str, &'static str); 4] {
    [
        (tr!("settings.editor"), "pencil"),
        (tr!("settings.pdf"), "file-spreadsheet"),
        (tr!("settings.files"), "folder"),
        (tr!("settings.integrations"), "settings"),
    ]
}

pub(crate) struct SettingsUpdate {
    source: EntityId,
    pub(crate) values: Settings,
}
impl Global for SettingsUpdate {}

// Translated titles are never written into the theme preference.
#[derive(Clone)]
pub(super) struct ThemeChoice(String);
impl gpui_component::select::SelectItem for ThemeChoice {
    type Value = String;
    fn value(&self) -> &String {
        &self.0
    }
    fn title(&self) -> SharedString {
        match self.0.as_str() {
            "Dark" => tr!("settings.dark"),
            "System" => tr!("settings.system"),
            _ => tr!("settings.light"),
        }
        .into()
    }
}

pub(super) struct Preferences {
    pub tab: usize,
    pub theme_select: Entity<SelectState<SearchableVec<ThemeChoice>>>,
    language_select: Entity<SelectState<SearchableVec<Language>>>,
    language_focus: FocusHandle,
    pub theme_focus: FocusHandle,
    font: Entity<InputState>,
    patterns: Entity<TextareaState>,
    history: local::Fields,
    pub base: Entity<InputState>,
    pub model: Entity<InputState>,
    pub api_key: Entity<InputState>,
    pub zotero_key: Entity<InputState>,
    github: git_account::Login,
    integrations_scroll: ScrollHandle,
    pub status: String,
    pub catalog: Option<(String, Vec<String>)>,
    pub busy: bool,
    zotero_request: bool,
    pub confirm_login: bool,
    pub cancel: Arc<AtomicBool>,
    collections: Vec<zotero::Collection>,
}
impl Preferences {
    pub fn new(settings: &Settings, w: &mut Window, cx: &mut Context<SettingsWindow>) -> Self {
        let themes = vec!["Light".to_owned(), "Dark".to_owned(), "System".to_owned()];
        let selected_theme = themes.iter().position(|theme| theme == &settings.theme);
        let theme_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(themes.into_iter().map(ThemeChoice).collect::<Vec<_>>()),
                selected_theme.map(IndexPath::new),
                w,
                cx,
            )
        });
        let theme_focus = theme_select.read(cx).focus_handle(cx);
        cx.subscribe_in(
            &theme_select,
            w,
            |s, _, event: &SelectEvent<SearchableVec<ThemeChoice>>, w, cx| {
                if let SelectEvent::Confirm(Some(theme)) = event
                    && s.settings.theme != *theme
                {
                    s.settings.theme = theme.clone();
                    s.p(w).apply(w, cx);
                    s.save_settings(cx);
                    cx.notify();
                }
            },
        )
        .detach();
        let language_select = cx.new(|cx| {
            let index = Language::ALL.iter().position(|l| *l == settings.language);
            SelectState::new(
                SearchableVec::new(Language::ALL.to_vec()),
                index.map(IndexPath::new),
                w,
                cx,
            )
            .searchable(true)
        });
        let language_focus = language_select.read(cx).focus_handle(cx);
        cx.subscribe_in(
            &language_select,
            w,
            |s, _, event: &SelectEvent<SearchableVec<Language>>, _, cx| {
                if let SelectEvent::Confirm(Some(language)) = event
                    && s.settings.language != *language
                {
                    s.settings.language = *language;
                    s.save_settings(cx);
                    cx.notify();
                }
            },
        )
        .detach();
        let font =
            cx.new(|cx| InputState::new(w, cx).default_value(settings.font_size.to_string()));
        let patterns = cx.new(|cx| {
            TextareaState::new(w, cx)
                .rows(32)
                .default_value(settings.patterns.clone())
        });
        cx.subscribe_in(&font, w, |v, f, ev: &InputEvent, w, cx| {
            if matches!(
                ev,
                InputEvent::Change | InputEvent::Blur | InputEvent::PressEnter { .. }
            ) {
                if let Ok(n) = value(f, cx).parse::<u16>() {
                    let size = n.clamp(10, 24) as u8;
                    if v.settings.font_size != size {
                        v.settings.font_size = size;
                        v.save_settings(cx);
                        cx.notify();
                    }
                }
                if !matches!(ev, InputEvent::Change) {
                    set_input(f, v.settings.font_size.to_string(), w, cx);
                }
            }
        })
        .detach();
        cx.subscribe(&patterns, |v, f, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let text = f.read(cx).value().to_string();
                if v.settings.patterns != text {
                    v.settings.patterns = text;
                    v.save_settings(cx);
                    cx.notify();
                }
            }
        })
        .detach();
        let base = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("https://api.openai.com/v1")
                .default_value(settings.base_url.clone())
        });
        let model = cx
            .new(|cx| localized_input("input.model", w, cx).default_value(settings.model.clone()));
        let api_key = cx.new(|cx| localized_input("input.api_key", w, cx).masked(true));
        let zotero_key = cx.new(|cx| localized_input("input.zotero_key", w, cx).masked(true));
        Self {
            theme_select,
            language_select,
            language_focus,
            theme_focus,
            font,
            patterns,
            history: local::Fields::new(&settings.local_history, w, cx),
            tab: 0,
            base,
            model,
            api_key,
            zotero_key,
            github: git_account::Login::new(w, cx),
            integrations_scroll: ScrollHandle::new(),
            catalog: None,
            status: String::new(),
            busy: false,
            zotero_request: false,
            confirm_login: false,
            cancel: Default::default(),
            collections: vec![],
        }
    }
}
fn heading(name: impl Into<SharedString>, desc: impl Into<SharedString>, p: Palette) -> Div {
    col()
        .gap(px(4.))
        .flex_1()
        .child(title(name))
        .child(label(desc, 14., 20.).w_full().text_color(p.muted))
}
fn option_row(name: impl Into<SharedString>, desc: impl Into<SharedString>, p: Palette) -> Div {
    row()
        .gap(px(12.))
        .items_start()
        .w_full()
        .flex_shrink_0()
        .child(heading(name, desc, p))
}
fn section_label(name: &'static str, p: Palette) -> Div {
    label(name, 12., 16.)
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.secondary)
        .mb(px(2.))
}
fn menu_choice(
    key: &'static str,
    text: impl Into<SharedString>,
    p: Palette,
    cx: &mut Context<SettingsWindow>,
) -> gpui_component::button::Button {
    button(key)
        .outline()
        .small()
        .w(px(176.))
        .border_color(p.border)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(label(text, 13., 18.).truncate().flex_1())
                .child(icon("chevron-down", 14.).text_color(p.muted)),
        )
        .on_click(cx.listener(move |v, e: &ClickEvent, _, cx| v.menu(key, e.position(), cx)))
}
impl Drop for Preferences {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
impl SettingsWindow {
    fn save_settings(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = SettingsUpdate::publish(&self.store, &self.settings, cx) {
            self.prefs.status = tr!("settings.save_error", error = format!("{error:#}"));
        }
    }

    fn sync_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(was) = SettingsUpdate::apply(&mut self.settings, cx) else {
            return;
        };
        let account_changed = was.chatgpt_account != self.settings.chatgpt_account;
        let endpoint_changed = was.base_url != self.settings.base_url;
        let provider_changed = was.provider != self.settings.provider;
        let zotero_changed = was.zotero_user != self.settings.zotero_user
            || was.zotero_session_only != self.settings.zotero_session_only;
        if account_changed || endpoint_changed || provider_changed || zotero_changed {
            self.prefs.cancel.store(true, Ordering::Relaxed);
            self.prefs.busy = false;
            self.prefs.cancel = Default::default();
            self.prefs.status.clear();
            self.menu = None;
        }
        if self.settings.chatgpt_seen || self.settings.chatgpt_account.is_none() {
            self.prefs.confirm_login = false;
        }
        if zotero_changed {
            self.prefs.collections.clear();
            set_input(&self.prefs.zotero_key, "", w, cx);
        }
        if endpoint_changed {
            self.prefs.catalog = None;
            set_input(&self.prefs.api_key, "", w, cx);
            set_input(&self.prefs.base, self.settings.base_url.clone(), w, cx);
        }
        if endpoint_changed || was.model != self.settings.model {
            set_input(&self.prefs.model, self.settings.model.clone(), w, cx);
        }
        if was.patterns != self.settings.patterns {
            self.prefs.patterns.update(cx, |s, cx| {
                s.set_value(self.settings.patterns.clone(), w, cx)
            });
        }
        if was.font_size != self.settings.font_size {
            set_input(&self.prefs.font, self.settings.font_size.to_string(), w, cx);
        }
        if was.local_history != self.settings.local_history {
            self.prefs
                .history
                .update(&self.settings.local_history, w, cx);
        }
        if was.language != self.settings.language {
            self.prefs.language_select.update(cx, |select, cx| {
                select.set_selected_value(&self.settings.language, w, cx)
            });
        }
        if was.theme != self.settings.theme {
            let theme = self.settings.theme.clone();
            self.prefs
                .theme_select
                .update(cx, |select, cx| select.set_selected_value(&theme, w, cx));
            self.p(w).apply(w, cx);
        }
        cx.notify();
    }

    fn toggle(
        &self,
        id: &'static str,
        name: &'static str,
        desc: impl Into<SharedString>,
        key: fn(&mut Settings) -> &mut bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let checked = *key(&mut self.settings.clone());
        option_row(name, desc, p).child(
            Switch::new(id)
                .checked(checked)
                .accessibility_label(name)
                .on_change(cx.listener(move |s, checked, _, cx| {
                    let value = key(&mut s.settings);
                    *value = *checked;
                    s.save_settings(cx);
                    cx.notify()
                })),
        )
    }
    fn editor_settings(&self, p: Palette, width: f32, cx: &mut Context<Self>) -> Div {
        col()
            .gap(px(20.))
            .w(px(width))
            .child(
                col()
                    .w(px(width))
                    .gap(px(14.))
                    .child(section_label(tr!("settings.appearance"), p))
                    .child(
                        option_row(tr!("settings.theme"), tr!("settings.theme_note"), p)
                            .w(px(width))
                            .child(
                                div().w(px(176.)).h(px(36.)).flex_shrink_0().child(
                                    Select::new(&self.prefs.theme_select)
                                        .accessibility_label(tr!("settings.theme")),
                                ),
                            ),
                    )
                    .child(
                        option_row(
                            tr!("settings.ui_language"),
                            tr!("settings.language_note"),
                            p,
                        )
                        .w(px(width))
                        .child(
                            div().w(px(176.)).h(px(36.)).flex_shrink_0().child(
                                Select::new(&self.prefs.language_select)
                                    .accessibility_label(tr!("settings.ui_language"))
                                    .search_placeholder(tr!("settings.find_language")),
                            ),
                        ),
                    )
                    .child(
                        option_row(tr!("settings.font"), tr!("settings.font_note"), p)
                            .w(px(width))
                            .child(
                                row()
                                    .w(px(96.))
                                    .h(px(36.))
                                    .rounded_full()
                                    .bg(p.hover)
                                    .px(px(13.))
                                    .child(
                                        Input::new(&self.prefs.font)
                                            .appearance(false)
                                            .bordered(false)
                                            .text_size(px(14.))
                                            .p_0(),
                                    ),
                            ),
                    ),
            )
            .child(
                col()
                    .w(px(width))
                    .gap(px(14.))
                    .child(section_label(tr!("settings.editing"), p))
                    .child({
                        use crate::storage::Keymap;
                        let mut choices = row().gap(px(3.)).p(px(3.)).bg(p.hover).rounded_full();
                        for (name, map) in [
                            (tr!("chat.default"), Keymap::Default),
                            ("Vim", Keymap::Vim),
                            ("Emacs", Keymap::Emacs),
                        ] {
                            choices = choices.child(
                                button(("keymap", map as usize))
                                    .label(name)
                                    .small()
                                    .when(self.settings.keymap == map, |b| b.bg(p.card))
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.settings.keymap = map;
                                        s.save_settings(cx);
                                        cx.notify();
                                    })),
                            );
                        }
                        option_row(tr!("settings.keys"), tr!("settings.keys_note"), p)
                            .child(choices)
                    })
                    .child(self.toggle(
                        "autofmt",
                        tr!("settings.format"),
                        tr!("settings.format_note"),
                        |s| &mut s.auto_format,
                        p,
                        cx,
                    ))
                    .child(self.toggle(
                        "autocompile",
                        tr!("settings.compile"),
                        tr!("settings.compile_note"),
                        |s| &mut s.realtime,
                        p,
                        cx,
                    ))
                    .child(self.toggle(
                        "hover",
                        tr!("settings.equations"),
                        tr!("settings.equations_note"),
                        |s| &mut s.hover,
                        p,
                        cx,
                    ))
                    .child(self.toggle(
                        "spelling",
                        tr!("settings.spelling"),
                        tr!("settings.spelling_note"),
                        |s| &mut s.spelling,
                        p,
                        cx,
                    ))
                    .child(self.toggle(
                        "wrap",
                        tr!("settings.nowrap"),
                        tr!("settings.nowrap_note"),
                        |s| &mut s.nowrap,
                        p,
                        cx,
                    )),
            )
            .child(self.local_history_settings(p, cx))
    }
    fn file_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        col()
            .w_full()
            .gap(px(24.))
            .flex_shrink_0()
            .child(self.toggle(
                "filter",
                tr!("settings.hide"),
                tr!("settings.hide_note"),
                |s| &mut s.hide_files,
                p,
                cx,
            ))
            .child(
                col()
                    .w_full()
                    .gap(px(4.))
                    .child(title(tr!("settings.patterns")))
                    .child(label(tr!("settings.patterns_note"), 14., 20.).text_color(p.muted))
                    .child(
                        col()
                            .w_full()
                            .h(px(846.))
                            .rounded(px(12.))
                            .mt(px(2.))
                            .border_1()
                            .border_color(p.border)
                            .bg(if p.dark { p.code } else { rgb(0xececea).into() })
                            .child(
                                Textarea::new(&self.prefs.patterns)
                                    .appearance(false)
                                    .bordered(false)
                                    .font_family(MONO)
                                    .text_size(px(14.))
                                    .line_height(px(21.))
                                    .h(px(846.)),
                            ),
                    )
                    .child(
                        button("reset-patterns")
                            .h(px(32.))
                            .w(px(132.))
                            .border_1()
                            .border_color(p.border)
                            .child(tr!("settings.reset"))
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.settings.patterns = Settings::default().patterns;
                                s.save_settings(cx);
                                s.prefs.patterns.update(cx, |f, cx| {
                                    f.set_value(s.settings.patterns.clone(), w, cx)
                                });
                                cx.notify()
                            })),
                    ),
            )
    }
    fn pdf_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        col()
            .gap(px(24.))
            .w_full()
            .child(self.toggle(
                "invert",
                tr!("settings.dark_pdf"),
                tr!("settings.dark_pdf_note"),
                |s| &mut s.invert_pdf,
                p,
                cx,
            ))
            .child(self.toggle(
                "pdf-zoom",
                tr!("settings.zoom"),
                tr!(
                    "settings.zoom_note",
                    plus = crate::runtime::shortcut_label(","),
                    minus = crate::runtime::shortcut_label("−"),
                    reset = crate::runtime::shortcut_label("0")
                ),
                |s| &mut s.pdf_zoom_shortcuts,
                p,
                cx,
            ))
    }
    pub(super) fn finish_welcome(&mut self, cx: &mut Context<Self>) {
        self.prefs.confirm_login = false;
        self.settings.chatgpt_seen = true;
        self.save_settings(cx);
        cx.notify()
    }
    pub(super) fn plan_welcome(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        overlay().child(
            col()
                .max_w(relative(0.94))
                .w(px(432.))
                .p(px(24.))
                .gap(px(14.))
                .rounded(px(22.))
                .bg(p.card)
                .shadow(panel_shadows().to_vec())
                .child(label(tr!("settings.welcome"), 20., 28.).font_weight(FontWeight::SEMIBOLD))
                .child(label(tr!("settings.welcome_note"), 14., 21.).text_color(p.nav))
                .child(
                    row()
                        .mt(px(6.))
                        .gap(px(16.))
                        .justify_end()
                        .child(
                            button("welcome-usage")
                                .px(px(6.))
                                .h(px(36.))
                                .text_color(rgb(BLUE))
                                .child(tr!("chat.usage"))
                                .on_click(|_, _, cx| cx.open_url(auth::USAGE)),
                        )
                        .child(
                            button("welcome-done")
                                .px(px(20.))
                                .h(px(36.))
                                .bg(p.btn)
                                .text_color(p.btn_text)
                                .child(tr!("settings.continue"))
                                .on_click(cx.listener(|s, _, _, cx| s.finish_welcome(cx))),
                        ),
                ),
        )
    }
    fn plan_error(&mut self, e: &anyhow::Error, cx: &mut Context<Self>) {
        if self.settings.plan_failure(e) {
            self.prefs.status = format!("{e:#}");
            self.prefs.confirm_login = false;
            self.save_settings(cx);
        }
    }

    fn refresh_plan(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(account) = self.settings.chatgpt_account.clone() {
            self.connection(
                Network::Models(auth::OPENAI.into(), String::new(), Some(account)),
                w,
                cx,
            );
        }
    }
    pub(super) fn render_settings(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let selected = self.prefs.tab;
        let sidebar_width = if f32::from(w.viewport_size().width) > 970. {
            212.
        } else {
            186.
        };
        let content_width = (f32::from(w.viewport_size().width) - sidebar_width - 48.)
            .min(720.)
            .max(0.);
        let mut side = col()
            .w(px(sidebar_width))
            .flex_shrink_0()
            .gap(px(2.))
            .p(px(8.))
            .bg(p.side)
            .border_r_1()
            .border_color(p.border);
        for (i, (text, sym)) in tabs().iter().copied().enumerate() {
            side = side.child(
                button(("settings-tab", i))
                    .ghost()
                    .small()
                    .w_full()
                    .h(px(36.))
                    .px(px(10.))
                    .rounded(ButtonRounded::Medium)
                    .selected(selected == i)
                    .child(row().w_full().gap(px(8.)).child(icon(sym, 16.)).child(text))
                    .on_click(cx.listener(move |v, _, _, cx| v.select_tab(i, cx))),
            );
        }
        let body = match selected {
            0 => self.editor_settings(p, content_width, cx),
            1 => self.pdf_settings(p, cx),
            2 => self.file_settings(p, cx),
            _ => self.integrations(p, cx),
        };
        let content = col()
            .id(("settings-content", selected))
            .when(selected == 0, |c| {
                c.track_scroll(&self.prefs.history.scroll)
            })
            .when(selected == 3, |c| {
                c.track_scroll(&self.prefs.integrations_scroll)
            })
            .flex_1()
            .w_full()
            .items_stretch()
            .p(px(24.))
            .overflow_y_scroll()
            .child(
                col()
                    .w(px(content_width))
                    .flex_shrink_0()
                    .child(
                        label(tabs()[selected].0, 18., 28.)
                            .font_weight(FontWeight::MEDIUM)
                            .mb(px(if selected == 3 { 0. } else { 24. })),
                    )
                    .child(body),
            );
        row()
            .size_full()
            .items_stretch()
            .overflow_hidden()
            .bg(p.app)
            .child(side)
            .child(content)
    }

    pub(super) fn api_choices(&self, cx: &App) -> &[String] {
        let Ok(base) = crate::net::canonical_base(&value(&self.prefs.base, cx)) else {
            return &[];
        };
        if let Some((endpoint, choices)) = &self.prefs.catalog
            && endpoint == &base
        {
            return choices;
        }
        if self.settings.base_url == base {
            &self.settings.models
        } else {
            &[]
        }
    }
    pub(super) fn setting_options(
        &self,
        mut menu: Div,
        key: &'static str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> (Div, usize, f32) {
        let opts: Vec<(String, String)> = match key {
            "api" => vec![
                ("responses".into(), "Responses".into()),
                ("chat".into(), "Chat Completions".into()),
            ],
            "models" => self
                .api_choices(cx)
                .iter()
                .map(|s| (s.clone(), s.clone()))
                .collect(),
            "plan-models" => self.settings.plan_models.clone(),
            "accounts" => self.settings.registrations.clone(),
            _ => ["Light", "Dark", "System"]
                .iter()
                .map(|s| (s.to_string(), s.to_string()))
                .collect(),
        };
        let mut list = col()
            .id("setting-choices")
            .max_h(px(320.))
            .overflow_y_scroll();
        let n = opts.len();
        for (i, (id, name)) in opts.into_iter().enumerate() {
            list = list.child(
                menu_item(("setting-option", i), "", name, p)
                    .flex_shrink_0()
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.menu = None;
                        match key {
                            "theme" => {
                                v.settings.theme = id.clone();
                                v.p(w).apply(w, cx);
                            }
                            "api" => v.settings.use_responses = id == "responses",
                            "models" => {
                                set_input(&v.prefs.model, id.clone(), w, cx);
                                cx.notify();
                                return;
                            }
                            "plan-models" => v.settings.chatgpt_model = id.clone(),
                            "accounts" => {
                                v.connection(Network::Login(Some(id.clone())), w, cx);
                                return;
                            }
                            _ => {}
                        }
                        v.save_settings(cx);
                        cx.notify()
                    })),
            );
        }
        menu = menu.child(list);
        (
            menu,
            n.min(10),
            if key.ends_with("models") || key == "accounts" {
                280.
            } else {
                176.
            },
        )
    }
    fn connection(&mut self, op: Network, w: &mut Window, cx: &mut Context<Self>) {
        let signing_out = matches!(op, Network::Logout(_));
        let plan_refresh = matches!(&op, Network::Models(_, _, Some(_)));
        if let Network::Models(base, key, None) = &op
            && key.trim().is_empty()
            && let Ok(base) = crate::net::canonical_base(base)
            && let Err(e) = auth::check_api_session(&self.settings, &base)
        {
            self.prefs.status = e.to_string();
            cx.notify();
            return;
        }
        if signing_out {
            self.prefs.cancel.store(true, Ordering::Relaxed);
            self.prefs.confirm_login = false;
            self.settings.disconnect_plan();
            self.save_settings(cx);
            self.menu = None;
        } else if self.prefs.busy {
            return;
        }
        self.prefs.busy = true;
        self.prefs.zotero_request = matches!(
            op,
            Network::Zotero(_) | Network::Collections(_) | Network::Bib(..)
        );
        self.prefs.status = op.progress().to_string();
        self.prefs.cancel = Default::default();
        let cancel = self.prefs.cancel.clone();
        let generation = cancel.clone();
        let login = match if matches!(op, Network::Login(_)) {
            self.store.host_id()
        } else {
            Ok(String::new())
        } {
            Ok(id) => id,
            Err(e) => {
                self.prefs.busy = false;
                self.prefs.status = format!("{e:#}");
                cx.notify();
                return;
            }
        };
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_spawn(async move { op.execute(login, cancel) })
                .await;
            let _ = this.update_in(cx, |v, w, cx| {
                if !Arc::ptr_eq(&generation, &v.prefs.cancel) {
                    return;
                }
                v.prefs.busy = false;
                if v.prefs.zotero_request && generation.load(Ordering::Relaxed) {
                    v.prefs.status = tr!("settings.cancelled").into();
                    cx.notify();
                    return;
                }
                match result {
                    Ok(done) => match v.applied(done, w, cx) {
                        Ok(msg) => v.prefs.status = msg,
                        Err(e) => v.prefs.status = format!("{e:#}"),
                    },
                    Err(e)
                        if plan_refresh
                            && (auth::needs_reconnect(&e) || auth::needs_consent(&e)) =>
                    {
                        v.plan_error(&e, cx)
                    }
                    Err(e) if signing_out => {
                        v.prefs.status = tr!("settings.sign_out_error", error = format!("{e:#}"))
                    }
                    Err(e) => v.prefs.status = format!("{e:#}"),
                }
                v.save_settings(cx);
                cx.notify();
            });
        })
        .detach();
    }
    fn disconnect_zotero(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.prefs.busy && self.prefs.zotero_request {
            self.prefs.cancel.store(true, Ordering::Relaxed);
            self.prefs.cancel = Default::default();
            self.prefs.busy = false;
        }
        let result = zotero::disconnect(&mut self.settings);
        self.prefs.collections.clear();
        set_input(&self.prefs.zotero_key, "", w, cx);
        self.save_settings(cx);
        self.prefs.status = match result {
            Ok(()) => tr!("settings.disconnected").into(),
            Err(e) => tr!("settings.disconnect_error", e = e),
        };
        cx.notify();
    }
    fn applied(&mut self, op: Outcome, w: &mut Window, cx: &mut Context<Self>) -> Result<String> {
        Ok(match op {
            Outcome::Catalog(models, plan, base) => {
                ensure!(!models.is_empty(), "{}", tr!("settings.no_models"));
                if plan {
                    self.settings.plan_catalog(models)?;
                } else {
                    ensure!(
                        crate::net::canonical_base(&value(&self.prefs.base, cx))? == base,
                        "{}",
                        tr!("settings.base_changed")
                    );
                    let choices: Vec<_> = models.into_iter().map(|m| m.0).collect();
                    if value(&self.prefs.model, cx).trim().is_empty() {
                        set_input(&self.prefs.model, choices[0].clone(), w, cx);
                    }
                    self.prefs.catalog = Some((base, choices));
                }
                tr!("settings.refreshed").into()
            }
            Outcome::Login(id, name, models) => {
                if self.settings.chatgpt_account.as_deref() != Some(&id) {
                    self.settings.plan_models.clear();
                    self.settings.chatgpt_model.clear();
                }
                let temporary = auth::temporary_plan(&id);
                self.settings.remember_registration(id, name);
                self.settings.chatgpt_session_only = temporary;
                self.settings.plan_disabled = false;
                self.settings.provider = Provider::ChatGPT;
                if let Err(e) = &models
                    && (auth::needs_consent(e) || auth::needs_reconnect(e))
                {
                    self.plan_error(e, cx);
                    return Ok(e.to_string());
                }
                if !self.settings.chatgpt_seen {
                    self.prefs.confirm_login = true;
                    self.focus.focus(w, cx);
                }
                self.applied(Outcome::Catalog(models?, true, String::new()), w, cx)?;
                if temporary {
                    tr!("settings.session_only").into()
                } else {
                    tr!("settings.connected").into()
                }
            }
            Outcome::Logout(id, result) => {
                if !result.remembered {
                    self.settings.registrations.retain(|(key, _)| key != &id);
                }
                if result.confirmed {
                    tr!("settings.signed_out").into()
                } else {
                    tr!("settings.revoke").into()
                }
            }
            Outcome::Zotero(account) => {
                account.save(&mut self.settings)?;
                self.prefs.collections.clear();
                set_input(&self.prefs.zotero_key, "", w, cx);
                if self.settings.zotero_session_only {
                    tr!("settings.zotero_session").into()
                } else {
                    tr!("settings.zotero_connected").into()
                }
            }
            Outcome::Collections(items) => {
                self.prefs.collections = items;
                String::new()
            }
            Outcome::Bib(collection, new) => {
                let project = self
                    .project
                    .as_ref()
                    .context(tr!("settings.open_project"))?;
                let view = project.view.upgrade().context(tr!("settings.closed"))?;
                project.window.update(cx, |_, w, cx| {
                    view.update(cx, |s, cx| s.sync_bibliography(collection, new, w, cx))
                })??
            }
        })
    }
    fn save_connection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let model = value(&self.prefs.model, cx).trim().to_owned();
        let key = value(&self.prefs.api_key, cx);
        let base = value(&self.prefs.base, cx);
        if self.prefs.busy {
            self.prefs.status = tr!("settings.busy").into();
            cx.notify();
            return;
        }
        if key.trim().is_empty()
            && let Ok(base) = crate::net::canonical_base(&base)
            && let Err(e) = auth::check_api_session(&self.settings, &base)
        {
            self.prefs.status = e.to_string();
            cx.notify();
            return;
        }
        if model.is_empty() {
            self.prefs.status = tr!("settings.enter_model").into();
            cx.notify();
            return;
        }
        match auth::save_api(&self.settings.base_url, &base, &key) {
            Ok(base) => {
                if self.settings.base_url != base {
                    self.settings.favorites.clear();
                }
                self.settings.models = self.api_choices(cx).to_vec();
                self.prefs.catalog = None;
                self.settings.api_session_only = auth::temporary_api(&base);
                self.settings.base_url = base;
                self.settings.model = model.clone();
                if !self.settings.models.contains(&model) {
                    self.settings.models.insert(0, model);
                }
                set_input(&self.prefs.api_key, "", w, cx);
                self.settings.provider = Provider::Compatible;
                self.save_settings(cx);
                self.prefs.status = if auth::temporary_api(&self.settings.base_url) {
                    tr!("settings.memory").into()
                } else {
                    tr!("settings.saved").into()
                };
            }
            Err(e) => self.prefs.status = format!("{e:#}"),
        }
        cx.notify();
    }
    pub(super) fn integrations(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let api = self.settings.provider == Provider::Compatible;
        let busy = self.prefs.busy;
        let top = label(tr!("settings.intro"), 14., 20.).text_color(p.muted);
        let card = || {
            col()
                .w_full()
                .rounded(px(16.))
                .p(px(16.))
                .border_1()
                .border_color(p.border)
                .bg(p.card.opacity(0.30))
                .gap(px(16.))
                .flex_shrink_0()
        };
        let regular = |key: &'static str, name: &'static str| {
            button(key)
                .px(px(14.))
                .h(px(36.))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .child(name)
        };
        let primary = |key: &'static str, name: &'static str| {
            button(key)
                .px(px(16.))
                .h(px(36.))
                .bg(p.btn)
                .text_color(p.btn_text)
                .child(name)
        };
        let z = self.settings.zotero_user.clone();
        let mut zot = card().child(
            row()
                .gap(px(12.))
                .child(
                    col().flex_1().child(title("Zotero")).child(
                        label(
                            z.as_ref()
                                .map(|(_, n)| tr!("settings.user", n = n))
                                .unwrap_or(tr!("settings.disconnected_status").into()),
                            14.,
                            20.,
                        )
                        .text_color(p.muted),
                    ),
                )
                .child(div().size(px(8.)).rounded_full().bg(if z.is_some() {
                    rgb(0x10b981).into()
                } else {
                    p.muted.opacity(0.3)
                })),
        );
        if let Some((id, _)) = z {
            let user = id.clone();
            zot = zot.child(
                row()
                    .gap(px(8.))
                    .child(
                        regular("zotero-collections", tr!("settings.collections")).on_click(
                            cx.listener(move |v, _, w, cx| {
                                v.connection(Network::Collections(user.clone()), w, cx)
                            }),
                        ),
                    )
                    .child(spacer())
                    .child(
                        regular("zotero-off", tr!("github.disconnect"))
                            .on_click(cx.listener(|v, _, w, cx| v.disconnect_zotero(w, cx))),
                    ),
            );
            let target = self.project.as_ref().filter(|p| p.view.upgrade().is_some());
            if !self.prefs.collections.is_empty() {
                let label_text = target
                    .map(|p| tr!("settings.sync", path = p.root.display()))
                    .unwrap_or_else(|| tr!("settings.open_sync").into());
                zot = zot.child(label(label_text, 12., 16.).text_color(p.muted).truncate());
            }
            if let Some(target) = target {
                for (i, c) in self.prefs.collections.iter().enumerate() {
                    let c = c.clone();
                    let user = id.clone();
                    let synced = self
                        .store
                        .get::<Option<zotero::Synced>>(&format!(
                            "collection:{}:{id}:{}",
                            target.root.display(),
                            c.key
                        ))
                        .is_some();
                    zot = zot.child(
                        row()
                            .gap(px(12.))
                            .child(title(c.name.clone()).flex_1())
                            .child(label(c.count.to_string(), 12., 16.).text_color(p.muted))
                            .child(
                                button(("bib", i))
                                    .px(px(12.))
                                    .h(px(28.))
                                    .bg(p.btn)
                                    .text_color(p.btn_text)
                                    .child(if synced {
                                        tr!("git.sync")
                                    } else {
                                        tr!("settings.import")
                                    })
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.connection(Network::Bib(user.clone(), c.clone()), w, cx)
                                    })),
                            ),
                    );
                }
            }
        } else {
            zot =
                zot.child(
                    row()
                        .gap(px(8.))
                        .child(regular("zotero-auth", tr!("settings.oauth")).on_click(
                            cx.listener(|s, _, w, cx| s.connection(Network::Zotero(None), w, cx)),
                        ))
                        .child(spacer().child(field(&self.prefs.zotero_key, p)))
                        .child(primary("zotero-key", tr!("settings.validate")).on_click(
                            cx.listener(|s, _, w, cx| {
                                s.connection(
                                    Network::Zotero(Some(value(&s.prefs.zotero_key, cx))),
                                    w,
                                    cx,
                                )
                            }),
                        )),
                );
        }

        let selected = self
            .settings
            .chatgpt_account
            .clone()
            .filter(|id| auth::is_registration(id));
        let mut plan = card().child(
            row()
                .gap(px(12.))
                .flex_wrap()
                .child(
                    col()
                        .flex_1()
                        .min_w(px(160.))
                        .child(title("ChatGPT"))
                        .child(
                            label(
                                selected
                                    .as_ref()
                                    .and_then(|_| self.settings.registration_label())
                                    .map(|s| {
                                        if self.settings.chatgpt_session_only {
                                            tr!("settings.session_account", s = s)
                                        } else {
                                            tr!("settings.account", s = s)
                                        }
                                    })
                                    .unwrap_or_else(|| tr!("settings.plan_note").into()),
                                13.,
                                18.,
                            )
                            .text_color(p.muted),
                        ),
                )
                .when(selected.is_none(), |s| {
                    s.child(
                        primary("login", tr!("settings.sign_in")).on_click(cx.listener(
                            |v, e: &ClickEvent, w, cx| match v.settings.registrations.as_slice() {
                                [] => v.connection(Network::Login(None), w, cx),
                                [(id, _)] => v.connection(Network::Login(Some(id.clone())), w, cx),
                                _ => v.menu("accounts", e.position(), cx),
                            },
                        )),
                    )
                })
                .when_some(self.settings.chatgpt_account.clone(), |s, account| {
                    s.child(
                        regular("logout", tr!("settings.sign_out")).on_click(cx.listener(
                            move |v, _, w, cx| {
                                v.connection(Network::Logout(account.clone()), w, cx)
                            },
                        )),
                    )
                }),
        );
        if !self.settings.registrations.is_empty() {
            plan = plan.child(
                row()
                    .gap(px(12.))
                    .flex_wrap()
                    .child(menu_choice(
                        "accounts",
                        self.settings
                            .registration_label()
                            .unwrap_or(tr!("settings.account_select"))
                            .to_string(),
                        p,
                        cx,
                    ))
                    .child(
                        regular("more-accounts", tr!("settings.account_add")).on_click(
                            cx.listener(|v, _, w, cx| v.connection(Network::Login(None), w, cx)),
                        ),
                    ),
            );
        }
        if let Some(id) = selected
            && self.settings.plan_disabled
        {
            plan = plan.child(
                row()
                    .gap(px(8.))
                    .child(
                        label(tr!("settings.disabled"), 13., 18.)
                            .flex_1()
                            .text_color(p.muted),
                    )
                    .child(
                        regular("enable-plan", tr!("settings.enable_plan")).on_click(cx.listener(
                            move |s, _, w, cx| {
                                s.connection(Network::Login(Some(id.clone())), w, cx)
                            },
                        )),
                    ),
            );
        } else if let Some(id) = self
            .settings
            .chatgpt_account
            .clone()
            .filter(|id| auth::is_registration(id))
        {
            let name = self
                .settings
                .plan_models
                .iter()
                .find(|(id, _)| id == &self.settings.chatgpt_model)
                .map(|m| m.1.clone())
                .unwrap_or(tr!("chat.select").into());
            plan = plan.child(
                row()
                    .gap(px(10.))
                    .flex_wrap()
                    .child(menu_choice("plan-models", name, p, cx))
                    .child(
                        icon_btn("refresh-plan", "refresh-cw", p)
                            .tooltip(tr!("settings.refresh"))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.connection(
                                    Network::Models(
                                        auth::OPENAI.into(),
                                        String::new(),
                                        Some(id.clone()),
                                    ),
                                    w,
                                    cx,
                                )
                            })),
                    )
                    .child(spacer())
                    .child(
                        button("manage")
                            .text_color(rgb(BLUE))
                            .text_size(px(12.))
                            .child(tr!("chat.usage"))
                            .on_click(|_, _, cx| cx.open_url(auth::USAGE)),
                    )
                    .child(
                        regular(
                            "use-plan",
                            if api {
                                tr!("settings.plan")
                            } else {
                                tr!("chat.plan")
                            },
                        )
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.settings.provider = Provider::ChatGPT;
                            v.save_settings(cx);
                            v.refresh_plan(w, cx);
                            cx.notify()
                        })),
                    ),
            );
        }
        let endpoint = card()
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        col()
                            .flex_1()
                            .child(title(tr!("settings.compatible")))
                            .child(
                                label(
                                    if api {
                                        tr!("settings.api_status")
                                    } else {
                                        tr!("settings.api_note")
                                    },
                                    13.,
                                    18.,
                                )
                                .text_color(p.muted),
                            ),
                    )
                    .child(menu_choice(
                        "api",
                        if self.settings.use_responses {
                            "Responses"
                        } else {
                            "Chat Completions"
                        },
                        p,
                        cx,
                    )),
            )
            .child(
                row()
                    .gap(px(12.))
                    .child(label(tr!("settings.base"), 13., 18.).w(px(74.)))
                    .child(spacer().child(field(&self.prefs.base, p))),
            )
            .child(
                row()
                    .gap(px(12.))
                    .child(label(tr!("input.api_key"), 13., 18.).w(px(74.)))
                    .child(spacer().child(field(&self.prefs.api_key, p)))
                    .child(
                        regular("reset-key", tr!("settings.forget")).on_click(cx.listener(
                            |v, _, w, cx| {
                                match auth::forget_api(&v.settings.base_url) {
                                    Ok(()) => {
                                        v.settings.api_session_only = false;
                                        v.save_settings(cx);
                                        v.prefs.status = tr!("settings.removed").into();
                                        set_input(&v.prefs.api_key, "", w, cx);
                                    }
                                    Err(e) => v.prefs.status = format!("{e:#}"),
                                }
                                cx.notify()
                            },
                        )),
                    ),
            )
            .child(
                row()
                    .gap(px(12.))
                    .child(label(tr!("chat.model"), 13., 18.).w(px(74.)))
                    .child(spacer().child(field(&self.prefs.model, p)))
                    .when(!self.api_choices(cx).is_empty(), |s| {
                        s.child(
                            icon_btn("model-choices", "chevron-down", p).on_click(cx.listener(
                                |s, e: &ClickEvent, _, cx| s.menu("models", e.position(), cx),
                            )),
                        )
                    })
                    .child(
                        regular("fetch", tr!("settings.fetch")).on_click(cx.listener(
                            |v, _, w, cx| {
                                v.connection(
                                    Network::Models(
                                        value(&v.prefs.base, cx),
                                        value(&v.prefs.api_key, cx),
                                        None,
                                    ),
                                    w,
                                    cx,
                                )
                            },
                        )),
                    ),
            )
            .child(
                row()
                    .gap(px(12.))
                    .child(
                        label(
                            if self.settings.api_session_only {
                                tr!("settings.key_memory")
                            } else {
                                tr!("settings.key_note")
                            },
                            12.,
                            16.,
                        )
                        .flex_1()
                        .text_color(p.muted),
                    )
                    .child(
                        primary("use-api", tr!("settings.use_api"))
                            .on_click(cx.listener(|v, _, w, cx| v.save_connection(w, cx))),
                    ),
            );
        col()
            .w_full()
            .gap(px(24.))
            .flex_shrink_0()
            .child(top)
            .child(zot)
            .when(!self.prefs.status.is_empty(), |s| {
                s.child(
                    row()
                        .child(
                            label(self.prefs.status.clone(), 13., 18.)
                                .flex_1()
                                .text_color(p.nav),
                        )
                        .when(busy, |s| {
                            s.child(regular("cancel-network", tr!("common.cancel")).on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.prefs.cancel.store(true, Ordering::Relaxed);
                                    cx.notify()
                                }),
                            ))
                        }),
                )
            })
            .child(plan)
            .child(endpoint)
            .child(self.github_card(card(), p, cx))
    }
}
enum Network {
    Login(Option<String>),
    Logout(String),
    Models(String, String, Option<String>),
    Zotero(Option<String>),
    Collections(String),
    Bib(String, zotero::Collection),
}
enum Outcome {
    Login(String, String, Result<Vec<(String, String)>>),
    Logout(String, auth::SignedOut),
    Catalog(Vec<(String, String)>, bool, String),
    Zotero(zotero::Connection),
    Collections(Vec<zotero::Collection>),
    Bib(zotero::Collection, zotero::Synced),
}
impl Network {
    fn progress(&self) -> &'static str {
        match self {
            Self::Login(_) | Self::Zotero(None) => tr!("settings.signin_progress"),
            Self::Logout(_) => tr!("settings.signout_progress"),
            Self::Models(..) => tr!("settings.fetch_progress"),
            Self::Zotero(Some(_)) => tr!("settings.validate_progress"),
            Self::Collections(_) => tr!("settings.collections_progress"),
            Self::Bib(..) => tr!("settings.sync_progress"),
        }
    }
    fn execute(self, host: String, cancel: Arc<AtomicBool>) -> Result<Outcome> {
        let result = match self {
            Self::Login(registration) => {
                let (id, name) = auth::login(&host, registration.as_deref(), cancel.clone())?;
                let models = auth::models(auth::OPENAI, "", Some(&id));
                Outcome::Login(id, name, models)
            }
            Self::Logout(id) => {
                let outcome = auth::logout(&id)?;
                Outcome::Logout(id, outcome)
            }
            Self::Models(base, key, plan) => Outcome::Catalog(
                auth::models(&base, &key, plan.as_deref())?,
                plan.is_some(),
                crate::net::canonical_base(&base)?,
            ),
            Self::Zotero(None) => Outcome::Zotero(zotero::oauth(cancel.clone())?),
            Self::Zotero(Some(k)) => Outcome::Zotero(zotero::connect(&k)?),
            Self::Collections(id) => Outcome::Collections(zotero::collections(&id, &cancel)?),
            Self::Bib(id, c) => {
                let synced = zotero::download(&id, &c, &cancel)?;
                Outcome::Bib(c, synced)
            }
        };
        if matches!(
            result,
            Outcome::Catalog(..) | Outcome::Zotero(_) | Outcome::Collections(_) | Outcome::Bib(..)
        ) {
            ensure!(
                !cancel.load(Ordering::Relaxed),
                "{}",
                tr!("settings.cancelled")
            );
        }
        Ok(result)
    }
}
