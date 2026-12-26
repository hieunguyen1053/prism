mod doi;
#[cfg(feature = "visual-tests")]
mod exercise;
mod inline;
mod search;
use super::*;
use crate::{
    bibliography::{self as bib, Files, Record},
    zotero,
};
use gpui_component::input::Rope;
use std::sync::atomic::{AtomicBool, Ordering};

struct Target {
    editor: EntityId,
    source: Rope,
    slot: Range<usize>,
    inside: bool,
    caret: usize,
}

pub(in crate::workspace) struct Picker {
    doi: doi::Import,
    field: Entity<InputState>,
    target: Option<Target>,
    inline: bool,
    files: Files,
    results: search::Results,
    query: String,
    simple: bool,
    selected: usize,
    scroll: ScrollHandle,
    message: String,
    status: String,
    load: Option<Task<()>>,
    search: Option<Task<()>>,
    cancel: Arc<AtomicBool>,
}

impl Picker {
    pub fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let field = input("input.citation", w, cx);
        cx.subscribe_in(&field, w, |s, field, ev: &InputEvent, w, cx| {
            if s.dialog != Some(Dialog::Citations) {
                return;
            }
            match ev {
                InputEvent::Change => s.search_references(value(field, cx), cx),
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
            inline: false,
            files: Default::default(),
            results: Default::default(),
            query: String::new(),
            simple: false,
            selected: 0,
            scroll: ScrollHandle::new(),
            message: String::new(),
            status: String::new(),
            load: None,
            search: None,
            cancel: Default::default(),
        }
    }
    fn reset(&mut self) {
        self.selected = 0;
        self.scroll.set_offset(point(px(0.), px(0.)));
    }
    pub fn clear(&mut self) {
        self.doi.clear();
        self.load = None;
        self.cancel.store(true, Ordering::Relaxed);
        self.search = None;
        self.target = None;
        self.inline = false;
        self.results = Default::default();
        self.query.clear();
        self.status.clear();
        self.message.clear();
        self.files.clear();
        self.reset();
    }
    pub fn close_inline(&mut self) {
        if self.inline {
            self.clear();
        }
    }
    fn move_by(&mut self, by: isize) {
        let hits = self.hits();
        let count = hits.len();
        if count == 0 {
            return;
        }
        let next = (self.selected as isize + by).rem_euclid(count as isize) as usize;
        let header_count = 1 + usize::from(hits[next].zotero && !hits[0].zotero);
        self.selected = next;
        self.scroll.scroll_to_item(next + header_count);
    }
}
impl Drop for Picker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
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
            "up" | "down" => self.citations.move_by(if key == "up" { -1 } else { 1 }),
            "enter" | "tab" if !self.citations.hits().is_empty() => {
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
        if !visible.is_editable() {
            return;
        }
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
            caret: visible.cursor(),
        };
        self.menu = None;
        self.dialog = Some(Dialog::Citations);
        self.start_references(target, initial.clone(), false, cx);
        set_input(&self.citations.field, initial.clone(), w, cx);
        self.citations.field.update(cx, |f, cx| {
            f.set_selected_range(0..initial.len(), cx);
            f.focus(w, cx);
        });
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
        self.links.writable(&self.root, path)?;
        let current = bib::files(&self.root, &project::scan(&self.root)?, self.bib_buffers())?;
        bib::validate_import(&current, path, record, preview)?;
        let before = current.get(path);
        let text = bib::append(before.map_or("", String::as_str), record);
        if let Some(t) = self.tabs.iter().find(|t| t.rel == path) {
            ensure!(
                project::read(&self.root, path)? == t.saved,
                "{}",
                tr!("citations.conflict")
            );
            let editor = t.editor.clone().context(tr!("citations.unavailable"))?;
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
            // A conflict must stay visible even if the result list is scrolled.
            self.error(err, cx);
        }
    }

    fn choose_record(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let Some(entry) = self.citations.hits().get(i).cloned() else {
            return Ok(());
        };
        let target = self
            .citations
            .target
            .as_ref()
            .context(tr!("citations.reopen"))?;
        ensure!(
            self.active_editor().is_some_and(|e| {
                let state = e.read(cx);
                e.entity_id() == target.editor
                    && state.is_editable()
                    && state.text() == &target.source
                    && (!self.citations.inline
                        || (state.cursor() == target.caret && state.selected_range().is_empty()))
            }),
            "{}",
            tr!("citations.changed")
        );
        let range = target.slot.clone();
        let inside = target.inside;
        let mut key = entry.key.clone();
        let mut imported = None;
        if entry.zotero {
            ensure!(
                self.reference_options
                    .scope(&self.settings, false)
                    .is_some(),
                "{}",
                tr!("settings.connect_zotero")
            );
            let current = bib::files(&self.root, &project::scan(&self.root)?, self.bib_buffers())?;
            if let Some(found) = bib::existing(&bib::catalog(&current), &entry)? {
                key = found.key.clone();
            } else {
                let declared = crate::references::health::declared(&self.reference_project());
                let path = bib::destinations(
                    &current,
                    &self.links,
                    self.reference_options.main.as_deref(),
                    &declared,
                )
                .remove(0);
                let files = std::mem::take(&mut self.citations.files);
                let result = self.import_record(&entry, &path, &files, w, cx);
                self.citations.files = files;
                result?;
                imported = Some(path);
            }
        } else {
            let current = bib::files(&self.root, &self.files, self.bib_buffers())?;
            ensure!(
                current.get(&entry.origin) == self.citations.files.get(&entry.origin),
                "{}",
                tr!("citations.refresh")
            );
        }
        let new_text =
            bib::citation_text(&self.active_tab().unwrap().syntax.text, &range, key, inside);
        if self.citations.inline {
            self.citations.clear();
        } else {
            self.dismiss(w, cx);
        }
        let end = range.start + new_text.len();
        self.replace(range, new_text, Some(end..end), w, cx);
        if let Some(path) = imported {
            self.bibliography_notice(&path, cx);
        }
        Ok(())
    }

    pub(in crate::workspace) fn bibliography_notice(&mut self, path: &str, cx: &mut Context<Self>) {
        let mut msg = if self.links.contains(path) {
            tr!("zotero.created", path = path)
        } else {
            tr!("doi.added", path = path)
        };
        let project = self.reference_project();
        if !crate::references::health::declared(&project).contains(path) {
            let biblatex = project
                .graph()
                .texts
                .values()
                .any(|t| t.contains("biblatex") || t.contains("\\addbibresource"));
            let path = path.replace(std::path::MAIN_SEPARATOR, "/");
            let example = if biblatex {
                format!("\\addbibresource{{{path}}}")
            } else {
                format!("\\bibliography{{{}}}", path.trim_end_matches(".bib"))
            };
            msg.push_str(&format!("  {}", tr!("zotero.declare", command = example)));
        }
        self.msg(msg, false, cx);
    }

    pub(super) fn citation_card(&self, card: Div, p: Palette, cx: &mut Context<Self>) -> Div {
        let picker = &self.citations;
        let header = row()
            .child(title(tr!("citations.title")))
            .child(spacer())
            .child(
                button("import-doi")
                    .h(px(COMPACT_HEIGHT))
                    .text_color(p.accent)
                    .child(tr!("citations.doi"))
                    .on_click(cx.listener(|s, _, w, cx| s.open_doi(w, cx))),
            )
            .child(
                icon_btn("cancel-citation", "x", p)
                    .tooltip(tr!("common.close"))
                    .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
            );
        overlay().child(
            card.id("citation-dialog")
                .role(Role::Dialog)
                .aria_label(tr!("citations.title"))
                .w(px(600.))
                .p(px(16.))
                .gap(px(10.))
                .child(header)
                .child(search_field(&picker.field, p))
                .child(self.reference_results(px(328.), p, cx))
                .child(label(tr!("citations.shortcuts"), 12., 18.).text_color(p.muted)),
        )
    }
}
