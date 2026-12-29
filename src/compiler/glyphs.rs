//! Tectonic may write one missing glyph three ways, over two pipes, on every
//! TeX pass. Keep the source locations, recover damaged UTF-8 from the code
//! point, and leave the build log itself untouched.
use super::Diagnostic;
use regex::Regex;
use std::{collections::BTreeMap, sync::LazyLock};

pub(crate) fn missing_character(message: &str) -> bool {
    message.starts_with("Missing character:")
        || message.starts_with("could not represent character")
}

#[derive(Default)]
pub(super) struct Warnings {
    entries: BTreeMap<(char, String), Vec<(String, usize)>>,
}

impl Warnings {
    pub fn record(&mut self, text: &str, location: Option<(&str, usize)>) -> bool {
        if !(text.contains("Missing character: There is no ")
            || text.contains("could not represent character "))
        {
            return !self.entries.is_empty()
                && (text.starts_with("warning:   you may need to load the `fontspec` package")
                    || text.starts_with(
                        "warning:   choose a different font that covers the unrepresentable",
                    ));
        }
        static GLYPH: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"(?i)\((?:U\+|0x|")([0-9a-f]{1,6})\) in font "?([^"!]+)"#).unwrap()
        });
        let Some(m) = GLYPH.captures(text) else {
            return false;
        };
        let Some(ch) = u32::from_str_radix(&m[1], 16).ok().and_then(char::from_u32) else {
            return false;
        };
        // TeX wraps the font's mapping options at the log column limit.
        let font = m[2].split(":mapping=").next().unwrap().trim();
        let locations = self.entries.entry((ch, font.to_owned())).or_default();
        if let Some(place) = location.map(|(f, l)| (f.to_owned(), l))
            && !locations.contains(&place)
        {
            locations.push(place);
        }
        true
    }

    pub fn append(self, output: &mut Vec<Diagnostic>) {
        for ((ch, font), locations) in self.entries {
            let message = format!(
                "Missing character: {ch} (U+{:04X}) in font {font}",
                ch as u32
            );
            let warning = |file, line| Diagnostic {
                severity: "warning",
                file,
                line,
                message: message.clone(),
                context: String::new(),
            };
            if locations.is_empty() {
                output.push(warning(None, None));
            }
            for (file, line) in locations {
                output.push(warning(Some(file), Some(line)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::diagnostics;

    #[test]
    fn keeps_unrelated_location_warnings_that_end_in_a_colon() {
        let lines = [
            "warning: main.tex:7: Unknown option:".into(),
            "warning: main.tex:9: ".into(),
            "Check your package configuration.".into(),
            "warning: could not represent character \"ế\" (0x1ebf) in font \"ec-lmr12\"".into(),
        ];
        let d = diagnostics(&lines, "main.tex", &[]);
        assert_eq!(d.len(), 3);
        assert!(d[0].message.contains("Unknown option:"));
        assert_eq!(d[0].line, Some(7));
        assert_eq!(d[1].line, Some(9));
        assert!(d[1].context.contains("Check your package"));
        assert_eq!(d[2].line, None);
    }

    #[test]
    fn deduplicates_the_two_streams_and_preserves_locations() {
        let lines = [
            "warning: ./chapter.tex:12: ",
            r#"Missing character: There is no ��� ("1EBF) in font ec-lmr12!"#,
            r#"Missing character: There is no ế ("1EBF) in font ec-lmr12!"#,
            r#"warning: could not represent character "ế" (0x1ebf) in font "ec-lmr12""#,
            r#"warning: chapter.tex:12: Missing character: There is no ��� ("1EBF) in font ec-lmr12!"#,
            r#"warning: chapter.tex:18: Missing character: There is no ế ("1EBF) in font ec-lmr12!"#,
            "warning:   choose a different font that covers the unrepresentable character(s)",
            r#"warning: could not represent character "̛" (0x31b) in font "[lmroman10-regular]:mapping=tex-text;""#,
        ].map(String::from);
        let d = diagnostics(&lines, "main.tex", &[]);
        assert_eq!(d.len(), 3, "{d:?}");
        assert!(d.iter().all(|d| d.severity == "warning"));
        assert!(d[0].message.contains("U+031B"));
        assert_eq!(d[1].file.as_deref(), Some("chapter.tex"));
        assert_eq!(d[1].line, Some(12));
        assert_eq!(d[2].line, Some(18));
        assert_eq!(
            d[2].message,
            "Missing character: ế (U+1EBF) in font ec-lmr12"
        );
    }
}

#[cfg(test)]
mod integration {
    use super::super::*;
    use unicode_normalization::UnicodeNormalization;

    struct Compiled {
        text: String,
        issues: Vec<Diagnostic>,
        pdf: Vec<u8>,
    }

    fn compiled(source: &str) -> Result<Compiled> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        fs::write(root.join("main.tex"), source)?;
        let (tx, rx) = async_channel::unbounded();
        let result = compile(&root, "main.tex", &false.into(), &tx, Default::default())?;
        let mut lines = Vec::new();
        while let Ok(message) = rx.try_recv() {
            if let Message::Line(line) = message {
                lines.push(line)
            }
        }
        assert_eq!(fs::read(root.join("main.pdf"))?, result.data);
        let mut text = String::new();
        for index in 0..crate::pdf::dimensions(&result.data)?.len() {
            let page = crate::pdf::render_page(&result.data, index, 640, false)?;
            text.extend(page.glyphs.into_iter().map(|g| g.value));
        }
        Ok(Compiled {
            text: text.nfc().filter(|ch| !ch.is_whitespace()).collect(),
            issues: diagnostics(&lines, "main.tex", &[]),
            pdf: result.data,
        })
    }

    #[test]
    fn blank_document_preserves_every_vietnamese_letter_and_tone() -> Result<()> {
        let letters = crate::tests::vietnamese_alphabet();
        // Give TeX a break point between letters without splitting a
        // decomposed vowel into separate combining marks.
        let sample = letters.chars().flat_map(|ch| [ch, ' ']).collect::<String>();
        let mut source = String::from("\\pagestyle{empty}\\raggedright\n");
        let styles = [
            "#",
            "\\textbf{#}",
            "\\textit{#}",
            "\\textbf{\\textit{#}}",
            "\\textsf{#}",
            "\\texttt{#}",
        ];
        for phrase in [&sample, &sample.nfd().collect::<String>()] {
            for style in styles {
                source.push_str(&style.replace('#', phrase));
                source.push_str("\\par\n");
            }
            source.push_str("\\clearpage\n");
        }
        let document = project::BLANK_DOCUMENT.replace(r"\mbox{}", &source);
        let Compiled { text, issues, pdf } = compiled(&document)?;
        assert!(
            issues.iter().all(|d| !missing_character(&d.message)),
            "{issues:?}"
        );
        assert_eq!(text, letters.repeat(styles.len() * 2));
        // Text extraction alone cannot detect a misplaced tone mark.
        // Compare the actual rendered pages for composed and decomposed input.
        let (composed, pages) = crate::pdf::thumbnail(&pdf, 0, 1440.)?;
        assert_eq!(pages, 2);
        let (decomposed, _) = crate::pdf::thumbnail(&pdf, 1, 1440.)?;
        assert!(
            composed.bytes == decomposed.bytes,
            "Vietnamese PDF pages differ"
        );
        Ok(())
    }

    #[test]
    fn all_templates_render_vietnamese_offline() -> Result<()> {
        let sample = "Đường về Huế, tiếng Việt";
        let decomposed: String = sample.nfd().collect();
        let expected = sample.replace(' ', "");
        let sample = format!(
            "{sample}\\par\n{decomposed}\\par\n\\textbf{{{sample}}}\\par\n\\textit{{{sample}}}\\par\n\\textsf{{{sample}}}\\par\n\\texttt{{{sample}}}"
        );
        for (id, source) in project::TEMPLATES
            .iter()
            .map(|t| (t.id, t.source))
            .chain([("blank", project::BLANK_DOCUMENT)])
        {
            let (preamble, _) = source.split_once(r"\begin{document}").unwrap();
            let body = match id {
                "beamer" => format!("\\begin{{frame}}{sample}\\end{{frame}}"),
                "poster" => format!("\\block{{Sample}}{{{sample}}}"),
                _ => sample.clone(),
            };
            let text = format!("{preamble}\\begin{{document}}\n{body}\n\\end{{document}}");
            let Compiled {
                text: visible,
                issues,
                ..
            } = compiled(&text)?;
            assert!(
                issues
                    .iter()
                    .all(|d| !d.message.contains("Missing character")),
                "{} {issues:?}",
                id
            );
            assert_eq!(visible.matches(&expected).count(), 6, "{} {visible}", id);
        }
        let text = compiled(include_str!(
            "../../tests/fixtures/paper-vietnamese/main.tex"
        ))?
        .text;
        for phrase in [
            "vườntrường",
            "NguyễnThịHà",
            "Phươngpháp",
            "Lượngmưa",
            "Kếtluận",
            "Tàiliệuthamkhảo",
        ] {
            assert!(text.contains(phrase), "{text}");
        }
        Ok(())
    }

    #[test]
    fn legacy_encoding_reports_warnings_but_still_publishes_pdf() -> Result<()> {
        let Compiled { text, issues, .. } = compiled(
            "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\\begin{document}\nTest Tiếng Việt\n\\end{document}",
        )?;
        assert!(text.contains("Test"));
        assert!(issues.iter().all(|d| d.severity != "error"));
        for code in ["U+1EBF", "U+1EC7"] {
            let found: Vec<_> = issues.iter().filter(|d| d.message.contains(code)).collect();
            assert_eq!(found.len(), 1, "{issues:?}");
            assert_eq!(found[0].line, Some(4), "{issues:?}");
        }
        Ok(())
    }
}
