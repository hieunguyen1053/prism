//! Estimated words in the document that would be built. No TeX expansion.
use super::{OutlineKind, code_only, heading, span, trim_braces};
use crate::{
    project::{Kind, Sources},
    references::Project,
};
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::LazyLock,
};
use tree_sitter::{Node, Parser};

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Totals {
    pub body: usize,
    pub abstract_words: usize,
    pub headings: usize,
    pub captions: usize,
    pub references: usize,
}
impl Totals {
    fn add(&mut self, role: Role, n: usize) {
        match role {
            Role::Body => self.body += n,
            Role::Abstract => self.abstract_words += n,
            Role::Heading => self.headings += n,
            Role::Caption => self.captions += n,
            Role::Reference => self.references += n,
        }
    }
}
#[derive(Debug)]
pub struct Section {
    pub title: String,
    pub level: usize,
    pub path: String,
    pub line: usize,
    pub body: usize,
}
#[derive(Debug, Default)]
pub struct Report {
    pub main: String,
    pub counts: Totals,
    pub files: BTreeMap<String, Totals>,
    pub sections: Vec<Section>,
    pub figures: usize,
    pub inline: usize,
    pub displayed: usize,
    pub citations: usize,
    pub notes: BTreeSet<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Body,
    Abstract,
    Heading,
    Caption,
    Reference,
}

fn words(text: &str) -> usize {
    static WORD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[\p{L}\p{N}][\p{L}\p{M}\p{N}]*(?:['’][\p{L}\p{N}][\p{L}\p{N}\p{M}]*)*")
            .unwrap()
    });
    WORD.find_iter(text).count()
}
fn environment<'a>(node: Node<'_>, text: &'a str) -> &'a str {
    node.child_by_field_name("begin")
        .and_then(|begin| begin.child_by_field_name("name"))
        .map(|name| trim_braces(span(text, name.byte_range())).trim_end_matches('*'))
        .unwrap_or("")
}

struct Counter<'a> {
    report: Report,
    project: &'a Project,
    sources: Sources<'a>,
    active: Vec<usize>,
    ancestors: BTreeSet<String>,
    visits: usize,
    bytes: usize,
    include_only: Option<BTreeSet<String>>,
    parser: Parser,
}

impl Counter<'_> {
    fn note(&mut self, msg: String) {
        if self.report.notes.len() < 100 {
            self.report.notes.insert(msg);
        }
    }

    fn file(&mut self, path: &str, role: Role, depth: usize) {
        if self.ancestors.contains(path) {
            self.note(format!("Cyclic input at {path} was skipped."));
            return;
        }
        if self.visits >= 1024
            || self.ancestors.len() >= 32
            || self.bytes >= 32 * 1024 * 1024
            || depth > 100
        {
            self.note("Reached the document size or nesting limit.".into());
            return;
        }
        self.visits += 1;
        let text = if let Some(text) = self.project.buffers.get(path) {
            (text.len() <= 4 * 1024 * 1024).then(|| text.clone())
        } else {
            self.sources
                .files
                .get(Path::new(path))
                .filter(|e| e.size <= 4 * 1024 * 1024)
                .and_then(|_| crate::project::read(&self.project.root, path).ok())
        };
        let Some(text) = text else {
            self.note(format!(
                "Could not read {path} within the 4 MiB file limit."
            ));
            return;
        };
        self.bytes += text.len();
        let code = code_only(&text);
        let Some(tree) = self.parser.parse(&code, None) else {
            self.note(format!("Could not parse {path}."));
            return;
        };
        let root = tree.root_node();
        if root.has_error() {
            self.note(format!(
                "Incomplete LaTeX in {path}. Some words may be missing."
            ));
        }
        self.ancestors.insert(path.to_owned());
        self.report.files.entry(path.into()).or_default();
        let mut cursor = root.walk();
        let doc = root
            .named_children(&mut cursor)
            .find(|n| n.kind() == "generic_environment" && environment(*n, &code) == "document");
        if let Some(doc) = doc {
            if path == self.report.main
                && let Some(arg) = crate::references::args(&code[..doc.start_byte()])
                    .filter(|a| a.name == "includeonly")
                    .last()
            {
                if arg.value.contains(['\\', '#', '{', '}']) {
                    self.note("Dynamic include list. Counting every literal include.".into());
                } else {
                    self.include_only = Some(
                        arg.value
                            .split(',')
                            .map(|s| s.trim().trim_end_matches(".tex").to_owned())
                            .collect(),
                    );
                }
            }
            // Only a declared title contributes words from the preamble.
            for n in root
                .named_children(&mut cursor)
                .filter(|n| n.kind() == "title_declaration" && n.start_byte() < doc.start_byte())
            {
                self.node(n, &code, path, Role::Heading, depth);
            }
            self.node(doc, &code, path, role, depth);
        } else {
            self.node(root, &code, path, role, depth);
        }
        self.ancestors.remove(path);
    }

    fn node(&mut self, n: Node<'_>, text: &str, path: &str, mut role: Role, depth: usize) {
        if depth > 100 {
            self.note(format!("Skipped deeply nested text in {path}."));
            return;
        }
        let field = |key: &str| n.child_by_field_name(key);
        let line = n.start_position().row + 1;
        let mut skip = None;
        match n.kind() {
            "word" => {
                let count = words(span(text, n.byte_range()));
                self.report.counts.add(role, count);
                self.report.files.get_mut(path).unwrap().add(role, count);
                if role == Role::Body {
                    for &index in &self.active {
                        self.report.sections[index].body += count;
                    }
                }
                return;
            }
            "latex_include" | "import_include" => {
                if field("command").is_some_and(|c| {
                    matches!(span(text, c.byte_range()), r"\include" | r"\subfileinclude")
                }) && let Some(only) = &self.include_only
                    && let Some(h) = heading(n, text)
                    && !only.contains(h.title.trim_end_matches(".tex"))
                {
                    return;
                }
                let from = Path::new(path).parent().unwrap_or(Path::new(""));
                if let Some(h) = heading(n, text)
                    && let Some(rel) = self.sources.resolve(from, &h.title, &["tex", "ltx"])
                {
                    self.file(rel, role, depth + 1);
                } else {
                    let input = span(text, n.byte_range())
                        .chars()
                        .take(90)
                        .collect::<String>();
                    self.note(format!("{path}:{line} · Cannot resolve {input}"));
                }
                return;
            }
            "chapter" | "part" | "section" | "subsection" | "subsubsection" | "paragraph"
            | "subparagraph" => {
                if let Some(h) = heading(n, text)
                    && let OutlineKind::Section(level) = h.kind
                    && role == Role::Body
                {
                    if self.report.sections.len() < 10000 {
                        while self
                            .active
                            .last()
                            .is_some_and(|&i| self.report.sections[i].level >= level)
                        {
                            self.active.pop();
                        }
                        self.active.push(self.report.sections.len());
                        self.report.sections.push(Section {
                            path: path.into(),
                            title: h.title.chars().take(200).collect(),
                            level,
                            line,
                            body: 0,
                        });
                    } else {
                        self.active.clear();
                        self.note("Section breakdown limited to 10,000 headings.".into());
                    }
                }
                if let Some(title) = field("text") {
                    self.node(title, text, path, Role::Heading, depth + 1);
                    skip = Some(title.id());
                }
            }
            "caption" | "title_declaration" | "hyperlink" => {
                let (target, role) = match n.kind() {
                    "caption" => (field("long"), Role::Caption),
                    "title_declaration" => (field("text"), Role::Heading),
                    _ => (field("label"), role),
                };
                if let Some(target) = target {
                    self.node(target, text, path, role, depth + 1)
                }
                return;
            }
            "inline_formula" => {
                self.report.inline += 1;
                return;
            }
            "math_environment" | "displayed_equation" => {
                self.report.displayed += 1;
                return;
            }
            "citation" => {
                self.report.citations += 1;
                return;
            }
            "generic_environment" => {
                match environment(n, text) {
                    "abstract" => role = Role::Abstract,
                    "thebibliography" => {
                        role = Role::Reference;
                        // The first argument sets the label width.
                        skip = n
                            .named_child(1)
                            .filter(|c| c.kind() == "curly_group")
                            .map(|c| c.id());
                    }
                    "math" => {
                        self.report.inline += 1;
                        return;
                    }
                    "align" | "equation" | "gather" | "flalign" | "eqnarray" | "multline"
                    | "displaymath" | "alignat" => {
                        self.report.displayed += 1;
                        return;
                    }
                    "figure" | "wrapfigure" => self.report.figures += 1,
                    "tabular" | "tabularx" | "array" | "tikzpicture" | "picture" | "lstlisting"
                    | "minted" | "verbatim" | "comment" => return,
                    _ => {}
                }
            }
            "generic_command" => {
                let cmd = field("command")
                    .map(|c| {
                        span(text, c.byte_range())
                            .trim_start_matches('\\')
                            .trim_end_matches('*')
                    })
                    .unwrap_or("");
                match cmd {
                    "textbf" | "textit" | "textsf" | "textsc" | "texttt" | "textsl" | "textrm"
                    | "textnormal" | "textup" | "emph" | "underline" | "mbox" | "footnote"
                    | "enquote" | "em" | "sout" | "textsuperscript" | "textsubscript" => {}
                    "textcolor" | "colorbox" | "foreignlanguage" => {
                        skip = field("arg").map(|c| c.id());
                    }
                    "abstract" => role = Role::Abstract,
                    "subcaption" => role = Role::Caption,
                    "bibitem" | "index" | "date" | "thanks" | "graphicspath" | "vspace"
                    | "hspace" | "noindent" | "par" | "maketitle" | "centering"
                    | "printbibliography" => return,
                    "includeonly" | "input" | "include" | "subfile" => {
                        self.note(format!("{path}:{line} · Cannot expand \\{cmd} here."));
                        return;
                    }
                    _ => {
                        if field("arg").is_some() {
                            self.note(format!("Arguments of \\{cmd} are excluded."));
                        }
                        return;
                    }
                }
            }
            "source_file" | "text" | "curly_group" | "enum_item" | "text_mode" | "ERROR" => {}
            _ => return,
        }
        let mut cursor = n.walk();
        for child in n.named_children(&mut cursor) {
            if Some(child.id()) != skip {
                self.node(child, text, path, role, depth + 1)
            }
        }
    }
}

pub fn estimate(project: &Project) -> Report {
    let Some(main) = project.main_file() else {
        return Report::default();
    };
    let sources = Sources {
        files: project
            .files
            .iter()
            .filter(|e| e.kind == Kind::Tex)
            .map(|e| (Path::new(&e.rel), e))
            .collect(),
        main_dir: Path::new(&main).parent().unwrap_or(Path::new("")),
    };
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_latex::LANGUAGE.into())
        .expect("LaTeX grammar");
    let mut counter = Counter {
        report: Report {
            main: main.clone(),
            ..Report::default()
        },
        sources,
        project,
        parser,
        active: Vec::new(),
        ancestors: BTreeSet::new(),
        visits: 0,
        include_only: None,
        bytes: 0,
    };
    counter.file(&main, Role::Body, 0);
    counter.report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project;
    fn fixture(main: &str) -> anyhow::Result<(tempfile::TempDir, Project)> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        project::atomic_write(&root.join("main.tex"), main.as_bytes())?;
        project::atomic_write(
            &root.join("chapters/one.tex"),
            br"\chapter{Method}\section{Part A}Three short words.",
        )?;
        project::atomic_write(&root.join("draft.tex"), b"Unrelated words")?;
        project::atomic_write(
            &root.join("all.bib"),
            b"@book{unused,title={Never include}}",
        )?;
        Ok((
            dir,
            Project {
                files: project::scan(&root)?,
                root,
                active: "main.tex".into(),
                buffers: Default::default(),
            },
        ))
    }

    #[test]
    fn counts_prose_in_place_and_tracks_coverage() -> anyhow::Result<()> {
        let (_dir, mut p) = fixture(
            r"\documentclass{book}
\title{My book}\author{Another person}
\begin{document}
\begin{abstract}Tóm tắt ngắn.\end{abstract}
Mở đầu. % hidden prose
\input{chapters/one}
After \emph{this \textbf{chapter}}. \cite{unrelated} \ref{label}
\begin{figure}\includegraphics{photo}\caption[brief]{Hình \textit{đẹp}}\end{figure}
$many\ words$ \[a + b\] \begin{equation}even more\end{equation}
\verb|not words| \bibliography{all}
\include{missing}
\end{document}",
        )?;
        let r = estimate(&p);
        assert_eq!(
            r.counts,
            Totals {
                body: 8,
                abstract_words: 3,
                headings: 5,
                captions: 2,
                references: 0
            },
            "{r:#?}"
        );
        assert_eq!(
            (r.figures, r.inline, r.displayed, r.citations),
            (1, 1, 2, 1)
        );
        assert_eq!(r.files.len(), 2);
        assert_eq!(
            r.sections.iter().map(|s| s.body).collect::<Vec<_>>(),
            [6, 6]
        );
        assert!(r.notes.iter().any(|s| s.contains("missing")));
        p.buffers.insert(
            "chapters/one.tex".into(),
            r"\chapter{Đổi}Một hai ba bốn.\input{../main}".into(),
        );
        let r = estimate(&p);
        assert_eq!(r.counts.body, 9, "{r:#?}");
        assert_eq!(r.sections[0].title, "Đổi");
        assert_eq!(r.files["chapters/one.tex"].body, 4);
        assert!(r.notes.iter().any(|s| s.contains("Cyclic")));
        Ok(())
    }

    #[test]
    fn includeonly_skips_excluded_chapters_and_repeated_input_counts_each_time()
    -> anyhow::Result<()> {
        let (_dir, p) = fixture(
            r"\documentclass{book}
\includeonly{chapters/one}
\begin{document}
\include{draft}
\include{chapters/one}
\input{chapters/one}
\end{document}",
        )?;
        let r = estimate(&p);
        assert_eq!(r.counts.body, 6, "{r:#?}");
        assert!(!r.files.contains_key("draft.tex"));
        assert_eq!(r.files["chapters/one.tex"].body, 6);
        Ok(())
    }

    #[test]
    fn skips_metadata_math_and_literals_but_keeps_manual_bibliography() -> anyhow::Result<()> {
        let (_dir, p) = fixture(
            r"\documentclass{article}\date{yesterday}\begin{document}
\section{Only this}Hello \href{https://example.org}{two words}.
\begin{verbatim}
not prose
\end{verbatim}
\begin{thebibliography}{99}
\bibitem{one} Two \emph{reference words}.
\end{thebibliography}\end{document}",
        )?;
        let r = estimate(&p);
        assert_eq!(
            r.counts,
            Totals {
                body: 3,
                abstract_words: 0,
                headings: 2,
                captions: 0,
                references: 3
            },
            "{r:#?}"
        );
        assert!(r.notes.is_empty(), "{r:#?}");
        assert_eq!(words("Tiếng Việt l’été x2"), 4);
        Ok(())
    }
}
