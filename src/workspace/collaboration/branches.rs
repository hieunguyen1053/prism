use super::*;
use crate::vcs::{
    branches::{self as git, Branch, Branches, Tag},
    remote::Remote,
};
use gpui_component::Disableable as _;

pub(super) struct Manager {
    pub(super) data: Option<Arc<Branches>>,
    pub(super) name: Entity<InputState>,
    pub(super) confirm: Option<Action>,
}

impl Manager {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        Self {
            data: None,
            name: input("New branch name", w, cx),
            confirm: None,
        }
    }
}

#[derive(Clone)]
pub(super) enum Action {
    Refresh,
    Create(String),
    Track(Branch),
    Switch(Branch),
    Delete(Branch),
    Fetch(Remote),
    Publish(Remote, Tag),
    Remove(Tag),
}

impl Action {
    fn question(&self) -> Option<String> {
        match self {
            Self::Delete(b) => Some(format!(
                "Delete local branch {}? The remote is unchanged.",
                b.name
            )),
            Self::Remove(t) => Some(format!(
                "Delete the local tag {}? The remote is unchanged.",
                t.name
            )),
            Self::Publish(r, t) => Some(format!(
                "Publish tag {} at {} and its history to {}?",
                t.name,
                &t.commit.to_string()[..8],
                r.destination(true)
            )),
            _ => None,
        }
    }
}

impl Workspace {
    pub(super) fn branch_work(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.collaboration.busy {
            return;
        }
        self.collaboration.branches.confirm = None;
        let data = self.collaboration.branches.data.clone();
        // Checkout touches editor files. Perform the final clean-buffer check
        // and local checkout together, with no intervening network wait.
        let switched = if let Action::Switch(branch) = &action {
            (|| {
                self.ready_for_checkout()?;
                let head = &data.as_ref().context("Refresh branches.")?.head;
                let removed = git::switch(&self.root, head, branch)?;
                self.after_checkout(&removed, w, cx);
                Ok::<_, anyhow::Error>(())
            })()
        } else {
            Ok(())
        };
        self.collaboration.working(match action {
            Action::Fetch(_) => "Fetching branches…",
            Action::Publish(..) => "Publishing tag…",
            _ => "Reading branches and tags…",
        });
        let root = self.root.clone();
        cx.notify();
        let account = self.settings.github_user.clone();
        cx.spawn_in(w, async move |this, cx| {
            let (action, result, updated) = cx
                .background_spawn(async move {
                    let result = (|| -> Result<&'static str> {
                        let head = || data.as_ref().map(|v| &v.head).context("Refresh branches.");
                        match &action {
                            Action::Refresh => Ok(""),
                            Action::Switch(_) => {
                                switched?;
                                Ok("Switched branch.")
                            }
                            Action::Create(name) => {
                                git::create(&root, head()?, name.trim(), None)?;
                                Ok("Created local branch. Select Switch to work on it.")
                            }
                            Action::Track(source) => {
                                let (_, name) = source
                                    .name
                                    .split_once('/')
                                    .context("Invalid remote branch.")?;
                                git::create(&root, head()?, name, Some(source))?;
                                Ok("Created a local tracking branch.")
                            }
                            Action::Delete(branch) => {
                                git::delete(&root, head()?, branch)?;
                                Ok("Deleted local branch.")
                            }
                            Action::Fetch(remote) => {
                                git::fetch(&root, remote, account.as_ref())?;
                                Ok("Updated remote branches.")
                            }
                            Action::Publish(remote, tag) => {
                                git::push_tag(&root, remote, tag, account.as_ref())?;
                                Ok("Published tag.")
                            }
                            Action::Remove(tag) => {
                                git::delete_tag(&root, tag)?;
                                Ok("Deleted local tag.")
                            }
                        }
                    })();
                    (action, result, git::list(&root))
                })
                .await;
            let _ = this.update_in(cx, |s, w, cx| {
                let state = &mut s.collaboration;
                if result.is_ok()
                    && let Action::Create(name) = &action
                    && value(&state.branches.name, cx) == *name
                {
                    set_input(&state.branches.name, "", w, cx);
                }
                match updated {
                    Ok(data) => {
                        state.branches.data = Some(Arc::new(data));
                        state.finish(result);
                    }
                    Err(error) => {
                        state.branches.data = None;
                        state.finish(Err(result.err().unwrap_or(error)));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn branches_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.collaboration.branches;
        let busy = self.collaboration.busy;
        let Some(data) = &state.data else {
            return col();
        };
        let control = |id: &'static str, i: usize, caption: &'static str, action: Action| {
            button((id, i))
                .px(px(8.))
                .h(px(27.))
                .text_size(px(12.))
                .bg(p.hover)
                .child(caption)
                .disabled(busy)
                .on_click(cx.listener(move |s, _, w, cx| {
                    if action.question().is_some() {
                        s.collaboration.branches.confirm = Some(action.clone());
                        cx.notify();
                    } else {
                        s.branch_work(action.clone(), w, cx);
                    }
                }))
        };
        let mut panel = col().flex_1().min_h_0();
        if let Some(action) = &state.confirm
            && let Some(question) = action.question()
        {
            panel =
                panel.child(
                    col()
                        .m(px(12.))
                        .p(px(10.))
                        .gap(px(6.))
                        .rounded(px(10.))
                        .bg(p.code)
                        .child(label(question, 13., 18.).whitespace_normal())
                        .child(
                            row()
                                .gap(px(6.))
                                .child(button("cancel-branch").child("Cancel").on_click(
                                    cx.listener(|s, _, _, cx| {
                                        s.collaboration.branches.confirm = None;
                                        cx.notify();
                                    }),
                                ))
                                .child(
                                    button("accept-branch")
                                        .child("Confirm")
                                        .bg(p.active)
                                        .px(px(8.))
                                        .on_click(cx.listener(|s, _, w, cx| {
                                            if let Some(action) =
                                                s.collaboration.branches.confirm.take()
                                            {
                                                s.branch_work(action, w, cx)
                                            }
                                        })),
                                ),
                        ),
                );
        }
        let mut body = col()
            .id("branch-list")
            .overflow_y_scroll()
            .min_h_0()
            .flex_1()
            .gap(px(8.))
            .p(px(14.))
            .child(title("Local branches"))
            .child(
                row()
                    .gap(px(6.))
                    .flex_shrink_0()
                    .child(div().flex_1().min_w_0().child(field(&state.name, p)))
                    .child(
                        button("new-branch")
                            .child("Create")
                            .bg(p.active)
                            .h(px(32.))
                            .px(px(10.))
                            .disabled(busy || data.head.id.is_none())
                            .on_click(cx.listener(|s, _, w, cx| {
                                let name = value(&s.collaboration.branches.name, cx);
                                s.branch_work(Action::Create(name), w, cx)
                            })),
                    ),
            );
        if data.head.id.is_none() {
            body = body.child(
                label("Create an initial commit in Changes.", 12., 17.).text_color(p.secondary),
            );
        }
        for remote in [false, true] {
            if remote {
                let mut bar = row()
                    .gap(px(6.))
                    .pt(px(6.))
                    .child(title("Remote branches"))
                    .child(spacer());
                if let Some(remote) = &data.remote {
                    bar = bar.child(control(
                        "fetch-branches",
                        0,
                        "Fetch",
                        Action::Fetch(remote.clone()),
                    ));
                }
                body = body.child(bar);
                if data.remote.is_none() {
                    body = body.child(
                        label("Connect a remote in Sync.", 12., 17.).text_color(p.secondary),
                    );
                }
            }
            for (i, b) in data
                .branches
                .iter()
                .enumerate()
                .filter(|(_, b)| b.remote == remote)
            {
                let current = !remote && data.head.branch.as_ref() == Some(&b.name);
                let mut line = row()
                    .gap(px(6.))
                    .flex_shrink_0()
                    .w_full()
                    .min_h(px(28.))
                    .child(
                        icon(if current { "check" } else { "git-branch" }, 14.)
                            .text_color(p.secondary),
                    )
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(label(b.name.clone(), 13., 18.).truncate())
                            .when_some(b.upstream.as_ref(), |v, up| {
                                v.child(
                                    label(up.clone(), 12., 17.)
                                        .truncate()
                                        .text_color(p.secondary),
                                )
                            }),
                    );
                if current {
                    line = line.child(label("Current", 12., 17.).text_color(p.secondary));
                } else if remote {
                    if data
                        .branches
                        .iter()
                        .any(|local| local.upstream.as_ref() == Some(&b.name))
                    {
                        line = line.child(label("Tracked", 12., 17.).text_color(p.secondary));
                    } else {
                        line = line.child(control(
                            "track-branch",
                            i,
                            "Track",
                            Action::Track(b.clone()),
                        ));
                    }
                } else {
                    line = line
                        .child(control(
                            "switch-branch",
                            i,
                            "Switch",
                            Action::Switch(b.clone()),
                        ))
                        .child(control(
                            "delete-branch",
                            i,
                            "Delete…",
                            Action::Delete(b.clone()),
                        ));
                }
                body = body.child(line);
            }
        }
        let mut header = row().pt(px(6.)).child(title("Tags")).child(spacer());
        if let Some(id) = data.head.id {
            header = header.child(
                button("tag-head")
                    .px(px(8.))
                    .h(px(28.))
                    .text_size(px(12.))
                    .bg(p.hover)
                    .child("Tag HEAD…")
                    .disabled(busy)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.modal(Dialog::GitTag(id.to_string()), w, cx)
                    })),
            );
        }
        body = body.child(header);
        for (i, t) in data.tags.iter().enumerate() {
            let mut line = row()
                .gap(px(6.))
                .flex_shrink_0()
                .min_h(px(28.))
                .child(icon("tag", 13.))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(label(t.name.clone(), 13., 18.).truncate())
                        .child(
                            label(t.commit.to_string()[..8].to_owned(), 12., 17.)
                                .text_color(p.secondary),
                        ),
                );
            if let Some(remote) = &data.remote {
                line = line.child(control(
                    "push-tag",
                    i,
                    "Push…",
                    Action::Publish(remote.clone(), t.clone()),
                ));
            }
            line = line.child(control(
                "delete-tag",
                i,
                "Delete…",
                Action::Remove(t.clone()),
            ));
            body = body.child(line);
        }
        panel.child(body)
    }
}
