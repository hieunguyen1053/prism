//! Creating an empty GitHub repository connects origin. Committing local
//! files and publishing a branch remain separate, deliberate operations.
use super::*;
use crate::{
    github::{Account, NewRepository},
    vcs,
};
use gpui_component::{Disableable as _, switch::Switch};

pub(super) struct Form {
    account: Account,
    owners: Vec<String>,
    owner: String,
    name: Entity<InputState>,
    description: Entity<InputState>,
    private: bool,
    message: String,
}

impl Form {
    fn new(root: &Path, account: &Account, w: &mut Window, cx: &mut App) -> Self {
        let name = input("Repository name", w, cx);
        let suggested = root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .replace(
                |c: char| !c.is_ascii_alphanumeric() && !".-_".contains(c),
                "-",
            );
        set_input(&name, suggested, w, cx);
        Self {
            account: account.clone(),
            owners: vec![account.login.clone()],
            owner: account.login.clone(),
            name,
            description: input("Description (optional)", w, cx),
            private: true,
            message: String::new(),
        }
    }

    fn project(&self, cx: &App) -> NewRepository {
        NewRepository {
            owner: self.owner.clone(),
            name: value(&self.name, cx).trim().to_owned(),
            description: value(&self.description, cx).trim().to_owned(),
            private: self.private,
        }
    }
}

impl Workspace {
    fn new_github_repository(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = self.settings.github_user.clone() else {
            self.open_github_settings(w, cx);
            return;
        };
        if self.collaboration.busy {
            return;
        }
        let mut form = Form::new(&self.root, &account, w, cx);
        let request = form.name.entity_id();
        form.message = "Loading organizations…".into();
        self.collaboration.publish = Some(form);
        self.collaboration.finish(Ok(""));
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let owners = cx.background_spawn(async move { account.owners() }).await;
            let _ = this.update_in(cx, |s, _, cx| {
                if let Some(form) = &mut s.collaboration.publish
                    && form.name.entity_id() == request
                {
                    match owners {
                        Ok(owners) => {
                            form.owners = owners;
                            form.message.clear();
                        }
                        Err(e) => form.message = format!("Could not load organizations. {e}"),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn create_github_repository(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.collaboration;
        let Some(form) = &state.publish else { return };
        if state.busy || self.settings.github_user.as_ref() != Some(&form.account) {
            return;
        }
        let project = form.project(cx);
        if let Err(e) = project.validate() {
            state.finish(Err(e));
            cx.notify();
            return;
        }
        let account = form.account.clone();
        let root = self.root.clone();
        state.working("Creating an empty GitHub repository…");
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let (created, status) = cx.background_spawn(async move {
                let created = account.create(&root, &project);
                let status = vcs::sync::status(&root);
                (created, status)
            }).await;
            let _ = this.update_in(cx, |s, _, cx| {
                let state = &mut s.collaboration;
                state.uninitialized = !s.root.join(".git").exists();
                state.page = Page::Sync;
                state.sync.snapshot = status.ok();
                match created {
                    Ok(full_name) => {
                        state.publish = None;
                        state.finish(Ok(&format!("Connected {full_name} as origin. Use Changes to stage and commit, then Sync to push.")));
                    }
                    Err(error) => state.finish(Err(error)),
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn github_setup(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let busy = self.collaboration.busy;
        let note = |text: String| {
            label(text, 12., 18.)
                .text_color(p.secondary)
                .whitespace_normal()
        };
        let button = |id: &'static str, text: &'static str| {
            button(id)
                .h(px(32.))
                .px(px(12.))
                .bg(p.active)
                .disabled(busy)
                .child(label(text, 13., 18.))
        };
        let card = col()
            .flex_shrink_0()
            .w_full()
            .gap(px(10.))
            .mt(px(4.))
            .pt(px(14.))
            .border_t_1()
            .border_color(p.border)
            .child(title("GitHub"));
        let Some(form) = &self.collaboration.publish else {
            let account = self.settings.github_user.as_ref();
            let help = match account {
                Some(a) => format!("Connected as @{}. Create an empty repository for this project and add it as origin.", a.login),
                None => "Connect your account to create a repository. You can also add a remote in Git and refresh this tab.".into(),
            };
            return card.child(note(help)).child(
                row().child(
                    button(
                        "github-new",
                        if account.is_some() {
                            "Create on GitHub…"
                        } else {
                            "Connect GitHub"
                        },
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.new_github_repository(w, cx))),
                ),
            );
        };
        let mut owners = row().flex_wrap().gap(px(6.));
        for (i, name) in form.owners.iter().enumerate() {
            let owner = name.clone();
            owners = owners.child(
                crate::ui::button(("github-owner", i))
                    .h(px(28.))
                    .px(px(10.))
                    .disabled(busy)
                    .bg(p.hover)
                    .when(*name == form.owner, |b| b.bg(p.btn).text_color(p.btn_text))
                    .child(label(name.clone(), 12., 17.).truncate())
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(form) = &mut s.collaboration.publish {
                            form.owner = owner.clone();
                            cx.notify();
                        }
                    })),
            );
        }
        let privacy = if form.private {
            "Private repository"
        } else {
            "Public repository"
        };
        let help = if self.collaboration.uninitialized {
            "Initializes local Git, creates an empty repository and connects origin. Files stay local until you push."
        } else {
            "Creates an empty repository and connects origin. Files stay local until you push."
        };
        card.child(note("Owner".into()))
            .child(owners)
            .when(!form.message.is_empty(), |card| {
                card.child(note(form.message.clone()))
            })
            .child(note("Repository name".into()))
            .child(field(&form.name, p))
            .child(field(&form.description, p))
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        Switch::new("github-private")
                            .accessibility_label("Private repository")
                            .checked(form.private)
                            .disabled(busy)
                            .on_change(cx.listener(|s, private, _, cx| {
                                if let Some(form) = &mut s.collaboration.publish {
                                    form.private = *private;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(label(privacy, 13., 18.)),
            )
            .child(note(help.into()))
            .when(!form.private, |card| {
                card.child(note(
                    "Anyone can see the repository and any commits you push.".into(),
                ))
            })
            .child(
                row()
                    .gap(px(6.))
                    .flex_wrap()
                    .child(
                        button(
                            "github-create",
                            if form.private {
                                "Create private repository"
                            } else {
                                "Create public repository"
                            },
                        )
                        .bg(p.btn)
                        .text_color(p.btn_text)
                        .on_click(cx.listener(|s, _, w, cx| s.create_github_repository(w, cx))),
                    )
                    .child(
                        button("github-dismiss", "Cancel")
                            .bg(p.hover)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.reset_github_form();
                                s.collaboration.finish(Ok(""));
                                cx.notify();
                            })),
                    ),
            )
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(super) async fn exercise_github_form(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let account: Account = serde_json::from_str(r#"{"id":125,"login":"writer"}"#)?;
        d.change(|s, w, cx| {
            let mut form = Form::new(&s.root, &account, w, cx);
            form.owners.push("research".into());
            s.settings.github_user = Some(account);
            s.collaboration.publish = Some(form);
            cx.notify();
        })?;
        d.frame().await?;
        let project = d.read(|s, cx| s.collaboration.publish.as_ref().unwrap().project(cx))?;
        ensure!(project.name == "sample" && project.owner == "writer" && project.private);
        d.shot("github-create")?;
        d.click(1043., 271.).await?;
        d.click(975., 425.).await?;
        let selected = d.read(|s, cx| s.collaboration.publish.as_ref().unwrap().project(cx))?;
        ensure!(selected.owner == "research" && !selected.private);
        d.shot("github-public")?;
        d.change(|s, w, cx| {
            let form = s.collaboration.publish.as_ref().unwrap();
            set_input(&form.name, "../invalid", w, cx);
            s.create_github_repository(w, cx);
        })?;
        ensure!(d.read(|s, _| !s.collaboration.busy && !s.collaboration.error.is_empty())?);
        d.change(|s, _, cx| {
            s.settings.github_user = None;
            s.reset_github_form();
            s.collaboration.finish(Ok(""));
            cx.notify();
        })?;
        Ok(())
    }
}
