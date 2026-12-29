use super::*;
use crate::{
    agent::{self, ApprovalAction, Event},
    conversation::{self, Conversation, Message, Role},
    review::{EditPreview, PreviewLine},
    storage::Provider,
};
use gpui_component::button::ButtonVariants as _;
use similar::ChangeTag;

fn change_colors(tag: ChangeTag, p: Palette) -> (Hsla, Hsla) {
    match tag {
        ChangeTag::Insert => (p.success, p.success_bg),
        ChangeTag::Delete => (p.danger, p.danger_bg),
        ChangeTag::Equal => (p.muted, transparent_black()),
    }
}

pub(super) fn preview_line(line: &PreviewLine, p: Palette) -> Div {
    let (accent, bg) = change_colors(line.tag, p);
    let text = line
        .text
        .trim_end_matches(['\r', '\n'])
        .replace('\t', "    ");
    let mark = match line.tag {
        ChangeTag::Insert => "+",
        ChangeTag::Delete => "−",
        ChangeTag::Equal => " ",
    };
    row()
        .w_full()
        .flex_shrink_0()
        .items_start()
        .gap(px(8.))
        .px(px(10.))
        .py(px(1.))
        .bg(bg)
        .font_family(MONO)
        .when(line.separated, |s| {
            s.mt(px(6.)).border_t_1().border_color(p.border)
        })
        .child(
            label(format!("{:>3} {mark}", line.number), 12., 19.)
                .flex_shrink_0()
                .text_color(accent),
        )
        .child(
            label(text, 12., 19.)
                .min_w_0()
                .flex_1()
                .whitespace_normal()
                .text_color(if line.tag == ChangeTag::Equal {
                    p.secondary
                } else {
                    p.text
                }),
        )
}

pub(super) fn diff_view(
    preview: Arc<EditPreview>,
    state: ListState,
    index: usize,
    limit: Pixels,
    p: Palette,
) -> AnyElement {
    // Infer uses the measured height of *all* rows visited so far. In a
    // flex column that can displace the approval footer while scrolling.
    // Short diffs size to the wrapped text, long ones get a fixed viewport.
    if px(preview.lines.len() as f32 * 21.) <= limit {
        return col()
            .id(("diff-body", index))
            .w_full()
            .flex_shrink_0()
            .max_h(limit)
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .bg(p.conversation)
            .children(preview.lines.iter().map(|line| preview_line(line, p)))
            .into_any_element();
    }
    list(state, move |i, _, _| {
        preview_line(&preview.lines[i], p).into_any_element()
    })
    .w_full()
    .h(limit)
    .flex_shrink_0()
    .bg(p.conversation)
    .into_any_element()
}

impl Workspace {
    pub(super) fn submit_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let prompt = self.chat.draft(cx).trim().to_string();
        if prompt.is_empty() {
            return;
        }
        if self.chat.busy() || self.chat.pending_pins > 0 {
            return;
        }
        let mut expanded = String::new();
        let mut allowed = vec![];
        if let Some(body) = prompt.strip_prefix('/')
            && !self.chat.pins.iter().any(|pin| pin.instruction.is_some())
        {
            let (key, arguments) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
            // A fully typed or pasted skill still prepares an editable draft.
            if self.prepare_skill(key, arguments.trim_start(), w, cx) {
                return;
            }
            if key == "add-dir" {
                let generation = self.chat.pin_generation;
                paths(true, false, w, cx, move |s, dirs, w, cx| {
                    // A native folder picker can finish after switching chats.
                    if generation != s.chat.pin_generation || s.chat.busy() {
                        return;
                    }
                    for dir in dirs {
                        if let Ok(d) = dir.canonicalize()
                            && d.is_dir()
                            && s.chat.extra_dirs.add(d)
                        {
                            s.msg(tr!("chat.folder"), false, cx);
                        }
                    }
                    if s.chat.draft(cx).trim() == prompt {
                        s.chat.set(String::new(), w, cx);
                    }
                    s.focus_chat(w, cx);
                });
                return;
            }
            if let Some(cmd) = self.chat.commands.iter().find(|cmd| cmd.name == key) {
                expanded = cmd.expand(arguments);
                allowed = cmd.allowed.clone();
            }
        }
        let research = self.chat.builtin();
        if research == Some(conversation::research::Builtin::Journal)
            && let Err(e) = self.validate_journal()
        {
            self.chat.error = e.to_string();
            self.expand_chat(w, cx);
            cx.notify();
            return;
        }
        let local_answer = conversation::research::verification::gap(&self.chat.pins);
        if local_answer.is_none()
            && (self.settings.current_model().is_empty()
                || self.settings.provider == Provider::ChatGPT
                    && self.settings.chatgpt_account.is_none())
        {
            self.chat.error = tr!("chat.connect").into();
            self.expand_chat(w, cx);
            self.open_provider_settings(w, cx);
            return;
        }
        if !self.chat.current.id.is_empty()
            && self.chat.current.scope != conversation::scope(&self.settings)
        {
            self.chat.error = tr!("chat.mismatch").into();
            self.expand_chat(w, cx);
            return;
        }
        let permission_mode = self.chat.request_permission();
        if let Some(skill) = research {
            if let Err(error) = skill.validate(&self.chat.pins, &prompt) {
                self.chat.error = error.to_string();
                cx.notify();
                return;
            }
            allowed = skill.tools();
        }
        if self.chat.transcribing() {
            // The selected pixels and authored prompt are already attached.
            allowed = vec!["request_user_input".into()];
        }
        if let Some(scope) = self.chat.pins.iter().find_map(|p| p.passage.as_ref()) {
            let valid = match self.tabs.iter().find(|t| t.rel == scope.path) {
                Some(t) if t.dirty && t.merge.is_none() => scope.current(&t.syntax.text),
                Some(t) if t.merge.is_some() => Err(anyhow::anyhow!("{}", tr!("chat.conflict"))),
                _ => project::read(&self.root, &scope.path)
                    .and_then(|s| scope.current(&s.replace("\r\n", "\n"))),
            };
            if let Err(error) = valid {
                self.chat.error = error.to_string();
                cx.notify();
                return;
            }
            allowed = [
                "Read",
                "Glob",
                "Grep",
                "Edit",
                "request_user_input",
                "update_plan",
            ]
            .map(String::from)
            .to_vec();
        }
        if research.is_none()
            && let Err(e) = self.save_all(cx)
        {
            self.error(e, cx);
            return;
        }
        if self.chat.current.id.is_empty() {
            self.chat.current = Conversation::begin(&prompt, &self.settings);
        }
        self.chat.current.permission_mode = self.chat.permission_mode;
        let context = self.chat.take_pins();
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
        if let Some(reply) = local_answer {
            self.chat
                .current
                .messages
                .push(Message::new(Role::Assistant, reply));
            self.save_chat(cx);
            cx.notify();
            return;
        }
        self.save_chat(cx);
        // A turn submitted just after typing should see the same diagnostics
        // as the preview. Flush only an already scheduled automatic build.
        if research.is_none() && self.build.scheduled.is_some() && self.settings.realtime {
            self.compile(false, w, cx);
        }
        let pending = self
            .build
            .job
            .as_ref()
            .filter(|_| !self.build.draft)
            .map(|_| {
                let (tx, rx) = std::sync::mpsc::channel();
                self.build.agent_reply = Some(tx);
                rx
            });
        let input = agent::Turn {
            root: self.root.clone(),
            active: self.active_tab().map(|t| t.rel.clone()).unwrap_or_default(),
            transcript: self.chat.current.clone(),
            settings: self.settings.clone(),
            latex: self.build.report.clone(),
            permission_mode,
            extra_dirs: self.chat.extra_dirs.clone(),
            zotero: self.reference_options.scope(&self.settings, true),
            links: self.links.clone(),
            main_bib: self.reference_options.main.clone(),
            compiler: self.compiler_options.clone(),
            allowed,
        };
        // The in-flight turn owns the rendered pages. Keep only the file
        // reference for follow-up turns and the visible attachment label.
        if let Some(message) = self.chat.current.messages.last_mut() {
            for pin in &mut message.context {
                pin.inline = Default::default();
                pin.passage = None;
                pin.transcription = None;
                pin.builtin = None;
                pin.journal = None;
                pin.project_file = None;
                pin.instruction = None;
            }
        }
        let (running, events) = agent::start(input, pending);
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
                    Event::End(Err(anyhow::anyhow!("{}", tr!("chat.interrupted")))),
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
        self.chat.approval = None;
        self.chat.form = None;
        self.chat.pending_tools.clear();
        // Stop listening without cancelling the editor's automatic preview.
        self.build.agent_reply = None;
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
            Event::Citations { original, linked } => {
                if let Some(m) = self
                    .chat
                    .current
                    .messages
                    .iter_mut()
                    .rev()
                    .take_while(|message| message.role != Role::User)
                    .find(|message| message.role == Role::Assistant)
                    && let Some(prefix) = m.text.strip_suffix(&original)
                {
                    m.text.truncate(prefix.len());
                    m.text.push_str(&linked);
                }
            }
            Event::Usage(tokens, limit) => {
                self.chat.current.tokens = tokens;
                self.chat.current.limit = limit;
            }
            Event::Activity(calls) => self.chat.pending_tools = calls,
            Event::Action(text, detail) => self.chat.complete_tool(text, detail),
            Event::Input(request) => self.request_input(request, w, cx),
            Event::Approval(approval) => {
                if let ApprovalAction::Edit(preview) = &approval.action {
                    self.chat.preview_lines.reset(preview.lines.len());
                }
                self.chat.approval = Some(approval);
                self.expand_chat(w, cx);
            }
            Event::AfterEdits(reply, None) => self.after_agent_edits(reply, w, cx),
            Event::AfterEdits(reply, Some(target)) => {
                if let Err(err) = self.check_manuscript(&target, reply.clone(), w, cx) {
                    let _ = reply.send(Err(err));
                }
            }
            Event::Change(edit, preview, reply) => {
                let result = (|| {
                    self.links.writable(&self.root, &edit.path)?;
                    if let Some(tab) = self.tabs.iter().find(|t| t.rel == edit.path) {
                        ensure!(
                            !tab.dirty,
                            "There are unsaved changes in {}. Wait until the author finishes.",
                            edit.path
                        );
                        // A displayed diff can be the agent's own saved edit. Allow
                        // a repair of that exact version. Review::apply rechecks disk
                        // contents and keeps the original text for a single undo.
                        if tab.merge.is_some() {
                            ensure!(
                                edit.tool == "Edit"
                                    && edit.before.as_ref() == Some(&tab.saved)
                                    && self.chat.review.for_file(&edit.path).is_some_and(|p| {
                                        p.tool != "ZoteroImport" && p.after == tab.saved
                                    }),
                                "Review the previous change in {} first.",
                                edit.path
                            );
                        }
                    }
                    if edit.tool == "ZoteroImport" {
                        ensure!(
                            self.reference_options.scope(&self.settings, true).is_some(),
                            "Zotero access is off for this project."
                        );
                        let files = crate::bibliography::files(
                            &self.root,
                            &project::scan(&self.root)?,
                            self.bib_buffers(),
                        )?;
                        crate::bibliography::verify_proposal(&files, &edit)?;
                    }
                    self.chat.review.apply(&self.root, edit.clone())
                })();
                if result.is_ok() {
                    self.record_history(
                        &edit.path,
                        edit.before.as_deref(),
                        Some(&edit.after),
                        local_history::Source::AiEdit,
                        cx,
                    );
                    self.chat.applied_edit = Some(preview);
                    self.save_review(cx);
                    self.refresh_project(w, cx);
                }
                let _ = reply.send(result);
            }
            Event::End(result) => {
                self.chat.running = None;
                self.chat.applied_edit = None;
                self.chat.approval = None;
                self.chat.form = None;
                self.chat.pending_tools.clear();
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
                }
            }
        }
        if follow {
            self.chat.follow_latest();
        }
        cx.notify()
    }
    pub(super) fn approval_card(
        &self,
        action: &ApprovalAction,
        height: Pixels,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let approve = match action {
            ApprovalAction::Edit(_) => tr!("chat.allow"),
            ApprovalAction::Shell(_) => tr!("chat.run"),
        };
        let mut choices = row()
            .gap(px(6.))
            .flex_wrap()
            .w_full()
            .flex_shrink_0()
            .justify_end();
        for (i, text) in [tr!("chat.deny"), approve].into_iter().enumerate() {
            choices = choices.child(
                button(("approval", i))
                    .h(px(30.))
                    .max_w_full()
                    .px(px(12.))
                    .when_else(i == 1, |s| s.primary(), |s| s.bg(p.hover))
                    .child(label(text, 13., 18.).truncate())
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some(approval) = s.chat.approval.take() {
                            let _ = approval.reply.send(i == 1);
                        }
                        s.focus_chat(w, cx);
                    })),
            );
        }
        #[cfg(feature = "visual-tests")]
        let choices = choices.on_children_prepainted({
            let layout = self.chat.layout.clone();
            move |bounds, _, _| {
                layout.answer.set(bounds[1].center());
                layout.decline.set(bounds[0].center());
            }
        });
        match action {
            ApprovalAction::Edit(preview) => self.edit_approval(preview, choices, height, p),
            ApprovalAction::Shell(command) => {
                let card = col()
                    .w_full()
                    .flex_shrink_0()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(p.border_heavy)
                    .bg(p.card)
                    .p(px(10.))
                    .gap(px(10.))
                    .child(
                        row()
                            .gap(px(8.))
                            .child(icon("terminal", 15.).text_color(p.secondary))
                            .child(title(tr!("chat.shell")).flex_1()),
                    )
                    .child(
                        col()
                            .id("approval-command")
                            .w_full()
                            .max_h(px(138.))
                            .overflow_y_scroll()
                            .bg(p.hover)
                            .rounded(px(8.))
                            .px(px(10.))
                            .py(px(8.))
                            .child(
                                label(command.clone(), 13., 19.)
                                    .font_family(MONO)
                                    .flex_shrink_0(),
                            ),
                    )
                    .child(choices);
                col()
                    .occlude()
                    .w_full()
                    .flex_shrink_0()
                    .px(px(16.))
                    .py(px(10.))
                    .child(card)
            }
        }
    }

    fn edit_approval(
        &self,
        preview: &Arc<EditPreview>,
        choices: Div,
        height: Pixels,
        p: Palette,
    ) -> Div {
        let preview = preview.clone();
        let preview_creating = preview.creating;
        let limit = (height - px(170.)).clamp(px(54.), px(248.));
        let mut header = row()
            .w_full()
            .h(px(36.))
            .px(px(10.))
            .gap(px(8.))
            .flex_shrink_0()
            .child(
                icon(
                    if preview.creating {
                        "file-plus"
                    } else {
                        "file-pen-line"
                    },
                    15.,
                )
                .text_color(p.secondary),
            )
            .child(
                label(preview.path.clone(), 13., 18.)
                    .font_weight(FontWeight::MEDIUM)
                    .flex_1()
                    .truncate()
                    .id("approval-path")
                    .tooltip(tip(preview.path.clone())),
            );
        for (amount, tag, sign) in [
            (preview.additions, ChangeTag::Insert, "+"),
            (preview.deletions, ChangeTag::Delete, "−"),
        ] {
            if amount > 0 {
                header = header.child(
                    label(format!("{sign}{amount}"), 12., 18.)
                        .font_family(MONO)
                        .text_color(change_colors(tag, p).0),
                );
            }
        }
        let mut card = col()
            .w_full()
            .flex_shrink_0()
            .rounded(px(12.))
            .border_1()
            .border_color(p.border_heavy)
            .bg(p.card)
            .child(header);
        if preview.lines.is_empty() {
            card = card.child(
                label(tr!("chat.empty_file"), 13., 22.)
                    .px(px(12.))
                    .text_color(p.secondary),
            );
        } else {
            card = card.child(diff_view(
                preview,
                self.chat.preview_lines.clone(),
                self.chat.current.messages.len(),
                limit,
                p,
            ));
        }
        col()
            .occlude()
            .flex_shrink_0()
            .w_full()
            .px(px(16.))
            .py(px(10.))
            .child(
                card.child(
                    row()
                        .w_full()
                        .p(px(10.))
                        .flex_shrink_0()
                        .when(self.editor_width >= 400., |s| {
                            s.child(
                                label(
                                    if preview_creating {
                                        tr!("chat.new_file")
                                    } else {
                                        tr!("chat.edit_file")
                                    },
                                    13.,
                                    18.,
                                )
                                .font_weight(FontWeight::MEDIUM)
                                .flex_shrink_0(),
                            )
                        })
                        .child(choices.flex_1()),
                ),
            )
    }
    pub(super) fn save_review(&mut self, cx: &mut Context<Self>) {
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
            self.msg(tr!("chat.wait"), false, cx);
            return;
        }
        if !keep && self.tabs.iter().any(|t| t.rel == file && t.dirty) {
            self.msg(tr!("chat.pending"), true, cx);
            return;
        }
        match self.chat.review.resolve(&self.root, &file, hunk, keep) {
            Ok(reverted) => {
                if let Some(change) = reverted {
                    self.record_history(
                        &file,
                        Some(&change.before),
                        change.after.as_deref(),
                        local_history::Source::AiReverted,
                        cx,
                    );
                }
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
                d.child(title(tr!("chat.review")))
            })
            .when(n > 1, |d| {
                d.child(
                    button("next-change")
                        .bg(p.active)
                        .px(px(6.))
                        .child(label(tr!("chat.progress", index = i + 1, n = n), 12., 18.))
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
                    label(format!("{added:+}"), 14., 20.).text_color(if added > 0 {
                        p.success
                    } else {
                        p.danger
                    }),
                )
            });
        for (keep, key) in [(true, "Y"), (false, "N")] {
            let c = if keep { p.success } else { p.danger };
            bar = bar.child(
                button(if keep { "keep-all" } else { "undo-all" })
                    .h(px(28.))
                    .px(px(9.))
                    .text_size(px(12.))
                    .text_color(c)
                    .bg(if keep { p.success_bg } else { p.danger_bg })
                    .child(icon(if keep { "check" } else { "x" }, 13.))
                    .when(self.editor_width > 362., |d| {
                        d.child(format!(
                            "{}  {}",
                            if keep {
                                tr!("chat.keep_all")
                            } else {
                                tr!("chat.undo_all")
                            },
                            crate::runtime::shortcut_label(key)
                        ))
                    })
                    .on_click(cx.listener(move |s, _, w, cx| s.decide_review(None, keep, w, cx))),
            );
        }
        bar
    }
}
