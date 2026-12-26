use super::dialog::menu_item;
use super::*;
use gpui_component::{
    Disableable as _,
    input::{InputHitArea, Rope},
};
mod equation;
mod figure;
mod markdown;
mod table;

pub(super) struct Insert {
    editor: EntityId,
    source: Rope,
    range: Range<usize>,
    draft: Draft,
    #[cfg(feature = "visual-tests")]
    submit_at: std::rc::Rc<std::cell::Cell<Point<Pixels>>>,
}

enum Draft {
    Equation(equation::Equation),
    Figure(figure::Figure),
    Note(markdown::Conversion),
    Table(table::Grid),
}

fn edit_field(
    hint: &'static str,
    initial: &str,
    w: &mut Window,
    cx: &mut Context<Workspace>,
) -> Entity<InputState> {
    let field = input(hint, w, cx);
    if !initial.is_empty() {
        set_input(&field, initial.to_string(), w, cx);
    }
    cx.subscribe(&field, |_, _, _: &InputEvent, cx| cx.notify())
        .detach();
    field
}

fn source_preview(source: &Result<String>, p: Palette) -> impl IntoElement {
    col()
        .id("insert-source")
        .min_h(px(42.))
        .max_h(px(130.))
        .flex_shrink_0()
        .bg(p.code)
        .rounded(px(10.))
        .p(px(10.))
        .overflow_y_scroll()
        .font_family(MONO)
        .text_size(px(12.))
        .line_height(px(17.))
        .when(source.is_err(), |view| view.text_color(rgb(0xe06652)))
        .child(source.as_ref().map_or_else(|e| e.to_string(), Clone::clone))
}

impl Workspace {
    fn start_insert(&mut self, draft: Draft, cx: &mut Context<Self>) {
        let menu = self.menu.take();
        let Some(editor) = self.active_editor().filter(|_| {
            self.active_tab().is_some_and(|t| t.kind == Kind::Tex)
                || matches!(draft, Draft::Note(_)) && self.is_note()
        }) else {
            return;
        };
        let input = editor.read(cx);
        let mut range = input.selected_range();
        if let Some((Popup::Editor, at)) = menu
            && let Some(InputHitArea::Text { offset, .. }) = input.hit_test(at).map(|hit| hit.area)
            && !range.contains(&offset)
        {
            range = offset..offset;
        }
        self.insert = Some(Insert {
            editor: editor.entity_id(),
            source: input.text().clone(),
            range,
            draft,
            #[cfg(feature = "visual-tests")]
            submit_at: Default::default(),
        });
        self.dialog = Some(Dialog::Insert);
        cx.notify();
    }

    pub(super) fn finish_insert(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(mut state) = self.insert.take() else {
            return false;
        };
        if let Draft::Equation(equation) = &mut state.draft {
            equation.release(cx);
        }
        if let Draft::Figure(figure) = &mut state.draft {
            figure.release(cx);
        }
        true
    }

    fn apply_insert(&mut self, source: String, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = &self.insert else {
            return;
        };
        if !self.active_editor().is_some_and(|editor| {
            editor.entity_id() == state.editor && *editor.read(cx).text() == state.source
        }) {
            self.error(tr!("insert.changed"), cx);
            return;
        }
        if let Draft::Equation(eq) = &state.draft
            && !eq.ready(&source, cx)
        {
            return;
        }
        let range = if let Draft::Note(note) = &state.draft {
            if note.source().ok().as_ref() != Some(&source) {
                return;
            }
            let destination = note.target().cloned();
            let Some(target) = destination else {
                return;
            };
            match self.activate_destination(&target, w, cx) {
                Ok(range) => range,
                Err(e) => {
                    self.error(e, cx);
                    return;
                }
            }
        } else {
            state.range.clone()
        };
        if !matches!(
            self.insert.as_ref().map(|s| &s.draft),
            Some(Draft::Figure(_))
        ) && self
            .active_tab()
            .is_some_and(|tab| tab.syntax.text.get(range.clone()) == Some(source.as_str()))
        {
            self.cancel_dialog(w, cx);
            return;
        }
        if let Some(Draft::Figure(figure)) = self.insert.as_ref().map(|s| &s.draft) {
            if let Err(error) = figure.commit(self, &source, cx) {
                self.error(error, cx);
                return;
            }
            self.load_files(cx);
        }
        let end = range.start + source.len();
        self.finish_insert(cx);
        self.dismiss(w, cx);
        // Start the group before selecting the range so undo restores the original caret.
        let editor = self.active_editor().unwrap();
        editor.update(cx, |ed, _| ed.begin_undo_group());
        self.replace(range, source, Some(end..end), w, cx);
        editor.update(cx, |ed, _| ed.end_undo_group());
    }

    pub(super) fn insert_card(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let card = col()
            .max_w(relative(0.95))
            .bg(if p.dark { p.code } else { p.card })
            .rounded(px(24.))
            .shadow(panel_shadows().to_vec())
            .on_mouse_down_out(cx.listener(|s, _, w, cx| s.cancel_dialog(w, cx)));
        let Some(state) = &self.insert else {
            return div();
        };
        let (heading, submit, content, source) = match &state.draft {
            Draft::Note(note) => (
                tr!("insert.markdown"),
                tr!("menu.insert"),
                note.render(p, cx),
                note.source(),
            ),
            Draft::Equation(eq) => (
                if eq.editing {
                    tr!("insert.edit_equation")
                } else {
                    tr!("insert.equation")
                },
                if eq.editing {
                    tr!("insert.update")
                } else {
                    tr!("menu.insert")
                },
                eq.render(p),
                Ok(eq.source(cx)),
            ),
            Draft::Figure(figure) => (
                tr!("insert.figure"),
                tr!("menu.insert"),
                figure.render(&self.files, p, cx),
                figure.source(cx),
            ),
            Draft::Table(grid) => (
                if grid.editing() {
                    tr!("insert.edit_table")
                } else {
                    tr!("insert.table")
                },
                if grid.editing() {
                    tr!("insert.update")
                } else {
                    tr!("menu.insert")
                },
                grid.render(p, cx),
                grid.source(cx),
            ),
        };
        let preview = source_preview(&source, p);
        let invalid = source.is_err()
            || matches!(&state.draft, Draft::Equation(eq) if !eq.ready(source.as_deref().unwrap_or_default(),cx));
        let actions = row().justify_end().gap(px(10.)).flex_shrink_0();
        #[cfg(feature = "visual-tests")]
        let actions = actions.on_children_prepainted({
            let at = state.submit_at.clone();
            move |bounds, _, _| {
                if let Some(submit) = bounds.last() {
                    at.set(submit.center());
                }
            }
        });
        overlay().child(
            card.w(px(652.))
                .max_h(relative(0.94))
                .p(px(20.))
                .gap(px(12.))
                .child(title(heading))
                .child(
                    col()
                        .id("insert-form")
                        .overflow_y_scroll()
                        .gap(px(10.))
                        .child(content)
                        .child(preview),
                )
                .child(
                    actions
                        .child(
                            button("cancel-insert")
                                .child(tr!("common.cancel"))
                                .on_click(cx.listener(|s, _, w, cx| s.cancel_dialog(w, cx))),
                        )
                        .child(
                            button("apply-insert")
                                .child(submit)
                                .bg(p.btn)
                                .text_color(p.btn_text)
                                .disabled(invalid)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    if let Ok(source) = &source {
                                        s.apply_insert(source.clone(), w, cx);
                                    }
                                })),
                        ),
                ),
        )
    }
}
