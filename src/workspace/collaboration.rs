//! Project Git is opt-in and separate from the Versions panel.
mod changes;
mod discussions;
#[cfg(feature = "visual-tests")]
mod exercise;
mod sync;
use super::*;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    Comments,
    Changes,
    Sync,
}

pub(super) struct State {
    page: Page,
    sync: sync::BranchSync,
    changes: changes::Changes,
    discussions: discussions::Discussions,
    busy: bool,
    error: String,
    status: String,
}

impl State {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        Self {
            page: Page::Comments,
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
        self.show_panel(Panel::Git, cx);
        if start && !self.collaboration.busy {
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
        self.collaboration.page = page;
        self.collaboration.discussions.confirm = false;
        self.collaboration.sync.confirm = None;
        match page {
            Page::Comments => self.refresh_discussions(false, w, cx),
            Page::Changes => self.refresh_changes(None, w, cx),
            Page::Sync => self.sync_work(None, w, cx),
        }
    }

    pub(super) fn collaboration_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let project = self.root.file_name().unwrap_or_default().to_string_lossy();
        let state = &self.collaboration;
        let mut panel =
            col()
                .size_full()
                .bg(p.right_panel)
                .text_color(p.text)
                .child(
                    row()
                        .w_full()
                        .h(px(48.))
                        .flex_shrink_0()
                        .px(px(14.))
                        .gap(px(8.))
                        .border_b_1()
                        .border_color(p.border)
                        .child(icon("git-branch", 16.))
                        .child(title("Git"))
                        .child(
                            label(project.to_string(), 13., 18.)
                                .truncate()
                                .text_color(p.secondary)
                                .flex_1(),
                        )
                        .child(
                            icon_btn("git-refresh", "refresh-cw", p)
                                .tooltip("Refresh project Git")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.switch_git(s.collaboration.page, w, cx)
                                })),
                        )
                        .child(
                            icon_btn("close-git", "x", p)
                                .tooltip("Return to PDF")
                                .on_click(cx.listener(|s, _, _, cx| s.show_panel(Panel::Pdf, cx))),
                        ),
                );
        let mut tabs = row().px(px(14.)).pt(px(10.)).gap(px(6.)).flex_shrink_0();
        for (i, (page, name)) in [
            (Page::Comments, "Comments"),
            (Page::Changes, "Track changes"),
            (Page::Sync, "Sync"),
        ]
        .into_iter()
        .enumerate()
        {
            tabs = tabs.child(
                button(("git-page", i))
                    .h(px(30.))
                    .px(px(10.))
                    .when(page == state.page, |b| b.bg(p.active))
                    .child(label(name, 13., 18.))
                    .on_click(cx.listener(move |s, _, w, cx| s.switch_git(page, w, cx))),
            );
        }
        panel = panel.child(tabs);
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
        panel.child(match state.page {
            Page::Comments => self.discussions_panel(p, cx),
            Page::Changes => self.changes_panel(p, cx),
            Page::Sync => self.sync_panel(p, cx),
        })
    }
}
