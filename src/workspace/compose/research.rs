//! Choose a built-in workflow without sending or replacing the current draft.
use super::*;
use crate::conversation::research::Builtin;

impl Chat {
    pub(in crate::workspace) fn builtin(&self) -> Option<Builtin> {
        self.pins.iter().find_map(|pin| pin.builtin)
    }
}

impl Workspace {
    pub(in crate::workspace) fn prepare_research(
        &mut self,
        task: Builtin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        if task == Builtin::Journal {
            if !self.can_prepare(w, cx) {
                return;
            }
            let source = self.journal_source().and_then(|(path, source)| {
                conversation::research::journal::manuscript(path, source)
            });
            match source {
                Ok(pin) => {
                    self.dismiss_selection(w, cx);
                    self.prepare_chat(task.pin(), task.prompt(), w, cx);
                    self.chat.pins.push(pin);
                    cx.notify();
                }
                Err(e) => self.error(e, cx),
            }
            return;
        }
        if task == Builtin::Reviewer {
            self.prepare_reviewer(w, cx);
            return;
        }
        if task == Builtin::Verification {
            if !self.can_prepare(w, cx) {
                return;
            }
            let mut prompt = task.prompt().to_owned();
            if let Some((label, excerpt)) = self.selected_text(cx) {
                prompt.push_str(&format!("\n\n{label}\n{excerpt}"));
            }
            self.dismiss_selection(w, cx);
            self.prepare_chat(task.pin(), &prompt, w, cx);
            self.resolve_claim(w, cx);
            return;
        }
        let prompt = if self.chat.draft(cx).trim().is_empty() {
            task.prompt()
        } else {
            "Synthesize the selected studies around my research question."
        };
        self.prepare_chat(task.pin(), prompt, w, cx);
    }

    fn journal_source(&self) -> Result<(String, String)> {
        let active = self
            .active_tab()
            .map(|tab| tab.rel.as_str())
            .unwrap_or_default();
        let file = project::tex_root(
            &self.root,
            &self.files,
            active,
            self.compiler_options.main.as_deref(),
        )
        .context(tr!("research.open"))?;
        ensure!(
            !self
                .tabs
                .iter()
                .any(|t| t.rel == file && (t.dirty || t.merge.is_some())),
            "{}",
            tr!("research.save")
        );
        ensure!(
            self.chat.review.for_file(&file).is_none(),
            "{}",
            tr!("research.review", file = file)
        );
        ensure!(
            self.files
                .iter()
                .any(|e| e.rel == file && e.size <= 4 * 1024 * 1024),
            "{}",
            tr!("research.limit")
        );
        let source = project::read(&self.root, &file)?;
        Ok((file, source))
    }

    pub(in crate::workspace) fn validate_journal(&self) -> Result<()> {
        use conversation::research::journal;
        journal::validate(&self.chat.pins)?;
        let pin = journal::target(&self.chat.pins)?;
        let (file, text) = self.journal_source()?;
        ensure!(
            pin.project_file.as_ref() == Some(&file),
            "{}",
            tr!("research.return")
        );
        journal::current(pin, &text)
    }

    fn prepare_reviewer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use conversation::research::reviewer::manuscript;
        if !self.can_prepare(w, cx) {
            return;
        }
        let mut read_file = None;
        let selected = if let Some((location, excerpt)) = self.selected_text(cx) {
            Some(manuscript(location, excerpt))
        } else if self.chat.pins.iter().any(Attachment::source) {
            None
        } else if let Some(tab) = self.active_tab() {
            match tab.kind {
                Kind::Tex | Kind::Text if !tab.large => {
                    Some(manuscript(tab.rel.clone(), tab.syntax.text.clone()))
                }
                Kind::Document | Kind::Pdf | Kind::Tex | Kind::Text => {
                    read_file = Some(tab.rel.clone());
                    None
                }
                _ => None,
            }
        } else {
            None
        };
        self.dismiss_selection(w, cx);
        let task = Builtin::Reviewer;
        self.prepare_chat(task.pin(), task.prompt(), w, cx);
        if let Some(source) = selected {
            self.chat.pins.push(source);
        }
        if let Some(rel) = read_file {
            match project::project_path(&self.root, &rel) {
                Ok(path) => self.queue_attachment(rel.clone(), path, Some(rel), cx),
                Err(e) => self.error(e, cx),
            }
        }
        cx.notify();
    }
    pub(super) fn clear_evidence(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for i in (0..self.chat.pins.len()).rev() {
            if self.chat.pins[i].evidence {
                self.remove_pin(i, w, cx);
            }
        }
    }

    fn resolve_claim(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use crate::conversation::research::verification;
        self.chat.resolution_id = self.chat.resolution_id.wrapping_add(1);
        let id = self.chat.resolution_id;
        let keys = verification::keys(&self.chat.draft(cx));
        self.clear_evidence(w, cx);
        let Some(task) = self
            .chat
            .pins
            .iter_mut()
            .find(|p| p.builtin == Some(Builtin::Verification))
        else {
            return;
        };
        self.chat.error.clear();
        task.resolved = Some(keys.clone());
        if keys.is_empty() {
            cx.notify();
            return;
        }
        let existing = self
            .chat
            .pins
            .iter()
            .filter_map(|p| p.project_file.clone())
            .collect();
        let files = self.files.clone();
        let buffers = self.bib_buffers();
        let root = self.root.clone();
        let generation = self.chat.pin_generation;
        self.chat.pending_pins += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let wanted = keys.clone();
            let result = cx
                .background_spawn(async move {
                    verification::resolve(&root, &files, buffers, &wanted, &existing)
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                if generation != s.chat.pin_generation {
                    return;
                }
                s.chat.pending_pins -= 1;
                cx.notify();
                let Some(task) = s
                    .chat
                    .pins
                    .iter_mut()
                    .find(|p| p.builtin == Some(Builtin::Verification))
                else {
                    return;
                };
                if id != s.chat.resolution_id || task.resolved.as_ref() != Some(&keys) {
                    return;
                }
                match result {
                    Ok(pins) => {
                        for pin in pins {
                            s.add_pin(pin, cx)
                        }
                    }
                    Err(e) => {
                        task.resolved = None;
                        s.chat.error = tr!("research.resolve", e = e);
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn sources_bar(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let task = self.chat.builtin()?;
        let n = self.chat.pins.iter().filter(|pin| pin.source()).count();
        let count = crate::i18n::count("noun.sources", n);
        let invalid = self.chat.pins.iter().filter(|p| p.unavailable).count();
        let mut status = format!("{} · {count}", task.display_name());
        if invalid > 0 {
            status.push_str(&tr!("research.unavailable_count", invalid = invalid));
        }

        Some(
            row()
                .w_full()
                .gap(px(6.))
                .px(px(12.))
                .pt(px(6.))
                .flex_shrink_0()
                .child(
                    label(status, 12., 16.)
                        .truncate()
                        .flex_1()
                        .text_color(p.secondary),
                )
                .when(task == Builtin::Verification, |r| {
                    r.child(
                        button("resolve-citations")
                            .px(px(8.))
                            .h(px(26.))
                            .bg(p.hover)
                            .child(label(tr!("comments.resolve"), 12., 16.))
                            .tooltip(tr!("research.update"))
                            .on_click(cx.listener(|s, _, w, cx| s.resolve_claim(w, cx))),
                    )
                })
                .child(
                    button("add-sources")
                        .px(px(8.))
                        .h(px(26.))
                        .bg(p.hover)
                        .child(icon("paperclip", 13.))
                        .child(label(
                            if task == Builtin::Journal {
                                tr!("research.guidelines")
                            } else {
                                tr!("research.sources")
                            },
                            12.,
                            16.,
                        ))
                        .tooltip(if task == Builtin::Journal {
                            tr!("research.journal_note")
                        } else {
                            tr!("research.papers")
                        })
                        .on_click(cx.listener(|_, _, w, cx| {
                            paths(false, true, w, cx, |s, files, w, cx| {
                                s.attach_chat(files, w, cx)
                            })
                        })),
                ),
        )
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    async fn choose_research(
        d: &mut crate::exercise::Driver<'_, Self>,
        task: Builtin,
    ) -> Result<()> {
        d.change(|s, w, cx| {
            let question = s.chat.draft(cx);
            let draft = if question.is_empty() {
                question
            } else {
                format!(" {question}")
            };
            s.chat.set(draft, w, cx);
            s.focus_chat(w, cx);
            s.chat
                .input
                .update(cx, |f, cx| f.set_selected_range(0..0, cx));
        })?;
        d.type_text("/").await?;
        let index = d
            .read(|s, cx| {
                s.completions(cx).iter().position(|item| {
                    item.label == format!("/{}", task.title().to_lowercase().replace(' ', "-"))
                })
            })?
            .context("Missing research slash command")?;
        d.shot("research-slash")?;
        if task == Builtin::Literature {
            let at = d
                .read(|s, _| {
                    let scroll = &s.chat.suggest_scroll;
                    scroll
                        .bounds_for_item(index + 2)
                        .map(|item| item.center() + scroll.offset())
                })?
                .context("Missing literature review row")?;
            d.click(at.x.into(), at.y.into()).await?;
        } else {
            for _ in 0..index {
                d.key("down").await?;
            }
            d.key("enter").await?;
        }
        d.until("Inspectable research draft", |s, _| {
            s.chat.builtin() == Some(task) && !s.chat.animating()
        })
        .await
    }

    pub(in crate::workspace) async fn exercise_literature(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let folder = root.clone();
        d.cx.background_spawn(async move { conversation::research::fixtures::papers(&folder) })
            .await?;
        let old = fs::read(root.join("main.tex"))?;
        d.change(|s, w, cx| {
            s.settings.model = "literature".into();
            s.settings.use_responses = true;
            s.refresh_project(w, cx);
            s.new_chat(w, cx);
            s.chat.set("Does feedback improve recall?".into(), w, cx);
        })?;
        d.until("New chat", |s, _| !s.chat.animating()).await?;
        Self::choose_research(d, Builtin::Literature).await?;
        d.change(|s, w, cx| {
            s.submit_chat(w, cx);
        })?;
        ensure!(
            d.read(|s, _| s.chat.error.contains("Select papers") && !s.chat.busy())?,
            "Require source selection"
        );
        d.change(|s, w, cx| {
            s.attach_chat(
                ["alfa.pdf", "beta.pdf", "damaged.pdf"]
                    .map(|file| root.join(file))
                    .to_vec(),
                w,
                cx,
            );
        })?;
        d.until("Read two papers and identify the third", |s, _| {
            s.chat.pending_pins == 0
        })
        .await?;
        ensure!(
            d.read(|s, cx| !s.chat.busy()
                && s.chat.pins.len() == 4
                && s.chat.pins.iter().any(|p| p.unavailable)
                && s.chat.draft(cx).contains("Does feedback improve recall?"))?,
            "Chosen papers and question should be visible"
        );
        d.change(|s, w, cx| {
            let i = s
                .chat
                .pins
                .iter()
                .position(|p| p.label == "beta.pdf")
                .unwrap();
            s.remove_pin(i, w, cx);
            s.queue_attachment(
                "$beta.pdf".into(),
                root.join("beta.pdf"),
                Some("beta.pdf".into()),
                cx,
            );
            s.focus_chat(w, cx);
        })?;
        d.until("Reattach project source", |s, _| s.chat.pending_pins == 0)
            .await?;
        d.type_text(" compare").await?;
        d.shot("literature-draft")?;
        d.key("enter").await?;
        d.until("Source-grounded synthesis", |s, _| !s.chat.busy())
            .await?;
        ensure!(
            d.read(|s, _| s.chat.error.is_empty()
                && s.chat
                    .current
                    .messages
                    .last()
                    .is_some_and(|m| m.text.contains("trial, p. 1")
                        && m.text.contains("beta, p. 2")
                        && m.text.contains("damaged.pdf")))?
                && fs::read(root.join("main.tex"))? == old,
            "Missing traceable synthesis or unexpected edit"
        );
        d.shot("literature-result")?;
        eprintln!(
            "✓ Two selected studies, independent bibliography keys, PDF page labels and unreadable source"
        );
        Ok(())
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_verification(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let file = root.join("claims.tex");
        let claim = r"Feedback improved recall by 12 points \cite{trial}.";
        fs::write(&file, claim)?;
        d.change(|s, w, cx| {
            s.settings.model = "verification".into();
            s.new_chat(w, cx);
            s.refresh_project(w, cx);
            s.open_tab("claims.tex".into(), w, cx);
            s.active_editor()
                .unwrap()
                .update(cx, |e, cx| e.set_selected_range(0..claim.len(), cx));
        })?;
        Self::choose_research(d, Builtin::Verification).await?;
        d.until("Resolve the selected claim", |s, _| {
            s.chat.pending_pins == 0 && !s.chat.animating()
        })
        .await?;
        ensure!(
            d.read(|s, cx| s.chat.pins.len() == 2
                && s.chat.draft(cx).contains(claim)
                && s.chat.pins[1].label == "trial · alfa.pdf"
                && !s.chat.busy())?,
            "Claim and traceable source"
        );
        d.shot("verify-source")?;
        d.change(|s, w, cx| s.submit_chat(w, cx))?;
        d.until("Supported claim", |s, _| !s.chat.busy()).await?;
        ensure!(
            d.read(|s, _| s
                .chat
                .current
                .messages
                .last()
                .is_some_and(|m| m.text.contains("Supported") && m.text.contains("p. 1")))?,
            "Expected a traceable verdict"
        );
        d.change(|s, w, cx| {
            s.new_chat(w, cx);
            s.prepare_research(Builtin::Verification, w, cx);
        })?;
        d.until("Refresh evidence", |s, _| s.chat.pending_pins == 0)
            .await?;
        d.change(|s, w, cx| {
            let draft = s.chat.draft(cx).replace("trial", "unrelated");
            s.chat.set(draft, w, cx);
            s.submit_chat(w, cx)
        })?;
        ensure!(
            d.read(|s, _| s.chat.error.contains("Resolve") && !s.chat.busy())?,
            "Block outdated sources"
        );
        d.change(|s, w, cx| s.resolve_claim(w, cx))?;
        d.until("Bibliography only", |s, _| s.chat.pending_pins == 0)
            .await?;
        ensure!(
            d.read(|s, _| s.chat.pins.len() == 2
                && s.chat.pins[1].label == "unrelated · Metadata only")?,
            "Update the source list"
        );
        d.change(|s, w, cx| {
            s.settings.model.clear();
            s.submit_chat(w, cx);
        })?;
        d.frame().await?;
        ensure!(
            d.read(|s, _| !s.chat.busy()
                && s.chat
                    .current
                    .messages
                    .last()
                    .is_some_and(|m| m.text.contains("Unverifiable") && !m.text.contains("p. 1")))?
                && fs::read_to_string(file)? == claim,
            "Handle missing evidence offline"
        );
        d.shot("verify-gap")?;
        eprintln!("✓ Selected claim → matched paper → stale citation guard → offline metadata gap");
        Ok(())
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_journal(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        use conversation::research::journal::{GUIDE, SAMPLE};
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let file = root.join("pilot.tex");
        fs::write(&file, SAMPLE)?;
        fs::write(root.join("guide.md"), GUIDE)?;
        d.change(|s, w, cx| {
            s.new_chat(w, cx);
            s.settings.model.clear();
            s.settings.realtime = false;
            s.settings.auto_format = true;
            s.chat.permission_mode = conversation::PermissionMode::FullAccess;
            s.refresh_project(w, cx);
            s.open_tab("pilot.tex".into(), w, cx);
        })?;
        d.until("Journal chat", |s, _| !s.chat.animating()).await?;
        Self::choose_research(d, Builtin::Journal).await?;
        d.change(|s, w, cx| s.submit_chat(w, cx))?;
        ensure!(
            d.read(|s, _| !s.chat.busy()
                && s.chat.error.contains("Which journal")
                && s.chat.pins.len() == 2)?,
            "Missing guidelines should keep the prompt and manuscript"
        );
        d.frame().await?;
        d.shot("journal-guidelines")?;
        d.change(|s, w, cx| {
            s.settings.model = "journal".into();
            s.attach_chat(vec![root.join("guide.md")], w, cx);
        })?;
        d.until("Guidelines", |s, _| s.chat.pending_pins == 0)
            .await?;
        d.change(|s, w, cx| s.submit_chat(w, cx))?;
        d.until("Formatting proposal", |s, _| {
            s.chat.approval.is_some() || !s.chat.busy()
        })
        .await?;
        ensure!(
            d.read(|s, _| s.chat.approval.is_some())? && fs::read_to_string(&file)? == SAMPLE,
            "Review before migration"
        );
        d.frame().await?;
        d.shot("journal-proposal")?;
        let approve = d.read(|s, _| s.chat.layout.answer.get())?;
        d.click(approve.x.into(), approve.y.into()).await?;
        d.until("Compile after approval", |s, _| !s.chat.busy())
            .await?;
        ensure!(
            d.read(|s, _| s.chat.error.is_empty()
                && s.chat.review.for_file("pilot.tex").is_some()
                && s.build
                    .report
                    .as_ref()
                    .is_some_and(|r| r.pdf.as_deref() == Some("pilot.pdf"))
                && s.chat
                    .current
                    .messages
                    .last()
                    .is_some_and(|m| m.text.contains("Compilation succeeded"))
                && !s.settings.realtime
                && s.settings.auto_format)?
                && fs::read_to_string(&file)?
                    == SAMPLE.replace("{article}", "[11pt,twocolumn]{article}"),
            "Expected a checked preamble edit"
        );
        d.frame().await?;
        d.shot("journal-review")?;
        d.change(|s, w, cx| s.decide_review(None, false, w, cx))?;
        d.until("Recompile after revert", |s, _| s.build.job.is_none())
            .await?;
        ensure!(
            d.read(|s, _| s.chat.review.is_empty())? && fs::read_to_string(file)? == SAMPLE,
            "Exact manuscript restoration"
        );
        eprintln!(
            "✓ Missing journal guidelines, preamble approval, explicit PDF check and full revert"
        );
        Ok(())
    }

    pub(in crate::workspace) async fn exercise_reviewer(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        use conversation::research::reviewer::SAMPLE;
        let file = crate::exercise::sandbox()?.join("projects/sample/manuscript.tex");
        let original = format!("{SAMPLE}\nprivate appendix");
        fs::write(&file, &original)?;
        d.change(|s, w, cx| {
            s.new_chat(w, cx);
            s.settings.model = "reviewer".into();
            s.chat.permission_mode = conversation::PermissionMode::FullAccess;
            s.refresh_project(w, cx);
            s.open_tab("manuscript.tex".into(), w, cx);
            s.active_editor()
                .unwrap()
                .update(cx, |e, cx| e.set_selected_range(0..SAMPLE.len(), cx));
            s.chat.set("Consider the comparison group.".into(), w, cx);
        })?;
        d.until("Manuscript selected", |s, cx| {
            !s.chat.animating() && s.selected_text(cx).is_some()
        })
        .await?;
        Self::choose_research(d, Builtin::Reviewer).await?;
        ensure!(
            d.read(|s, cx| s.chat.pins.len() == 2
                && s.chat.pins[1].text == SAMPLE
                && s.chat.draft(cx).ends_with("Consider the comparison group.")
                && s.chat.request_permission() == conversation::PermissionMode::ReadOnly
                && !s.chat.busy())?,
            "Reviewer uses only the selected text and keeps draft"
        );
        d.shot("reviewer-input")?;
        d.change(|s, w, cx| s.submit_chat(w, cx))?;
        d.until("Advisory review", |s, _| !s.chat.busy()).await?;
        ensure!(
            d.read(|s, _| s.chat.error.is_empty()
                && s.chat.review.is_empty()
                && s.chat
                    .current
                    .messages
                    .last()
                    .is_some_and(|m| m.text.contains("unsupported")
                        && m.text.contains("Limitations")
                        && m.text.contains("Conclusion, line 6")))?
                && fs::read_to_string(&file)? == original,
            "Expected advisory manuscript findings"
        );
        d.shot("reviewer-result")?;
        eprintln!(
            "✓ Read-only review, limited excerpt, traceable unsupported conclusion and missing section"
        );
        Ok(())
    }
}
