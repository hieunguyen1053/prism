//! A request belongs to one turn. Keep page drafts separate from the main
//! composer so a question never replaces the user's next message.
use super::*;
use crate::{agent::InputRequest, conversation::Message};
use gpui_component::{Disableable as _, button::ButtonRounded};

struct Draft {
    selected: Option<usize>,
    custom: Entity<InputState>,
}

pub(in crate::workspace) struct AnswerForm {
    request: InputRequest,
    page: usize,
    drafts: Vec<Draft>,
}

impl AnswerForm {
    pub(super) fn field(&self) -> &Entity<InputState> {
        &self.drafts[self.page].custom
    }

    fn answer(&self, page: usize, cx: &App) -> Option<String> {
        let draft = &self.drafts[page];
        let custom = value(&draft.custom, cx);
        if !custom.trim().is_empty() {
            return Some(custom.trim().to_owned());
        }
        let choice = self.request.questions[page]
            .choices()
            .get(draft.selected?)?;
        Some(choice.title().0.to_owned())
    }
}

impl Workspace {
    pub(in crate::workspace) fn request_input(
        &mut self,
        request: InputRequest,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let drafts = request
            .questions
            .iter()
            .map(|q| {
                let custom = input("input.answer", w, cx);
                cx.subscribe(&custom, |_, _, _: &InputEvent, cx| cx.notify())
                    .detach();
                Draft {
                    selected: (!q.choices().is_empty()).then_some(0),
                    custom,
                }
            })
            .collect();
        self.chat.form = Some(AnswerForm {
            request,
            page: 0,
            drafts,
        });
        self.chat.suggest = false;
        self.expand_chat(w, cx);
    }

    fn choose_answer(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.chat.form else {
            return;
        };
        form.drafts[form.page].selected = Some(index);
        set_input(form.field(), "", w, cx);
        self.focus_chat(w, cx);
    }

    fn advance_question(&mut self, skip: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.chat.form else {
            return;
        };
        if skip {
            form.drafts[form.page].selected = None;
            set_input(form.field(), "", w, cx);
        } else if form.answer(form.page, cx).is_none() {
            self.focus_chat(w, cx);
            return;
        }
        if form.page + 1 < form.request.questions.len() {
            form.page += 1;
            self.focus_chat(w, cx);
            return;
        }
        let form = self.chat.form.take().unwrap();
        let mut answers = Vec::new();
        for (index, q) in form.request.questions.iter().enumerate() {
            let answer = form.answer(index, cx);
            self.chat
                .current
                .messages
                .push(Message::new(Role::Question, q.question.clone()));
            self.chat.current.messages.push(Message::new(
                Role::Answer,
                answer.as_deref().unwrap_or_default(),
            ));
            answers.push(answer);
        }
        let _ = form.request.reply.send(answers);
        self.chat.follow_latest();
        self.focus_chat(w, cx);
    }

    pub(super) fn form_key(
        &mut self,
        event: &KeystrokeEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(form) = &self.chat.form else {
            return false;
        };
        let key = &event.keystroke;
        if !form.field().focus_handle(cx).is_focused(w) || key.modifiers.modified() {
            return false;
        }
        let n = form.request.questions[form.page].choices().len();
        match key.key.as_str() {
            "enter" => self.advance_question(false, w, cx),
            "up" | "down" if n > 0 && value(form.field(), cx).is_empty() => {
                let current = form.drafts[form.page].selected.unwrap_or_default();
                let next = if key.key == "down" {
                    current + 1
                } else {
                    current + n - 1
                };
                self.choose_answer(next % n, w, cx);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn input_request_card(
        &self,
        form: &AnswerForm,
        height: Pixels,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let page = form.page;
        let count = form.request.questions.len();
        let q = &form.request.questions[page];
        let has_text = !value(form.field(), cx).trim().is_empty();
        let mut header = row().w_full().gap(px(6.)).child(
            label(q.header.clone(), 12., 18.)
                .text_color(p.secondary)
                .flex_1()
                .truncate(),
        );
        if count > 1 {
            header = header
                .child(
                    icon_btn("previous-question", "chevron-left", p)
                        .size(px(24.))
                        .tooltip(tr!("chat.previous"))
                        .disabled(page == 0)
                        .on_click(cx.listener(|s, _, w, cx| {
                            if let Some(form) = &mut s.chat.form {
                                form.page = form.page.saturating_sub(1);
                                s.focus_chat(w, cx);
                            }
                        })),
                )
                .child(
                    label(
                        tr!("editor.match", index = page + 1, total = count),
                        12.,
                        18.,
                    )
                    .text_color(p.secondary),
                );
        }
        let mut body = col()
            .id(("question-options", page))
            .w_full()
            .gap(px(4.))
            .max_h((height - px(200.)).clamp(px(80.), px(320.)))
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .child(
                label(q.question.clone(), UI_FONT_SIZE, UI_LINE_HEIGHT)
                    .w_full()
                    .flex_shrink_0()
                    .font_weight(FontWeight::MEDIUM)
                    .px(px(8.))
                    .pb(px(6.)),
            );
        for (i, option) in q.choices().iter().enumerate() {
            let (name, recommended) = option.title();
            let selected = !has_text && form.drafts[page].selected == Some(i);
            let title = row()
                .w_full()
                .gap(px(6.))
                .flex_wrap()
                .child(label(name.to_owned(), 14., 20.).font_weight(FontWeight::MEDIUM))
                .when(recommended, |r| {
                    r.child(
                        label(tr!("picker.recommended"), 11., 16.)
                            .text_color(p.secondary)
                            .bg(p.hover)
                            .rounded(px(6.))
                            .px(px(6.)),
                    )
                });
            let content = col().flex_1().gap(px(1.)).child(title).when(
                !option.description.trim().is_empty(),
                |d| {
                    d.child(
                        label(option.description.clone(), 13., 18.)
                            .w_full()
                            .whitespace_normal()
                            .text_color(p.secondary)
                            .font_weight(FontWeight::NORMAL),
                    )
                },
            );
            body = body.child(
                button(("input-option", i))
                    .w_full()
                    .h_auto()
                    .flex_shrink_0()
                    .px(px(8.))
                    .py(px(7.))
                    .rounded(ButtonRounded::Size(px(10.)))
                    .when(selected, |s| s.bg(p.hover))
                    .accessibility_label(option.label.clone())
                    .child(
                        row()
                            .w_full()
                            .gap(px(9.))
                            .items_start()
                            .child(label(format!("{}.", i + 1), 13., 20.).text_color(p.secondary))
                            .child(content)
                            .child(
                                center()
                                    .size(px(20.))
                                    .flex_shrink_0()
                                    .when(selected, |d| d.child(icon("check", 15.))),
                            ),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.choose_answer(i, w, cx))),
            );
        }
        let actions = row()
            .w_full()
            .gap(px(6.))
            .justify_end()
            .child(
                button("skip-question")
                    .h(px(30.))
                    .text_color(p.secondary)
                    .child(tr!("chat.skip"))
                    .on_click(cx.listener(|s, _, w, cx| s.advance_question(true, w, cx))),
            )
            .child(
                button("submit-answer")
                    .primary()
                    .h(px(30.))
                    .px(px(14.))
                    .disabled(form.answer(page, cx).is_none())
                    .child(if page + 1 == count {
                        tr!("chat.submit")
                    } else {
                        tr!("common.next")
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.advance_question(false, w, cx))),
            );
        #[cfg(feature = "visual-tests")]
        let actions = actions.on_children_prepainted({
            let layout = self.chat.layout.clone();
            move |bounds, _, _| {
                layout.answer.set(bounds[1].center());
                layout.decline.set(bounds[0].center());
            }
        });
        col()
            .occlude()
            .w_full()
            .flex_shrink_0()
            .px(px(16.))
            .py(px(10.))
            .child(
                col()
                    .w_full()
                    .rounded(px(18.))
                    .border_1()
                    .border_color(p.border_heavy)
                    .bg(p.card)
                    .gap(px(7.))
                    .p(px(10.))
                    .child(header.px(px(8.)))
                    .child(body)
                    .child(
                        row()
                            .w_full()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(if has_text { p.focus } else { p.border })
                            .px(px(10.))
                            .h(px(34.))
                            .child(
                                Input::new(form.field())
                                    .p_0()
                                    .appearance(false)
                                    .bordered(false)
                                    .text_size(px(14.)),
                            ),
                    )
                    .child(actions),
            )
    }
}
