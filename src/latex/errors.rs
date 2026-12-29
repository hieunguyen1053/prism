//! Offline LaTeX help. Match the original diagnostic, not its translated display text.
use super::ProblemText;

pub struct Article {
    pub topic: Topic,
    pub group: &'static str,
    pub title: &'static str,
    pub explanation: &'static str,
    pub before: &'static str,
    pub after: &'static str,
}

macro_rules! catalog {
    ($($topic:ident, $group:literal, $title:literal, $help:literal, $before:literal, $after:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Topic { $($topic),* }
        pub const ARTICLES: &[Article] = &[
            $(Article {topic: Topic::$topic, group: $group, title: $title, explanation: $help,
                before: $before, after: $after},)*
        ];
        impl Topic {
            pub fn article(self) -> &'static Article { &ARTICLES[self as usize] }
        }
    }
}

// Keep compiler messages verbatim so a user can search for an error copied from a log.
catalog! {
    Command, "guide.syntax", "Undefined control sequence", "problems.command",
        r"\sectoin{Results}", r"\section{Results}";
    Dollar, "guide.syntax", "Missing $ inserted", "problems.math",
        r"Let x_1 be positive.", r"Let \(x_1\) be positive.";
    Brace, "guide.syntax", "Missing } inserted", "guide.brace",
        r"\textbf{Result", r"\textbf{Result}";
    Runaway, "guide.syntax", "Runaway argument", "guide.runaway",
        r"\section{Introduction", r"\section{Introduction}";
    Environment, "guide.environments", r"\begin ended by \end", "guide.pair",
        r"\begin{itemize}\item A\end{enumerate}", r"\begin{itemize}\item A\end{itemize}";
    UndefinedEnv, "guide.environments", "Environment undefined", "guide.undefined",
        r"\begin{equaton}x=y\end{equaton}", r"\begin{equation}x=y\end{equation}";
    Subscript, "guide.math", "Double subscript", "guide.script",
        r"$a_i_j$", r"$a_{ij}$";
    Superscript, "guide.math", "Double superscript", "guide.script",
        r"$x^a^b$", r"$x^{a^b}$";
    Delimiter, "guide.math", "Missing delimiter", "guide.delimiter",
        r"$\left x \right)$", r"$\left( x \right)$";
    Columns, "outline.tables", "Extra alignment tab", "problems.columns",
        r"\begin{tabular}{ll}A & B & C\end{tabular}", r"\begin{tabular}{lll}A & B & C\end{tabular}";
    Rule, "outline.tables", r"Misplaced \noalign", "guide.rule",
        r"A & B \hline", r"A & B \\ \hline";
    File, "guide.files", "File not found", "guide.file",
        r"\input{chaptr}", r"\input{chapter}";
    Package, "guide.files", "Missing package (.sty)", "guide.package",
        r"\usepackage{graphicxx}", r"\usepackage{graphicx}";
    Class, "guide.files", "Missing document class (.cls)", "guide.class",
        r"\documentclass{artcle}", r"\documentclass{article}";
    Reference, "guide.refs", "Undefined reference", "latex.unknown_hint",
        r"\label{sec:intro} \ref{intro}", r"\label{sec:intro} \ref{sec:intro}";
    Duplicate, "guide.refs", "Multiply defined label", "guide.duplicate",
        r"\label{eq:a} … \label{eq:a}", r"\label{eq:a} … \label{eq:b}";
    Citation, "guide.refs", "Undefined citation", "guide.citation",
        r"\cite{Newton1704}", r"\cite{newton1704}";
    Overfull, "guide.layout", r"Overfull \hbox or \vbox", "guide.overfull",
        r"\includegraphics[width=2\linewidth]{plot}", r"\includegraphics[width=\linewidth]{plot}";
    Underfull, "guide.layout", r"Underfull \hbox or \vbox", "guide.underfull",
        r"Short paragraph.\\", r"Short paragraph.\par";
    Glyph, "guide.fonts", "Missing character", "problems.glyph",
        r"\usepackage[T1]{fontenc}", r"\usepackage{fontspec}";
    Unicode, "guide.fonts", "Unicode character not set up", "guide.engine",
        r"\usepackage[T1]{fontenc}", r"\usepackage{fontspec}";
    Stop, "guide.build", "Emergency stop", "guide.stop",
        r"\begin{document}Text", r"\begin{document}Text\end{document}";
    Capacity, "guide.build", "TeX capacity exceeded", "guide.capacity",
        r"\newcommand{\term}{\term}", r"\newcommand{\term}{Energy}";
    Engine, "guide.build", "Incompatible compiler", "guide.engine",
        "pdfLaTeX  →  fontspec", "Tectonic  →  fontspec";
}

impl Topic {
    pub fn editor(problem: &ProblemText) -> Option<Self> {
        Some(match problem {
            ProblemText::ExpectedEnd { .. } => Self::Environment,
            ProblemText::Missing(t) if t.starts_with(r"\end") => Self::Environment,
            ProblemText::Missing(t) if t == "}" => Self::Brace,
            ProblemText::Missing(t) if t == "$" => Self::Dollar,
            ProblemText::DuplicateLabel { .. } => Self::Duplicate,
            ProblemText::UnknownLabel { .. } => Self::Reference,
            ProblemText::MissingInput(_) => Self::File,
            _ => return None,
        })
    }

    pub fn compiler(message: &str) -> Option<Self> {
        // A source location like article.cls:26: can precede an error about
        // a different file. Do not mistake the source for the missing resource.
        static LOCATION: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(r"(?i)^.*?\.(?:tex|ltx|sty|cls):\d+(?::\d+)?:\s*").unwrap()
        });
        let lower = LOCATION.replace(message, "").to_ascii_lowercase();
        let has = |word: &str| lower.contains(word);
        Some(if has("undefined control sequence") {
            Self::Command
        } else if has("missing $ inserted") {
            Self::Dollar
        } else if has("missing } inserted") || has("extra }") {
            Self::Brace
        } else if has("runaway argument")
            || has("file ended while scanning")
            || has("paragraph ended before")
        {
            Self::Runaway
        } else if has("ended by") && has(r"\end") {
            Self::Environment
        } else if has("environment") && has("undefined") {
            Self::UndefinedEnv
        } else if has("double subscript") {
            Self::Subscript
        } else if has("double superscript") {
            Self::Superscript
        } else if has("missing delimiter") || has(r"missing \right") || has(r"extra \right") {
            Self::Delimiter
        } else if has("extra alignment tab") || has("misplaced alignment tab") {
            Self::Columns
        } else if has(r"misplaced \noalign") {
            Self::Rule
        } else if (has("file") || has(".sty") || has(".cls") || has(".tex") || has(".bib"))
            && (has("not found")
                || has("couldn't open")
                || has("cannot find")
                || has("could not find")
                || has("can't find")
                || has("not in cache")
                || has("not installed")
                || has("not cached"))
        {
            if has(".sty") {
                Self::Package
            } else if has(".cls") {
                Self::Class
            } else {
                Self::File
            }
        } else if has("undefined") && has("citation") {
            Self::Citation
        } else if has("undefined") && has("reference") {
            Self::Reference
        } else if has("multiply defined") || has("multiply-defined") || has("duplicate label") {
            Self::Duplicate
        } else if has("overfull") && has("box") {
            Self::Overfull
        } else if has("underfull") && has("box") {
            Self::Underfull
        } else if has("missing character") || has("could not represent character") {
            Self::Glyph
        } else if has("unicode character") {
            Self::Unicode
        } else if has("emergency stop") {
            Self::Stop
        } else if has("capacity exceeded") {
            Self::Capacity
        } else if has("fontspec") && (has("xetex") || has("requires") || has("luatex"))
            || has("incompatible compiler")
        {
            Self::Engine
        } else {
            return None;
        })
    }
}

impl Article {
    pub fn matches(&self, query: &str, locale: &str) -> bool {
        use crate::i18n::{search_key, text_in};
        if query.trim().is_empty() {
            return true;
        }
        let text = search_key(&format!(
            "{} {} {} {} {}",
            self.title,
            self.before,
            self.after,
            text_in(locale, self.group),
            text_in(locale, self.explanation)
        ));
        search_key(query)
            .split_whitespace()
            .all(|term| text.contains(term))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_covers_compiler_variants_and_localized_queries() {
        for article in ARTICLES {
            assert_eq!(article.topic.article().title, article.title);
            for language in crate::i18n::Language::ALL {
                for key in [article.explanation, article.group] {
                    assert_ne!(crate::i18n::text_in(language.code, key), key);
                }
            }
        }
        for (message, topic) in [
            ("! Undefined control sequence.", Topic::Command),
            ("! Missing $ inserted.", Topic::Dollar),
            (
                "! File ended while scanning use of a macro.",
                Topic::Runaway,
            ),
            (
                "! LaTeX Error: Environment equaton undefined.",
                Topic::UndefinedEnv,
            ),
            ("! Double subscript.", Topic::Subscript),
            ("! Double superscript.", Topic::Superscript),
            (r"! Missing \right. inserted.", Topic::Delimiter),
            (
                r"! Extra alignment tab has been changed to \cr.",
                Topic::Columns,
            ),
            (r"! Misplaced \noalign.", Topic::Rule),
            (
                "error: article.cls:26: File `logo.png' not found.",
                Topic::File,
            ),
            (
                "error: main.tex:21:3: I can't find file `draft'.",
                Topic::File,
            ),
            ("file 'x.sty' not in cache", Topic::Package),
            (
                "LaTeX Warning: Reference 'key' undefined.",
                Topic::Reference,
            ),
            (
                "LaTeX Warning: Label 'name' multiply defined.",
                Topic::Duplicate,
            ),
            (r"Overfull \hbox (14pt too wide)", Topic::Overfull),
            (
                "Missing character: There is no Ă in font cmr10!",
                Topic::Glyph,
            ),
            (
                "Unicode character ế (U+1EBF) not set up for use with LaTeX.",
                Topic::Unicode,
            ),
            ("! Emergency stop.", Topic::Stop),
            (
                "! TeX capacity exceeded, sorry [input stack size=5000].",
                Topic::Capacity,
            ),
            (
                "! LaTeX Error: File 'custom.sty' not found.",
                Topic::Package,
            ),
            (
                "error: paper.tex:3: File 'exam.cls' not found.",
                Topic::Class,
            ),
            ("! Missing } inserted.", Topic::Brace),
            (
                "LaTeX Warning: Citation 'key' undefined on page 7.",
                Topic::Citation,
            ),
            (r"Underfull \vbox", Topic::Underfull),
            (
                r"LaTeX Error: \begin{align} ended by \end{table}",
                Topic::Environment,
            ),
            (
                "Package fontspec Error: The fontspec package requires either XeTeX or LuaTeX.",
                Topic::Engine,
            ),
        ] {
            assert_eq!(Topic::compiler(message), Some(topic));
        }
        assert_eq!(Topic::compiler("An unknown diagnostic."), None);
        assert_eq!(Topic::compiler("error: main.tex:7: option not found"), None);
        assert!(Topic::Command.article().matches(r"\section", "en"));
        assert!(Topic::Citation.article().matches("trich dan", "vi"));
    }
}
