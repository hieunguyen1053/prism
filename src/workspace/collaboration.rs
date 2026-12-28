//! Project Git. Local operations and remote publication are explicit actions.
mod branches;
mod changes;
mod discussions;
#[cfg(feature = "visual-tests")]
mod exercise;
mod publishing;
mod staging;
mod sync;
use super::*;

pub(super) fn file_status(kind: &str) -> &str {
    match kind {
        "Added" => tr!("version.added"),
        "Deleted" => tr!("history.removed"),
        "Modified" => tr!("changes.modified"),
        "Untracked" => tr!("git.untracked"),
        "Edited" => tr!("activity.edited"),
        "Removed" => tr!("version.removed_file"),
        _ => kind,
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    Changes,
    History,
    Branches,
    Comments,
    Track,
    Sync,
}

pub(super) struct State {
    page: Page,
    pub(super) review_only: bool,
    advanced_page: Page,
    uninitialized: bool,
    staging: staging::Staging,
    publish: Option<publishing::Form>,
    branches: branches::Manager,
    sync: sync::BranchSync,
    changes: changes::Changes,
    discussions: discussions::Discussions,
    pub(super) busy: bool,
    error: String,
    status: String,
}

impl State {
    pub(super) fn can_restart(&self, cx: &App) -> bool {
        !self.busy
            && self.staging.message.read(cx).value().trim().is_empty()
            && self.discussions.field.read(cx).value().trim().is_empty()
    }

    pub(super) fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        Self {
            page: Page::Changes,
            review_only: false,
            advanced_page: Page::Changes,
            uninitialized: false,
            staging: staging::Staging::new(w, cx),
            publish: None,
            branches: branches::Manager::new(w, cx),
            sync: Default::default(),
            changes: changes::Changes::new(w, cx),
            discussions: discussions::Discussions::new(w, cx),
            busy: false,
            error: String::new(),
            status: String::new(),
        }
    }
    fn working(&mut self, description: &str) {
        self.busy = true;
        self.error.clear();
        self.status = description.into();
    }
    fn finish(&mut self, result: Result<&str>) {
        self.busy = false;
        self.error.clear();
        self.status.clear();
        match result {
            Ok(note) => self.status = note.into(),
            Err(e) => self.error = e.to_string(),
        }
    }
}
impl Workspace {
    pub(super) fn reset_github_form(&mut self) {
        self.collaboration.publish = None;
        self.collaboration.sync.confirm = None;
        self.collaboration.branches.confirm = None;
        self.collaboration.discussions.confirm = false;
    }

    pub(super) fn refresh_tags(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.reload_history(cx);
        if self.panel == Panel::Version && self.collaboration.page == Page::Branches {
            self.branch_work(branches::Action::Refresh, w, cx)
        }
    }
    pub(super) fn open_advanced(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.collaboration.busy {
            return;
        }
        self.collaboration.review_only = false;
        self.collaboration.page = self.collaboration.advanced_page;
        self.open_collaboration(false, w, cx);
    }

    pub(super) fn open_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.collaboration.busy {
            return;
        }
        self.collaboration.review_only = true;
        if !matches!(self.collaboration.page, Page::Comments | Page::Track) {
            self.collaboration.page = Page::Comments;
        }
        self.open_collaboration(false, w, cx);
    }

    pub(super) fn open_git_changes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.collaboration.busy {
            self.collaboration.review_only = false;
            self.collaboration.page = Page::Changes;
        }
        self.open_collaboration(false, w, cx);
    }
    pub(super) fn open_collaboration(
        &mut self,
        start: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_selection(w, cx);
        self.menu = None;
        if self.chat.mode == ChatMode::Maximum {
            self.chat.mode = ChatMode::Minimal;
        }
        self.show_panel(Panel::Version, cx);
        if start && !self.collaboration.busy {
            self.collaboration.review_only = true;
            self.collaboration.page = Page::Comments;
        }
        if start && !self.collaboration.busy && self.root.join(".git").exists() {
            self.collaboration.uninitialized = false;
            self.collaboration.page = Page::Comments;
            self.refresh_discussions(true, w, cx);
        } else {
            self.switch_git(self.collaboration.page, w, cx);
        }
    }

    fn switch_git(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        if self.collaboration.busy {
            return;
        }
        self.tools.compare = None;
        if !matches!(page, Page::Comments | Page::Track) {
            self.collaboration.review_only = false;
        }
        if !self.collaboration.review_only {
            self.collaboration.advanced_page = page;
        }
        self.collaboration.page = page;
        self.collaboration.branches.confirm = None;
        self.collaboration.uninitialized = !self.root.join(".git").exists();
        if self.collaboration.uninitialized {
            self.collaboration.finish(Ok(""));
            cx.notify();
            return;
        }
        self.collaboration.discussions.confirm = false;
        self.collaboration.sync.confirm = None;
        match page {
            Page::Changes => self.stage_work(staging::Action::Refresh, w, cx),
            Page::History => {
                self.collaboration.finish(Ok(""));
                self.reload_history(cx);
            }
            Page::Branches => self.branch_work(branches::Action::Refresh, w, cx),
            Page::Comments => self.refresh_discussions(false, w, cx),
            Page::Track => self.refresh_changes(None, w, cx),
            Page::Sync => self.sync_work(None, w, cx),
        }
    }

    fn git_navigation(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let pages = [
            (Page::Changes, tr!("git.changes")),
            (Page::History, tr!("git.history")),
            (Page::Branches, tr!("git.branches")),
            (Page::Comments, tr!("comments.title")),
            (Page::Track, tr!("git.track")),
            (Page::Sync, tr!("git.sync")),
        ];
        let pages = if self.collaboration.review_only {
            &pages[3..5]
        } else {
            &pages[..]
        };
        let columns = if self.collaboration.review_only {
            2
        } else if width >= 650. {
            6
        } else if width >= 370. {
            3
        } else {
            2
        };
        let refresh = icon_btn("git-refresh", "refresh-cw", p)
            .tooltip(tr!("git.refresh_label"))
            .on_click(cx.listener(|s, _, w, cx| s.switch_git(s.collaboration.page, w, cx)));
        tools::subtab_bar(pages, columns, refresh, |&(page, name)| {
            tools::subtab(
                ("git-page", page as usize),
                name,
                page == self.collaboration.page,
                width,
                p,
            )
            .on_click(cx.listener(move |s, _, w, cx| s.switch_git(page, w, cx)))
        })
    }

    pub(super) fn collaboration_panel(
        &self,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.collaboration;
        let mut panel = col().flex_1().min_h_0().w_full().text_color(p.text);
        if state.review_only && state.uninitialized {
            return panel.child(
                col()
                    .p(px(20.))
                    .gap(px(12.))
                    .child(title(tr!("git.review")))
                    .child(
                        label(tr!("git.review_note"), 13., 19.)
                            .text_color(p.secondary)
                            .whitespace_normal(),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .gap(px(6.))
                            .child(
                                button("review-github")
                                    .child(tr!("hub.title"))
                                    .bg(p.btn)
                                    .text_color(p.btn_text)
                                    .px(px(14.))
                                    .h(px(32.))
                                    .on_click(cx.listener(|s, _, w, cx| s.open_hub(w, cx))),
                            )
                            .child(
                                button("review-advanced")
                                    .child(tr!("command.git"))
                                    .px(px(12.))
                                    .h(px(32.))
                                    .on_click(cx.listener(|s, _, w, cx| s.open_advanced(w, cx))),
                            ),
                    ),
            );
        }
        if !state.uninitialized {
            panel = panel.child(self.git_navigation(width, p, cx));
        }
        if !state.error.is_empty() || !state.status.is_empty() {
            let failed = !state.error.is_empty();
            panel = panel.child(
                label(
                    if failed {
                        state.error.clone()
                    } else {
                        state.status.clone()
                    },
                    12.,
                    18.,
                )
                .px(px(14.))
                .pt(px(10.))
                .w_full()
                .flex_shrink_0()
                .whitespace_normal()
                .text_color(if failed { p.danger } else { p.secondary }),
            );
        }
        if state.uninitialized {
            return panel.child(self.init_panel(p, cx));
        }
        panel.child(match state.page {
            Page::Changes => self.staging_panel(p, cx),
            Page::History => self.version_list(p, cx),
            Page::Branches => self.branches_panel(p, cx),
            Page::Comments => self.discussions_panel(p, cx),
            Page::Track => self.changes_panel(p, cx),
            Page::Sync => self.sync_panel(p, cx),
        })
    }
}
