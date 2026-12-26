use super::controls::{error_color, line, summary};
use super::*;
use gpui_component::{Disableable as _, button::Button};

fn primary(id: &'static str, name: &'static str, p: Palette) -> Button {
    action(id, name, p)
        .primary()
        .bg(p.btn)
        .text_color(p.btn_text)
}

fn note(message: impl Into<SharedString>, p: Palette) -> Div {
    label(message, 13., 19.)
        .text_color(p.secondary)
        .whitespace_normal()
        .flex_shrink_0()
}

fn detail_group(title: &str, p: Palette) -> Div {
    col()
        .w_full()
        .flex_shrink_0()
        .pt(px(14.))
        .child(section_label(title, p))
}

impl SettingsWindow {
    fn plan_summary(&self, detail: bool) -> Option<String> {
        self.settings
            .chatgpt_account
            .as_ref()
            .filter(|id| auth::is_registration(id))
            .and_then(|_| self.settings.registration_label())
            .map(|s| {
                if self.settings.chatgpt_session_only {
                    tr!("settings.session_account", s = s)
                } else if detail {
                    tr!("settings.account", s = s)
                } else {
                    s.to_owned()
                }
            })
    }

    pub(super) fn integration_row(
        &self,
        field: Field,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let (name, description) = field.labels(self.settings.language.code);
        let (symbol, account, active) = match field {
            Field::Account(Service::ChatGpt) => (
                "message-circle",
                self.plan_summary(false),
                self.settings.provider == Provider::ChatGPT && !self.settings.plan_disabled,
            ),
            Field::Account(Service::Api) => (
                "server",
                (!self.settings.model.is_empty()).then(|| self.settings.model.clone()),
                self.settings.provider == Provider::Compatible,
            ),
            Field::Account(Service::Zotero) => (
                "book-marked",
                self.settings.zotero_user.as_ref().map(|(_, n)| n.clone()),
                false,
            ),
            Field::Account(Service::GitHub) => (
                "github",
                self.settings
                    .github_user
                    .as_ref()
                    .map(|a| format!("@{}", a.login)),
                false,
            ),
            Field::GitSync => ("arrow-down-up", None, false),
            Field::Git => ("git-branch", None, false),
            _ => unreachable!(),
        };
        let connected = account.is_some();
        let service = matches!(field, Field::Account(_));
        let action_name = match field {
            Field::Account(_) if connected => tr!("settings.manage"),
            Field::Account(Service::Api) => tr!("settings.setup"),
            Field::Account(_) => tr!("settings.connect"),
            _ => tr!("comments.open"),
        };
        let failed = match field {
            Field::Account(Service::GitHub) => self.prefs.github.failed(),
            Field::Account(service) => self.prefs.status_for == Some(service) && self.prefs.failed,
            _ => false,
        };
        let mut description = account.unwrap_or_else(|| description.to_owned());
        let mut state = if failed {
            Some(tr!("problems.error"))
        } else if active && connected {
            Some(tr!("settings.active"))
        } else if connected && field != Field::Account(Service::Api) {
            Some(tr!("mcp.connected"))
        } else {
            None
        };
        if let Field::Account(service) = field {
            if self.prefs.status_for == Some(service) && self.prefs.busy {
                description.clone_from(&self.prefs.status);
                state = None;
            } else if service == Service::GitHub && self.prefs.github.busy {
                description.clone_from(&self.prefs.github.message);
                state = None;
            } else if service == Service::ChatGpt && self.settings.plan_disabled {
                description = tr!("settings.disabled").into();
                if !failed {
                    state = None;
                }
            }
        }
        let accessible = match state {
            Some(status) => format!("{name} · {description} · {status} · {action_name}"),
            None => format!("{name} · {description} · {action_name}"),
        };
        let content = row()
            .w_full()
            .gap(px(12.))
            .child(icon(symbol, 18.).text_color(p.secondary))
            .child(summary(name, description, p))
            .when_some(state, |r, text| {
                let color = if failed {
                    error_color(p)
                } else {
                    rgb(if p.dark { 0x63caa5 } else { 0x177151 }).into()
                };
                r.child(
                    row()
                        .gap(px(6.))
                        .flex_shrink_0()
                        .child(div().size(px(6.)).rounded_full().bg(color))
                        .child(label(text, 12., 18.).text_color(color)),
                )
            })
            .child(
                row()
                    .gap(px(6.))
                    .flex_shrink_0()
                    .child(label(action_name, 13., 18.).text_color(p.secondary))
                    .child(
                        icon(
                            if service {
                                "chevron-right"
                            } else {
                                "arrow-up-right"
                            },
                            14.,
                        )
                        .text_color(p.secondary),
                    ),
            );
        let id = match field {
            Field::Account(s) => ("service", s as usize),
            Field::GitSync => ("git-action", 0),
            _ => ("git-action", 1),
        };
        div()
            .w_full()
            .flex_shrink_0()
            .border_t_1()
            .border_color(p.border)
            .child(
                button(id)
                    .compact()
                    .rounded(px(4.))
                    .w_full()
                    .h_auto()
                    .px(px(6.))
                    .py(px(if width < 620. { 8. } else { 12. }))
                    .accessibility_label(accessible)
                    .when_some(self.project.as_ref().filter(|_| !service), |b, project| {
                        b.tooltip(project.root.display().to_string())
                    })
                    .child(content)
                    .on_click(cx.listener(move |s, _, w, cx| match field {
                        Field::Account(service) => s.navigate(Destination::Service(service), w, cx),
                        _ => s.open_project_tool(field, cx),
                    })),
            )
    }

    fn open_project_tool(&mut self, field: Field, cx: &mut Context<Self>) {
        // Settings can be shared by multiple projects. Always target the one
        // that opened it, including when another project has gained focus.
        let Some(target) = &self.project else { return };
        let result = target.window.update(cx, |_, w, cx| {
            if !(cfg!(feature = "visual-tests") && std::env::var_os("PRISM_SCREENSHOT").is_some()) {
                w.activate_window();
            }
            target.view.update(cx, |s, cx| {
                if s.dialog.is_some() {
                    return;
                }
                if field == Field::GitSync {
                    s.open_git_sync(w, cx);
                } else {
                    s.open_collaboration(false, w, cx);
                }
            })
        });
        if !matches!(result, Ok(Ok(()))) {
            self.project = None;
            cx.notify();
        }
    }

    pub(super) fn integration_detail(
        &self,
        service: Service,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut body = col().w_full().flex_shrink_0();
        if !self.prefs.status.is_empty()
            && (self.prefs.status_for == Some(service) || self.prefs.busy)
        {
            let mut status = self.prefs.status.clone();
            if let Some(origin) = self.prefs.status_for.filter(|&origin| origin != service) {
                status = format!("{} · {status}", origin.name(self.settings.language.code));
            }
            body = body.child(
                row()
                    .w_full()
                    .mt(px(10.))
                    .p(px(10.))
                    .rounded(px(5.))
                    .bg(p.hover)
                    .gap(px(8.))
                    .flex_shrink_0()
                    .child(
                        note(status, p)
                            .flex_1()
                            .when(self.prefs.failed, |n| n.text_color(error_color(p))),
                    )
                    .when(self.prefs.busy, |r| {
                        r.child(action("cancel-network", tr!("common.cancel"), p).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.prefs.cancel.store(true, Ordering::Relaxed);
                                cx.notify();
                            }),
                        ))
                    }),
            );
        }
        body.child(match service {
            Service::ChatGpt => self.chatgpt_settings(p, cx),
            Service::Api => self.api_settings(p, cx),
            Service::Zotero => self.zotero_settings(p, cx),
            Service::GitHub => self.github_settings(p, cx),
        })
    }

    fn chatgpt_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let account = self.settings.chatgpt_account.as_ref();
        let current = account.filter(|id| auth::is_registration(id));
        let mut header = option_row(
            "ChatGPT",
            self.plan_summary(true)
                .unwrap_or_else(|| tr!("settings.plan_note").into()),
            p,
        );
        if current.is_none() {
            header = header.child(
                primary("login", tr!("settings.sign_in"), p)
                    .disabled(self.prefs.busy)
                    .on_click(cx.listener(|v, e: &ClickEvent, w, cx| {
                        match v.settings.registrations.as_slice() {
                            [] => v.connection(Network::Login(None), w, cx),
                            [(id, _)] => v.connection(Network::Login(Some(id.clone())), w, cx),
                            _ => v.menu("accounts", e.position(), cx),
                        }
                    })),
            );
        }
        if let Some(id) = account.cloned() {
            header = header.child(action("logout", tr!("settings.sign_out"), p).on_click(
                cx.listener(move |v, _, w, cx| v.connection(Network::Logout(id.clone()), w, cx)),
            ));
        }
        #[cfg(feature = "visual-tests")]
        let header = self.track_control("logout", header);
        let mut body = detail_group(tr!("settings.account_title"), p).child(header);
        if !self.settings.registrations.is_empty() {
            body =
                body.child(
                    line(p)
                        .flex_wrap()
                        .gap(px(8.))
                        .child(
                            menu_choice(
                                "accounts",
                                self.settings
                                    .registration_label()
                                    .unwrap_or(tr!("settings.account_select")),
                                p,
                                cx,
                            )
                            .disabled(self.prefs.busy),
                        )
                        .child(
                            action("more-accounts", tr!("settings.account_add"), p)
                                .disabled(self.prefs.busy)
                                .on_click(cx.listener(|v, _, w, cx| {
                                    v.connection(Network::Login(None), w, cx)
                                })),
                        ),
                );
        }
        if let Some(id) = current.cloned() {
            if self.settings.plan_disabled {
                body = body.child(
                    line(p)
                        .child(note(tr!("settings.disabled"), p).flex_1())
                        .child(
                            primary("enable-plan", tr!("settings.enable_plan"), p)
                                .disabled(self.prefs.busy)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.connection(Network::Login(Some(id.clone())), w, cx)
                                })),
                        ),
                );
            } else {
                let model = self
                    .settings
                    .plan_models
                    .iter()
                    .find(|(id, _)| id == &self.settings.chatgpt_model)
                    .map(|m| m.1.clone())
                    .unwrap_or_else(|| tr!("chat.select").into());
                let using = self.settings.provider == Provider::ChatGPT;
                body = body.child(
                    detail_group(tr!("chat.model"), p)
                        .child(
                            line(p)
                                .gap(px(8.))
                                .child(title(tr!("chat.plans")).flex_1())
                                .child(menu_choice("plan-models", model, p, cx))
                                .child(
                                    icon_btn("refresh-plan", "refresh-cw", p)
                                        .rounded(px(5.))
                                        .tooltip(tr!("settings.refresh"))
                                        .accessibility_label(tr!("settings.refresh"))
                                        .disabled(self.prefs.busy)
                                        .on_click(cx.listener(|v, _, w, cx| v.refresh_plan(w, cx))),
                                ),
                        )
                        .child(
                            line(p)
                                .flex_wrap()
                                .gap(px(8.))
                                .child(
                                    action("manage", tr!("chat.usage"), p)
                                        .on_click(|_, _, cx| cx.open_url(auth::USAGE)),
                                )
                                .child(spacer())
                                .when(using, |r| r.child(note(tr!("chat.plan"), p)))
                                .when(!using, |r| {
                                    r.child(
                                        primary("use-plan", tr!("settings.plan"), p)
                                            .disabled(self.prefs.busy)
                                            .on_click(cx.listener(|v, _, w, cx| {
                                                v.settings.provider = Provider::ChatGPT;
                                                v.save_settings(cx);
                                                v.refresh_plan(w, cx);
                                                cx.notify()
                                            })),
                                    )
                                }),
                        ),
                );
            }
        }
        body
    }

    fn api_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let busy = self.prefs.busy;
        let key_note = if self.settings.api_session_only {
            tr!("settings.key_memory")
        } else {
            tr!("settings.key_note")
        };
        let protocol = if self.settings.use_responses {
            "Responses"
        } else {
            "Chat Completions"
        };
        let heading = |text| title(text).w(px(128.)).flex_shrink_0().whitespace_normal();
        let base = line(p)
            .gap(px(12.))
            .child(heading(tr!("settings.base")))
            .child(spacer().child(small_input(&self.prefs.base, tr!("settings.base"))));
        #[cfg(feature = "visual-tests")]
        let base = self.track_control("base", base);
        let key = line(p)
            .gap(px(12.))
            .child(heading(tr!("input.api_key")))
            .child(spacer().child(small_input(&self.prefs.api_key, tr!("input.api_key"))))
            .child(
                action("reset-key", tr!("settings.forget"), p)
                    .disabled(busy)
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.prefs.begin_status(Service::Api);
                        match auth::forget_api(&v.settings.base_url) {
                            Ok(()) => {
                                v.settings.api_session_only = false;
                                v.save_settings(cx);
                                v.prefs.status = tr!("settings.removed").into();
                                set_input(&v.prefs.api_key, "", w, cx);
                            }
                            Err(e) => v.prefs.fail(format!("{e:#}")),
                        }
                        cx.notify()
                    })),
            );
        let model = line(p)
            .gap(px(10.))
            .child(heading(tr!("chat.model")))
            .child(spacer().child(small_input(&self.prefs.model, tr!("chat.model"))))
            .when(!self.api_choices(cx).is_empty(), |r| {
                r.child(
                    icon_btn("model-choices", "chevron-down", p)
                        .rounded(px(5.))
                        .tooltip(tr!("chat.select"))
                        .accessibility_label(tr!("chat.select"))
                        .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                            s.menu("models", e.position(), cx)
                        })),
                )
            })
            .child(
                action("fetch", tr!("settings.fetch"), p)
                    .disabled(busy)
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.connection(
                            Network::Models(
                                value(&v.prefs.base, cx),
                                value(&v.prefs.api_key, cx),
                                None,
                            ),
                            w,
                            cx,
                        )
                    })),
            );
        #[cfg(feature = "visual-tests")]
        let model = self.track_control("fetch", model);
        let submit = line(p).justify_end().child(
            primary("use-api", tr!("settings.use_api"), p)
                .disabled(busy)
                .on_click(cx.listener(|v, _, w, cx| v.save_connection(w, cx))),
        );
        #[cfg(feature = "visual-tests")]
        let submit = self.track_control("use-api", submit);
        let selected =
            self.settings.provider == Provider::Compatible && !self.settings.model.is_empty();
        col()
            .w_full()
            .flex_shrink_0()
            .child(
                detail_group(tr!("settings.connection"), p)
                    .child(
                        option_row(
                            tr!("settings.protocol"),
                            if selected {
                                tr!("settings.api_status")
                            } else {
                                tr!("settings.api_note")
                            },
                            p,
                        )
                        .child(menu_choice("api", protocol, p, cx)),
                    )
                    .child(base)
                    .child(key)
                    .child(note(key_note, p).pb(px(12.))),
            )
            .child(detail_group(tr!("chat.model"), p).child(model))
            .child(submit)
    }

    fn zotero_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let busy = self.prefs.busy;
        let mut body = detail_group(tr!("settings.account_title"), p);
        let Some((id, name)) = &self.settings.zotero_user else {
            return body
                .child(
                    option_row("Zotero", tr!("hub.zotero_note"), p).child(
                        primary("zotero-auth", tr!("settings.oauth"), p)
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.connection(Network::Zotero(None), w, cx)
                            })),
                    ),
                )
                .child(
                    line(p)
                        .gap(px(12.))
                        .child(title(tr!("input.zotero_key")))
                        .child(
                            spacer().child(small_input(
                                &self.prefs.zotero_key,
                                tr!("input.zotero_key"),
                            )),
                        )
                        .child(
                            action("zotero-key", tr!("settings.validate"), p)
                                .disabled(busy)
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.connection(
                                        Network::Zotero(Some(value(&s.prefs.zotero_key, cx))),
                                        w,
                                        cx,
                                    )
                                })),
                        ),
                );
        };
        body = body.child(
            option_row("Zotero", tr!("settings.user", n = name), p).child(
                action("zotero-off", tr!("github.disconnect"), p)
                    .disabled(busy && !self.prefs.zotero_request)
                    .on_click(cx.listener(|v, _, w, cx| v.disconnect_zotero(w, cx))),
            ),
        );
        let target = self.project.as_ref().filter(|p| p.view.upgrade().is_some());
        let label_text = target
            .map(|p| tr!("settings.sync", path = p.root.display()))
            .unwrap_or_else(|| tr!("settings.open_sync").into());
        let user = id.clone();
        body = body.child(
            line(p).child(note(label_text, p).flex_1()).child(
                action("zotero-collections", tr!("settings.collections"), p)
                    .disabled(busy)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.connection(Network::Collections(user.clone()), w, cx)
                    })),
            ),
        );
        if let Some(target) = target {
            for (i, collection) in self.prefs.collections.iter().enumerate() {
                let collection = collection.clone();
                let user = id.clone();
                let synced = self
                    .store
                    .get::<Option<zotero::Synced>>(&format!(
                        "collection:{}:{id}:{}",
                        target.root.display(),
                        collection.key
                    ))
                    .is_some();
                body = body.child(
                    line(p)
                        .child(title(collection.name.clone()).flex_1().truncate())
                        .child(note(collection.count.to_string(), p))
                        .child(
                            action(
                                ("bib", i),
                                if synced {
                                    tr!("git.sync")
                                } else {
                                    tr!("settings.import")
                                },
                                p,
                            )
                            .disabled(busy)
                            .on_click(cx.listener(
                                move |s, _, w, cx| {
                                    s.connection(
                                        Network::Bib(user.clone(), collection.clone()),
                                        w,
                                        cx,
                                    )
                                },
                            )),
                        ),
                );
            }
        }
        body
    }
}
