//! Shared prompt for a selection in a text buffer or a rendered page.
use super::*;

use crate::conversation::passage::{Intent, Passage};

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

    pub(super) fn prepare_passage(
        &mut self,
        instruction: &str,
        intent: Intent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((label, _)) = self.selected_text(cx) else {
            self.msg("Select a passage in the editor first.", false, cx);
            return;
        };
        let tab = self.active_tab().unwrap();
        let range = tab.editor.as_ref().unwrap().read(cx).selected_range();
        let pin = match Passage::pin(label, &tab.rel, &tab.syntax.text, range, intent) {
            Ok(pin) => pin,
            Err(e) => return self.error(e, cx),
        };
        let guide = match intent {
            Intent::Revise | Intent::Academic => {
                "Keep commands, citations and math intact. Read the file, then propose one Edit for review limited to this selection. If it needs no change, say so."
            }
            Intent::Explain => "Give an explanation in chat only. Leave the source unchanged.",
        };
        let prompt = format!("{instruction}\n{guide}");
        self.dismiss_selection(w, cx);
        self.prepare_chat(pin, &prompt, w, cx)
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
        let height = if from_page { 156. } else { 302. };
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
        } else {
            for (id, sym, label, text, intent) in [
                (
                    "rewrite",
                    "sparkles",
                    "Rewrite",
                    "Rewrite the selected passage for clarity, preserving its meaning.",
                    Intent::Revise,
                ),
                (
                    "shorten",
                    "arrow-right",
                    "Shorten",
                    "Shorten the selected passage without losing any claims or qualifications.",
                    Intent::Revise,
                ),
                (
                    "academic",
                    "file-text",
                    crate::review::academic::NAME,
                    crate::review::academic::REQUEST,
                    Intent::Academic,
                ),
                (
                    "explain",
                    "book-open",
                    "Explain",
                    "Explain the selected passage in plain language.",
                    Intent::Explain,
                ),
            ] {
                actions = actions.child(item(id, sym, label).on_click(
                    cx.listener(move |s, _, w, cx| s.prepare_passage(text, intent, w, cx)),
                ));
            }
            actions = actions.child(
                item("verify-claim", "search", "Citation Verification").on_click(cx.listener(
                    |s, _, w, cx| {
                        s.prepare_research(
                            crate::conversation::research::Builtin::Verification,
                            w,
                            cx,
                        )
                    },
                )),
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
                                .child(icon(
                                    if from_page { "arrow-up" } else { "arrow-right" },
                                    14.,
                                ))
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

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(super) async fn exercise_passage(d: &mut crate::exercise::Driver<'_, Self>) -> Result<()> {
        d.change(|s, w, cx| {
            s.chat.set("Use British spelling.".into(), w, cx);
            s.pin_text("Notes".into(), "Author's notes".into(), cx);
        })?;
        d.drag((353., 459.), (459., 459.)).await?;
        let (label, excerpt) = d
            .read(|s, cx| s.selected_text(cx))?
            .context("Select prose")?;
        d.click(506., 492.).await?;
        d.type_text("clarify").await?;
        d.key("enter").await?;
        d.until("Editable passage request", |s, _| {
            s.chat.mode == ChatMode::Maximum && !s.chat.animating()
        })
        .await?;
        ensure!(
            d.read(|s, cx| {
                let draft = s.chat.draft(cx);
                draft.starts_with("clarify\n")
                    && draft.ends_with("Use British spelling.")
                    && s.chat.pins.len() == 2
                    && s.chat.pins[0].label == "Notes"
                    && s.chat.pins[1].label == label
                    && s.chat.pins[1].text == excerpt
                    && !s.chat.busy()
                    && s.chat.current.messages.is_empty()
            })?,
            "Prepare without submitting or replacing draft"
        );
        d.shot("rewrite")?;
        d.type_text(" please").await?;
        d.change(|s, w, cx| s.remove_pin(1, w, cx))?;
        ensure!(
            d.read(|s, cx| s.chat.pins.len() == 1
                && s.chat.draft(cx) == "Use British spelling. please")?,
            "Removing prepared request should preserve other attachments and edits"
        );
        d.change(|s, w, cx| {
            s.chat.pins.clear();
            s.chat.set(String::new(), w, cx);
            s.chat.mode = ChatMode::Minimal;
            cx.notify();
        })?;
        d.until("Return to document", |s, _| !s.chat.animating())
            .await?;
        eprintln!(
            "✓ Edit and cancel a custom selection request alongside prior draft and attachment"
        );
        Ok(())
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(super) async fn exercise_academic_writing(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        use crate::review::academic::REQUEST;
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let file = root.join("academic.tex");
        let sample = r"The RNA results is preliminary for 12 samples \cite{doe}. They may offers insight into $x^2$.";
        let original = format!("{sample}\nThe passage is clear.\n");
        fs::write(&file, &original)?;
        d.change(|s, w, cx| {
            s.settings.model = "academic".into();
            s.settings.use_responses = true;
            s.settings.realtime = false;
            s.refresh_project(w, cx);
            s.open_tab("academic.tex".into(), w, cx);
            s.new_chat(w, cx);
            s.chat.permission_mode = crate::conversation::PermissionMode::FullAccess;
            s.active_editor()
                .unwrap()
                .update(cx, |e, cx| e.set_selected_range(0..sample.len(), cx));
            s.prepare_passage(REQUEST, Intent::Academic, w, cx);
        })?;
        d.until("Academic Writing draft", |s, _| !s.chat.animating())
            .await?;
        d.shot("academic-draft")?;
        ensure!(
            d.read(|s, _| !s.chat.busy()
                && s.chat.request_permission()
                    == crate::conversation::PermissionMode::AskForApproval)?,
            "Academic suggestions require approval"
        );
        d.change(|s, w, cx| s.submit_chat(w, cx))?;
        d.until("Prose proposal", |s, _| {
            s.chat.approval.is_some() || !s.chat.busy()
        })
        .await?;
        ensure!(
            d.read(|s, _| s.chat.approval.is_some())? && fs::read_to_string(&file)? == original,
            "Approval before source edit"
        );
        d.frame().await?;
        let approve = d.read(|s, _| s.chat.layout.answer.get())?;
        d.click(approve.x.into(), approve.y.into()).await?;
        d.until("Reviewed prose", |s, _| !s.chat.busy()).await?;
        ensure!(
            d.read(|s, _| s.chat.error.is_empty()
                && s.chat
                    .review
                    .for_file("academic.tex")
                    .is_some_and(|f| f.hunks().len() == 2)
                && s.chat
                    .current
                    .messages
                    .last()
                    .is_some_and(|m| m.text.contains("Meaning")))?,
            "Two suggestions on one line with meaning notes"
        );
        d.change(|s, w, cx| {
            s.prepare_merge(s.p(w), cx);
            s.go_to_change(1, w, cx);
        })?;
        d.until("Select second sentence", |s, _| !s.chat.animating())
            .await?;
        ensure!(
            d.read(|s, cx| s
                .selected_text(cx)
                .is_some_and(|(_, text)| text.trim().starts_with("They may offer")))?,
            "Navigate to second sentence"
        );
        d.shot("academic-review")?;
        for i in [0, 1, 2] {
            let at = d.read(|s, _| s.chat.layout.prose_controls.get()[i])?;
            d.click(at.x.into(), at.y.into()).await?;
        }
        let first_only = original.replace("results is", "results are");
        ensure!(
            fs::read_to_string(&file)? == first_only,
            "Keep first, reject second"
        );
        d.change(|s, w, cx| {
            s.new_chat(w, cx);
            s.settings.model = "academic-clean".into();
            let start = first_only.find("The passage").unwrap();
            s.active_editor().unwrap().update(cx, |e, cx| {
                e.set_selected_range(start..first_only.len() - 1, cx)
            });
            s.prepare_passage(REQUEST, Intent::Academic, w, cx);
            s.submit_chat(w, cx);
        })?;
        d.until("No rewrite needed", |s, _| !s.chat.busy()).await?;
        ensure!(
            d.read(|s, _| s.chat.review.is_empty()
                && s.chat.error.is_empty()
                && s.chat
                    .current
                    .messages
                    .last()
                    .is_some_and(|m| m.text.contains("No change needed")))?
                && fs::read_to_string(&file)? == first_only,
            "Leave already clear prose alone"
        );
        eprintln!(
            "✓ Academic style, same-line decisions, formula and citation integrity, no forced edit"
        );
        Ok(())
    }
}
