use super::*;
use crate::vcs::comments::{self, Anchor, Board, Change, Remote, Thread};
use std::collections::HashMap;

enum Draft {
    New(Anchor),
    Reply(String),
}
pub(super) struct Discussions {
    pub(super) board: Option<Board>,
    positions: HashMap<String, usize>,
    pub(super) field: Entity<InputState>,
    draft: Option<Draft>,
    pub(super) confirm: bool,
    #[cfg(feature = "visual-tests")]
    pub(super) controls: std::rc::Rc<std::cell::RefCell<Vec<Point<Pixels>>>>,
    page: usize,
}

impl Discussions {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let field = input("input.comment", w, cx);
        cx.subscribe_in(&field, w, |s, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && s.panel == Panel::Version
                && s.collaboration.page == Page::Comments
            {
                s.post_comment(w, cx);
            }
        })
        .detach();
        Self {
            board: None,
            positions: HashMap::new(),
            field,
            draft: None,
            confirm: false,
            #[cfg(feature = "visual-tests")]
            controls: Default::default(),
            page: 0,
        }
    }
}

enum Work {
    Refresh(bool),
    Import(git2::Oid),
    Post(Option<String>, Change),
    Fetch(Remote),
    Publish(Remote, git2::Oid),
}

fn location(anchor: &Anchor, source: &str) -> Option<usize> {
    let range = anchor.locate(source)?;
    Some(
        1 + source[..range.start]
            .bytes()
            .filter(|&b| b == b'\n')
            .count(),
    )
}

fn positions(
    root: &Path,
    board: &Board,
    mut sources: HashMap<String, String>,
) -> HashMap<String, usize> {
    let mut result = HashMap::new();
    let mut budget = 32 * 1024 * 1024u64;
    for thread in &board.threads {
        let a = &thread.anchor;
        let source = sources.entry(a.path.clone()).or_insert_with(|| {
            if let Ok(path) = project::project_path(root, &a.path)
                && path.is_file()
                && let Ok(meta) = path.metadata()
                && meta.len() <= budget.min(4 * 1024 * 1024)
                && let Ok(source) = project::read(root, &a.path)
            {
                budget -= meta.len();
                source.replace("\r\n", "\n")
            } else {
                String::new()
            }
        });
        if let Some(line) = location(a, source) {
            result.insert(thread.id.clone(), line);
        }
    }
    result
}

impl Workspace {
    pub(super) fn refresh_discussions(
        &mut self,
        start: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.discussion_work(Work::Refresh(start), w, cx);
    }

    fn discussion_work(&mut self, job: Work, w: &mut Window, cx: &mut Context<Self>) {
        if self.collaboration.busy {
            return;
        }
        let opening = matches!(job, Work::Refresh(true));
        let posting = matches!(job, Work::Post(_, Change::Start(..) | Change::Reply(_)));
        let updating = matches!(job, Work::Post(..));
        let expected = self
            .collaboration
            .discussions
            .board
            .as_ref()
            .and_then(|b| b.tip);
        self.collaboration.discussions.confirm = false;
        self.collaboration.working(match job {
            Work::Refresh(_) => tr!("comments.loading"),
            Work::Import(_) => tr!("comments.importing"),
            Work::Post(..) => tr!("comments.saving"),
            Work::Fetch(_) => tr!("comments.fetching"),
            Work::Publish(..) => tr!("comments.publishing"),
        });
        let root = self.root.clone();
        let sources = self
            .tabs
            .iter()
            .filter(|t| t.kind.is_text() && !t.large)
            .map(|t| (crate::vcs::relative(&t.rel), t.syntax.text.clone()))
            .collect();
        cx.notify();
        let account = self.settings.github_user.clone();
        cx.spawn_in(w, async move |this, cx| {
            let task = cx
                .background_spawn(async move {
                    let message = match job {
                        Work::Refresh(_) => "",
                        Work::Import(previous) => {
                            comments::import_previous(&root, expected, previous)?;
                            tr!("comments.imported")
                        }
                        Work::Post(id, change) => {
                            comments::record(&root, expected, id.as_deref(), change)?;
                            tr!("comments.saved")
                        }
                        Work::Fetch(remote) => {
                            comments::fetch(&root, &remote, account.as_ref())?;
                            tr!("comments.fetched")
                        }
                        Work::Publish(remote, tip) => {
                            comments::publish(&root, &remote, tip, account.as_ref())?;
                            tr!("comments.published")
                        }
                    };
                    let board = comments::load(&root)?;
                    let positions = positions(&root, &board, sources);
                    Ok::<_, anyhow::Error>((board, positions, message))
                })
                .await;
            let _ = this.update_in(cx, |s, w, cx| {
                match task {
                    Ok((board, positions, message)) => {
                        let state = &mut s.collaboration.discussions;
                        state.board = Some(board);
                        state.positions = positions;
                        if posting {
                            state.draft = None;
                            set_input(&state.field, "", w, cx);
                        }
                        if updating {
                            state.page = 0;
                        }
                        s.collaboration.finish(Ok(message));
                        if opening
                            && s.panel == Panel::Version
                            && s.collaboration.page == Page::Comments
                        {
                            s.new_discussion(w, cx)
                        }
                    }
                    Err(e) => s.collaboration.finish(Err(e)),
                }
                cx.notify()
            });
        })
        .detach();
    }

    fn anchor(&self, cx: &App) -> Result<Anchor> {
        let revision = &self
            .collaboration
            .discussions
            .board
            .as_ref()
            .context(tr!("comments.open_project"))?
            .revision;
        let tab = self
            .active_tab()
            .filter(|t| t.merge.is_none() && !t.large)
            .context(tr!("comments.select_source"))?;
        let range = tab
            .editor
            .as_ref()
            .context(tr!("comments.select_text"))?
            .read(cx)
            .selected_range();
        Anchor::new(revision, &tab.rel, &tab.syntax.text, range)
    }

    pub(super) fn new_discussion(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.anchor(cx) {
            Ok(anchor) => self.discussion_draft(Draft::New(anchor), w, cx),
            Err(e) => self.msg(e.to_string(), true, cx),
        }
    }
    fn discussion_draft(&mut self, draft: Draft, w: &mut Window, cx: &mut Context<Self>) {
        if self.collaboration.busy {
            return;
        }
        let state = &mut self.collaboration.discussions;
        if state.draft.is_some() && !value(&state.field, cx).is_empty() {
            self.msg(tr!("comments.pending"), true, cx);
            return;
        }
        state.draft = Some(draft);
        state.confirm = false;
        self.dismiss_selection(w, cx);
        cx.defer_in(w, |s, w, cx| {
            focus_input(&s.collaboration.discussions.field, w, cx)
        });
        cx.notify();
    }
    fn post_comment(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let state = &self.collaboration.discussions;
        let body = value(&state.field, cx).trim().to_string();
        if body.is_empty() {
            return;
        }
        let job = match &state.draft {
            Some(Draft::New(a)) => Work::Post(None, Change::Start(a.clone(), body)),
            Some(Draft::Reply(id)) => Work::Post(Some(id.clone()), Change::Reply(body)),
            None => return,
        };
        self.discussion_work(job, w, cx)
    }

    pub(super) fn visit_discussion(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let thread = self
            .collaboration
            .discussions
            .board
            .as_ref()
            .and_then(|b| b.threads.iter().find(|t| t.id == id))
            .context(tr!("comments.refresh"))?;
        let anchor = thread.anchor.clone();
        let rel = self
            .files
            .iter()
            .find(|f| crate::vcs::relative(&f.rel) == anchor.path && f.kind.is_text())
            .context(tr!("comments.missing"))?
            .rel
            .clone();
        self.open_tab(rel.clone(), w, cx);
        let tab = self
            .active_tab()
            .filter(|t| t.rel == rel)
            .context(tr!("comments.unavailable"))?;
        let range = anchor
            .locate(&tab.syntax.text)
            .context(tr!("comments.reselect"))?;
        let line = latex::line_col(&tab.syntax.text, range.start).0;
        self.jump(&rel, line, w, cx);
        if let Some(editor) = self.active_editor() {
            editor.update(cx, |ed, cx| {
                ed.set_selected_range(range, cx);
                ed.focus(w, cx);
            });
        }
        self.collaboration
            .discussions
            .positions
            .insert(id.to_string(), line);
        cx.notify();
        Ok(())
    }

    pub(super) fn reply_discussion(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        self.discussion_draft(Draft::Reply(id), w, cx)
    }
    pub(super) fn resolve_discussion(
        &mut self,
        id: String,
        resolved: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.discussion_work(Work::Post(Some(id), Change::Resolve(resolved)), w, cx)
    }
    pub(super) fn reattach_discussion(
        &mut self,
        id: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.anchor(cx) {
            Ok(anchor) => {
                self.discussion_work(Work::Post(Some(id), Change::Reattach(anchor)), w, cx)
            }
            Err(e) => self.msg(e.to_string(), true, cx),
        }
    }
}

const PAGE: usize = 16;
impl Workspace {
    pub(super) fn discussions_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.collaboration.discussions;
        let mut panel = col().flex_1().min_h_0().w_full();
        let Some(board) = &state.board else {
            return panel;
        };
        let button_small = |id: &'static str, text: &'static str| {
            button(id)
                .h(px(28.))
                .px(px(10.))
                .bg(p.hover)
                .child(label(text, 12., 17.))
        };
        let open = board.threads.iter().filter(|t| !t.resolved).count();
        let header = row()
            .flex_wrap()
            .gap(px(8.))
            .w_full()
            .child(title(tr!("comments.title")))
            .child(label(tr!("comments.open_count", open = open), 12., 17.).text_color(p.secondary))
            .child(spacer())
            .child(
                button_small("new-discussion", tr!("comments.new"))
                    .on_click(cx.listener(|s, _, w, cx| s.new_discussion(w, cx))),
            );
        let mut list = col()
            .id("git-discussions")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .p(px(14.))
            .gap(px(12.))
            .child(header);
        if let Some(previous) = board.previous {
            list = list.child(
                col()
                    .gap(px(6.))
                    .flex_shrink_0()
                    .child(
                        label(tr!("comments.earlier"), 12., 18.)
                            .whitespace_normal()
                            .text_color(p.secondary),
                    )
                    .child(row().child(
                        button_small("import-comments", tr!("comments.import")).on_click(
                            cx.listener(move |s, _, w, cx| {
                                s.discussion_work(Work::Import(previous), w, cx)
                            }),
                        ),
                    )),
            );
        }
        if board.threads.is_empty() {
            list = list.child(
                label(tr!("comments.empty"), 13., 19.)
                    .text_color(p.secondary)
                    .whitespace_normal(),
            );
        }
        let page = state.page.min(board.threads.len().saturating_sub(1) / PAGE);
        for (i, thread) in board
            .threads
            .iter()
            .enumerate()
            .skip(page * PAGE)
            .take(PAGE)
        {
            list = list.child(self.thread_card(i, thread, p, cx));
        }
        if board.threads.len() > PAGE {
            let count = board.threads.len().div_ceil(PAGE);
            let mut footer = row()
                .gap(px(8.))
                .child(label(format!("{} / {count}", page + 1), 12., 18.))
                .child(spacer());
            for (id, text, dest) in [
                ("threads-prev", tr!("common.previous"), page.checked_sub(1)),
                (
                    "threads-next",
                    tr!("common.next"),
                    (page + 1 < count).then_some(page + 1),
                ),
            ] {
                if let Some(to) = dest {
                    footer = footer.child(button_small(id, text).on_click(cx.listener(
                        move |s, _, _, cx| {
                            s.collaboration.discussions.page = to;
                            cx.notify()
                        },
                    )));
                }
            }
            list = list.child(footer);
        }
        panel = panel.child(list);
        let mut bottom = col()
            .w_full()
            .flex_shrink_0()
            .p(px(14.))
            .gap(px(8.))
            .border_t_1()
            .border_color(p.border);
        if let Some(draft) = &state.draft {
            let preview = match draft {
                Draft::New(a) => format!("{} · {}", a.path, a.quote),
                Draft::Reply(id) => board
                    .threads
                    .iter()
                    .find(|t| &t.id == id)
                    .map(|t| tr!("comments.reply_to", name = t.anchor.quote))
                    .unwrap_or_default(),
            };
            bottom = bottom
                .child(label(preview, 12., 17.).truncate().text_color(p.secondary))
                .child(Input::new(&state.field).text_size(px(14.)))
                .child(
                    row()
                        .gap(px(8.))
                        .child(
                            label(tr!("comments.author", name = board.author), 12., 16.)
                                .text_color(p.muted)
                                .flex_1()
                                .truncate(),
                        )
                        .child(
                            button_small("cancel-comment", tr!("common.cancel")).on_click(
                                cx.listener(|s, _, w, cx| {
                                    if !s.collaboration.busy {
                                        s.collaboration.discussions.draft = None;
                                        set_input(&s.collaboration.discussions.field, "", w, cx);
                                        cx.notify();
                                    }
                                }),
                            ),
                        )
                        .child(
                            button_small("post-comment", tr!("comments.post"))
                                .on_click(cx.listener(|s, _, w, cx| s.post_comment(w, cx))),
                        ),
                );
        } else if let Some(remote) = &board.remote {
            if state.confirm
                && let Some(tip) = board.tip
            {
                let destination = remote.clone();
                bottom = bottom
                    .child(
                        label(
                            tr!("comments.confirm", remote = remote.destination(true)),
                            13.,
                            19.,
                        )
                        .whitespace_normal(),
                    )
                    .child(
                        row()
                            .gap(px(8.))
                            .child(
                                button_small("cancel-discussions-push", tr!("common.cancel"))
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.collaboration.discussions.confirm = false;
                                        cx.notify()
                                    })),
                            )
                            .child(
                                button_small("publish-discussions", tr!("comments.publish_all"))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.discussion_work(
                                            Work::Publish(destination.clone(), tip),
                                            w,
                                            cx,
                                        )
                                    })),
                            ),
                    );
            } else {
                let from = remote.clone();
                bottom = bottom
                    .child(
                        label(format!("{} · Git Notes", remote.name), 12., 17.)
                            .text_color(p.secondary)
                            .truncate(),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .gap(px(8.))
                            .child(
                                button_small("fetch-comments", tr!("comments.fetch"))
                                    .tooltip(remote.destination(false))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.discussion_work(Work::Fetch(from.clone()), w, cx)
                                    })),
                            )
                            .when(board.tip.is_some(), |r| {
                                r.child(
                                    button_small("publish-comments", tr!("comments.publish"))
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            if !s.collaboration.busy {
                                                s.collaboration.discussions.confirm = true;
                                                cx.notify()
                                            }
                                        })),
                                )
                            }),
                    );
            }
        } else {
            bottom = bottom.child(
                label(tr!("comments.configure"), 12., 18.)
                    .text_color(p.secondary)
                    .whitespace_normal(),
            );
        }
        panel.child(bottom)
    }

    fn thread_card(&self, i: usize, thread: &Thread, p: Palette, cx: &mut Context<Self>) -> Div {
        let a = &thread.anchor;
        let line = self.collaboration.discussions.positions.get(&thread.id);
        let place = match line {
            Some(n) => tr!("comments.line", file = a.path, n = n),
            None => tr!("comments.reattach_title", file = a.path),
        };
        let id = thread.id.clone();
        let mut card = col()
            .w_full()
            .flex_shrink_0()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(12.))
            .bg(p.code)
            .border_1()
            .border_color(p.border)
            .child(
                row()
                    .w_full()
                    .gap(px(6.))
                    .child(icon(
                        if thread.resolved {
                            "circle-check"
                        } else {
                            "message-square"
                        },
                        15.,
                    ))
                    .child(
                        label(place, 12., 17.)
                            .text_color(p.secondary)
                            .flex_1()
                            .truncate(),
                    )
                    .child(
                        label(
                            if thread.resolved {
                                tr!("comments.resolved")
                            } else {
                                tr!("comments.open")
                            },
                            12.,
                            17.,
                        )
                        .text_color(p.muted),
                    ),
            )
            .child(
                col()
                    .id(("discussion-quote", i))
                    .cursor_pointer()
                    .rounded(px(6.))
                    .p(px(8.))
                    .bg(p.hover)
                    .child(
                        label(a.quote.clone(), 13., 18.)
                            .whitespace_normal()
                            .line_clamp(3),
                    )
                    .child(
                        label(
                            tr!("comments.original", file = &a.revision[..8], line = a.line),
                            11.,
                            16.,
                        )
                        .text_color(p.muted),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Err(e) = s.visit_discussion(&id, w, cx) {
                            s.collaboration.discussions.positions.remove(&id);
                            s.error(e, cx)
                        }
                    })),
            );
        let mut notes = col()
            .id(("thread-posts", i))
            .w_full()
            .max_h(px(280.))
            .overflow_y_scroll()
            .gap(px(8.));
        for note in &thread.notes {
            let when = chrono::DateTime::from_timestamp(note.at, 0)
                .map(|time| crate::i18n::timestamp(time.with_timezone(&chrono::Local), false))
                .unwrap_or_default();
            notes = notes.child(
                col()
                    .gap(px(2.))
                    .flex_shrink_0()
                    .child(
                        label(format!("{} · {when}", note.author), 12., 17.)
                            .truncate()
                            .text_color(p.secondary),
                    )
                    .child(label(note.body.clone(), 14., 20.).whitespace_normal()),
            );
        }
        card = card.child(notes);
        let mut actions = row().flex_wrap().gap(px(6.));
        for (idx, name) in [
            tr!("comments.reply"),
            if thread.resolved {
                tr!("comments.reopen")
            } else {
                tr!("comments.resolve")
            },
            tr!("comments.reattach"),
        ]
        .into_iter()
        .enumerate()
        {
            let id = thread.id.clone();
            let resolved = thread.resolved;
            actions = actions.child(
                button(("thread-action", i * 3 + idx))
                    .px(px(8.))
                    .h(px(26.))
                    .bg(p.hover)
                    .child(label(name, 12., 16.))
                    .on_click(cx.listener(move |s, _, w, cx| match idx {
                        0 => s.reply_discussion(id.clone(), w, cx),
                        1 => s.resolve_discussion(id.clone(), !resolved, w, cx),
                        _ => s.reattach_discussion(id.clone(), w, cx),
                    })),
            );
        }
        #[cfg(feature = "visual-tests")]
        let actions = actions.on_children_prepainted({
            let controls = self.collaboration.discussions.controls.clone();
            move |bounds, _, _| {
                if i == 0 {
                    *controls.borrow_mut() = bounds.iter().map(|b| b.center()).collect()
                }
            }
        });
        card.child(actions)
    }
}
