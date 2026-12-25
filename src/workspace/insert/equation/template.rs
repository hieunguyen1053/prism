use crate::latex;
use anyhow::{Context as _, Result, ensure};
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

static LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\label\s*\{[^{}]*\}").unwrap());

/// Editable runs between immutable delimiters, environment options and labels.
pub(super) struct Template {
    pub original: String,
    pub fields: Vec<Range<usize>>,
    pub display: bool,
    body: Range<usize>,
}

impl Template {
    pub fn new(text: &str, display: bool) -> Self {
        let (left, right) = if display {
            (r"\[", r"\]")
        } else {
            (r"\(", r"\)")
        };
        let body = left.len()..left.len() + text.len();
        Self {
            original: format!("{left}{text}{right}"),
            fields: vec![body.clone()],
            display,
            body,
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        let (mut start, end, display) = shell(text).context("Select a complete equation.")?;
        if text.starts_with(r"\begin") {
            // Keep an environment's optional parameters and alignat pair count out of the editor.
            let rest = &text[start..end];
            let trimmed = rest.trim_start();
            if trimmed.starts_with('[')
                && let Some((_, after)) = trimmed.split_once(']')
            {
                start = end - after.len();
            }
            if text.starts_with(r"\begin{alignat") || text.starts_with(r"\begin{xalignat") {
                let after = text[start..end]
                    .trim_start()
                    .strip_prefix('{')
                    .and_then(|s| s.split_once('}'))
                    .context("Missing alignat column count.")?
                    .1;
                start = end - after.len();
            }
        }
        let code = latex::code_only(&text[start..end]);
        let mut fields = Vec::new();
        let mut from = start;
        for (to, next) in LABEL
            .find_iter(&code)
            .map(|m| (start + m.start(), start + m.end()))
            .chain([(end, end)])
        {
            let s = &text[from..to];
            if !s.trim().is_empty() {
                fields.push(to - s.trim_start().len()..from + s.trim_end().len());
            }
            from = next;
        }
        if fields.is_empty() {
            fields.push(end..end);
        }
        ensure!(
            fields.len() <= 64,
            "This equation has too many labelled parts. Edit it in source."
        );
        Ok(Self {
            original: text.to_owned(),
            fields,
            display,
            body: start..end,
        })
    }

    pub fn render(&self, values: &[String]) -> (String, String) {
        let mut body = String::new();
        let mut last = self.body.start;
        for (range, value) in self.fields.iter().zip(values) {
            body.push_str(&self.original[last..range.start]);
            body.push_str(value);
            last = range.end;
        }
        body.push_str(&self.original[last..self.body.end]);
        let full = format!(
            "{}{}{}",
            &self.original[..self.body.start],
            body,
            &self.original[self.body.end..]
        );
        let bare = LABEL.replace_all(&body, "");
        let preview = if self.display {
            format!("\\[{bare}\\]")
        } else {
            format!("\\({bare}\\)")
        };
        (full, preview)
    }
}

fn shell(text: &str) -> Option<(usize, usize, bool)> {
    for (left, right, display) in [
        ("$$", "$$", true),
        (r"\[", r"\]", true),
        (r"\(", r"\)", false),
        ("$", "$", false),
    ] {
        if text.starts_with(left) && text.ends_with(right) && text.len() >= left.len() + right.len()
        {
            return Some((left.len(), text.len() - right.len(), display));
        }
    }
    let (name, rest) = text.strip_prefix(r"\begin{")?.split_once('}')?;
    let suffix = format!("\\end{{{name}}}");
    rest.strip_suffix(&suffix)?;
    Some((text.len() - rest.len(), text.len() - suffix.len(), true))
}

#[cfg(test)]
mod tests {
    use super::Template;
    use anyhow::Result;
    #[test]
    fn delimiters_options_and_labels_round_trip() -> Result<()> {
        for source in [
            "$ α+β $",
            r"$$x$$",
            r"\( x \)",
            r"\[ y \]",
            "\\begin{equation}\n  \\label{eq:a}\n  x+y   \n\\end{equation}",
            r"\begin{alignat*}{2} a &= b & c &= d \label{x} \\ x &= y \end{alignat*}",
            r"\begin{aligned}[t] a &= b \label{eq:first} \\ c &= d \label{eq:last} \end{aligned}",
        ] {
            let t = Template::parse(source)?;
            let mut parts = t
                .fields
                .iter()
                .map(|r| source[r.clone()].to_string())
                .collect::<Vec<_>>();
            assert!(
                parts.iter().all(|v| !v.contains(r"\label")
                    && !v.starts_with("[t]")
                    && !v.starts_with("{2}"))
            );
            assert_eq!(t.render(&parts).0, source);
            let mut expected = source.to_string();
            expected.replace_range(t.fields[0].clone(), "q");
            parts[0] = "q".into();
            let (edited, preview) = t.render(&parts);
            assert_eq!(edited, expected);
            assert!(!preview.contains(r"\label"));
        }
        assert!(Template::parse(r"\begin{equation}a\end{align}").is_err());
        Ok(())
    }
}
