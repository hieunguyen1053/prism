use super::*;
use crate::exercise::Driver;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub(super) type Controls = Rc<RefCell<HashMap<&'static str, Point<Pixels>>>>;

impl Access {
    pub(super) fn track(&self, id: &'static str, element: impl IntoElement) -> Div {
        let controls = self.controls.clone();
        div()
            .flex_shrink_0()
            .child(element)
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(child) = bounds.first() {
                    controls.borrow_mut().insert(id, child.center());
                }
            })
    }
}

async fn click(d: &mut Driver<'_, Workspace>, id: &'static str) -> Result<()> {
    let at = d
        .read(|s, _| s.tools.access.controls.borrow().get(id).copied())?
        .with_context(|| format!("Missing MCP control {id}"))?;
    d.click(at.x.into(), at.y.into()).await
}

async fn scroll_to_access(d: &mut Driver<'_, Workspace>) -> Result<()> {
    d.change(|s, _, cx| {
        s.tools.metrics_scroll.scroll_to_bottom();
        cx.notify()
    })?;
    d.frame().await
}

async fn short_window(d: &mut Driver<'_, Workspace>) -> Result<()> {
    let original = d.cx.update(|w, _| w.viewport_size())?;
    d.cx.update(|w, _| w.resize(size(px(960.), px(560.))))?;
    for _ in 0..3 {
        d.frame().await?;
    }
    let size = d.cx.update(|w, _| w.viewport_size())?;
    let center = point(size.width / 2., size.height / 2.);
    d.motion(center.x.into(), center.y.into(), None).await?;
    d.cx.update(|w, cx| {
        w.dispatch_event(
            PlatformInput::Scroll(ScrollEvent {
                position: center,
                delta: ScrollDelta::Pixels(point(px(0.), px(-1000.))),
                ..Default::default()
            }),
            cx,
        );
    })?;
    d.frame().await?;
    d.shot("mcp-short-window")?;
    ensure!(
        d.read(|s, _| {
            let controls = s.tools.access.controls.borrow();
            controls["back"].y > px(0.)
                && controls["back"].y < controls["copy"].y
                && controls["copy"].y < controls["dismiss"].y
                && controls["dismiss"].y < size.height
        })?,
        "MCP setup actions must remain reachable in a short window"
    );
    click(d, "dismiss").await?;
    ensure!(d.read(|s, _| s.dialog.is_none())?);
    d.cx.update(|w, _| w.resize(original))?;
    for _ in 0..3 {
        d.frame().await?;
    }
    Ok(())
}

impl Workspace {
    pub(in crate::workspace) async fn exercise_access(d: &mut Driver<'_, Self>) -> Result<()> {
        d.until("initial build", |s, _| s.build.job.is_none())
            .await?;
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let file = root.join("main.tex");
        let original = fs::read_to_string(&file)?;
        let pdf = fs::read(root.join("main.pdf"))?;
        d.change(|s, _, cx| s.show_panel(Panel::Info, cx))?;
        d.until("MCP disabled", |s, _| {
            s.tools.access.session.is_none() && s.metrics_ready()
        })
        .await?;
        d.shot("project-info-light")?;
        d.change(|s, _, cx| s.show_mcp_access(cx))?;
        d.frame().await?;
        scroll_to_access(d).await?;
        click(d, "access").await?;
        ensure!(d.read(|s, _| matches!(s.menu, Some((Popup::McpAccess, _))))?);
        d.shot("mcp-access-menu")?;
        d.key("escape").await?;
        ensure!(d.read(|s, _| s.menu.is_none())?);
        click(d, "access").await?;
        click(d, "mcp-on").await?;
        d.frame().await?;
        ensure!(
            d.read(|s, _| s.dialog == Some(Dialog::McpSetup) && s.tools.access.client.is_none())?
        );
        d.shot("mcp-picker")?;
        click(d, "Codex").await?;
        ensure!(
            d.read(|s, _| s.tools.access.client == Some(Client::Codex)
                && s.tools.access.session.is_none()
                && !s.tools.access.starting)?,
            "Selecting a client must not grant project access"
        );
        d.shot("mcp-permissions")?;
        d.key("escape").await?;
        ensure!(d.read(|s, _| s.dialog.is_none() && s.tools.access.session.is_none())?);
        for id in ["access", "mcp-on", "Manual Configuration"] {
            click(d, id).await?;
        }
        // Close while the snapshot is being built, before the async result
        // can be installed. A cancelled grant must never reopen the project.
        d.change(|s, w, cx| {
            s.start_access(cx);
            assert!(s.tools.access.starting);
            s.dismiss(w, cx);
        })?;
        d.frame().await?;
        ensure!(d.read(|s, _| s.dialog.is_none()
            && s.tools.access.session.is_none()
            && !s.tools.access.starting)?);
        for id in ["access", "mcp-on", "Codex"] {
            click(d, id).await?;
        }
        // Give the real snapshot builder an empty inventory without changing
        // files on disk or invalidating the workspace's active editor.
        d.change(|s, _, cx| {
            let inventory = std::mem::take(&mut s.files);
            s.start_access(cx);
            s.files = inventory;
        })?;
        d.until("MCP setup error", |s, _| s.tools.access.failure.is_some())
            .await?;
        ensure!(d.read(|s, _| s.tools.access.session.is_none() && !s.tools.access.starting)?);
        d.shot("mcp-error")?;
        click(d, "enable").await?;
        d.until("Saved snapshot", |s, _| s.tools.access.session.is_some())
            .await?;
        ensure!(d.read(|s, _| s.tools.access.failure.is_none())?);
        let generation = d.read(|s, _| s.tools.access.generation)?;
        d.shot("mcp-codex")?;
        click(d, "files").await?;
        ensure!(d.read(|s, _| s.tools.access.expanded)?);
        click(d, "files").await?;
        for (name, client, shot) in [
            ("Claude Desktop", Client::Claude, "mcp-claude"),
            ("Cursor", Client::Cursor, "mcp-cursor"),
            ("Visual Studio Code", Client::VsCode, "mcp-vscode"),
            ("Manual Configuration", Client::Manual, "mcp-manual"),
        ] {
            click(d, "back").await?;
            click(d, name).await?;
            ensure!(
                d.read(|s, _| s.tools.access.client == Some(client)
                    && s.tools.access.generation == generation
                    && s.tools.access.session.is_some())?,
                "Changing guides must preserve the current session"
            );
            d.shot(shot)?;
        }
        click(d, "Fields").await?;
        ensure!(d.read(|s, _| s.tools.access.manual_fields)?);
        d.shot("mcp-fields")?;
        click(d, "JSON").await?;
        ensure!(d.read(|s, _| !s.tools.access.manual_fields)?);
        click(d, "dismiss").await?;
        ensure!(
            d.read(|s, _| s.dialog.is_none())?,
            "Dismiss MCP configuration"
        );
        scroll_to_access(d).await?;
        d.shot("mcp-enabled")?;
        click(d, "files").await?;
        click(d, "tools").await?;
        ensure!(d.read(|s, _| s.tools.access.expanded && s.tools.access.tools_open)?);
        scroll_to_access(d).await?;
        d.shot("mcp-details")?;
        click(d, "tools").await?;
        click(d, "files").await?;
        let (theme, ratio) = d.change(|s, w, cx| {
            let theme = std::mem::replace(&mut s.settings.theme, "Dark".into());
            let ratio = std::mem::replace(&mut s.settings.editor, 0.80);
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
            (theme, ratio)
        })?;
        d.frame().await?;
        d.menu("Tools", "Manage MCP Access…").await?;
        d.frame().await?;
        d.shot("mcp-enabled-narrow-dark")?;
        click(d, "configure").await?;
        d.frame().await?;
        d.shot("mcp-picker-dark")?;
        click(d, "Claude Desktop").await?;
        d.shot("mcp-claude-dark")?;
        short_window(d).await?;
        d.change(|s, w, cx| {
            s.settings.editor = ratio;
            s.settings.theme = theme;
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
        })?;
        d.frame().await?;
        // Never write a live key to a screenshot, clipboard or fixture file.
        for apply in [false, true] {
            let config = d.read(|s, _| {
                s.tools
                    .access
                    .session
                    .as_ref()
                    .context("No MCP session")?
                    .config(Client::Manual)
            })??;
            let (resume, paused) = std::sync::mpsc::channel();
            let client =
                d.cx.background_spawn(async move { exercise_client(config, paused) });
            d.until("Connected", |s, _| {
                s.tools
                    .access
                    .session
                    .as_ref()
                    .is_some_and(Session::connected)
            })
            .await?;
            if !apply {
                d.shot("mcp-connected")?;
            }
            resume.send(())?;
            client.await?;
            d.until("Review external proposal", |s, _| {
                s.tools.access.preview.is_some()
            })
            .await?;
            ensure!(
                fs::read_to_string(&file)? == original && fs::read(root.join("main.pdf"))? == pdf,
                "MCP changed the project before review"
            );
            scroll_to_access(d).await?;
            if apply {
                d.shot("mcp-proposal")?;
                click(d, "mcp-apply").await?;
            } else {
                click(d, "mcp-deny").await?;
                ensure!(d.read(|s, _| s.tools.access.preview.is_none())?);
                ensure!(fs::read_to_string(&file)? == original);
            }
        }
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
        local_history::worker::flush()?;
        let archive = local_history::Archive::new(&root);
        ensure!(
            archive
                .list("main.tex")?
                .first()
                .is_some_and(|v| v.source == local_history::Source::AiEdit),
            "Approved external edits have local history"
        );
        d.change(|s, w, cx| s.decide_review(None, false, w, cx))?;
        d.until("Revert", |s, _| {
            s.build.job.is_none() && s.tools.access.preview.is_none()
        })
        .await?;
        ensure!(fs::read_to_string(file)? == original);
        local_history::worker::flush()?;
        ensure!(
            archive
                .list("main.tex")?
                .first()
                .is_some_and(|v| v.source == local_history::Source::AiReverted)
        );
        click(d, "access").await?;
        click(d, "mcp-off").await?;
        d.until("Revoke", |s, _| s.tools.access.session.is_none())
            .await?;
        d.change(|s, _, cx| s.show_panel(Panel::Pdf, cx))?;
        d.frame().await?;
        eprintln!(
            "✓ MCP permissions, five guides, stdio, offline build, decline, approval, undo and revocation"
        );
        Ok(())
    }
}

fn exercise_client(config: String, resume: std::sync::mpsc::Receiver<()>) -> Result<()> {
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
    resume.recv_timeout(Duration::from_secs(5))?;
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
