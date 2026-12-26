use super::*;
use crate::mcp::ManualField;

impl Workspace {
    fn copy_mcp_config(&mut self, field: Option<ManualField>, cx: &mut Context<Self>) {
        let access = &self.tools.access;
        let (Some(session), Some(client)) = (&access.session, access.client) else {
            return;
        };
        // Only a copy action can request the unmasked configuration.
        let result = match field {
            Some(field) => session.copy_field(field),
            None => session.config(client),
        };
        match result {
            Ok(value) => {
                cx.write_to_clipboard(ClipboardItem::new_string(value));
                self.msg(
                    if field.is_some() {
                        "MCP field copied."
                    } else {
                        "Private MCP configuration copied."
                    },
                    false,
                    cx,
                );
            }
            Err(e) => self.error(e, cx),
        }
    }

    fn manual_fields(&self, p: Palette, cx: &mut Context<Self>) -> Result<Div> {
        let mut fields = group(p);
        for (i, (field, key)) in ManualField::ALL.into_iter().enumerate() {
            if i > 0 {
                fields = fields.child(divider(p));
            }
            fields = fields.child(
                row()
                    .gap(px(8.))
                    .py(px(8.))
                    .child(
                        col().flex_1().child(hint(key, p)).child(
                            label(field.preview()?, 12., 18.)
                                .font_family(MONO)
                                .truncate()
                                .text_ellipsis_start(),
                        ),
                    )
                    .child(
                        icon_btn(("mcp-copy-field", i), "copy", p)
                            .size(px(26.))
                            .accessibility_label(format!("Copy {key}"))
                            .tooltip(format!("Copy {key}"))
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.copy_mcp_config(Some(field), cx)),
                            ),
                    ),
            );
        }
        Ok(fields)
    }

    fn mcp_preview(
        &self,
        client: Client,
        session: &Session,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Result<Div> {
        let access = &self.tools.access;
        let mut header = row().child(heading("Server Configuration")).child(spacer());
        if client == Client::Manual {
            let mut modes = row().rounded(px(7.)).bg(p.border).p(px(2.));
            for (fields, name) in [(false, "JSON"), (true, "Fields")] {
                let toggle = button(name)
                    .accessibility_label(name)
                    .toggled(fields == access.manual_fields)
                    .rounded(ButtonRounded::Size(px(5.)))
                    .px(px(10.))
                    .h(px(22.))
                    .when(fields == access.manual_fields, |v| v.bg(p.card))
                    .child(label(name, 12., 16.))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.tools.access.manual_fields = fields;
                        cx.notify()
                    }));
                modes = modes.child(access.control(name, toggle));
            }
            header = header.child(modes);
        } else {
            header = header.child(
                hint(
                    if client == Client::Codex {
                        "TOML"
                    } else {
                        "JSON"
                    },
                    p,
                )
                .pr(px(12.)),
            );
        }
        let block = col().gap(px(8.)).flex_shrink_0().child(header);
        if client == Client::Manual && access.manual_fields {
            return Ok(block.child(self.manual_fields(p, cx)?));
        }
        let preview = session.preview_config(client)?;
        Ok(block
            .child(
                group(p).py(px(10.)).child(
                    div()
                        .id("mcp-code")
                        .w_full()
                        .font_family(MONO)
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .whitespace_normal()
                        .child(preview.trim_end().to_owned()),
                ),
            )
            .child(
                row().justify_end().child(
                    access.control(
                        "copy",
                        action("mcp-copy", "Copy Configuration", p)
                            .on_click(cx.listener(|s, _, _, cx| s.copy_mcp_config(None, cx))),
                    ),
                ),
            ))
    }

    pub(super) fn mcp_instructions(
        &self,
        session: &Session,
        client: Client,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let g = guide(client);
        let mut settings = group(p)
            .child(setting("Transport").child(label("stdio", 13., 18.).text_color(p.secondary)));
        if !g.destination.is_empty() {
            settings = settings.child(divider(p)).child(
                setting("Config File")
                    .child(
                        label(g.destination, 12., 18.)
                            .font_family(MONO)
                            .truncate()
                            .text_ellipsis_start(),
                    )
                    .child(
                        icon_btn("mcp-path", "copy", p)
                            .size(px(26.))
                            .accessibility_label("Copy file location")
                            .tooltip("Copy file location")
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    g.destination.to_owned(),
                                ));
                                s.msg("File location copied.", false, cx)
                            })),
                    ),
            );
        }
        settings = settings
            .child(divider(p))
            .child(self.mcp_files(session, p, cx));
        let mut content = col()
            .gap(px(8.))
            .flex_shrink_0()
            .child(heading("Configuration"))
            .child(settings)
            .child(hint(g.instructions, p).px(px(12.)));
        if matches!(client, Client::Claude | Client::Cursor | Client::VsCode) {
            content = content.child(
                hint(
                    "If mcpServers already exists, add or replace only the prism entry inside it.",
                    p,
                )
                .px(px(12.)),
            );
        }
        match self.mcp_preview(client, session, p, cx) {
            Ok(block) => content = content.child(block.mt(px(8.))),
            Err(e) => return content.child(hint(e.to_string(), p).text_color(error_color(p))),
        }
        content
            .child(hint(
                "Copy includes a private session key. Keep it out of Git and replace it each time you enable access.",
                p,
            ).px(px(12.)))
            .child(hint(g.verify, p).text_color(p.text).px(px(12.)))
            .child(row().px(px(12.)).child(link("mcp-help", "View setup instructions…", g.help, p)))
    }
}
