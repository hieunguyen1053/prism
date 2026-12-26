use super::*;
use gpui_component::Disableable;
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    path: String,
    line: Option<usize>,
    start: Option<usize>,
    severity: &'static str,
    message: String,
}

#[derive(Default)]
pub(super) struct Problems {
    filter: &'static str,
    selected: Option<Key>,
    scroll: ScrollHandle,
}

struct Item {
    key: Key,
    title: String,
    note: Option<String>,
    source: &'static str,
    column: Option<usize>,
    context: String,
    range: Option<Range<usize>>,
}

impl Item {
    fn build(d: compiler::Diagnostic, main: &str) -> Self {
        let path = d.file.unwrap_or_else(|| {
            if d.line.is_some() {
                main.to_string()
            } else {
                String::new()
            }
        });
        let msg = d.message.trim();
        let msg = msg
            .strip_prefix("warning: ")
            .or_else(|| msg.strip_prefix("error: "))
            .unwrap_or(msg);
        let mut message = msg;
        if let Some(line) = d.line {
            message = msg
                .strip_prefix(&format!("{path}:{line}:"))
                .unwrap_or(msg)
                .trim();
        }
        let title = message
            .strip_prefix("Missing character: ")
            .and_then(|s| s.split_once(" in font "))
            .map(|(glyph, font)| {
                // Give a detached accent a visible base in the title only.
                // The diagnostic and the original log stay unchanged.
                let base = if glyph.starts_with(unicode_normalization::char::is_combining_mark) {
                    "◌"
                } else {
                    ""
                };
                tr!(
                    "problems.glyph_title",
                    glyph = format!("{base}{glyph}"),
                    font = font
                )
            })
            .unwrap_or_else(|| message.into());
        Self {
            title,
            note: compiler::missing_character(message).then(|| tr!("problems.glyph").to_owned()),
            key: Key {
                path,
                line: d.line,
                start: None,
                severity: d.severity,
                message: message.to_string(),
            },
            column: None,
            context: d.context,
            source: "Build",
            range: None,
        }
    }

    fn editor(path: &str, p: &latex::Problem, severity: &'static str, text: Option<&str>) -> Self {
        let line = text.and_then(|s| {
            let before = s.get(..p.range.start)?;
            let start = before.rfind('\n').map_or(0, |n| n + 1);
            let column = before[start..].encode_utf16().count() + 1;
            let context = s[start..]
                .split('\n')
                .next()
                .unwrap_or_default()
                .trim()
                .chars()
                .take(300)
                .collect::<String>();
            Some((column, context))
        });
        let (title, note) = p.message.parts_in(&rust_i18n::locale());
        Self {
            title,
            note,
            key: Key {
                path: path.into(),
                line: Some(p.line),
                start: Some(p.range.start),
                severity,
                // Keep selection, deduplication and AI prompts language independent.
                message: p.message.text_in("en"),
            },
            column: line.as_ref().map(|x| x.0),
            context: line.map(|x| x.1).unwrap_or_default(),
            source: "Editor",
            range: Some(p.range.clone()),
        }
    }

    fn location(&self) -> String {
        match (&*self.key.path, self.key.line) {
            ("", _) => "Project".into(),
            (path, None) => path.into(),
            (path, Some(line)) => format!("{path}:{line}"),
        }
    }

    fn details(&self) -> String {
        let mut msg = format!(
            "{} · {}\n{}",
            self.location(),
            self.source,
            self.key.message
        );
        if !self.context.is_empty() {
            msg.push('\n');
            msg.push_str(&self.context);
        }
        msg
    }
}

fn group(items: impl IntoIterator<Item = Item>) -> Vec<Item> {
    let mut out = BTreeMap::<Key, Item>::new();
    for item in items {
        if let Some(prior) = out.get_mut(&item.key) {
            if !item.context.is_empty()
                && !prior.context.contains(&item.context)
                && prior.context.len() < 2400
            {
                if !prior.context.is_empty() {
                    prior.context.push('\n');
                }
                prior.context.push_str(&item.context)
            }
        } else {
            out.insert(item.key.clone(), item);
        }
    }
    let mut items: Vec<_> = out.into_values().collect();
    items.sort_by_key(|item| item.key.path.is_empty());
    items
}

impl Workspace {
    fn problem_items(&self) -> Vec<Item> {
        let source = self
            .build
            .report
            .as_ref()
            .map(|r| r.issues.clone())
            .unwrap_or_else(|| {
                compiler::diagnostics(&self.build.logs, &self.build.root, &self.files)
            });
        let mut items: Vec<_> = source
            .into_iter()
            .map(|d| Item::build(d, &self.build.root))
            .collect();
        for t in &self.tabs {
            items.extend(
                t.syntax
                    .problems
                    .iter()
                    .map(|p| Item::editor(&t.rel, p, "error", Some(&t.syntax.text))),
            );
        }
        for f in &self.tools.live.items {
            let text = self
                .tabs
                .iter()
                .find(|t| t.rel == f.path)
                .map(|t| t.syntax.text.as_str());
            items.push(Item::editor(&f.path, &f.problem, f.severity, text));
        }
        group(items)
    }

    fn listed_problems(&self) -> Vec<Item> {
        let filter = self.tools.problems.filter;
        self.problem_items()
            .into_iter()
            .filter(|item| filter.is_empty() || item.key.severity == filter)
            .collect()
    }

    pub(in crate::workspace) fn fix_build(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let issues = self
            .problem_items()
            .iter()
            .take(80)
            .map(Item::details)
            .collect::<Vec<_>>()
            .join("\n\n");
        self.prompt(&format!("Review the project logs and fix the warnings and errors. Keep changes minimal and explain what changed.\n\nRelevant logs\n{issues}"),w,cx)
    }

    fn select_problem(&mut self, item: &Item, w: &mut Window, cx: &mut Context<Self>) {
        let key = &item.key;
        self.tools.problems.selected = Some(key.clone());
        // Compiler output may refer to external package files. Only navigate to
        // known project files, and only select byte ranges from the live editor.
        if let Some(line) = key.line
            && self
                .files
                .iter()
                .any(|f| f.rel == key.path && f.kind.is_text())
        {
            self.jump(&key.path, line, w, cx);
            if let Some(range) = &item.range
                && let Some(tab) = self.active_tab().filter(|t| t.rel == key.path)
                && let Some(ed) = &tab.editor
                && tab.syntax.text.get(range.clone()).is_some()
                && latex::line_range(&tab.syntax.text, line).contains(&range.start)
            {
                ed.update(cx, |s, cx| folding::reveal(s, range.clone(), cx));
            }
        }
        cx.notify();
    }

    pub(in crate::workspace) fn step_problem(
        &mut self,
        backwards: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_panel(Panel::Log, cx);
        let items = self.listed_problems();
        let n = items.len();
        if n == 0 {
            return;
        }
        let current = items
            .iter()
            .position(|item| Some(&item.key) == self.tools.problems.selected.as_ref());
        let i = match (current, backwards) {
            (Some(i), true) => (i + n - 1) % n,
            (Some(i), false) => (i + 1) % n,
            (None, true) => n - 1,
            _ => 0,
        };
        self.select_problem(&items[i], w, cx);
        self.tools.problems.scroll.scroll_to_item(i);
    }

    pub(in crate::workspace) fn show_missing_character(&mut self, cx: &mut Context<Self>) {
        self.show_panel(Panel::Log, cx);
        self.choose_filter("warning", cx);
        if let Some((index, item)) = self
            .listed_problems()
            .into_iter()
            .enumerate()
            .find(|(_, item)| compiler::missing_character(&item.key.message))
        {
            self.tools.problems.selected = Some(item.key);
            self.tools.problems.scroll.scroll_to_item(index);
        }
    }

    fn choose_filter(&mut self, filter: &'static str, cx: &mut Context<Self>) {
        self.tools.problems.filter = filter;
        self.tools.problems.selected = None;
        self.tools.problems.scroll.set_offset(Point::default());
        cx.notify();
    }

    pub(super) fn log_view(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.tools.problems;
        let items = self.listed_problems();
        let mut filters = row().w_full().flex_wrap().gap(px(2.)).flex_shrink_0();
        let tabs = [
            ("", tr!("symbol.all")),
            ("error", tr!("problems.errors")),
            ("warning", tr!("problems.warnings")),
            ("box", tr!("problems.box_type")),
            ("info", tr!("problems.info")),
        ];
        for (i, (key, name)) in tabs.into_iter().enumerate() {
            let selected = state.filter == key;
            filters = filters.child(
                center()
                    .id(("filter", i))
                    .px(px(7.))
                    .h(px(26.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_color(p.secondary)
                    .hover(|v| v.bg(p.hover))
                    .when(selected, |v| {
                        v.bg(p.active)
                            .text_color(p.text)
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .child(label(name, 12., 16.))
                    .on_click(cx.listener(move |s, _, _, cx| s.choose_filter(key, cx))),
            );
        }
        let heading = row()
            .flex_wrap()
            .flex_shrink_0()
            .gap(px(4.))
            .child(
                label(
                    format!("{} ({})", tr!("tools.problems"), items.len()),
                    13.,
                    18.,
                )
                .font_weight(FontWeight::MEDIUM),
            )
            .child(
                icon_btn("previous-problem", "chevron-up", p)
                    .tooltip(format!("{} (Shift+F8)", tr!("problems.previous")))
                    .disabled(items.is_empty())
                    .on_click(cx.listener(|s, _, w, cx| s.step_problem(true, w, cx))),
            )
            .child(
                icon_btn("next-problem", "chevron-down", p)
                    .tooltip(format!("{} (F8)", tr!("problems.next")))
                    .disabled(items.is_empty())
                    .on_click(cx.listener(|s, _, w, cx| s.step_problem(false, w, cx))),
            )
            .child(spacer())
            .child(
                button("raw-log")
                    .px(px(8.))
                    .h(px(28.))
                    .text_size(px(12.))
                    .child(tr!("problems.raw"))
                    .on_click(cx.listener(|s, _, w, cx| s.modal(Dialog::Debug, w, cx))),
            )
            .child(
                button("fix-all")
                    .bg(p.btn)
                    .text_color(p.btn_text)
                    .px(px(10.))
                    .h(px(28.))
                    .text_size(px(12.))
                    .child(tr!("problems.fix_all"))
                    .disabled(items.is_empty())
                    .on_click(cx.listener(|s, _, w, cx| s.fix_build(w, cx))),
            );
        let mut list = col()
            .id("problem-list")
            .track_scroll(&state.scroll)
            .flex_1()
            .overflow_y_scroll()
            .gap(px(2.));
        if items.is_empty() {
            let message = if self.build.job.is_some() {
                tr!("pdf.compiling")
            } else if self.tools.live.pending.is_some() {
                tr!("problems.checking")
            } else if state.filter.is_empty() {
                tr!("problems.clear")
            } else {
                tr!("problems.no_results")
            };
            list = list.child(
                center()
                    .py(px(24.))
                    .child(label(message, 13., 18.).text_color(p.muted)),
            );
        }
        for (i, item) in items.iter().enumerate() {
            let key = &item.key;
            let selected = Some(key) == state.selected.as_ref();
            let color = match key.severity {
                "error" => 0xe24b40,
                "warning" => 0xd97706,
                "box" => 0x9771dc,
                _ => 0x0284c7,
            };
            let first = i == 0 || items[i - 1].key.path != key.path;
            let mut block = col().w_full().flex_shrink_0();
            if first {
                let file = if key.path.is_empty() {
                    tr!("problems.project")
                } else {
                    &key.path
                };
                block = block.child(
                    row()
                        .gap(px(6.))
                        .px(px(6.))
                        .pt(px(12.))
                        .pb(px(4.))
                        .child(icon("file-text", 13.).text_color(p.muted))
                        .child(
                            label(file.to_owned(), 12., 17.)
                                .font_weight(FontWeight::MEDIUM)
                                .truncate(),
                        ),
                );
            }
            let loc = key
                .line
                .map(|n| format!(" · {}", tr!("common.line", line = n)))
                .unwrap_or_default();
            let column = item.column.map(|n| format!(":{n}")).unwrap_or_default();
            let severity = match key.severity {
                "error" => tr!("problems.error"),
                "warning" => tr!("problems.warning"),
                "box" => tr!("problems.box_type"),
                _ => tr!("problems.info"),
            };
            let source = if item.source == "Editor" {
                tr!("settings.editor")
            } else {
                tr!("problems.build")
            };
            let meta = format!("{source} · {severity}{loc}{column}");
            let hint = format!("{meta}\n{}\n{}", item.title, item.context);
            let id = key.clone();
            let prompt = item.details();
            let entry = col()
                .id(("problem", i))
                .px(px(9.))
                .py(px(7.))
                .gap(px(3.))
                .rounded(px(9.))
                .cursor_pointer()
                .hover(|r| r.bg(p.hover))
                .when(selected, |el| el.bg(p.active))
                .child(
                    row()
                        .gap(px(6.))
                        .child(icon("triangle-alert", 13.).text_color(rgb(color)))
                        .child(label(meta, 11., 16.).text_color(p.secondary)),
                )
                .child(label(item.title.clone(), 13., 18.).when(!selected, |v| v.truncate()))
                .when(selected, |el| {
                    el.when_some(item.note.as_ref(), |el, note| {
                        el.child(label(note.clone(), 12., 17.).text_color(p.secondary))
                    })
                    .when(!item.context.is_empty(), |el| {
                        el.child(
                            col()
                                .id(("source-context", i))
                                .max_h(px(118.))
                                .overflow_y_scroll()
                                .child(
                                    label(item.context.clone(), 11., 16.)
                                        .font_family(MONO)
                                        .text_color(p.secondary),
                                ),
                        )
                    })
                    .child(
                        row().child(
                            button(("fix-problem", i))
                                .h(px(26.))
                                .px(px(8.))
                                .text_size(px(12.))
                                .bg(p.card)
                                .child(tr!("problems.fix"))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    cx.stop_propagation();
                                    s.prompt(
                                        &format!("{prompt}\n\nReview and fix this LaTeX problem."),
                                        w,
                                        cx,
                                    )
                                })),
                        ),
                    )
                })
                .tooltip(tip(hint))
                .on_click(cx.listener(move |s, _, w, cx| {
                    if let Some(item) = s.listed_problems().iter().find(|f| f.key == id) {
                        s.select_problem(item, w, cx)
                    }
                }));
            list = list.child(block.child(entry));
        }
        col().size_full().p(px(12.)).child(
            col()
                .flex_1()
                .p(px(10.))
                .gap(px(7.))
                .rounded(px(16.))
                .bg(p.code)
                .border_1()
                .border_color(p.border)
                .child(heading)
                .child(filters)
                .child(list),
        )
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_problems(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let path = crate::exercise::sandbox()?.join("projects/sample/chapter-problem.tex");
        let bad = "First line.\n\\prismUnknownCommand\n";
        let source = r"\documentclass{article}
\begin{document}
\input{chapter-problem}
\label{duplicate}\label{duplicate}
\end{document}";
        fs::write(&path, bad)?;
        let (old, realtime) = d.change(|s, w, cx| {
            let old = s.active_tab().unwrap().syntax.text.clone();
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            s.load_files(cx);
            s.replace(0..old.len(), source.into(), Some(0..0), w, cx);
            s.show_panel(Panel::Log, cx);
            s.choose_filter("error", cx);
            s.compile(false, w, cx);
            (old, realtime)
        })?;
        d.until("failed build plus editor issues", |s, _| {
            s.build.job.is_none() && s.build.error.is_some() && s.tools.live.pending.is_none()
        })
        .await?;
        let items = d.read(|s, _| {
            s.listed_problems()
                .iter()
                .map(Item::details)
                .collect::<Vec<_>>()
        })?;
        ensure!(
            items
                .iter()
                .any(|item| item.contains("chapter-problem.tex:2")),
            "Closed chapter should be linked {items:?}"
        );
        d.key("f8").await?;
        ensure!(
            d.read(|s, cx| s.active_tab().unwrap().rel == "chapter-problem.tex"
                && s.active_editor().unwrap().read(cx).cursor_position().line == 1)?,
            "F8 across files"
        );
        d.shot("problems")?;
        d.key("f8").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().rel == "main.tex")?,
            "F8 to live issue"
        );
        d.key("shift-f8").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().rel == "chapter-problem.tex")?,
            "Shift+F8 to closed chapter"
        );
        d.change(|s, w, cx| {
            s.replace(0..bad.len(), "Fixed chapter.".into(), Some(0..0), w, cx);
            s.compile(false, w, cx);
        })?;
        d.until("successful rebuild with live errors", |s, _| {
            s.build.job.is_none() && s.tools.live.pending.is_none() && s.build.error.is_none()
        })
        .await?;
        ensure!(
            d.read(|s, _| {
                let items = s.listed_problems();
                items.len() == 2
                    && items.iter().all(|item| {
                        item.source == "Editor" && item.key.message.contains("Duplicate label")
                    })
            })?,
            "Replace stale build errors and retain editor findings"
        );
        d.change(|s, w, cx| {
            s.choose_filter("", cx);
            s.close_tab(s.active.unwrap(), w, cx);
            s.open_tab("main.tex".into(), w, cx);
            s.replace(0..source.len(), old, Some(0..0), w, cx);
            s.show_panel(Panel::Pdf, cx);
        })?;
        fs::remove_file(path)?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.settings.realtime = realtime;
            s.compile(false, w, cx);
        })?;
        d.until("restore preview", |s, _| {
            s.build.job.is_none() && s.build.error.is_none()
        })
        .await?;
        eprintln!("✓ filtered Problems, F8 across files, successful rebuild with editor findings");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Item, compiler, group, latex};
    fn issue(severity: &'static str, message: &str) -> Item {
        Item::build(
            compiler::Diagnostic {
                line: None,
                file: None,
                severity,
                message: message.into(),
                context: String::new(),
            },
            "main.tex",
        )
    }

    #[test]
    fn missing_accents_have_a_visible_base_only_in_the_title() {
        let raw = "Missing character: \u{031b} (U+031B) in font lmroman";
        let item = issue("warning", raw);
        assert!(item.title.contains("◌\u{031b} (U+031B)"));
        assert_eq!(item.key.message, raw);
        assert!(item.details().contains(raw));
        assert!(
            item.note
                .as_deref()
                .unwrap()
                .contains(r"\XeTeXinputnormalization=1")
        );
    }

    #[test]
    fn two_labels_on_one_line_have_independent_unicode_columns() {
        let text = "😀 đồ thị a b";
        let at = text.find('a').unwrap();
        let p = latex::Problem {
            range: at..at + 1,
            line: 1,
            message: latex::ProblemText::Syntax,
        };
        let item = Item::editor("one.tex", &p, "error", Some(text));
        assert_eq!(item.column, Some(11));
        assert_eq!(item.context, text);
    }

    #[test]
    fn consolidate_reports_by_location_and_keep_distinct_anchors() {
        let problem = |file: &str, context: &str| {
            Item::build(
                compiler::Diagnostic {
                    line: Some(4),
                    file: Some(file.into()),
                    severity: "warning",
                    message: format!("warning: {file}:4: Missing thing"),
                    context: context.into(),
                },
                "main.tex",
            )
        };
        let mut items = vec![
            problem("b.tex", "second file"),
            problem("a.tex", "first"),
            problem("a.tex", "more"),
        ];
        for pos in [40, 50] {
            items.push(Item::editor(
                "b.tex",
                &latex::Problem {
                    line: 4,
                    range: pos..pos + 3,
                    message: latex::ProblemText::Missing("thing".into()),
                },
                "warning",
                None,
            ));
        }
        let result = group(items);
        assert_eq!(result.len(), 4);
        assert_eq!(result[0].location(), "a.tex:4");
        assert_eq!(result[0].context, "first\nmore");
        assert_eq!(result[0].key.message, "Missing thing");
        assert_eq!(result[3].range, Some(50..53));
    }
}
