//! Literal replacements with Claude Code's Edit parameters. File access,
//! version checks and review remain in Prism's proposal pipeline.
use super::*;

pub(super) const MAX_TEXT: u64 = 4 * 1024 * 1024;

pub(super) enum Change<'a> {
    Edit(&'a tools::Edit),
    Write(&'a tools::Write),
}
impl Change<'_> {
    pub fn path(&self) -> &str {
        match self {
            Self::Edit(e) => &e.file_path,
            Self::Write(w) => &w.file_path,
        }
    }
    pub fn apply(&self, before: Option<&str>) -> Result<(&'static str, String, String)> {
        match self {
            Self::Edit(e) => {
                let mut after = before
                    .context("File not found. Use Write to create a file.")?
                    .to_owned();
                let count = replace(&mut after, e)?;
                Ok(("Edit", after, format!("Replacements: {count}. ")))
            }
            Self::Write(w) => Ok(("Write", w.content.clone(), String::new())),
        }
    }
}

fn replace(text: &mut String, edit: &tools::Edit) -> Result<usize> {
    // Read returns logical lines. Translate their separators back on CRLF
    // sources without trimming, matching whitespace loosely or interpreting
    // TeX commands, regular expressions or dollar signs in either string.
    let crlf = text.contains("\r\n");
    let newline = |s: &str| {
        if crlf {
            s.replace("\r\n", "\n").replace('\n', "\r\n")
        } else {
            s.to_owned()
        }
    };
    let old = newline(&edit.old_string);
    let new = newline(&edit.new_string);
    ensure!(
        !old.is_empty(),
        "old_string must be non-empty. Use Write to create a file."
    );
    ensure!(old != new, "new_string must differ from old_string.");
    let first=text.find(&old).context("No exact match. Read the current source and preserve the indentation, spaces and tabs. Omit the line numbers.")?;
    let all = edit.replace_all.unwrap_or(false);
    // find/rfind also detect ambiguous overlapping matches such as 'aa'
    // in 'aaa'. replace_all follows non-overlapping, left-to-right matches.
    if !all && text.rfind(&old) != Some(first) {
        let lines = text
            .match_indices(&old)
            .take(5)
            .map(|(pos, _)| text[..pos].bytes().filter(|b| *b == b'\n').count() + 1)
            .collect::<Vec<_>>();
        bail!(
            "Multiple matches near line(s) {lines:?}. Include unique surrounding text or set replace_all=true for every identical occurrence."
        );
    }
    let count = if all { text.matches(&old).count() } else { 1 };
    let len = (text.len() - count * old.len()).saturating_add(count.saturating_mul(new.len()));
    ensure!(len as u64 <= MAX_TEXT, "Result too long");
    if count == 1 {
        text.replace_range(first..first + old.len(), &new);
    } else {
        *text = text.replace(&old, &new);
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_exact_and_replace_all() -> Result<()> {
        let mut text = "ab\r\nab\r\n".to_string();
        let mut edit = tools::Edit {
            file_path: "a.tex".into(),
            old_string: "ab\n".into(),
            new_string: "Tiếng Việt\n".into(),
            replace_all: None,
        };
        assert!(replace(&mut text, &edit).is_err());
        edit.replace_all = Some(false);
        assert!(replace(&mut text, &edit).is_err());
        assert_eq!(text, "ab\r\nab\r\n");
        edit.replace_all = Some(true);
        assert_eq!(replace(&mut text, &edit)?, 2);
        assert_eq!(text, "Tiếng Việt\r\nTiếng Việt\r\n");
        assert!(replace(&mut text, &edit).is_err());
        edit.old_string = "Tiếng Việt\n".into();
        edit.new_string.clear();
        assert_eq!(replace(&mut text, &edit)?, 2);
        assert!(text.is_empty());
        edit.old_string.clear();
        assert!(replace(&mut text, &edit).is_err());
        Ok(())
    }

    #[test]
    fn matching_is_literal_and_deletion_only_removes_the_span() -> Result<()> {
        let mut text = "\t\\foo{a.*} $2  \nNext\n".to_owned();
        let mut e = tools::Edit {
            file_path: "main.tex".into(),
            old_string: "    \\foo{a.*} $2  ".into(),
            new_string: "".into(),
            replace_all: None,
        };
        assert!(replace(&mut text, &e).is_err());
        e.old_string = "\t\\foo{a.*} $2  ".into();
        e.new_string = r"\emph{$1}".into();
        assert_eq!(replace(&mut text, &e)?, 1);
        assert_eq!(text, "\\emph{$1}\nNext\n");
        e.old_string = e.new_string.clone();
        assert!(replace(&mut text, &e).is_err());
        e.new_string.clear();
        assert_eq!(replace(&mut text, &e)?, 1);
        assert_eq!(text, "\nNext\n");
        text = "aaa".into();
        e.old_string = "aa".into();
        assert!(replace(&mut text, &e).is_err());
        assert_eq!(text, "aaa");
        e.replace_all = Some(true);
        assert_eq!(replace(&mut text, &e)?, 1);
        assert_eq!(text, "a");
        Ok(())
    }
}
