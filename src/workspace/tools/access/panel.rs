use super::*;
use crate::workspace::dialog::menu_item;

const DURING_PROJECT: &str = "While Project Is Open";
const TOOLS: [(&str, &str); 4] = [
    ("list_sources", "List saved sources"),
    ("read_source", "Read a saved file"),
    ("compile", "Compile offline"),
    ("propose_edit", "Request an edit for review"),
];

impl Workspace {
    pub(in crate::workspace) fn show_mcp_access(&mut self, cx: &mut Context<Self>) {
        self.show_panel(Panel::Info, cx);
        self.tools.metrics_scroll.scroll_to_bottom();
    }

    pub(in crate::workspace) fn mcp_access_menu(
        &self,
        mut menu: Div,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let access = &self.tools.access;
        for (enable, id, name) in [(false, "mcp-off", "Off"), (true, "mcp-on", DURING_PROJECT)] {
            let selected = enable == access.session.is_some();
            let item = menu_item(id, "", name, p)
                .icon(icon("check", 14.).when(!selected, |v| v.opacity(0.)))
                .role(Role::MenuItemRadio)
                .accessibility_label(name)
                .toggled(selected)
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.menu = None;
                    if enable {
                        if s.tools.access.session.is_none() {
                            s.configure_access(w, cx);
                        }
                    } else if s.tools.access.session.is_some() || s.tools.access.starting {
                        s.stop_access(cx);
                    }
                    cx.notify()
                }));
            menu = menu.child(access.control(id, item));
        }
        menu
    }

    fn access_setting(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let access = &self.tools.access;
        let enabled = access.session.is_some();
        let stacked = enabled && width < 374.;
        let policy = if enabled { DURING_PROJECT } else { "Off" };
        let value = row().gap(px(8.)).child(label(policy, 13., 18.)).child(
            center()
                .size(px(20.))
                .rounded_full()
                .bg(p.border)
                .child(icon("chevrons-up-down", 14.)),
        );
        let selector = col()
            .id("mcp-access")
            .role(Role::ComboBox)
            .aria_label("Allow External Agents")
            .aria_value(policy)
            .aria_expanded(matches!(self.menu, Some((Popup::McpAccess, _))))
            .focusable()
            .tab_stop(true)
            .focus_visible(|v| v.bg(p.hover))
            .cursor_pointer()
            .py(px(9.))
            .gap(px(6.))
            .when(!stacked, |v| v.flex_row().items_center().justify_between())
            .hover(|v| v.text_color(link_color(p)))
            .child(label("Allow External Agents", 13., 18.))
            .child(value.when(stacked, |v| v.justify_end()))
            .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                s.menu(Popup::McpAccess, e.position(), cx);
            }));
        group(p)
            .bg(if p.dark { p.card } else { p.code.opacity(0.82) })
            .child(access.control("access", selector))
            .child(divider(p))
    }

    fn mcp_tools(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let access = &self.tools.access;
        let mut view = col().flex_shrink_0().child(
            access.control(
                "tools",
                disclosure(
                    "mcp-tools",
                    "Available Tools",
                    TOOLS.len(),
                    access.tools_open,
                    p,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.tools.access.tools_open ^= true;
                    cx.notify()
                })),
            ),
        );
        if access.tools_open {
            let mut list = col().gap(px(5.)).pb(px(10.));
            for (name, detail) in TOOLS {
                list = list.child(
                    col()
                        .when(width >= 338., |v| {
                            v.flex_row().items_center().justify_between()
                        })
                        .child(label(name, 12., 18.).font_family(MONO))
                        .child(hint(detail, p)),
                );
            }
            view = view.child(list);
        }
        view
    }

    pub(in crate::workspace::tools) fn access_panel(
        &self,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let access = &self.tools.access;
        let panel = col()
            .w_full()
            .pt(px(8.))
            .gap(px(9.))
            .flex_shrink_0()
            .child(heading("Model Context Protocol"));
        let mut settings = self.access_setting(width, p, cx);
        let Some(session) = &access.session else {
            let mut details = col().py(px(10.)).items_start();
            if self.dialog != Some(Dialog::McpSetup)
                && let Some(reason) = &access.failure
            {
                details = details.child(
                    hint(reason.clone(), p)
                        .text_color(error_color(p))
                        .mb(px(6.)),
                );
            }
            return panel.child(settings.child(
                details.child(hint(
                    "AI assistants can read saved files and compile this project offline. You review each proposed edit.",
                    p,
                ).w_full())
                .child(link(
                    "mcp-learn",
                    "Learn more about MCP…",
                    "https://modelcontextprotocol.io/docs/learn/server-concepts",
                    p,
                )),
            ));
        };

        let connection = if width < 296. {
            col()
                .py(px(8.))
                .gap(px(4.))
                .child(label("Connection", 13., 18.))
                .child(row().justify_end().child(self.mcp_status(p)))
        } else {
            setting("Connection").child(self.mcp_status(p))
        };
        settings = settings
            .child(connection)
            .child(divider(p))
            .child(self.mcp_files(session, p, cx))
            .child(divider(p))
            .child(self.mcp_tools(width, p, cx));
        let mut actions = row().justify_end().gap(px(8.)).flex_wrap();
        if let Some(offer) = session.offer()
            && let Some(state) = &access.preview
        {
            settings = settings
                .child(divider(p))
                .child(
                    label(format!("Proposed Edit · {}", offer.preview.path), 13., 18.)
                        .truncate()
                        .my(px(10.)),
                )
                .child(diff_view(
                    offer.preview.clone(),
                    state.clone(),
                    0,
                    px(166.),
                    p,
                ))
                .pb(px(12.));
            for (apply, id, name) in [
                (false, "mcp-deny", "Decline"),
                (true, "mcp-apply", "Apply for Review"),
            ] {
                let proposal = offer.clone();
                actions = actions.child(access.control(
                    id,
                    action(id, name, p).on_click(cx.listener(move |s, _, w, cx| {
                        if let Err(e) = s.decide_access(&proposal, apply, w, cx) {
                            s.error(e, cx)
                        }
                    })),
                ));
            }
        } else {
            actions = actions.child(
                access.control(
                    "configure",
                    action("mcp-configure", "Configure Client…", p)
                        .on_click(cx.listener(|s, _, w, cx| s.configure_access(w, cx))),
                ),
            );
        }
        panel.child(settings).child(actions)
    }
}
