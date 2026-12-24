//! Shared prompt for a selection in a text buffer or a rendered page.
use super::*;

pub(super) type PdfAnchor = (Point<Pixels>, String, Option<(String, usize)>);

enum Target {
    Editor,
    Pdf(bool),
}
struct Selection {
    target: Target,
    at: Point<Pixels>,
    label: String,
    source: Option<(String, usize)>,
}

impl Workspace {
    fn selection(&self, cx: &App) -> Option<Selection> {
        if self.chat.mode != ChatMode::Maximum
            && self.tools.compare.is_none()
            && let Some((pos, range)) = &self.find.selection
            && let Some(tab) = self.active_tab().filter(|t| t.merge.is_none())
            && tab
                .editor
                .as_ref()
                .is_some_and(|e| *range == e.read(cx).selected_range())
            && let Some((label, _)) = self.selected_text(cx)
        {
            return Some(Selection {
                target: Target::Editor,
                at: *pos,
                label,
                source: None,
            });
        }
        for inline in [false, true] {
            if inline && (self.chat.mode == ChatMode::Maximum || self.tools.compare.is_some())
                || !inline && self.panel != Panel::Pdf
            {
                continue;
            }
            if let Some((at, label, source)) =
                self.pdf_ref(inline).and_then(Preview::toolbar_anchor)
            {
                return Some(Selection {
                    target: Target::Pdf(inline),
                    at,
                    label,
                    source,
                });
            }
        }
        None
    }

    pub(super) fn dismiss_selection(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let editor = self.find.selection.take().is_some();
        let preview = self.preview.clear_selection();
        let inline = self.pdf_mut(true).is_some_and(Preview::clear_selection);
        if !editor && !preview && !inline {
            return false;
        }
        set_input(&self.selection_input, "", w, cx);
        if self.selection_input.focus_handle(cx).is_focused(w) {
            if editor && let Some(text) = self.active_editor() {
                text.update(cx, |s, cx| s.focus(w, cx))
            } else if let Some(pdf) = self.pdf_ref(inline) {
                pdf.focus.focus(w, cx)
            }
        }
        cx.notify();
        true
    }

    pub(super) fn send_selection(
        &mut self,
        proofread: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sel) = self.selection(cx) else {
            return;
        };
        let text = if proofread {
            "Proofread and fix any errors in this text".into()
        } else {
            value(&self.selection_input, cx).trim().to_owned()
        };
        if text.is_empty() {
            return;
        }
        if self.chat.busy() {
            self.msg(
                "Wait for the current reply to finish or stop it.",
                false,
                cx,
            );
            return;
        }
        set_input(&self.selection_input, "", w, cx);
        match sel.target {
            Target::Editor => self.selection_prompt(&text, w, cx),
            Target::Pdf(inline) => self.pdf_ask(inline, &text, w, cx),
        }
    }

    pub(super) fn selection_toolbar(
        &self,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let selected = self.selection(cx)?;
        let from_page = matches!(selected.target, Target::Pdf(_));
        let height = if from_page { 156. } else { 120. };
        let bounds = w.viewport_size();
        let width = (f32::from(bounds.width) - 18.).clamp(120., 288.);
        let x = f32::from(selected.at.x).clamp(8., (f32::from(bounds.width) - width - 8.).max(8.));
        let mut y = f32::from(selected.at.y) + if from_page { 4. } else { 12. };
        if y + height > f32::from(bounds.height) - 12. {
            y = (f32::from(selected.at.y) - height - 20.).max(8.);
        }
        let empty = value(&self.selection_input, cx).trim().is_empty();
        let item = |id: &'static str, sym: &'static str, name: &'static str| {
            row()
                .id(id)
                .px(px(12.))
                .gap(px(10.))
                .h(px(36.))
                .w_full()
                .cursor_pointer()
                .hover(move |s| s.bg(p.hover))
                .child(icon(sym, 16.).text_color(p.muted))
                .child(label(name, 14., 20.))
        };
        let mut actions = col().w_full().py(px(4.)).child(
            item("selection-proof", "spell-check", "Proofread")
                .on_click(cx.listener(|s, _, w, cx| s.send_selection(true, w, cx))),
        );
        if from_page {
            let target = selected.source;
            actions = actions.child(
                item("selection-source", "file-text", "Navigate to source")
                    .child(spacer())
                    .child(label("dbl-click", 12., 16.).text_color(p.muted))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.dismiss_selection(w, cx);
                        if let Some((path, line)) = &target {
                            s.jump(path, *line, w, cx)
                        } else {
                            s.msg(
                                "No matching source in SyncTeX. Try recompiling the document.",
                                true,
                                cx,
                            )
                        }
                    })),
            );
        }
        Some(
            col()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(width))
                .occlude()
                .rounded(px(16.))
                .border_1()
                .border_color(p.border)
                .bg(p.code)
                .text_color(p.text)
                .overflow_hidden()
                .shadow_lg()
                .on_mouse_down_out(cx.listener(|s, _, w, cx| {
                    s.dismiss_selection(w, cx);
                }))
                .child(
                    row()
                        .w_full()
                        .h(px(45.))
                        .px(px(12.))
                        .gap(px(4.))
                        .border_b_1()
                        .border_color(p.border)
                        .child(
                            spacer().child(
                                Input::new(&self.selection_input)
                                    .appearance(false)
                                    .bordered(false)
                                    .text_size(px(14.))
                                    .p_0(),
                            ),
                        )
                        .child(
                            button("send-selection")
                                .size(px(28.))
                                .bg(rgb(BLUE))
                                .text_color(white())
                                .child(icon("arrow-up", 14.))
                                .when(empty, |s| s.opacity(0.3))
                                .on_click(
                                    cx.listener(|s, _, w, cx| s.send_selection(false, w, cx)),
                                ),
                        ),
                )
                .child(actions)
                .child(
                    label(selected.label, 12., 16.)
                        .w_full()
                        .font_family(MONO)
                        .text_color(p.muted)
                        .border_t_1()
                        .border_color(p.border)
                        .px(px(12.))
                        .py(px(6.))
                        .truncate(),
                ),
        )
    }
}
