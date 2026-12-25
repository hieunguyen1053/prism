use crate::{
    latex::{self, plain::unescape},
    table::{self, Table},
};
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Plain,
    Strong,
    Emphasis,
    Math,
    Source,
}

#[derive(Clone, Debug)]
pub struct Span {
    pub range: Range<usize>,
    pub text: String,
    pub style: Style,
}

pub struct Block {
    pub range: Range<usize>,
    pub body: Body,
}

pub enum Body {
    Text {
        level: usize,
        marker: String,
        spans: Vec<Span>,
    },
    Equation,
    Table(Table, Option<Span>),
    Figure(String, Option<Span>),
    Source,
}

impl Span {
    fn plain(text: &str, range: Range<usize>, style: Style) -> Self {
        match unescape(&text[range.clone()]) {
            Ok(content) => Self {
                range,
                text: content,
                style,
            },
            Err(_) => Self {
                range: range.clone(),
                text: text[range].into(),
                style: Style::Source,
            },
        }
    }
}

fn spans(text: &str, range: Range<usize>, math: &[Range<usize>]) -> Vec<Span> {
    static INLINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"\\(emph|textit|textbf)\{([^{}\n]+)\}|\\[A-Za-z]+\*?(?:\[[^\]\n]*\])?(?:\{[^{}\n]*\})+"
    ).unwrap()
    });
    let mut parts = Vec::new();
    let mut at = range.start;
    let mut push = |full: Range<usize>, part: Span| {
        if full.start < at {
            return;
        }
        if at < full.start {
            parts.push(Span::plain(text, at..full.start, Style::Plain));
        }
        at = full.end;
        parts.push(part);
    };
    let math: Vec<_> = math
        .iter()
        .filter(|m| range.start <= m.start && m.end <= range.end)
        .collect();
    let mut tokens = Vec::new();
    for m in &math {
        let src = &text[(*m).clone()];
        if let Some((expr, _)) = latex::parse_math(src) {
            tokens.push((
                (*m).clone(),
                Span {
                    range: (*m).clone(),
                    text: expr,
                    style: Style::Math,
                },
            ));
        }
    }
    for token in INLINE.captures_iter(&text[range.clone()]) {
        let absolute = |r: Range<usize>| range.start + r.start..range.start + r.end;
        let full = absolute(token.get(0).unwrap().range());
        if math
            .iter()
            .any(|m| m.start < full.end && full.start < m.end)
        {
            continue;
        }
        let part = if let Some(arg) = token.get(2) {
            Span::plain(
                text,
                absolute(arg.range()),
                if &token[1] == "textbf" {
                    Style::Strong
                } else {
                    Style::Emphasis
                },
            )
        } else {
            // Expose unknown commands verbatim, and never rewrite their arguments.
            Span {
                range: full.clone(),
                text: text[full.clone()].to_string(),
                style: Style::Source,
            }
        };
        tokens.push((full, part));
    }
    tokens.sort_by_key(|(range, _)| range.start);
    for (r, part) in tokens {
        push(r, part);
    }
    if at < range.end {
        parts.push(Span::plain(text, at..range.end, Style::Plain));
    }
    parts
}

fn text_block(
    text: &str,
    range: Range<usize>,
    level: usize,
    marker: String,
    math: &[Range<usize>],
) -> Body {
    let spans = spans(text, range, math);
    if spans
        .iter()
        .any(|s| s.style == Style::Source && s.text.contains('{') != s.text.contains('}'))
        || spans
            .iter()
            .all(|s| s.style == Style::Source || s.text.trim().is_empty())
    {
        Body::Source
    } else {
        Body::Text {
            level,
            marker,
            spans,
        }
    }
}

fn object(text: &str, range: Range<usize>, figure: bool) -> Option<Body> {
    static CAPTION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\caption\s*\{([^{}]+)\}").unwrap());
    static IMAGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\includegraphics\s*(?:\[[^]]*\]\s*)?\{([^{}\\]+)\}").unwrap()
    });
    let code = latex::code_only(&text[range.clone()]);
    let caption = CAPTION.captures(&code).and_then(|c| c.get(1)).map(|m| {
        Span::plain(
            text,
            range.start + m.start()..range.start + m.end(),
            Style::Plain,
        )
    });
    if figure {
        let rel = IMAGE.captures(&code)?.get(1)?.as_str().to_string();
        Some(Body::Figure(rel, caption))
    } else {
        let inner = table::tabular_at(&code, 0)?;
        let table = table::Existing::parse(&code[inner]).ok()?;
        Some(Body::Table(table.model, caption))
    }
}

pub fn parse(text: &str, math: &[Range<usize>]) -> Vec<Block> {
    static HEADING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"^\\(chapter|section|subsection|subsubsection|paragraph|title)\*?(?:\[[^]]*\])?\s*\{(.+)\}$"
    ).unwrap()
    });
    static ENV: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\\begin\s*\{([^}]+)\}").unwrap());
    let mut result = Vec::new();
    let mut lists = Vec::<Option<usize>>::new();
    let mut at = 0;
    let code = latex::code_only(text);
    if let Some(i) = code.find(r"\begin{document}") {
        at = i + r"\begin{document}".len();
        result.push(Block {
            range: 0..at,
            body: Body::Source,
        });
    }
    while at < text.len() {
        let line = text[at..].split('\n').next().unwrap();
        let start = at + line.len() - line.trim_start().len();
        let mut end = at + line.trim_end().len();
        at = (at + line.len() + 1).min(text.len());
        if start >= end {
            continue;
        }
        let t = &text[start..end];
        let code_line = &code[start..end];
        if matches!(code_line, r"\begin{itemize}" | r"\begin{enumerate}") {
            lists.push(code_line.contains("enumerate").then_some(0));
            continue;
        }
        if matches!(code_line, r"\end{itemize}" | r"\end{enumerate}") {
            lists.pop();
            continue;
        }
        let body = if let Some(formula) = math.iter().find(|r| r.start == start && r.end >= end) {
            end = formula.end;
            at = end;
            Body::Equation
        } else if let Some(env) = ENV.captures(t) {
            let name = &env[1];
            let closing = format!("\\end{{{name}}}");
            if let Some(pos) = text[start..].find(&closing) {
                end = start + pos + closing.len();
                at = end;
                match name {
                    "table" | "table*" | "tabular" => {
                        object(text, start..end, false).unwrap_or(Body::Source)
                    }
                    "figure" | "figure*" => object(text, start..end, true).unwrap_or(Body::Source),
                    _ => Body::Source,
                }
            } else {
                Body::Source
            }
        } else if let Some(c) = HEADING.captures(code_line) {
            let level = match &c[1] {
                "subsection" => 2,
                "subsubsection" | "paragraph" => 3,
                _ => 1,
            };
            let title = c.get(2).unwrap();
            text_block(
                text,
                start + title.start()..start + title.end(),
                level,
                String::new(),
                math,
            )
        } else if let Some(item) = t
            .strip_prefix(r"\item")
            .filter(|s| s.starts_with(char::is_whitespace))
        {
            let marker = if let Some(Some(count)) = lists.last_mut() {
                *count += 1;
                format!("{count}. ")
            } else {
                "•  ".into()
            };
            text_block(text, end - item.trim_start().len()..end, 0, marker, math)
        } else if code_line != t
            || code_line.trim().is_empty()
            || t.starts_with(r"\end{")
            || t.starts_with('%')
        {
            Body::Source
        } else {
            // Combine adjacent prose lines without ever consuming a command or comment line.
            if !t.starts_with('\\') {
                while at < text.len() {
                    let next = text[at..].split('\n').next().unwrap();
                    if code[at..at + next.len()] != *next
                        || next.trim().is_empty()
                        || next.trim_start().starts_with(['\\', '%', '$'])
                    {
                        break;
                    }
                    end = at + next.trim_end().len();
                    at = (at + next.len() + 1).min(text.len());
                }
            }
            text_block(text, start..end, 0, String::new(), math)
        };
        result.push(Block {
            range: start..end,
            body,
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Kind;

    #[test]
    fn editable_tokens_map_to_source_bytes() {
        let src = "\\section{Mở đầu}\nText \\emph{café} and $x$ with \\mycmd{key}.\n\n% secret\n\\begin{enumerate}\n\\item First\n\\item Second\n\\end{enumerate}\n";
        let syntax = latex::Syntax::new(Kind::Tex, src.into());
        let blocks = parse(src, &syntax.math);
        assert!(matches!(blocks[0].body, Body::Text { level: 1, .. }));
        let Body::Text { spans, .. } = &blocks[1].body else {
            panic!()
        };
        let emph = spans.iter().find(|s| s.style == Style::Emphasis).unwrap();
        assert_eq!(&src[emph.range.clone()], "café");
        assert!(
            spans
                .iter()
                .any(|s| s.style == Style::Math && s.text == "x")
        );
        assert!(
            spans
                .iter()
                .any(|s| s.style == Style::Source && s.text == r"\mycmd{key}")
        );
        assert!(matches!(blocks[2].body, Body::Source));
        assert!(matches!(&blocks[4].body,Body::Text{marker,..} if marker=="2. "));
    }

    #[test]
    fn objects_and_opaque_environments() {
        let doc = "\\begin{figure}\\includegraphics{img.png}\\caption{Photo}\\end{figure}\n\\begin{table}\\begin{tabular}{rl}1&2\\\\\\end{tabular}\\end{table}\n\\begin{verbatim}\n\\section{no}\n\\end{verbatim}";
        let blocks = parse(doc, &[]);
        assert!(
            matches!(&blocks[0].body,Body::Figure(name,Some(s)) if name=="img.png" && s.text=="Photo")
        );
        assert!(matches!(&blocks[1].body,Body::Table(table,_) if table.cells[0]==["1","2"]));
        assert!(matches!(blocks[2].body, Body::Source));
    }
}
