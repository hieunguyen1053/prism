use super::*;
use gpui_component::Disableable;

mod configuration;

struct Guide {
    name: &'static str,
    publisher: &'static str,
    destination: &'static str,
    instructions: &'static str,
    verify: &'static str,
    help: &'static str,
}

fn guide(client: Client) -> Guide {
    match client {
        Client::Codex => Guide {
            name: "Codex",
            publisher: "OpenAI",
            destination: "~/.codex/config.toml",
            instructions: "Open your personal Codex configuration. Add the tables below or replace the existing prism tables.",
            verify: "Save and restart Codex. Run /mcp to check for prism.",
            help: "https://developers.openai.com/codex/mcp/",
        },
        Client::Claude => Guide {
            name: "Claude Desktop",
            publisher: "Anthropic",
            destination: if cfg!(target_os = "macos") {
                "~/Library/Application Support/Claude/claude_desktop_config.json"
            } else if cfg!(windows) {
                r"%APPDATA%\Claude\claude_desktop_config.json"
            } else {
                "~/.config/Claude/claude_desktop_config.json"
            },
            instructions: "In Claude Desktop, open Settings → Developer → Edit Config.",
            verify: "Save, quit Claude Desktop and reopen it. Look for prism in the connectors menu.",
            help: "https://modelcontextprotocol.io/docs/2026-07-28/develop/connect-local-servers",
        },
        Client::Cursor => Guide {
            name: "Cursor",
            publisher: "Anysphere",
            destination: "~/.cursor/mcp.json",
            instructions: "Open your global MCP configuration in Cursor.",
            verify: "Save and reload Cursor. Check MCP settings for prism.",
            help: "https://cursor.com/guides/coding-agent-mcp",
        },
        Client::VsCode => Guide {
            name: "Visual Studio Code",
            publisher: "Microsoft",
            destination: "~/.copilot/mcp-config.json",
            instructions: "Open the local Copilot Global configuration for VS Code. If COPILOT_HOME is set, use its mcp-config.json.",
            verify: "Save and reload VS Code. Ask Copilot to use the prism list_sources tool.",
            help: "https://code.visualstudio.com/docs/agents/reference/mcp-configuration",
        },
        Client::Manual => Guide {
            name: "Manual Configuration",
            publisher: "",
            destination: "",
            instructions: "Create a local stdio server named prism. Paste the JSON or enter the command, argument and environment variable separately.",
            verify: "Start the server in your client and check for the list_sources tool.",
            help: "https://modelcontextprotocol.io/docs/2026-07-28/develop/connect-local-servers",
        },
    }
}

fn client_icon(client: Client, p: Palette) -> Div {
    let tile = center().size(px(28.)).flex_shrink_0().rounded(px(7.));
    let bytes: &[u8] = match client {
        Client::Codex => include_bytes!("../../../../assets/mcp/openai.svg"),
        Client::Claude => include_bytes!("../../../../assets/mcp/claude.svg"),
        Client::Cursor => include_bytes!("../../../../assets/mcp/cursor.svg"),
        Client::VsCode => include_bytes!("../../../../assets/mcp/vscode.svg"),
        Client::Manual => return tile.bg(p.border).child(icon("settings-2", 17.)),
    };
    let image = Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.to_vec()));
    tile.bg(rgb(if client == Client::Claude {
        0xd97350
    } else {
        0xffffff
    }))
    .border_1()
    .border_color(p.border_heavy)
    .child(img(image).size(px(20.)))
}

impl Workspace {
    fn mcp_client_picker(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let access = &self.tools.access;
        let mut options = group(p);
        let mut content = col().gap(px(10.)).flex_shrink_0().child(hint(
            "Choose the app you want to connect to this project.",
            p,
        ));
        for client in Client::ALL {
            let g = guide(client);
            let manual = client == Client::Manual;
            let setup = access.control(
                g.name,
                action(
                    g.name,
                    if manual {
                        "Manual Configuration…"
                    } else {
                        "Set Up…"
                    },
                    p,
                )
                .accessibility_label(if manual {
                    g.name.into()
                } else {
                    format!("Set up {}", g.name)
                })
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.tools.access.client = Some(client);
                    s.tools.access.manual_fields = false;
                    cx.notify()
                })),
            );
            if manual {
                content = content
                    .child(options)
                    .child(row().justify_end().child(setup));
                break;
            }
            if client != Client::Codex {
                options = options.child(divider(p));
            }
            options = options.child(
                row()
                    .h(px(56.))
                    .gap(px(10.))
                    .child(client_icon(client, p))
                    .child(
                        col()
                            .flex_1()
                            .child(label(g.name, 13., 18.))
                            .child(hint(g.publisher, p)),
                    )
                    .child(setup),
            );
        }
        content
    }

    fn mcp_permissions(&self, p: Palette) -> Div {
        let name = self.root.file_name().unwrap_or_default().to_string_lossy();
        let mut permissions = group(p);
        for (i, (name, status)) in [
            ("Read Saved Source Files", "Allowed"),
            ("Compile Offline", "Allowed"),
            ("Propose Edits", "Requires your approval"),
        ]
        .into_iter()
        .enumerate()
        {
            if i > 0 {
                permissions = permissions.child(divider(p));
            }
            permissions = permissions
                .child(setting(name).child(label(status, 13., 18.).text_color(p.secondary)));
        }
        col()
            .gap(px(12.))
            .flex_shrink_0()
            .child(label(format!("Allow access to “{name}” while this project is open?"), 14., 20.)
                .whitespace_normal())
            .child(permissions)
            .child(hint(
                "Prism shares a snapshot of saved files with one local client at a time. To end access, choose Off in Project Info or close this project.",
                p,
            ))
    }

    pub(in crate::workspace) fn mcp_setup_card(
        &self,
        card: Div,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let access = &self.tools.access;
        let client = access.client;
        let configuring = client.is_some() && access.session.is_some();
        let mut header = row().gap(px(9.)).flex_shrink_0();
        let mut footer = row()
            .gap(px(8.))
            .flex_shrink_0()
            .border_t_1()
            .border_color(p.border)
            .pt(px(14.));
        let mut content = if let Some(client) = client {
            let back = icon_btn("mcp-back", "chevron-left", p)
                .size(px(26.))
                .accessibility_label("Choose a different client")
                .tooltip("Choose a different client")
                .disabled(access.starting)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.tools.access.client = None;
                    cx.notify()
                }));
            header = header
                .child(access.control("back", back))
                .child(client_icon(client, p))
                .child(label(guide(client).name, 16., 22.).font_weight(FontWeight::SEMIBOLD));
            if let Some(session) = &access.session {
                self.mcp_instructions(session, client, p, cx)
            } else {
                self.mcp_permissions(p)
            }
        } else {
            header = header
                .child(label("Configure MCP Client", 16., 22.).font_weight(FontWeight::SEMIBOLD));
            self.mcp_client_picker(p, cx)
        };
        if let Some(reason) = &access.failure {
            content = content.child(hint(reason.clone(), p).text_color(error_color(p)));
        }
        if configuring {
            footer = footer.child(self.mcp_status(p));
        }
        let close = action(
            "mcp-dismiss",
            if configuring { "Done" } else { "Cancel" },
            p,
        )
        .min_w(px(74.))
        .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx)));
        footer = footer
            .child(spacer())
            .child(access.control("dismiss", close));
        if client.is_some() && !configuring {
            let enable = action(
                "mcp-enable",
                if access.starting {
                    "Preparing…"
                } else if access.failure.is_some() {
                    "Try Again"
                } else {
                    "Enable"
                },
                p,
            )
            .min_w(px(74.))
            .bg(rgb(0x0969d4))
            .text_color(rgb(0xffffff))
            .disabled(access.starting)
            .on_click(cx.listener(|s, _, _, cx| s.start_access(cx)));
            footer = footer.child(access.control("enable", enable));
        }
        overlay().child(
            card.id("mcp-dialog")
                .role(Role::Dialog)
                .aria_label("Configure MCP Client")
                .w(px(if configuring { 652. } else { 488. }))
                .rounded(px(15.))
                .max_h(relative(0.94))
                .gap(px(14.))
                .p(px(20.))
                .child(header)
                .child(
                    col()
                        .id((
                            "mcp-setup",
                            if configuring {
                                2
                            } else {
                                client.is_some() as usize
                            },
                        ))
                        .overflow_y_scroll()
                        .child(content),
                )
                .child(footer),
        )
    }
}
