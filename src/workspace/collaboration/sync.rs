use super::*;
use crate::{
    review::EditPreview,
    vcs::sync::{self as git, Action as Operation, File, Status, Summary, Target},
    workspace::assistant::diff_view,
};
use gpui_component::Disableable as _;

#[cfg(feature = "visual-tests")]
type Centers = std::rc::Rc<std::cell::RefCell<Vec<Point<Pixels>>>>;

#[derive(Default)]
pub(super) struct BranchSync {
    pub(super) snapshot: Option<Status>,
    pub(super) confirm: Option<(Operation, Target)>,
    pub(super) preview: Option<(Operation, usize, Arc<EditPreview>, ListState)>,
    #[cfg(feature = "visual-tests")]
    pub(super) controls: Centers,
    #[cfg(feature = "visual-tests")]
    pub(super) files: Centers,
}

fn short(id: git2::Oid) -> String {
    id.to_string()[..8].to_owned()
}

impl Workspace {
    pub(in crate::workspace) fn ready_for_checkout(&self) -> Result<()> {
        ensure!(
            !self.quitting
                && self
                    .tabs
                    .iter()
                    .all(|t| !t.dirty && t.merge.is_none() && t.crop.is_none()),
            "Save or resolve pending editor changes before updating project files."
        );
        ensure!(
            !self.chat.busy() && self.chat.review.is_empty(),
            "Finish the assistant edit review before updating project files."
        );
        ensure!(
            self.build.job.is_none(),
            "Wait for compilation to finish before updating project files."
        );
        Ok(())
    }

    pub(in crate::workspace) fn after_checkout(
        &mut self,
        removed: &[String],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tools.compare = None;
        self.refresh_project(w, cx);
        for i in (0..self.tabs.len()).rev() {
            let tab = &self.tabs[i];
            if !tab.dirty
                && removed.contains(&crate::vcs::relative(&tab.rel))
                && !self.files.iter().any(|f| f.rel == tab.rel)
            {
                self.remove_tab(i, w, cx);
            }
        }
        // Reanchor discussions and rescan the author's pinned
        // review on first use of those views.
        self.collaboration.changes.review = None;
        self.collaboration.discussions.board = None;
        if self.active.is_none()
            && let Some(rel) = project::initial(&self.files)
        {
            self.open_tab(rel, w, cx);
        }
    }
    fn start_sync(
        &mut self,
        action: Operation,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if self.collaboration.busy {
            return Ok(());
        }
        if action == Operation::Pull {
            self.ready_for_checkout()?;
        }
        let snapshot = self
            .collaboration
            .sync
            .snapshot
            .as_ref()
            .context("Refresh Git status.")?;
        let target = snapshot.allowed(action)?.clone();
        if action == Operation::Fetch {
            self.sync_work(Some((action, target)), w, cx);
        } else {
            self.collaboration.finish(Ok(""));
            self.collaboration.sync.confirm = Some((action, target));
            cx.notify();
        }
        Ok(())
    }

    fn confirm_sync(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.collaboration.busy {
            return;
        }
        let Some((action, target)) = self.collaboration.sync.confirm.take() else {
            return;
        };
        if action == Operation::Pull
            && let Err(error) = self.ready_for_checkout()
        {
            self.collaboration.finish(Err(error));
            cx.notify();
            return;
        }
        self.sync_work(Some((action, target)), w, cx);
    }

    pub(super) fn sync_work(
        &mut self,
        request: Option<(Operation, Target)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.collaboration.busy {
            return;
        }
        let root = self.root.clone();
        let operation = request.as_ref().map(|(action, _)| *action);
        self.collaboration.sync.confirm = None;
        self.collaboration.sync.preview = None;
        self.collaboration.working(match operation {
            None => "Reading project Git…",
            Some(Operation::Fetch) => "Fetching the selected branch…",
            Some(Operation::Pull) => "Checking the reviewed commit…",
            Some(Operation::Push) => "Checking history and publishing…",
        });
        cx.notify();
        let account = self.settings.github_user.clone();
        cx.spawn_in(w, async move |this, cx| {
            let path = root.clone();
            let result = cx
                .background_spawn(async move {
                    match request {
                        None => Ok(None),
                        Some((Operation::Fetch, target)) => {
                            git::fetch(&path, &target, account.as_ref()).map(|_| None)
                        }
                        Some((Operation::Pull, target)) => {
                            git::prepare_pull(&path, &target, account.as_ref()).map(Some)
                        }
                        Some((Operation::Push, target)) => {
                            git::push(&path, &target, account.as_ref()).map(|_| None)
                        }
                    }
                })
                .await;
            let outcome = match result {
                Ok(Some(ready)) => {
                    // The author can edit during the network request. Check
                    // again in the window immediately before the local update.
                    let Ok(result) = this.update_in(cx, |s, w, cx| {
                        s.ready_for_checkout()?;
                        let removed = ready.apply(&root)?;
                        s.after_checkout(&removed, w, cx);
                        Ok::<(), anyhow::Error>(())
                    }) else {
                        return;
                    };
                    result
                }
                other => other.map(|_| ()),
            };
            let status = cx.background_spawn(async move { git::status(&root) }).await;
            let _ = this.update_in(cx, |s, _, cx| {
                let message = match operation {
                    None => "",
                    Some(Operation::Fetch) => "Fetched the branch. Local files are unchanged.",
                    Some(Operation::Pull) => {
                        "Pulled the reviewed commits. Project files refreshed."
                    }
                    Some(Operation::Push) => "Published the reviewed commits.",
                };
                match status {
                    Ok(snapshot) => {
                        s.collaboration.sync.snapshot = Some(snapshot);
                        s.collaboration.finish(outcome.map(|_| message));
                    }
                    Err(e) => {
                        s.collaboration.sync.snapshot = None;
                        s.collaboration.finish(Err(outcome.err().unwrap_or(e)));
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn inspect_synced_file(
        &mut self,
        operation: Operation,
        index: usize,
        file: File,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.collaboration.busy {
            return;
        }
        let path = self.root.clone();
        if let Some((op, i, ..)) = self.collaboration.sync.preview.take()
            && op == operation
            && i == index
        {
            cx.notify();
            return;
        }
        self.collaboration
            .working("Reading the committed versions…");
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_spawn(async move { file.preview(&path) })
                .await;
            let _ = this.update_in(cx, |s, _, cx| {
                match result {
                    Ok(preview) => {
                        let scroll =
                            ListState::new(preview.lines.len(), ListAlignment::Top, px(128.));
                        s.collaboration.sync.preview =
                            Some((operation, index, Arc::new(preview), scroll));
                        s.collaboration.finish(Ok(""));
                    }
                    Err(error) => s.collaboration.finish(Err(error)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Workspace {
    pub(super) fn sync_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.collaboration.sync;
        let Some(status) = state.snapshot.as_ref() else {
            return col().flex_1();
        };
        let busy = self.collaboration.busy;
        let action = |id: &'static str, text: &'static str| {
            button(id)
                .h(px(29.))
                .px(px(11.))
                .bg(p.hover)
                .child(label(text, 12., 18.))
        };
        let note = |text: String| {
            label(text, 12., 18.)
                .whitespace_normal()
                .text_color(p.secondary)
        };
        let branch = row()
            .w_full()
            .gap(px(6.))
            .child(icon("git-branch", 15.))
            .child(title(status.branch.clone()).flex_1().truncate())
            .child(
                label(
                    status
                        .local
                        .map(short)
                        .unwrap_or_else(|| "No commits".into()),
                    12.,
                    17.,
                )
                .text_color(p.secondary),
            );
        let mut list = col()
            .id("sync-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(14.))
            .gap(px(12.));
        let mut head = col().flex_shrink_0().w_full().gap(px(8.)).child(branch);
        if let Some(destination) = &status.destination {
            head = head.child(note(destination.clone()));
        }
        if let Ok(cmp) = &status.comparison {
            let target = &cmp.target;
            let tracking = target.name();
            head = head.child(
                row()
                    .w_full()
                    .gap(px(8.))
                    .child(
                        label(tracking.clone(), 13., 18.)
                            .text_color(p.secondary)
                            .truncate()
                            .flex_1(),
                    )
                    .child(
                        label(
                            target
                                .fetched
                                .map(short)
                                .unwrap_or_else(|| "Not fetched".into()),
                            12.,
                            17.,
                        )
                        .text_color(p.secondary),
                    ),
            );
            let mut controls = row().gap(px(8.)).flex_wrap();
            if let Some((operation, reviewed)) = &state.confirm {
                let is_pull = *operation == Operation::Pull;
                let endpoint = reviewed.remote.destination(!is_pull);
                let local = short(reviewed.local);
                let remote = reviewed.fetched.map(short);
                let text = if is_pull {
                    format!(
                        "Fast-forward {} from {} to {} on {}? Only the reviewed commits will be applied.",
                        reviewed.branch,
                        local,
                        remote.unwrap_or_default(),
                        tracking
                    )
                } else {
                    let before = remote.unwrap_or_else(|| "no fetched tip".into());
                    let upstream = if reviewed.set_upstream {
                        " This also sets the upstream branch."
                    } else {
                        ""
                    };
                    format!(
                        "Publish {} at {} to {} ({before})? This shares committed files and history.{upstream} Staged and unsaved work stays local.",
                        reviewed.branch, local, tracking
                    )
                };
                head = head.child(
                    col()
                        .gap(px(6.))
                        .w_full()
                        .p(px(10.))
                        .bg(p.code)
                        .rounded(px(10.))
                        .child(label(text, 13., 19.).whitespace_normal())
                        .child(note(endpoint)),
                );
                controls =
                    controls
                        .child(action("sync-cancel", "Cancel").disabled(busy).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.collaboration.sync.confirm = None;
                                cx.notify()
                            }),
                        ))
                        .child(
                            action(
                                "sync-confirm",
                                if is_pull {
                                    "Confirm pull"
                                } else {
                                    "Confirm push"
                                },
                            )
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, w, cx| s.confirm_sync(w, cx))),
                        );
            } else {
                let counts = format!(
                    "{} incoming  ·  {} outgoing",
                    cmp.incoming.count, cmp.outgoing.count
                );
                head = head.child(label(counts, 13., 18.));
                for (id, name, operation) in [
                    ("sync-fetch", "Fetch", Operation::Fetch),
                    ("sync-pull", "Pull…", Operation::Pull),
                    ("sync-push", "Push…", Operation::Push),
                ] {
                    let unavailable = status.allowed(operation).err();
                    let help = unavailable
                        .as_ref()
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| target.remote.destination(operation == Operation::Push));
                    controls = controls.child(
                        action(id, name)
                            .tooltip(help)
                            .disabled(busy || unavailable.is_some())
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if let Err(e) = s.start_sync(operation, w, cx) {
                                    s.collaboration.finish(Err(e));
                                    cx.notify();
                                }
                            })),
                    );
                }
            }
            #[cfg(feature = "visual-tests")]
            let controls = controls.on_children_prepainted({
                let slots = state.controls.clone();
                move |bounds, _, _| {
                    *slots.borrow_mut() = bounds.iter().map(|b| b.center()).collect()
                }
            });
            head = head.child(controls);
            if cmp.incoming.count != 0 && cmp.outgoing.count != 0 {
                head = head.child(note(
                    "Branches diverged. Resolve the differences in Git and fetch again.".into(),
                ));
            } else if target.fetched.is_none() {
                head=head.child(note("Fetch to check for an existing branch. The outgoing preview shows local history.".into()));
            } else if cmp.incoming.count != 0
                && let Err(e) = status.allowed(Operation::Pull)
            {
                head = head.child(note(e.to_string()));
            } else if cmp.outgoing.count != 0
                && let Err(e) = status.allowed(Operation::Push)
            {
                head = head.child(note(e.to_string()));
            } else if state.confirm.is_none() {
                head = head.child(note(
                    "Compared with the last fetched commit. Fetch to check for updates.".into(),
                ));
            }
        } else if !status.has_remote {
            head = head.child(self.github_setup(p, cx));
        } else if let Err(e) = &status.comparison {
            head = head.child(note(e.clone()));
        }
        list = list.child(head);
        if let Ok(cmp) = &status.comparison {
            for (operation, description, summary) in [
                (Operation::Pull, "Incoming", &cmp.incoming),
                (Operation::Push, "Outgoing", &cmp.outgoing),
            ] {
                if summary.count > 0 {
                    list = list.child(self.committed_files(operation, description, summary, p, cx));
                }
            }
        }
        let work = &status.work;
        let mut files =
            col()
                .gap(px(7.))
                .w_full()
                .flex_shrink_0()
                .border_t_1()
                .border_color(p.border)
                .pt(px(10.))
                .child(
                    row()
                        .gap(px(6.))
                        .child(title("Local files"))
                        .child(spacer())
                        .child(action("review-saved", "Changes").disabled(busy).on_click(
                            cx.listener(|s, _, w, cx| s.switch_git(Page::Changes, w, cx)),
                        )),
                );
        if work.conflicts > 0 || work.in_progress {
            files = files.child(
                label(
                    format!(
                        "{} conflicts · Finish the current operation in Git.",
                        work.conflicts
                    ),
                    13.,
                    18.,
                )
                .whitespace_normal(),
            );
        }
        let unsaved = self.tabs.iter().filter(|tab| tab.dirty).count();
        files = files.child(note(format!(
            "{} staged  ·  {} modified  ·  {} untracked  ·  {unsaved} unsaved",
            work.staged, work.modified, work.untracked
        )));
        for entry in &work.paths {
            files = files.child(label(entry.clone(), 12., 17.).truncate());
        }
        files = files.child(note(
            "Stage and commit in Changes. Share Git notes separately in Comments.".into(),
        ));
        col().flex_1().min_h_0().child(list.child(files))
    }

    fn committed_files(
        &self,
        operation: Operation,
        description: &str,
        summary: &Summary,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.collaboration.sync;
        let mut card = col()
            .gap(px(7.))
            .rounded(px(12.))
            .p(px(12.))
            .bg(p.code)
            .border_1()
            .border_color(p.border)
            .w_full()
            .flex_shrink_0()
            .child(
                row()
                    .gap(px(8.))
                    .child(title(description.to_owned()))
                    .child(spacer())
                    .child(
                        label(
                            format!(
                                "{} commit{}  ·  {} file{}",
                                summary.count,
                                if summary.count == 1 { "" } else { "s" },
                                summary.total_files,
                                if summary.total_files == 1 { "" } else { "s" }
                            ),
                            12.,
                            18.,
                        )
                        .text_color(p.secondary),
                    ),
            );
        for name in &summary.commits {
            card = card.child(
                label(name.clone(), 12., 17.)
                    .truncate()
                    .text_color(p.secondary),
            );
        }
        let mut paths = col().w_full().gap(px(5.)).flex_shrink_0();
        let offset = if operation == Operation::Pull { 0 } else { 100 };
        for (i, file) in summary.files.iter().enumerate() {
            let selected = state
                .preview
                .as_ref()
                .filter(|(op, j, ..)| *op == operation && *j == i);
            let source = file.clone();
            let line = row()
                .id(("commit-file", offset + i))
                .w_full()
                .rounded(px(5.))
                .px(px(6.))
                .gap(px(8.))
                .h(px(28.))
                .flex_shrink_0()
                .cursor_pointer()
                .hover(move |h| h.bg(p.hover))
                .when(selected.is_some(), |r| r.bg(p.active))
                .child(icon(
                    if selected.is_some() {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    13.,
                ))
                .child(label(file.path.clone(), 13., 17.).truncate().flex_1())
                .child(label(file.kind, 12., 17.).text_color(p.secondary))
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.inspect_synced_file(operation, i, source.clone(), w, cx)
                }));
            paths = paths.child(line);
            if let Some((_, _, preview, scroll)) = selected {
                if preview.lines.is_empty() {
                    paths = paths.child(label("No text changes", 12., 17.).text_color(p.secondary));
                } else {
                    paths = paths.child(diff_view(
                        preview.clone(),
                        scroll.clone(),
                        offset + i,
                        px(202.),
                        p,
                    ));
                }
            }
        }
        #[cfg(feature = "visual-tests")]
        let paths = paths.on_children_prepainted({
            let slots = state.files.clone();
            move |bounds, _, _| *slots.borrow_mut() = bounds.iter().map(|b| b.center()).collect()
        });
        card = card.child(paths);
        if summary.total_files > summary.files.len() || summary.count > summary.commits.len() {
            card = card.child(
                label(
                    "Preview limited. Review the complete history in Git.",
                    12.,
                    17.,
                )
                .text_color(p.secondary)
                .whitespace_normal(),
            );
        }
        card
    }
}
