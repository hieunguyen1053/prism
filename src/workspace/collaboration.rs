//! Project Git is opt-in and separate from the Versions panel.
mod discussions;
#[cfg(feature = "visual-tests")]
mod exercise;
use super::*;

pub(super) struct State {
    discussions: discussions::Discussions,
    busy: bool,
    error: String,
    status: String,
}

impl State {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        Self {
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
        self.refresh_discussions(start, w, cx);
    }

    pub(super) fn collaboration_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let project = self.root.file_name().unwrap_or_default().to_string_lossy();
        let state = &self.collaboration;
        let mut panel = col()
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
                            .on_click(
                                cx.listener(|s, _, w, cx| s.refresh_discussions(false, w, cx)),
                            ),
                    )
                    .child(
                        icon_btn("close-git", "x", p)
                            .tooltip("Return to PDF")
                            .on_click(cx.listener(|s, _, _, cx| s.show_panel(Panel::Pdf, cx))),
                    ),
            );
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
        panel.child(self.discussions_panel(p, cx))
    }
}
