use super::*;
use crate::references::rename::{self, Buffer, Buffers, Plan, Symbol};

pub(in crate::workspace) struct Rename {
    name: Entity<InputState>,
    symbol: Option<Symbol>,
    preview: Option<Arc<Plan>>,
    last: Option<Arc<Plan>>,
    reversing: bool,
    error: Option<String>,
    pending: Option<Task<()>>,
    page: usize,
}
impl Rename {
    pub fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let name = input("input.rename", w, cx);
        cx.subscribe(&name, |s, _, ev: &InputEvent, cx| {
            if s.dialog == Some(Dialog::RenameSymbol)
                && matches!(ev, InputEvent::Change)
                && !s.rename.reversing
            {
                s.rename.reset();
                cx.notify();
            }
        })
        .detach();
        Self {
            name,
            symbol: None,
            preview: None,
            last: None,
            reversing: false,
            error: None,
            pending: None,
            page: 0,
        }
    }
    pub fn reset(&mut self) {
        self.preview = None;
        self.pending = None;
        self.page = 0;
        self.error = None
    }
    pub fn can_undo(&self) -> bool {
        self.last.is_some()
    }
}

impl Workspace {
    fn symbol_buffers(&self) -> Buffers {
        self.tabs
            .iter()
            .filter(|t| matches!(t.kind, Kind::Tex | Kind::Bib | Kind::Style) && t.editor.is_some())
            .map(|t| {
                (
                    t.rel.clone(),
                    Buffer {
                        source: t.syntax.text.clone(),
                        saved: t.saved.clone(),
                    },
                )
            })
            .collect()
    }
    pub(in crate::workspace) fn rename_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.dialog == Some(Dialog::RenameSymbol)
            && key == "enter"
            && self.rename.preview.is_none()
        {
            self.preview_rename(cx);
            return true;
        }
        false
    }

    pub(in crate::workspace) fn open_rename(
        &mut self,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.close_reference(cx);
        let target = if undo {
            self.rename.last.as_ref().map(|plan| Symbol {
                kind: plan.symbol.kind,
                name: plan.replacement.clone(),
            })
        } else {
            self.active_tab().and_then(|t| {
                rename::at(&t.rel, &t.syntax.text, t.editor.as_ref()?.read(cx).cursor())
            })
        };
        let Some(symbol) = target else {
            self.msg(tr!("rename.caret"), true, cx);
            return;
        };
        self.dialog = Some(Dialog::RenameSymbol);
        self.rename.reset();
        self.rename.reversing = undo;
        self.rename.symbol = Some(symbol.clone());
        if undo {
            self.focus.focus(w, cx);
            self.preview_rename(cx)
        } else {
            set_input(&self.rename.name, symbol.name.clone(), w, cx);
            self.rename.name.update(cx, |s, cx| {
                s.set_selected_range(0..symbol.name.len(), cx);
                s.focus(w, cx)
            });
        }
        cx.notify()
    }

    fn preview_rename(&mut self, cx: &mut Context<Self>) {
        if self.rename.pending.is_some()
            || (!self.rename.reversing && self.rename.name.read(cx).value().trim().is_empty())
        {
            return;
        }
        let Some(symbol) = self.rename.symbol.clone() else {
            return;
        };
        let root = self.root.clone();
        let open = self.symbol_buffers();
        let undo = if self.rename.reversing {
            self.rename.last.clone()
        } else {
            None
        };
        let new = value(&self.rename.name, cx).trim().to_owned();
        self.rename.reset();
        self.rename.pending = Some(cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    if let Some(plan) = undo {
                        rename::inverse(&root, &open, &plan)
                    } else {
                        rename::prepare(&root, &open, &symbol, &new)
                    }
                })
                .await;
            let _ = view.update(cx, |s, cx| {
                if s.dialog != Some(Dialog::RenameSymbol) {
                    return;
                }
                s.rename.pending = None;
                match result {
                    Ok(plan) => s.rename.preview = Some(Arc::new(plan)),
                    Err(e) => s.rename.error = Some(e.to_string()),
                }
                cx.notify()
            });
        }));
        cx.notify()
    }

    fn confirm_rename(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.apply_rename(w, cx) {
            self.rename.reset();
            self.rename.error = Some(e.to_string());
            cx.notify();
        }
    }
    fn apply_rename(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let plan = self
            .rename
            .preview
            .clone()
            .context(tr!("rename.preview_first"))?;
        ensure!(
            self.rename.reversing || value(&self.rename.name, cx).trim() == plan.replacement,
            "{}",
            tr!("rename.changed")
        );
        ensure!(!self.chat.busy(), "{}", tr!("rename.stop"));
        ensure!(
            !self
                .chat
                .review
                .files
                .iter()
                .any(|f| plan.edits.contains_key(&f.path)),
            "{}",
            tr!("rename.review")
        );
        let open = self.symbol_buffers();
        let mut updates = vec![];
        for (path, change) in &plan.edits {
            self.links.writable(&self.root, path)?;
            if let Some(t) = self.tabs.iter().find(|t| &t.rel == path) {
                let editor = t.editor.clone().context(tr!("rename.unavailable"))?;
                ensure!(
                    editor.read(cx).value().as_ref() == change.before,
                    "{}",
                    tr!("rename.file_changed", path = path)
                );
                updates.push((editor, change));
            }
        }
        rename::apply_disk(&self.root, &open, &plan)?;
        for (path, change) in &plan.edits {
            if !open.contains_key(path) {
                self.record_history(
                    path,
                    Some(&change.before),
                    Some(&change.after),
                    local_history::Source::Refactor,
                    cx,
                );
            }
        }
        for (editor, change) in updates {
            let cursor = editor.read(cx).cursor();
            let mut mapped = cursor;
            for site in &change.sites {
                if site.range.start > cursor {
                    break;
                }
                mapped = mapped - (cursor.min(site.range.end) - site.range.start)
                    + plan.replacement.len();
                if cursor < site.range.end {
                    break;
                }
            }
            editor.update(cx, |s, cx| {
                s.set_selected_range(0..change.before.len(), cx);
                s.replace(change.after.clone(), w, cx);
                s.set_selected_range(mapped..mapped, cx)
            });
            self.changed_by(&editor, local_history::Source::Refactor, w, cx);
        }
        self.rename.last = (!self.rename.reversing).then_some(plan.clone());
        self.load_files(cx);
        self.dismiss(w, cx);
        self.msg(
            tr!(
                "rename.done",
                old = plan.symbol.name,
                new = plan.replacement,
                files = crate::i18n::count("noun.files", plan.edits.len())
            ),
            false,
            cx,
        );
        Ok(())
    }
}

const PAGE: usize = 25;
impl Workspace {
    pub(super) fn rename_card(&self, card: Div, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.rename;
        let heading = if state.reversing {
            tr!("rename.revert")
        } else {
            tr!("rename.title")
        };
        let mut card = card
            .id("rename-dialog")
            .role(Role::Dialog)
            .aria_label(heading)
            .w(px(620.))
            .p(px(18.))
            .gap(px(12.))
            .child(
                row().child(title(heading)).child(spacer()).child(
                    icon_btn("close-rename", "x", p)
                        .tooltip(tr!("common.close"))
                        .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                ),
            );
        if !state.reversing {
            card = card.child(
                row()
                    .gap(px(12.))
                    .child(
                        label(state.symbol.as_ref().unwrap().name.clone(), 14., 20.)
                            .font_family(MONO)
                            .max_w(px(210.))
                            .truncate(),
                    )
                    .child(icon("arrow-right", 16.))
                    .child(spacer().child(field(&state.name, p))),
            );
        }
        if let Some(plan) = &state.preview {
            let count: usize = plan.edits.values().map(|e| e.sites.len()).sum();
            card = card.child(
                label(
                    tr!(
                        "rename.summary",
                        old = plan.symbol.name,
                        new = plan.replacement,
                        changes = crate::i18n::count("noun.changes", count),
                        files = crate::i18n::count("noun.files", plan.edits.len())
                    ),
                    13.,
                    18.,
                )
                .truncate(),
            );
            let mut list = col()
                .id(("rename-preview", state.page))
                .max_h(px(312.))
                .overflow_y_scroll()
                .gap(px(5.));
            for (path, change, site) in plan
                .edits
                .iter()
                .flat_map(|(path, e)| e.sites.iter().map(move |s| (path, e, s)))
                .skip(state.page * PAGE)
                .take(PAGE)
            {
                let before = &change.before[..site.range.start];
                let prefix = before.rsplit('\n').next().unwrap_or_default();
                let prefix = &prefix[prefix.ceil_char_boundary(prefix.len().saturating_sub(40))..];
                let suffix = change.before[site.range.end..]
                    .lines()
                    .next()
                    .unwrap_or_default();
                let suffix = &suffix[..suffix.floor_char_boundary(50.min(suffix.len()))];
                list = list.child(
                    col()
                        .w_full()
                        .flex_shrink_0()
                        .p(px(9.))
                        .rounded(px(8.))
                        .bg(p.hover)
                        .gap(px(4.))
                        .child(
                            row()
                                .gap(px(8.))
                                .child(
                                    label(format!("{path}:{}", site.line), 12., 17.)
                                        .text_color(p.secondary)
                                        .truncate(),
                                )
                                .child(spacer())
                                .child(
                                    label(
                                        if site.definition {
                                            tr!("rename.definition")
                                        } else {
                                            tr!("rename.use")
                                        },
                                        12.,
                                        17.,
                                    )
                                    .text_color(p.muted),
                                ),
                        )
                        .child(
                            row()
                                .font_family(MONO)
                                .overflow_hidden()
                                .child(
                                    label(prefix.to_owned(), 13., 18.)
                                        .text_color(p.secondary)
                                        .whitespace_nowrap(),
                                )
                                .child(
                                    label(plan.replacement.clone(), 13., 18.).text_color(p.accent),
                                )
                                .child(
                                    label(suffix.to_owned(), 13., 18.)
                                        .text_color(p.secondary)
                                        .truncate(),
                                ),
                        ),
                );
            }
            card = card.child(list);
            let pages = count.div_ceil(PAGE);
            if pages > 1 {
                card = card.child(
                    row()
                        .child(spacer())
                        .gap(px(10.))
                        .child(
                            icon_btn("rename-left", "chevron-left", p)
                                .tooltip(tr!("common.previous_page"))
                                .disabled(state.page == 0)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.rename.page = s.rename.page.saturating_sub(1);
                                    cx.notify()
                                })),
                        )
                        .child(label(format!("{} / {pages}", state.page + 1), 13., 18.))
                        .child(
                            icon_btn("rename-right", "chevron-right", p)
                                .tooltip(tr!("common.next_page"))
                                .disabled(state.page + 1 >= pages)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.rename.page = (s.rename.page + 1).min(pages - 1);
                                    cx.notify()
                                })),
                        ),
                );
            }
            card = card.child(label(tr!("rename.note"), 13., 18.).text_color(p.secondary));
        }
        if let Some(error) = &state.error {
            card = card.child(label(error.clone(), 13., 18.).text_color(p.danger))
        }
        let buttons = row().gap(px(8.)).child(spacer()).child(
            secondary_button("cancel-rename", p)
                .child(tr!("common.cancel"))
                .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
        );
        let button = primary_button("apply-rename").disabled(
            state.pending.is_some()
                || (!state.reversing && state.name.read(cx).value().trim().is_empty()),
        );
        let action = if state.preview.is_some() {
            button
                .child(if state.reversing {
                    tr!("rename.revert_button")
                } else {
                    tr!("rename.apply")
                })
                .on_click(cx.listener(|s, _, w, cx| s.confirm_rename(w, cx)))
        } else {
            button
                .child(if state.pending.is_some() {
                    tr!("rename.checking")
                } else {
                    tr!("rename.preview")
                })
                .on_click(cx.listener(|s, _, _, cx| s.preview_rename(cx)))
        };
        overlay().child(card.child(buttons.child(action)))
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_rename(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let path = root.join("rename.bib");
        let bib = "@article{abc, title={Sample}}\r\n";
        fs::write(&path, bib)?;
        let source = r"\cite{other, abc, abcd} % \cite{abc}";
        let at = source.find("abc").unwrap() + 1;
        let (original, realtime) = d.change(|s, w, cx| {
            let original = s.active_tab().unwrap().syntax.text.clone();
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            s.load_files(cx);
            s.replace(0..original.len(), source.into(), Some(at..at), w, cx);
            (original, realtime)
        })?;
        for step in 0..3 {
            d.key("f2").await?;
            ensure!(
                d.read(|s, _| s.dialog == Some(Dialog::RenameSymbol))?,
                "Rename action"
            );
            d.type_text("newkey").await?;
            d.key("enter").await?;
            d.until("Two-file preview", |s, _| {
                s.rename
                    .preview
                    .as_ref()
                    .is_some_and(|p| p.edits.len() == 2)
            })
            .await?;
            if step == 0 {
                d.shot("rename-symbol")?;
                d.key("escape").await?;
            } else if step == 1 {
                fs::write(&path, "% concurrent edit\n")?;
                d.change(|s, w, cx| s.confirm_rename(w, cx))?;
                ensure!(
                    d.read(|s, _| s.rename.error.is_some())?
                        && fs::read_to_string(&path)? == "% concurrent edit\n"
                );
                d.key("escape").await?;
                fs::write(&path, bib)?;
            } else {
                d.change(|s, w, cx| s.confirm_rename(w, cx))?;
                ensure!(d.read(|s, _| s.active_tab().unwrap().syntax.text
                    == source.replacen("abc", "newkey", 1))?);
                ensure!(fs::read_to_string(&path)? == bib.replace("abc", "newkey"));
                local_history::worker::flush()?;
                let archive = local_history::Archive::new(&root);
                let rows = archive.list("rename.bib")?;
                ensure!(
                    rows.len() == 2
                        && rows[0].source == local_history::Source::Refactor
                        && archive.content("rename.bib", &rows[0].id)?
                            == bib.replace("abc", "newkey")
                        && archive.content("rename.bib", &rows[1].id)? == bib,
                    "Only a successful refactor should enter history, retaining CRLF"
                );
                d.change(|s, w, cx| s.open_rename(true, w, cx))?;
                d.until("Revert preview", |s, _| s.rename.preview.is_some())
                    .await?;
                d.change(|s, w, cx| s.confirm_rename(w, cx))?;
            }
            ensure!(
                d.read(|s, _| s.active_tab().unwrap().syntax.text == source)?
                    && fs::read_to_string(&path)? == bib
            );
        }
        fs::remove_file(path)?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.replace(0..source.len(), original, Some(0..0), w, cx);
            s.settings.realtime = realtime;
        })?;
        d.frame().await?;
        eprintln!("✓ cancel, stale preview, apply and revert across open and closed files");
        Ok(())
    }
}
