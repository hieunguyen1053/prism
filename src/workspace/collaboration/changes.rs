use super::*;
use crate::{
    review::EditPreview,
    vcs::{
        self,
        changes::{self, Decisions, Review},
    },
    workspace::assistant::diff_view,
};

pub(super) struct Changes {
    pub(super) field: Entity<InputState>,
    pub(super) review: Option<Review>,
    decisions: Decisions,
    pub(super) current: usize,
    pub(super) recent: bool,
    #[cfg(feature = "visual-tests")]
    pub(super) choices: std::rc::Rc<std::cell::RefCell<Vec<Point<Pixels>>>>,
    remove: bool,
    preview: Option<(Arc<EditPreview>, ListState)>,
    #[cfg(feature = "visual-tests")]
    pub(super) controls: std::rc::Rc<std::cell::RefCell<Vec<Point<Pixels>>>>,
}
impl Changes {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let field = input("HEAD, tag or commit…", w, cx);
        cx.subscribe_in(&field, w, |s, _, event: &InputEvent, w, cx| {
            if s.panel == Panel::Version
                && s.collaboration.page == Page::Track
                && matches!(event, InputEvent::PressEnter { .. })
            {
                s.compare_to_field(w, cx);
            }
        })
        .detach();
        Self {
            field,
            review: None,
            decisions: Default::default(),
            current: 0,
            recent: false,
            #[cfg(feature = "visual-tests")]
            choices: Default::default(),
            remove: false,
            preview: None,
            #[cfg(feature = "visual-tests")]
            controls: Default::default(),
        }
    }
}

impl Workspace {
    fn review_key(&self) -> String {
        format!("git-review:{}", self.root.display())
    }
    fn compare_to_field(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let requested = value(&self.collaboration.changes.field, cx);
        self.refresh_changes(Some(requested), w, cx);
    }
    pub(super) fn refresh_changes(
        &mut self,
        requested: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.collaboration.busy {
            return;
        }
        let state: Decisions = self.store.get(&self.review_key());
        let root = self.root.clone();
        let revision = requested.unwrap_or_else(|| state.baseline.clone());
        self.collaboration.changes.remove = false;
        self.collaboration.changes.recent = false;
        self.collaboration.working("Reading saved changes…");
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let review = changes::scan(&root, &revision, &state)?;
                    Ok::<_, anyhow::Error>((review, state))
                })
                .await;
            let _ = this.update_in(cx, |s, w, cx| {
                match result {
                    Ok((review, mut decisions)) => {
                        let same = review.baseline == decisions.baseline;
                        decisions.baseline = review.baseline.clone();
                        let saved = s.store.set(&s.review_key(), &decisions);
                        let state = &mut s.collaboration.changes;
                        set_input(&state.field, review.baseline.clone(), w, cx);
                        state.review = Some(review);
                        state.decisions = decisions;
                        if !same {
                            state.current = 0;
                        }
                        s.collaboration.finish(saved.map(|_| ""));
                        s.show_git_change(s.collaboration.changes.current, false, w, cx);
                    }
                    Err(e) => {
                        s.collaboration.changes.review = None;
                        s.collaboration.changes.preview = None;
                        s.collaboration.finish(Err(e));
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn show_git_change(
        &mut self,
        index: usize,
        navigate: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.collaboration.changes;
        state.remove = false;
        state.preview = None;
        let Some(review) = state.review.as_ref() else {
            return;
        };
        state.current = index.min(review.changes.len().saturating_sub(1));
        let Some(change) = review.changes.get(state.current) else {
            cx.notify();
            return;
        };
        let preview = Arc::new(change.preview());
        let list = ListState::new(preview.lines.len(), ListAlignment::Top, px(128.));
        state.preview = Some((preview, list));
        cx.notify();
        if !navigate || change.deleted_file() || self.panel != Panel::Version {
            return;
        }
        let Some(rel) = self
            .files
            .iter()
            .find(|e| vcs::relative(&e.rel) == change.path())
            .map(|e| e.rel.clone())
        else {
            self.msg("Source moved. Refresh the review.", true, cx);
            return;
        };
        let (line, end) = (change.line, change.end);
        if self
            .tabs
            .iter()
            .any(|t| t.rel == rel && (t.dirty || Some(t.saved.as_str()) != change.working()))
        {
            self.msg(
                "This tab changed. Save it and refresh the review.",
                true,
                cx,
            );
            return;
        }
        self.jump(&rel, line, w, cx);
        if let Some(tab) = self.active_tab().filter(|t| t.rel == rel && !t.dirty)
            && let Some(ed) = tab.editor.clone()
        {
            let range = latex::line_range(&tab.syntax.text, line).start..if end == line {
                latex::line_range(&tab.syntax.text, line).start
            } else {
                latex::line_range(&tab.syntax.text, end - 1).end
            };
            ed.update(cx, |e, cx| e.set_selected_range(range, cx));
        }
    }

    fn decide_git_change(
        &mut self,
        key: &str,
        keep: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            !self.collaboration.busy && !self.chat.busy(),
            "Wait for the current operation to finish."
        );
        let state = &self.collaboration.changes;
        let review = state.review.as_ref().context("Refresh the review.")?;
        let pos = state.current;
        let change = review
            .changes
            .get(pos)
            .filter(|c| c.key == key)
            .context("The selected change moved. Refresh the review.")?;
        let path = change.path().to_owned();
        let tab = self.tabs.iter().position(|t| vcs::relative(&t.rel) == path);
        ensure!(
            tab.is_none_or(|i| !self.tabs[i].dirty)
                && !self
                    .chat
                    .review
                    .files
                    .iter()
                    .any(|f| vcs::relative(&f.path) == path),
            "Save or review pending edits to {path} first, then refresh."
        );
        if keep {
            change.verify(&self.root)?;
            let mut choices = state.decisions.clone();
            choices.accept(change);
            self.store.set(&self.review_key(), &choices)?;
            let state = &mut self.collaboration.changes;
            state.decisions = choices;
            let review = state.review.as_mut().unwrap();
            review.changes.remove(pos);
            review.accepted += 1;
            self.collaboration.finish(Ok(
                "Accepted locally. The source and Git index are unchanged.",
            ));
            self.show_git_change(pos, true, w, cx);
        } else {
            if change.added_file() && !state.remove {
                self.collaboration.changes.remove = true;
                cx.notify();
                return Ok(());
            }
            let removed = change.added_file();
            change.reject(&self.root, state.remove)?;
            if removed && let Some(i) = tab {
                self.remove_tab(i, w, cx);
            }
            self.refresh_project(w, cx);
            self.refresh_changes(None, w, cx);
        }
        Ok(())
    }

    pub(super) fn changes_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.collaboration.changes;
        let action = |id: &'static str, text: &'static str| {
            button(id)
                .h(px(28.))
                .px(px(9.))
                .bg(p.hover)
                .child(label(text, 12., 17.))
        };
        let mut list = col()
            .id("git-review")
            .p(px(14.))
            .gap(px(10.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(title("Compare saved files to"))
            .child(
                row()
                    .gap(px(6.))
                    .w_full()
                    .flex_shrink_0()
                    .child(spacer().child(Input::new(&state.field).text_size(px(13.))))
                    .when(state.review.is_some(), |r| {
                        r.child(
                            action("recent-revisions", "Recent")
                                .tooltip("Choose a recent commit")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.collaboration.changes.recent =
                                        !s.collaboration.changes.recent;
                                    cx.notify()
                                })),
                        )
                    })
                    .child(
                        action("git-compare", "Compare")
                            .on_click(cx.listener(|s, _, w, cx| s.compare_to_field(w, cx))),
                    ),
            );
        let Some(review) = &state.review else {
            return col().flex_1().child(list);
        };
        if state.recent {
            let mut history = col().flex_shrink_0().max_h(px(184.)).gap(px(4.));
            for (i, (id, title)) in review.revisions.iter().enumerate() {
                let target = id.clone();
                history = history.child(
                    row()
                        .id(("choose-rev", i))
                        .cursor_pointer()
                        .rounded(px(6.))
                        .px(px(6.))
                        .h(px(26.))
                        .flex_shrink_0()
                        .hover(move |s| s.bg(p.hover))
                        .child(label(format!("{}  {title}", &id[..8]), 12., 17.).truncate())
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.refresh_changes(Some(target.clone()), w, cx)
                        })),
                );
            }
            #[cfg(feature = "visual-tests")]
            let history = history.on_children_prepainted({
                let slots = state.choices.clone();
                move |bounds, _, _| {
                    *slots.borrow_mut() = bounds.iter().map(|b| b.center()).collect();
                }
            });
            list = list.child(history.id("git-baselines").overflow_y_scroll());
        }
        list = list.child(
            label(
                format!("{} · {}", &review.baseline[..8], review.title),
                12.,
                18.,
            )
            .text_color(p.secondary)
            .truncate(),
        );
        let n = review.changes.len();
        let count = if n == 0 {
            "No undecided changes".into()
        } else {
            format!("{n} undecided")
        };
        list = list.child(label(
            format!("{count} · {} accepted", review.accepted),
            13.,
            18.,
        ));
        if review.skipped > 0 || self.tabs.iter().any(|t| t.dirty) {
            list = list.child(
                label(
                    format!(
                        "{} unavailable or large files skipped. Unsaved buffers are excluded.",
                        review.skipped
                    ),
                    12.,
                    18.,
                )
                .whitespace_normal()
                .text_color(p.secondary),
            );
        }
        let i = state.current;
        if let Some(change) = review.changes.get(i)
            && let Some((preview, scroll)) = &state.preview
        {
            let mut controls = row()
                .gap(px(6.))
                .w_full()
                .child(label(format!("{} / {n}", i + 1), 12., 16.))
                .child(spacer());
            for (id, sym, next) in [
                ("previous-change", "chevron-up", (i + n - 1) % n),
                ("next-change", "chevron-down", (i + 1) % n),
            ] {
                controls = controls.child(
                    icon_btn(id, sym, p)
                        .size(px(26.))
                        .tooltip(if sym == "chevron-up" {
                            "Previous change"
                        } else {
                            "Next change"
                        })
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.show_git_change(next, true, w, cx)),
                        ),
                );
            }
            let kind = if change.added_file() {
                "New file"
            } else if change.deleted_file() {
                "Deleted file"
            } else {
                "Modified"
            };
            let mut card = col()
                .w_full()
                .flex_shrink_0()
                .rounded(px(12.))
                .bg(p.code)
                .border_1()
                .border_color(p.border)
                .gap(px(8.))
                .p(px(12.))
                .child(controls)
                .child(
                    row()
                        .id("git-open-source")
                        .cursor_pointer()
                        .gap(px(6.))
                        .child(icon("file-text", 15.))
                        .child(
                            title(format!("{} · line {}", change.path(), change.line))
                                .truncate()
                                .flex_1(),
                        )
                        .when(!change.deleted_file(), |r| {
                            r.child(icon("arrow-up-right", 14.))
                        })
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.show_git_change(i, true, w, cx)),
                        ),
                )
                .child(
                    label(
                        format!("{kind}  ·  +{}  −{}", preview.additions, preview.deletions),
                        12.,
                        17.,
                    )
                    .text_color(p.secondary),
                )
                .child(diff_view(preview.clone(), scroll.clone(), i, px(245.), p));
            let mut footer = row().w_full().gap(px(8.)).flex_wrap();
            if state.remove {
                let warning = "Rejecting this added file will move it to Trash. Its staged version, if any, will stay in Git.";
                card = card.child(label(warning, 12., 18.).whitespace_normal());
            }
            for (keep, id, text) in [
                (
                    true,
                    "git-accept",
                    if state.remove { "Cancel" } else { "Accept" },
                ),
                (
                    false,
                    "git-reject",
                    if state.remove {
                        "Move to Trash"
                    } else {
                        "Reject"
                    },
                ),
            ] {
                let key = change.key.clone();
                footer =
                    footer.child(action(id, text).on_click(cx.listener(move |s, _, w, cx| {
                        if keep && s.collaboration.changes.remove {
                            s.collaboration.changes.remove = false;
                        } else if let Err(e) = s.decide_git_change(&key, keep, w, cx) {
                            s.collaboration.error = e.to_string();
                        }
                        cx.notify()
                    })));
            }
            #[cfg(feature = "visual-tests")]
            let footer = footer.on_children_prepainted({
                let slots = state.controls.clone();
                move |bounds, _, _| {
                    *slots.borrow_mut() = bounds.iter().map(|b| b.center()).collect()
                }
            });
            list = list.child(card.child(footer));
            let mut files = col()
                .id("git-files")
                .flex_shrink_0()
                .max_h(px(215.))
                .overflow_y_scroll()
                .gap(px(3.));
            let mut at = 0;
            while at < n {
                let start = at;
                let path = review.changes[start].path();
                while at < n && review.changes[at].path() == path {
                    at += 1;
                }
                files = files.child(
                    row()
                        .id(("git-change-file", start))
                        .px(px(8.))
                        .h(px(30.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .flex_shrink_0()
                        .when((start..at).contains(&i), |r| r.bg(p.active))
                        .hover(move |r| r.bg(p.hover))
                        .child(label(path.to_owned(), 13., 18.).truncate().flex_1())
                        .child(label((at - start).to_string(), 12., 18.).text_color(p.secondary))
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.show_git_change(start, true, w, cx)),
                        ),
                );
            }
            list = list.child(files);
        }
        let help = "Accept keeps this version locally. Reject restores the selected change from the baseline. Neither stages nor commits files.";
        list = list.child(
            label(help, 12., 18.)
                .whitespace_normal()
                .text_color(p.secondary),
        );
        col().flex_1().min_h_0().child(list)
    }
}
