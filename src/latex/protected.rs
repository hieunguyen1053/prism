//! Compare technical spans in the whole source. Parsing only the selected
//! bytes would miss a selection starting inside a formula or a citation.
use super::{LazyLock, Parser, Regex};

pub(crate) fn preserves_markup(before: &str, after: &str) -> bool {
    static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\verb\*?[^a-zA-Z\s]|\\[A-Za-z@]+\*?|\\.|[{}$%&#^_~]").unwrap()
    });
    fn tokens(text: &str) -> impl Iterator<Item = &str> {
        TOKENS.find_iter(text).map(|m| m.as_str())
    }
    if !tokens(before).eq(tokens(after)) {
        return false;
    }
    if !before.contains(['\\', '$', '%']) {
        return true;
    }
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_latex::LANGUAGE.into())
        .expect("LaTeX grammar");
    let Some(old) = technical(&mut parser, before) else {
        return false;
    };
    technical(&mut parser, after).is_some_and(|new| old == new)
}

fn technical<'a>(parser: &mut Parser, text: &'a str) -> Option<Vec<&'a str>> {
    let tree = parser.parse(text.as_bytes(), None)?;
    let mut cursor = tree.walk();
    let mut spans = Vec::new();
    loop {
        let n = cursor.node();
        if matches!(
            n.kind(),
            "inline_formula"
                | "displayed_equation"
                | "math_environment"
                | "citation"
                | "label_definition"
                | "label_reference"
                | "label_reference_range"
                | "begin"
                | "end"
                | "generic_command"
                | "graphics_include"
                | "curly_group_path"
                | "uri"
                | "source_code"
                | "verbatim_environment"
                | "minted_environment"
                | "listing_environment"
                | "comment_environment"
                | "line_comment"
                | "block_comment"
        ) {
            spans.push(&text[n.byte_range()]);
        } else if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Some(spans);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::preserves_markup;

    #[test]
    fn protect_technical_content_across_paragraph_boundaries() {
        for token in [
            r"\begin{align}a &= x \\ b &= 4\end{align}",
            r"\(x\)",
            r"\[x\]",
            r"\label{x}",
            r"\cref{x}",
            r"\citet{x}",
            r"\cite[Chap. 1]{x,y}",
            r"\custom{x}",
            r"\includegraphics{x}",
            r"\begin{verbatim}x\end{verbatim}",
            "% x\n",
        ] {
            let source = format!("A sample {token} here.");
            assert!(
                preserves_markup(&source, &source.replace("sample", "case")),
                "{token}"
            );
            assert!(
                !preserves_markup(&source, &source.replace('x', "z")),
                "{token}"
            );
        }
        assert!(!preserves_markup("Text", r"Other \input{file}"));
    }
}
