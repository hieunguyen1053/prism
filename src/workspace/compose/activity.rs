//! Tool progress, results and the plan for each chat turn.
use super::*;
use crate::{
    agent::{StepStatus, UpdatePlan},
    conversation::Message,
    review::EditPreview,
    workspace::assistant::diff_view,
};
use gpui_component::{Sizable as _, progress::ProgressCircle, spinner::Spinner};

pub(super) struct EditResult {
    diff: Arc<EditPreview>,
    scroll: ListState,
    bytes: usize,
}

impl Chat {
    // Keep the exact per-call diff even if several edits are merged into a
    // single review. Never archive the original file contents in chat.
    fn remember_edit(&mut self, diff: Arc<EditPreview>) {
        const BUDGET: usize = 2 * 1024 * 1024;
        let bytes = std::mem::size_of_val(diff.lines.as_slice())
            + diff.lines.iter().map(|line| line.text.len()).sum::<usize>();
        if bytes > BUDGET {
            return;
        }
        let mut used = self.edit_results.values().map(|r| r.bytes).sum::<usize>();
        while used + bytes > BUDGET
            && let Some((_, old)) = self.edit_results.pop_first()
        {
            used -= old.bytes;
        }
        let scroll = ListState::new(diff.lines.len(), ListAlignment::Top, px(64.));
        self.edit_results.insert(
            self.current.messages.len(),
            EditResult {
                diff,
                scroll,
                bytes,
            },
        );
    }

    pub(in crate::workspace) fn complete_tool(&mut self, text: String, detail: String) {
        let name = parts(&text).0;
        if let Some(index) = self
            .pending_tools
            .iter()
            .position(|call| parts(call).0 == name)
        {
            let call = self.pending_tools.remove(index);
            if let Some(command) = call.strip_prefix("Bash  ") {
                self.commands_by_step
                    .insert(self.current.messages.len(), command.to_owned());
            }
        }
        if !detail.starts_with("Error:") {
            if matches!(name, "Edit" | "Write")
                && let Some(diff) = self.applied_edit.take()
            {
                self.remember_edit(diff);
            }
            // The author and assistant messages already contain the answers.
            if name == "request_user_input" {
                return;
            }
            if name == "update_plan"
                && let Some(plan) = self
                    .current
                    .messages
                    .iter_mut()
                    .rev()
                    .take_while(|m| m.role != Role::User)
                    .find(|m| {
                        m.role == Role::Tool
                            && m.text == "update_plan"
                            && !m.detail.starts_with("Error:")
                    })
            {
                plan.detail = detail;
                return;
            }
        }
        // Preserve an already opened result when a second call turns a
        // standalone row into a group.
        if let Some(previous) = self.current.messages.len().checked_sub(1)
            && self.open_tool.contains(&previous)
            && self.current.messages[previous].role == Role::Tool
        {
            self.open_groups.insert(previous);
        }
        self.current.messages.push(Message {
            role: Role::Tool,
            text,
            detail,
            context: vec![],
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Outcome {
    Done,
    Failed,
    Declined,
}

fn parts(title: &str) -> (&str, &str) {
    title.split_once("  ").unwrap_or((title, ""))
}

fn read_path(target: &str) -> &str {
    target
        .rsplit_once(" · ")
        .filter(|(_, suffix)| suffix.starts_with("pages ") || suffix.starts_with("lines "))
        .map_or(target, |(path, _)| path)
}

fn outcome(message: &Message) -> Outcome {
    let (name, _) = parts(&message.text);
    let output = message.detail.as_str();
    if output.starts_with("Error: The user declined") {
        Outcome::Declined
    } else if output.starts_with("Error:")
        || (name == "LaTeX check" && output.contains("\"success\":false"))
        || (name == "Bash"
            && (output.starts_with("signal:")
                || output.starts_with("exit status:")
                    && output.lines().next() != Some("exit status: 0")))
    {
        Outcome::Failed
    } else {
        Outcome::Done
    }
}

fn symbol(name: &str) -> &'static str {
    match name {
        "Read" => "file-text",
        "Grep" => "search",
        "web_search" => "globe",
        "Glob" => "folder-search",
        "Write" | "Edit" => "file-pen-line",
        "LaTeX check" => "file-check",
        "request_user_input" => "message-circle",
        "update_plan" => "list-checks",
        _ => "terminal",
    }
}

fn description(title: &str, running: bool, result: Outcome) -> String {
    let (name, target) = parts(title);
    let (now, past, noun) = match name {
        "Read" => (
            tr!("activity.reading"),
            tr!("activity.read"),
            tr!("activity.read"),
        ),
        "Grep" => (
            tr!("activity.searching"),
            tr!("activity.searched"),
            tr!("activity.search"),
        ),
        "web_search" => (
            tr!("activity.searching_web"),
            tr!("activity.searched_web"),
            tr!("settings.web_search"),
        ),
        "Glob" => (
            tr!("activity.listing"),
            tr!("activity.listed"),
            tr!("activity.listing_title"),
        ),
        "Edit" => (
            tr!("activity.editing"),
            tr!("activity.edited"),
            tr!("menu.edit"),
        ),
        "Write" => (
            tr!("activity.writing"),
            tr!("activity.wrote"),
            tr!("activity.write"),
        ),
        "LaTeX check" => (
            tr!("activity.checking"),
            tr!("activity.checked"),
            tr!("activity.check"),
        ),
        "request_user_input" => (
            tr!("activity.asking"),
            tr!("activity.asked"),
            tr!("activity.question"),
        ),
        "update_plan" => (
            tr!("activity.updating"),
            tr!("activity.updated"),
            tr!("activity.plan"),
        ),
        "Bash" if target.is_empty() => (
            tr!("activity.running_command"),
            tr!("activity.ran_command"),
            tr!("activity.command"),
        ),
        "Bash" => (
            tr!("activity.running"),
            tr!("activity.ran"),
            tr!("activity.command"),
        ),
        _ => (name, name, name),
    };
    let action = match result {
        Outcome::Declined => tr!("activity.declined", noun = noun),
        Outcome::Failed => tr!("activity.failed", noun = noun),
        Outcome::Done => if running { now } else { past }.to_owned(),
    };
    let target = target.lines().next().unwrap_or_default();
    if target.is_empty() {
        action
    } else if result != Outcome::Done || matches!(name, "Glob" | "LaTeX check" | "web_search") {
        format!("{action} · {target}")
    } else {
        format!("{action} {target}")
    }
}

/// Failed and declined calls stay visible outside collapsed groups.
pub(super) fn group_end(messages: &[Message], first: usize) -> usize {
    let count = messages[first..]
        .iter()
        .take_while(|m| {
            m.role == Role::Tool && m.text != "update_plan" && outcome(m) == Outcome::Done
        })
        .count();
    first + count.max(1)
}

pub(super) fn answers_end(messages: &[Message], first: usize) -> usize {
    first
        + 2 * messages[first..]
            .as_chunks::<2>()
            .0
            .iter()
            .take_while(|pair| pair[0].role == Role::Question && pair[1].role == Role::Answer)
            .count()
}

fn summary(messages: &[Message]) -> String {
    let mut read = HashSet::new();
    let mut edited = HashSet::new();
    let (mut searches, mut web, mut commands, mut builds) = (0, 0, 0, 0);
    let mut other = Vec::new();
    for m in messages {
        let (name, target) = parts(&m.text);
        match name {
            "Read" => {
                read.insert(read_path(target));
            }
            "Write" | "Edit" => {
                edited.insert(target);
            }
            "Glob" | "Grep" => searches += 1,
            "web_search" => web += 1,
            "Bash" => commands += 1,
            "LaTeX check" => builds += 1,
            _ => other.push(description(&m.text, false, Outcome::Done)),
        }
    }
    let mut items = Vec::new();
    for (count, single, plural) in [
        (
            read.len(),
            tr!("activity.read_one"),
            tr!("activity.read_many"),
        ),
        (
            searches,
            tr!("activity.searched_files"),
            tr!("activity.searched_files"),
        ),
        (
            web,
            tr!("activity.searched_web"),
            tr!("activity.searched_web"),
        ),
        (
            edited.len(),
            tr!("activity.edit_one"),
            tr!("activity.edit_many"),
        ),
        (commands, tr!("activity.run_one"), tr!("activity.run_many")),
        (
            builds,
            tr!("activity.checked_group"),
            tr!("activity.checked_group"),
        ),
    ] {
        if count > 0 {
            items.push(if count == 1 { single } else { plural }.to_owned());
        }
    }
    items.extend(other);
    let mut text = items.join(", ");
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    text
}

fn result_content(name: &str, detail: &str) -> (String, Option<(String, usize)>) {
    if name == "LaTeX check"
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(detail)
        && let Some(success) = value["success"].as_bool()
    {
        let status = if success {
            tr!("activity.success")
        } else {
            tr!("activity.failure")
        };
        let mut result = format!("{status} · {} ms", value["elapsed_ms"]);
        if let Some(pdf) = value["pdf"].as_str() {
            result.push_str(&format!("\n{pdf}"));
        }
        for (key, category) in [("errors", "noun.errors"), ("warnings", "noun.warnings")] {
            if let Some(count) = value[key].as_u64().filter(|n| *n > 0) {
                result.push('\n');
                result.push_str(&crate::i18n::count(category, count as usize));
            }
        }
        let mut first_issue = None;
        if let Some(issues) = value["diagnostics"].as_array() {
            for issue in issues {
                let file = issue["file"].as_str();
                let number = issue["line"].as_u64();
                if first_issue.is_none()
                    && let Some(line) = number
                    && let Some(path) = file.or_else(|| value["main"].as_str())
                {
                    first_issue = Some((path.to_owned(), line as usize));
                }
                let location = match (file, number) {
                    (Some(file), Some(line)) => format!("{file}:{line}"),
                    (None, Some(line)) => tr!("common.line", line = line),
                    (file, None) => file.unwrap_or_default().to_owned(),
                };
                let text = issue["message"].as_str().unwrap_or_default();
                if location.is_empty() || text.contains(&location) {
                    result.push_str(&format!("\n{text}"));
                } else {
                    result.push_str(&format!("\n{location}  {text}"));
                }
                if let Some(source) = issue["context"]
                    .as_str()
                    .and_then(|s| s.lines().map(str::trim).find(|line| line.starts_with("l.")))
                {
                    result.push_str(&format!("\n  {source}"));
                }
            }
        }
        if let Some(count) = value["omitted"].as_u64().filter(|count| *count > 0) {
            result.push_str(&tr!("activity.more", count = count));
        }
        if let Some(reason) = value["repair_status"].as_str() {
            result.push_str(&format!("\n{reason}"));
        }
        return (result, first_issue);
    }
    let text = if detail.is_empty() {
        tr!("activity.empty").into()
    } else {
        detail.trim_end_matches('\n').to_owned()
    };
    (text, None)
}

impl Workspace {
    pub(super) fn live_activity(&self, p: Palette, cx: &App) -> Div {
        let pending = &self.chat.pending_tools;
        let text = match pending.as_slice() {
            [] => tr!("activity.working").into(),
            [call] => description(call, true, Outcome::Done),
            calls => crate::i18n::count("noun.running", calls.len()),
        };
        row()
            .w_full()
            .gap(px(8.))
            .text_color(p.muted)
            .when_else(
                cx.reduce_motion() || platform_reduce_motion(),
                |s| s.child(icon("loader-circle", 15.)),
                |s| s.child(Spinner::new().with_size(px(15.)).color(p.muted)),
            )
            .child(label(text, UI_FONT_SIZE, UI_LINE_HEIGHT).truncate())
    }

    pub(super) fn tool_activity(
        &self,
        range: Range<usize>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let start = range.start;
        if range.len() == 1 {
            let message = &self.chat.current.messages[start];
            if message.text == "update_plan"
                && let Ok(plan) = serde_json::from_str::<UpdatePlan>(&message.detail)
                && !plan.plan.is_empty()
            {
                return self.todo(start, plan, p, cx);
            }
            return self.tool_step(start, p, cx);
        }
        let open = self.chat.open_groups.contains(&start);
        let group = &self.chat.current.messages[range.clone()];
        let header = self.activity_header(start, summary(group), None, p, cx);
        let mut body = col().w_full().flex_shrink_0().gap(px(6.)).child(header);
        if open {
            let mut steps = col()
                .ml(px(7.))
                .pl(px(16.))
                .gap(px(8.))
                .border_l_1()
                .border_color(p.border_heavy);
            for i in range {
                steps = steps.child(self.tool_step(i, p, cx));
            }
            body = body.child(steps);
        }
        body
    }

    pub(super) fn answered_questions(
        &self,
        range: Range<usize>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let i = range.start;
        let count = range.len() / 2;
        let summary = crate::i18n::count("noun.questions", count);
        let mut group = col()
            .w_full()
            .flex_shrink_0()
            .gap(px(6.))
            .child(self.activity_header(
                i,
                summary,
                Some(("request_user_input", Outcome::Done)),
                p,
                cx,
            ));
        if self.chat.open_tool.contains(&i) {
            let mut answers = col()
                .ml(px(7.))
                .pl(px(16.))
                .gap(px(10.))
                .border_l_1()
                .border_color(p.border_heavy);
            for pair in self.chat.current.messages[range].as_chunks::<2>().0 {
                let answer = if pair[1].text.is_empty() {
                    tr!("activity.unanswered").into()
                } else {
                    pair[1].text.clone()
                };
                answers = answers.child(
                    col()
                        .gap(px(2.))
                        .child(label(pair[0].text.clone(), 13., 19.).text_color(p.secondary))
                        .child(label(answer, UI_FONT_SIZE, UI_LINE_HEIGHT)),
                );
            }
            group = group.child(answers);
        }
        group
    }

    fn todo(&self, i: usize, plan: UpdatePlan, p: Palette, cx: &mut Context<Self>) -> Div {
        let count = plan.plan.len();
        let completed = plan
            .plan
            .iter()
            .filter(|item| item.status == StepStatus::Completed)
            .count();
        let active = plan.active();
        let current = active.map(|n| n + 1).unwrap_or(count);
        let open = self.chat.open_tool.contains(&i);
        let text = tr!("activity.step", current = current, count = count);
        let heading = row()
            .gap(px(7.))
            .w_full()
            .child(
                ProgressCircle::new(("todo-progress", i))
                    .with_size(px(16.))
                    .color(p.accent)
                    .value(100. * completed as f32 / count as f32)
                    .accessibility_label(tr!(
                        "activity.completed",
                        completed = completed,
                        count = count
                    )),
            )
            .child(label(text.clone(), UI_FONT_SIZE, UI_LINE_HEIGHT).flex_shrink_0())
            .when_some(active, |d, n| {
                d.child(
                    label(plan.plan[n].step.clone(), 13., 18.)
                        .text_color(p.muted)
                        .truncate()
                        .min_w_0(),
                )
            })
            .child(icon(
                if open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                12.,
            ));
        #[cfg(feature = "visual-tests")]
        let heading = heading.on_children_prepainted({
            let layout = self.chat.layout.clone();
            move |bounds, _, _| {
                layout
                    .activity
                    .borrow_mut()
                    .insert(("todo", i), bounds[0].center());
            }
        });
        let mut todo = col().w_full().flex_shrink_0().gap(px(6.)).child(
            button(("todo", i))
                .w_full()
                .h(px(26.))
                .p_0()
                .font_weight(FontWeight::NORMAL)
                .text_color(p.secondary)
                .accessibility_label(tr!("activity.plan_label", text = text))
                .child(heading)
                .on_click(cx.listener(move |s, _, _, cx| {
                    if !s.chat.open_tool.insert(i) {
                        s.chat.open_tool.remove(&i);
                    }
                    cx.notify();
                })),
        );
        if open {
            let mut list = col()
                .id(("todo-list", i))
                .max_w(px(384.))
                .w_full()
                .max_h(px(236.))
                .overflow_y_scroll()
                .restrict_scroll_to_axis()
                .bg(p.card)
                .border_1()
                .border_color(p.border_heavy)
                .rounded(px(12.))
                .p(px(12.))
                .gap(px(8.));
            if let Some(reason) = plan.explanation.filter(|s| !s.trim().is_empty()) {
                list = list.child(
                    label(reason, 13., 19.)
                        .flex_shrink_0()
                        .text_color(p.secondary),
                );
            }
            for item in plan.plan {
                let (glyph, accent, text) = match item.status {
                    StepStatus::Completed => ("circle-check", p.muted, p.muted),
                    StepStatus::InProgress => ("circle-dot", p.accent, p.text),
                    StepStatus::Pending => ("circle", p.muted, p.secondary),
                };
                list = list.child(
                    row()
                        .w_full()
                        .flex_shrink_0()
                        .gap(px(8.))
                        .items_start()
                        .child(icon(glyph, 15.).mt(px(2.)).text_color(accent))
                        .child(
                            label(item.step, 14., 19.)
                                .flex_1()
                                .min_w_0()
                                .text_color(text),
                        ),
                );
            }
            todo = todo.child(list);
        }
        todo
    }

    fn tool_step(&self, i: usize, p: Palette, cx: &mut Context<Self>) -> Div {
        let message = &self.chat.current.messages[i];
        let state = outcome(message);
        let (name, target) = parts(&message.text);
        let command = self.chat.commands_by_step.get(&i);
        let title = command.map(|cmd| format!("Bash  {cmd}"));
        let summary = description(title.as_deref().unwrap_or(&message.text), false, state);
        let header = self.activity_header(i, summary, Some((name, state)), p, cx);
        let mut step = col().w_full().flex_shrink_0().gap(px(6.)).child(header);
        if !self.chat.open_tool.contains(&i) {
            return step;
        }
        let (text, issue) = result_content(name, &message.detail);
        let issue = issue.filter(|(path, _)| {
            self.files
                .iter()
                .any(|f| f.rel == *path && f.kind.is_text())
        });
        let path = if let Some((path, _)) = &issue {
            path.as_str()
        } else if name == "Read" {
            read_path(target)
        } else {
            target
        };
        let can_open = matches!(name, "Read" | "Write" | "Edit" | "LaTeX check")
            && self
                .files
                .iter()
                .any(|f| f.rel == path && f.kind != Kind::Folder);
        let destination = issue.as_ref().map(|(file, line)| format!("{file}:{line}"));
        let mut bar = row()
            .w_full()
            .pl(px(10.))
            .pr(px(4.))
            .h(px(31.))
            .gap(px(6.))
            .child(
                label(
                    match name {
                        "Grep" => tr!("activity.search"),
                        "web_search" => tr!("settings.web_search"),
                        "Glob" => tr!("command.files"),
                        "Read" => tr!("activity.read"),
                        "Write" => tr!("activity.write"),
                        "Edit" => tr!("menu.edit"),
                        "LaTeX check" => tr!("activity.check"),
                        "Bash" => tr!("activity.command"),
                        "update_plan" => tr!("activity.plan"),
                        "request_user_input" => tr!("activity.question"),
                        _ => name,
                    }
                    .to_owned(),
                    12.,
                    18.,
                )
                .font_weight(FontWeight::MEDIUM),
            )
            .child(
                label(
                    destination.clone().unwrap_or_else(|| target.to_owned()),
                    12.,
                    18.,
                )
                .text_color(p.muted)
                .flex_1()
                .truncate(),
            );
        if can_open {
            let path = path.to_owned();
            bar = bar.child(
                icon_btn(("tool-open", i), "arrow-up-right", p)
                    .size(px(24.))
                    .tooltip(destination.map_or_else(
                        || tr!("common.open_file").to_owned(),
                        |loc| tr!("activity.goto", loc = loc),
                    ))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some((_, line)) = &issue {
                            s.jump(&path, *line, w, cx);
                        } else {
                            s.open_tab(path.clone(), w, cx);
                        }
                        s.chat.mode = ChatMode::Minimal;
                        cx.notify();
                    })),
            );
            #[cfg(feature = "visual-tests")]
            {
                let layout = self.chat.layout.clone();
                bar = bar.on_children_prepainted(move |bounds, _, _| {
                    layout
                        .activity
                        .borrow_mut()
                        .insert(("tool-open", i), bounds[2].center());
                });
            }
        }
        bar = bar.child(
            icon_btn(("tool-copy", i), "copy", p)
                .size(px(24.))
                .tooltip(tr!("activity.copy"))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(m) = s.chat.current.messages.get(i) {
                        cx.write_to_clipboard(ClipboardItem::new_string(m.detail.clone()));
                    }
                })),
        );
        let mut card = col()
            .w_full()
            .rounded(px(10.))
            .border_1()
            .border_color(p.border_heavy)
            .bg(p.side)
            .child(bar);
        if let Some(edit) = self.chat.edit_results.get(&i)
            && !edit.diff.lines.is_empty()
        {
            card = card.child(diff_view(
                edit.diff.clone(),
                edit.scroll.clone(),
                i,
                px(190.),
                p,
            ));
        }
        let mut output = col()
            .id(("step-content", i))
            .w_full()
            .border_t_1()
            .border_color(p.border_light)
            .max_h(px(190.))
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .px(px(10.))
            .py(px(8.))
            .gap(px(6.))
            .font_family(MONO);
        if let Some(command) = command {
            output = output.child(label(format!("$ {command}"), 12., 18.).flex_shrink_0());
        }
        output = output.child(
            label(text, 12., 18.)
                .whitespace_normal()
                .flex_shrink_0()
                .text_color(p.secondary),
        );
        step = step.child(card.child(output));
        step
    }

    fn activity_header(
        &self,
        i: usize,
        summary: String,
        step: Option<(&str, Outcome)>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> gpui_component::button::Button {
        let group = step.is_none();
        let (id, open, glyph, state) = match step {
            None => (
                "tool-group",
                self.chat.open_groups.contains(&i),
                "layers",
                Outcome::Done,
            ),
            Some((name, state)) => (
                "tool-step",
                self.chat.open_tool.contains(&i),
                symbol(name),
                state,
            ),
        };
        let (glyph, color) = match state {
            Outcome::Failed => ("triangle-alert", p.danger),
            Outcome::Declined => ("ban", p.secondary),
            Outcome::Done => (glyph, if open { p.secondary } else { p.muted }),
        };
        let line = row()
            .w_full()
            .gap(px(8.))
            .child(icon(glyph, 16.))
            .child(
                label(summary.clone(), UI_FONT_SIZE, UI_LINE_HEIGHT)
                    .min_w_0()
                    .truncate(),
            )
            .child(icon(
                if open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                12.,
            ));
        #[cfg(feature = "visual-tests")]
        let line = line.on_children_prepainted({
            let layout = self.chat.layout.clone();
            move |bounds, _, _| {
                layout
                    .activity
                    .borrow_mut()
                    .insert((id, i), bounds[0].center());
            }
        });
        button((id, i))
            .w_full()
            .h(px(26.))
            .p_0()
            .text_color(color)
            .font_weight(FontWeight::NORMAL)
            .accessibility_label(summary)
            .child(line)
            .on_click(cx.listener(move |s, _, _, cx| {
                let set = if group {
                    &mut s.chat.open_groups
                } else {
                    &mut s.chat.open_tool
                };
                if !set.insert(i) {
                    set.remove(&i);
                }
                cx.notify();
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Message, Outcome, Role, answers_end, description, group_end, outcome, result_content,
        summary,
    };

    fn tool(text: &str, detail: &str) -> Message {
        Message {
            role: Role::Tool,
            text: text.into(),
            detail: detail.into(),
            ..Default::default()
        }
    }

    #[test]
    fn errors_questions_and_todos_are_never_hidden_in_a_group() {
        let messages = [
            tool("Read  paper.tex · lines 1–20", "content"),
            tool("Read  paper.tex · lines 21–30", "content"),
            tool("Grep  references · **/*.tex", "No matches"),
            tool("update_plan", "{}"),
            tool("Read  missing.tex", "Error: file missing"),
            tool("Bash", "exit status: 2\nfile missing"),
            tool("Edit  main.tex", "Error: The user declined this edit."),
            tool("LaTeX check  main.tex", r#"{"success":false}"#),
            Message::new(Role::Question, "What title?"),
            Message::new(Role::Answer, "Prism"),
            Message::new(Role::Question, "Author?"),
            Message::new(Role::Answer, "Mai"),
            Message::new(Role::Assistant, "Done"),
        ];
        assert_eq!(group_end(&messages, 0), 3);
        assert_eq!(summary(&messages[..3]), "Read a file, searched files");
        for index in 3..8 {
            assert_eq!(group_end(&messages, index), index + 1);
        }
        assert_eq!(outcome(&messages[4]), Outcome::Failed);
        assert_eq!(outcome(&messages[5]), Outcome::Failed);
        assert_eq!(outcome(&messages[6]), Outcome::Declined);
        assert_eq!(outcome(&messages[7]), Outcome::Failed);
        assert_eq!(answers_end(&messages, 8), 12);
    }

    #[test]
    fn diagnostics_include_the_location_once_and_keep_the_repair_limit() {
        let (result, issue) = result_content(
            "LaTeX check",
            r#"{"success":false,"elapsed_ms":70,"errors":1,"diagnostics":[{"file":"a.tex","line":9,"message":"error: a.tex:9: bad command"}],"omitted":2,"repair_status":"Stopped"}"#,
        );
        assert_eq!(issue, Some(("a.tex".to_string(), 9)));
        assert_eq!(result.matches("a.tex:9").count(), 1);
        assert!(result.contains("1 error\n"));
        assert!(result.contains("2 more in Tools"));
        assert!(result.ends_with("Stopped"));
        assert_eq!(
            description("Grep  entropy", true, Outcome::Done),
            "Searching for entropy"
        );
    }
}
