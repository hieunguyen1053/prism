use super::*;
use crate::{
    agent::{self, Event, Question, QuestionKind},
    conversation::{self, Conversation, Message, Role},
    storage::Provider,
};
impl Workspace {
    pub(super) fn submit_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let prompt = self.chat.draft(cx).trim().to_string();
        if prompt.is_empty() {
            return;
        }
        if let Some(q) = &self.chat.question {
            if q.kind == QuestionKind::Author {
                self.answer_question(prompt, w, cx);
            }
            return;
        }
        if self.chat.busy() || self.chat.pending_pins > 0 {
            return;
        }
        let mut expanded = String::new();
        let mut allowed = vec![];
        if let Some(body) = prompt.strip_prefix('/') {
            let (key, arguments) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
            if key == "add-dir" {
                paths(true, false, w, cx, |s, dirs, w, cx| {
                    for dir in dirs {
                        if let Ok(d) = dir.canonicalize()
                            && d.is_dir()
                            && !s.chat.extra_dirs.contains(&d)
                        {
                            s.chat.extra_dirs.push(d);
                            s.msg(
                                "The selected folder is available to this chat for reading.",
                                false,
                                cx,
                            );
                        }
                    }
                    s.chat.set(String::new(), w, cx);
                    s.focus_chat(w, cx);
                });
                return;
            }
            if let Some(cmd) = self.chat.commands.iter().find(|cmd| cmd.name == key) {
                expanded = cmd.expand(arguments);
                allowed = cmd.allowed.clone();
            }
        }
        if self.settings.current_model().is_empty()
            || self.settings.provider == Provider::ChatGPT
                && self.settings.chatgpt_account.is_none()
        {
            self.chat.error="Connect ChatGPT or choose an API model in Settings → Integrations to send this message.".into();
            self.expand_chat(w, cx);
            self.open_settings(Some(3), w, cx);
            return;
        }
        if !self.chat.current.id.is_empty()
            && self.chat.current.scope != conversation::scope(&self.settings)
        {
            self.chat.error="This conversation belongs to another connection. Switch back or start a new chat to keep the history separate.".into();
            self.expand_chat(w, cx);
            return;
        }
        if let Err(e) = self.save_all(cx) {
            self.error(e, cx);
            return;
        }
        if self.chat.current.id.is_empty() {
            self.chat.current = Conversation::begin(&prompt, &self.settings);
        }
        let context = std::mem::take(&mut self.chat.pins);
        self.chat.current.messages.push(Message {
            role: Role::User,
            text: prompt,
            context,
            detail: expanded,
        });
        self.chat.set(String::new(), w, cx);
        self.chat.error.clear();
        self.chat.show_conversation();
        self.chat.follow_latest();
        self.save_chat(cx);
        let input = agent::Turn {
            root: self.root.clone(),
            active: self.active_tab().map(|t| t.rel.clone()).unwrap_or_default(),
            transcript: self.chat.current.clone(),
            settings: self.settings.clone(),
            extra_dirs: self.chat.extra_dirs.clone(),
            allowed,
        };
        // The in-flight turn owns the rendered pages. Keep only the file
        // reference for follow-up turns and the visible attachment label.
        if let Some(message) = self.chat.current.messages.last_mut() {
            for pin in &mut message.context {
                pin.inline = Default::default();
            }
        }
        let (running, events) = agent::start(input);
        self.chat.running = Some(running);
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let final_event = matches!(event, Event::End(_));
                if this
                    .update_in(cx, |s, w, cx| s.process_agent(event, w, cx))
                    .is_err()
                {
                    return;
                }
                if final_event {
                    return;
                }
            }
            let _ = this.update_in(cx, |s, w, cx| {
                s.process_agent(
                    Event::End(Err(anyhow::anyhow!("Agent turn was interrupted"))),
                    w,
                    cx,
                )
            });
        })
        .detach();
    }
    pub(super) fn stop_agent(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = self.chat.running.as_ref() {
            job.cancel();
        }
        self.chat.question = None;
        if self.build.agent_reply.is_some() {
            self.interrupt_build(cx);
        }
        cx.notify();
    }
    fn process_agent(&mut self, event: Event, w: &mut Window, cx: &mut Context<Self>) {
        let cancelled = self
            .chat
            .running
            .as_ref()
            .is_none_or(agent::Running::cancelled);
        if cancelled && !matches!(event, Event::End(_)) {
            return;
        }
        let scroll = &self.chat.scroll;
        let follow = scroll.max_offset().y + scroll.offset().y < px(72.);
        match event {
            Event::Text(text) => {
                if let Some(m) = self.chat.current.messages.last_mut()
                    && m.role == Role::Assistant
                {
                    m.text.push_str(&text);
                } else {
                    self.chat
                        .current
                        .messages
                        .push(Message::new(Role::Assistant, text));
                }
            }
            Event::Usage(tokens, limit) => {
                self.chat.current.tokens = tokens;
                self.chat.current.limit = limit;
            }
            Event::Action(text, detail) => {
                self.chat.current.messages.push(Message {
                    role: Role::Tool,
                    text,
                    detail,
                    context: vec![],
                });
            }
            Event::Question(question) => {
                if question.kind == QuestionKind::Author {
                    self.chat
                        .current
                        .messages
                        .push(Message::new(Role::Question, question.text.clone()));
                }
                self.chat.question = Some(question);
                self.expand_chat(w, cx);
            }
            Event::Build(mode, reply) => self.agent_build(mode, reply, w, cx),
            Event::Change(edit, reply) => {
                let conflict = self.tabs.iter().any(|t| t.rel == edit.path && t.dirty);
                let result = if conflict {
                    Err(anyhow::anyhow!(
                        "There are unsaved changes in {}. Wait until the author finishes.",
                        edit.path
                    ))
                } else {
                    self.chat.review.apply(&self.root, edit)
                };
                if result.is_ok() {
                    self.save_review(cx);
                    self.refresh_project(w, cx);
                }
                let _ = reply.send(result);
            }
            Event::End(result) => {
                self.chat.running = None;
                self.chat.question = None;
                if cancelled {
                    self.chat
                        .current
                        .messages
                        .push(Message::new(Role::Status, "Stopped"));
                } else if let Err(e) = result {
                    if self.settings.provider == Provider::ChatGPT
                        && self.chat.current.scope == conversation::scope(&self.settings)
                    {
                        self.plan_error(&e, cx);
                    }
                    self.chat.error = format!("{e:#}");
                }
                self.save_chat(cx);
                if !self.chat.review.is_empty() {
                    self.refresh_project(w, cx);
                    self.record("[agent] Updated project", cx);
                }
            }
        }
        if follow {
            self.chat.follow_latest();
        }
        cx.notify()
    }
    fn answer_question(&mut self, answer: String, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(q) = self.chat.question.take() {
            if q.kind == QuestionKind::Author {
                self.chat
                    .current
                    .messages
                    .push(Message::new(Role::Answer, answer.clone()));
                self.chat.set(String::new(), w, cx);
            }
            let _ = q.answer.send(answer);
        }
        self.focus_chat(w, cx)
    }
    pub(super) fn question_card(
        &self,
        question: &Question,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut choices = row().gap(px(6.)).flex_wrap().w_full();
        for (i, option) in question.choices.iter().enumerate() {
            let answer = option.clone();
            choices = choices.child(
                button(("answer", i))
                    .min_h(px(30.))
                    .max_w_full()
                    .px(px(12.))
                    .bg(p.hover)
                    .hover(move |s| s.bg(p.active))
                    .child(label(answer.clone(), 13., 18.).truncate())
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.answer_question(answer.clone(), w, cx)),
                    ),
            );
        }
        #[cfg(feature = "visual-tests")]
        let choices = choices.on_children_prepainted({
            let layout = self.chat.layout.clone();
            let index = usize::from(question.kind != QuestionKind::Author);
            move |bounds, _, _| {
                if let Some(button) = bounds.get(index) {
                    layout.answer.set(button.center());
                }
            }
        });
        col()
            .occlude()
            .w_full()
            .gap(px(10.))
            .bg(p.conversation)
            .p(px(14.))
            .child(title(match question.kind {
                QuestionKind::Author => "Choose a response or type your own",
                QuestionKind::Shell => "Run this read-only command in your project?",
                QuestionKind::Overwrite => "Overwrite this PDF in your project?",
            }))
            .child(
                col()
                    .id("question")
                    .max_h(px(138.))
                    .overflow_y_scroll()
                    .child(
                        label(question.text.clone(), 13., 19.)
                            .when(question.kind != QuestionKind::Author, |s| {
                                s.font_family(MONO)
                            }),
                    ),
            )
            .child(choices)
    }
    fn save_review(&mut self, cx: &mut Context<Self>) {
        self.chat.revision = self.chat.revision.wrapping_add(1);
        let key = format!("review:{}", self.root.display());
        if let Err(e) = self.store.set(&key, &self.chat.review) {
            self.error(e, cx);
        }
    }
    pub(super) fn decide_review(
        &mut self,
        hunk: Option<usize>,
        keep: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self.review_path() else {
            return;
        };
        if self.chat.busy() {
            self.msg("Wait for the agent to finish or stop the reply.", false, cx);
            return;
        }
        if !keep && self.tabs.iter().any(|t| t.rel == file && t.dirty) {
            self.msg(
                "The current file contains new edits. Keep or save them before reviewing.",
                true,
                cx,
            );
            return;
        }
        match self.chat.review.resolve(&self.root, &file, hunk, keep) {
            Ok(()) => {
                self.save_review(cx);
                if !self.root.join(&file).is_file()
                    && let Some(i) = self.tabs.iter().position(|t| t.rel == file)
                {
                    self.remove_tab(i, w, cx);
                }
                self.refresh_project(w, cx);
                if self.chat.review.for_file(&file).is_none() {
                    if let Some(next) = self.chat.review.files.first().map(|c| c.path.clone()) {
                        self.open_tab(next, w, cx);
                        self.chat.mode = ChatMode::Minimal;
                        self.prepare_merge(self.p(w), cx);
                        self.go_to_change(0, w, cx);
                    }
                } else if let Some(i) = hunk {
                    self.prepare_merge(self.p(w), cx);
                    self.go_to_change(i, w, cx);
                }
                if !keep {
                    self.record("[agent] Reverted proposed edits", cx);
                    self.compile(false, w, cx);
                }
                cx.notify();
            }
            Err(e) => self.error(e, cx),
        }
    }
    fn review_path(&self) -> Option<String> {
        self.active_tab()
            .and_then(|t| self.chat.review.for_file(&t.rel))
            .or_else(|| self.chat.review.files.first())
            .map(|p| p.path.clone())
    }
    pub(super) fn review_bar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let Some(file) = self.review_path() else {
            return div();
        };
        let i = self
            .chat
            .review
            .files
            .iter()
            .position(|f| f.path == file)
            .unwrap_or(0);
        let n = self.chat.review.files.len();
        let name = file.clone();
        let next = self.chat.review.files[(i + 1) % n].path.clone();
        let proposal = &self.chat.review.files[i];
        let added = proposal.after.lines().count() as i64
            - proposal.before.as_deref().unwrap_or("").lines().count() as i64;
        let mut bar = row()
            .h(px(41.))
            .px(px(12.))
            .gap(px(8.))
            .w_full()
            .bg(p.code)
            .border_t_1()
            .border_color(p.border)
            .flex_shrink_0()
            .when(self.editor_width > 530., |d| {
                d.child(title("Proposed Changes"))
            })
            .when(n > 1, |d| {
                d.child(
                    button("next-change")
                        .bg(p.active)
                        .px(px(6.))
                        .child(label(format!("{}/{n} files", i + 1), 12., 18.))
                        .on_click(cx.listener(move |s, _, w, cx| s.open_tab(next.clone(), w, cx))),
                )
            })
            .child(
                row()
                    .id("open-change")
                    .cursor_pointer()
                    .flex_1()
                    .child(label(name.clone(), 14., 20.).truncate().text_color(p.muted))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.open_tab(name.clone(), w, cx);
                        s.chat.mode = ChatMode::Minimal;
                    })),
            )
            .when(self.editor_width > 618., |d| {
                d.child(label(proposal.tool.clone(), 14., 20.).text_color(p.muted))
            })
            .when(added != 0, |d| {
                d.child(
                    label(format!("{added:+}"), 14., 20.).text_color(rgb(if added > 0 {
                        0x4ade80
                    } else {
                        0xf87171
                    })),
                )
            });
        for (keep, key) in [(true, "Y"), (false, "N")] {
            let c = if keep {
                rgb(if p.dark { 0x86efac } else { 0x15803d })
            } else {
                rgb(if p.dark { 0xfca5a5 } else { 0xb91c1c })
            };
            bar = bar.child(
                button(if keep { "keep-all" } else { "undo-all" })
                    .h(px(28.))
                    .px(px(9.))
                    .text_size(px(12.))
                    .text_color(c)
                    .bg(Hsla::from(c).opacity(0.10))
                    .child(icon(if keep { "check" } else { "x" }, 13.))
                    .when(self.editor_width > 362., |d| {
                        d.child(format!(
                            "{}  {}",
                            if keep { "Keep All" } else { "Undo All" },
                            crate::runtime::shortcut_label(key)
                        ))
                    })
                    .on_click(cx.listener(move |s, _, w, cx| s.decide_review(None, keep, w, cx))),
            );
        }
        bar
    }
}
