#[cfg(feature = "visual-tests")]
mod exercise;
mod panel;
mod setup;

use super::*;
use crate::{
    mcp::{Client, Offer, Session},
    workspace::assistant::diff_view,
};
use gpui_component::button::{Button, ButtonRounded};

#[derive(Default)]
pub(super) struct Access {
    session: Option<Session>,
    generation: u64,
    starting: bool,
    expanded: bool,
    tools_open: bool,
    client: Option<Client>,
    manual_fields: bool,
    failure: Option<String>,
    preview: Option<ListState>,
    #[cfg(feature = "visual-tests")]
    controls: exercise::Controls,
}

impl Access {
    fn clear_session(&mut self) {
        self.session = None;
        self.starting = false;
        self.expanded = false;
        self.tools_open = false;
        self.preview = None;
    }

    fn control(&self, _id: &'static str, element: impl IntoElement) -> impl IntoElement {
        #[cfg(feature = "visual-tests")]
        let element = self.track(_id, element);
        element
    }
}

impl Workspace {
    fn configure_access(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.tools.access.client = None;
        self.tools.access.failure = None;
        self.modal(Dialog::McpSetup, w, cx);
    }

    fn start_access(&mut self, cx: &mut Context<Self>) {
        let access = &self.tools.access;
        if self.dialog != Some(Dialog::McpSetup)
            || access.client.is_none()
            || access.starting
            || access.session.is_some()
        {
            return;
        }
        let root = self.root.clone();
        let files = self.files.clone();
        let active = self.active_tab().map(|t| t.rel.clone()).unwrap_or_default();
        let access = &mut self.tools.access;
        access.starting = true;
        access.failure = None;
        access.generation = access.generation.wrapping_add(1);
        let generation = access.generation;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let session = cx
                .background_spawn(async move { Session::open(&root, &files, &active) })
                .await;
            let Ok(Some(events)) = this.update(cx, |s, cx| {
                let access = &mut s.tools.access;
                if generation != access.generation {
                    return None;
                }
                access.starting = false;
                cx.notify();
                match session {
                    Ok((session, events)) => {
                        access.session = Some(session);
                        Some(events)
                    }
                    Err(error) => {
                        access.failure = Some(error.to_string());
                        None
                    }
                }
            }) else {
                return;
            };
            while events.recv().await.is_ok() {
                if this
                    .update(cx, |s, cx| {
                        let access = &mut s.tools.access;
                        if generation != access.generation {
                            return false;
                        }
                        let Some(session) = &access.session else {
                            return false;
                        };
                        if !session.active() {
                            access.clear_session();
                            access.failure = Some("Session ended. Enable access again and replace the previous configuration.".into());
                            s.msg("MCP access ended. Enable access to reconnect.", true, cx);
                            return false;
                        }
                        if let Some(offer) = session.offer() && access.preview.is_none() {
                            s.tools.metrics_scroll.scroll_to_bottom();
                            access.preview = Some(ListState::new(
                                offer.preview.lines.len(),
                                ListAlignment::Top,
                                px(128.),
                            ));
                            s.msg("MCP proposal ready for review in Project Info.", false, cx);
                        }
                        cx.notify();
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(in crate::workspace) fn cancel_pending_access(&mut self, cx: &mut Context<Self>) {
        self.tools.access.client = None;
        if self.tools.access.starting {
            self.stop_access(cx);
        }
    }

    fn stop_access(&mut self, cx: &mut Context<Self>) {
        let access = &mut self.tools.access;
        access.generation = access.generation.wrapping_add(1);
        let revoked = access.session.is_some();
        access.clear_session();
        access.failure = None;
        if revoked {
            self.msg("MCP access revoked.", false, cx);
        }
        cx.notify();
    }

    fn decide_access(
        &mut self,
        offer: &Arc<Offer>,
        apply: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let path = offer.preview.path.clone();
        if apply {
            ensure!(
                !self.chat.busy(),
                "Finish the active chat before applying a proposal."
            );
            ensure!(
                !self
                    .tabs
                    .iter()
                    .any(|t| t.rel == path && (t.dirty || t.merge.is_some())),
                "Save or review pending changes first."
            );
        }
        let session = self
            .tools
            .access
            .session
            .as_ref()
            .context("This MCP session has ended.")?;
        session.decide(offer, apply, &self.root, &mut self.chat.review)?;
        self.tools.access.preview = None;
        if apply {
            if let Some(change) = self.chat.review.for_file(&path) {
                self.record_history(
                    &path,
                    change.before.as_deref(),
                    Some(&change.after),
                    local_history::Source::AiEdit,
                    cx,
                );
            }
            self.save_review(cx);
            self.refresh_project(w, cx);
            self.open_tab(path, w, cx);
            self.chat.mode = ChatMode::Minimal;
            self.prepare_merge(self.p(w), cx);
            self.go_to_change(0, w, cx);
            self.msg(
                "Applied for review. Keep or undo in Proposed Changes.",
                false,
                cx,
            );
        }
        cx.notify();
        Ok(())
    }

    fn mcp_status(&self, p: Palette) -> Div {
        let access = &self.tools.access;
        let (state, color) = match &access.session {
            Some(session) if session.offer().is_some() => ("Pending review", link_color(p)),
            Some(session) if session.connected() => (
                "Connected",
                rgb(if p.dark { 0x48d470 } else { 0x26a34c }).into(),
            ),
            Some(_) => (
                "Waiting for connection",
                rgb(if p.dark { 0xffc04a } else { 0xd58a09 }).into(),
            ),
            None if access.starting => ("Preparing…", link_color(p)),
            None if access.failure.is_some() => ("Connection error", error_color(p)),
            None => ("Off", p.secondary),
        };
        row()
            .gap(px(6.))
            .child(div().size(px(7.)).rounded_full().bg(color))
            .child(label(state, 13., 18.).text_color(p.secondary))
    }

    fn mcp_files(&self, session: &Session, p: Palette, cx: &mut Context<Self>) -> Div {
        let expanded = self.tools.access.expanded;
        let mut view = col().flex_shrink_0().child(
            self.tools.access.control(
                "files",
                disclosure(
                    "mcp-files",
                    "Shared Files",
                    session.sources().count(),
                    expanded,
                    p,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.tools.access.expanded ^= true;
                    cx.notify()
                })),
            ),
        );
        if expanded {
            let mut list = col()
                .id("mcp-sources")
                .max_h(px(132.))
                .pb(px(8.))
                .overflow_y_scroll();
            for name in session.sources() {
                list = list.child(
                    row()
                        .gap(px(6.))
                        .flex_shrink_0()
                        .h(px(22.))
                        .child(
                            label(name.clone(), 12., 18.)
                                .truncate()
                                .text_ellipsis_start()
                                .flex_1(),
                        )
                        .when(name == session.main(), |r| r.child(hint("Main", p))),
                );
            }
            view = view.child(list);
        }
        view
    }
}

fn link_color(p: Palette) -> Hsla {
    rgb(if p.dark { 0x64aeff } else { 0x0066cc }).into()
}

fn error_color(p: Palette) -> Hsla {
    rgb(if p.dark { 0xfca5a5 } else { 0xb4232b }).into()
}

fn heading(text: &'static str) -> Div {
    label(text, 14., 20.)
        .font_weight(FontWeight::SEMIBOLD)
        .pl(px(12.))
}

fn hint(text: impl Into<SharedString>, p: Palette) -> Div {
    label(text, 12., 17.)
        .whitespace_normal()
        .text_color(p.secondary)
        .flex_shrink_0()
}

fn link(id: &'static str, name: &'static str, url: &'static str, p: Palette) -> impl IntoElement {
    label(name, 12., 18.)
        .id(id)
        .role(Role::Link)
        .aria_label(name)
        .focusable()
        .tab_stop(true)
        .focus_visible(|v| v.underline())
        .cursor_pointer()
        .text_color(link_color(p))
        .hover(|v| v.underline())
        .on_click(move |_, _, cx| cx.open_url(url))
}

fn group(p: Palette) -> Div {
    col()
        .w_full()
        .px(px(12.))
        .flex_shrink_0()
        .rounded(px(10.))
        .bg(if p.dark { p.hover } else { p.active })
}

fn divider(p: Palette) -> Div {
    div().w_full().h(px(1.)).flex_shrink_0().bg(p.border)
}

fn setting(name: &'static str) -> Div {
    row()
        .min_h(px(38.))
        .flex_shrink_0()
        .gap(px(8.))
        .child(label(name, 13., 18.).flex_shrink_0())
        .child(spacer())
}

fn disclosure(
    id: &'static str,
    name: &'static str,
    count: usize,
    expanded: bool,
    p: Palette,
) -> Stateful<Div> {
    setting(name)
        .id(id)
        .role(Role::DisclosureTriangle)
        .aria_label(format!("{name}, {count}"))
        .aria_expanded(expanded)
        .focusable()
        .tab_stop(true)
        .focus_visible(|v| v.bg(p.hover))
        .cursor_pointer()
        .text_color(p.text)
        .hover(|v| v.text_color(link_color(p)))
        .child(label(count.to_string(), 13., 18.).text_color(p.secondary))
        .child(
            icon(
                if expanded {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                14.,
            )
            .text_color(p.secondary),
        )
}

fn action(id: impl Into<ElementId>, name: &'static str, p: Palette) -> Button {
    button(id)
        .accessibility_label(name)
        .h(px(26.))
        .px(px(12.))
        .rounded(ButtonRounded::Size(px(6.)))
        .bg(if p.dark { p.border_heavy } else { p.border })
        .font_weight(FontWeight::NORMAL)
        .text_color(p.text)
        .child(label(name, 13., 18.))
}
