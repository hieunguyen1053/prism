use super::*;
use crate::{review::EditPreview, vcs::local, workspace::assistant::diff_view};
use gpui_component::Disableable as _;

pub(super) struct Staging {
    pub(super) message: Entity<InputState>,
    pub(super) changes: Option<Arc<local::Changes>>,
    refresh: u64,
    preview: Option<(local::File, Arc<EditPreview>, ListState)>,
}

impl Staging {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let message = input("Commit message", w, cx);
        cx.subscribe(&message, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self {
            message,
            changes: None,
            refresh: 0,
            preview: None,
        }
    }
}

pub(super) enum Action {
    Refresh,
    Initialize,
    Stage(Option<String>, bool),
    Commit(String),
}

impl Workspace {
    // Coalesce watcher updates without locking the UI or discarding a message
    // while it is being typed. Explicit stage/commit operations take priority.
    pub(in crate::workspace) fn refresh_git_view(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel != Panel::Version || self.collaboration.busy || self.quitting {
            return;
        }
        let uninitialized = !self.root.join(".git").exists();
        if self.collaboration.uninitialized != uninitialized {
            self.switch_git(self.collaboration.page, w, cx);
            return;
        }
        if self.collaboration.uninitialized {
            return;
        }
        if self.collaboration.page == Page::History && self.tools.compare.is_none() {
            self.reload_history(cx);
        }
        if self.collaboration.page != Page::Changes {
            return;
        }
        let state = &mut self.collaboration.staging;
        state.refresh += 1;
        let request = state.refresh;
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { local::changes(&root) })
                .await;
            let _ = this.update(cx, |s, cx| {
                let git = &mut s.collaboration;
                if git.busy
                    || git.staging.refresh != request
                    || git.page != Page::Changes
                    || s.panel != Panel::Version
                {
                    return;
                }
                match result {
                    Ok(data) => {
                        if let Some((file, ..)) = &git.staging.preview
                            && !data.staged.contains(file)
                            && !data.unstaged.contains(file)
                        {
                            git.staging.preview = None;
                        }
                        git.staging.changes = Some(Arc::new(data));
                    }
                    Err(error) => {
                        git.staging.changes = None;
                        git.finish(Err(error));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn stage_work(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.collaboration.busy {
            return;
        }
        let state = &mut self.collaboration;
        let snapshot = state.staging.changes.clone();
        let root = self.root.clone();
        if let Action::Stage(path, true) = &action
            && self.tabs.iter().any(|t| {
                (t.dirty || t.merge.is_some() || t.crop.is_some())
                    && path
                        .as_ref()
                        .is_none_or(|name| crate::vcs::relative(&t.rel) == *name)
            })
        {
            state.finish(Err(anyhow::anyhow!(
                "Save or resolve editor changes before staging these files."
            )));
            cx.notify();
            return;
        }
        state.staging.preview = None;
        state.staging.refresh += 1;
        state.working(match &action {
            Action::Initialize => "Initializing Git…",
            Action::Refresh => "Reading Git status…",
            Action::Stage(..) => "Updating the staging area…",
            Action::Commit(_) => "Committing staged changes…",
        });
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let (action, result, updated) = cx
                .background_spawn(async move {
                    let result = (|| -> Result<String> {
                        let changes = || snapshot.as_deref().context("Refresh Git status first.");
                        match &action {
                            Action::Refresh => Ok(String::new()),
                            Action::Initialize => {
                                local::init(&root)?;
                                Ok("Initialized Git. Stage files for the first commit.".into())
                            }
                            Action::Stage(path, stage) => {
                                changes()?.stage(&root, path.as_deref(), *stage)?;
                                Ok(String::new())
                            }
                            Action::Commit(message) => {
                                let id = changes()?.commit(&root, message)?;
                                Ok(format!("Committed {} locally.", &id.to_string()[..8]))
                            }
                        }
                    })();
                    let updated = local::changes(&root);
                    (action, result, updated)
                })
                .await;
            let _ = this.update_in(cx, |s, w, cx| {
                let state = &mut s.collaboration;
                state.uninitialized = !s.root.join(".git").exists();
                state.page = Page::Changes;
                if result.is_ok()
                    && let Action::Commit(message) = &action
                {
                    if value(&state.staging.message, cx) == *message {
                        set_input(&state.staging.message, "", w, cx);
                    }
                    state.changes.review = None;
                    state.discussions.board = None;
                }
                match updated {
                    Ok(data) => {
                        state.staging.changes = Some(Arc::new(data));
                        state.finish(result.as_deref().map_err(|err| anyhow::anyhow!("{err}")));
                    }
                    Err(e) => {
                        state.staging.changes = None;
                        state.finish(Err(result.err().unwrap_or(e)));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn inspect_local(&mut self, file: local::File, w: &mut Window, cx: &mut Context<Self>) {
        if self.collaboration.busy {
            return;
        }
        if self
            .collaboration
            .staging
            .preview
            .take()
            .is_some_and(|(selected, ..)| selected == file)
        {
            cx.notify();
            return;
        }
        self.collaboration.working("Loading diff…");
        self.collaboration.staging.refresh += 1;
        let root = self.root.clone();
        cx.spawn_in(w, async move |this, cx| {
            let (file, result) = cx
                .background_spawn(async move {
                    let preview = file.preview(&root);
                    (file, preview)
                })
                .await;
            let _ = this.update_in(cx, |s, _, cx| {
                match result {
                    Ok(data) => {
                        let scroll = ListState::new(data.lines.len(), ListAlignment::Top, px(128.));
                        s.collaboration.staging.preview = Some((file, Arc::new(data), scroll));
                        s.collaboration.finish(Ok(""));
                    }
                    Err(e) => s.collaboration.finish(Err(e)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn init_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let initialize = button("git-init")
            .bg(p.btn)
            .text_color(p.btn_text)
            .px(px(14.))
            .h(px(32.))
            .child("Initialize Git")
            .disabled(self.collaboration.busy)
            .on_click(cx.listener(|s, _, w, cx| s.stage_work(Action::Initialize, w, cx)));
        let help = label(
            if self.settings.local_history.enabled {
                "Prism automatically saves file versions in Timeline. Set up Git for commits and branches."
            } else {
                "Automatic Local History is off in Settings → Files & History. You can still open saved versions."
            },
            13.,
            19.,
        )
        .whitespace_normal()
        .text_color(p.secondary);
        col().flex_1().min_h_0().child(
            col()
                .id("git-setup")
                .overflow_y_scroll()
                .w_full()
                .p(px(18.))
                .gap(px(12.))
                .child(title("Local History and Git"))
                .child(help)
                .child(
                    row()
                        .flex_wrap()
                        .gap(px(6.))
                        .child(initialize)
                        .child(self.timeline_shortcut(p, cx)),
                )
                .child(self.github_setup(p, cx)),
        )
    }

    pub(super) fn staging_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.collaboration.staging;
        let Some(data) = &state.changes else {
            return col();
        };
        let busy = self.collaboration.busy;
        let mut body = col()
            .id("git-staging")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .p(px(14.))
            .gap(px(12.))
            .child(
                row()
                    .gap(px(6.))
                    .flex_shrink_0()
                    .child(icon("git-branch", 15.))
                    .child(title(data.head.title().to_owned()).truncate().flex_1())
                    .child(
                        label(
                            data.head
                                .id
                                .map(|id| id.to_string()[..8].to_string())
                                .unwrap_or_else(|| "No commits".into()),
                            12.,
                            17.,
                        )
                        .text_color(p.muted),
                    ),
            );
        if let Some(note) = data.blocked {
            body = body.child(
                label(note, 13., 18.)
                    .whitespace_normal()
                    .text_color(p.secondary),
            );
        }
        if data.skipped > 0 {
            body = body.child(
                label(
                    format!(
                        "{} private or unsupported changes hidden. Review them in Git.",
                        data.skipped
                    ),
                    12.,
                    17.,
                )
                .whitespace_normal()
                .text_color(p.secondary),
            );
        }
        let issue = data.can_commit().err();
        let can_commit = !busy && issue.is_none() && !value(&state.message, cx).trim().is_empty();
        let mut form = col()
            .gap(px(8.))
            .flex_shrink_0()
            .child(field(&state.message, p))
            .child(
                row()
                    .gap(px(6.))
                    .child(
                        button("git-commit")
                            .h(px(30.))
                            .px(px(14.))
                            .bg(p.active)
                            .when(can_commit, |b| b.bg(p.btn).text_color(p.btn_text))
                            .disabled(!can_commit)
                            .child("Commit")
                            .on_click(cx.listener(|s, _, w, cx| {
                                let message = value(&s.collaboration.staging.message, cx);
                                s.stage_work(Action::Commit(message), w, cx)
                            })),
                    )
                    .child(
                        label(format!("{} staged", data.staged.len()), 12., 17.)
                            .text_color(p.secondary),
                    ),
            );
        if let Some(e) = issue
            && !data.staged.is_empty()
            && data.blocked.is_none()
        {
            form = form.child(
                label(e.to_string(), 12., 17.)
                    .text_color(p.secondary)
                    .whitespace_normal(),
            );
        }
        body = body.child(form);
        if data.staged.is_empty() && data.unstaged.is_empty() && data.skipped == 0 {
            body = body.child(label("Working tree clean", 13., 18.).text_color(p.secondary));
        }
        for (staged, files, name, group, prefix) in [
            (true, &data.staged, "Staged", "Unstage all", "git-staged"),
            (
                false,
                &data.unstaged,
                "Changes",
                "Stage all",
                "git-unstaged",
            ),
        ] {
            if files.is_empty() {
                continue;
            }
            let mut block = col()
                .gap(px(3.))
                .w_full()
                .flex_shrink_0()
                .border_t_1()
                .border_color(p.border)
                .pt(px(6.))
                .child(
                    row()
                        .gap(px(6.))
                        .child(title(format!("{name} · {}", files.len())))
                        .child(spacer())
                        .child(
                            button(group)
                                .px(px(9.))
                                .h(px(28.))
                                .text_size(px(12.))
                                .bg(p.hover)
                                .child(group)
                                .disabled(busy || data.blocked.is_some())
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.stage_work(Action::Stage(None, !staged), w, cx)
                                })),
                        ),
                );
            for (i, file) in files.iter().enumerate() {
                let path = file.path.clone();
                let inspect = file.clone();
                let preview = state.preview.as_ref().filter(|(f, ..)| f == file);
                let action = if staged { "Unstage" } else { "Stage" };
                let row = row()
                    .w_full()
                    .gap(px(5.))
                    .min_h(px(30.))
                    .rounded(px(7.))
                    .hover(|v| v.bg(p.hover))
                    .child(
                        row()
                            .id((prefix, i))
                            .cursor_pointer()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(icon(
                                if preview.is_some() {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                12.,
                            ))
                            .child(label(path.clone(), 13., 18.).truncate().flex_1())
                            .child(label(file.kind, 12., 17.).text_color(p.secondary))
                            .tooltip(tip(format!("View diff for {path}")))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.inspect_local(inspect.clone(), w, cx)
                            })),
                    )
                    .child(
                        icon_btn((action, i), if staged { "minus" } else { "plus" }, p)
                            .size(px(26.))
                            .tooltip(format!("{action} {path}"))
                            .disabled(busy || data.blocked.is_some())
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.stage_work(Action::Stage(Some(path.clone()), !staged), w, cx)
                            })),
                    );
                block = block.child(row);
                if let Some((_, diff, scroll)) = preview {
                    if diff.lines.is_empty() {
                        block = block.child(label("No text changes", 12., 17.).text_color(p.muted));
                    } else {
                        block =
                            block.child(diff_view(diff.clone(), scroll.clone(), i, px(224.), p));
                    }
                }
            }
            body = body.child(block);
        }
        if data
            .unstaged
            .iter()
            .any(|file| file.kind == "Untracked" && file.path.ends_with(".synctex.gz"))
        {
            body = body.child(
                label(
                    "Stage all includes untracked build outputs. Add generated files to .gitignore to keep them local.",
                    12.,
                    17.,
                )
                .whitespace_normal()
                .text_color(p.secondary),
            );
        }
        col().flex_1().min_h_0().child(body)
    }
}
