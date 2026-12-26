use super::*;
use crate::bibliography::doi::{self, Proposal};

pub(super) struct Import {
    input: Entity<InputState>,
    key: Entity<InputState>,
    proposal: Option<Proposal>,
    existing: doi::Existing,
    failed_key: Option<String>,
    error: Option<String>,
    loading: Option<Task<()>>,
}

impl Import {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let input_field = input("input.doi", w, cx);
        let key = input("input.bib_key", w, cx);
        cx.subscribe(&input_field, |s, _, event: &InputEvent, cx| {
            if s.dialog != Some(Dialog::Doi) {
                return;
            }
            if matches!(event, InputEvent::Change) {
                s.citations.doi.clear();
                cx.notify()
            }
        })
        .detach();
        cx.subscribe(&key, |s, _, event: &InputEvent, cx| {
            if s.dialog == Some(Dialog::Doi) && matches!(event, InputEvent::Change) {
                s.citations.doi.error = None;
                cx.notify()
            }
        })
        .detach();
        Self {
            input: input_field,
            key,
            proposal: None,
            existing: Default::default(),
            failed_key: None,
            error: None,
            loading: None,
        }
    }
    pub(super) fn clear(&mut self) {
        self.failed_key = None;
        self.existing = Default::default();
        self.proposal = None;
        self.error = None;
        self.loading = None;
    }
}

impl Workspace {
    pub(in crate::workspace) fn open_doi(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.citations.clear();
        self.menu = None;
        self.dialog = Some(Dialog::Doi);
        let field = &self.citations.doi.input;
        set_input(field, "", w, cx);
        focus_input(field, w, cx);
        cx.notify()
    }

    pub(in crate::workspace) fn doi_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key != "enter" || !self.citations.doi.input.focus_handle(cx).is_focused(w) {
            return false;
        }
        self.fetch_doi(w, cx);
        true
    }
    fn fetch_doi(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.citations.doi.loading.is_some() {
            return;
        }
        self.citations.doi.clear();
        let id = match doi::normalize(&value(&self.citations.doi.input, cx)) {
            Ok(id) => id,
            Err(e) => {
                self.citations.doi.error = Some(e.to_string());
                cx.notify();
                return;
            }
        };
        let root = self.root.clone();
        let buffers = self.bib_buffers();
        self.citations.doi.loading = Some(cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let files = bib::files(&root, &project::scan(&root)?, buffers)?;
                    let existing = doi::Existing::new(bib::catalog(&files));
                    let metadata = doi::fetch(&id)?;
                    Ok::<_, anyhow::Error>((
                        Proposal::from_metadata(&id, &metadata)?,
                        files,
                        existing,
                    ))
                })
                .await;
            let _ = this.update_in(cx, |s, w, cx| s.loaded_doi(result, w, cx));
        }));
        cx.notify()
    }

    fn loaded_doi(
        &mut self,
        result: Result<(Proposal, Files, doi::Existing)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog != Some(Dialog::Doi) {
            return;
        }
        let picker = &mut self.citations;
        picker.doi.loading = None;
        match result {
            Err(e) => picker.doi.error = Some(e.to_string()),
            Ok((proposal, files, existing)) => {
                if doi::normalize(&value(&picker.doi.input, cx))
                    .ok()
                    .as_deref()
                    != Some(&proposal.id)
                {
                    return;
                }
                picker.files = files;
                picker.doi.existing = existing;
                set_input(&picker.doi.key, proposal.suggested.clone(), w, cx);
                picker.doi.proposal = Some(proposal);
                picker.doi.error = None;
                picker.reset();
            }
        }
        cx.notify()
    }

    fn doi_record(&self, cx: &App) -> Result<Record> {
        let picker = &self.citations;
        let proposal = picker
            .doi
            .proposal
            .as_ref()
            .context(tr!("doi.lookup_first"))?;
        ensure!(
            doi::normalize(&value(&picker.doi.input, cx))? == proposal.id,
            "{}",
            tr!("doi.changed")
        );
        proposal.record(value(&picker.doi.key, cx).trim())
    }

    fn apply_doi(&mut self, path: &str, w: &mut Window, cx: &mut Context<Self>) {
        let result = self.doi_record(cx).and_then(|entry| {
            self.citations.doi.existing.check(&entry)?;
            let preview = std::mem::take(&mut self.citations.files);
            let result = self.import_record(&entry, path, &preview, w, cx);
            self.citations.files = preview;
            result
        });
        match result {
            Err(e) => {
                self.citations.doi.failed_key = Some(value(&self.citations.doi.key, cx));
                self.citations.doi.error = Some(e.to_string())
            }
            Ok(()) => {
                self.dismiss(w, cx);
                self.bibliography_notice(path, cx);
            }
        }
        cx.notify()
    }

    pub(in crate::workspace) fn doi_card(
        &self,
        card: Div,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let picker = &self.citations;
        let form = &picker.doi;
        let mut card = card
            .id("doi-dialog")
            .role(Role::Dialog)
            .aria_label(tr!("doi.title"))
            .w(px(608.))
            .p(px(18.))
            .gap(px(10.))
            .child(
                row().child(title(tr!("doi.title"))).child(spacer()).child(
                    icon_btn("close-doi", "x", p)
                        .tooltip(tr!("common.close"))
                        .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                ),
            )
            .child(label(tr!("doi.note"), 13., 18.).text_color(p.secondary))
            .child(
                row()
                    .gap(px(8.))
                    .child(spacer().child(field(&form.input, p)))
                    .child(
                        primary_button("lookup-doi")
                            .disabled(form.loading.is_some())
                            .child(if form.loading.is_some() {
                                tr!("doi.looking")
                            } else {
                                tr!("doi.lookup")
                            })
                            .on_click(cx.listener(|s, _, w, cx| s.fetch_doi(w, cx))),
                    ),
            );
        let mut error = form.error.clone().filter(|_| {
            form.failed_key
                .as_ref()
                .is_none_or(|k| *k == value(&form.key, cx))
        });
        if form.proposal.is_some() {
            card = card.child(
                row()
                    .gap(px(10.))
                    .child(label(tr!("input.bib_key"), 13., 18.).text_color(p.secondary))
                    .child(spacer().child(field(&form.key, p))),
            );
            match self.doi_record(cx) {
                Ok(record) => {
                    card = card.child(
                        div()
                            .id("doi-preview")
                            .max_h(px(210.))
                            .overflow_y_scroll()
                            .rounded(px(10.))
                            .bg(p.hover)
                            .p(px(12.))
                            .child(label(record.raw.clone(), 13., 19.).font_family(MONO)),
                    );
                    if let Err(e) = form.existing.check(&record) {
                        error = Some(e.to_string())
                    } else {
                        let mut files = col()
                            .id("doi-destinations")
                            .gap(px(3.))
                            .max_h(px(110.))
                            .overflow_y_scroll();
                        for (i, path) in bib::destinations(
                            &picker.files,
                            &self.links,
                            self.reference_options.main.as_deref(),
                            &Default::default(),
                        )
                        .into_iter()
                        .enumerate()
                        {
                            let name = if picker.files.contains_key(&path) {
                                path.clone()
                            } else {
                                tr!("doi.new", path = path)
                            };
                            files = files.child(
                                row()
                                    .id(("doi-bib", i))
                                    .h(px(34.))
                                    .px(px(10.))
                                    .rounded(px(8.))
                                    .gap(px(8.))
                                    .cursor_pointer()
                                    .flex_shrink_0()
                                    .hover(move |s| s.bg(p.hover))
                                    .child(icon("file-text", 14.))
                                    .child(label(name, 14., 18.).truncate())
                                    .child(spacer())
                                    .child(label(tr!("doi.add"), 13., 18.).text_color(p.accent))
                                    .on_click(
                                        cx.listener(move |s, _, w, cx| s.apply_doi(&path, w, cx)),
                                    ),
                            );
                        }
                        card = card
                            .child(label(tr!("doi.destination"), 13., 18.).text_color(p.secondary))
                            .child(files);
                    }
                }
                Err(e) => error = Some(e.to_string()),
            }
        }
        if let Some(error) = error {
            card = card.child(label(error, 13., 18.).text_color(p.secondary))
        }
        overlay().child(card)
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_doi(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let path = root.join("doi.bib");
        let original = "@book{existing, title={Prior entry}}\n";
        fs::write(&path, original)?;
        let id = "10.1234/sample";
        let metadata = serde_json::json!({"DOI":id,"title":"Máy tính & khoa học","author":[{"family":"Trần","given":"Hà"}],"type":"article-journal","issued":{"date-parts":[[2026]]}});
        for cancel in [true, false] {
            d.change(|s, w, cx| {
                s.load_files(cx);
                s.open_doi(w, cx)
            })?;
            d.frame().await?;
            d.type_text("invalid").await?;
            ensure!(
                d.read(|s, cx| value(&s.citations.doi.input, cx) == "invalid")?,
                "DOI field must receive text"
            );
            d.key("enter").await?;
            ensure!(d.read(|s,_|s.citations.doi.error.is_some() && s.citations.doi.loading.is_none())?,"Expected validation feedback for invalid DOI, pass {cancel}");
            d.change(|s, w, cx| {
                set_input(
                    &s.citations.doi.input,
                    format!("https://doi.org/{id}"),
                    w,
                    cx,
                )
            })?;
            d.frame().await?;
            d.change(|s, w, cx| s.loaded_doi(Err(anyhow::anyhow!("Offline")), w, cx))?;
            ensure!(fs::read_to_string(&path)? == original);
            d.change(|s, w, cx| -> Result<()> {
                let files = bib::files(&root, &s.files, s.bib_buffers())?;
                let existing = doi::Existing::new(bib::catalog(&files));
                s.loaded_doi(
                    Ok((Proposal::from_metadata(id, &metadata)?, files, existing)),
                    w,
                    cx,
                );
                set_input(&s.citations.doi.key, "existing", w, cx);
                Ok(())
            })??;
            d.frame().await?;
            d.change(|s, w, cx| s.apply_doi("doi.bib", w, cx))?;
            ensure!(d.read(|s, _| {
                s.citations
                    .doi
                    .error
                    .as_ref()
                    .is_some_and(|e| e.contains("existing"))
            })?);
            ensure!(fs::read_to_string(&path)? == original);
            d.change(|s, w, cx| {
                s.citations.doi.key.update(cx, |key, cx| {
                    key.set_selected_range(0..8, cx);
                    key.focus(w, cx);
                })
            })?;
            d.frame().await?;
            d.type_text("tran2026").await?;
            ensure!(
                d.read(|s, cx| s.citations.doi.error.is_none()
                    && value(&s.citations.doi.key, cx) == "tran2026")?,
                "Clear the previous conflict after editing the key"
            );
            d.frame().await?;
            if cancel {
                d.shot("doi-import")?;
                d.key("escape").await?;
                ensure!(fs::read_to_string(&path)? == original)
            } else {
                d.change(|s, w, cx| s.apply_doi("doi.bib", w, cx))?;
                let text = fs::read_to_string(&path)?;
                ensure!(
                    text.starts_with(original)
                        && text.contains("Trần, Hà")
                        && text.contains("tran2026")
                );
            }
        }
        fs::remove_file(path)?;
        d.change(|s, _, cx| s.load_files(cx))?;
        eprintln!("✓ DOI input, failure, conflicting key, cancellation and Unicode import");
        Ok(())
    }
}
