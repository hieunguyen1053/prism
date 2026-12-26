//! Keep the original tokens in syntax and reference caches so the editor
//! can switch languages without reparsing any TeX files.

#[derive(Debug, Clone)]
pub enum ProblemText {
    ExpectedEnd { expected: String, found: String },
    Missing(String),
    Syntax,
    DuplicateLabel { label: String, location: String },
    UnknownLabel { label: String, partial: bool },
    DynamicInput,
    MissingInput(String),
    UnindexedInput(String),
    DynamicReference,
}

impl ProblemText {
    // Only a reference diagnostic has a separate, expandable explanation.
    pub fn parts_in(&self, locale: &str) -> (String, Option<String>) {
        use crate::i18n::text_in;
        let title = match self {
            Self::ExpectedEnd { expected, found } => {
                tr!(
                    "latex.expected",
                    locale = locale,
                    expected = expected,
                    found = found
                )
            }
            Self::Missing(token) => tr!("latex.missing", locale = locale, token = token),
            Self::Syntax => text_in(locale, "latex.syntax").into(),
            Self::DynamicInput => text_in(locale, "latex.dynamic_input").into(),
            Self::MissingInput(path) => tr!("latex.input", locale = locale, path = path),
            Self::UnindexedInput(path) => tr!("latex.unindexed", locale = locale, path = path),
            Self::DynamicReference => text_in(locale, "latex.dynamic_reference").into(),
            Self::DuplicateLabel { label, location } => {
                return (
                    tr!("latex.duplicate", locale = locale, label = label),
                    Some(tr!(
                        "latex.duplicate_hint",
                        locale = locale,
                        location = location
                    )),
                );
            }
            Self::UnknownLabel { label, partial } => {
                let hint = if *partial {
                    "latex.partial_hint"
                } else {
                    "latex.unknown_hint"
                };
                return (
                    tr!("latex.unknown", locale = locale, label = label),
                    Some(text_in(locale, hint).into()),
                );
            }
        };
        (title, None)
    }

    pub fn text_in(&self, locale: &str) -> String {
        let (mut title, hint) = self.parts_in(locale);
        if let Some(hint) = hint {
            title.push(' ');
            title.push_str(&hint);
        }
        title
    }
}

#[cfg(test)]
mod tests {
    use super::ProblemText;
    use crate::i18n::Language;

    #[test]
    fn switching_languages_preserves_reference_data_and_tex_commands() {
        let label = "kết-quả”. 2";
        let location = "chương một.tex:17";
        let issue = ProblemText::DuplicateLabel {
            label: label.into(),
            location: location.into(),
        };
        let end = ProblemText::ExpectedEnd {
            expected: r"\end{hình}".into(),
            found: r"\end{table}".into(),
        };
        for language in Language::ALL {
            let (title, note) = issue.parts_in(language.code);
            assert!(title.contains(label));
            assert!(note.unwrap().contains(location));
            let mismatch = end.text_in(language.code);
            assert!(mismatch.contains(r"\end{hình}") && mismatch.contains(r"\end{table}"));
        }
        assert_eq!(issue.parts_in("vi").0, "Trùng nhãn “kết-quả”. 2”.");
        assert_eq!(end.text_in("en"), r"Expected \end{hình}, found \end{table}");
    }
}
