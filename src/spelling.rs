//! Keep TeX syntax out of the OS dictionary. Ranges always refer to the
//! original UTF-8 buffer, never to normalized text or platform string indices.
use anyhow::Result;
use regex::Regex;
use std::{collections::BTreeMap, ops::Range, sync::LazyLock};
use unicode_segmentation::UnicodeSegmentation;

#[cfg(target_os = "linux")]
#[path = "spelling/linux.rs"]
mod native;
#[cfg(target_os = "windows")]
#[path = "spelling/windows.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "spelling/macos.rs"]
mod native;

pub type Words = BTreeMap<String, Vec<Range<usize>>>;
pub type Corrections = BTreeMap<String, Vec<String>>;

pub fn prose(text: &str, math: &[Range<usize>]) -> Words {
    static EXCLUDE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
        r"\\(?:[a-zA-Z]*cite[a-zA-Z]*|[a-zA-Z]*ref|label|bibitem|bibliography(?:style)?|",
        r"addbibresource|url|path|input|include(?:graphics|only)?|usepackage|RequirePackage|",
        r"documentclass|begin|end|href|index|texttt|verb|lstinline|color|textcolor)\*?(?:\s*\[[^\]]*\])*\s*\{[^{}]*\}",
        r"|\\[A-Za-z@]+\*?|\\.|(?:https?://|www\.)[^\s{}]+|[\w.-]+@[\w.-]+|(?:[\w.-]+/)+[\w./-]+",
        r"|\b[\w.-]+\.(?:tex|sty|bib|png|jpe?g|pdf|svg|eps)\b",
    )).unwrap()
    });
    let masked = crate::latex::code_only(text);
    let mut excluded = EXCLUDE
        .find_iter(&masked)
        .map(|m| m.range())
        .chain(math.iter().cloned())
        .collect::<Vec<_>>();
    excluded.sort_unstable_by_key(|r| r.start);
    let mut words = Words::new();
    let mut idx = 0;
    for (at, word) in masked.unicode_word_indices() {
        while idx < excluded.len() && excluded[idx].end <= at {
            idx += 1
        }
        let end = at + word.len();
        if excluded.get(idx).is_some_and(|r| r.start < end)
            || word.len() > 128
            || word.chars().count() < 2
            || word.chars().any(|c| c.is_numeric() || c == '_')
        {
            continue;
        }
        words.entry(word.to_owned()).or_default().push(at..end);
    }
    words
}

pub async fn check(words: Vec<String>, cx: &mut gpui::AsyncApp) -> Result<Corrections> {
    #[cfg(target_os = "macos")]
    {
        // AppKit stays on the main thread. Yield between small batches.
        let mut found = Corrections::new();
        for batch in words.chunks(24) {
            native::check(batch, &mut found)?;
            cx.background_executor()
                .timer(std::time::Duration::from_millis(2))
                .await;
        }
        Ok(found)
    }
    #[cfg(not(target_os = "macos"))]
    {
        use gpui::AppContext;
        cx.background_spawn(async move {
            let mut found = Corrections::new();
            native::check(&words, &mut found)?;
            Ok(found)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_prose_is_submitted_and_ranges_are_utf8() {
        let text = r"📜 Tiếng Việt \textbf{nghiên cứu} \cite[see]{doNotCheck} \ref{fig:hidden}
$spurious$ \includegraphics[width=\linewidth]{unsafe/path.png}
\begin{verbatim}hidden\end{verbatim}
\href{https://hidden.example}{Visible} % ignored
Việt";
        let syntax = crate::latex::Syntax::new(crate::project::Kind::Tex, text.to_owned());
        let words = prose(text, &syntax.math);
        assert_eq!(words.len(), 5, "{words:?}");
        for word in ["Tiếng", "Việt", "nghiên", "cứu", "Visible"] {
            for range in &words[word] {
                assert_eq!(&text[range.clone()], word);
            }
        }
        assert_eq!(words["Việt"].len(), 2);
    }
}
