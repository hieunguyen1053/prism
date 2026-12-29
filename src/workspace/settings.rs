mod catalog;
mod compilation;
mod controls;
#[cfg(feature = "visual-tests")]
mod exercise;
mod git_account;
mod integrations;
mod local;
mod navigation;
mod references;
mod sync;
mod window;
use super::*;
use crate::i18n::Language;
use crate::storage::Provider;
use crate::{auth, zotero};
use catalog::{Destination, Field, Group, Page, Service};
use controls::{action, option_row, section_label, small_input};
use dialog::menu_item;
use gpui_component::{
    IndexPath, Sizable as _,
    button::ButtonVariants as _,
    select::{SearchableVec, Select, SelectEvent, SelectState},
    switch::Switch,
};
use navigation::Navigation;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "visual-tests")]
pub(crate) use window::settings_scene;
pub(crate) use window::{SettingsWindow, current, is_open_for, open_from_picker, open_github};
pub(crate) struct SettingsUpdate {
    source: EntityId,
    pub(crate) values: Settings,
}
impl Global for SettingsUpdate {}

pub(crate) fn can_restart(cx: &App) -> bool {
    current(cx)
        .and_then(|(_, view)| view.upgrade())
        .is_none_or(|window| {
            let prefs = &window.read(cx).prefs;
            !prefs.busy
                && !prefs.github.busy
                && prefs.save_error.is_none()
                && prefs.api_key.read(cx).value().is_empty()
                && prefs.zotero_key.read(cx).value().is_empty()
        })
}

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
    save_error: Option<String>,
    status_for: Option<Service>,
    failed: bool,
    pub status: String,
    pub catalog: Option<(String, Vec<String>)>,
    pub busy: bool,
    zotero_request: bool,
    pub confirm_login: bool,
    pub cancel: Arc<AtomicBool>,
    libraries: Vec<zotero::Library>,
}
impl Preferences {
    fn begin_status(&mut self, service: Service) {
        self.status_for = Some(service);
        self.failed = false;
        self.status.clear();
    }

    fn fail(&mut self, message: impl Into<String>) {
        self.failed = true;
        self.status = message.into();
    }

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
                .rows(8)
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
            base,
            model,
            api_key,
            zotero_key,
            github: git_account::Login::new(w, cx),
            save_error: None,
            status_for: None,
            failed: false,
            catalog: None,
            status: String::new(),
            busy: false,
            zotero_request: false,
            confirm_login: false,
            cancel: Default::default(),
            libraries: vec![],
        }
    }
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
        .rounded(px(5.))
        .w(px(192.))
        .h(px(30.))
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
        self.prefs.save_error = SettingsUpdate::publish(&self.store, &self.settings, cx)
            .err()
            .map(|error| tr!("settings.save_error", error = format!("{error:#}")));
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
            self.prefs.status_for = None;
            self.prefs.failed = false;
            self.menu = None;
        }
        if self.settings.chatgpt_seen || self.settings.chatgpt_account.is_none() {
            self.prefs.confirm_login = false;
        }
        if zotero_changed {
            self.prefs.libraries.clear();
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
                .rounded(px(DIALOG_RADIUS))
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
                                .rounded(px(5.))
                                .px(px(6.))
                                .h(px(32.))
                                .text_color(p.accent)
                                .child(tr!("chat.usage"))
                                .on_click(|_, _, cx| cx.open_url(auth::USAGE)),
                        )
                        .child(
                            primary_button("welcome-done")
                                .child(tr!("settings.continue"))
                                .on_click(cx.listener(|s, _, _, cx| s.finish_welcome(cx))),
                        ),
                ),
        )
    }
    fn plan_error(&mut self, e: &anyhow::Error, cx: &mut Context<Self>) {
        if self.settings.plan_failure(e) {
            self.prefs.fail(format!("{e:#}"));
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
            "main-bib" => self.bibliography_choices(cx),
            "main-tex" => self.main_choices(cx),
            "compiler" => compiler::CompilerEngine::ALL
                .into_iter()
                .map(|e| (e.label().into(), e.label().into()))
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
                            "compiler" | "main-tex" => {
                                v.update_compiler(cx, |options| {
                                    if key == "compiler" {
                                        if let Some(engine) = compiler::CompilerEngine::ALL
                                            .into_iter()
                                            .find(|e| e.label() == id)
                                        {
                                            options.engine = engine;
                                        }
                                    } else {
                                        options.main = (!id.is_empty()).then(|| id.clone());
                                    }
                                });
                                return;
                            }
                            "main-bib" => {
                                v.update_references(cx, |o| {
                                    o.main = (!id.is_empty()).then(|| id.clone())
                                });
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
            if key.ends_with("models")
                || key == "accounts"
                || matches!(key, "main-bib" | "main-tex" | "compiler")
            {
                280.
            } else {
                176.
            },
        )
    }
    fn connection(&mut self, op: Network, w: &mut Window, cx: &mut Context<Self>) {
        let signing_out = matches!(op, Network::Logout(_));
        if !signing_out && self.prefs.busy {
            return;
        }
        self.prefs.begin_status(match &op {
            Network::Models(_, _, None) => Service::Api,
            Network::Zotero(_) | Network::Libraries(_) => Service::Zotero,
            _ => Service::ChatGpt,
        });
        let plan_refresh = matches!(&op, Network::Models(_, _, Some(_)));
        if let Network::Models(base, key, None) = &op
            && key.trim().is_empty()
            && let Ok(base) = crate::net::canonical_base(base)
            && let Err(e) = auth::check_api_session(&self.settings, &base)
        {
            self.prefs.fail(e.to_string());
            cx.notify();
            return;
        }
        if signing_out {
            self.prefs.cancel.store(true, Ordering::Relaxed);
            self.prefs.confirm_login = false;
            self.settings.disconnect_plan();
            self.save_settings(cx);
            self.menu = None;
        }
        self.prefs.busy = true;
        self.prefs.zotero_request = matches!(op, Network::Zotero(_) | Network::Libraries(_));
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
                self.prefs.fail(format!("{e:#}"));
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
                        Ok(msg) if !v.prefs.failed => v.prefs.status = msg,
                        Ok(_) => {}
                        Err(e) => v.prefs.fail(format!("{e:#}")),
                    },
                    Err(e)
                        if plan_refresh
                            && (auth::needs_reconnect(&e) || auth::needs_consent(&e)) =>
                    {
                        v.plan_error(&e, cx)
                    }
                    Err(e) if signing_out => v
                        .prefs
                        .fail(tr!("settings.sign_out_error", error = format!("{e:#}"))),
                    Err(e) => v.prefs.fail(format!("{e:#}")),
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
        self.prefs.begin_status(Service::Zotero);
        let result = zotero::disconnect(&mut self.settings);
        self.prefs.libraries.clear();
        set_input(&self.prefs.zotero_key, "", w, cx);
        self.save_settings(cx);
        match result {
            Ok(()) => self.prefs.status = tr!("settings.disconnected").into(),
            Err(e) => self.prefs.fail(tr!("settings.disconnect_error", e = e)),
        }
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
                self.prefs.libraries.clear();
                set_input(&self.prefs.zotero_key, "", w, cx);
                if self.settings.zotero_session_only {
                    tr!("settings.zotero_session").into()
                } else {
                    tr!("settings.zotero_connected").into()
                }
            }
            Outcome::Libraries(items) => {
                self.prefs.libraries = items;
                if let Some((id, _)) = self.settings.zotero_user.clone() {
                    let available = self.prefs.libraries.clone();
                    self.update_references(cx, |options| {
                        if let Some(s) = options.accounts.get_mut(&id) {
                            s.libraries = available
                                .into_iter()
                                .filter(|l| s.libraries.iter().any(|old| old.id == l.id))
                                .collect();
                            if s.libraries.is_empty() {
                                s.agent = false;
                            }
                        }
                    });
                }
                String::new()
            }
        })
    }
    fn save_connection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let model = value(&self.prefs.model, cx).trim().to_owned();
        let key = value(&self.prefs.api_key, cx);
        let base = value(&self.prefs.base, cx);
        if self.prefs.busy {
            return;
        }
        self.prefs.begin_status(Service::Api);
        if key.trim().is_empty()
            && let Ok(base) = crate::net::canonical_base(&base)
            && let Err(e) = auth::check_api_session(&self.settings, &base)
        {
            self.prefs.fail(e.to_string());
            cx.notify();
            return;
        }
        if model.is_empty() {
            self.prefs.fail(tr!("settings.enter_model"));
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
            Err(e) => self.prefs.fail(format!("{e:#}")),
        }
        cx.notify();
    }
}
enum Network {
    Login(Option<String>),
    Logout(String),
    Models(String, String, Option<String>),
    Zotero(Option<String>),
    Libraries(String),
}
enum Outcome {
    Login(String, String, Result<Vec<(String, String)>>),
    Logout(String, auth::SignedOut),
    Catalog(Vec<(String, String)>, bool, String),
    Zotero(zotero::Connection),
    Libraries(Vec<zotero::Library>),
}
impl Network {
    fn progress(&self) -> &'static str {
        match self {
            Self::Login(_) | Self::Zotero(None) => tr!("settings.signin_progress"),
            Self::Logout(_) => tr!("settings.signout_progress"),
            Self::Models(..) => tr!("settings.fetch_progress"),
            Self::Zotero(Some(_)) => tr!("settings.validate_progress"),
            Self::Libraries(_) => tr!("settings.libraries_progress"),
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
            Self::Libraries(id) => {
                Outcome::Libraries(zotero::Client::new(&id)?.libraries(&cancel)?)
            }
        };
        if matches!(
            result,
            Outcome::Catalog(..) | Outcome::Zotero(_) | Outcome::Libraries(_)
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
