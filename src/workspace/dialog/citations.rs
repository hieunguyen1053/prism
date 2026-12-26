mod doi;
use super::*;
use crate::bibliography::{self as bib, Files, Record};
use gpui_component::input::Rope;

struct Target {
    editor: EntityId,
    source: Rope,
    slot: Range<usize>,
    inside: bool,
}

pub(in crate::workspace) struct Picker {
    doi: doi::Import,
    field: Entity<InputState>,
    target: Option<Target>,
    files: Files,
    entries: Vec<Record>,
    selected: usize,
    scroll: ScrollHandle,
    import: Option<Record>,
    message: String,
    load: Option<Task<()>>,
}

impl Picker {
    pub fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let field = input("Search key, author, title or year…", w, cx);
        cx.subscribe_in(&field, w, |s, _, ev: &InputEvent, w, cx| {
            if s.dialog != Some(Dialog::Citations) {
                return;
            }
            match ev {
                InputEvent::Change => s.citations.reset(),
                InputEvent::PressEnter { .. } => s.pick_reference(s.citations.selected, w, cx),
                _ => return,
            }
            cx.notify()
        })
        .detach();
        Self {
            doi: doi::Import::new(w, cx),
            field,
            target: None,
            files: Default::default(),
            entries: vec![],
            selected: 0,
            scroll: ScrollHandle::new(),
            import: None,
            message: String::new(),
            load: None,
        }
    }
    fn reset(&mut self) {
        self.selected = 0;
        self.scroll.set_offset(point(px(0.), px(0.)));
    }
    pub fn clear(&mut self) {
        self.doi.clear();
        self.load = None;
        self.target = None;
        self.entries.clear();
        self.files.clear();
        self.import = None;
        self.reset();
    }
    fn hits(&self, cx: &App) -> Vec<&Record> {
        let query = value(&self.field, cx).to_lowercase();
        self.entries
            .iter()
            .filter(|r| r.matches(query.trim()))
            .take(100)
            .collect()
    }
    fn destinations(&self) -> Vec<String> {
        if self.files.is_empty() {
            vec!["references.bib".to_owned()]
        } else {
            self.files.keys().cloned().collect()
        }
    }
    pub fn move_by(&mut self, by: isize, cx: &App) {
        let count = if self.import.is_some() {
            self.destinations().len()
        } else {
            self.hits(cx).len()
        };
        if count > 0 {
            self.selected = (self.selected as isize + by).rem_euclid(count as isize) as usize;
            self.scroll.scroll_to_item(self.selected);
        }
    }
}

impl Workspace {
    pub(in crate::workspace) fn citation_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match key {
            "up" | "down" => self.citations.move_by(if key == "up" { -1 } else { 1 }, cx),
            "enter" if self.citations.import.is_some() => {
                self.pick_reference(self.citations.selected, w, cx)
            }
            _ => return false,
        }
        cx.notify();
        true
    }
    pub(in crate::workspace) fn bib_buffers(&self) -> Files {
        self.tabs
            .iter()
            .filter(|t| t.kind == Kind::Bib && !t.large)
            .map(|t| (t.rel.clone(), t.syntax.text.clone()))
            .collect()
    }

    pub(in crate::workspace) fn open_citations(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else {
            return;
        };
        let visible = editor.read(cx);
        let source = visible.text().clone();
        let text = &self.active_tab().unwrap().syntax.text;
        let slot = bib::cite_slot(text, visible.cursor());
        let initial = slot
            .clone()
            .and_then(|r| text.get(r))
            .unwrap_or("")
            .to_owned();
        let target = Target {
            editor: editor.entity_id(),
            source,
            inside: slot.is_some(),
            slot: slot.unwrap_or_else(|| visible.selected_range()),
        };
        let synced = self
            .settings
            .zotero_user
            .as_ref()
            .map(|(id, _)| bib::synced(&self.store, &self.root, id))
            .transpose();
        let root = self.root.clone();
        let inventory = self.files.clone();
        let buffers = self.bib_buffers();
        self.menu = None;
        self.dialog = Some(Dialog::Citations);
        self.citations.clear();
        self.citations.target = Some(target);
        self.citations.message = "Reading local references…".into();
        set_input(&self.citations.field, initial.clone(), w, cx);
        self.citations.field.update(cx, |f, cx| {
            f.set_selected_range(0..initial.len(), cx);
            f.focus(w, cx);
        });
        self.citations.load = Some(cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    let files = bib::files(&root, &inventory, buffers)?;
                    let entries = bib::catalog(&files, &synced?.unwrap_or_default());
                    Ok::<_, anyhow::Error>((files, entries))
                })
                .await;
            let _ = view.update(cx, |s, cx| {
                if s.dialog != Some(Dialog::Citations) {
                    return;
                }
                match result {
                    Ok((files, entries)) => {
                        s.citations.entries = entries;
                        s.citations.files = files;
                        s.citations.message.clear();
                    }
                    Err(e) => s.citations.message = format!("Could not load references. {e}"),
                }
                cx.notify()
            });
        }));
        cx.notify()
    }

    pub(in crate::workspace) fn import_record(
        &mut self,
        record: &Record,
        path: &str,
        preview: &Files,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let current = bib::files(&self.root, &project::scan(&self.root)?, self.bib_buffers())?;
        bib::validate_import(&current, path, record, preview)?;
        let before = current.get(path);
        let text = bib::append(before.map_or("", String::as_str), record);
        if let Some(t) = self.tabs.iter().find(|t| t.rel == path) {
            ensure!(
                project::read(&self.root, path)? == t.saved,
                "Bibliography changed on disk. Resolve the conflict before importing."
            );
            let editor = t.editor.clone().context("Bibliography is unavailable")?;
            let at = t.syntax.text.len();
            editor.update(cx, |ed, cx| {
                ed.set_selected_range(at..at, cx);
                ed.replace(text[at..].to_owned(), w, cx);
            });
            self.changed_by(&editor, local_history::Source::Bibliography, w, cx);
        } else {
            bib::write_import(&self.root, path, before, &text)?;
            self.record_history(
                path,
                before.map(String::as_str),
                Some(&text),
                local_history::Source::Bibliography,
                cx,
            );
            self.load_files(cx);
        }
        Ok(())
    }

    pub(in crate::workspace) fn pick_reference(
        &mut self,
        i: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(err) = self.choose_record(i, w, cx) {
            self.citations.message = err.to_string();
            cx.notify()
        }
    }

    fn choose_record(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let picking_file = self.citations.import.is_some();
        let Some(entry) = self
            .citations
            .import
            .clone()
            .or_else(|| self.citations.hits(cx).get(i).cloned().cloned())
        else {
            return Ok(());
        };
        let target = self
            .citations
            .target
            .as_ref()
            .context("Reopen reference search.")?;
        ensure!(
            self.active_editor().is_some_and(
                |e| e.entity_id() == target.editor && e.read(cx).text() == &target.source
            ),
            "The source changed. Reopen reference search."
        );
        let range = target.slot.clone();
        let new_text = if target.inside {
            entry.key.clone()
        } else {
            format!("\\cite{{{}}}", entry.key)
        };
        if entry.zotero {
            if !picking_file {
                self.citations.import = Some(entry);
                self.citations.reset();
                self.citations.message.clear();
                self.focus.focus(w, cx);
                cx.notify();
                return Ok(());
            }
            let destinations = self.citations.destinations();
            let path = destinations.get(i).context("Choose a destination.")?;
            let files = std::mem::take(&mut self.citations.files);
            let result = self.import_record(&entry, path, &files, w, cx);
            self.citations.files = files;
            result?;
        } else {
            let current = bib::files(&self.root, &self.files, self.bib_buffers())?;
            ensure!(
                current.get(&entry.origin) == self.citations.files.get(&entry.origin),
                "Bibliography changed. Reopen reference search."
            );
        }
        self.dismiss(w, cx);
        let end = range.start + new_text.len();
        self.replace(range, new_text, Some(end..end), w, cx);
        Ok(())
    }

    pub(super) fn citation_card(&self, card: Div, p: Palette, cx: &mut Context<Self>) -> Div {
        let picker = &self.citations;
        let mut card = card.w(px(600.)).p(px(16.)).gap(px(10.)).child(
            row()
                .child(title(if picker.import.is_some() {
                    "Import from Zotero"
                } else {
                    "Find a reference"
                }))
                .child(spacer())
                .when(picker.import.is_none(), |s| {
                    s.child(
                        button("import-doi")
                            .h(px(26.))
                            .text_color(p.focus)
                            .child("Import DOI…")
                            .on_click(cx.listener(|s, _, w, cx| s.open_doi(w, cx))),
                    )
                })
                .child(
                    icon_btn("cancel-citation", "x", p)
                        .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                ),
        );
        let mut list = col()
            .id("reference-list")
            .max_h(px(328.))
            .overflow_y_scroll()
            .track_scroll(&picker.scroll)
            .gap(px(3.));
        if let Some(entry) = &picker.import {
            card = card
                .child(
                    title(if entry.title.is_empty() {
                        entry.key.clone()
                    } else {
                        entry.title.clone()
                    })
                    .truncate(),
                )
                .child(
                    label(
                        [
                            entry.author.as_str(),
                            entry.year.as_str(),
                            entry.origin.as_str(),
                        ]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("  ·  "),
                        13.,
                        19.,
                    )
                    .text_color(p.secondary)
                    .truncate(),
                )
                .child(label(
                    format!(
                        "Add {} to the selected bibliography and cite it in the document.",
                        entry.key
                    ),
                    13.,
                    19.,
                ));
            for (i, path) in picker.destinations().into_iter().enumerate() {
                let name = if picker.files.contains_key(&path) {
                    path
                } else {
                    format!("{path} (new file)")
                };
                list = list.child(
                    row()
                        .id(("import-bib", i))
                        .h(px(36.))
                        .flex_shrink_0()
                        .px(px(12.))
                        .rounded(px(8.))
                        .when(i == picker.selected, |s| s.bg(p.active))
                        .gap(px(8.))
                        .child(icon("file-text", 15.))
                        .child(label(name, 14., 20.).truncate())
                        .child(spacer())
                        .child(label("Import and cite", 13., 18.).text_color(p.focus))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.hover))
                        .on_click(cx.listener(move |s, _, w, cx| s.pick_reference(i, w, cx))),
                );
            }
        } else {
            card = card.child(field(&picker.field, p));
            let hits = picker.hits(cx);
            if hits.is_empty() && picker.message.is_empty() {
                list = list.child(
                    center()
                        .py(px(16.))
                        .text_color(p.muted)
                        .child("No matching references"),
                );
            }
            for (i, entry) in hits.into_iter().enumerate() {
                list = list.child(
                    col()
                        .id(("reference", i))
                        .rounded(px(9.))
                        .px(px(12.))
                        .py(px(7.))
                        .gap(px(3.))
                        .flex_shrink_0()
                        .when(i == picker.selected, |s| s.bg(p.active))
                        .hover(move |s| s.bg(p.hover))
                        .cursor_pointer()
                        .child(
                            row()
                                .gap(px(8.))
                                .child(
                                    title(if entry.title.is_empty() {
                                        entry.key.clone()
                                    } else {
                                        entry.title.clone()
                                    })
                                    .truncate(),
                                )
                                .child(spacer())
                                .child(label(entry.year.clone(), 13., 18.).text_color(p.secondary)),
                        )
                        .child(
                            row()
                                .gap(px(10.))
                                .child(
                                    label(entry.key.clone(), 12., 18.)
                                        .font_family(MONO)
                                        .text_color(p.focus),
                                )
                                .child(
                                    label(entry.author.clone(), 12., 18.)
                                        .text_color(p.secondary)
                                        .truncate(),
                                )
                                .child(spacer())
                                .child(
                                    label(entry.origin.clone(), 12., 18.)
                                        .max_w(px(185.))
                                        .text_color(p.muted)
                                        .truncate(),
                                ),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| s.pick_reference(i, w, cx))),
                );
            }
        }
        overlay().child(
            card.child(list)
                .when(!picker.message.is_empty(), |s| {
                    s.child(label(picker.message.clone(), 13., 18.).text_color(p.secondary))
                })
                .child(
                    label("↑ ↓  Choose     Enter  Select     Esc  Cancel", 12., 18.)
                        .text_color(p.muted),
                ),
        )
    }
}

#[cfg(feature = "visual-tests")]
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
            s.store.set(
                &format!("collection:{}:42:x", root.display()),
                &crate::zotero::Synced {
                    name: "Sample".to_owned(),
                    entries: std::collections::BTreeMap::from([(
                        "entry".to_owned(),
                        remote.to_owned(),
                    )]),
                    ..Default::default()
                },
            )?;
            s.load_files(cx);
            s.replace(0..source.len(), multi.into(), Some(at..at), w, cx);
            Ok((source, settings))
        })??;
        d.key("cmd-shift-c").await?;
        d.type_text("engines").await?;
        d.until("Search by title", |s, cx| {
            s.citations
                .hits(cx)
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
            d.until("Zotero cache", |s, cx| {
                s.citations
                    .hits(cx)
                    .first()
                    .is_some_and(|entry| entry.key == "cached")
            })
            .await?;
            d.key("enter").await?;
            ensure!(
                d.read(|s, _| s.citations.import.is_some())?,
                "Preview import"
            );
            d.key("down").await?;
            ensure!(d.read(|s, _| s.citations.destinations()[s.citations.selected] == "test.bib")?);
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
        })?;
        d.frame().await?;
        eprintln!("✓ local multi-citation search, cancel and import from cached Zotero");
        Ok(())
    }
}
