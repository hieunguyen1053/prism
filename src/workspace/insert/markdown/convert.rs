use crate::latex::plain::escape;
use ::markdown::{ParseOptions, mdast::Node, to_mdast};
use anyhow::{Result, bail, ensure};
use std::{fmt::Write as _, ops::Range};

fn parse(text: &str) -> Result<Node> {
    let mut options = ParseOptions::gfm();
    options.constructs.math_flow = true;
    options.constructs.math_text = true;
    options.constructs.frontmatter = true;
    to_mdast(text, &options).map_err(|e| anyhow::anyhow!("Could not parse Markdown. {e}"))
}

/// A fragment selected inside a code block must not be reinterpreted as prose.
fn literal(node: &Node, selection: &Range<usize>) -> Result<Option<bool>> {
    if let Some(pos) = node.position() {
        let range = pos.start.offset..pos.end.offset;
        if range.end <= selection.start || selection.end <= range.start {
            return Ok(None);
        }
        if matches!(
            node,
            Node::InlineCode(_) | Node::Code(_) | Node::InlineMath(_) | Node::Math(_)
        ) && !(selection.start <= range.start && range.end <= selection.end)
        {
            ensure!(
                range.start <= selection.start && selection.end <= range.end,
                "Select the complete code or math block, or just its contents."
            );
            return Ok(Some(matches!(node, Node::InlineMath(_) | Node::Math(_))));
        }
    }
    for child in node.children().into_iter().flatten() {
        if let Some(kind) = literal(child, selection)? {
            return Ok(Some(kind));
        }
    }
    Ok(None)
}

pub(super) fn selection(note: &str, range: Range<usize>) -> Result<String> {
    let source = note.get(range.clone()).unwrap_or_default();
    ensure!(
        !source.trim().is_empty(),
        "Select text in the Markdown note first."
    );
    ensure!(
        source.len() <= 512 * 1024,
        "Select up to 512 KiB at a time."
    );
    if let Some(is_math) = literal(&parse(note)?, &range)? {
        if is_math {
            return math(source, false);
        }
        if source.contains('\n') {
            return code_block(source).map(|s| format!("{s}\n"));
        }
        return Ok(format!("\\texttt{{{}}}", escape(source)));
    }
    let mut out = String::new();
    convert(&parse(source)?, &mut out)?;
    ensure!(
        !out.trim().is_empty(),
        "The selection has no convertible content."
    );
    let mut result = out.trim_end().to_owned();
    // TeX consumes the entire closing line of a verbatim environment.
    // Preserve a boundary before any text already at the insertion point.
    if result.ends_with(r"\end{verbatim}") {
        result.push('\n');
    }
    Ok(result)
}

fn code_block(code: &str) -> Result<String> {
    ensure!(
        !code.contains(r"\end{verbatim}") && !code.contains("^^"),
        "This code block needs manual LaTeX quoting."
    );
    Ok(format!("\\begin{{verbatim}}\n{code}\n\\end{{verbatim}}"))
}

// Math is the only input allowed to carry TeX syntax directly. Keep the
// supported vocabulary explicit and leave project-specific macros in the note.
fn math(src: &str, display: bool) -> Result<String> {
    const COMMANDS: &str = "frac sqrt sum int prod lim sin cos tan log ln exp min max infty cdot times pm mp approx neq ge geq le leq to rightarrow leftarrow in notin pi alpha beta gamma delta epsilon theta lambda mu sigma omega Delta Gamma Sigma Omega partial nabla left right mathrm mathbf mathit vec hat bar dot tilde overline underline ldots cdots";
    let mut chars = src.chars().peekable();
    let mut depth = 0;
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let mut name = String::new();
                while let Some(c) = chars.next_if(|c| c.is_ascii_alphabetic()) {
                    name.push(c);
                }
                if name.is_empty() {
                    ensure!(
                        chars.next().is_some_and(|c| "{} ,:;!%_".contains(c)),
                        "Unsupported math escape."
                    );
                } else {
                    ensure!(
                        COMMANDS.split_ascii_whitespace().any(|s| s == name),
                        "Unsupported math command \\{name}."
                    );
                }
            }
            '{' => depth += 1,
            '}' => {
                ensure!(depth > 0, "Unmatched math brace.");
                depth -= 1;
            }
            '$' | '%' | '#' | '&' | '~' => bail!("Unsupported math character {c}."),
            '^' if chars.peek() == Some(&'^') => bail!("Unsupported math escape."),
            _ => {}
        }
    }
    ensure!(depth == 0, "Unmatched math brace.");
    Ok(if display {
        format!("\\[{src}\\]")
    } else {
        format!("\\({src}\\)")
    })
}

fn children(node: &Node, out: &mut String) -> Result<()> {
    for child in node.children().into_iter().flatten() {
        convert(child, out)?;
    }
    Ok(())
}

fn convert(node: &Node, out: &mut String) -> Result<()> {
    match node {
        Node::Root(_) => children(node, out)?,
        Node::Text(t) => out.push_str(&escape(&t.value)),
        Node::Paragraph(_) => {
            children(node, out)?;
            out.push_str("\n\n");
        }
        Node::Heading(h) => {
            let name = match h.depth {
                1 => "section",
                2 => "subsection",
                3 => "subsubsection",
                4 => "paragraph",
                _ => "subparagraph",
            };
            write!(out, "\\{name}{{")?;
            children(node, out)?;
            out.push_str("}\n");
        }
        Node::Emphasis(_) | Node::Strong(_) => {
            out.push_str(if matches!(node, Node::Strong(_)) {
                r"\textbf{"
            } else {
                r"\emph{"
            });
            children(node, out)?;
            out.push('}');
        }
        Node::List(list) => {
            ensure!(
                list.start.is_none_or(|n| n == 1),
                "Convert ordered lists starting at 1."
            );
            let env = if list.ordered { "enumerate" } else { "itemize" };
            writeln!(out, "\\begin{{{env}}}")?;
            children(node, out)?;
            writeln!(out, "\\end{{{env}}}")?;
        }
        Node::ListItem(item) => {
            ensure!(
                item.checked.is_none(),
                "Task lists require manual conversion."
            );
            out.push_str("\\item{} ");
            children(node, out)?;
        }
        Node::Blockquote(_) => {
            out.push_str("\\begin{quote}\n");
            children(node, out)?;
            out.push_str("\\end{quote}\n");
        }
        Node::Break(_) => out.push_str("\\\\\n"),
        Node::Link(link) => {
            children(node, out)?;
            if !link.url.is_empty() {
                write!(out, " (\\texttt{{{}}})", escape(&link.url))?;
            }
        }
        Node::InlineCode(c) => write!(out, "\\texttt{{{}}}", escape(&c.value))?,
        Node::Code(c) => writeln!(out, "{}", code_block(&c.value)?)?,
        Node::InlineMath(m) => out.push_str(&math(&m.value, false)?),
        Node::Math(m) => writeln!(out, "{}", math(&m.value, true)?)?,
        Node::ThematicBreak(_) => out.push_str("\\par\\noindent\\rule{\\linewidth}{0.4pt}\\par\n"),
        _ => {
            let kind = match node {
                Node::Html(_) => "HTML",
                Node::Table(_) => "Markdown table",
                Node::Image(_) | Node::ImageReference(_) => "image",
                Node::Delete(_) => "strikethrough",
                Node::FootnoteDefinition(_) | Node::FootnoteReference(_) => "footnote",
                Node::Definition(_) | Node::LinkReference(_) => "reference link",
                _ => "Markdown extension",
            };
            let line = node.position().map_or(1, |p| p.start.line);
            bail!(
                "Unsupported {kind} on line {line} of the selection. Edit the selection to continue."
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn note_selection_compiles_offline() -> Result<()> {
        let note = "# Café\n\n**Price** & *tax* 50%. [Details](https://example.org/a_b?q=1&b=2)\n\n- first\n- $x^2$ or `x_1 & 100%`\n\n```rust\nlet a = \"& % _\";\n```\n";
        let body = selection(note, 0..note.len())?;
        assert!(body.contains(r"\section{Café}"));
        assert!(body.contains(r"\textbf{Price} \& \emph{tax} 50\%"));
        assert!(body.contains(r"\begin{itemize}"));
        assert!(body.contains(r"\(x^2\)"));
        assert!(body.contains(r"\texttt{x\_1 \& 100\%}"));
        assert!(body.contains("let a = \"& % _\";"));
        assert!(body.ends_with("\\end{verbatim}\n"));
        let dir = tempfile::tempdir()?;
        std::fs::write(
            dir.path().join("main.tex"),
            format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}"),
        )?;
        let (tx, _rx) = async_channel::unbounded();
        let pdf = crate::compiler::compile(
            &dir.path().canonicalize()?,
            "main.tex",
            &std::sync::atomic::AtomicBool::new(false),
            &tx,
            false,
        )?;
        assert!(pdf.data.len() > 300);
        Ok(())
    }

    #[test]
    fn selected_literals_keep_their_context() -> Result<()> {
        let note = "Tiếng Việt\n\n```\n**a_b**\n```\n";
        let start = note.find("**").unwrap();
        assert_eq!(selection(note, start..start + 7)?, r"\texttt{**a\_b**}");
        assert!(selection(note, 0..start + 3).is_err());
        assert_eq!(selection(note, 0..note.find('\n').unwrap())?, "Tiếng Việt");
        Ok(())
    }

    #[test]
    fn unsupported_input_stays_out_of_tex() {
        for bad in [
            "<div>text</div>",
            "![photo](image.png)",
            "- [x] item",
            r"$\input{file}$",
            "~~old~~",
            "|a|b|\n|-|-|\n|1|2|",
        ] {
            assert!(selection(bad, 0..bad.len()).is_err(), "{bad}");
        }
        assert!(code_block(r"\end{verbatim}").is_err());
    }
}
