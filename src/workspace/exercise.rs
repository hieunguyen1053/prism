mod design;
mod language;
use super::*;
use crate::exercise::{Driver, sandbox};

impl Workspace {
    pub(super) fn start_exercise(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let dir = sandbox().expect("Test sandbox");
        assert_eq!(self.root, dir.join("projects/sample"));
        let endpoint = fs::read_to_string(dir.join("url")).unwrap();
        let url = url::Url::parse(endpoint.trim()).unwrap();
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert_eq!(url.scheme(), "http");
        self.settings.base_url = endpoint.trim().into();
        self.settings.model = "fixture".into();
        self.settings.models = vec!["fixture".into(), "cancel".into(), "resume".into()];
        self.save_settings(cx);
        cx.spawn_in(w, async move |this, cx| {
            let mut d = Driver::new(this, cx);
            let result = if dir.join("updates-activity").is_file() {
                Self::exercise_updates(&mut d).await
            } else if dir.join("design-activity").is_file() {
                Self::exercise_design(&mut d).await
            } else if dir.join("language-activity").is_file() {
                Self::exercise_language(&mut d).await
            } else if dir.join("menu-activity").is_file() {
                Self::exercise_menus(&mut d).await
            } else if dir.join("git-activity").is_file() {
                Self::exercise_git(&mut d).await
            } else if dir.join("mcp-activity").is_file() {
                Self::exercise_access(&mut d).await
            } else if dir.join("outline-activity").is_file() {
                Self::exercise_outline(&mut d).await
            } else if dir.join("integrations-activity").is_file() {
                Self::exercise_integrations(&mut d).await
            } else if dir.join("zotero-activity").is_file() {
                Self::exercise_zotero(&mut d).await
            } else if dir.join("versions-activity").is_file() {
                Self::exercise_versions(&mut d).await
            } else if dir.join("timeline-activity").is_file() {
                Self::exercise_timeline(&mut d).await
            } else if dir.join("publishing-activity").is_file() {
                Self::exercise_publishing(&mut d).await
            } else if dir.join("manuscript-activity").is_file() {
                Self::exercise_manuscript(&mut d).await
            } else if dir.join("problems-activity").is_file() {
                Self::exercise_problems(&mut d).await
            } else if dir.join("skills-activity").is_file() {
                Self::exercise_skills(&mut d).await
            } else if dir.join("chat-activity").is_file() {
                Self::exercise_activity(&mut d).await
            } else {
                Self::exercise(&mut d).await
            };
            if result.is_err() {
                let _ = d.read(|s, _| {
                    eprintln!(
                        "panel={:?} menu={:?} dialog={:?} error={:?} build={:?} chat={:?}",
                        s.panel,
                        s.menu,
                        s.dialog,
                        s.notice.as_ref().map(|n| &n.message),
                        s.build.error,
                        s.chat.error
                    )
                });
            }
            d.finish(result)
        })
        .detach();
    }
    async fn exercise_updates(d: &mut Driver<'_, Self>) -> Result<()> {
        use crate::conversation::Role;
        d.until("initial preview", |s, _| s.build.job.is_none())
            .await?;
        crate::updates::exercise::notification(d).await?;
        d.change(|s, w, cx| {
            s.settings.theme = "Dark".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
            s.chat
                .set("Search the web for a public source.".into(), w, cx);
        })?;
        crate::updates::exercise::busy_and_cancel(d).await?;
        d.change(|s, w, cx| {
            s.settings.model = "web-ui".into();
            s.settings.use_responses = true;
            s.submit_chat(w, cx);
        })?;
        d.until("hosted search with links", |s, _| {
            !s.chat.busy() && !s.chat.animating()
        })
        .await?;
        ensure!(
            d.read(|s, _| {
                let messages = &s.chat.current.messages;
                s.chat.error.is_empty()
                    && messages.iter().any(|message| {
                        message.role == Role::Tool
                            && message.text.starts_with("web_search")
                            && message.detail.contains("Prism open literature")
                    })
                    && messages.last().is_some_and(|message| {
                        message.role == Role::Assistant
                            && message.text.contains("https://example.org/study")
                    })
            })?,
            "Chat must show the web activity and cited reply"
        );
        d.shot("web-search")?;
        Ok(())
    }

    async fn exercise(d: &mut Driver<'_, Self>) -> Result<()> {
        let root = sandbox()?.join("projects/sample");
        let main = root.join("main.tex");
        let template_source = fs::read_to_string(&main)?;
        ensure!(
            template_source == include_str!("../../assets/templates/research-article/main.tex"),
            "Complete template source"
        );
        let original = include_str!("../../tests/fixtures/paper-standard/main.tex");
        d.until("initial Tectonic run", |s, _| s.build.job.is_none())
            .await?;
        ensure!(
            d.read(|s, _| s.build.error.is_none() && !s.preview.data.is_empty())?,
            "Missing initial PDF"
        );
        Self::exercise_draft(d).await?;
        ensure!(root.join("main.synctex.gz").is_file(), "Missing SyncTeX");
        d.frame().await?;
        Self::exercise_snippets(d, &template_source).await?;
        Self::exercise_completions(d, &template_source).await?;
        d.change(|s, w, cx| {
            s.replace(0..template_source.len(), original.into(), Some(0..0), w, cx)
        })?;
        Self::exercise_commands(d).await?;
        d.until("recompile full paper", |s, _| s.build.job.is_none())
            .await?;
        ensure!(
            d.read(|s, _| s.build.error.is_none() && !s.preview.data.is_empty())?,
            "Full example PDF"
        );
        d.frame().await?;
        Self::exercise_spelling(d).await?;
        d.change(|s, w, cx| {
            s.settings.theme = "Light".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
        })?;
        d.frame().await?;
        Self::exercise_outline(d).await?;
        Self::check_pane_borders(d)?;
        Self::exercise_problems(d).await?;
        Self::exercise_live(d).await?;
        Self::exercise_rename(d).await?;
        Self::exercise_definition(d).await?;
        Self::exercise_reference_card(d).await?;
        Self::exercise_labels(d).await?;
        d.shot("workspace")?;
        Self::exercise_symbols(d).await?;
        d.click(100., 73.).await?;
        ensure!(d.read(|s, _| s.side == Side::Chats)?, "Chats tab");
        Self::exercise_doi(d).await?;
        Self::exercise_citations(d).await?;
        d.click(42., 72.).await?;
        Self::exercise_markdown(d).await?;
        Self::exercise_equation(d).await?;
        Self::exercise_figure(d).await?;
        Self::exercise_table(d).await?;
        Self::exercise_editor_menu(d).await?;
        d.click(70., 205.).await?;
        ensure!(
            d.read(|s, _| s.active_tab().is_some_and(|t| t.kind == Kind::Bib))?,
            "BibTeX tab"
        );
        d.key("cmd-p").await?;
        ensure!(
            d.read(|s, _| s.dialog == Some(Dialog::Search))?,
            "File search"
        );
        d.type_text("main.tex").await?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, _| s.active_tab().is_some_and(|t| t.rel == "main.tex"))?,
            "Open main.tex via quick search"
        );
        Self::exercise_project_search(d).await?;
        fs::create_dir(root.join("sources"))?;
        d.change(|s, _, cx| {
            s.load_files(cx);
            cx.notify()
        })?;
        d.frame().await?;
        d.drag((79., 246.), (67., 132.)).await?;
        ensure!(
            root.join("sources/references.bib").is_file()
                && d.read(|s, _| s.tabs.iter().any(|t| t.rel == "sources/references.bib"))?,
            "Move open file into folder"
        );
        d.drag((95., 169.), (93., 410.)).await?;
        ensure!(
            root.join("references.bib").is_file()
                && d.read(|s, _| s.tabs.iter().any(|t| t.rel == "references.bib"))?,
            "Move back to root"
        );
        fs::remove_dir(root.join("sources"))?;
        d.change(|s, _, cx| {
            s.load_files(cx);
            cx.notify()
        })?;
        d.frame().await?;
        eprintln!("✓ sidebar drag to folder and back, retaining open tab");
        Self::exercise_folding(d).await?;
        d.click(415., 285.).await?;
        d.type_text("xyz").await?;
        ensure!(
            d.read(|s, _| s
                .active_tab()
                .is_some_and(|t| t.dirty && t.syntax.text.contains("xyz")))?,
            "Text editor input"
        );
        d.key("cmd-s").await?;
        ensure!(
            fs::read_to_string(&main)?.contains("xyz"),
            "Save changes via keyboard"
        );
        d.key("cmd-z").await?;
        d.key("cmd-s").await?;
        ensure!(fs::read_to_string(&main)? == original, "Undo editor input");
        Self::exercise_keymaps(d).await?;
        d.key("cmd-f").await?;
        d.type_text("abstract").await?;
        ensure!(
            d.read(|s, cx| s.find.visible
                && s.active_editor()
                    .is_some_and(|e| e.read(cx).selected_range().len() == 8))?,
            "Editor find"
        );
        d.shot("find")?;
        d.key("escape").await?;
        eprintln!("✓ compile → files → search → edit/save/undo → find");
        d.drag((353., 459.), (459., 459.)).await?;
        ensure!(
            d.read(|s, cx| s.find.selection.is_some()
                && s.selected_text(cx)
                    .is_some_and(|(label, _)| label.starts_with("@main.tex")))?,
            "Mouse selection toolbar"
        );
        d.shot("selection")?;
        d.click(506., 492.).await?;
        d.type_text("shorten").await?;
        ensure!(
            d.read(|s, cx| value(&s.selection_input, cx) == "shorten")?,
            "Selection prompt input"
        );
        d.key("escape").await?;
        ensure!(
            d.read(|s, cx| s.find.selection.is_none() && value(&s.selection_input, cx).is_empty())?,
            "Selection dismissal"
        );
        Self::exercise_passage(d).await?;
        ensure!(
            fs::read_to_string(&main)? == original,
            "Cancelling a rewrite changed the source"
        );
        // A completed automatic build replaces the PDF and its selection.
        // Exercise navigation against the settled output of the edits above.
        d.until("automatic build before selecting PDF text", |s, _| {
            s.build.job.is_none() && s.build.scheduled.is_none()
        })
        .await?;
        d.drag((1043., 286.), (1110., 286.)).await?;
        let (pos, label, source) = d
            .read(|s, _| s.preview.toolbar_anchor())?
            .context("PDF text selection")?;
        ensure!(
            label.contains("main.tex") && source.is_some(),
            "Resolve selected PDF text to source, got {label}"
        );
        d.shot("reader-selection")?;
        d.click(f32::from(pos.x).min(1104.) + 55., f32::from(pos.y) + 105.)
            .await?;
        ensure!(
            d.read(|s, cx| s.preview.toolbar_anchor().is_none()
                && s.active_editor()
                    .is_some_and(|e| e.read(cx).cursor_position().line > 0))?,
            "Navigate selected PDF text to editor"
        );
        ensure!(
            d.change(|s, w, _| s.focused_pdf(w).is_none())?,
            "Return focus from PDF to source"
        );
        eprintln!("✓ Text and PDF selection → inline prompt → return to TeX source");

        d.key("cmd-=").await?;
        ensure!(
            d.read(|s, _| s.settings.app_zoom == 1.1)?,
            "Zoom application"
        );
        d.motion(475., 250., None).await?;
        d.key("cmd-0").await?;
        ensure!(
            d.read(|s, _| s.settings.app_zoom == 1.)?,
            "Reset application zoom"
        );
        d.motion(1150., 150., None).await?;
        d.key("cmd-=").await?;
        ensure!(
            d.read(|s, _| s.settings.app_zoom == 1.1)?,
            "Hovering PDF should not steal editor shortcuts"
        );
        d.key("cmd-0").await?;
        d.click(1150., 150.).await?;
        d.key("cmd-=").await?;
        ensure!(
            d.read(|s, _| matches!(s.preview.zoom, preview::Zoom::Percent(_)))?,
            "Zoom PDF"
        );
        d.key("cmd-0").await?;
        ensure!(
            d.read(|s, _| matches!(s.preview.zoom, preview::Zoom::Percent(1.)))?,
            "100% PDF reset"
        );
        d.key("cmd-x").await?;
        ensure!(d.read(|s, _| s.preview.capture)?, "Capture mode");
        d.drag((1005., 363.), (1280., 540.)).await?;
        d.until("captured PDF image", |s, _| s.chat.pins.len() == 1)
            .await?;
        d.until("Crop preview", |s, _| !s.chat.animating()).await?;
        d.shot("capture")?;
        Self::exercise_table_image(d).await?;
        d.key("escape").await?;
        d.change(|s, w, cx| {
            s.chat.set(String::new(), w, cx);
            s.chat.mode = ChatMode::Minimal;
            cx.notify();
        })?;
        d.frame().await?;
        d.change(|s, w, cx| {
            s.settings.theme = "Dark".into();
            s.preview.scroll.set_offset(Point::default());
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
        })?;
        d.frame().await?;
        Self::check_pane_borders(d)?;
        d.click(895., 42.).await?;
        ensure!(d.read(|s, _| s.panel == Panel::Info)?, "Tools");
        Self::exercise_summary(d).await?;
        d.shot("project-info")?;
        Self::exercise_health(d).await?;
        Self::check_chat_border(d)?;
        for (x, tab) in [
            (1000., Panel::Info),
            (1120., Panel::CitationHealth),
            (1250., Panel::Version),
            (1340., Panel::Log),
        ] {
            d.click(x, 41.).await?;
            ensure!(d.read(|s, _| s.panel == tab)?, "Switch tools tab");
            let sample = d.cx.update(|w, _| w.render_to_image())??;
            let pixel = sample.get_pixel(sample.width() * 83 / 100, sample.height() * 89 / 100);
            ensure!(
                pixel.0[..3].iter().all(|c| *c < 60),
                "Tools should follow the dark theme"
            );
        }
        d.click(895., 42.).await?;
        ensure!(d.read(|s, _| s.panel == Panel::Pdf)?, "Return to PDF");
        let (scale, sample) =
            d.cx.update(|w, _| (w.scale_factor(), w.render_to_image()))?;
        let sample = sample?;
        let at = |x: f32, y: f32| {
            sample.get_pixel((x * scale).round() as u32, (y * scale).round() as u32)
        };
        d.shot("dark-pdf-toolbar")?;
        // Sample both halves of Recompile above their content, then the page margin.
        let [compile, arrow] = d.read(|s, _| s.preview.compile_buttons.get())?;
        for (x, y) in [
            (arrow.center().x.into(), 30.),
            (compile.center().x.into(), 30.),
            (1160., 78.),
        ] {
            ensure!(
                at(x, y).0[..3].iter().all(|c| *c < 70),
                "Light PDF panel control or margin at {x},{y}"
            );
        }
        ensure!(
            at(1160., 115.).0[..3].iter().all(|c| *c > 240),
            "Dark theme should preserve white PDF paper"
        );
        d.shot("dark-preview")?;
        Self::open_compile_menu(d).await?;
        d.shot("dark-compile-options")?;
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| s.menu.is_none())?,
            "Escape closes compile options"
        );
        let ratio = d.change(|s, _, cx| {
            cx.notify();
            std::mem::replace(&mut s.settings.editor, 1.)
        })?;
        d.frame().await?;
        let item = Self::open_compile_menu(d).await?;
        ensure!(
            d.change(|s, w, _| s.right_width(w) == MIN_PANE
                && item.x < w.viewport_size().width
                && s.preview.compile_buttons.get()[0].size.width < px(44.))?,
            "Compile options must remain accessible at the minimum PDF width"
        );
        d.shot("narrow-compile-options")?;
        d.key("escape").await?;
        d.change(|s, _, cx| {
            s.settings.editor = ratio;
            cx.notify();
        })?;
        d.frame().await?;
        ensure!(
            !root.join(".prism").exists() && !root.join(".git").exists(),
            "Opening, saving and compiling must not create repositories"
        );
        crate::vcs::fixture::init(&root, &["main.tex", "references.bib"])?;
        d.click(1359., 40.).await?;
        d.until("Project history loaded", |s, _| {
            s.versions.as_ref().is_some_and(|v| !v.items.is_empty())
        })
        .await?;
        d.shot("dark-history")?;
        d.down(1250., 165., MouseButton::Right, 1).await?;
        d.up(1250., 165., MouseButton::Right, 1)?;
        d.frame().await?;
        ensure!(
            d.read(|s, _| matches!(s.menu, Some((Popup::Snapshot(_), _))))?,
            "Snapshot context menu"
        );
        d.key("escape").await?;
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| s.versions.is_none() && s.panel == Panel::Pdf)?,
            "Back to editor"
        );
        eprintln!("✓ dark panels and PDF toolbar, white PDF paper, project history");
        d.change(|s, w, cx| {
            s.settings.theme = "Light".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
        })?;
        d.frame().await?;
        d.click(72., 867.).await?;
        d.until("Open a native Settings window", |s, cx| {
            s.dialog.is_none() && settings::current(cx).is_some() && cx.windows().len() == 2
        })
        .await?;
        let (handle, view) = d.read(|_, cx| settings::current(cx))?.unwrap();
        ensure!(
            handle != d.cx.window_handle(),
            "Settings must use a separate window"
        );
        let mut settings_cx = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut prefs = Driver::new(view, &mut settings_cx);
        prefs.frame().await?;
        prefs.shot("settings-window")?;
        ensure!(prefs.read(|s, _| s.has_control("Check for Updates…"))?);
        for enabled in [false, true] {
            prefs.setting("Check for updates automatically").await?;
            d.until("live update preference", |s, _| {
                s.settings.automatic_update_checks == enabled
            })
            .await?;
        }
        prefs.setting("settings.integrations").await?;
        prefs.shot("settings-integrations")?;
        for enabled in [false, true] {
            prefs.setting("Web search").await?;
            d.until("live search preference", |s, _| {
                s.settings.web_search == enabled
            })
            .await?;
        }
        prefs.setting("settings.general").await?;
        d.shot("settings-parent")?;
        let sample = d.cx.update(|w, _| w.render_to_image())??;
        let paper = sample.get_pixel(sample.width() * 84 / 100, sample.height() * 14 / 100);
        ensure!(
            paper.0[..3].iter().all(|v| *v > 248),
            "Opening Settings dimmed the parent PDF"
        );
        d.key("cmd-,").await?;
        ensure!(
            d.read(|s, cx| s.dialog.is_none()
                && cx.windows().len() == 2
                && settings::current(cx).is_some_and(|(h, _)| h == handle))?,
            "Repeated Settings must reuse the window"
        );
        prefs.setting("settings.editor").await?;
        prefs.shot("settings-editor")?;
        for size in [17, 14] {
            prefs.setting("Editor font size").await?;
            prefs.key("cmd-a").await?;
            prefs.type_text(&size.to_string()).await?;
            prefs.key("enter").await?;
            d.until("Live font size change in editor", |s, _| {
                s.settings.font_size == size
            })
            .await?;
        }
        prefs.setting("settings.compilation_pdf").await?;
        ensure!(
            prefs.read(|v, _| v.on_settings_page("settings.compilation_pdf"))?,
            "PDF Viewer settings tab"
        );
        prefs.compiler_choices().await?;
        for strict in [true, false] {
            prefs.setting("Strict offline mode").await?;
            d.until("local package policy", |s, _| {
                s.compiler_options.strict_offline == strict
                    && compiler::Options::load(&s.store, &s.root).strict_offline == strict
            })
            .await?;
        }
        prefs.setting("settings.pdf").await?;
        prefs.setting("PDF Dark Mode").await?;
        d.until("PDF dark mode in project", |s, _| s.settings.invert_pdf)
            .await?;
        prefs.setting("PDF Dark Mode").await?;
        d.until("PDF light mode in project", |s, _| !s.settings.invert_pdf)
            .await?;
        d.click(106., 70.).await?;
        ensure!(
            d.read(|s, cx| s.side == Side::Chats
                && s.dialog.is_none()
                && settings::current(cx).is_some())?,
            "Project is interactive while Settings is open"
        );
        d.click(42., 70.).await?;
        prefs.dispatch_key("cmd-w")?;
        d.until("Close only Settings", |s, cx| {
            s.dialog.is_none() && settings::current(cx).is_none() && cx.windows().len() == 1
        })
        .await?;
        d.key("cmd-shift-p").await?;
        d.type_text("settings").await?;
        d.key("enter").await?;
        d.until("Reopen Settings via the command palette", |_, cx| {
            settings::current(cx).is_some()
        })
        .await?;
        let (handle, view) = d.read(|_, cx| settings::current(cx))?.unwrap();
        let mut settings_cx = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut prefs = Driver::new(view, &mut settings_cx);
        prefs.frame().await?;
        ensure!(
            prefs.read(|v, _| v.on_settings_page("settings.compilation_pdf"))?,
            "Keep selected settings tab"
        );
        prefs.dispatch_key("escape")?;
        d.until("Dismiss native Settings", |_, cx| {
            settings::current(cx).is_none()
        })
        .await?;
        eprintln!(
            "✓ native Settings window → live preferences → interactive project → reuse and close"
        );
        d.drag((281., 375.), (310., 375.)).await?;
        ensure!(
            d.read(|s, _| (s.sidebar_width - 309.).abs() < 2.)?,
            "Move splitter"
        );
        d.down(310., 375., MouseButton::Left, 2).await?;
        d.up(310., 375., MouseButton::Left, 2)?;
        d.frame().await?;
        ensure!(d.read(|s, _| s.sidebar_width == 280.)?, "Reset splitter");
        eprintln!("✓ zoom → PDF capture → tools/settings → resizing");
        Self::exercise_files(d).await?;

        let input = d.read(|s, _| s.chat.layout.controls.get()[0].center())?;
        d.click(input.x.into(), input.y.into()).await?;
        d.type_text("update document").await?;
        ensure!(
            d.read(|s, cx| s.chat.draft(cx) == "update document")?,
            "Composer input"
        );
        d.key("enter").await?;
        Self::exercise_approvals(d).await?;
        d.until("agent completion", |s, _| !s.chat.busy()).await?;
        ensure!(
            d.read(|s, _| s.chat.error.is_empty()
                && s.chat.review.files.len() == 2
                && s.chat.current.tokens == 28
                && s.build.report.as_ref().is_some_and(|r| r.pdf.is_some())
                && s.chat
                    .current
                    .messages
                    .iter()
                    .any(|m| m.text.starts_with("LaTeX check  ")))?,
            "End of assistant turn"
        );
        ensure!(
            fs::read_to_string(&main)?.contains("\\title{Prism}"),
            "Assistant changed title"
        );
        local_history::worker::flush()?;
        let history = local_history::Archive::new(&root);
        for path in ["main.tex", "note.txt"] {
            ensure!(
                history
                    .list(path)?
                    .first()
                    .is_some_and(|entry| entry.source == local_history::Source::AiEdit),
                "Each assistant write must appear in Local History"
            );
        }
        d.shot("answer")?;
        Self::exercise_composer(d).await?;
        ensure!(
            d.read(|s, _| s.chat.mode == ChatMode::Minimal
                && s.active_tab().is_some_and(|t| t.merge.is_some()))?,
            "Inline review visible, chat collapsed"
        );
        d.shot("review")?;
        d.key("cmd-n").await?;
        ensure!(fs::read_to_string(&main)? == original, "Undo applied title");
        d.key("cmd-n").await?;
        ensure!(!root.join("note.txt").exists(), "Undo created note");
        local_history::worker::flush()?;
        ensure!(
            history
                .list("main.tex")?
                .first()
                .is_some_and(|entry| entry.source == local_history::Source::AiReverted)
                && !history.list("note.txt")?.is_empty(),
            "Undo records the reverted file and preserves deleted contents"
        );
        d.until("final successful compile", |s, _| s.build.job.is_none())
            .await?;
        ensure!(
            d.read(|s, _| s.chat.review.is_empty()
                && s.build.error.is_none()
                && s.chat.sessions.len() == 1)?,
            "Review resolved and chat saved"
        );
        d.change(|s, w, cx| {
            let edit = crate::review::Proposal {
                path: "main.tex".into(),
                tool: "Edit".into(),
                before: Some(original.into()),
                after: original
                    .replace("Title", "Revised title")
                    .replace("Introduction", "Motivation"),
            };
            s.chat.review.apply(&s.root, edit)?;
            s.refresh_project(w, cx);
            s.open_tab("main.tex".into(), w, cx);
            Ok::<_, anyhow::Error>(())
        })??;
        d.frame().await?;
        // Start from the first change regardless of the restored cursor position.
        d.click(407., 85.).await?;
        d.click(857., 100.).await?;
        ensure!(
            d.read(|s, cx| s
                .active_editor()
                .is_some_and(|e| e.read(cx).cursor_position().line == 22))?,
            "Navigate to the second proposed change"
        );
        d.click(910., 100.).await?;
        ensure!(
            fs::read_to_string(&main)? == original.replace("Title", "Revised title"),
            "Reject individual change"
        );
        d.click(888., 100.).await?;
        ensure!(
            d.read(|s, _| s.chat.review.is_empty())?
                && fs::read_to_string(&main)? == original.replace("Title", "Revised title"),
            "Keep individual change"
        );
        eprintln!("✓ Rust agent → permission prompts → tool edits → undo → session history");
        Self::exercise_document_tools(d, &root).await?;
        let other = sandbox()?.join("projects/second");
        fs::create_dir(&other)?;
        fs::write(other.join("a.bib"), "before")?;
        fs::write(other.join("b.bib"), "alternate")?;
        d.change(|s, _, cx| {
            crate::open(
                s.store.clone(),
                crate::Start::Project(other.clone(), None),
                cx,
            );
            crate::open(
                s.store.clone(),
                crate::Start::Project(other.join("b.bib"), None),
                cx,
            );
        })?;
        d.until("open new window", |_, cx| {
            cx.global::<crate::OpenProjects>()
                .ready
                .contains_key(&other)
        })
        .await?;
        let second = d
            .read(|_, cx| cx.global::<crate::OpenProjects>().ready[&other].1.upgrade())?
            .context("Second project closed early")?;
        d.frame().await?;
        ensure!(
            d.read(|_, cx| second
                .read(cx)
                .active_tab()
                .is_some_and(|t| t.rel == "b.bib")
                && cx.global::<crate::OpenProjects>().ready.len() == 2
                && cx.windows().len() == 2)?,
            "Opening an additional file should reuse the same project window"
        );
        d.change(|s, w, cx| {
            s.settings.provider = crate::storage::Provider::ChatGPT;
            s.settings.chatgpt_account = Some("old@prism.test".into());
            s.settings.chatgpt_model = "old-model".into();
            s.settings.chatgpt_seen = true;
            s.save_settings(cx);
            s.open_provider_settings(w, cx);
        })?;
        d.until("Open Integrations", |_, cx| settings::current(cx).is_some())
            .await?;
        let (handle, view) = d.read(|_, cx| settings::current(cx))?.unwrap();
        let mut settings_cx = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut prefs = Driver::new(view, &mut settings_cx);
        prefs.change(|s, _, cx| {
            s.prefs.status.clear();
            s.prefs.busy = true;
            cx.notify()
        })?;
        prefs.frame().await?;
        ensure!(
            d.read(|_, cx| second.read(cx).settings.chatgpt_account.is_some())?,
            "Second window sync before sign out"
        );
        prefs.shot("legacy-login")?;
        prefs.setting("logout").await?;
        prefs
            .until(
                "local logout when the credential store has no record",
                |s, _| s.settings.chatgpt_account.is_none() && !s.prefs.busy,
            )
            .await?;
        ensure!(
            d.read(|_, cx| second.read(cx).settings.chatgpt_account.is_none())?,
            "Sign out in second window"
        );
        d.change(|_, _, cx| {
            second.update(cx, |s, cx| {
                s.settings.sidebar = 0.2;
                s.save_settings(cx)
            })
        })?;
        d.frame().await?;
        eprintln!("✓ Open With reuses the existing project → sign out in both windows → resize");
        ensure!(
            d.read(|s, _| {
                let stored = s.store.get::<Settings>("preferences");
                stored.provider == crate::storage::Provider::ChatGPT
                    && stored.chatgpt_account.is_none()
                    && stored.chatgpt_model.is_empty()
            })? && prefs.read(|s, _| s.prefs.status.contains("Signed out"))?,
            "Logout persisted without switching to API"
        );
        prefs.change(|s, w, cx| {
            s.prefs.status.clear();
            s.settings.models.clear();
            set_input(&s.prefs.base, s.settings.base_url.clone(), w, cx);
            set_input(&s.prefs.model, "", w, cx);
            cx.notify();
        })?;
        prefs.frame().await?;
        prefs.key("escape").await?;
        prefs.setting("OpenAI compatible").await?;
        prefs.setting("fetch").await?;
        prefs
            .until("API model list", |s, cx| {
                !s.prefs.busy && s.api_choices(cx).len() == 2 && s.settings.models.is_empty()
            })
            .await?;
        ensure!(
            prefs.read(|s, cx| value(&s.prefs.model, cx) == "fixture"
                && s.settings.provider == crate::storage::Provider::ChatGPT)?,
            "Fetching must not switch billing"
        );
        prefs.shot("api-models")?;
        eprintln!(
            "✓ local sign out with legacy profile → API catalog → no automatic billing fallback"
        );
        prefs.dispatch_key("cmd-w")?;
        d.until("Close integrations", |_, cx| {
            settings::current(cx).is_none()
        })
        .await?;
        let picture = root.join("example.png");
        image::RgbaImage::from_fn(300, 210, |x, y| image::Rgba([x as u8, y as u8, 128, 255]))
            .save(&picture)?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.open_tab("example.png".into(), w, cx);
        })?;
        d.frame().await?;
        d.click(465., 200.).await?;
        d.key("cmd-=").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().image_zoom == 1.25 && s.settings.app_zoom == 1.)?,
            "Local image zoom"
        );
        d.key("cmd-0").await?;
        let crop_button = if pictures::EDITORS.is_empty() {
            893.
        } else {
            861.
        };
        d.click(crop_button, 42.).await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().crop.is_some())?,
            "Start image crop"
        );
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().crop.is_none())?,
            "Cancel image crop"
        );
        d.click(crop_button, 42.).await?;
        d.drag((420., 158.), (700., 330.)).await?;
        d.drag((550., 250.), (570., 270.)).await?;
        d.drag((720., 350.), (762., 368.)).await?;
        d.shot("crop")?;
        let rect = d.read(|s, _| s.active_tab().unwrap().crop.unwrap())?;
        ensure!(
            rect.w > 149. && rect.w < 158. && rect.h > 86. && rect.h < 95.,
            "Resize image crop, got {rect:?}"
        );
        d.click(544., 395.).await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().crop.is_none())?,
            "Apply image crop"
        );
        let (width, height) = image::image_dimensions(&picture)?;
        ensure!(
            (150..=159).contains(&width) && (87..=96).contains(&height),
            "New image dimensions {width}×{height}"
        );
        eprintln!("✓ Image toolbar → zoom → cancel → move → resize → apply crop");
        Ok(())
    }

    fn check_pane_borders(d: &mut Driver<'_, Self>) -> Result<()> {
        let (sidebar, editor) = d.read(|s, _| (s.sidebar_width, s.editor_width))?;
        let (scale, image) =
            d.cx.update(|w, _| (w.scale_factor(), w.render_to_image()))?;
        let image = image?;
        let device = |value: f32| (value * scale).round() as u32;
        let split = device(sidebar + editor);
        let panel = device(sidebar + editor + FRAME_GAP);
        let top = device(FRAME_GAP);
        let x = device(sidebar + editor / 2.);
        ensure!(
            image.get_pixel(x, top) != image.get_pixel(x, top + 2),
            "Missing editor frame"
        );
        let y = device(2. * FRAME_GAP + 48. + 16.);
        let at = |x| image.get_pixel(x, y);
        let gutter = at(split + device(FRAME_GAP / 2.));
        let fill = at(panel + 2);
        ensure!(
            gutter != fill && (split - device(3.)..panel).all(|x| at(x) == gutter),
            "The resize handle and 8 pt gutter must stay free of borders"
        );
        ensure!(
            at(panel) != gutter && at(panel) != fill && at(panel) != at(panel + 1),
            "Missing right panel border"
        );
        Ok(())
    }
}
