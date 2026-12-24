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
        transcript,
        extra_dirs: vec![],
        allowed: vec![],
    }
}

#[test]
fn runtime_check_accepts_platform_tool_registry() -> Result<()> {
    check_runtime()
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
        let (_job, rx) = start(new_turn(root, &base, "fixture", responses));
        let mut review = Review::default();
        let mut text = String::new();
        let mut usage = 0;
        let mut changes = 0;
        let mut compiled = 0;
        loop {
            match rx.recv_blocking()? {
                Event::Text(delta) => text.push_str(&delta),
                Event::Action(_, detail) => ensure!(!detail.starts_with("Error:"), "{detail}"),
                Event::Usage(tokens, _) => usage = tokens,
                Event::Question(q) => {
                    let index = usize::from(q.kind == QuestionKind::Shell);
                    q.answer.send(q.choices[index].clone()).unwrap();
                }
                Event::Change(p, tx) => {
                    changes += 1;
                    tx.send(review.apply(root, p)).unwrap();
                }
                Event::Build(BuildMode::Compile, tx) => {
                    compiled += 1;
                    let (log, _rx) = async_channel::unbounded();
                    let result = compiler::compile(root, "main.tex", &false.into(), &log, false)?;
                    tx.send(Ok(Some(compiler::Report {
                        id: compiled,
                        tex: result.tex,
                        elapsed: result.elapsed,
                        issues: Vec::new(),
                        artifact: Some(compiler::Artifact {
                            name: result.pdf,
                            data: Arc::new(result.data),
                            stamp: result.stamp,
                        }),
                    })))
                    .ok();
                }
                Event::Build(..) => bail!("Unexpected request for previous build"),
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
        let (_next, rx) = start(turn);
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
fn interrupt_stalled_http_request() -> Result<()> {
    let (_server, base) = fixture()?;
    let dir = tempfile::tempdir()?;
    let turn = new_turn(dir.path(), &base, "cancel", true);
    let (job, rx) = start(turn);
    std::thread::sleep(Duration::from_millis(1300));
    let start_time = std::time::Instant::now();
    job.cancel();
    assert!(matches!(rx.recv_blocking()?, Event::End(Err(_))));
    assert!(start_time.elapsed() < Duration::from_secs(5));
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
    let turn = new_turn(&root, "http://localhost:1/v1", "local", true);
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
        let (_running, rx) = start(new_turn(dir.path(), &base, "pdf", responses));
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
                Event::Text(_) | Event::Usage(..) => (),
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
fn compile_diagnose_repair_and_export() -> Result<()> {
    let (_server, base) = fixture()?;
    for responses in [true, false] {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let source =
            "\\documentclass{article}\n\\begin{document}\nStarting content\n\\end{document}\n";
        fs::write(root.join("main.tex"), source)?;
        fs::create_dir(root.join("exports"))?;
        let export = root.join("exports/proof.pdf");
        fs::write(&export, b"protected")?;
        let (_running, rx) = start(new_turn(&root, &base, "repair", responses));
        let mut review = Review::default();
        let mut report = None;
        let mut compiles = 0;
        let mut prompts = 0;
        let mut diagnoses = 0;
        loop {
            match rx.recv_blocking()? {
                Event::Action(name, detail) => {
                    ensure!(!detail.starts_with("Error:"), "{name}: {detail}");
                    if name.starts_with("ReadCompileErrors") {
                        diagnoses += 1;
                        assert!(detail.contains("main.tex"), "{detail}");
                    }
                }
                Event::Text(_) | Event::Usage(..) => (),
                Event::Question(q) => {
                    prompts += 1;
                    assert_eq!(q.kind, QuestionKind::Overwrite);
                    assert_eq!(q.text, "exports/proof.pdf");
                    assert_eq!(fs::read(&export)?, b"protected");
                    q.answer.send("Overwrite".into()).unwrap();
                }
                Event::Change(p, tx) => tx.send(review.apply(&root, p)).unwrap(),
                Event::Build(mode, tx) => {
                    if matches!(mode, BuildMode::Compile) {
                        compiles += 1;
                        let (log, rx) = async_channel::unbounded();
                        let result =
                            compiler::compile(&root, "main.tex", &false.into(), &log, false);
                        let mut lines = std::iter::from_fn(|| rx.try_recv().ok())
                            .filter_map(|m| {
                                if let compiler::Message::Line(s) = m {
                                    Some(s)
                                } else {
                                    None
                                }
                            })
                            .collect::<Vec<_>>();
                        if let Err(err) = &result {
                            lines.push(format!("Error: {err:#}"));
                        }
                        assert_eq!(result.is_ok(), compiles == 2, "{lines:?}");
                        let issues = compiler::diagnostics(&lines);
                        if compiles == 1 {
                            assert!(
                                issues
                                    .iter()
                                    .any(|d| d.severity == "error" && d.line == Some(3)),
                                "{issues:?}"
                            );
                            assert!(!root.join("main.pdf").exists());
                        }
                        report = Some(compiler::Report {
                            id: compiles,
                            tex: "main.tex".into(),
                            elapsed: Duration::ZERO,
                            issues,
                            artifact: result.ok().map(|b| compiler::Artifact {
                                name: b.pdf,
                                data: Arc::new(b.data),
                                stamp: b.stamp,
                            }),
                        });
                    }
                    let _ = tx.send(Ok(report.clone()));
                }
                Event::End(outcome) => {
                    outcome?;
                    break;
                }
            }
        }
        assert_eq!(compiles, 2);
        assert_eq!(diagnoses, 2);
        assert_eq!(prompts, 1);
        assert_eq!(
            fs::read_to_string(root.join("main.tex"))?,
            source.replace("Starting content", "Fixed by Prism")
        );
        assert_eq!(fs::read(&export)?, fs::read(root.join("main.pdf"))?);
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
        let (_running, rx) = start(new_turn(dir.path(), &base, name, true));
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
        r#"{"file_path":"main.tex","offset":1,"limit":1}"#,
        &[],
    )?;
    let truncated = Tool::parse("Read", r#"{"file_path":"main.tex"}"#, &[])?;
    let invalid = Tool::parse("Read", r#"{"file_path":"main.tex","pages":"1"}"#, &[])?;
    let task = std::thread::spawn(move || {
        let mut review = Review::default();
        while let Ok(event) = rx.recv_blocking() {
            if let Event::Change(p, tx) = event {
                tx.send(review.apply(tmp.path(), p)).unwrap();
            }
        }
        (review, tmp)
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
    let (mut review, tmp) = task.join().unwrap();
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
fn export_rejects_unsafe_paths_declines_and_stale_builds() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    let source = root.join("main.tex");
    fs::write(
        &source,
        "\\documentclass{article}\n\\begin{document}Old\\end{document}\n",
    )?;
    let (log, _rx) = async_channel::unbounded();
    let built = compiler::compile(&root, "main.tex", &false.into(), &log, false)?;
    let preview = compiler::Report {
        id: 1,
        tex: "main.tex".into(),
        elapsed: built.elapsed,
        issues: vec![],
        artifact: Some(compiler::Artifact {
            name: built.pdf,
            data: Arc::new(built.data),
            stamp: built.stamp,
        }),
    };
    assert!(preview.current(&root)?);
    fs::write(&source, "\\badprismcommand")?;
    assert!(!preview.current(&root)?);
    fs::write(root.join("old.pdf"), "author")?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(tmp.path().parent().unwrap(), root.join("linked"))?;
    let turn = new_turn(&root, "http://localhost:1/v1", "local", true);
    let (sender, rx) = async_channel::unbounded();
    let worker = Worker {
        turn,
        job: Arc::default(),
        sender,
    };
    let mut builds = build::Builds::default();
    let run = |builds: &mut build::Builds, path: &str| -> Result<Output> {
        let tool = Tool::parse("ExportPDF", &json!({"file_path":path}).to_string(), &[])?;
        builds.execute(&worker, &tool)
    };
    let task = std::thread::spawn(move || {
        let mut prompts = 0;
        let mut compiles = 0;
        let mut current = preview;
        while let Ok(event) = rx.recv_blocking() {
            match event {
                Event::Question(q) => {
                    assert_eq!(q.kind, QuestionKind::Overwrite);
                    assert_eq!(q.text, "old.pdf");
                    prompts += 1;
                    q.answer.send("Cancel".into()).unwrap();
                }
                Event::Build(mode, tx) => {
                    if matches!(mode, BuildMode::Compile) {
                        compiles += 1;
                        current.id += 1;
                        current.artifact = None;
                        current.issues =
                            compiler::diagnostics(&["error: main.tex:1: Bad command".into()]);
                    }
                    let _ = tx.send(Ok(Some(current.clone())));
                }
                Event::Action(..) => (),
                _ => panic!("Unexpected export side effect"),
            }
        }
        (prompts, compiles)
    });
    let mut invalid = vec![
        "/tmp/file.pdf",
        "../file.pdf",
        "file.tex",
        ".hidden/file.pdf",
        "external_1/out.pdf",
    ];
    #[cfg(unix)]
    invalid.push("linked/out.pdf");
    #[cfg(windows)]
    invalid.push("linked/out.pdf");
    for invalid in invalid {
        assert!(run(&mut builds, invalid).is_err(), "{invalid}");
    }
    assert!(
        run(&mut builds, "old.pdf")
            .unwrap_err()
            .to_string()
            .contains("declined")
    );
    let result = run(&mut builds, "new.pdf")?;
    assert!(result.summary().contains("Export failed"));
    drop(worker);
    assert_eq!(task.join().unwrap(), (1, 1));
    assert_eq!(fs::read(root.join("old.pdf"))?, b"author");
    assert!(!root.join("new.pdf").exists());
    Ok(())
}

#[test]
fn ordered_parallel_reads_do_not_cross_edit_and_compile_boundaries() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("project");
    let outside = tmp.path().join("supplement");
    fs::create_dir(&root)?;
    fs::create_dir(&outside)?;
    fs::write(root.join("main.tex"), "one one\n")?;
    fs::write(outside.join("note.txt"), "Reference")?;
    let mut turn = new_turn(&root, "http://localhost:1/v1", "local", true);
    turn.extra_dirs.push(outside);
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
            ("Compile",json!({})),
            ("ReadCompileErrors",json!({})),
        ].into_iter().enumerate().map(|(i,(name,args))|stream::Call{id:i.to_string(),name:name.into(),args:args.to_string()}).collect::<Vec<_>>();
        worker.execute(&calls, &mut build::Builds::default())
    });
    let mut review = Review::default();
    let mut builds = 0;
    let mut actions = vec![];
    while let Ok(event) = rx.recv_blocking() {
        match event {
            Event::Change(p, tx) => tx.send(review.apply(&root, p)).unwrap(),
            Event::Action(name, _) => actions.push(name),
            Event::Build(mode, tx) => {
                if matches!(mode, BuildMode::Compile) {
                    builds += 1;
                }
                let _ = tx.send(Ok(Some(compiler::Report {
                    id: builds,
                    tex: "main.tex".into(),
                    issues: vec![],
                    elapsed: Duration::ZERO,
                    artifact: Some(compiler::Artifact {
                        name: "main.pdf".into(),
                        data: Arc::default(),
                        stamp: [0; 32],
                    }),
                })));
            }
            _ => bail!("Unexpected side effect"),
        }
    }
    let results = task.join().unwrap()?;
    assert_eq!(results.len(), 8);
    assert_eq!(actions.len(), 8);
    assert!(actions[2].starts_with("Read  external_1/note.txt"));
    assert!(results[0].summary().contains("one one"));
    assert!(results[1].summary().contains("main.tex:1: one one"));
    assert!(results[2].summary().contains("Reference"));
    assert!(results[3].summary().contains("Replacements: 2"));
    assert!(results[4].summary().contains("two two"));
    assert!(results[5].summary().contains("main.tex:1: two two"));
    assert_eq!(builds, 1);
    assert_eq!(
        serde_json::from_str::<Value>(&results[6].summary())?["success"],
        true
    );
    assert_eq!(
        serde_json::from_str::<Value>(&results[7].summary())?["build_id"],
        1
    );
    Ok(())
}
