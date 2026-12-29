//! Static manuscript statistics. Walk includes where they occur, without running TeX.
use super::{OutlineKind, code_only, heading, span, trim_braces};
use crate::{
    project::{self, Kind, Sources},
    references::Project,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, LazyLock},
};
use tree_sitter::Node;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub limit: Option<u32>,
    pub abstract_limit: Option<u32>,
    pub headings: bool,
    pub captions: bool,
    pub notes: bool,
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub struct Words {
    pub body: usize,
    pub headings: usize,
    pub captions: usize,
    pub notes: usize,
}

impl Words {
    pub fn total(self, options: Options) -> usize {
        self.body
            + self.headings * usize::from(options.headings)
            + self.captions * usize::from(options.captions)
            + self.notes * usize::from(options.notes)
    }
    fn add(&mut self, other: Self) {
        self.body += other.body;
        self.headings += other.headings;
        self.captions += other.captions;
        self.notes += other.notes;
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Section {
    pub title: String,
    pub path: String,
    pub line: usize,
    pub depth: usize,
    pub words: Words,
}

#[derive(Default, Debug, PartialEq, Eq, Clone)]
pub struct Report {
    pub main: String,
    pub files: usize,
    pub words: Words,
    pub abstract_section: Option<Section>,
    pub sections: Vec<Section>,
    pub figures: usize,
    pub tables: usize,
    pub inline: usize,
    pub displayed: usize,
    pub incomplete: Vec<String>,
}

#[derive(Default)]
struct Chunk {
    words: Words,
    figures: usize,
    tables: usize,
    inline: usize,
    displayed: usize,
}

enum Event {
    Section(usize, String, usize),
    Abstract(usize),
    EndAbstract,
    Include(String, Role),
    Counts(Chunk),
}

#[derive(Default)]
struct Parsed {
    events: Vec<Event>,
    partial: bool,
}

// Cache only the counts and events for sources still reachable in this document.
// A file included in a float or a footnote inherits that context.
#[derive(Default)]
pub struct Cache(HashMap<(String, Role), ([u8; 32], Arc<Parsed>)>);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Role {
    Body,
    Heading,
    Caption,
    Footnote,
    Skip,
}

impl Parsed {
    fn counts(&mut self) -> &mut Chunk {
        if !matches!(self.events.last(), Some(Event::Counts(_))) {
            self.events.push(Event::Counts(Chunk::default()));
        }
        let Some(Event::Counts(stats)) = self.events.last_mut() else {
            unreachable!()
        };
        stats
    }

    fn parse(text: &str, role: Role) -> Self {
        // Mask verbatim, comments and the preamble, retaining line numbers for jumps.
        static DOCUMENT: LazyLock<regex::Regex> =
            LazyLock::new(|| regex::Regex::new(r"\\(?:begin|end)\s*\{document\}").unwrap());
        let mut source = code_only(text);
        let mut doc = DOCUMENT.find_iter(&source);
        if let Some(start) = doc.find(|m| m.as_str().starts_with(r"\begin")) {
            let end = doc
                .find(|m| m.as_str().starts_with(r"\end"))
                .map_or(source.len(), |m| m.end());
            let prefix = start.start();
            source.truncate(end);
            let lines = source[..prefix].bytes().filter(|b| *b == b'\n').count();
            source.replace_range(..prefix, &"\n".repeat(lines));
        }
        let mut out = Self::default();
        if source.trim().is_empty() {
            return out;
        }
        // Use the same grammar as Outline, but do not build editor decorations.
        let mut parser = super::Parser::new();
        parser
            .set_language(&tree_sitter_latex::LANGUAGE.into())
            .expect("LaTeX grammar");
        if let Some(tree) = parser.parse(&source, None) {
            out.partial = tree.root_node().has_error();
            out.visit(tree.root_node(), &source, role, 0);
        } else {
            out.partial = true;
        }
        out
    }

    fn visit(&mut self, n: Node<'_>, text: &str, role: Role, depth: usize) {
        if depth >= 128 || self.events.len() >= 30000 {
            self.partial = true;
            return;
        }
        let field = |key| {
            n.child_by_field_name(key)
                .map(|node| span(text, node.byte_range()))
                .unwrap_or("")
        };
        let line = n.start_position().row + 1;
        let mut children_role = role;
        let mut end_abstract = false;
        match n.kind() {
            "word" => {
                if matches!(role, Role::Skip) {
                    return;
                }
                let count = span(text, n.byte_range()).unicode_words().count();
                let words = &mut self.counts().words;
                match role {
                    Role::Body => words.body += count,
                    Role::Heading => words.headings += count,
                    Role::Caption => words.captions += count,
                    Role::Footnote => words.notes += count,
                    Role::Skip => {}
                }
                return;
            }
            "inline_formula" => {
                self.counts().inline += 1;
                return;
            }
            "displayed_equation" | "math_environment" => {
                self.counts().displayed += 1;
                return;
            }
            "generic_environment" => {
                let env = n
                    .child_by_field_name("begin")
                    .and_then(|b| b.child_by_field_name("name"))
                    .map(|name| trim_braces(span(text, name.byte_range())).trim_end_matches('*'))
                    .unwrap_or("");
                match env {
                    "abstract" => {
                        self.events.push(Event::Abstract(line));
                        end_abstract = true;
                    }
                    "figure" | "wrapfigure" => {
                        self.counts().figures += 1;
                        children_role = Role::Skip;
                    }
                    "table" | "longtable" | "wraptable" => {
                        self.counts().tables += 1;
                        children_role = Role::Skip;
                    }
                    "tabular" | "tabularx" | "array" | "thebibliography" | "tikzpicture"
                    | "verbatim" | "Verbatim" | "lstlisting" | "minted" | "comment" => return,
                    _ => {}
                }
            }
            "graphics_include" | "svg_include" | "inkscape_include" => {
                if !matches!(role, Role::Skip) {
                    self.counts().figures += 1;
                }
                return;
            }
            "latex_include" | "import_include" => {
                if let Some(h) = heading(n, text) {
                    self.events.push(Event::Include(h.title, role));
                } else {
                    self.partial = true;
                }
                return;
            }
            "part" | "chapter" | "section" | "subsection" | "subsubsection" | "paragraph"
            | "subparagraph" => {
                if let Some(h) = heading(n, text)
                    && let OutlineKind::Section(level) = h.kind
                {
                    self.events.push(Event::Section(level, h.title, line));
                }
                // The grammar nests the body and child sections under this node too.
                let title = n.child_by_field_name("text");
                let short = n.child_by_field_name("toc");
                for child in n.named_children(&mut n.walk()) {
                    if Some(child) != short {
                        self.visit(
                            child,
                            text,
                            if Some(child) == title {
                                Role::Heading
                            } else {
                                role
                            },
                            depth + 1,
                        );
                    }
                }
                return;
            }
            "caption" | "title_declaration" | "hyperlink" | "color_reference" | "text_mode" => {
                let (key, r) = match n.kind() {
                    "caption" => ("long", Role::Caption),
                    "title_declaration" => ("text", Role::Heading),
                    "hyperlink" => ("label", role),
                    "text_mode" => ("content", role),
                    _ => ("text", role),
                };
                if let Some(child) = n.child_by_field_name(key) {
                    self.visit(child, text, r, depth + 1);
                }
                return;
            }
            "generic_command" => match field("command").trim_end_matches('*') {
                r"\footnote" | r"\footnotetext" | r"\thanks" => children_role = Role::Footnote,
                r"\subcaption" => children_role = Role::Caption,
                r"\emph" | r"\textbf" | r"\textit" | r"\textrm" | r"\textnormal" | r"\textsf"
                | r"\texttt" | r"\textsc" | r"\textsl" | r"\textup" | r"\underline"
                | r"\enquote" | r"\mbox" | r"\MakeUppercase" | r"\MakeLowercase" | r"\sout"
                | r"\hl" => {}
                r"\input" | r"\include" | r"\import" => {
                    self.partial = true;
                    return;
                }
                _ => return,
            },
            "source_file" | "text" | "curly_group" | "curly_group_text" | "enum_item" | "ERROR" => {
            }
            // References, citations, definitions, environment names and options are metadata.
            _ => return,
        }
        for child in n.named_children(&mut n.walk()) {
            self.visit(child, text, children_role, depth + 1);
        }
        if end_abstract {
            self.events.push(Event::EndAbstract);
        }
    }
}

struct Walk<'a> {
    project: &'a Project,
    sources: Sources<'a>,
    previous: Cache,
    parsed: Cache,
    active: HashSet<String>,
    stack: Vec<(usize, usize)>,
    in_abstract: bool,
    visits: usize,
    bytes: usize,
    report: Report,
}

impl Walk<'_> {
    fn warn(&mut self, file: &str) {
        let items = &mut self.report.incomplete;
        if items.len() < 10 && !items.iter().any(|v| v == file) {
            let mut label: String = file.chars().take(96).collect();
            if label.len() < file.len() {
                label.push('…');
            }
            items.push(label);
        }
    }
    fn read(&mut self, path: &str, role: Role) -> Option<Arc<Parsed>> {
        let key = (path.to_string(), role);
        if let Some((_, parsed)) = self.parsed.0.get(&key) {
            return Some(parsed.clone());
        }
        let file = self.sources.files.get(Path::new(path))?;
        let contents;
        let source = if let Some(open) = self.project.buffers.get(path) {
            open
        } else {
            if file.size > 4 * 1024 * 1024 {
                return None;
            }
            contents = project::read(&self.project.root, path).ok()?;
            &contents
        };
        self.bytes += source.len();
        if self.bytes > 32 * 1024 * 1024 || source.len() > 4 * 1024 * 1024 {
            return None;
        }
        let digest: [u8; 32] = Sha256::digest(source.as_bytes()).into();
        let parsed = match self.previous.0.remove(&key) {
            Some((old, cached)) if old == digest => cached,
            _ => Arc::new(Parsed::parse(source, role)),
        };
        self.parsed.0.insert(key, (digest, parsed.clone()));
        Some(parsed)
    }
    fn visit(&mut self, path: &str, role: Role) {
        if self.visits >= 1024 || self.active.len() >= 64 || self.active.contains(path) {
            self.warn(path);
            return;
        }
        self.visits += 1;
        let Some(parsed) = self.read(path, role) else {
            self.warn(path);
            return;
        };
        if parsed.partial {
            self.warn(path);
        }
        self.active.insert(path.to_owned());
        for event in &parsed.events {
            if self.report.sections.len() >= 10000 {
                self.warn(path);
                break;
            }
            match event {
                Event::Include(name, role) => {
                    let dir = Path::new(path).parent().unwrap_or(Path::new(""));
                    if let Some(target) = self.sources.resolve(dir, name, &["tex", "ltx"]) {
                        self.visit(target, *role);
                    } else {
                        self.warn(name);
                    }
                }
                Event::Abstract(line) => {
                    self.in_abstract = true;
                    self.report.abstract_section.get_or_insert_with(|| Section {
                        line: *line,
                        path: path.to_owned(),
                        ..Default::default()
                    });
                }
                Event::EndAbstract => self.in_abstract = false,
                Event::Section(level, title, line) if !self.in_abstract => {
                    while self.stack.last().is_some_and(|(l, _)| l >= level) {
                        self.stack.pop();
                    }
                    self.stack.push((*level, self.report.sections.len()));
                    self.report.sections.push(Section {
                        title: title.clone(),
                        path: path.to_owned(),
                        line: *line,
                        depth: self.stack.len() - 1,
                        ..Default::default()
                    });
                }
                Event::Section(..) => {}
                Event::Counts(c) => {
                    let r = &mut self.report;
                    r.words.add(c.words);
                    r.figures += c.figures;
                    r.tables += c.tables;
                    r.inline += c.inline;
                    r.displayed += c.displayed;
                    if self.in_abstract
                        && let Some(section) = &mut r.abstract_section
                    {
                        section.words.add(c.words);
                    } else {
                        for &(_, index) in &self.stack {
                            r.sections[index].words.add(c.words);
                        }
                    }
                }
            }
        }
        self.active.remove(path);
    }
}

pub fn analyze(project: &Project, cache: &mut Cache) -> Option<Report> {
    let previous = std::mem::take(cache);
    let main = project.main_file()?;
    let mut walk = Walk {
        project,
        sources: Sources {
            files: project
                .files
                .iter()
                .filter(|f| f.kind == Kind::Tex)
                .map(|e| (Path::new(&e.rel), e))
                .collect(),
            main_dir: Path::new(&main).parent().unwrap_or(Path::new("")),
        },
        previous,
        parsed: Cache::default(),
        active: HashSet::new(),
        stack: Vec::new(),
        in_abstract: false,
        visits: 0,
        bytes: 0,
        report: Report::default(),
    };
    walk.visit(&main, Role::Body);
    walk.report.files = walk
        .parsed
        .0
        .keys()
        .map(|(path, _)| path)
        .collect::<HashSet<_>>()
        .len();
    walk.report.main = main.clone();
    *cache = walk.parsed;
    Some(walk.report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_normalization::UnicodeNormalization;

    fn count(project: &Project) -> Option<Report> {
        analyze(project, &mut Cache::default())
    }

    fn fixture(files: &[(&str, &str)]) -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for &(name, text) in files {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let project = Project {
            files: project::scan(&root).unwrap(),
            root,
            active: "main.tex".into(),
            selected: None,
            buffers: Default::default(),
        };
        (dir, project)
    }

    #[test]
    fn counts_prose_without_markup_and_keeps_categories_separate() {
        let text = r"\documentclass{article}
\newcommand{\hidden}{ignored words}
\begin{document}
\begin{abstract}This is short.\end{abstract}
\section[short]{First heading}
Body with \textbf{bold \emph{nested}} text. % silent
\label{sec:one}\cite{private}\ref{sec:one}
\footnote{two notes} $x+y$ \(a\) \[b\]
\begin{figure}\includegraphics{a.png}\caption[short]{The \emph{red} fox.}\end{figure}
\begin{table}\begin{tabular}{ll}A&B\\ \end{tabular}\end{table}
\begin{equation} a=b \end{equation}
\begin{verbatim}ignored words here\end{verbatim}
\verb|ignored| \bibliography{refs}
\begin{thebibliography}{9}\bibitem{one} Ignored text.\end{thebibliography}
\end{document}
Extra text";
        let (_dir, project) = fixture(&[("main.tex", text)]);
        let report = count(&project).unwrap();
        assert_eq!(
            report.words,
            Words {
                body: 8,
                headings: 2,
                captions: 3,
                notes: 2
            },
            "{report:?}"
        );
        assert_eq!(report.words.total(Options::default()), 8);
        assert_eq!(
            report.words.total(Options {
                headings: true,
                captions: true,
                notes: true,
                ..Default::default()
            }),
            15
        );
        assert_eq!(report.abstract_section.unwrap().words.body, 3);
        assert_eq!(report.sections[0].line, 5);
        assert_eq!(report.sections[0].words.body, 5);
        assert_eq!(
            (
                report.figures,
                report.tables,
                report.inline,
                report.displayed
            ),
            (1, 1, 2, 2)
        );
    }

    #[test]
    fn nested_includes_repeat_in_order_and_exclude_unlinked_drafts() {
        let (_dir, mut project) = fixture(&[
            (
                "main.tex",
                r"\documentclass{book}\begin{document}\chapter{Intro} One \include{chapters/first}\input{end}\chapter{Two} Again \input{end}\end{document}",
            ),
            (
                "chapters/first.tex",
                r"Two \section{Next} Three \import{chapters/}{part.tex}",
            ),
            ("chapters/part.tex", "saved"),
            ("end.tex", "End"),
            (
                "old.tex",
                r"\documentclass{article}\begin{document}Other version\end{document}",
            ),
            ("other.bib", "unrelated entry"),
        ]);
        let path = Path::new("chapters").join("part.tex");
        project.buffers.insert(
            path.to_string_lossy().into_owned(),
            r"\subsection{Detail} Tiếng Việt có dấu".nfd().collect(),
        );
        let report = count(&project).unwrap();
        assert!(report.incomplete.is_empty(), "{report:#?}");
        assert_eq!(report.files, 4);
        assert_eq!(report.words.body, 10);
        assert_eq!(
            report
                .sections
                .iter()
                .map(|s| (s.depth, s.words.body))
                .collect::<Vec<_>>(),
            [(0, 8), (1, 6), (2, 5), (0, 2)]
        );
        project.active = "old.tex".into();
        assert_eq!(count(&project).unwrap().words.body, 2);
        project.buffers.insert(
            "old.tex".into(),
            "% !TeX root = main.tex\nLocal draft".into(),
        );
        assert_eq!(count(&project).unwrap().main, "main.tex");
    }

    #[test]
    fn word_count_follows_the_selected_main_document() {
        let (_dir, mut project) = fixture(&[
            (
                "main.tex",
                r"\documentclass{article}\begin{document}Main manuscript\end{document}",
            ),
            (
                "draft.tex",
                r"\documentclass{article}\begin{document}A separate draft\end{document}",
            ),
        ]);
        let mut cache = Cache::default();
        project.active = "draft.tex".into();
        assert_eq!(analyze(&project, &mut cache).unwrap().words.body, 3);
        project.selected = Some("main.tex".into());
        let report = analyze(&project, &mut cache).unwrap();
        assert_eq!(report.main, "main.tex");
        assert_eq!(report.words.body, 2);
        project.selected = Some("missing.tex".into());
        assert!(analyze(&project, &mut cache).is_none());
        project.selected = None;
        assert_eq!(analyze(&project, &mut cache).unwrap().main, "draft.tex");
    }

    #[test]
    fn cycles_and_missing_files_are_partial() {
        let (_dir, project) = fixture(&[
            (
                "main.tex",
                r"\documentclass{article}\begin{document}Start \input{child}\input{absent}\end{document}",
            ),
            ("child.tex", r"\input{main} End"),
        ]);
        let report = count(&project).unwrap();
        assert_eq!(report.words.body, 2);
        assert_eq!(report.incomplete, ["main.tex", "absent"]);
    }
    #[test]
    fn inputs_keep_their_surrounding_role_and_refresh_by_content() {
        let (_dir, mut p) = fixture(&[
            (
                "main.tex",
                r"\documentclass{article}
\begin{document}
\begin{figure}\input{chart}\end{figure}
\footnote{\input{note}} \input{note}
\end{document}",
            ),
            ("chart.tex", r"\includegraphics{map} \caption{Street trees}"),
            ("note.tex", "Old note"),
        ]);
        let mut cache = Cache::default();
        let r = analyze(&p, &mut cache).unwrap();
        assert_eq!(r.files, 3);
        assert_eq!(r.figures, 1);
        assert_eq!((r.words.body, r.words.captions, r.words.notes), (2, 2, 2));
        let key = ("chart.tex".to_owned(), Role::Skip);
        let previous = cache.0[&key].1.clone();
        p.buffers
            .insert("note.tex".into(), "New longer note".into());
        let r = analyze(&p, &mut cache).unwrap();
        assert!(Arc::ptr_eq(&cache.0[&key].1, &previous));
        assert_eq!((r.words.body, r.words.notes), (3, 3));
        p.buffers.clear();
        std::fs::write(p.root.join("chart.tex"), r"\caption{Map}").unwrap();
        let r = analyze(&p, &mut cache).unwrap();
        assert_eq!((r.words.body, r.words.captions, r.words.notes), (2, 1, 2));
    }

    #[test]
    fn standard_paper_counts_abstract_not_metadata() {
        let (_dir, project) = fixture(&[(
            "main.tex",
            include_str!("../../tests/fixtures/paper-standard/main.tex"),
        )]);
        let report = count(&project).unwrap();
        assert_eq!(report.words.body, 3);
        assert_eq!(report.sections.len(), 5);
        assert!(report.incomplete.is_empty());
    }
}
