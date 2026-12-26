//! A citation choice can edit two documents, so the workspace must validate the
//! bibliography before handing the key to the ordinary GPUI editor undo stack.
use super::*;

impl Workspace {
    pub(in crate::workspace) fn dismiss_moved_citation(
        &mut self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> bool {
        if !self.citations.inline {
            return false;
        }
        let Some(target) = self.citations.target.as_ref() else {
            return false;
        };
        let state = editor.read(cx);
        // Text changes have their own event which refreshes the existing picker.
        if editor.entity_id() == target.editor
            && (state.cursor() != target.caret || !state.selected_range().is_empty())
            && state.text() == &target.source
        {
            self.citations.clear();
            return true;
        }
        false
    }

    pub(in crate::workspace) fn inline_citations(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.dialog.is_some()
            || self.menu.is_some()
            || self.versions.is_some()
            || self.hub.is_some()
            || !self
                .active_tab()
                .is_some_and(|t| t.kind == Kind::Tex && !t.large && t.merge.is_none())
        {
            return false;
        }
        let Some(editor) = self.active_editor() else {
            return false;
        };
        let state = editor.read(cx);
        if !state.is_editable()
            || !editor.focus_handle(cx).is_focused(w)
            || state.is_composing()
            || !state.selected_range().is_empty()
        {
            self.citations.close_inline();
            return false;
        }
        let caret = state.cursor();
        let text = &self.active_tab().unwrap().syntax.text;
        let Some(slot) = bib::cite_slot(text, caret) else {
            self.citations.close_inline();
            return false;
        };
        let query = text[slot.start..caret].trim().to_owned();
        let target = Target {
            editor: editor.entity_id(),
            source: state.text().clone(),
            slot,
            inside: true,
            caret,
        };
        if self.citations.inline {
            self.citations.target = Some(target);
            self.search_references(query, cx);
        } else {
            self.close_reference(cx);
            self.start_references(target, query, true, cx);
        }
        cx.notify();
        true
    }

    pub(in crate::workspace) fn inline_key(
        &mut self,
        e: &KeystrokeEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.dialog.is_some() || self.menu.is_some() {
            return false;
        }
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        if m.control && !m.platform && !m.alt && !m.shift && key == "space" {
            return self.inline_citations(w, cx);
        }
        if !self.citations.inline {
            return false;
        }
        if !self.inline_current(w, cx) {
            self.citations.close_inline();
            return false;
        }
        if m.modified() {
            return false;
        }
        if key == "escape" {
            self.citations.clear();
            return true;
        }
        self.citation_key(key, w, cx)
    }

    fn inline_current(&self, w: &Window, cx: &App) -> bool {
        self.citations.inline
            && self.citations.target.as_ref().is_some_and(|t| {
                self.active_editor().is_some_and(|e| {
                    let state = e.read(cx);
                    e.entity_id() == t.editor
                        && e.focus_handle(cx).is_focused(w)
                        && state.cursor() == t.caret
                        && state.text() == &t.source
                        && !state.is_composing()
                        && state.selected_range().is_empty()
                })
            })
    }
    pub(in crate::workspace) fn inline_card(
        &self,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.inline_current(w, cx) {
            return None;
        }
        let editor = self.active_editor()?;
        let state = editor.read(cx);
        let at = state.cursor();
        let caret = state.range_to_bounds(&(at..at))?;
        if !state.input_bounds().contains(&caret.center()) {
            return None;
        }
        let size = w.viewport_size();
        let width = px(460.).min(size.width - px(20.));
        let left = (caret.left() - px(16.))
            .max(px(8.))
            .min(size.width - width - px(8.));
        let below = size.height - caret.bottom();
        let above = below < px(320.) && caret.top() > below;
        let height = (if above { caret.top() } else { below } - px(32.)).clamp(px(96.), px(320.));
        Some(
            col()
                .absolute()
                .left(left)
                .w(width)
                .occlude()
                .p(px(5.))
                .bg(p.card)
                .when(above, |s| s.bottom(size.height - caret.top() + px(5.)))
                .when(!above, |s| s.top(caret.bottom() + px(5.)))
                .shadow(panel_shadows().to_vec())
                .border_1()
                .border_color(p.border)
                .rounded(px(9.))
                .on_mouse_down(MouseButton::Left, |_, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                })
                .on_mouse_move(|_, _, cx| cx.stop_propagation())
                .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                    s.citations.close_inline();
                    cx.notify()
                }))
                .child(self.reference_results(height, p, cx)),
        )
    }

    pub(super) fn reference_results(
        &self,
        height: Pixels,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let picker = &self.citations;
        let mut list = result_list("reference-list", tr!("citations.title"))
            .max_h(height)
            .overflow_y_scroll()
            .track_scroll(&picker.scroll)
            .gap(px(2.));
        let hits = picker.hits();
        let mut group = None;
        for (i, entry) in hits.iter().enumerate() {
            if group != Some(entry.zotero) {
                group = Some(entry.zotero);
                let heading = if entry.zotero {
                    tr!("zotero.from")
                } else {
                    tr!("zotero.project")
                };
                list = list.child(
                    label(heading.to_uppercase(), 11., 18.)
                        .font_family(MONO)
                        .text_color(p.muted)
                        .px(px(10.))
                        .py(px(4.))
                        .flex_shrink_0(),
                );
            }
            let details = [entry.author.as_str(), entry.year.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            list = list.child(
                col()
                    .id(("reference", i))
                    .role(Role::ListBoxOption)
                    .aria_selected(i == picker.selected)
                    .aria_label(format!("{} · {} · {}", entry.key, entry.title, details))
                    .rounded(px(CONTROL_RADIUS))
                    .px(px(10.))
                    .py(px(5.))
                    .flex_shrink_0()
                    .when(i == picker.selected, |s| s.bg(p.selected))
                    .when(i != picker.selected, |s| s.hover(move |s| s.bg(p.hover)))
                    .cursor_pointer()
                    .child(
                        row()
                            .gap(px(10.))
                            .child(
                                label(entry.key.clone(), 13., 19.)
                                    .font_family(MONO)
                                    .text_color(p.accent)
                                    .flex_1()
                                    .truncate(),
                            )
                            .child(
                                label(entry.origin.clone(), 12., 18.)
                                    .max_w(relative(0.4))
                                    .text_color(p.muted)
                                    .truncate(),
                            ),
                    )
                    .when(!picker.simple, |s| {
                        s.when(!entry.title.is_empty(), |s| {
                            s.child(label(entry.title.clone(), 13., 18.).truncate())
                        })
                        .when(!details.is_empty(), |s| {
                            s.child(label(details, 12., 17.).text_color(p.secondary).truncate())
                        })
                    })
                    .on_click(cx.listener(move |s, _, w, cx| s.pick_reference(i, w, cx))),
            );
        }
        let message = if !picker.message.is_empty() {
            picker.message.as_str()
        } else if picker.load.is_some() {
            tr!("citations.reading")
        } else if !picker.status.is_empty() {
            picker.status.as_str()
        } else if hits.is_empty() {
            tr!("citations.empty")
        } else {
            ""
        };
        if !message.is_empty() {
            list = list.child(
                label(message.to_owned(), 13., 18.)
                    .px(px(10.))
                    .py(px(8.))
                    .text_color(p.secondary)
                    .whitespace_normal()
                    .flex_shrink_0(),
            );
        }
        if hits.is_empty() && picker.inline && picker.load.is_none() {
            list = list.child(
                row()
                    .px(px(5.))
                    .pb(px(4.))
                    .gap(px(8.))
                    .child(
                        button("inline-doi")
                            .px(px(6.))
                            .h(px(26.))
                            .text_color(p.accent)
                            .child(tr!("citations.doi"))
                            .on_click(cx.listener(|s, _, w, cx| s.open_doi(w, cx))),
                    )
                    .child(
                        button("inline-new")
                            .px(px(6.))
                            .h(px(26.))
                            .text_color(p.accent)
                            .child(tr!("dialog.new_file"))
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.citations.clear();
                                s.modal(Dialog::New(String::new(), false), w, cx);
                                set_input(&s.entry, "references.bib", w, cx);
                            })),
                    ),
            );
        }
        list
    }
}
