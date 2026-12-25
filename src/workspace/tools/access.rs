use super::*;
use crate::{
    mcp::{Offer, Session},
    workspace::assistant::diff_view,
};

#[derive(Default)]
pub(super) struct Access {
    session: Option<Session>,
    generation: u64,
    starting: bool,
    expanded: bool,
    preview: Option<ListState>,
    #[cfg(feature = "visual-tests")]
    controls: std::rc::Rc<std::cell::RefCell<Vec<Point<Pixels>>>>,
}

impl Workspace {
    fn start_access(&mut self, cx: &mut Context<Self>) {
        if self.tools.access.starting || self.tools.access.session.is_some() {
            return;
        }
        let root = self.root.clone();
        let files = self.files.clone();
        let active = self.active_tab().map(|t| t.rel.clone()).unwrap_or_default();
        let access = &mut self.tools.access;
        access.starting = true;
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
                        s.error(error, cx);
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
                            access.session = None;
                            s.msg("MCP access ended. Enable access to reconnect.", true, cx);
                            return false;
                        }
                        if let Some(offer) = session.offer() {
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

    fn stop_access(&mut self, cx: &mut Context<Self>) {
        let access = &mut self.tools.access;
        access.generation = access.generation.wrapping_add(1);
        access.session = None;
        access.starting = false;
        access.expanded = false;
        access.preview = None;
        self.msg("MCP access revoked.", false, cx);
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

    pub(super) fn access_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let access = &self.tools.access;
        let state = match &access.session {
            Some(session) if session.connected() => "Connected",
            Some(_) => "Enabled",
            None if access.starting => "Preparing…",
            None => "Off",
        };
        let action = |id: &'static str, text: &'static str| {
            button(id)
                .px(px(10.))
                .h(px(28.))
                .bg(p.hover)
                .child(label(text, 12., 16.))
        };
        let mut panel = col()
            .w_full()
            .flex_shrink_0()
            .rounded(px(12.))
            .bg(p.code)
            .p(px(14.))
            .gap(px(8.))
            .border_1()
            .border_color(p.border)
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("shield-check", 16.))
                    .child(title("MCP access"))
                    .child(spacer())
                    .child(label(state, 12., 18.).text_color(p.secondary)),
            );
        let caption = |s: String| {
            label(s, 12., 18.)
                .whitespace_normal()
                .text_color(p.secondary)
        };
        let mut controls = row().gap(px(8.)).flex_wrap();
        if let Some(session) = &access.session {
            let n = session.sources().count();
            panel = panel.child(
                row()
                    .gap(px(6.))
                    .child(
                        label(format!("{} · {n} sources", session.main()), 13., 18.)
                            .truncate()
                            .flex_1(),
                    )
                    .child(
                        action(
                            "mcp-files",
                            if access.expanded {
                                "Hide files"
                            } else {
                                "Show files"
                            },
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.tools.access.expanded = !s.tools.access.expanded;
                            cx.notify()
                        })),
                    ),
            );
            if access.expanded {
                let mut list = col().id("mcp-sources").max_h(px(125.)).overflow_y_scroll();
                for name in session.sources() {
                    list = list.child(label(name.clone(), 12., 18.).truncate().flex_shrink_0());
                }
                panel = panel.child(list);
            }
            panel=panel.child(caption("Saved snapshot. The config includes a private session key. Share it only with a trusted local client. Re-enable for a fresh snapshot.".into()));
            if let Some(offer) = session.offer()
                && let Some(state) = &access.preview
            {
                panel = panel
                    .child(
                        label(format!("Proposed edit · {}", offer.preview.path), 13., 18.)
                            .truncate(),
                    )
                    .child(diff_view(
                        offer.preview.clone(),
                        state.clone(),
                        0,
                        px(166.),
                        p,
                    ));
                for (apply, id, caption) in [
                    (true, "mcp-apply", "Apply for review"),
                    (false, "mcp-deny", "Decline"),
                ] {
                    let proposal = offer.clone();
                    controls = controls.child(action(id, caption).on_click(cx.listener(
                        move |s, _, w, cx| {
                            if let Err(e) = s.decide_access(&proposal, apply, w, cx) {
                                s.error(e, cx)
                            }
                        },
                    )));
                }
            } else {
                controls = controls.child(action("mcp-copy", "Copy client config").on_click(
                    cx.listener(|s, _, _, cx| {
                        if let Some(session) = &s.tools.access.session {
                            match session.config() {
                                Ok(config) => {
                                    cx.write_to_clipboard(ClipboardItem::new_string(config));
                                    s.msg("Private MCP configuration copied.", false, cx)
                                }
                                Err(e) => s.error(e, cx),
                            }
                        }
                    }),
                ));
            }
        } else if !access.starting {
            let name = self.root.file_name().unwrap_or_default().to_string_lossy();
            panel=panel.child(caption(format!("Let a local client read saved LaTeX sources in “{name}”, check an offline build and propose edits for your approval.")));
            controls = controls.child(
                action("mcp-enable", "Enable for this project")
                    .on_click(cx.listener(|s, _, _, cx| s.start_access(cx))),
            );
        }
        if access.starting || access.session.is_some() {
            controls = controls.child(
                action(
                    "mcp-stop",
                    if access.starting {
                        "Cancel"
                    } else {
                        "Revoke access"
                    },
                )
                .on_click(cx.listener(|s, _, _, cx| s.stop_access(cx))),
            );
        }
        #[cfg(feature = "visual-tests")]
        let controls = controls.on_children_prepainted({
            let slots = access.controls.clone();
            move |bounds, _, _| *slots.borrow_mut() = bounds.iter().map(|b| b.center()).collect()
        });
        panel.child(controls)
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_access(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let file = root.join("main.tex");
        let original = fs::read_to_string(&file)?;
        let pdf = fs::read(root.join("main.pdf"))?;
        d.change(|s, _, cx| s.show_panel(Panel::Info, cx))?;
        d.until("MCP disabled", |s, _| {
            s.tools.access.session.is_none() && s.tools.access.controls.borrow().len() == 1
        })
        .await?;
        let control = |s: &Self, _: &App| s.tools.access.controls.borrow()[0];
        let at = d.read(control)?;
        d.click(at.x.into(), at.y.into()).await?;
        d.until("Saved snapshot", |s, _| {
            s.tools.access.session.is_some() && s.tools.access.controls.borrow().len() == 2
        })
        .await?;
        d.shot("mcp-enabled")?;
        // Pass configuration directly to the external test client without
        // disturbing the user's clipboard or writing the grant to a fixture.
        let config = d.read(|s, _| s.tools.access.session.as_ref().unwrap().config())??;
        d.cx.background_spawn(async move { exercise_client(config) })
            .await?;
        d.until("Review external proposal", |s, _| {
            s.tools.access.controls.borrow().len() == 3
        })
        .await?;
        ensure!(
            fs::read_to_string(&file)? == original && fs::read(root.join("main.pdf"))? == pdf,
            "MCP changed the project before review"
        );
        d.shot("mcp-proposal")?;
        let at = d.read(control)?;
        d.click(at.x.into(), at.y.into()).await?;
        d.until("MCP review", |s, _| {
            s.chat.review.for_file("main.tex").is_some()
        })
        .await?;
        ensure!(
            fs::read_to_string(&file)?
                == original.replace(r"\title{Title}", r"\title{Suggested title}")
        );
        d.frame().await?;
        d.shot("mcp-applied")?;
        d.change(|s, w, cx| s.decide_review(None, false, w, cx))?;
        d.until("Revert", |s, _| {
            s.build.job.is_none() && s.tools.access.controls.borrow().len() == 2
        })
        .await?;
        ensure!(fs::read_to_string(file)? == original);
        let at = d.read(|s, _| s.tools.access.controls.borrow()[1])?;
        d.click(at.x.into(), at.y.into()).await?;
        d.until("Revoke", |s, _| s.tools.access.session.is_none())
            .await?;
        d.change(|s, _, cx| s.show_panel(Panel::Pdf, cx))?;
        d.frame().await?;
        eprintln!(
            "✓ External MCP stdio client, offline build, proposal approval, undo and revocation"
        );
        Ok(())
    }
}

#[cfg(feature = "visual-tests")]
fn exercise_client(config: String) -> Result<()> {
    use serde_json::{Value, json};
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Command, Stdio},
    };
    let config: Value = serde_json::from_str(&config)?;
    let server = &config["mcpServers"]["prism"];
    let mut child = Command::new(server["command"].as_str().unwrap())
        .arg(server["args"][0].as_str().unwrap())
        .env_clear()
        .env(
            "PRISM_MCP_SESSION",
            server["env"]["PRISM_MCP_SESSION"].as_str().unwrap(),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let (done, timeout) = std::sync::mpsc::channel::<()>();
    let watcher = std::thread::spawn(move || {
        if timeout.recv_timeout(Duration::from_secs(12)).is_err() {
            let _ = child.kill();
        }
        child.wait()
    });
    let mut call = |id: u32, method: &str, params: Value| -> Result<Value> {
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )?;
        let mut response = String::new();
        output.read_line(&mut response)?;
        let out: Value = serde_json::from_str(&response)?;
        ensure!(
            out["id"] == id && out.get("error").is_none(),
            "External MCP request failed"
        );
        if method == "initialize" {
            writeln!(
                input,
                "{}",
                json!({"jsonrpc":"2.0","method":"notifications/initialized"})
            )?;
            return Ok(out["result"].clone());
        }
        ensure!(out["result"]["isError"] == false, "Tool call failed");
        Ok(serde_json::from_str(
            out["result"]["content"][0]["text"].as_str().unwrap(),
        )?)
    };
    let info = call(
        1,
        "initialize",
        json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"Prism tests","version":"1"}}),
    )?;
    ensure!(info["capabilities"]["tools"].is_object());
    let source = call(
        2,
        "tools/call",
        json!({"name":"read_source","arguments":{"path":"main.tex"}}),
    )?;
    let report = call(3, "tools/call", json!({"name":"compile","arguments":{}}))?;
    ensure!(
        report["success"] == true,
        "MCP offline project check failed"
    );
    let result = call(
        4,
        "tools/call",
        json!({"name":"propose_edit","arguments":{"path":"main.tex",
        "revision":source["revision"],"old_text":r"\title{Title}","new_text":r"\title{Suggested title}"}}),
    )?;
    ensure!(result["status"] == "pending_review");
    drop(input);
    done.send(())?;
    ensure!(
        watcher.join().unwrap()?.success(),
        "MCP bridge exited unexpectedly"
    );
    Ok(())
}
