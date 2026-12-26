use super::*;
impl Workspace {
    pub(in crate::workspace) async fn exercise_citations(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let path = root.join("test.bib");
        let local = "@book{zzz, title={Analytical Engines}, author={Lovelace, Ada}, year=1843}\n";
        let remote = "@article{cached, title={Cached Research}, year=2024}";
        let multi = r"\cite{left, , right} after";
        let at = multi.find(", right").unwrap();
        fs::write(&path, local)?;
        let (source, settings) = d.change(|s, w, cx| -> Result<_> {
            let source = s.active_tab().unwrap().syntax.text.clone();
            let settings = s.settings.clone();
            s.settings.realtime = false;
            s.settings.zotero_user = Some(("42".into(), "Test".into()));
            let lib = zotero::Library::personal("42");
            let selection = s.reference_options.accounts.entry("42".into()).or_default();
            selection.enabled = true;
            selection.libraries = vec![lib.clone()];
            s.reference_options.main = Some("test.bib".into());
            s.store.set(
                &format!("zotero-cache:{}:42:user:42", root.display()),
                &vec![("item", remote)],
            )?;
            s.load_files(cx);
            s.replace(0..source.len(), multi.into(), Some(at..at), w, cx);
            Ok((source, settings))
        })??;
        d.key("cmd-shift-c").await?;
        d.type_text("engines").await?;
        d.until("Search by title", |s, _| {
            s.citations
                .hits()
                .first()
                .is_some_and(|entry| entry.key == "zzz")
        })
        .await?;
        d.shot("reference-search")?;
        d.key("enter").await?;
        let cited = r"\cite{left, zzz, right} after";
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == cited)?,
            "Preserve other cite keys"
        );
        for cancel in [true, false] {
            d.change(|s, w, cx| {
                s.active_editor()
                    .unwrap()
                    .update(cx, |e, cx| e.focus(w, cx))
            })?;
            d.key("cmd-shift-c").await?;
            d.type_text("research").await?;
            d.until("Zotero cache", |s, _| {
                s.citations
                    .hits()
                    .first()
                    .is_some_and(|entry| entry.key == "cached")
            })
            .await?;
            if cancel {
                d.shot("reference-import")?;
                d.key("escape").await?;
                ensure!(
                    fs::read_to_string(&path)? == local
                        && d.read(|s, _| s.active_tab().unwrap().syntax.text == cited)?
                );
            } else {
                d.key("enter").await?;
                ensure!(d.read(|s, _| s.active_tab().unwrap().syntax.text
                    == r"\cite{left, cached, right} after")?);
                let imported = fs::read_to_string(&path)?;
                ensure!(imported.matches(remote).count() == 1);
                local_history::worker::flush()?;
                let archive = local_history::Archive::new(&root);
                let rows = archive.list("test.bib")?;
                ensure!(
                    rows.len() == 2
                        && rows[0].source == local_history::Source::Bibliography
                        && archive.content("test.bib", &rows[0].id)? == imported
                        && archive.content("test.bib", &rows[1].id)? == local,
                    "The closed bibliography must retain the original and the imported entry"
                );
            }
        }
        fs::remove_file(path)?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.replace(
                0..s.active_tab().unwrap().syntax.text.len(),
                source,
                Some(0..0),
                w,
                cx,
            );
            s.settings = settings;
            s.reference_options = Default::default();
        })?;
        d.frame().await?;
        eprintln!("✓ local multi-citation search, cancel and import from cached Zotero");
        Ok(())
    }
}

impl Workspace {
    pub(in crate::workspace) async fn exercise_zotero(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        d.until("initial Tectonic run", |s, _| s.build.job.is_none())
            .await?;
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let bib = root.join("references.bib");
        let original = fs::read_to_string(root.join("main.tex"))?;
        let initial = "@book{lovelace1843, author={Lovelace, Ada}, title={Analytical Engines}, year=1843}\n@book{other,title={History of Computing},year=1950}\n";
        fs::write(&bib, initial)?;
        let start = r"\citep[see]{other, }";
        let at = start.len() - 1;
        d.change(|s, w, cx| {
            s.settings.realtime = false;
            s.settings.zotero_user = None;
            s.load_files(cx);
            s.replace(0..original.len(), start.into(), Some(at..at), w, cx);
            s.active_editor()
                .unwrap()
                .update(cx, |e, cx| e.focus(w, cx));
        })?;
        d.frame().await?;
        d.type_text("engines").await?;
        d.until("Advanced local search without a Zotero account", |s, _| {
            s.citations.inline
                && s.citations.search.is_none()
                && s.citations
                    .hits()
                    .first()
                    .is_some_and(|r| r.key == "lovelace1843")
        })
        .await?;
        d.shot("local-citation")?;
        d.key("escape").await?;
        ensure!(d.read(|s, _| !s.citations.inline)?);
        d.change(|s, _, _| s.reference_options.simple = true)?;
        d.key("ctrl-space").await?;
        d.until("Simple matches keys only", |s, _| {
            s.citations.inline && s.citations.load.is_none() && s.citations.hits().is_empty()
        })
        .await?;
        d.key("escape").await?;
        d.change(|s, w, cx| {
            s.replace(at..at + 7, "".into(), Some(at..at), w, cx);
        })?;
        d.type_text("love").await?;
        d.until("Simple citation by key", |s, _| {
            s.citations.hits().len() == 1
        })
        .await?;
        d.key("tab").await?;
        ensure!(
            d.read(
                |s, _| s.active_tab().unwrap().syntax.text == r"\citep[see]{other, lovelace1843}"
            )?,
            "Replace just the current key"
        );
        eprintln!(
            "✓ native inline citations, Esc, Ctrl+Space, Tab, Advanced and Simple with no account"
        );
        d.change(|s, w, cx| {
            s.reference_options.simple = false;
            s.replace(
                0..s.active_tab().unwrap().syntax.text.len(),
                "See ".to_owned(),
                Some(4..4),
                w,
                cx,
            );
        })?;
        d.type_text(r"\cite{").await?;
        d.until("Typed opening brace", |s, _| {
            s.citations.inline && s.citations.hits().len() == 2
        })
        .await?;
        d.key("down").await?;
        ensure!(d.read(|s, _| s.citations.selected == 1)?);
        d.key("up").await?;
        ensure!(d.read(|s, _| s.citations.selected == 0)?);
        d.type_text("love").await?;
        d.key("left").await?;
        ensure!(
            d.read(|s, _| !s.citations.inline)?,
            "Moving out of the active search must dismiss it"
        );
        d.key("right").await?;
        d.key("ctrl-space").await?;
        d.until("Mouse selection", |s, _| s.citations.hits().len() == 1)
            .await?;
        let caret = d.read(|s, cx| {
            let editor = s.active_editor().unwrap();
            let state = editor.read(cx);
            state
                .range_to_bounds(&(state.cursor()..state.cursor()))
                .unwrap()
        })?;
        d.click(
            f32::from(caret.left()) + 42.,
            f32::from(caret.bottom()) + 55.,
        )
        .await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == r"See \cite{lovelace1843}")?,
            "Click inserts the chosen key and completes the group"
        );
        Self::exercise_zotero_settings(d).await?;
        d.change(|s, w, cx| {
            let text = original.replace(
                r"\section{Introduction}",
                "\\section{Introduction}\n\\cite{}",
            );
            let at = text.find(r"\cite{").unwrap() + 6;
            s.replace(
                0..s.active_tab().unwrap().syntax.text.len(),
                text,
                Some(at..at),
                w,
                cx,
            );
        })?;
        d.type_text("offline").await?;
        d.until("Offline search", |s, _| {
            s.citations.status == tr!("zotero.offline")
        })
        .await?;
        for _ in 0..7 {
            d.key("backspace").await?;
        }
        d.type_text("computer").await?;
        d.until("Live search of the selected group", |s, _| {
            s.citations.inline
                && s.citations
                    .hits()
                    .first()
                    .is_some_and(|r| r.zotero && r.key == "hopper1952")
        })
        .await?;
        d.shot("group-citation")?;
        d.key("escape").await?;
        ensure!(fs::read_to_string(&bib)? == initial);
        d.key("ctrl-space").await?;
        d.until("Cached result available before the next request", |s, _| {
            s.citations
                .hits()
                .first()
                .is_some_and(|r| r.key == "hopper1952")
        })
        .await?;
        d.key("enter").await?;
        ensure!(d.read(|s, _| {
            s.active_tab()
                .unwrap()
                .syntax
                .text
                .contains(r"\cite{hopper1952}")
        })?);
        let added = fs::read_to_string(&bib)?;
        ensure!(added.starts_with(initial) && added.matches("hopper1952").count() == 1);
        d.key("ctrl-space").await?;
        d.until("Reuse a matching project reference", |s, _| {
            s.citations.load.is_none()
                && s.citations.hits().len() == 1
                && !s.citations.hits()[0].zotero
        })
        .await?;
        d.key("enter").await?;
        ensure!(fs::read_to_string(&bib)? == added);
        d.key("cmd-s").await?;
        d.change(|s, w, cx| s.compile(false, w, cx))?;
        d.until("Tectonic with imported citation", |s, _| {
            s.build.job.is_none()
        })
        .await?;
        ensure!(
            d.read(|s, _| s.build.error.is_none() && !s.preview.data.is_empty())?,
            "Expected a PDF with the imported citation"
        );
        let report = d.read(|s, _| {
            crate::references::health::check(&s.reference_project(), s.bib_buffers())
        })?;
        ensure!(
            report.bibs == 1 && report.findings.iter().all(|f| f.key != "hopper1952"),
            "Missing bibliography entry in compiled document"
        );
        eprintln!(
            "✓ debounced group search, cancel, cache, import, reuse and multi-key preservation"
        );
        Self::exercise_linked_bibliography(d).await?;
        d.change(|s, w, cx| {
            s.open_tab("main.tex".into(), w, cx);
            let a = s.reference_options.accounts.get_mut("42").unwrap();
            a.libraries = vec![zotero::Library::personal("42")];
            a.agent = true;
            s.settings.model = "zotero".into();
            s.chat.permission_mode = crate::conversation::PermissionMode::FullAccess;
            s.chat.set(
                "Find Automatic Programming in Zotero and propose adding it.".into(),
                w,
                cx,
            );
            s.submit_chat(w, cx);
        })?;
        d.until("Agent import approval", |s, _| {
            s.chat.approval.is_some() && !s.chat.animating()
        })
        .await?;
        ensure!(
            fs::read_to_string(&bib)? == added,
            "Import has to wait for explicit approval"
        );
        d.frame().await?;
        d.shot("zotero-agent")?;
        let answer = d.read(|s, _| s.chat.layout.answer.get())?;
        d.click(answer.x.into(), answer.y.into()).await?;
        d.until("Zotero import approved", |s, _| !s.chat.busy())
            .await?;
        ensure!(d.read(|s, _| s.chat.error.is_empty())?);
        ensure!(fs::read_to_string(&bib)?.matches("hopper1959").count() == 1);
        eprintln!("✓ ZoteroSearch, ZoteroGetItem and reviewed ZoteroImport with Full Access");
        Ok(())
    }
}
