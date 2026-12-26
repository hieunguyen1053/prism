//! Project Info uses the original source-based counts, including non-body TeX tokens.
use regex::Regex;

pub const METRICS: [&str; 8] = [
    "metrics.words",
    "metrics.text",
    "metrics.headers",
    "metrics.outside",
    "metrics.sections",
    "metrics.figures",
    "metrics.inline",
    "metrics.display",
];
pub fn metrics(text: &str) -> [usize; 8] {
    let r = |s: &str| Regex::new(s).unwrap();
    let comments = r(r"(?m)(^|[^\\])%[^\n]*");
    let clean = comments.replace_all(text, "$1");
    let words = r(r"\b[\p{L}\p{N}][\p{L}\p{N}\p{M}']*\b");
    let count = |s: &str| words.find_iter(s).count();
    let headings = r(r"\\(?:part|chapter|section|subsection|subsubsection)\*?\{([^}]*)\}");
    let header = headings.captures_iter(&clean).map(|m| count(&m[1])).sum();
    let body = headings.replace_all(&clean, " ");
    let body = r(r"\\[A-Za-z@]+(?:\[[^\]]*\])?(?:\{[^{}]*\})?").replace_all(&body, " ");
    let body = r(r"(?s)\$[^$]*\$|\\\[.*?\\\]|[{}\[\]<>]").replace_all(&body, " ");
    let all = count(&clean);
    let plain = count(&body);
    let hdr = headings.find_iter(&clean).count();
    let figures = r(r"\\begin\{figure\*?\}|\\includegraphics\b")
        .find_iter(&clean)
        .count();
    let stripped = r(r"(?s)\$\$.*?\$\$|\\\$").replace_all(&clean, " ");
    let inline = r(r"\$[^$]+\$").find_iter(&stripped).count();
    let block = r(r"(?s)\\\[.*?\\\]|\\begin\{(?:equation|align|gather|multline)\*?\}")
        .find_iter(&clean)
        .count();
    [
        all,
        plain,
        header,
        all.saturating_sub(plain),
        hdr,
        figures,
        inline,
        block,
    ]
}

#[cfg(test)]
mod tests {
    use super::metrics;

    #[test]
    fn vietnamese_accents_do_not_split_words() {
        use unicode_normalization::UnicodeNormalization;
        let text = "Tiếng Việt có dấu";
        assert_eq!(metrics(text)[0], 4);
        assert_eq!(metrics(text), metrics(&text.nfd().collect::<String>()));
    }

    #[test]
    fn original_summary_for_standard_paper() {
        let paper = include_str!("../../tests/fixtures/paper-standard/main.tex");
        assert_eq!(metrics(paper), [58, 3, 6, 55, 5, 0, 0, 0]);
    }

    #[test]
    fn headings_graphics_math_and_comments() {
        let source = r"\section*{Thử nghiệm}
One two $x$ \[x\]
\begin{figure}\includegraphics{plot}\end{figure}
\begin{align*}z\end{align*}
% \section{ignored} \includegraphics{hidden} $a$";
        let counts = metrics(source);
        assert_eq!(counts[2], 2);
        assert_eq!(counts[3], counts[0] - counts[1]);
        assert_eq!(counts[4..], [1, 2, 1, 2]);
    }
}
