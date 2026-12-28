use super::*;

impl SettingsUpdate {
    pub(super) fn publish<T: 'static>(
        store: &Store,
        values: &Settings,
        cx: &mut Context<T>,
    ) -> Result<()> {
        let saved = store.set("preferences", values);
        values.language.apply(cx);
        let source = cx.entity_id();
        cx.set_global(Self {
            source,
            values: values.clone(),
        });
        saved
    }

    pub(super) fn apply<T: 'static>(values: &mut Settings, cx: &Context<T>) -> Option<Settings> {
        let event = cx.global::<Self>();
        if event.source == cx.entity_id() || event.values == *values {
            return None;
        }
        Some(std::mem::replace(values, event.values.clone()))
    }
}

impl Settings {
    pub(super) fn plan_catalog(&mut self, models: Vec<(String, String)>) -> Result<()> {
        ensure!(!models.is_empty(), "{}", tr!("settings.no_models"));
        self.plan_disabled = false;
        if let Some(id) = &self.chatgpt_account {
            self.chatgpt_session_only = auth::temporary_plan(id);
        }
        if !models.iter().any(|(id, _)| *id == self.chatgpt_model) {
            self.chatgpt_model = models[0].0.clone();
        }
        self.plan_models = models;
        Ok(())
    }

    pub(super) fn plan_failure(&mut self, error: &anyhow::Error) -> bool {
        if auth::needs_consent(error) {
            self.plan_disabled = true;
            self.chatgpt_model.clear();
            self.plan_models.clear();
        } else if auth::needs_reconnect(error) {
            self.disconnect_plan();
        } else {
            return false;
        }
        true
    }
}

impl Workspace {
    pub(in crate::workspace) fn save_settings(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = SettingsUpdate::publish(&self.store, &self.settings, cx) {
            self.error(e, cx);
        }
    }

    pub(in crate::workspace) fn sync_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(was) = SettingsUpdate::apply(&mut self.settings, cx) else {
            return;
        };
        let switched = was.provider != self.settings.provider
            || match was.provider {
                Provider::ChatGPT => was.chatgpt_account != self.settings.chatgpt_account,
                Provider::Compatible => was.base_url != self.settings.base_url,
            };
        if switched || (was.web_search && !self.settings.web_search) {
            if self.chat.busy() {
                self.stop_agent(cx);
            }
            self.chat.error.clear();
            self.settings_error = None;
            self.menu = None;
        }
        if was.zotero_user != self.settings.zotero_user {
            if self.linking.choosing() {
                self.dismiss(w, cx);
            }
            self.linking.reset();
            if self.reference_options.scope(&was, true).is_some() {
                self.invalidate_reference_access(cx);
            } else if self.dialog != Some(Dialog::Doi) {
                self.citations.clear();
                if self.dialog == Some(Dialog::Citations) {
                    self.dismiss(w, cx);
                }
            }
        }
        if was.keymap != self.settings.keymap {
            self.editing = Default::default();
        }
        if was.local_history != self.settings.local_history {
            self.refresh_timeline(cx);
            if was.local_history.enabled != self.settings.local_history.enabled {
                self.history_settings_changed(cx);
            }
        }
        if was.github_user != self.settings.github_user {
            self.reset_github_form();
            if self.hub.is_some() {
                self.open_hub(w, cx);
            }
        }
        if was.theme != self.settings.theme {
            self.p(w).apply(w, cx);
        }
        if was.spelling != self.settings.spelling {
            self.schedule_spelling(cx);
        }
        if was.language != self.settings.language {
            self.mark_live(cx);
        }
        if was.hover != self.settings.hover {
            self.find.hover = None;
        }
        #[cfg(prism_native_gpui)]
        if was.app_zoom != self.settings.app_zoom {
            w.set_content_zoom(self.settings.app_zoom, cx);
        }
        if was.theme != self.settings.theme
            || was.nowrap != self.settings.nowrap
            || was.app_zoom != self.settings.app_zoom
            || was.font_size != self.settings.font_size
        {
            self.restyle(w, cx);
        }
        cx.notify();
    }

    pub(in crate::workspace) fn plan_error(
        &mut self,
        error: &anyhow::Error,
        cx: &mut Context<Self>,
    ) {
        if self.settings.plan_failure(error) {
            self.settings_error = Some(format!("{error:#}"));
            self.save_settings(cx);
        }
    }

    pub(in crate::workspace) fn refresh_plan(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.settings.provider != Provider::ChatGPT || self.settings.plan_disabled {
            return;
        }
        let Some(account) = self
            .settings
            .chatgpt_account
            .clone()
            .filter(|id| auth::is_registration(id))
        else {
            return;
        };
        cx.spawn_in(w, async move |this, cx| {
            let id = account.clone();
            let result = cx
                .background_spawn(async move { auth::models(auth::OPENAI, "", Some(&id)) })
                .await;
            let _ = this.update_in(cx, |s, _, cx| {
                if s.settings.chatgpt_account.as_ref() != Some(&account)
                    || s.settings.provider != Provider::ChatGPT
                    || s.settings.plan_disabled
                    || current(cx)
                        .and_then(|(_, view)| view.upgrade())
                        .is_some_and(|v| v.read(cx).prefs.busy)
                {
                    return;
                }
                match result {
                    Ok(models) => {
                        if s.settings.plan_catalog(models).is_ok() {
                            s.save_settings(cx);
                        }
                    }
                    Err(e) if auth::needs_reconnect(&e) || auth::needs_consent(&e) => {
                        s.plan_error(&e, cx)
                    }
                    Err(e) => {
                        s.settings_error =
                            Some(tr!("settings.models_error", error = format!("{e:#}")))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn invalidate_reference_access(&mut self, cx: &mut Context<Self>) {
        if self.dialog != Some(Dialog::Doi) {
            self.citations.clear();
            if self.dialog == Some(Dialog::Citations) {
                self.dialog = None;
            }
        }
        if self.chat.busy() {
            self.stop_agent(cx);
        }
        cx.notify();
    }
}
