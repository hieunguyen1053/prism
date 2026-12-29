use super::*;
use crate::runtime;
use crate::{conversation::Message, review::Review};
use std::{
    fs,
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
};
pub(super) struct FixtureServer(Child);
impl Drop for FixtureServer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
pub(super) fn fixture() -> Result<(FixtureServer, String)> {
    let server = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/agent_server.py");
    let py = runtime::resources()
        .parent()
        .unwrap()
        .join("python/cpython-3.13.18-macos-aarch64-none/bin/python3");
    let mut process = FixtureServer(
        Command::new(py)
            .args(["-I", "-B", "-u"])
            .arg(server)
            .env_clear()
            .stdout(Stdio::piped())
            .spawn()?,
    );
    let mut base = String::new();
    BufReader::new(process.0.stdout.take().unwrap()).read_line(&mut base)?;
    ensure!(
        base.starts_with("http://127.0.0.1:"),
        "Local fixture unavailable"
    );
    Ok((process, base.trim().to_string()))
}
pub(super) fn new_turn(root: &std::path::Path, base: &str, model: &str, responses: bool) -> Turn {
    let prefs = Settings {
        base_url: base.into(),
        model: model.into(),
        use_responses: responses,
        ..Settings::default()
    };
    let mut transcript = Conversation::begin("Test tool use", &prefs);
    transcript
        .messages
        .push(Message::new(Role::User, "Update the document"));
    Turn {
        root: root.into(),
        active: "main.tex".into(),
        settings: prefs,
        latex: None,
        transcript,
        permission_mode: PermissionMode::AskForApproval,
        extra_dirs: Default::default(),
        allowed: vec![],
        zotero: None,
        main_bib: None,
        compiler: Default::default(),
        links: Default::default(),
    }
}

#[test]
fn runtime_check_accepts_platform_tool_registry() -> Result<()> {
    check_runtime()
}

fn check_latex(root: &std::path::Path, id: u64) -> compiler::Report {
    let (log, rx) = async_channel::unbounded();
    let result = compiler::compile(root, "main.tex", &false.into(), &log, Default::default());
    let mut lines = vec![];
    let mut stamp = None;
    while let Ok(event) = rx.try_recv() {
        match event {
            compiler::Message::Line(line) => lines.push(line),
            compiler::Message::Sources(source) => stamp = Some(source),
            compiler::Message::Done(_) => unreachable!(),
        }
    }
    if let Err(e) = &result {
        lines.push(format!("Error: {e:#}"));
    }
    compiler::Report {
        id,
        tex: "main.tex".into(),
        stamp,
        elapsed: Duration::ZERO,
        issues: compiler::diagnostics(&lines, "main.tex", &project::scan(root).unwrap()),
        pdf: result.ok().map(|result| result.pdf),
    }
}

#[test]
fn journal_requires_approval_checks_real_build_and_reverts() -> Result<()> {
    use crate::conversation::{
        Attachment,
        research::{Builtin, journal},
    };
    let (_server, base) = fixture()?;
    for (responses, succeeds) in [(true, true), (false, true), (true, false)] {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let file = root.join("main.tex");
        let source = if succeeds {
            journal::SAMPLE.to_owned()
        } else {
            journal::SAMPLE.replace(r"\maketitle", r"\badpilotcommand")
        };
        fs::write(&file, &source)?;
        fs::write(root.join("appendix.tex"), "private appendix")?;
        let skill = Builtin::Journal;
        let mut turn = new_turn(
            root,
            &base,
            if succeeds {
                "journal"
            } else {
                "journal-failure"
            },
            responses,
        );
        turn.permission_mode = skill.permission(PermissionMode::FullAccess);
        turn.settings.realtime = false;
        turn.allowed = skill.tools();
        let user = turn.transcript.messages.last_mut().unwrap();
        user.text = skill.prompt().into();
        user.context = vec![
            skill.pin(),
            journal::manuscript("main.tex".into(), source.clone())?,
            Attachment::text("template.md".into(), journal::GUIDE.into()),
        ];
        let (_job, rx) = start(turn, None);
        let mut review = Review::default();
        let mut approved = false;
        let mut checked = false;
        let mut answer = String::new();
        loop {
            match rx.recv_blocking()? {
                Event::Text(s) => answer.push_str(&s),
                Event::Approval(q) => {
                    assert!(matches!(q.action, ApprovalAction::Edit(_)));
                    assert_eq!(fs::read_to_string(&file)?, source);
                    assert!(!approved);
                    approved = true;
                    q.reply.send(true).unwrap();
                }
                Event::Change(p, _, tx) => {
                    assert!(approved);
                    assert_eq!(p.path, "main.tex");
                    assert_eq!(
                        p.after,
                        source.replace("{article}", "[11pt,twocolumn]{article}")
                    );
                    tx.send(review.apply(root, p)).unwrap();
                }
                Event::AfterEdits(tx, path) => {
                    assert_eq!(path.as_deref(), Some("main.tex"));
                    checked = true;
                    let report = check_latex(root, 1);
                    assert_eq!(report.pdf.is_some(), succeeds, "{:?}", report.issues);
                    tx.send(Ok(report)).unwrap();
                }
                Event::End(outcome) => {
                    outcome?;
                    break;
                }
                _ => (),
            }
        }
        assert!(
            checked
                && answer.contains(if succeeds {
                    "Compilation succeeded"
                } else {
                    "Compilation failed"
                })
        );
        let newer = format!("{}% new version\n", fs::read_to_string(&file)?);
        fs::write(&file, &newer)?;
        assert!(review.resolve(root, "main.tex", None, false).is_err());
        assert_eq!(fs::read_to_string(&file)?, newer);
        fs::write(&file, &review.files[0].after)?;
        review.resolve(root, "main.tex", None, false)?;
        assert_eq!(fs::read_to_string(&file)?, source);
    }
    Ok(())
}

#[test]
fn native_agent_multistep_and_resume() -> Result<()> {
    let (_server, base) = fixture()?;
    assert_eq!(auth::models(&base, "", None)?.len(), 2);
    for responses in [true, false] {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let source = "\\documentclass{article}\n\\title{Title}\n\\begin{document}Other text\\end{document}\n";
        fs::write(root.join("main.tex"), source)?;
        let (_job, rx) = start(new_turn(root, &base, "fixture", responses), None);
        let mut review = Review::default();
        let mut text = String::new();
        let mut usage = 0;
        let mut changes = 0;
        let mut compiled = 0;
        loop {
            match rx.recv_blocking()? {
                Event::Text(delta) => text.push_str(&delta),
                Event::Citations { .. } => bail!("Unexpected citations"),
                Event::Activity(_) => (),
                Event::Action(_, detail) => ensure!(!detail.starts_with("Error:"), "{detail}"),
                Event::Usage(tokens, _) => usage = tokens,
                Event::Input(request) => {
                    assert_eq!(request.questions.len(), 1);
                    assert_eq!(request.questions[0].choices()[0].title(), ("Yes", true));
                    request.reply.send(vec![Some("Yes".into())]).unwrap();
                }
                Event::Approval(q) => {
                    q.reply.send(true).unwrap();
                }
                Event::Change(p, preview, tx) => {
                    assert_eq!(preview.path, p.path);
                    assert_eq!(preview.creating, p.before.is_none());
                    changes += 1;
                    tx.send(review.apply(root, p)).unwrap();
                }
                Event::AfterEdits(tx, _) => {
                    compiled += 1;
                    let report = check_latex(root, compiled);
                    assert!(report.pdf.is_some(), "{:?}", report.issues);
                    let _ = tx.send(Ok(report));
                }
                Event::End(outcome) => {
                    outcome?;
                    break;
                }
            }
        }
        assert!(text.contains("Tiếng Việt ✓"), "Answer was {text:?}");
        assert_eq!(usage, 28);
        assert_eq!(changes, 3);
        assert_eq!(compiled, 1);
        assert_eq!(review.files.len(), 2);
        assert!(fs::read_to_string(root.join("main.tex"))?.contains("\\title{Prism}"));
        assert_eq!(fs::read_to_string(root.join("note.txt"))?, "Hello Prism\n");
        review.resolve(root, "main.tex", None, false)?;
        review.resolve(root, "note.txt", None, false)?;
        assert_eq!(fs::read_to_string(root.join("main.tex"))?, source);
        assert!(!root.join("note.txt").exists());
        let mut turn = new_turn(root, &base, "resume", responses);
        turn.transcript
            .messages
            .push(Message::new(Role::Assistant, text));
        turn.transcript
            .messages
            .push(Message::new(Role::User, "Continue"));
        let (_next, rx) = start(turn, None);
        loop {
            if let Event::End(outcome) = rx.recv_blocking()? {
                outcome?;
                break;
            }
        }
    }
    Ok(())
}

#[test]
fn chat_can_find_and_edit_an_unopened_chapter_from_the_project_map() -> Result<()> {
    let (_server, base) = fixture()?;
    for responses in [true, false] {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let chapter = format!("{}.tex", uuid::Uuid::new_v4());
        let main = format!("\\documentclass{{book}}\\input{{intro}}\\input{{{chapter}}}");
        let intro = r"\chapter{Introduction}";
        fs::write(root.join("main.tex"), &main)?;
        fs::write(root.join("intro.tex"), intro)?;
        fs::write(root.join(&chapter), r"\chapter{Methods} The entropy of X.")?;
        let mut turn = new_turn(root, &base, "project-map", responses);
        turn.active = "intro.tex".into();
        turn.transcript.messages[0].text =
            "Clarify the entropy definition throughout the paper".into();
        turn.allowed = vec!["Read".into(), "Edit".into()];
        turn.settings.realtime = false;
        let (_job, events) = start(turn, None);
        let mut review = Review::default();
        let mut approvals = 0;
        let mut shown = None;
        loop {
            match events.recv_blocking()? {
                Event::Approval(q) => {
                    let ApprovalAction::Edit(preview) = q.action else {
                        bail!("Missing edit preview")
                    };
                    assert_eq!(preview.path, chapter);
                    assert_eq!((preview.deletions, preview.additions), (1, 1));
                    assert_eq!(
                        preview.lines[0].text,
                        fs::read_to_string(root.join(&chapter))?
                    );
                    assert!(preview.lines[1].text.contains("Shannon entropy of X"));
                    shown = Some(preview);
                    approvals += 1;
                    q.reply.send(true).unwrap();
                }
                Event::Change(p, preview, reply) => {
                    assert!(Arc::ptr_eq(&shown.take().unwrap(), &preview));
                    assert_eq!(p.path, chapter);
                    reply.send(review.apply(root, p)).unwrap();
                }
                Event::End(result) => {
                    result?;
                    break;
                }
                Event::AfterEdits(_, _) => bail!("Automatic compilation is off"),
                _ => {}
            }
        }
        assert_eq!(approvals, 1);
        assert_eq!(review.files.len(), 1);
        assert!(project::read(root, &chapter)?.contains("Shannon entropy of X"));
        assert_eq!(project::read(root, "intro.tex")?, intro);
        assert_eq!(project::read(root, "main.tex")?, main);
    }
    Ok(())
}

#[test]
fn hosted_search_replays_native_calls_and_surfaces_provider_failures() -> Result<()> {
    let (_server, base) = fixture()?;
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("main.tex"), "Private manuscript\n")?;
    for (responses, model) in [
        (true, "web-success"),
        (false, "web-success"),
        (true, "web-unsupported"),
        (false, "web-unsupported"),
        (false, "web-ignored"),
        (true, "web-off"),
        (false, "web-off"),
    ] {
        let mut turn = new_turn(dir.path(), &base, model, responses);
        turn.permission_mode = PermissionMode::ReadOnly;
        turn.settings.web_search = model != "web-off";
        let (_job, rx) = start(turn, None);
        let mut searches = vec![];
        let mut reply = String::new();
        let mut reads = 0;
        loop {
            match rx.recv_blocking()? {
                Event::Action(name, detail) if name.starts_with("web_search") => {
                    assert_eq!(name, "web_search  Prism open literature");
                    assert!(!detail.contains("opaque") && !detail.contains("local-test-secret"));
                    searches.push(detail);
                }
                Event::Action(name, _) if name.starts_with("Read ") => reads += 1,
                Event::Text(text) => reply.push_str(&text),
                Event::Citations { original, linked } => {
                    assert_eq!(original, reply);
                    reply = linked;
                }
                Event::Activity(_) | Event::Usage(..) => {}
                Event::End(result) => {
                    if responses && model == "web-unsupported" {
                        let error = result.unwrap_err().to_string();
                        assert!(error.contains("web_search") && error.contains("422"));
                        assert!(!error.contains("local-test-secret"));
                        assert!(searches.is_empty());
                    } else {
                        result?;
                    }
                    break;
                }
                _ => bail!("Unexpected event during hosted search"),
            }
        }
        match model {
            "web-success" => {
                assert_eq!(searches.len(), 1);
                assert!(reply.contains("https://example.org/study"));
                if responses {
                    assert_eq!(reads, 1);
                    assert_eq!(searches[0], "Prism open literature\nsecond query");
                    assert_eq!(
                        reply,
                        "Kết quả. [example.org](<https://example.org/study>) Tiếp tục."
                    );
                } else {
                    assert!(searches[0].contains("https://example.org/study"));
                }
            }
            "web-off" => {
                assert!(searches.is_empty());
                assert_eq!(reply, "Local only.");
            }
            _ if !responses => {
                assert_eq!(searches.len(), 1);
                assert!(searches[0].starts_with("Error: web_search failed"));
                assert_eq!(reply, "Search unavailable.");
            }
            _ => assert!(reply.is_empty()),
        }
    }
    Ok(())
}

#[test]
fn one_turn_can_finish_after_more_than_32_tool_rounds() -> Result<()> {
    let (_server, base) = fixture()?;
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("main.tex"),
        (1..=40).map(|n| format!("line-{n}\n")).collect::<String>(),
    )?;
    for responses in [true, false] {
        let mut turn = new_turn(dir.path(), &base, "long-turn", responses);
        turn.permission_mode = PermissionMode::ReadOnly;
        let (_job, rx) = start(turn, None);
        let mut reads = 0;
        let mut reply = String::new();
        loop {
            match rx.recv_blocking()? {
                Event::Action(name, detail) => {
                    reads += 1;
                    assert_eq!(name, format!("Read  main.tex · lines {reads}–{reads}"));
                    assert!(detail.contains(&format!("  line-{reads}\n")));
                }
                Event::Text(text) => reply.push_str(&text),
                Event::Activity(_) | Event::Usage(..) => {}
                Event::End(result) => {
                    result?;
                    break;
                }
                _ => bail!("Unexpected action during a long read-only turn"),
            }
        }
        assert_eq!(reads, 40);
        assert!(reply.contains("Tiếng Việt"));
    }
    Ok(())
}

#[test]
fn interrupt_stalled_http_request() -> Result<()> {
    let (_server, base) = fixture()?;
    let dir = tempfile::tempdir()?;
    let turn = new_turn(dir.path(), &base, "cancel", true);
    let (job, rx) = start(turn, None);
    std::thread::sleep(Duration::from_millis(1300));
    let start_time = std::time::Instant::now();
    job.cancel();
    assert!(matches!(rx.recv_blocking()?, Event::End(Err(_))));
    assert!(start_time.elapsed() < Duration::from_secs(5));
    Ok(())
}

#[test]
fn plans_and_questions_round_trip_in_read_only_mode() -> Result<()> {
    let (_server, base) = fixture()?;
    for responses in [true, false] {
        let root = tempfile::tempdir()?;
        fs::write(root.path().join("main.tex"), "Test")?;
        let mut turn = new_turn(root.path(), &base, "interaction", responses);
        turn.permission_mode = PermissionMode::ReadOnly;
        let (_running, rx) = start(turn, None);
        let mut plans = Vec::new();
        let mut asked = false;
        loop {
            match rx.recv_blocking()? {
                Event::Activity(_) | Event::Text(_) | Event::Usage(..) => {}
                Event::Action(name, detail) if name == "update_plan" => {
                    let plan = serde_json::from_str::<UpdatePlan>(&detail)?;
                    plans.push(plan.active());
                }
                Event::Input(request) => {
                    assert_eq!(request.questions.len(), 3);
                    assert!(request.questions[1].choices().is_empty());
                    assert_eq!(
                        request.questions[0].choices()[1].title(),
                        ("Detailed", false)
                    );
                    request
                        .reply
                        .send(vec![Some("Detailed".into()), Some("entropy".into()), None])
                        .unwrap();
                    asked = true;
                }
                Event::Action(name, detail) => {
                    assert_eq!(name, "request_user_input");
                    let answer = serde_json::from_str::<Value>(&detail)?;
                    assert_eq!(answer["answers"]["audience"]["answers"], json!([]));
                }
                Event::End(result) => {
                    result?;
                    break;
                }
                _ => bail!("Unexpected side effect while asking questions"),
            }
        }
        assert!(asked);
        assert_eq!(plans, vec![Some(1), None]);
    }
    Ok(())
}

#[test]
fn a_freeform_answer_cannot_approve_a_write() -> Result<()> {
    let root = tempfile::tempdir()?;
    let turn = new_turn(root.path(), "http://localhost:1/v1", "local", true);
    let (sender, rx) = async_channel::unbounded();
    let worker = Worker {
        turn,
        sender,
        job: Arc::default(),
    };
    let task = std::thread::spawn(move || {
        let request = Tool::parse(
            "request_user_input",
            r#"{"questions":[{"id":"label","header":"Label","question":"Which label?","options":[]}]}"#,
            &[],
        )?;
        let reply = worker.invoke(&request)?;
        assert!(reply.summary().contains("Allow edit"));
        let write = Tool::parse(
            "Write",
            r#"{"file_path":"note.txt","content":"Private draft\n"}"#,
            &[],
        )?;
        Ok::<_, anyhow::Error>(worker.invoke(&write).unwrap_err().to_string())
    });
    let Event::Input(input) = rx.recv_blocking()? else {
        bail!("Expected a form")
    };
    input.reply.send(vec![Some("Allow edit".into())]).unwrap();
    let Event::Approval(approval) = rx.recv_blocking()? else {
        bail!("Expected permission request")
    };
    let ApprovalAction::Edit(diff) = approval.action else {
        bail!("Missing preview")
    };
    assert!(diff.creating);
    assert_eq!(diff.lines[0].text, "Private draft\n");
    assert!(!root.path().join("note.txt").exists());
    approval.reply.send(false).unwrap();
    assert!(task.join().unwrap()?.contains("declined"));
    assert!(rx.try_recv().is_err());
    assert!(!root.path().join("note.txt").exists());
    Ok(())
}

#[test]
#[cfg(not(target_os = "windows"))]
fn scoped_tools_and_shell_are_read_only() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("project");
    fs::create_dir(&root)?;
    fs::write(tmp.path().join("private.txt"), "NOT AUTHORIZED")?;
    fs::write(root.join("notes.txt"), "visible")?;
    std::os::unix::fs::symlink(tmp.path().join("private.txt"), root.join("alias.txt"))?;
    let mut turn = new_turn(&root, "http://localhost:1/v1", "local", true);
    // Invalid Write paths must fail even without the interactive approval step.
    turn.permission_mode = PermissionMode::FullAccess;
    let (sender, _rx) = async_channel::bounded(20);
    let worker = Worker {
        job: Arc::default(),
        sender,
        turn,
    };
    for rel in [
        "../private.txt",
        "alias.txt",
        ".hidden",
        "private.key",
        "external_1/notes.txt",
    ] {
        let tool = Tool::parse("Read", &json!({"file_path":rel}).to_string(), &[])?;
        assert!(worker.invoke(&tool).is_err());
    }
    for rel in [
        ".git/config",
        "external_1/abc.tex",
        "secret.pem",
        "report.pdf",
        "template.docx",
    ] {
        let tool = Tool::parse(
            "Write",
            &json!({"file_path":rel,"content":"test"}).to_string(),
            &[],
        )?;
        assert!(worker.invoke(&tool).is_err());
    }
    let out = worker
        .shell("cat notes.txt; cat ../private.txt; cat alias.txt; echo test > unwanted.txt")?;
    ensure!(out.contains("visible"), "Shell failed: {out}");
    assert!(!out.contains("NOT AUTHORIZED"));
    assert!(!root.join("unwanted.txt").exists());
    Ok(())
}

#[test]
fn page_images_reach_both_model_protocols() -> Result<()> {
    let (_server, base) = fixture()?;
    let dir = tempfile::tempdir()?;
    let pdf = crate::reader::tests::sample_pdf("tttsittttttt");
    fs::write(dir.path().join("document.pdf"), pdf)?;
    for responses in [true, false] {
        let (_running, rx) = start(new_turn(dir.path(), &base, "pdf", responses), None);
        let mut reads = 0;
        loop {
            match rx.recv_blocking()? {
                Event::Action(name, detail) => {
                    reads += 1;
                    assert!(name.starts_with("Read  document.pdf"));
                    assert!(detail.contains("Page 3 of 12"), "{detail}");
                    assert!(detail.contains("Page 5 of 12"));
                    assert!(!detail.contains("Page 6 of 12"));
                    assert!(!detail.contains("base64,"));
                }
                Event::Text(_) | Event::Usage(..) | Event::Activity(_) => (),
                Event::End(outcome) => {
                    outcome?;
                    break;
                }
                _ => bail!("Unexpected side effect reading a PDF"),
            }
        }
        assert_eq!(reads, 1);
    }
    Ok(())
}

#[test]
fn one_selected_crop_reaches_both_protocols_and_image_rejection_is_actionable() -> Result<()> {
    use crate::{
        conversation::{Attachment, Transcription},
        pdf,
    };
    let (_server, base) = fixture()?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("main.tex");
    fs::write(&file, "Original manuscript")?;
    let png = pdf::capture_page(
        &crate::reader::tests::sample_pdf("b"),
        0,
        pdf::Region::between((45., 30.), (260., 150.)),
    )?;
    let math = pdf::capture_page(
        &crate::reader::tests::sample_pdf("e"),
        0,
        pdf::Region::between((45., 30.), (260., 150.)),
    )?;
    for responses in [true, false] {
        for (model, intent, crop) in [
            ("table-image", Transcription::Table, &png),
            ("equation-image", Transcription::Equation, &math),
            ("status-415", Transcription::Equation, &math),
        ] {
            let mut turn = new_turn(dir.path(), &base, model, responses);
            turn.permission_mode = PermissionMode::ReadOnly;
            turn.allowed = vec!["request_user_input".into()];
            let user = &mut turn.transcript.messages[0];
            user.context.push(Attachment::image("Page 1".into(), crop)?);
            user.text = intent.prompt().into();
            let (_running, rx) = start(turn, None);
            let mut answer = String::new();
            loop {
                match rx.recv_blocking()? {
                    Event::Text(s) => answer.push_str(&s),
                    Event::Usage(..) => (),
                    Event::End(result) => {
                        if model == "status-415" {
                            let message = result.unwrap_err().to_string();
                            assert!(
                                message.contains("support image input")
                                    && !message.contains("secret")
                            );
                        } else {
                            result?;
                            match intent {
                                Transcription::Table => assert!(
                                    answer.contains(r"\begin{tabular}") && answer.contains("42")
                                ),
                                Transcription::Equation => assert!(
                                    answer.contains(r"\begin{aligned}")
                                        && answer.matches("&=").count() == 2
                                        && answer.contains("% uncertain")
                                ),
                            }
                        }
                        break;
                    }
                    _ => bail!("Unexpected side effect for image transcription"),
                }
            }
            assert_eq!(fs::read_to_string(&file)?, "Original manuscript");
        }
    }
    Ok(())
}

#[test]
fn literature_review_scopes_the_question_and_traces_pdf_evidence() -> Result<()> {
    use crate::conversation::{
        Attachment,
        research::{Builtin, fixtures},
    };
    let (_server, base) = fixture()?;
    let project = tempfile::tempdir()?;
    let root = project.path();
    fixtures::papers(root)?;
    fs::write(root.join("unselected.txt"), "private notes")?;
    let task = Builtin::Literature;
    for responses in [true, false] {
        let mut turn = new_turn(root, &base, "literature", responses);
        turn.allowed = task.tools();
        turn.permission_mode = task.permission(PermissionMode::FullAccess);
        turn.transcript.messages[0].text = "Do not replay earlier material".into();
        let mut m = Message::new(Role::User, "Does feedback improve recall?");
        m.context.push(task.pin());
        for file in ["alfa.pdf", "beta.pdf"] {
            m.context
                .push(Attachment::file(file.into(), &root.join(file), Some(file))?);
        }
        m.context.push(Attachment::unreadable("damaged.pdf".into()));
        task.validate(&m.context, &m.text)?;
        turn.transcript.messages.push(m);
        let (sender, _rx) = async_channel::unbounded();
        let worker = Worker {
            turn,
            sender,
            job: Arc::default(),
        };
        let tool = Tool::parse(
            "Read",
            r#"{"file_path":"unselected.txt"}"#,
            &worker.turn.allowed,
        )?;
        assert!(
            worker
                .invoke(&tool)
                .unwrap_err()
                .to_string()
                .contains("outside")
        );
        let (_running, rx) = start(worker.turn, None);
        let mut text = String::new();
        loop {
            match rx.recv_blocking()? {
                Event::Text(chunk) => text.push_str(&chunk),
                Event::Usage(..) => (),
                Event::End(result) => {
                    result?;
                    break;
                }
                _ => bail!("Unexpected action during synthesis"),
            }
        }
        for expected in [
            "trial, p. 1",
            "beta, p. 2",
            "12 points",
            "six months",
            "damaged.pdf",
        ] {
            assert!(text.contains(expected), "{text}");
        }
    }
    Ok(())
}

#[test]
fn citation_verification_distinguishes_four_controlled_claims() -> Result<()> {
    use crate::conversation::research::{Builtin, fixtures, verification};
    let (_server, base) = fixture()?;
    let project = tempfile::tempdir()?;
    let root = project.path();
    fixtures::papers(root)?;
    let task = Builtin::Verification;
    let inventory = project::scan(root)?;
    let papers = verification::resolve(
        root,
        &inventory,
        Default::default(),
        &["trial".into()],
        &HashSet::new(),
    )?;
    assert_eq!(papers.len(), 1);
    assert_eq!(papers[0].project_file.as_deref(), Some("alfa.pdf"));
    for (claim, expected) in [
        ("Feedback improved recall by 12 points", "Supported"),
        (
            "Feedback improved recall at every campus",
            "Partially supported",
        ),
        ("Recall fell by 12 points", "Contradicted"),
        ("Feedback improved recall for a decade", "Unverifiable"),
    ] {
        for responses in [true, false] {
            let mut turn = new_turn(root, &base, "verification", responses);
            turn.allowed = task.tools();
            turn.permission_mode = task.permission(PermissionMode::FullAccess);
            let m = &mut turn.transcript.messages[0];
            m.text = format!(r"{claim} \cite{{trial}}.");
            let mut skill = task.pin();
            skill.resolved = Some(verification::keys(&m.text));
            m.context.push(skill);
            m.context.extend(papers.clone());
            task.validate(&m.context, &m.text)?;
            assert!(verification::gap(&m.context).is_none());
            let (_running, rx) = start(turn, None);
            let mut text = String::new();
            loop {
                match rx.recv_blocking()? {
                    Event::Text(chunk) => text.push_str(&chunk),
                    Event::Usage(..) => (),
                    Event::End(result) => {
                        result?;
                        break;
                    }
                    _ => bail!("Unexpected action during verification"),
                }
            }
            assert!(
                text.starts_with(expected) && text.contains("[trial, alfa.pdf, p. 1]"),
                "{text}"
            );
        }
    }
    Ok(())
}

#[test]
fn advisory_review_limits_evidence_and_makes_no_project_writes() -> Result<()> {
    use crate::conversation::research::{Builtin, reviewer};
    let (_server, base) = fixture()?;
    let d = tempfile::tempdir()?;
    let full = format!("{}\nprivate appendix", reviewer::SAMPLE);
    fs::write(d.path().join("main.tex"), &full)?;
    let skill = Builtin::Reviewer;
    assert!(skill.validate(&[skill.pin()], skill.prompt()).is_err());
    for responses in [true, false] {
        let mut turn = new_turn(d.path(), &base, "reviewer", responses);
        turn.allowed = skill.tools();
        turn.permission_mode = skill.permission(PermissionMode::FullAccess);
        let m = &mut turn.transcript.messages[0];
        m.text = skill.prompt().into();
        m.context.push(skill.pin());
        m.context.push(reviewer::manuscript(
            "@main.tex:1:1-6:55".into(),
            reviewer::SAMPLE.into(),
        ));
        skill.validate(&m.context, &m.text)?;
        assert!(Tool::parse("Edit", "{}", &turn.allowed).is_err());
        let (_running, rx) = start(turn, None);
        let mut answer = String::new();
        loop {
            match rx.recv_blocking()? {
                Event::Text(chunk) => answer.push_str(&chunk),
                Event::Usage(..) => (),
                Event::End(result) => {
                    result?;
                    break;
                }
                _ => bail!("Unexpected side effect during review"),
            }
        }
        for term in [
            "High priority",
            "Conclusion, line 6",
            "unsupported",
            "Restrict the conclusion",
            "Limitations",
        ] {
            assert!(answer.contains(term), "{answer}");
        }
        assert_eq!(fs::read_dir(d.path())?.count(), 1);
        assert_eq!(fs::read_to_string(d.path().join("main.tex"))?, full);
    }
    Ok(())
}

#[test]
fn latex_hook_reports_a_failed_edit_then_its_repair() -> Result<()> {
    let (_server, base) = fixture()?;
    for responses in [true, false] {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let source =
            "\\documentclass{article}\n\\begin{document}\nStarting content\n\\end{document}\n";
        fs::write(root.join("main.tex"), source)?;
        let mut turn = new_turn(&root, &base, "repair", responses);
        turn.allowed = vec!["Read".into(), "Edit".into()];
        let (_running, rx) = start(turn, None);
        let mut review = Review::default();
        let mut checks = 0;
        let mut diagnoses = vec![];
        loop {
            match rx.recv_blocking()? {
                Event::Action(name, detail) => {
                    ensure!(!detail.starts_with("Error:"), "{name}: {detail}");
                    if name.starts_with("LaTeX check") {
                        diagnoses.push(serde_json::from_str::<Value>(&detail)?);
                    }
                }
                Event::Text(_) | Event::Usage(..) | Event::Activity(_) => (),
                Event::Input(_) => bail!("Unexpected question during repair"),
                Event::Citations { .. } => bail!("Unexpected web citations during repair"),
                Event::Approval(q) => {
                    assert!(
                        matches!(q.action, ApprovalAction::Edit(diff) if diff.path == "main.tex")
                    );
                    q.reply.send(true).unwrap();
                }
                Event::Change(p, _, tx) => tx.send(review.apply(&root, p)).unwrap(),
                Event::AfterEdits(tx, _) => {
                    checks += 1;
                    let report = check_latex(&root, checks);
                    assert!(report.current(&root)?);
                    assert_eq!(report.pdf.is_some(), checks == 2, "{:?}", report.issues);
                    if checks == 1 {
                        assert!(
                            report
                                .issues
                                .iter()
                                .any(|d| d.severity == "error" && d.line == Some(3))
                        );
                        assert!(!root.join("main.pdf").exists());
                    }
                    tx.send(Ok(report)).ok();
                }
                Event::End(outcome) => {
                    outcome?;
                    break;
                }
            }
        }
        assert_eq!(checks, 2);
        assert_eq!(diagnoses.len(), 2);
        assert_eq!(diagnoses[0]["success"], false);
        assert_eq!(diagnoses[1]["success"], true);
        assert_eq!(diagnoses[1]["pdf"], "main.pdf");
        assert_eq!(
            fs::read_to_string(root.join("main.tex"))?,
            source.replace("Starting content", "Fixed by Prism")
        );
        assert!(root.join("main.pdf").is_file());
        review.resolve(&root, "main.tex", None, false)?;
        assert_eq!(fs::read_to_string(root.join("main.tex"))?, source);
    }
    Ok(())
}

#[test]
fn failed_or_redirected_requests_do_not_disclose_service_text() -> Result<()> {
    let (_server, base) = fixture()?;
    let dir = tempfile::tempdir()?;
    for (name, expected) in [
        ("status-307", "307"),
        ("status-401", "Authentication"),
        ("status-429", "limit"),
        ("status-500", "500"),
        ("incomplete", "closed"),
    ] {
        let (_running, rx) = start(new_turn(dir.path(), &base, name, true), None);
        loop {
            match rx.recv_blocking()? {
                Event::Text(_) | Event::Usage(..) => (),
                Event::End(outcome) => {
                    let message = outcome.unwrap_err().to_string();
                    assert!(!message.contains("local-test-secret"));
                    assert!(message.contains(expected), "{name}: {message}");
                    break;
                }
                _ => bail!("Unexpected side effect after failed model call"),
            }
        }
    }
    Ok(())
}

#[test]
fn edit_requires_a_current_source_read_and_review_preserves_undo() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let path = root.join("main.tex");
    let original = format!("alpha\n{}", "test\n".repeat(2000));
    fs::write(&path, &original)?;
    let (sender, rx) = async_channel::unbounded();
    let turn = new_turn(root, "http://localhost:1/v1", "local", true);
    let worker = Worker {
        turn,
        sender,
        job: Arc::default(),
    };
    let edit = Tool::parse(
        "Edit",
        r#"{"file_path":"main.tex","old_string":"alpha","new_string":"beta"}"#,
        &[],
    )?;
    let write = Tool::parse("Write", r#"{"file_path":"main.tex","content":"oops"}"#, &[])?;
    let read = Tool::parse(
        "Read",
        r#"{"file_path":"main.tex","offset":0,"limit":1}"#,
        &[],
    )?;
    let truncated = Tool::parse(
        "Read",
        r#"{"file_path":"main.tex","offset":0,"limit":0}"#,
        &[],
    )?;
    let invalid = Tool::parse("Read", r#"{"file_path":"main.tex","pages":"1"}"#, &[])?;
    let task = std::thread::spawn(move || {
        let mut review = Review::default();
        let mut approvals = 0;
        while let Ok(event) = rx.recv_blocking() {
            match event {
                Event::Approval(q) => {
                    approvals += 1;
                    q.reply.send(true).unwrap();
                }
                Event::Change(p, _, tx) => tx.send(review.apply(tmp.path(), p)).unwrap(),
                _ => (),
            }
        }
        (review, tmp, approvals)
    });
    for tool in [&edit, &write] {
        assert!(
            worker
                .invoke(tool)
                .unwrap_err()
                .to_string()
                .contains("Read")
        );
    }
    assert!(worker.invoke(&invalid).is_err());
    assert!(worker.invoke(&truncated)?.partial);
    assert!(worker.invoke(&edit).is_err());
    assert!(!worker.invoke(&read)?.partial);
    fs::write(&path, format!("{original}author\n"))?;
    assert!(
        worker
            .invoke(&edit)
            .unwrap_err()
            .to_string()
            .contains("changed")
    );
    assert!(worker.invoke(&write).is_err());
    worker.invoke(&read)?;
    let archived = serde_json::to_string(&worker.turn.transcript)?;
    assert!(
        serde_json::from_str::<Conversation>(&archived)?
            .observed
            .lock()
            .unwrap()
            .is_empty()
    );
    let result = worker.invoke(&edit)?;
    assert!(result.summary().contains("Replacements: 1"));
    let another = Tool::parse(
        "Edit",
        r#"{"file_path":"main.tex","old_string":"test","new_string":"t","replace_all":true}"#,
        &[],
    )?;
    assert!(
        worker
            .invoke(&another)?
            .summary()
            .contains("Replacements: 2000")
    );
    drop(worker);
    let (mut review, tmp, approvals) = task.join().unwrap();
    assert_eq!(approvals, 2, "Only valid proposals should ask for approval");
    assert_eq!(review.files.len(), 1);
    assert_eq!(
        fs::read_to_string(&path)?,
        format!("beta\n{}author\n", "t\n".repeat(2000))
    );
    review.resolve(tmp.path(), "main.tex", None, false)?;
    assert_eq!(fs::read_to_string(path)?, format!("{original}author\n"));
    Ok(())
}

#[test]
fn fresh_tool_read_cannot_authorize_an_outdated_or_out_of_scope_rewrite() -> Result<()> {
    use crate::conversation::passage::{Intent, Passage};
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let file = root.join("main.tex");
    let text = "Begin\nIt works $x$.\nEnd";
    let mut turn = new_turn(root, "http://localhost:1/v1", "local", true);
    turn.transcript.messages[0].context.push(Passage::pin(
        "@main.tex".into(),
        "main.tex",
        text,
        6..text.len() - 4,
        Intent::Revise,
    )?);
    let (sender, rx) = async_channel::unbounded();
    let worker = Worker {
        turn,
        sender,
        job: Arc::default(),
    };
    let read = Tool::parse("Read", r#"{"file_path":"main.tex"}"#, &[])?;
    let edit = |old: &str, new: &str| {
        Tool::Edit(tools::Edit {
            file_path: "main.tex".into(),
            old_string: old.into(),
            new_string: new.into(),
            replace_all: None,
        })
    };
    let valid = edit("It works", "The method works");
    let t = std::thread::spawn(move || {
        let mut review = Review::default();
        let mut approvals = 0;
        while let Ok(event) = rx.recv_blocking() {
            match event {
                Event::Approval(approval) => {
                    approvals += 1;
                    approval.reply.send(true).unwrap();
                }
                Event::Change(p, _, tx) => tx.send(review.apply(tmp.path(), p)).unwrap(),
                _ => (),
            }
        }
        (approvals, review, tmp)
    });
    fs::write(&file, format!("{text}!"))?;
    worker.invoke(&read)?;
    assert!(
        worker
            .invoke(&valid)
            .unwrap_err()
            .to_string()
            .contains("since selection")
    );
    fs::write(&file, text)?;
    worker.invoke(&read)?;
    assert!(worker.invoke(&edit("End", "Done")).is_err());
    assert!(worker.invoke(&edit("$x$", "$y$")).is_err());
    worker.invoke(&valid)?;
    assert!(worker.invoke(&edit("method", "test")).is_err());
    drop(worker);
    let (approvals, mut review, tmp) = t.join().unwrap();
    assert_eq!(approvals, 1);
    assert_eq!(fs::read_to_string(&file)?, text.replace("It", "The method"));
    review.resolve(tmp.path(), "main.tex", None, false)?;
    assert_eq!(fs::read_to_string(file)?, text);
    Ok(())
}

#[test]
fn turn_snapshot_rejects_stale_errors_even_if_a_pdf_exists() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let path = root.join("main.tex");
    fs::write(
        &path,
        "\\documentclass{article}\n\\begin{document}\n\\badprismcommand\n\\end{document}\n",
    )?;
    fs::write(root.join("main.pdf"), "older preview")?;
    let mut turn = new_turn(root, "http://localhost:1/v1", "local", true);
    turn.latex = Some(check_latex(root, 1));
    let snapshot = context::snapshot(&turn)?;
    assert_eq!(snapshot["latex_check"]["success"], false);
    assert!(
        snapshot["latex_check"]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["line"] == 3)
    );
    turn.allowed = vec!["Glob".into()];
    assert!(context::snapshot(&turn)?["latex_check"].is_null());
    turn.allowed.clear();
    fs::write(
        &path,
        "\\documentclass{article}\n\\begin{document}Fixed\\end{document}\n",
    )?;
    assert!(context::snapshot(&turn)?["latex_check"].is_null());
    turn.latex = Some(check_latex(root, 2));
    assert_eq!(context::snapshot(&turn)?["latex_check"]["success"], true);
    Ok(())
}

#[test]
fn cached_latex_error_identifies_the_unopened_chapter() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("chapters"))?;
    fs::write(
        root.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\n\\input{chapters/appendix}\n\\end{document}\n",
    )?;
    let chapter = root.join("chapters/appendix.tex");
    fs::write(&chapter, "First line\n\\badprismcommand\n")?;
    let mut turn = new_turn(root, "http://localhost:1/v1", "local", true);
    turn.latex = Some(check_latex(root, 1));
    let map = context::snapshot(&turn)?;
    let report = &map["latex_check"];
    assert_eq!(report["main"], "main.tex");
    assert_eq!(report["errors"], 1, "{report}");
    let issue = &report["diagnostics"][0];
    assert_eq!(issue["file"], "chapters/appendix.tex", "{report}");
    assert_eq!(issue["line"], 2);
    assert!(
        issue["context"]
            .as_str()
            .unwrap()
            .contains("badprismcommand")
    );
    fs::write(chapter, "First line\nCorrected text\n")?;
    assert!(context::snapshot(&turn)?["latex_check"].is_null());
    Ok(())
}

#[test]
fn revoking_one_shared_folder_updates_reads_and_searches_for_the_next_turn() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("project");
    fs::create_dir(&root)?;
    let mut turn = new_turn(&root, "http://localhost:1/v1", "local", true);
    for name in ["Poems", "Essays", "Sources"] {
        let folder = tmp.path().join(name);
        fs::create_dir(&folder)?;
        fs::write(folder.join("notes.txt"), format!("Reading list for {name}"))?;
        turn.extra_dirs.link(&root, &folder, true)?;
    }
    turn.extra_dirs.remove(1);
    let (sender, _rx) = async_channel::unbounded();
    let worker = Worker {
        turn,
        job: Arc::default(),
        sender,
    };
    let run =
        |name, args: serde_json::Value| worker.invoke(&Tool::parse(name, &args.to_string(), &[])?);
    assert!(run("Read", json!({"file_path":"external_2/notes.txt"})).is_err());
    assert!(
        run("Read", json!({"file_path":"external_3/notes.txt"}))?
            .summary()
            .contains("Sources")
    );
    for result in [
        run("Glob", json!({"pattern":"**/*.txt"}))?,
        run("Grep", json!({"pattern":"Reading list"}))?,
    ] {
        let text = result.summary();
        assert!(text.contains("external_1/notes.txt") && text.contains("external_3/notes.txt"));
        assert!(!text.contains("external_2/") && !text.contains("Essays"));
    }
    Ok(())
}

#[test]
fn ordered_parallel_reads_observe_the_edit_before_one_latex_check() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("project");
    let outside = tmp.path().join("supplement");
    fs::create_dir(&root)?;
    fs::create_dir(&outside)?;
    fs::write(root.join("main.tex"), "one one\n")?;
    fs::write(outside.join("note.txt"), "Reference")?;
    let mut turn = new_turn(&root, "http://localhost:1/v1", "local", true);
    turn.extra_dirs.link(&root, &outside, true)?;
    let (sender, rx) = async_channel::unbounded();
    let worker = Worker {
        turn,
        job: Arc::default(),
        sender,
    };
    let task = std::thread::spawn(move || {
        let calls=[
            ("Read",json!({"file_path":"main.tex"})),
            ("Grep",json!({"pattern":"one"})),
            ("Read",json!({"file_path":"external_1/note.txt"})),
            ("Edit",json!({"file_path":"main.tex","old_string":"one","new_string":"two","replace_all":true})),
            ("Read",json!({"file_path":"main.tex"})),
            ("Grep",json!({"pattern":"two"})),
            ("Write",json!({"file_path":"chapter.tex","content":"Chapter two\n"})),
            ("Write",json!({"file_path":"notes.md","content":"Note\n"})),
        ].into_iter().enumerate().map(|(i,(name,args))|stream::Call{id:i.to_string(),name:name.into(),args:args.to_string()}).collect::<Vec<_>>();
        worker.execute(&calls, &mut latex::Hook::default(), |_| unreachable!())
    });
    let mut review = Review::default();
    let mut builds = 0;
    let mut actions = vec![];
    while let Ok(event) = rx.recv_blocking() {
        match event {
            Event::Approval(q) => {
                assert!(matches!(q.action, ApprovalAction::Edit(diff)
                    if matches!(diff.path.as_str(), "main.tex" | "chapter.tex" | "notes.md")));
                q.reply.send(true).unwrap();
            }
            Event::Change(p, _, tx) => tx.send(review.apply(&root, p)).unwrap(),
            Event::Action(name, _) => actions.push(name),
            Event::Activity(_) => (),
            Event::AfterEdits(tx, _) => {
                builds += 1;
                assert_eq!(fs::read_to_string(root.join("main.tex"))?, "two two\n");
                assert!(root.join("chapter.tex").is_file() && root.join("notes.md").is_file());
                let _ = tx.send(Ok(compiler::Report {
                    id: builds,
                    tex: "main.tex".into(),
                    issues: vec![],
                    elapsed: Duration::ZERO,
                    pdf: Some("main.pdf".into()),
                    stamp: None,
                }));
            }
            _ => bail!("Unexpected side effect"),
        }
    }
    let results = task.join().unwrap()?;
    assert_eq!(results.len(), 8);
    assert_eq!(actions.len(), 9);
    assert_eq!(actions[8], "LaTeX check  main.tex");
    assert!(actions[2].starts_with("Read  external_1/note.txt"));
    assert!(results[0].summary().contains("one one"));
    assert!(results[1].summary().contains("main.tex:1: one one"));
    assert!(results[2].summary().contains("Reference"));
    assert!(results[3].summary().contains("Replacements: 2"));
    assert!(results[4].summary().contains("two two"));
    assert!(results[5].summary().contains("main.tex:1: two two"));
    assert_eq!(builds, 1);
    assert!(!results[3].summary().contains("build_id"));
    assert!(results[6].summary().contains("\"success\":true"));
    assert!(results[6].summary().contains("\"build_id\":1"));
    assert!(!results[7].summary().contains("build_id"));
    Ok(())
}

#[test]
fn hook_discards_a_report_superseded_while_waiting() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\n\\badprismcommand\n\\end{document}\n",
    )?;
    let failed = check_latex(root, 1);
    assert!(failed.pdf.is_none() && failed.current(root)?);
    let (sender, rx) = async_channel::unbounded();
    let worker = Worker {
        turn: new_turn(root, "http://localhost:1/v1", "local", true),
        job: Arc::default(),
        sender,
    };
    let task = std::thread::spawn(move || -> Result<String> {
        let mut output = Output::text("Edited main.tex");
        latex::Hook::default().after_edits(&worker, &mut output)?;
        Ok(output.summary())
    });
    assert!(matches!(rx.recv_blocking()?, Event::Activity(_)));
    let Event::AfterEdits(tx, _) = rx.recv_blocking()? else {
        bail!("Expected a LaTeX check")
    };
    fs::write(root.join("main.tex"), "Newer text from the author")?;
    tx.send(Ok(failed)).ok();
    let result = task.join().unwrap()?;
    assert!(result.contains("Discarded the outdated result"));
    assert!(!result.contains("badprismcommand") && !result.contains("diagnostics"));
    assert!(matches!(rx.recv_blocking()?, Event::Action(_, msg) if msg.starts_with("Error:")));
    Ok(())
}

#[test]
fn linked_code_is_filtered_in_discovery_and_reads() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let base = tmp.path().canonicalize()?;
    let paper = base.join("paper");
    let repo = base.join("source");
    fs::create_dir(&paper)?;
    fs::create_dir_all(repo.join("src"))?;
    fs::write(repo.join(".gitignore"), "generated.py\n")?;
    fs::write(repo.join("src/.gitignore"), "scratch.cpp\n")?;
    let blocked = [
        ".env",
        "credentials.txt",
        "priv.key",
        "generated.py",
        "src/scratch.cpp",
        "build/a.rs",
        "node_modules/x.ts",
        "target/x.rs",
        "secret.py",
    ];
    for path in blocked {
        let path = repo.join(path);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, "PRIVATE")?;
    }
    fs::write(repo.join("secret.py"), "password = 'PRIVATE_FAKE_VALUE'")?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(repo.join("secret.py"), repo.join("alias.py"))?;
    for path in ["src/net.py", "src/net.rs", "src/net.cpp"] {
        fs::write(repo.join(path), "known_model")?;
    }
    let mut turn = new_turn(&paper, "http://localhost:1/v1", "local", true);
    turn.permission_mode = PermissionMode::FullAccess;
    turn.extra_dirs.link(&paper, &repo, false)?;
    let (sender, _rx) = async_channel::unbounded();
    let worker = Worker {
        turn,
        job: Arc::default(),
        sender,
    };
    let run = |name, args: Value| worker.invoke(&Tool::parse(name, &args.to_string(), &[])?);
    let list = run("Glob", json!({"pattern":"external_1/**/*"}))?.summary();
    let hits = run("Grep", json!({"pattern":"known_model|PRIVATE"}))?.summary();
    for path in blocked.into_iter().chain(["alias.py", "../paper/main.tex"]) {
        assert!(!list.contains(path), "{list}");
        assert!(
            run("Read", json!({"file_path":format!("external_1/{path}")})).is_err(),
            "{path}"
        );
    }
    assert!(!hits.contains("PRIVATE"));
    for path in ["src/net.py", "src/net.rs", "src/net.cpp"] {
        assert!(list.contains(path) && hits.contains(path), "{list}\n{hits}");
    }
    let file = "external_1/src/net.py";
    assert!(
        run("Read", json!({"file_path":file}))?
            .summary()
            .contains("known_model")
    );
    fs::write(repo.join("src/net.py"), "latest")?;
    assert!(
        run("Read", json!({"file_path":file}))?
            .summary()
            .contains("latest")
    );
    assert!(
        run(
            "Edit",
            json!({"file_path":file,"old_string":"latest","new_string":"changed"})
        )
        .is_err()
    );
    assert!(run("Write", json!({"file_path":file,"content":"changed"})).is_err());
    assert_eq!(fs::read_to_string(repo.join("src/net.py"))?, "latest");
    Ok(())
}

#[cfg(unix)]
#[test]
fn linked_shell_requires_approval_even_in_full_access() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let base = tmp.path().canonicalize()?;
    let paper = base.join("paper");
    let repo = base.join("project code");
    fs::create_dir(&paper)?;
    fs::create_dir(&repo)?;
    fs::write(paper.join("main.tex"), "paper_data\n")?;
    fs::write(repo.join("model.py"), "model_data\n")?;
    fs::write(repo.join(".gitignore"), "ignore.py\n")?;
    fs::write(repo.join("ignore.py"), "private_data")?;
    let mut turn = new_turn(&paper, "http://localhost:1/v1", "local", true);
    turn.permission_mode = PermissionMode::FullAccess;
    turn.extra_dirs.link(&paper, &repo, false)?;
    let (sender, rx) = async_channel::unbounded();
    let worker = Worker {
        turn,
        job: Arc::default(),
        sender,
    };
    let command = format!(
        r#"cat "$PRISM_PROJECT/main.tex"
find "$PRISM_EXTERNAL_1" -name '*.py'
grep 'model_data' "$PRISM_EXTERNAL_1/model.py"
wc -l "$PRISM_EXTERNAL_1/model.py"
cat "$PRISM_EXTERNAL_1/ignore.py" 2>/dev/null || :
cat "{}/ignore.py" 2>/dev/null || :
if echo bad > "$PRISM_EXTERNAL_1/model.py" || rm "$PRISM_EXTERNAL_1/model.py" || touch "$PRISM_PROJECT/changed"; then echo writable; fi"#,
        repo.display()
    );
    let task = std::thread::spawn(move || {
        let tool = Tool::parse("Bash", &json!({"command":command}).to_string(), &[])?;
        Ok::<_, anyhow::Error>(worker.invoke(&tool)?.summary())
    });
    let Event::Approval(request) = rx.recv_blocking()? else {
        bail!("Expected shell approval")
    };
    assert!(matches!(request.action, ApprovalAction::Shell(_)));
    request.reply.send(true).unwrap();
    let output = task.join().unwrap()?;
    assert!(
        output.contains("model_data")
            && output.contains("paper_data")
            && !output.contains("private_data")
            && !output.contains("writable"),
        "{output}"
    );
    assert!(!paper.join("changed").exists());
    assert_eq!(fs::read_to_string(repo.join("model.py"))?, "model_data\n");
    Ok(())
}
