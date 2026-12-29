use super::*;
use crate::latex::{Heading, OutlineKind, OutlineObject};
use std::collections::HashMap;

mod view;

struct Target {
    path: String,
    title: String,
    line_title: bool,
    line: usize,
    range: Range<usize>,
    object: Option<OutlineObject>,
    level: usize,
    parent: Option<usize>,
    has_children: bool,
}

// Byte offsets in each editor, in source order rather than expanded document order.
type Locations = HashMap<String, Vec<(usize, Option<usize>)>>;

// The outline is cached across language changes. Preserve source text and
// translate only when the warning tooltip is displayed.
#[derive(Debug, PartialEq)]
enum Warning {
    Skipped(String),
    Unavailable(String),
    Unreadable(String),
    Truncated,
    Unresolved {
        path: String,
        line: usize,
        input: String,
    },
}

impl Warning {
    fn text(&self) -> String {
        match self {
            Self::Skipped(path) => tr!("outline.skipped", path = path),
            Self::Unavailable(path) => tr!("outline.skip", path = path),
            Self::Unreadable(path) => tr!("outline.read", path = path),
            Self::Truncated => tr!("outline.truncated").into(),
            Self::Unresolved { path, line, input } => {
                tr!(
                    "outline.unresolved",
                    path = path,
                    line = line,
                    input = input
                )
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Outline {
    targets: Vec<Target>,
    locations: Locations,
    warnings: Vec<Warning>,
    hidden: HashSet<OutlineObject>,
    collapsed: HashSet<usize>,
    has_branches: bool,
    can_collapse: bool,
    rows: Vec<usize>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    pub(super) filter_button: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    refresh: Option<Task<()>>,
    cache: Cache,
}

type Cache = HashMap<String, (Entry, Arc<Vec<Heading>>)>;
type Buffers = HashMap<String, (String, Arc<Vec<Heading>>)>;

#[derive(Default)]
struct Walk {
    targets: Vec<Target>,
    locations: Locations,
    warnings: Vec<Warning>,
    cache: Cache,
    sections: Vec<(usize, usize)>,
    depth: HashSet<String>,
    visits: usize,
}

impl Walk {
    fn visit(&mut self, root: &Path, sources: &project::Sources<'_>, open: &Buffers, path: &str) {
        // Bound expansion even for graphs which repeatedly include the same subtree.
        if self.visits >= 1024 || self.depth.len() >= 64 || !self.depth.insert(path.to_owned()) {
            self.warnings.push(Warning::Skipped(path.to_owned()));
            return;
        }
        self.visits += 1;
        let headings = if let Some((_, items)) = open.get(path) {
            items.clone()
        } else if let Some((_, items)) = self.cache.get(path) {
            items.clone()
        } else {
            let Some(file) = sources
                .files
                .get(Path::new(path))
                .copied()
                .filter(|e| e.kind == Kind::Tex && e.size <= 4 * 1024 * 1024)
            else {
                self.warnings.push(Warning::Unavailable(path.to_owned()));
                self.depth.remove(path);
                return;
            };
            let Ok(text) = project::read(root, path) else {
                self.warnings.push(Warning::Unreadable(path.to_owned()));
                self.depth.remove(path);
                return;
            };
            // Match the text loaded into the editor, including on Windows.
            let items = Arc::new(latex::Syntax::new(Kind::Tex, text.replace("\r\n", "\n")).outline);
            self.cache
                .insert(path.to_owned(), (file.clone(), items.clone()));
            items
        };
        let mut locations = vec![(0, self.parent())];
        for h in headings.iter() {
            if self.targets.len() >= 10000 || self.warnings.len() >= 1000 {
                if self.warnings.last() != Some(&Warning::Truncated) {
                    self.warnings.push(Warning::Truncated);
                }
                break;
            }
            let index = self.targets.len();
            let object = match h.kind {
                OutlineKind::Include => {
                    let from = Path::new(path).parent().unwrap_or(Path::new(""));
                    if let Some(rel) = sources.resolve(from, &h.title, &["tex", "ltx"]) {
                        self.visit(root, sources, open, rel);
                        locations.push((h.range.end, self.parent()));
                    } else {
                        self.warnings.push(Warning::Unresolved {
                            path: path.to_owned(),
                            line: h.line,
                            input: h.title.clone(),
                        });
                    }
                    continue;
                }
                OutlineKind::Section(level) => {
                    while self.sections.last().is_some_and(|&(l, _)| l >= level) {
                        self.sections.pop();
                    }
                    None
                }
                OutlineKind::Object(object) => Some(object),
            };
            self.targets.push(Target {
                path: path.to_owned(),
                line: h.line,
                range: h.range.clone(),
                title: h.title.clone(),
                line_title: h.line_title,
                object,
                level: self.sections.len(),
                parent: self.parent(),
                has_children: false,
            });
            locations.push((h.range.start, Some(index)));
            if let OutlineKind::Section(level) = h.kind {
                self.sections.push((level, index));
            }
        }
        self.locations.entry(path.to_owned()).or_insert(locations);
        self.depth.remove(path);
    }

    fn parent(&self) -> Option<usize> {
        self.sections.last().map(|&(_, i)| i)
    }

    fn build(
        root: &Path,
        files: &[Entry],
        active: &str,
        selected: Option<&str>,
        open: Buffers,
        mut cache: Cache,
    ) -> Self {
        let Some(main) = project::tex_root_with(root, files, active, selected, |e| {
            open.get(&e.rel).map(|(head, _)| head.clone()).or_else(|| {
                crate::reader::text_prefix(&project::project_path(root, &e.rel).ok()?, 65536).ok()
            })
        }) else {
            return Self::default();
        };
        let sources = project::Sources {
            files: files
                .iter()
                .filter(|file| file.kind == Kind::Tex)
                .map(|f| (Path::new(&f.rel), f))
                .collect(),
            main_dir: Path::new(&main).parent().unwrap_or(Path::new("")),
        };
        cache.retain(|rel, (entry, _)| {
            sources
                .files
                .get(Path::new(rel))
                .is_some_and(|&e| e == entry)
        });
        let mut result = Self {
            cache,
            ..Default::default()
        };
        result.visit(root, &sources, &open, &main);
        result
    }
}

impl Outline {
    fn apply(&mut self, result: Walk) {
        if !self.collapsed.is_empty() {
            self.restore_folds(&result.targets);
        }
        self.targets = result.targets;
        self.locations = result.locations;
        self.warnings = result.warnings;
        self.cache = result.cache;
        self.rebuild_rows();
    }

    fn restore_folds(&mut self, next: &[Target]) {
        // Typing usually shifts line numbers or changes a title in place. Keep
        // indices in that case, including when two sections had the same title.
        if self.targets.len() == next.len()
            && self.targets.iter().zip(next).all(|(old, new)| {
                old.path == new.path
                    && old.object == new.object
                    && old.level == new.level
                    && (old.title == new.title || old.line == new.line)
            })
        {
            return;
        }
        // Match repeated titles in document order. A renamed heading can still be
        // recognized by its source line if neither side matched by title.
        let mut by_title = HashMap::<_, Vec<usize>>::new();
        for (i, t) in next
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, t)| t.object.is_none())
        {
            by_title.entry((&t.path, &t.title)).or_default().push(i);
        }
        let mut renamed = HashSet::new();
        let mut folds = HashSet::new();
        for (i, t) in self
            .targets
            .iter()
            .enumerate()
            .filter(|(_, t)| t.object.is_none())
        {
            let matched = by_title.get_mut(&(&t.path, &t.title)).and_then(Vec::pop);
            if self.collapsed.contains(&i) {
                if let Some(j) = matched {
                    folds.insert(j);
                } else {
                    renamed.insert((&t.path, t.line));
                }
            }
        }
        for i in by_title.into_values().flatten() {
            if renamed.remove(&(&next[i].path, next[i].line)) {
                folds.insert(i);
            }
        }
        self.collapsed = folds;
    }

    fn rebuild_rows(&mut self) {
        self.rows.clear();
        let mut folded_level = None;
        for i in 0..self.targets.len() {
            self.targets[i].has_children = false;
            let t = &self.targets[i];
            if t.object.is_some_and(|kind| self.hidden.contains(&kind)) {
                continue;
            }
            let level = t.level;
            if let Some(parent) = t.parent {
                self.targets[parent].has_children = true;
            }
            if folded_level.is_some_and(|l| level > l) {
                continue;
            }
            self.rows.push(i);
            folded_level = self.collapsed.contains(&i).then_some(level);
        }
        self.has_branches = self.targets.iter().any(|t| t.has_children);
        self.can_collapse = self
            .rows
            .iter()
            .any(|&i| self.targets[i].has_children && !self.collapsed.contains(&i));
    }

    fn row_at(&self, path: &str, cursor: usize) -> Option<usize> {
        let locations = self.locations.get(path)?;
        let end = locations.partition_point(|&(start, _)| start <= cursor);
        let mut index = locations[..end].last()?.1?;
        let t = &self.targets[index];
        if t.object.is_some() && cursor > t.range.end {
            index = t.parent?;
        }
        loop {
            if let Ok(row) = self.rows.binary_search(&index) {
                return Some(row);
            }
            index = self.targets[index].parent?;
        }
    }
}

impl Workspace {
    pub(super) fn has_outline(&self) -> bool {
        let doc = &self.document_outline;
        self.active_tab().is_some_and(|t| t.kind == Kind::Tex)
            && (!doc.targets.is_empty() || !doc.warnings.is_empty())
    }

    fn outline_selection(&self, cx: &App) -> Option<usize> {
        let tab = self.active_tab()?;
        let cursor = tab.editor.as_ref()?.read(cx).cursor();
        self.document_outline.row_at(&tab.rel, cursor)
    }

    pub(super) fn sync_outline_cursor(&mut self, cx: &App) -> bool {
        let current = self.outline_selection(cx);
        let doc = &mut self.document_outline;
        if doc.selected == current {
            return false;
        }
        doc.selected = current;
        if let Some(row) = current {
            doc.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        true
    }

    pub(super) fn update_outline(&mut self, cx: &mut Context<Self>) {
        self.document_outline.refresh = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let Ok((root, files, active, selected, open, cache)) = this.read_with(cx, |s, _| {
                let open = s
                    .tabs
                    .iter()
                    .filter(|t| t.kind == Kind::Tex && !t.large)
                    .map(|t| {
                        let text = &t.syntax.text;
                        (
                            t.rel.clone(),
                            (
                                text[..text.floor_char_boundary(65536.min(text.len()))].to_string(),
                                Arc::new(t.syntax.outline.clone()),
                            ),
                        )
                    })
                    .collect();
                (
                    s.root.clone(),
                    s.files.clone(),
                    s.active_tab().map(|t| t.rel.clone()).unwrap_or_default(),
                    s.compiler_options.main.clone(),
                    open,
                    s.document_outline.cache.clone(),
                )
            }) else {
                return;
            };
            let result = cx
                .background_spawn(async move {
                    Walk::build(&root, &files, &active, selected.as_deref(), open, cache)
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.document_outline.apply(result);
                s.sync_outline_cursor(cx);
                cx.notify();
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Arc, Buffers, Cache, HashSet, Kind, Outline, OutlineObject, Result, Walk, fs, latex,
        project,
    };

    fn single_file(text: &str) -> Result<Walk> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        fs::write(root.join("main.tex"), text)?;
        Ok(Walk::build(
            root,
            &project::scan(root)?,
            "main.tex",
            None,
            Buffers::new(),
            Cache::new(),
        ))
    }

    #[test]
    fn outline_follows_nested_includes_in_place_and_prefers_live_headings() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        fs::create_dir(root.join("chapters"))?;
        fs::write(
            root.join("main.tex"),
            r"\documentclass{book}
\chapter{First}\input{chapters/one}\input{missing}\chapter{Last}",
        )?;
        fs::write(
            root.join("chapters/one.tex"),
            r"\section{Middle}\input{two}
\begin{figure}\caption{A plot}\end{figure}
\begin{table}\label{tab:key}\end{table}
\begin{equation}\label{eq:key}a=b\end{equation}",
        )?;
        fs::write(root.join("chapters/two.tex"), r"\subsection{Old}")?;
        let files = project::scan(root)?;
        let draft = "Text\n\\subsection{Việt Nam}\n\\input{main}".to_owned();
        let open = Buffers::from([(
            "chapters/two.tex".to_owned(),
            (
                draft.clone(),
                Arc::new(latex::Syntax::new(Kind::Tex, draft).outline),
            ),
        )]);
        let result = Walk::build(
            root,
            &files,
            "chapters/two.tex",
            None,
            open,
            Default::default(),
        );
        let titles = result
            .targets
            .iter()
            .map(|t| t.title.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            titles,
            [
                "First",
                "Middle",
                "Việt Nam",
                "A plot",
                "tab:key",
                "eq:key",
                "Last"
            ]
        );
        assert_eq!(result.warnings.len(), 2);
        let nested = &result.targets[2];
        assert_eq!(
            (&*nested.path, nested.line, nested.level),
            ("chapters/two.tex", 2, 2)
        );
        let mut doc = Outline::default();
        doc.apply(result);
        let nested_at = doc.targets[2].range.start;
        let figure_at = doc.targets[3].range.start;
        assert_eq!(doc.row_at("chapters/two.tex", 0), Some(1));
        assert_eq!(doc.row_at("chapters/two.tex", nested_at), Some(2));
        assert_eq!(doc.row_at("chapters/one.tex", figure_at), Some(3));
        assert_eq!(
            doc.row_at("chapters/one.tex", doc.targets[5].range.end + 1),
            Some(2)
        );
        doc.collapsed.insert(1);
        doc.rebuild_rows();
        assert_eq!(doc.rows, [0, 1, 6]);
        assert_eq!(doc.row_at("chapters/two.tex", nested_at), Some(1));
        assert_eq!(doc.row_at("chapters/one.tex", figure_at), Some(1));
        Ok(())
    }

    #[test]
    fn same_line_commands_use_editor_byte_offsets() -> Result<()> {
        let text = "Text\r\n\\section{Mở đầu} \\[x\\] \\subsection{B}";
        let mut doc = Outline::default();
        doc.apply(single_file(text)?);
        let normalized = text.replace("\r\n", "\n");
        let formula = normalized.find("\\[").unwrap();
        let section = normalized.find("\\subsection").unwrap();
        assert_eq!(doc.targets[1].range.start, formula);
        assert_eq!(doc.row_at("main.tex", formula - 1), Some(0));
        assert_eq!(doc.row_at("main.tex", formula), Some(1));
        assert_eq!(doc.row_at("main.tex", section), Some(2));
        Ok(())
    }

    #[test]
    fn selection_follows_object_ranges_filters_and_folded_ancestors() -> Result<()> {
        use OutlineObject::*;
        let mut doc = Outline::default();
        let source = r"Intro
\section{A}
\subsubsection{B}
\begin{figure}
\caption{Table · this is a figure}
\end{figure}
Text
\begin{table}\caption{B}\end{table}
\[y=x\]
\section{C}";
        doc.apply(single_file(source)?);
        let at = |line| latex::line_range(source, line).start;
        assert_eq!(doc.row_at("main.tex", 1), None);
        assert_eq!(doc.row_at("other.tex", 5), None);
        assert_eq!(doc.targets[1].level, 1);
        assert_eq!(doc.targets[2].level, 2);
        assert_eq!(doc.targets[2].object, Some(Figure));
        assert_eq!(doc.targets[3].object, Some(Table));
        assert_eq!(doc.targets[4].object, Some(Equation));
        for line in 4..=6 {
            assert_eq!(doc.row_at("main.tex", at(line)), Some(2));
        }
        assert_eq!(doc.row_at("main.tex", at(7)), Some(1));
        doc.hidden.insert(Figure);
        doc.rebuild_rows();
        assert_eq!(doc.rows, [0, 1, 3, 4, 5]);
        assert_eq!(doc.row_at("main.tex", at(5)), Some(1));
        assert_eq!(doc.row_at("main.tex", at(9)), Some(3));
        doc.hidden.extend([Table, Equation]);
        doc.rebuild_rows();
        assert!(!doc.targets[1].has_children);
        assert_eq!(doc.rows, [0, 1, 5]);
        doc.collapsed.insert(0);
        doc.hidden.clear();
        doc.rebuild_rows();
        assert_eq!(doc.rows, [0, 5]);
        assert_eq!(doc.row_at("main.tex", at(8)), Some(0));
        assert_eq!(doc.row_at("main.tex", at(10)), Some(1));
        assert!(doc.has_branches && !doc.can_collapse);
        Ok(())
    }

    #[test]
    fn folds_survive_repeated_titles_insertions_and_renames() -> Result<()> {
        let mut doc = Outline::default();
        let source = "\\section{Same}\n\\subsection{One}\n\\section{Same}\n\\subsection{Two}";
        doc.apply(single_file(source)?);
        doc.collapsed.insert(2);
        doc.apply(single_file(&source.replacen("Same", "First", 1))?);
        assert_eq!(doc.collapsed, HashSet::from([2]));
        doc.apply(single_file(source)?);
        let shifted = format!("\\section{{New}}\n\n{source}");
        doc.apply(single_file(&shifted)?);
        assert_eq!(doc.rows, [0, 1, 2, 3]);
        assert_eq!(doc.collapsed, HashSet::from([3]));
        doc.apply(single_file(&shifted.replace(
            "Same}\n\\subsection{Two",
            "Renamed}\n\\subsection{Two",
        ))?);
        assert_eq!(doc.collapsed, HashSet::from([3]));
        doc.apply(single_file("\\section{New}")?);
        assert!(doc.collapsed.is_empty());
        Ok(())
    }

    #[test]
    fn long_outline_is_bounded_and_selectable_at_both_ends() -> Result<()> {
        let mut doc = Outline::default();
        let text = "\\section{Topic}\n\\subsection{Details}\n".repeat(5_001);
        doc.apply(single_file(&text)?);
        assert_eq!(doc.rows.len(), 10_000);
        assert_eq!(doc.warnings, [super::Warning::Truncated]);
        assert_eq!(doc.row_at("main.tex", 1), Some(0));
        let last = latex::line_range(&text, 10_000).start;
        assert_eq!(doc.row_at("main.tex", last), Some(9_999));
        doc.collapsed.extend((0..10_000).step_by(2));
        doc.rebuild_rows();
        assert_eq!(doc.rows.len(), 5_000);
        assert_eq!(doc.row_at("main.tex", last), Some(4_999));
        Ok(())
    }
}

#[cfg(feature = "visual-tests")]
mod exercise;
