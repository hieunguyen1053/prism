use super::*;
use gpui_component::text::TextView;
mod convert;

#[derive(Clone)]
pub(super) struct Target {
    rel: String,
    editor: Option<EntityId>,
    source: Rope,
    range: Range<usize>,
    line: usize,
}

pub(super) struct Conversion {
    converted: Result<String>,
    targets: Vec<Target>,
    index: usize,
}

impl Conversion {
    pub(super) fn target(&self) -> Option<&Target> {
        self.targets.get(self.index)
    }
    pub(super) fn source(&self) -> Result<String> {
        let source = self
            .converted
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        self.target().context(tr!("markdown.open"))?;
        Ok(source.clone())
    }

    pub(super) fn render(&self, p: Palette, cx: &mut Context<Workspace>) -> Div {
        let mut list = col()
            .id("tex-destinations")
            .max_h(px(154.))
            .gap(px(4.))
            .overflow_y_scroll();
        for (index, target) in self.targets.iter().enumerate() {
            let mode = if target.editor.is_none() {
                tr!("markdown.end")
            } else if target.range.is_empty() {
                tr!("markdown.caret")
            } else {
                tr!("markdown.replace")
            };
            list = list.child(
                menu_item(
                    ("choose-target", index),
                    if self.index == index {
                        "check"
                    } else {
                        "file-text"
                    },
                    tr!(
                        "markdown.location",
                        file = target.rel,
                        line = target.line,
                        mode = mode
                    ),
                    p,
                )
                .when(index == self.index, |s| {
                    s.bg(p.selected).text_color(p.accent)
                })
                .flex_shrink_0()
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(Draft::Note(note)) = s.insert.as_mut().map(|i| &mut i.draft) {
                        note.index = index;
                        cx.notify();
                    }
                })),
            );
        }
        col()
            .gap(px(8.))
            .flex_shrink_0()
            .child(label(tr!("markdown.destination"), 13., 18.).text_color(p.muted))
            .child(list)
            .child(label(tr!("markdown.note"), 13., 18.).text_color(p.muted))
    }
}

impl Workspace {
    pub(in crate::workspace) fn is_note(&self) -> bool {
        self.active_tab().is_some_and(|t| {
            t.editor.is_some()
                && matches!(
                    t.rel
                        .rsplit('.')
                        .next()
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .as_str(),
                    "md" | "markdown" | "mdown"
                )
        })
    }

    pub(in crate::workspace) fn previewing_note(&self) -> bool {
        self.is_note()
            && self
                .active_editor()
                .is_some_and(|e| Some(e.entity_id()) == self.note_preview)
    }

    pub(in crate::workspace) fn toggle_note_preview(&mut self, cx: &mut Context<Self>) {
        self.note_preview = if self.previewing_note() {
            None
        } else {
            self.active_editor().map(|e| e.entity_id())
        };
        cx.notify();
    }

    pub(in crate::workspace) fn note_controls(
        &self,
        bar: Div,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.previewing_note();
        bar.child(
            button("toggle-note-preview")
                .h(px(30.))
                .text_size(px(12.))
                .border_1()
                .border_color(p.border)
                .when(open, |b| b.bg(p.active))
                .child(if open {
                    tr!("markdown.hide")
                } else {
                    tr!("common.preview")
                })
                .on_click(cx.listener(|s, _, _, cx| s.toggle_note_preview(cx))),
        )
        .child(
            button("note-to-tex")
                .h(px(30.))
                .text_size(px(12.))
                .child(tr!("markdown.latex"))
                .tooltip(tr!("markdown.show"))
                .on_click(cx.listener(|s, _, w, cx| s.convert_note(w, cx))),
        )
    }

    pub(in crate::workspace) fn note_split(&self, editor: Div, text: &str, p: Palette) -> Div {
        col()
            .size_full()
            .pb(self.chat.dock_height())
            .child(col().flex_1().relative().child(editor))
            .child(
                col()
                    .flex_1()
                    .border_t_1()
                    .border_color(p.border)
                    .child(
                        label(tr!("markdown.title"), 12., 18.)
                            .px(px(18.))
                            .py(px(8.))
                            .text_color(p.muted),
                    )
                    .child(
                        col()
                            .id("markdown-preview")
                            .flex_1()
                            .px(px(18.))
                            .pb(px(14.))
                            .overflow_y_scroll()
                            .child(
                                TextView::markdown(
                                    ("note-preview", self.active.unwrap_or(0)),
                                    text.to_string(),
                                )
                                .w_full()
                                .selectable(true)
                                .image_source(|_| ImageSource::Custom(Arc::new(|_, _| None)))
                                .on_link_click(|link, _, _, cx| {
                                    if let Ok(url) = url::Url::parse(link)
                                        && matches!(url.scheme(), "https" | "http")
                                    {
                                        cx.open_url(url.as_str());
                                    }
                                }),
                            ),
                    ),
            )
    }

    pub(in crate::workspace) fn convert_note(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.is_note() {
            return;
        }
        let Some(editor) = self.active_editor() else {
            return;
        };
        let range = editor.read(cx).selected_range();
        let note = &self.active_tab().unwrap().syntax.text;
        let converted = convert::selection(note, range);
        let mut targets = self
            .tabs
            .iter()
            .filter(|t| t.kind == Kind::Tex)
            .filter_map(|tab| {
                let editor = tab.editor.as_ref()?;
                let input = editor.read(cx);
                let range = input.selected_range();
                Some(Target {
                    rel: tab.rel.clone(),
                    editor: Some(editor.entity_id()),
                    line: latex::line_col(&tab.syntax.text, range.start).0,
                    range,
                    source: input.text().clone(),
                })
            })
            .collect::<Vec<_>>();
        if targets.is_empty()
            && let Some(rel) = project::tex_root(
                &self.root,
                &self.files,
                "",
                self.compiler_options.main.as_deref(),
            )
            && let Ok(text) = project::read(&self.root, &rel)
        {
            let text = text.replace("\r\n", "\n");
            let at = latex::code_only(&text)
                .rfind(r"\end{document}")
                .unwrap_or(text.len());
            targets.push(Target {
                rel,
                editor: None,
                range: at..at,
                line: latex::line_col(&text, at).0,
                source: Rope::from_str(&text),
            });
        }
        self.start_insert(
            Draft::Note(Conversion {
                converted,
                targets,
                index: 0,
            }),
            cx,
        );
        self.focus.focus(w, cx);
    }

    pub(super) fn activate_destination(
        &mut self,
        target: &Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Range<usize>> {
        let idx = if let Some(id) = target.editor {
            self.tabs
                .iter()
                .position(|tab| {
                    tab.rel == target.rel
                        && tab.editor.as_ref().is_some_and(|ed| ed.entity_id() == id)
                })
                .context(tr!("markdown.closed"))?
        } else {
            ensure!(
                !self.tabs.iter().any(|t| t.rel == target.rel),
                "{}",
                tr!("markdown.changed")
            );
            let tab = self.read_tab(target.rel.clone(), false, w, cx)?;
            ensure!(
                tab.kind == Kind::Tex
                    && tab
                        .editor
                        .as_ref()
                        .is_some_and(|ed| ed.read(cx).text() == &target.source),
                "{}",
                tr!("markdown.updated")
            );
            self.tabs.push(tab);
            self.tabs.len() - 1
        };
        let input = self.tabs[idx].editor.as_ref().unwrap().read(cx);
        ensure!(
            input.text() == &target.source
                && (target.editor.is_none() || input.selected_range() == target.range),
            "{}",
            tr!("markdown.moved")
        );
        self.switch_tab(idx, w, cx);
        Ok(target.range.clone())
    }

    #[cfg(feature = "visual-tests")]
    pub(in crate::workspace) async fn exercise_markdown(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let note = "# Café\n\n**Hello** and *emphasis* with [details](https://example.org).\n\n- Tiếng Việt\n- `a_b`\n\n```rust\nlet x = 1;\n```\n";
        let note_path = crate::exercise::sandbox()?.join("projects/sample/test-note.md");
        fs::write(&note_path, note)?;
        let original = d.read(|s, _| s.active_tab().unwrap().syntax.text.clone())?;
        let at = original.find(r"\end{document}").unwrap();
        d.change(|s, w, cx| {
            s.active_editor()
                .unwrap()
                .update(cx, |ed, cx| ed.set_selected_range(at..at, cx));
            s.load_files(cx);
            s.open_tab("test-note.md".into(), w, cx);
            let ed = s.active_editor().unwrap();
            s.note_preview = Some(ed.entity_id());
            ed.update(cx, |ed, cx| ed.set_selected_range(0..note.len(), cx));
        })?;
        d.frame().await?;
        d.frame().await?;
        d.shot("markdown-preview")?;
        d.change(|s, w, cx| s.convert_note(w, cx))?;
        d.frame().await?;
        d.shot("markdown-convert")?;
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| s.is_note()
                && s.active_tab().unwrap().syntax.text == note
                && s.tabs
                    .iter()
                    .any(|t| t.rel == "main.tex" && t.syntax.text == original))?,
            "Cancel note conversion"
        );
        d.change(|s, w, cx| -> Result<()> {
            s.convert_note(w, cx);
            let Some(Draft::Note(preview)) = s.insert.as_ref().map(|i| &i.draft) else {
                anyhow::bail!("No note preview")
            };
            s.apply_insert(preview.source()?, w, cx);
            Ok(())
        })??;
        d.frame().await?;
        let mut expected = original.clone();
        expected.insert_str(at, &convert::selection(note, 0..note.len())?);
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == expected)?
                && fs::read_to_string(&note_path)? == note,
            "Insert converted selection"
        );
        d.key("cmd-z").await?;
        d.change(|s, w, cx| {
            let index = s.tabs.iter().position(|t| t.rel == "test-note.md").unwrap();
            s.close_tab(index, w, cx);
            s.active_editor()
                .unwrap()
                .update(cx, |ed, cx| ed.set_selected_range(0..0, cx));
            s.note_preview = None;
        })?;
        fs::remove_file(note_path)?;
        d.change(|s, _, cx| s.load_files(cx))?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == original)?,
            "Undo converted text"
        );
        Ok(())
    }
}
