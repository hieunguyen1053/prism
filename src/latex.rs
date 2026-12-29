pub mod errors;
mod folds;
mod problem;
pub use problem::ProblemText;
pub mod words;
use crate::project::Kind;
use gpui::{FontStyle, FontWeight, HighlightStyle, UnderlineStyle, px, rgb};
use gpui_component::input::TextDecoration;
use regex::Regex;
use std::{ops::Range, sync::LazyLock};
use tree_sitter::{InputEdit, Parser, Point, Tree};

mod protected;
pub(crate) use protected::preserves_markup;
pub mod plain;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutlineObject {
    Figure,
    Table,
    Equation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlineKind {
    Section(usize),
    Object(OutlineObject),
    Include,
}
#[derive(Debug, Clone)]
pub struct Heading {
    pub title: String,
    pub line_title: bool,
    pub line: usize,
    pub range: Range<usize>,
    pub kind: OutlineKind,
}
#[derive(Debug, Clone)]
pub struct Problem {
    pub range: Range<usize>,
    pub line: usize,
    pub message: ProblemText,
}

pub struct Syntax {
    parser: Parser,
    tree: Option<Tree>,
    pub text: String,
    pub outline: Vec<Heading>,
    pub math: Vec<Range<usize>>,
    pub problems: Vec<Problem>,
    kind: Kind,
}
fn position(s: &str, offset: usize) -> Point {
    let prefix = &s[..offset];
    Point::new(
        prefix.bytes().filter(|b| *b == b'\n').count(),
        prefix.rsplit('\n').next().unwrap_or("").len(),
    )
}

fn input_edit(old: &str, new: &str) -> InputEdit {
    let common = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let start = old.floor_char_boundary(common);
    let suffix = old[start..]
        .bytes()
        .rev()
        .zip(new[start..].bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let end = old.ceil_char_boundary(old.len() - suffix);
    let new_end = new.len() - (old.len() - end);
    InputEdit {
        start_byte: start,
        old_end_byte: end,
        new_end_byte: new_end,
        start_position: position(old, start),
        old_end_position: position(old, end),
        new_end_position: position(new, new_end),
    }
}
fn heading(n: tree_sitter::Node<'_>, text: &str) -> Option<Heading> {
    let field = |node: tree_sitter::Node<'_>, name: &str| {
        let group = node.child_by_field_name(name)?;
        Some(trim_braces(span(text, group.byte_range())))
    };
    let kind = n.kind();
    let mut line_title = false;
    let (kind, title) = match kind {
        "latex_include" => (OutlineKind::Include, field(n, "path")?.to_owned()),
        "import_include" => (
            OutlineKind::Include,
            format!("{}/{}", field(n, "directory")?, field(n, "file")?),
        ),
        "generic_environment" | "math_environment" | "displayed_equation" => {
            let name = n
                .child_by_field_name("begin")
                .and_then(|b| field(b, "name"))
                .unwrap_or("");
            let category = match name.trim_end_matches('*') {
                "figure" | "wrapfigure" => OutlineObject::Figure,
                "table" | "longtable" | "wraptable" => OutlineObject::Table,
                "equation" | "align" | "gather" | "multline" | "alignat" | "flalign" => {
                    OutlineObject::Equation
                }
                _ if kind == "displayed_equation" => OutlineObject::Equation,
                _ => return None,
            };
            let mut cursor = n.walk();
            let mut detail = None;
            for child in n.named_children(&mut cursor) {
                match child.kind() {
                    "caption" => {
                        detail = field(child, "short").or_else(|| field(child, "long"));
                        break;
                    }
                    "label_definition" => detail = field(child, "name"),
                    _ => {}
                }
            }
            let title = detail
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    line_title = true;
                    format!("Line {}", n.start_position().row + 1)
                });
            (OutlineKind::Object(category), title)
        }
        _ => {
            let level = [
                "part",
                "chapter",
                "section",
                "subsection",
                "subsubsection",
                "paragraph",
                "subparagraph",
            ]
            .iter()
            .position(|v| *v == kind)?;
            let title = field(n, "text").or_else(|| field(n, "toc"))?;
            (OutlineKind::Section(level), title.to_owned())
        }
    };
    Some(Heading {
        kind,
        line_title,
        title: title.replace('\n', " "),
        line: n.start_position().row + 1,
        range: n.byte_range(),
    })
}

fn trim_braces(s: &str) -> &str {
    s.strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(s)
        .trim()
}
fn span(text: &str, range: Range<usize>) -> &str {
    text.get(range).unwrap_or("")
}

/// Mask non-code without moving byte ranges or line breaks. Incomplete
/// verbatim environments are common while typing, before a matching end exists.
pub(crate) fn code_only(text: &str) -> String {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"\\begin\s*\{(verbatim\*?|Verbatim|lstlisting|minted|comment)\}|\\verb\*?([^a-zA-Z\s])|\\.|%[^\r\n]*"
    ).unwrap()
    });
    let mut bytes = text.as_bytes().to_vec();
    let mut at = 0;
    while let Some(found) = TOKEN.captures_at(text, at) {
        let token = found.get(0).unwrap();
        at = token.end();
        if let Some(env) = found.get(1) {
            let end = format!(r"\end{{{}}}", env.as_str());
            at = text[at..]
                .find(&end)
                .map_or(text.len(), |i| at + i + end.len());
        } else if let Some(delimiter) = found.get(2) {
            let line = text[at..].split('\n').next().unwrap();
            at += line
                .find(delimiter.as_str())
                .map_or(line.len(), |i| i + delimiter.as_str().len());
        } else if !token.as_str().starts_with('%') {
            continue;
        }
        for b in &mut bytes[token.start()..at] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
    }
    String::from_utf8(bytes).expect("only complete UTF-8 ranges masked")
}

static TEX_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\(?:[A-Za-z@]+\*?|.)|%[^\n]*|\${1,2}").unwrap());
static BIB_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?im)%[^\n]*|@[a-z]+|\b[a-z][a-z0-9_-]*\s*=|"[^"\n]*"|\b[0-9]+\b"#).unwrap()
});

fn style(color: u32) -> HighlightStyle {
    HighlightStyle {
        color: Some(rgb(color).into()),
        ..Default::default()
    }
}
impl Syntax {
    pub fn new(kind: Kind, text: String) -> Self {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_latex::LANGUAGE.into())
            .expect("LaTeX grammar");
        let mut result = Self {
            kind,
            parser,
            tree: None,
            text: String::new(),
            outline: Vec::new(),
            math: Vec::new(),
            problems: Vec::new(),
        };
        result.update(text);
        result
    }
    pub fn update(&mut self, text: String) {
        if text == self.text {
            return;
        }
        self.outline.clear();
        self.math.clear();
        self.problems.clear();
        if !matches!(self.kind, Kind::Tex | Kind::Style) || text.len() > 4 * 1024 * 1024 {
            self.tree = None;
            self.text = text;
            return;
        }
        if let Some(t) = &mut self.tree {
            t.edit(&input_edit(&self.text, &text));
        }
        self.tree = self.parser.parse(text.as_bytes(), self.tree.as_ref());
        self.text = text;
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        let mut cur = tree.walk();
        let mut envs: Vec<(String, Range<usize>, usize)> = Vec::new();
        loop {
            let n = cur.node();
            let kind = n.kind();
            let line = n.start_position().row + 1;
            if let Some(heading) = heading(n, &self.text) {
                self.outline.push(heading);
            }
            if matches!(
                kind,
                "inline_formula" | "displayed_equation" | "math_environment"
            ) {
                self.math.push(n.byte_range());
            } else if matches!(kind, "begin" | "end") {
                let value = span(&self.text, n.byte_range());
                if let Some((_, rest)) = value.split_once('{')
                    && let Some((env, _)) = rest.split_once('}')
                {
                    let env = env.trim();
                    if kind == "begin" {
                        envs.push((env.to_string(), n.byte_range(), line))
                    } else if let Some((expected, _, _)) = envs.pop()
                        && expected != env
                    {
                        self.problems.push(Problem {
                            range: n.byte_range(),
                            line,
                            message: ProblemText::ExpectedEnd {
                                expected: format!("\\end{{{expected}}}"),
                                found: format!("\\end{{{env}}}"),
                            },
                        });
                    }
                }
            } else if (n.is_missing() || n.is_error()) && self.problems.len() < 120 {
                let mut range = n.byte_range();
                if range.is_empty() {
                    range.start = self.text.floor_char_boundary(range.start.saturating_sub(1));
                }
                if !range.is_empty() && range.len() < 2048 {
                    self.problems.push(Problem {
                        range,
                        line,
                        message: if n.is_missing() {
                            ProblemText::Missing(kind.into())
                        } else {
                            ProblemText::Syntax
                        },
                    });
                }
            }
            if cur.goto_first_child() {
                continue;
            }
            while !cur.goto_next_sibling() {
                if !cur.goto_parent() {
                    if !self.problems.is_empty() {
                        let code = code_only(&self.text);
                        self.problems
                            .retain(|p| !span(&code, p.range.clone()).trim().is_empty());
                    }
                    for (env, range, line) in envs {
                        self.problems.push(Problem {
                            range,
                            line,
                            message: ProblemText::Missing(format!("\\end{{{env}}}")),
                        })
                    }
                    return;
                }
            }
        }
    }
    pub fn decorations(&self, dark: bool) -> Vec<TextDecoration> {
        let mut out = Vec::new();
        if self.text.len() > 4 * 1024 * 1024 {
            return out;
        }
        let c = |light, d| if dark { d } else { light };
        let comment = c(0xaa5500, 0x7d8799);
        let purple = c(0x770088, 0xc678dd);
        let variable = c(0x005566, 0xe5c07b);
        let heading = c(0x111111, 0xe06c75);
        if self.kind == Kind::Bib {
            for m in BIB_TOKEN.find_iter(&self.text) {
                let value = m.as_str();
                let color = if value.starts_with('%') {
                    comment
                } else if value.starts_with('@') {
                    purple
                } else if value.ends_with('=') {
                    variable
                } else {
                    c(0xaa1111, 0x98c379)
                };
                out.push(TextDecoration::new(m.range(), style(color)));
            }
        } else if matches!(self.kind, Kind::Tex | Kind::Style) {
            for m in TEX_TOKEN.find_iter(&self.text) {
                let value = m.as_str();
                let cmd = value.trim_start_matches('\\').trim_end_matches('*');
                let mut s = if value.starts_with('%') {
                    style(comment)
                } else if matches!(
                    cmd,
                    "title"
                        | "author"
                        | "date"
                        | "part"
                        | "chapter"
                        | "section"
                        | "subsection"
                        | "subsubsection"
                        | "paragraph"
                        | "subparagraph"
                        | "bibliography"
                        | "bibliographystyle"
                        | "caption"
                ) {
                    let mut header = style(heading);
                    header.font_weight = Some(FontWeight::BOLD);
                    if !dark {
                        header.underline = Some(UnderlineStyle {
                            thickness: px(1.),
                            color: None,
                            wavy: false,
                        });
                    }
                    header
                } else if matches!(
                    cmd,
                    "begin"
                        | "end"
                        | "documentclass"
                        | "usepackage"
                        | "today"
                        | "newcommand"
                        | "renewcommand"
                        | "def"
                        | "left"
                        | "right"
                        | "item"
                        | "input"
                        | "include"
                        | "includegraphics"
                        | "ref"
                        | "pageref"
                        | "cite"
                        | "citet"
                        | "citep"
                        | "label"
                        | "textbf"
                        | "textit"
                        | "emph"
                        | "footnote"
                        | "url"
                        | "href"
                        | "frac"
                        | "sum"
                        | "sqrt"
                        | "alpha"
                        | "beta"
                        | "gamma"
                        | "delta"
                        | "theta"
                        | "lambda"
                        | "sigma"
                        | "pi"
                        | "infty"
                        | "int"
                ) {
                    style(purple)
                } else if value.starts_with('$') || matches!(cmd, "(" | ")" | "[" | "]") {
                    style(c(0x116644, 0x56b6c2))
                } else {
                    continue;
                };
                if dark && value.starts_with('%') {
                    s.font_style = Some(FontStyle::Italic)
                }
                out.push(TextDecoration::new(m.range(), s));
                if matches!(
                    cmd,
                    "begin" | "end" | "ref" | "label" | "cite" | "citep" | "citet"
                ) && let Some(after) = self.text[m.end()..].strip_prefix('{')
                    && let Some((name, _)) = after.split_once('}')
                    && !name.contains(['{', '\n'])
                    && !name.is_empty()
                {
                    out.push(TextDecoration::new(
                        m.end() + 1..m.end() + 1 + name.len(),
                        style(variable),
                    ));
                }
            }
        }
        for problem in &self.problems {
            out.push(TextDecoration::new(
                problem.range.clone(),
                HighlightStyle {
                    underline: Some(UnderlineStyle {
                        thickness: px(1.),
                        color: Some(rgb(0xdc2626).into()),
                        wavy: true,
                    }),
                    ..Default::default()
                },
            ));
        }
        out
    }
}
pub fn line_range(text: &str, line: usize) -> Range<usize> {
    let from = if line <= 1 {
        0
    } else {
        text.match_indices('\n')
            .nth(line - 2)
            .map(|(at, _)| at + 1)
            .unwrap_or(text.len())
    };
    from..from + text[from..].find('\n').unwrap_or(text.len() - from)
}
pub fn line_col(text: &str, at: usize) -> (usize, usize) {
    let at = text.floor_char_boundary(at.min(text.len()));
    let (l, c) = (
        text[..at].lines().count(),
        text[..at].rsplit('\n').next().unwrap_or(""),
    );
    (
        if c.is_empty() { l + 1 } else { l },
        c.encode_utf16().count() + 1,
    )
}

pub fn toggle_comment(text: &str, range: Range<usize>) -> (Range<usize>, String) {
    let start = text[..range.start].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let end_pos = if !range.is_empty() && text[..range.end].ends_with('\n') {
        range.end - 1
    } else {
        range.end
    };
    let end = end_pos + text[end_pos..].find('\n').unwrap_or(text.len() - end_pos);
    let selected = &text[start..end];
    let undo = selected
        .split('\n')
        .filter(|l| !l.trim().is_empty())
        .all(|l| l.trim_start().starts_with('%'))
        && !selected.trim().is_empty();
    let value = selected
        .split('\n')
        .map(|l| {
            let rest = l.trim_start();
            let space = &l[..l.len() - rest.len()];
            if undo {
                if let Some(after) = rest.strip_prefix('%') {
                    format!("{space}{}", after.strip_prefix(' ').unwrap_or(after))
                } else {
                    l.into()
                }
            } else if rest.is_empty() && !selected.is_empty() {
                l.into()
            } else {
                format!("{space}% {rest}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    (start..end, value)
}

pub fn parse_math(value: &str) -> Option<(String, bool)> {
    let text = value.trim();
    for (left, right, display) in [
        ("$$", "$$", true),
        ("\\[", "\\]", true),
        ("\\(", "\\)", false),
        ("$", "$", false),
    ] {
        if let Some(inner) = text.strip_prefix(left).and_then(|s| s.strip_suffix(right)) {
            return (!inner.trim().is_empty()).then(|| (inner.trim().to_string(), display));
        }
    }
    if let Some((env, rest)) = text
        .strip_prefix("\\begin{")
        .and_then(|s| s.split_once('}'))
        && let Some(inner) = rest.strip_suffix(&format!("\\end{{{env}}}"))
        && !inner.trim().is_empty()
    {
        return Some((inner.trim().into(), true));
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incremental_environment_check_skips_non_code() {
        let good = "% \\begin{fake}\n\\verb|\\end{x}|\n\\begin{verbatim}\n\\ref{r}\\end{oops}\n\\end{verbatim}\n";
        let mut doc = Syntax::new(
            Kind::Tex,
            format!("{good}\\begin{{itemize}}\\item x\\end{{table}}"),
        );
        assert!(
            doc.problems
                .iter()
                .any(|p| &doc.text[p.range.clone()] == r"\end{table}" && p.line == 6),
            "{:?}",
            doc.problems
        );
        doc.update(format!("{good}\\begin{{itemize}}\\item x\\end{{itemize}}"));
        assert!(doc.problems.is_empty(), "{:?}", doc.problems);
    }

    #[test]
    fn incremental_headings_and_math() {
        let s = r"\section{Mở đầu} $x+y$ \subsection{A} \[P\] % \section{Ignored}";
        let mut doc = Syntax::new(Kind::Tex, s.to_string());
        assert_eq!(doc.outline.len(), 3);
        assert_eq!(
            doc.outline[2].kind,
            OutlineKind::Object(OutlineObject::Equation)
        );
        assert_eq!(doc.outline[2].title, "Line 1");
        assert_eq!(doc.outline[0].title, "Mở đầu");
        assert!(matches!(doc.outline[1].kind, OutlineKind::Section(3)));
        assert_eq!(doc.math.len(), 2);
        assert_eq!(
            parse_math(&s[doc.math[1].clone()]),
            Some(("P".into(), true))
        );
        doc.update(s.replace("Mở", "Mới"));
        assert_eq!(doc.outline[0].title, "Mới đầu");
        doc.update("😊\n\\section{Tóm tắt} \\begin{itemize} \\item x \\end{wrong}".into());
        assert_eq!(doc.outline[0].line, 2);
        assert!(!doc.problems.is_empty());
        assert_eq!(line_col(&doc.text, 4), (1, 3));
        assert_eq!(line_col(&doc.text, 5), (2, 1));
        for dec in doc.decorations(false) {
            assert!(doc.text.get(dec.range).is_some());
        }
    }
    #[test]
    fn standard_paper_syntax() {
        let text = include_str!("../tests/fixtures/paper-standard/main.tex");
        let syntax = Syntax::new(Kind::Tex, text.into());
        assert_eq!(syntax.problems.len(), 0, "{:?}", syntax.problems);
        assert_eq!(syntax.outline.len(), 5);
        assert!(syntax.decorations(true).len() >= 20);
    }
    #[test]
    fn comments_are_reversible() {
        let text = "  hello\n thế giới\nnext";
        let range = 0..text.find("next").unwrap();
        let (affected, value) = toggle_comment(text, range);
        assert_eq!(value, "  % hello\n % thế giới");
        assert_eq!(toggle_comment(&value, 0..value.len()).1, text[affected]);
    }
}
