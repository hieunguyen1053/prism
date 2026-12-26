use super::*;
use crate::github;

pub(super) struct Login {
    client: Entity<InputState>,
    attempt: u64,
    pub(super) busy: bool,
    code: Option<String>,
    pub(super) message: String,
}

impl Login {
    pub(super) fn new(w: &mut Window, cx: &mut App) -> Self {
        Self {
            client: input("GitHub OAuth client ID", w, cx),
            attempt: 0,
            busy: false,
            code: None,
            message: String::new(),
        }
    }
    pub(super) fn failed(&self) -> bool {
        !self.busy && !self.message.is_empty()
    }
    fn finish(&mut self, message: String) {
        self.attempt += 1;
        self.busy = false;
        self.code = None;
        self.message = message;
    }
    fn active(&self, attempt: u64) -> bool {
        self.busy && self.attempt == attempt
    }
}

impl SettingsWindow {
    fn connect_github(&mut self, cx: &mut Context<Self>) {
        let login = &mut self.prefs.github;
        if login.busy || self.settings.github_user.is_some() {
            return;
        }
        let client = github::configured_client()
            .unwrap_or_else(|| value(&login.client, cx))
            .trim()
            .to_owned();
        if client.is_empty() {
            login.message = "Enter a GitHub OAuth client ID to start sign-in.".into();
            cx.notify();
            return;
        }
        login.busy = true;
        login.message = "Waiting for a sign-in code…".into();
        let attempt = login.attempt;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let started = cx
                .background_spawn(async move { github::Device::begin(client) })
                .await;
            let mut device = match started {
                Ok(device) => device,
                Err(error) => {
                    let _ = this.update(cx, |s, cx| {
                        if s.prefs.github.active(attempt) {
                            s.prefs.github.finish(format!("{error:#}"));
                            cx.notify();
                        }
                    });
                    return;
                }
            };
            if !this
                .update(cx, |s, cx| {
                    let login = &mut s.prefs.github;
                    if !login.active(attempt) {
                        return false;
                    }
                    login.code = Some(device.code.clone());
                    login.message = "Enter this code at github.com/login/device and approve access. Keep Settings open.".into();
                    if s.nav.detail == Some(Service::GitHub) {
                        s.detail_scroll.scroll_to_bottom();
                    }
                    let _ = auth::open_browser(github::VERIFY);
                    cx.notify();
                    true
                })
                .unwrap_or(false)
            {
                return;
            }
            loop {
                cx.background_executor().timer(device.interval).await;
                if !this
                    .read_with(cx, |s, _| s.prefs.github.active(attempt))
                    .unwrap_or(false)
                {
                    return;
                }
                let (next, result) = cx
                    .background_spawn(async move {
                        let result = device.poll();
                        (device, result)
                    })
                    .await;
                device = next;
                if matches!(result, Ok(None)) {
                    continue;
                }
                let _ = this.update(cx, |s, cx| {
                    if !s.prefs.github.active(attempt) {
                        return;
                    }
                    match result.and_then(|auth| auth.map(github::Authorization::save).transpose())
                    {
                        Ok(Some(account)) => {
                            s.settings.github_user = Some(account);
                            s.prefs.github.finish(String::new());
                            s.save_settings(cx);
                        }
                        Err(error) => s.prefs.github.finish(format!("{error:#}")),
                        Ok(None) => {}
                    }
                    cx.notify();
                });
                return;
            }
        })
        .detach();
    }

    fn disconnect_github(&mut self, cx: &mut Context<Self>) {
        if let Some(account) = &self.settings.github_user {
            match account.disconnect() {
                Ok(()) => {
                    self.settings.github_user = None;
                    self.prefs.github.finish(String::new());
                    self.save_settings(cx);
                }
                Err(error) => self.prefs.github.message = error.to_string(),
            }
            cx.notify();
        }
    }

    pub(super) fn github_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let login = &self.prefs.github;
        let user = self.settings.github_user.as_ref();
        let mut card = col()
            .w_full()
            .flex_shrink_0()
            .pt(px(14.))
            .child(section_label("Account", p));
        let summary = user
            .map(|a| format!("Connected as @{user}", user = a.login))
            .unwrap_or_else(|| Service::GitHub.description().into());
        let mut header = option_row("GitHub", summary, p);
        if user.is_some() {
            header = header.child(
                action("github-disconnect", "Disconnect", p)
                    .on_click(cx.listener(|s, _, _, cx| s.disconnect_github(cx))),
            );
        } else if login.busy {
            header = header.child(action("github-cancel", "Cancel", p).on_click(cx.listener(
                |s, _, _, cx| {
                    s.prefs.github.finish(String::new());
                    cx.notify();
                },
            )));
        } else {
            header = header.child(
                action("github-signin", "Connect GitHub", p)
                    .primary()
                    .bg(p.btn)
                    .text_color(p.btn_text)
                    .on_click(cx.listener(|s, _, _, cx| s.connect_github(cx))),
            );
        }
        card = card.child(header);
        if user.is_none() && !login.busy && github::configured_client().is_none() {
            card = card.child(
                col()
                    .gap(px(6.))
                    .child(small_input(&login.client, "GitHub OAuth client ID"))
                    .child(
                        label("This build needs the public client ID of a GitHub OAuth app with Device Flow enabled. Never enter a client secret or token.", 12., 17.)
                            .text_color(p.secondary)
                            .whitespace_normal(),
                    ),
            );
        }
        if let Some(code) = login.code.clone() {
            card = card.child(
                row()
                    .flex_wrap()
                    .gap(px(10.))
                    .child(label(code.clone(), 18., 26.).font_weight(FontWeight::MEDIUM))
                    .child(action("github-copy", "Copy code", p).on_click(cx.listener(
                        move |_, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                        },
                    )))
                    .child(
                        action("github-browser", "Open GitHub", p).on_click(cx.listener(
                            |s, _, _, cx| {
                                if let Err(e) = auth::open_browser(github::VERIFY) {
                                    s.prefs.github.message = format!(
                                        "{e}. Visit {url} to enter this code.",
                                        url = github::VERIFY
                                    );
                                    cx.notify();
                                }
                            },
                        )),
                    ),
            );
        }
        card.when(!login.message.is_empty(), |card| {
            card.child(
                label(login.message.clone(), 13., 18.)
                    .mt(px(8.))
                    .text_color(if login.failed() {
                        controls::error_color(p)
                    } else {
                        p.secondary
                    })
                    .whitespace_normal(),
            )
        })
    }
}
