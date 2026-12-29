//! Hit the rendered controls so translations and window sizes can change.
use super::*;
use crate::exercise::Driver;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub(super) type Targets = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;

impl SettingsWindow {
    pub(super) fn track_control(&self, id: &'static str, item: Div) -> Div {
        let targets = self.targets.clone();
        item.on_children_prepainted(move |bounds, _, _| {
            if let Some(last) = bounds.last() {
                targets.borrow_mut().insert(id, *last);
            }
        })
    }

    pub(crate) fn has_control(&self, name: &str) -> bool {
        self.targets.borrow().contains_key(name)
    }

    pub(crate) fn on_settings_page(&self, id: &str) -> bool {
        self.nav
            .detail
            .map_or_else(|| self.nav.page.key(), |service| service.name("en"))
            == id
    }
}

impl Driver<'_, SettingsWindow> {
    pub(crate) async fn setting(&mut self, name: &str) -> Result<()> {
        let target = self
            .read(|s, _| s.targets.borrow().get(name).copied())?
            .with_context(|| format!("Missing Settings control {name}"))?;
        let point = target.center();
        ensure!(
            self.cx
                .update(|w, _| w.viewport_size().height > point.y && point.y > px(0.))?,
            "Settings control {name} outside the viewport: {target:?}"
        );
        self.click(point.x.into(), point.y.into()).await
    }

    pub(crate) async fn compiler_choices(&mut self) -> Result<()> {
        self.shot("settings-compilation")?;
        for (name, key) in [("Compiler", "compiler"), ("Main document", "main-tex")] {
            // Select the second row and then restore the first. This also
            // exercises cancelling a worker when the engine changes quickly.
            for second in [true, false] {
                self.setting(name).await?;
                let (_, anchor) = self
                    .read(|s, _| s.menu.filter(|(k, _)| *k == key))?
                    .with_context(|| format!("Missing {name} choices"))?;
                if second {
                    self.shot(key)?;
                }
                let y = f32::from(anchor.y) + if second { 64. } else { 32. };
                self.click(anchor.x.into(), y).await?;
                ensure!(
                    self.read(|s, cx| {
                        let view = s.project.as_ref()?.view.upgrade()?;
                        let workspace = view.read(cx);
                        let mut expected = compiler::Options::default();
                        if second {
                            if key == "compiler" {
                                expected.engine = compiler::CompilerEngine::PdfLatex;
                            } else {
                                expected.main = Some("main.tex".into());
                            }
                        }
                        Some(
                            s.menu.is_none()
                                && workspace.compiler_options == expected
                                && compiler::Options::load(&workspace.store, &workspace.root)
                                    == expected,
                        )
                    })? == Some(true),
                    "Failed to persist {name} selection"
                );
            }
        }
        Ok(())
    }

    async fn check_integrations(&mut self) -> Result<()> {
        self.shot("integrations")?;
        // Show the connected states without writing accounts or accessing a keychain.
        let github = serde_json::from_str(r#"{"id":53,"login":"researcher"}"#)?;
        let original = self.change(|s, _, cx| {
            let original = s.settings.clone();
            s.settings
                .remember_registration("a".repeat(64), "Research team".into());
            s.settings.provider = Provider::ChatGPT;
            s.settings.zotero_user = Some(("7".into(), "Research library".into()));
            s.settings.github_user = Some(github);
            cx.notify();
            original
        })?;
        self.frame().await?;
        self.shot("integrations-connected")?;
        self.change(|s, _, cx| {
            s.settings = original;
            cx.notify();
        })?;
        self.frame().await?;
        for (account, shot) in [
            ("ChatGPT", "settings-chatgpt"),
            ("OpenAI compatible", "settings-api"),
            ("Zotero", "settings-zotero"),
            ("GitHub", "settings-github"),
        ] {
            self.setting(account).await?;
            ensure!(
                self.read(|s, _| s.on_settings_page(account))?,
                "Open {account} detail"
            );
            self.shot(shot)?;
            if account == "OpenAI compatible" {
                self.change(|s, w, cx| {
                    set_input(&s.prefs.model, "unsaved-test-model", w, cx);
                    set_input(&s.prefs.api_key, "private-draft", w, cx);
                })?;
            }
            self.key("escape").await?;
            ensure!(self.read(|s, _| s.on_settings_page("settings.integrations"))?);
        }
        self.key("cmd-f").await?;
        self.type_text("private-draft").await?;
        ensure!(
            self.read(|s, cx| value(&s.search, cx) == "private-draft"
                && !s.has_control("OpenAI compatible"))?,
            "Search must not index input values"
        );
        self.shot("settings-no-results")?;
        self.key("cmd-f").await?;
        self.type_text("api key").await?;
        self.shot("settings-search")?;
        self.setting("OpenAI compatible").await?;
        ensure!(
            self.read(|s, cx| s.on_settings_page("OpenAI compatible")
                && value(&s.prefs.model, cx) == "unsaved-test-model"
                && value(&s.prefs.api_key, cx) == "private-draft"
                && s.search.read(cx).value().is_empty())?,
            "Retain unsaved configuration between pages"
        );
        self.setting("base").await?;
        self.key("cmd-f").await?;
        self.type_text("theme").await?;
        ensure!(
            self.read(|s, _| s.has_control("Interface theme"))?,
            "Find from a focused input"
        );
        self.key("escape").await?;
        ensure!(self.read(|s, _| s.on_settings_page("OpenAI compatible"))?);
        self.change(|s, w, cx| set_input(&s.prefs.model, "", w, cx))?;
        self.setting("use-api").await?;
        ensure!(
            self.read(|s, _| s.prefs.failed
                && s.prefs.status_for == Some(Service::Api)
                && s.prefs.status == tr!("settings.enter_model"))?,
            "Show the missing model error"
        );
        self.shot("settings-api-error")?;
        self.key("escape").await?;
        self.shot("integrations-error")?;
        self.change(|s, w, cx| {
            s.prefs.begin_status(Service::Api);
            set_input(&s.prefs.model, "unsaved-test-model", w, cx);
        })?;
        self.setting("settings.files_history").await?;
        self.shot("settings-files")?;
        self.setting("history.title").await?;
        let history_position = self.read(|s, _| s.targets.borrow()["Exclude"].origin.y)?;
        ensure!(
            self.cx
                .update(|w, _| history_position < w.viewport_size().height)?,
            "Jump to the Local History group"
        );
        self.shot("settings-history")?;
        self.key("cmd-f").await?;
        self.type_text("compile as you type").await?;
        self.shot("settings-edit-search")?;
        let initial = self.read(|s, _| s.settings.realtime)?;
        self.setting("Compile as you type").await?;
        ensure!(
            self.read(|s, _| s.settings.realtime != initial)?,
            "Edit from search results"
        );
        self.setting("Compile as you type").await?;
        self.key("escape").await?;
        ensure!(
            self.read(|s, _| s.on_settings_page("settings.files_history")
                && s.has_control("Patterns")
                && s.targets.borrow()["Exclude"].origin.y == history_position)?
        );
        for (scroll, group) in [(900., Group::Explorer), (-900., Group::History)] {
            self.cx.update(|w, cx| {
                w.dispatch_event(
                    PlatformInput::Scroll(ScrollEvent {
                        position: point(px(230.), px(380.)),
                        delta: ScrollDelta::Pixels(point(px(0.), px(scroll))),
                        ..Default::default()
                    }),
                    cx,
                );
            })?;
            self.frame().await?;
            self.frame().await?;
            ensure!(
                self.read(|s, _| s.nav.selected() == Some(group))?,
                "Follow the visible group {group:?}"
            );
        }
        self.setting("settings.integrations").await?;
        let model = self.change(|s, w, cx| {
            s.settings.language = *Language::ALL.iter().find(|l| l.code == "vi").unwrap();
            s.prefs.language_select.update(cx, |select, cx| {
                select.set_selected_value(&s.settings.language, w, cx)
            });
            s.settings.language.apply(cx);
            cx.notify();
            std::mem::take(&mut s.settings.model)
        })?;
        self.frame().await?;
        self.shot("integrations-vi")?;
        self.change(|s, w, cx| {
            s.settings.model = model;
            s.settings.theme = "Dark".into();
            s.p(w).apply(w, cx);
            cx.notify();
        })?;
        self.cx.update(|w, _| w.resize(size(px(792.), px(520.))))?;
        self.frame().await?;
        self.frame().await?;
        self.shot("integrations-narrow-vi")?;
        self.setting("Zotero").await?;
        self.shot("settings-zotero-vi")?;
        self.key("escape").await?;
        self.key("cmd-f").await?;
        self.type_text("ngon ngu").await?;
        ensure!(
            self.read(|s, _| s.has_control("Interface language"))?,
            "Vietnamese settings search"
        );
        self.shot("settings-search-vi")?;
        self.key("escape").await?;
        self.setting("OpenAI compatible").await?;
        self.shot("settings-api-vi")?;
        self.key("escape").await?;
        self.change(|s, w, cx| {
            s.settings.language = Language::default();
            s.prefs.language_select.update(cx, |select, cx| {
                select.set_selected_value(&s.settings.language, w, cx)
            });
            s.settings.language.apply(cx);
            s.settings.theme = "Light".into();
            s.p(w).apply(w, cx);
            cx.notify();
        })?;
        self.cx.update(|w, _| w.resize(size(px(1000.), px(696.))))?;
        self.frame().await?;
        self.frame().await?;
        Ok(())
    }
}

impl Workspace {
    pub(in crate::workspace) async fn exercise_settings_tool(
        d: &mut Driver<'_, Self>,
        name: &str,
    ) -> Result<()> {
        if name == "GitHub Sync" {
            let ratio = d.read(|s, _| s.settings.sidebar)?;
            for width in [200., 280., 432.] {
                d.change(|s, w, cx| {
                    s.settings.sidebar = width / f32::from(w.viewport_size().width);
                    cx.notify();
                })?;
                d.frame().await?;
                ensure!(
                    d.read(|s, _| s.sidebar_width == width)?,
                    "Sidebar width {width}"
                );
                d.shot(&format!("sidebar-{width}"))?;
            }
            d.change(|s, _, cx| {
                s.settings.sidebar = ratio;
                cx.notify();
            })?;
            d.frame().await?;
        }
        let sidebar = d.read(|s, _| s.sidebar_width)?;
        let y =
            d.cx.update(|w, _| f32::from(w.viewport_size().height) - 33.)?;
        d.click(sidebar - 44., y).await?;
        d.until("Settings from the whole sidebar footer", |_, cx| {
            current(cx).is_some()
        })
        .await?;
        let (handle, view) = d.read(|_, cx| current(cx))?.unwrap();
        let mut settings_cx = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut prefs = Driver::new(view, &mut settings_cx);
        prefs.frame().await?;
        prefs.shot("settings-general")?;
        d.shot("settings-footer")?;
        prefs.setting("settings.integrations").await?;
        if name == "GitHub Sync" {
            prefs.check_integrations().await?;
        }
        prefs.setting(name).await?;
        prefs.dispatch_key("cmd-w")?;
        d.until("Return to project from Settings", |_, cx| {
            current(cx).is_none()
        })
        .await?;
        Ok(())
    }
}

impl Workspace {
    pub(in crate::workspace) async fn exercise_zotero_settings(
        d: &mut Driver<'_, Self>,
    ) -> Result<()> {
        d.change(|s, w, cx| {
            s.settings.zotero_user = Some(("42".into(), "Ada".into()));
            s.reference_options.simple = false;
            s.save_settings(cx);
            s.open_settings(Some(Destination::Service(Service::Zotero)), w, cx);
        })?;
        d.until("Reference settings", |_, cx| current(cx).is_some())
            .await?;
        let (handle, view) = d.read(|_, cx| current(cx))?.unwrap();
        let mut settings_cx = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut prefs = Driver::new(view, &mut settings_cx);
        prefs.cx.update(|w, _| w.resize(size(px(960.), px(850.))))?;
        prefs.frame().await?;
        prefs
            .until("Editor opt-in", |s, _| s.has_control("include-zotero"))
            .await?;
        ensure!(d.read(|s, _| s.reference_options.scope(&s.settings, false).is_none())?);
        prefs.setting("include-zotero").await?;
        prefs
            .until("Group selection", |s, _| {
                !s.prefs.busy && s.has_control("group-library")
            })
            .await?;
        prefs.setting("group-library").await?;
        prefs.setting("personal-library").await?;
        ensure!(d.read(|s, _| s.reference_options.scope(&s.settings, true).is_none())?);
        prefs.setting("assistant-zotero").await?;
        let granted = d
            .read(|s, _| zotero::Options::load(&s.store, &s.root).scope(&s.settings, true))?
            .context("Expected assistant opt-in")?;
        ensure!(granted.libraries.len() == 1 && granted.libraries[0].id == "group:7");
        for _ in 0..6 {
            prefs.frame().await?;
        }
        prefs.shot("zotero-settings")?;
        prefs.setting("assistant-zotero").await?;
        ensure!(d.read(
            |s, _| s.reference_options.scope(&s.settings, true).is_none()
                && s.reference_options.scope(&s.settings, false).is_some()
        )?);
        prefs.dispatch_key("cmd-w")?;
        d.until("Close reference settings", |_, cx| current(cx).is_none())
            .await?;
        eprintln!("✓ editor and assistant grants persist independently for the selected group");
        Ok(())
    }
}
