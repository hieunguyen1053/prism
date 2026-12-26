//! Keep TeX syntax out of the OS dictionary. Ranges always refer to the
//! original UTF-8 buffer, never to normalized text or platform string indices.
use anyhow::Result;
use regex::Regex;
use std::{collections::BTreeMap, ops::Range, sync::LazyLock};
use unicode_normalization::UnicodeNormalization;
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

fn prose(masked: &str, math: &[Range<usize>]) -> Words {
    static EXCLUDE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"\\begin\s*\{(?:tabular\*?|array)\}\s*(?:\[[^\]]*\]\s*)?\{[^{}]*\}",
            r"|\\begin\s*\{[^{}]*\}(?:\s*\[[^\]]*\])?",
            r"|\\(?:[a-zA-Z]*cite[a-zA-Z]*|[a-zA-Z]*ref|label|bibitem|bibliography(?:style)?|",
            r"addbibresource|url|path|input|include(?:graphics|only)?|usepackage|RequirePackage|",
            r"documentclass|babelprovide|selectlanguage|setdefaultlanguage|setmainlanguage|hypersetup|",
            r"end|href|index|texttt|verb|lstinline|color|textcolor)\*?(?:\s*\[[^\]]*\])*\s*\{[^{}]*\}",
            r"|\\[A-Za-z@]+\*?|\\.|(?:https?://|www\.)[^\s{}]+|[\w.-]+@[\w.-]+|(?:[\w.-]+/)+[\w./-]+",
            r"|\b[\w.-]+\.(?:tex|sty|bib|png|jpe?g|pdf|svg|eps)\b",
        )).unwrap()
    });
    let mut excluded = EXCLUDE
        .find_iter(masked)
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

#[derive(Clone, Copy)]
pub enum Dictionary {
    System,
    Vietnamese,
}

// For chapters without a language directive, use distinctive Vietnamese
// vowels and syllables. A generic accent alone (e.g. café) is ambiguous.
fn vietnamese_marker(word: &str) -> bool {
    if word.is_ascii() {
        return false;
    }
    let mut chars = word.nfc().peekable();
    if matches!(chars.peek(), Some('đ' | 'Đ')) {
        return true;
    }
    while let Some(c) = chars.next() {
        match c {
            'Ơ' | 'ơ' | 'Ư' | 'ư' | '\u{1ea0}'..='\u{1ef9}' => return true,
            'Ă' | 'ă'
                if matches!(
                    chars.peek(),
                    Some('c' | 'm' | 'n' | 'p' | 't' | 'C' | 'M' | 'N' | 'P' | 'T')
                ) =>
            {
                return true;
            }
            'À' | 'à' if matches!(chars.peek(), Some('o' | 'O')) => return true,
            _ => {}
        }
    }
    false
}

fn vietnamese_preamble(code: &str) -> bool {
    static VI: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"\\(?:babelprovide|setdefaultlanguage|setmainlanguage)\s*",
            r"(?:\[[^\]]*\])?\s*\{\s*vietnamese\s*\}",
            r"|\\usepackage\s*\[(?:[^\]]*\bvietnamese\s*|[^\]]*\bmain\s*=\s*vietnamese\s*,[^\]]*)\]",
            r"\s*\{\s*babel\s*\}"
        )).unwrap()
    });
    VI.is_match(
        code.split_once(r"\begin{document}")
            .map_or(code, |(head, _)| head),
    )
}

// The main document can supply the dictionary for an included chapter.
// Only extract words and byte ranges from the active buffer.
pub fn requests(text: &str, math: &[Range<usize>], main: Option<&str>) -> [(Dictionary, Words); 2] {
    static SELECT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\selectlanguage\s*(?:\[[^\]]*\])?\s*\{\s*([a-zA-Z-]+)\s*\}").unwrap()
    });
    let masked = crate::latex::code_only(text);
    let mut system = prose(&masked, math);
    let mut vi = Words::new();
    let default_vi = vietnamese_preamble(&masked)
        || main.is_some_and(|src| vietnamese_preamble(&crate::latex::code_only(src)));
    let switches: Vec<_> = SELECT
        .captures_iter(&masked)
        .map(|m| (m.get(0).unwrap().end(), &m[1] == "vietnamese"))
        .collect();
    if default_vi && switches.is_empty() {
        std::mem::swap(&mut system, &mut vi);
    } else {
        // Distinctive Vietnamese letters identify prose even in a chapter
        // without a preamble. An explicit language switch takes precedence.
        let auto_end = switches.first().map_or(text.len(), |&(at, _)| at);
        let lines: Vec<_> = text[..auto_end]
            .match_indices('\n')
            .map(|(i, _)| i)
            .collect();
        let line = |at| lines.partition_point(|&end| end < at);
        let mut marked = std::collections::BTreeSet::new();
        for (word, ranges) in &system {
            if !default_vi && vietnamese_marker(word) {
                marked.extend(
                    ranges
                        .iter()
                        .take_while(|r| r.start < auto_end)
                        .map(|r| line(r.start)),
                );
            }
        }
        if !marked.is_empty() || !switches.is_empty() {
            system.retain(|word, ranges| {
                ranges.retain(|r| {
                    let n = switches.partition_point(|&(at, _)| at <= r.start);
                    let vietnamese = match n {
                        0 => default_vi || marked.contains(&line(r.start)),
                        _ => switches[n - 1].1,
                    };
                    if vietnamese {
                        vi.entry(word.clone()).or_default().push(r.clone());
                        false
                    } else {
                        true
                    }
                });
                !ranges.is_empty()
            });
        }
    }
    [(Dictionary::System, system), (Dictionary::Vietnamese, vi)]
}

pub async fn check(
    language: Dictionary,
    words: &Words,
    cx: &mut gpui::AsyncApp,
) -> Result<Corrections> {
    if words.is_empty() {
        return Ok(Corrections::new());
    }
    let mut normalized: Vec<String> = words.keys().map(|word| word.nfc().collect()).collect();
    normalized.sort_unstable();
    normalized.dedup();
    let result = query(language, normalized, cx).await?;
    Ok(words
        .keys()
        .filter_map(|word| {
            let key = word.nfc().collect::<String>();
            Some((word.clone(), result.get(&key)?.clone()))
        })
        .collect())
}

async fn query(
    language: Dictionary,
    words: Vec<String>,
    cx: &mut gpui::AsyncApp,
) -> Result<Corrections> {
    #[cfg(target_os = "macos")]
    {
        // AppKit stays on the main thread. Yield between small batches.
        let mut found = Corrections::new();
        let Some(dictionary) = native::dictionary(language) else {
            return Ok(found);
        };
        for batch in words.chunks(24) {
            native::check(&dictionary, batch, &mut found);
            cx.background_executor()
                .timer(std::time::Duration::from_millis(2))
                .await;
        }
        Ok(found)
    }
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        use gpui::AppContext;
        cx.background_spawn(async move {
            let mut found = Corrections::new();
            native::check(language, &words, &mut found)?;
            Ok(found)
        })
        .await
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (language, words, cx);
        Ok(Corrections::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_languages_and_source_ranges_are_independent_of_the_ui() {
        let text = "Hello there!\nĐu\u{31b}o\u{31b}\u{300}ng về nhà\nMore text";
        let [(_, system), (_, vi)] = requests(text, &[], None);
        assert_eq!(system.len(), 4);
        assert_eq!(vi.len(), 3);
        assert!(vi.keys().any(|w| w.nfc().eq("Đường".chars())));
        for (word, ranges) in system.iter().chain(&vi) {
            assert_eq!(&text[ranges[0].clone()], word);
        }
        for directive in [
            r"\babelprovide[import,main]{vietnamese}",
            r"\usepackage[english,vietnamese]{babel}",
            r"\usepackage[main=vietnamese,english]{babel}",
            r"\setmainlanguage{vietnamese}",
            r"\setdefaultlanguage{vietnamese}",
            r"\selectlanguage{ vietnamese }",
        ] {
            // No diacritics: only the directive can select Vietnamese.
            let [(_, system), (_, vi)] = requests(&format!("{directive}\nMai An"), &[], None);
            assert!(system.is_empty(), "{directive}");
            assert_eq!(vi.len(), 2, "{directive}");
        }
        assert!(requests("% Tiếng Việt\nHello", &[], None)[1].1.is_empty());
    }

    #[test]
    fn chapters_inherit_vietnamese_and_respect_language_switches() {
        let main = r"\babelprovide[import,main]{vietnamese}
\begin{document}
Main text \input{chapter}";
        let text = r"Mai % \selectlanguage{english}
Mai \selectlanguage{english} Mai \selectlanguage{vietnamese} Mai";
        let [(_, system), (_, vi)] = requests(text, &[], Some(main));
        assert_eq!(system.len(), 1);
        assert_eq!(vi.len(), 1);
        let offsets: Vec<_> = text.match_indices("Mai").map(|(i, _)| i..i + 3).collect();
        assert_eq!(system["Mai"], offsets[2..3]);
        assert_eq!(
            vi["Mai"],
            [offsets[0].clone(), offsets[1].clone(), offsets[3].clone()]
        );
        let commented =
            "% \\usepackage[vietnamese]{babel}\n\\begin{document}\n\\selectlanguage{vietnamese}";
        assert!(requests("Mai", &[], Some(commented))[1].1.is_empty());
        assert_eq!(requests("Mai", &[], Some(main))[1].1["Mai"], [0..3]);
        let [(_, system), (_, vi)] =
            requests(r"Hello \selectlanguage{vietnamese} Tiếng Việt", &[], None);
        assert_eq!(system.keys().collect::<Vec<_>>(), ["Hello"]);
        assert_eq!(vi.len(), 2);
    }

    #[test]
    fn short_vietnamese_lines_keep_their_own_dictionary_and_offsets() {
        for line in ["Tôi đang đi", "Xin chào", "Văn chương", "CĂN NHÀ"] {
            for phrase in [line.to_owned(), line.nfd().collect()] {
                let text = format!("Café and tea\n{phrase}\nEnglish prose");
                let [(_, system), (_, vi)] = requests(&text, &[], None);
                assert_eq!(system.len(), 5);
                assert_eq!(vi.len(), line.split_whitespace().count());
                for (word, ranges) in vi {
                    assert_eq!(&text[ranges[0].clone()], word);
                }
            }
        }
        let [(_, system), (_, vi)] = requests(
            "\\hypersetup{linkcolor=blue}\n\\begin{table}[htbp]\n\\begin{tabular}{lrrr} Name",
            &[],
            None,
        );
        assert!(vi.is_empty());
        assert_eq!(system.keys().collect::<Vec<_>>(), ["Name"]);
    }
    #[test]
    fn only_prose_is_submitted_and_ranges_are_utf8() {
        let text = r"📜 Tiếng Việt \textbf{nghiên cứu} \cite[see]{doNotCheck} \ref{fig:hidden}
$spurious$ \includegraphics[width=\linewidth]{unsafe/path.png}
\begin{verbatim}hidden\end{verbatim}
\href{https://hidden.example}{Visible} % ignored
Việt";
        let syntax = crate::latex::Syntax::new(crate::project::Kind::Tex, text.to_owned());
        let words = prose(&crate::latex::code_only(text), &syntax.math);
        assert_eq!(words.len(), 5, "{words:?}");
        for word in ["Tiếng", "Việt", "nghiên", "cứu", "Visible"] {
            for range in &words[word] {
                assert_eq!(&text[range.clone()], word);
            }
        }
        assert_eq!(words["Việt"].len(), 2);
    }
}
