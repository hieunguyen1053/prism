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
    pub(super) fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        Self {
            page: Page::Changes,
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
    pub(super) fn open_commit_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.collaboration.busy {
            self.collaboration.page = Page::History;
        }
        self.open_collaboration(false, w, cx);
    }
    pub(super) fn open_git_changes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.collaboration.busy {
            self.collaboration.page = Page::Changes;
        }
        self.open_collaboration(false, w, cx);
    }
    pub(super) fn open_git_sync(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.collaboration.busy {
            self.collaboration.page = Page::Sync;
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
        let columns = if width >= 650. {
            6
        } else if width >= 370. {
            3
        } else {
            2
        };
        let mut tabs = col().flex_1().gap(px(4.));
        for group in pages.chunks(columns) {
            let mut line = row().gap(px(4.)).w_full();
            for &(page, name) in group {
                let selected = page == self.collaboration.page;
                line = line.child(
                    button(("git-page", page as usize))
                        .h(px(30.))
                        .min_w_0()
                        .flex_1()
                        .px(px(3.))
                        .text_color(if selected { p.text } else { p.secondary })
                        .when(selected, |b| b.bg(p.card))
                        .child(label(name, if width < 320. { 12. } else { 13. }, 18.).truncate())
                        .on_click(cx.listener(move |s, _, w, cx| s.switch_git(page, w, cx))),
                );
            }
            tabs = tabs.child(line);
        }
        row()
            .w_full()
            .flex_shrink_0()
            .pt(px(10.))
            .px(px(10.))
            .gap(px(6.))
            .child(tabs)
            .child(
                icon_btn("git-refresh", "refresh-cw", p)
                    .size(px(28.))
                    .tooltip(tr!("git.refresh_label"))
                    .on_click(cx.listener(|s, _, w, cx| s.switch_git(s.collaboration.page, w, cx))),
            )
    }

    pub(super) fn collaboration_panel(
        &self,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.collaboration;
        let mut panel = col().flex_1().min_h_0().w_full().text_color(p.text);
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
                .text_color(if failed {
                    rgb(if p.dark { 0xfca5a5 } else { 0xb4232b }).into()
                } else {
                    p.secondary
                }),
            );
        }
        if state.uninitialized {
            return panel.child(self.init_panel(p, cx));
        }
        panel.child(match state.page {
            Page::Changes => self.staging_panel(p, cx),
            Page::History => self.version_list(p, None, cx),
            Page::Branches => self.branches_panel(p, cx),
            Page::Comments => self.discussions_panel(p, cx),
            Page::Track => self.changes_panel(p, cx),
            Page::Sync => self.sync_panel(p, cx),
        })
    }
}
