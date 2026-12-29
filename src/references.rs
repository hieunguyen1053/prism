//! Resolve static TeX references without executing document commands.
pub mod check;
pub mod definition;
pub mod health;
pub mod lookup;
pub mod rename;
use crate::{
    bibliography::Files,
    latex,
    project::{self, Entry, Kind, Sources},
};
use regex::Regex;
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::LazyLock,
};

pub struct Project {
    pub root: PathBuf,
    pub files: Vec<Entry>,
    pub active: String,
    pub selected: Option<String>,
    pub buffers: Files,
}

#[derive(Default)]
pub struct Graph {
    pub texts: Files,
    pub labels: Vec<Label>,
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub struct Label {
    pub key: String,
    pub path: String,
    pub range: Range<usize>,
    pub line: usize,
    pub kind: String,
    pub context: String,
}

impl Label {
    pub fn detail(&self) -> String {
        let mut detail = format!("{} · {}:{}", self.kind, self.path, self.line);
        if !self.context.is_empty() {
            detail.push_str(" · ");
            detail.push_str(&self.context)
        }
        detail
    }
}

pub struct Arg<'a> {
    pub name: &'a str,
    pub value: &'a str,
    pub range: Range<usize>,
}

fn group(s: &str, open: char, close: char) -> Option<&str> {
    let mut depth = 0usize;
    let mut escape = false;
    for (i, c) in s.strip_prefix(open)?.char_indices().take(16384) {
        if escape {
            escape = false
        } else if c == '\\' {
            escape = true
        } else if c == close && depth == 0 {
            return Some(&s[1..i + 1]);
        } else if c == '{' {
            depth += 1
        } else if c == '}' {
            depth = depth.checked_sub(1)?
        }
    }
    None
}

// Consume escaped backslashes in pairs and balance nested braces in captions.
// Byte offsets refer to the original text, including when comments are masked.
pub fn args(code: &str) -> impl Iterator<Item = Arg<'_>> {
    static CMD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([A-Za-z@]+|.)").unwrap());
    CMD.captures_iter(code).filter_map(move |cap| {
        let name = cap.get(1)?;
        if !name.as_str().as_bytes()[0].is_ascii_alphabetic() {
            return None;
        }
        let tail = &code[name.end()..];
        let mut tail = tail.strip_prefix('*').unwrap_or(tail).trim_start();
        while tail.starts_with('[') {
            let opt = group(tail, '[', ']')?;
            tail = tail[opt.len() + 2..].trim_start();
        }
        let value = group(tail, '{', '}')?;
        let start = code.len() - tail.len() + 1 + value.len() - value.trim_start().len();
        let value = value.trim();
        Some(Arg {
            name: name.as_str(),
            value,
            range: start..start + value.len(),
        })
    })
}

pub fn input(name: &str) -> bool {
    matches!(name, "input" | "include" | "subfile")
}

fn brief(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(100)
        .collect()
}

#[derive(Default)]
struct Environment {
    name: String,
    caption: String,
    labels: Vec<usize>,
}

fn labels(path: &str, code: &str, out: &mut Vec<Label>) {
    let mut stack = Vec::<Environment>::new();
    let (mut heading, mut section) = (String::new(), "Label");
    let (mut line, mut prev) = (1, 0);
    for arg in args(code) {
        match arg.name {
            "chapter" | "part" | "section" | "subsection" | "subsubsection" | "paragraph" => {
                section = match arg.name {
                    "chapter" => "Chapter",
                    "part" => "Part",
                    "paragraph" => "Paragraph",
                    _ => "Section",
                };
                heading = brief(arg.value);
            }
            "begin" => stack.push(Environment {
                name: arg.value.trim_end_matches('*').to_owned(),
                ..Default::default()
            }),
            "end" => {
                if let Some(i) = stack
                    .iter()
                    .rposition(|e| e.name == arg.value.trim_end_matches('*'))
                {
                    stack.truncate(i)
                }
            }
            "caption" | "subcaption" => {
                if let Some(env) = stack.iter_mut().rev().find(|e| {
                    matches!(
                        e.name.as_str(),
                        "figure" | "table" | "subfigure" | "longtable"
                    )
                }) {
                    env.caption = brief(arg.value);
                    for &i in &env.labels {
                        out[i].context = env.caption.clone()
                    }
                }
            }
            "label"
                if !arg.value.is_empty()
                    && !arg.value.contains(['\\', '{', '}', '#', ',', '\n']) =>
            {
                let mut kind = section;
                let mut context = heading.clone();
                for env in stack.iter_mut().rev() {
                    kind = match env.name.as_str() {
                        "figure" | "subfigure" => "Figure",
                        "table" | "longtable" => "Table",
                        "equation" | "align" | "gather" | "alignat" | "multline" | "flalign" => {
                            "Equation"
                        }
                        "theorem" => "Theorem",
                        "lemma" => "Lemma",
                        "definition" => "Definition",
                        _ => continue,
                    };
                    env.labels.push(out.len());
                    if !env.caption.is_empty() {
                        context = env.caption.clone()
                    }
                    break;
                }
                line += code[prev..arg.range.start]
                    .bytes()
                    .filter(|b| *b == b'\n')
                    .count();
                prev = arg.range.start;
                out.push(Label {
                    key: arg.value.to_string(),
                    path: path.into(),
                    line,
                    range: arg.range,
                    kind: kind.into(),
                    context,
                });
            }
            _ => {}
        }
    }
}

impl Project {
    pub fn main_file(&self) -> Option<String> {
        project::tex_root_with(
            &self.root,
            &self.files,
            &self.active,
            self.selected.as_deref(),
            |e| {
                self.buffers.get(&e.rel).cloned().or_else(|| {
                    crate::reader::text_prefix(
                        &project::project_path(&self.root, &e.rel).ok()?,
                        65536,
                    )
                    .ok()
                })
            },
        )
    }
    pub fn graph(&self) -> Graph {
        let mut graph = Graph::default();
        let Some(main) = self.main_file() else {
            return graph;
        };
        let sources = Sources {
            files: self
                .files
                .iter()
                .filter(|e| e.kind == Kind::Tex)
                .map(|e| (Path::new(&e.rel), e))
                .collect(),
            main_dir: Path::new(&main).parent().unwrap_or(Path::new("")),
        };
        let mut todo = vec![main.as_str()];
        let mut bytes = 0;
        while let Some(path) = todo.pop() {
            if graph.texts.contains_key(path) {
                continue;
            }
            if graph.texts.len() >= 1024 || bytes >= 32 * 1024 * 1024 {
                graph
                    .warnings
                    .push("Document too large for a complete reference index.".into());
                break;
            }
            let text = if let Some(open) = self.buffers.get(path) {
                open.clone()
            } else {
                if sources
                    .files
                    .get(Path::new(path))
                    .is_none_or(|e| e.size > 4 * 1024 * 1024)
                {
                    graph.warnings.push(format!("Skipped {path}"));
                    continue;
                }
                let Ok(text) = project::read(&self.root, path) else {
                    graph.warnings.push(format!("Cannot read {path}"));
                    continue;
                };
                text.replace("\r\n", "\n")
            };
            bytes += text.len();
            let code = latex::code_only(&text);
            labels(path, &code, &mut graph.labels);
            let from = Path::new(path).parent().unwrap_or(Path::new(""));
            for arg in args(&code).filter(|arg| input(arg.name)) {
                if let Some(rel) = sources.resolve(from, arg.value, &["tex", "ltx"]) {
                    todo.push(rel)
                } else {
                    graph
                        .warnings
                        .push(format!("{path} · unresolved input {}", brief(arg.value)))
                }
            }
            graph.texts.insert(path.into(), text);
        }
        graph.labels.sort_by(|a, b| {
            (&a.key, &a.path, a.range.start).cmp(&(&b.key, &b.path, b.range.start))
        });
        graph
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn root_relative_inputs_unsaved_figures_and_duplicate_targets() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        project::atomic_write(
            &root.join("main.tex"),
            br"\documentclass{article}\input{parts/one}\include{missing}\input{../../escape}",
        )?;
        project::atomic_write(&root.join("parts/one.tex"), br"\label{disk}")?;
        project::atomic_write(
            &root.join("parts/two.tex"),
            br"\input{one}\section{Theory}\begin{align*}\label{same}\end{align*}",
        )?;
        project::atomic_write(&root.join("other.tex"), br"\label{unrelated}")?;
        let source = r"% !TeX root = ../main.tex
\begin{figure}
    \label{same}
    \caption[short]{Đồ thị {A}}
\end{figure}
% \label{hidden}
\verb|\label{bad}|
\\label{escaped}
\input{two}";
        let mut p = Project {
            files: project::scan(&root)?,
            root,
            selected: None,
            active: "parts/one.tex".into(),
            buffers: Files::from([("parts/one.tex".into(), source.into())]),
        };
        let graph = p.graph();
        assert_eq!(graph.texts.len(), 3);
        assert_eq!(graph.warnings.len(), 2);
        assert_eq!(graph.labels.len(), 2);
        let a = &graph.labels[0];
        assert_eq!(a.key, "same");
        assert_eq!(&source[a.range.clone()], "same");
        assert_eq!(a.detail(), "Figure · parts/one.tex:3 · Đồ thị {A}");
        assert_eq!(
            graph.labels[1].detail(),
            "Equation · parts/two.tex:1 · Theory"
        );
        p.buffers.clear();
        assert_eq!(p.graph().labels[0].key, "disk");
        Ok(())
    }
}
