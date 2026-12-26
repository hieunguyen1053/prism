use super::*;
use std::collections::{BTreeMap, BTreeSet};

mod view;

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Filter {
    #[default]
    All,
    Errors,
    Warnings,
    Info,
}

impl Filter {
    fn matches(self, item: &Item) -> bool {
        self == Self::All || self == item.category()
    }
}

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
    filter: Filter,
    selected: Option<Key>,
    expanded: BTreeSet<Key>,
    raw_open: bool,
    scroll: ScrollHandle,
    raw_scroll: UniformListScrollHandle,
    menu_button: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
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
            note: None,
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

    fn category(&self) -> Filter {
        match self.key.severity {
            "error" => Filter::Errors,
            "warning" => Filter::Warnings,
            _ => Filter::Info,
        }
    }

    fn guidance(&self) -> Option<(&str, &'static str)> {
        let message = self.key.message.trim_start_matches("! ");
        if compiler::missing_character(message) {
            Some((
                tr!("problems.glyph"),
                "https://docs.overleaf.com/troubleshooting-and-support/typesetting-non-latin-languages",
            ))
        } else if message.starts_with("Undefined control sequence") {
            Some((
                tr!("problems.command"),
                "https://www.overleaf.com/learn/latex/Errors/Undefined_control_sequence",
            ))
        } else if message.starts_with("Missing $ inserted") {
            Some((
                tr!("problems.math"),
                "https://www.overleaf.com/learn/latex/Errors/Missing_%24_inserted",
            ))
        } else if message.starts_with("Extra alignment tab") {
            Some((
                tr!("problems.columns"),
                "https://www.overleaf.com/learn/latex/Errors/Extra_alignment_tab_has_been_changed_to_%5Ccr",
            ))
        } else if let Some(note) = self.note.as_deref() {
            Some((
                note,
                "https://www.overleaf.com/learn/latex/Referencing_Figures",
            ))
        } else if self.key.severity == "box" {
            Some((
                tr!("problems.box"),
                "https://www.overleaf.com/learn/how-to/Understanding_underfull_and_overfull_box_warnings",
            ))
        } else {
            None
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
    let mut seen = BTreeMap::<Key, usize>::new();
    let mut out = Vec::<Item>::new();
    for item in items {
        if let Some(&index) = seen.get(&item.key) {
            let prior = &mut out[index];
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
            seen.insert(item.key.clone(), out.len());
            out.push(item);
        }
    }
    // Preserve the compiler's original order within each severity.
    out.sort_by_key(Item::category);
    out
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
            .filter(|item| filter.matches(item))
            .collect()
    }

    pub(in crate::workspace) fn show_missing_character(&mut self, cx: &mut Context<Self>) {
        self.show_panel(Panel::Log, cx);
        self.choose_filter(Filter::Warnings, cx);
        if let Some((index, item)) = self
            .listed_problems()
            .into_iter()
            .enumerate()
            .find(|(_, item)| compiler::missing_character(&item.key.message))
        {
            self.tools.problems.selected = Some(item.key.clone());
            self.tools.problems.expanded.insert(item.key);
            self.tools.problems.scroll.scroll_to_item(index);
        }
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

    fn can_jump_to_problem(&self, key: &Key) -> bool {
        key.line.is_some_and(|line| line > 0)
            && self
                .files
                .iter()
                .any(|f| f.rel == key.path && f.kind.is_text())
    }

    fn select_problem(
        &mut self,
        item: &Item,
        highlight_line: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &item.key;
        self.tools.problems.selected = Some(key.clone());
        // Compiler output may refer to external package files. Only navigate to
        // known project files, and only select byte ranges from the live editor.
        if let Some(line) = key.line
            && self.can_jump_to_problem(key)
        {
            self.jump(&key.path, line, w, cx);
            if let Some(tab) = self.active_tab().filter(|t| t.rel == key.path)
                && let Some(ed) = &tab.editor
            {
                let text = &tab.syntax.text;
                let source = latex::line_range(text, line);
                let range = item.range.clone().filter(|range| {
                    source.contains(&range.start) && text.get(range.clone()).is_some()
                });
                if let Some(range) = range.or_else(|| highlight_line.then_some(source)) {
                    ed.update(cx, |s, cx| folding::reveal(s, range, cx));
                }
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
        self.select_problem(&items[i], false, w, cx);
        self.tools.problems.scroll.scroll_to_item(i);
    }

    fn choose_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.tools.problems.filter = filter;
        self.tools.problems.selected = None;
        self.tools.problems.scroll.set_offset(Point::default());
        cx.notify();
    }
}

#[cfg(feature = "visual-tests")]
mod exercise;

#[cfg(test)]
mod tests {
    use super::{Filter, Item, compiler, group, latex};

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
            item.guidance()
                .unwrap()
                .0
                .contains(r"\XeTeXinputnormalization=1")
        );
    }

    #[test]
    fn filters_keep_log_order_and_include_boxes_in_info() {
        let issues = group([
            issue("box", r"Overfull \hbox"),
            issue("warning", "First warning"),
            issue("error", "Z"),
            issue("info", "Note"),
            issue("error", "A"),
            issue("warning", "First warning"),
        ]);
        let messages = |filter: Filter| {
            issues
                .iter()
                .filter(|i| filter.matches(i))
                .map(|i| i.key.message.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            messages(Filter::All),
            ["Z", "A", "First warning", r"Overfull \hbox", "Note"]
        );
        assert_eq!(messages(Filter::Errors), ["Z", "A"]);
        assert_eq!(messages(Filter::Warnings), ["First warning"]);
        assert_eq!(messages(Filter::Info), [r"Overfull \hbox", "Note"]);
    }

    #[test]
    fn explanations_are_specific_to_known_diagnostics() {
        for message in [
            "Undefined control sequence.",
            "! Missing $ inserted.",
            "Extra alignment tab has been changed to \\cr.",
        ] {
            let item = issue("error", message);
            let (text, link) = item.guidance().unwrap();
            assert!(!text.is_empty() && link.starts_with("https://www.overleaf.com/learn/"));
        }
        assert!(issue("box", r"Underfull \vbox").guidance().is_some());
        assert!(issue("warning", "Unknown warning").guidance().is_none());
    }

    #[test]
    fn reference_guidance_preserves_the_original_location_and_message() {
        let problem = latex::Problem {
            line: 1,
            range: 0..5,
            message: latex::ProblemText::DuplicateLabel {
                label: "eq. 1".into(),
                location: "intro.tex:7".into(),
            },
        };
        let item = Item::editor("main.tex", &problem, "error", None);
        let (title, note) = (&item.title, item.note.as_deref().unwrap());
        assert_eq!(title, "Duplicate label “eq. 1”.");
        assert_eq!(note, "Also defined at intro.tex:7. Rename one definition.");
        assert_eq!(item.guidance().unwrap().0, note);
        assert!(item.details().contains(&format!("{title} {note}")));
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
        assert_eq!(result[0].location(), "b.tex:4");
        assert_eq!(result[1].location(), "a.tex:4");
        assert_eq!(result[1].context, "first\nmore");
        assert_eq!(result[0].key.message, "Missing thing");
        assert_eq!(result[3].range, Some(50..53));
    }
}
