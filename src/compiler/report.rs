use super::*;
use regex::Regex;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::LazyLock};

/// The TeX file is part of the identity, even for roots with the same basename.
/// Generated PDF and SyncTeX must not invalidate their own build.
pub fn source_stamp(root: &Path, tex: &str, pdf: &str) -> Result<[u8; 32]> {
    input_stamp(root, tex, pdf, None)
}

pub(super) fn input_stamp(
    root: &Path,
    tex: &str,
    pdf: &str,
    buffers: Option<&crate::bibliography::Files>,
) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    hash.update(tex);
    let sync = Path::new(pdf).with_extension("synctex.gz");
    for entry in project::walk(root) {
        let entry = entry?;
        let rel = entry.path().strip_prefix(root)?;
        if !entry.file_type().is_file() || rel == Path::new(pdf) || rel == sync {
            continue;
        }
        hash.update([0]);
        hash.update(rel.as_os_str().as_encoded_bytes());
        // A draft reads these bytes from a frozen editor snapshot. An
        // autosave may replace the underlying inode during compilation.
        // Keep the path in the stamp so removal or a rename still matters.
        if let Some(text) = rel.to_str().and_then(|key| buffers?.get(key)) {
            hash.update([1]);
            hash.update(Sha256::digest(text.as_bytes()));
            continue;
        }
        let meta = entry.metadata()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            for value in [
                meta.ino(),
                meta.len(),
                meta.mtime() as u64,
                meta.mtime_nsec() as u64,
                meta.ctime() as u64,
                meta.ctime_nsec() as u64,
            ] {
                hash.update(value.to_le_bytes());
            }
        }
        #[cfg(windows)]
        {
            use std::time::UNIX_EPOCH;
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .unwrap_or_default();
            hash.update(meta.len().to_le_bytes());
            hash.update(modified.as_secs().to_le_bytes());
            hash.update(modified.subsec_nanos().to_le_bytes());
        }
    }
    Ok(hash.finalize().into())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Diagnostic {
    pub severity: &'static str,
    pub file: Option<String>,
    pub line: Option<usize>,
    pub message: String,
    pub context: String,
}

fn limited(line: &str, n: usize) -> String {
    line[..line.floor_char_boundary(n)].to_owned()
}

// Tectonic appends these summaries after the actual TeX error. The raw
// compiler log keeps them, but they aren't additional problems to repair.
fn failure_summary(text: &str) -> bool {
    text.starts_with("Error: Tectonic (")
        || text.starts_with("Error: pdfLaTeX (ReTeX)")
        || text.starts_with("Error: LuaLaTeX (ReTeX)")
        || text.starts_with("error: the build failed: ")
        || text.starts_with("error: something bad happened inside XeTeX,")
        || text.starts_with("error: the XeTeX engine had an unrecoverable error")
        || text.starts_with("caused by: halted on potentially-recoverable error")
}

pub fn diagnostics(lines: &[String], main: &str, files: &[project::Entry]) -> Vec<Diagnostic> {
    static LOCATION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)^(?:(?:warning|error|caused by):\s*)?(.+\.(?:tex|ltx|bib|sty|cls|bst|tikz)):(\d+)(?::|$)").unwrap()
    });
    static INPUT_LOCATION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(?:error|warning):\s*(.+?):(\d+)(?::|$)").unwrap());
    static BOX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(?:over|under)full\s+\\[hv]box\b").unwrap());
    static BOX_LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(?:at|on)(?: input)? lines?\s+(\d+)").unwrap());
    static LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:l\.|on input line )(\d+)\b").unwrap());
    // TeX can report the literal argument of \input, omitting ".tex".
    // Resolve only known files, relative to the main file or project root.
    let sources = std::cell::LazyCell::new(|| {
        files
            .iter()
            .filter(|f| f.kind.is_text())
            .map(|f| (Path::new(&f.rel), f.rel.as_str()))
            .collect::<HashMap<_, _>>()
    });
    let root = Path::new("");
    let parent = Path::new(main).parent().unwrap_or(root);
    let resolve = |file: &str| {
        [parent, root].into_iter().find_map(|dir| {
            let path = project::source_reference(dir, file)?;
            sources
                .get(path.as_path())
                .or_else(|| {
                    let mut name = path.into_os_string();
                    name.push(".tex");
                    sources.get(Path::new(&name))
                })
                .copied()
        })
    };
    let mut seen = HashMap::<_, usize>::new();
    let mut located = HashMap::new();
    let mut tex_errors = Vec::new();
    let mut glyphs = glyphs::Warnings::default();
    let key = |line: usize, message: &str| {
        (
            line,
            message.trim().trim_end_matches('.').to_ascii_lowercase(),
        )
    };
    let mut result: Vec<Diagnostic> = Vec::new();
    // Ignore errors from the offline pass if Tectonic retried with package fetching.
    let start = lines.iter().rposition(|line| line == RETRY).unwrap_or(0);
    for (i, line) in lines.iter().enumerate().skip(start) {
        let text = line.trim();
        let lower = text.to_ascii_lowercase();
        // The final exit status can quote the first "file:line" verbatim.
        // It must never replace the real location or inherit its snippet.
        let loc = if failure_summary(text) {
            None
        } else {
            LOCATION
                .captures(text)
                .or_else(|| INPUT_LOCATION.captures(text))
        };
        let path = loc.as_ref().and_then(|m| {
            let name = m.get(1)?.as_str();
            Some(resolve(name).unwrap_or_else(|| name.trim_start_matches("./")))
        });
        let line_number = loc.as_ref().and_then(|m| m[2].parse().ok());
        let location_only = loc.as_ref().is_some_and(|m| m[0].len() == text.len());
        // Tectonic sometimes prints a location and a missing character on
        // separate stderr lines. Stdout can be interleaved between them.
        // Do not consume unrelated warnings that only contain a location.
        let detail = if location_only && text.starts_with("warning:") {
            lines[i + 1..]
                .iter()
                .take(12)
                .map(|line| line.trim())
                .take_while(|s| !s.starts_with("warning:") && !s.starts_with("error:"))
                .find(|s| s.starts_with("Missing character:"))
                .unwrap_or(text)
        } else {
            text
        };
        if glyphs.record(detail, path.zip(line_number)) {
            continue;
        }
        let is_box = BOX.is_match(text);
        let warning = lower.starts_with("warning:")
            || lower.starts_with("latex warning:")
            || lower.starts_with("package warning:")
            || lower.starts_with("package ") && lower.contains(" warning:");
        if !(is_box
            || warning
            || loc.is_some()
            || lower.starts_with("error:")
            || lower.starts_with("! ")
            || lower.starts_with("caused by:"))
        {
            continue;
        }
        let file = path.map(str::to_owned);
        // Tectonic writes to two pipes. A stderr summary can arrive between
        // the TeX message and "l.N" printed on stdout.
        let nearby = lines[i + 1..]
            .iter()
            .take(12)
            .map(|s| s.trim_end())
            .take_while(|s| !s.starts_with("! "))
            .filter(|s| !failure_summary(s) && !s.starts_with("error:") && !s.starts_with("Error:"))
            .take(4)
            .collect::<Vec<_>>();
        let number = line_number.or_else(|| {
            if is_box {
                return BOX_LINE.captures(text).and_then(|m| m[1].parse().ok());
            }
            nearby
                .iter()
                .find_map(|s| LINE.captures(s.trim()).and_then(|m| m[1].parse().ok()))
        });
        let snippet = nearby
            .iter()
            .map(|l| limited(l, 160))
            .collect::<Vec<_>>()
            .join("\n")
            .trim_end()
            .to_owned();
        if let Some(&idx) = seen.get(&(text, number)) {
            let prior = &mut result[idx].context;
            if !snippet.is_empty() && !prior.contains(&snippet) && prior.len() < 2400 {
                if !prior.is_empty() {
                    prior.push('\n');
                }
                prior.push_str(&snippet);
            }
            continue;
        }
        seen.insert((text, number), result.len());
        if !is_box
            && !warning
            && let Some(line) = number
        {
            if let Some(prefix) = loc.as_ref() {
                located.insert(key(line, &text[prefix[0].len()..]), result.len());
            } else if let Some(problem) = text.strip_prefix("! ") {
                tex_errors.push((key(line, problem), result.len()));
            }
        }
        let mut message = limited(text, 800);
        if let (Some(name), Some(path)) = (loc.as_ref().and_then(|m| m.get(1)), &file)
            && name.as_str() != path
            && name.end() <= message.len()
        {
            message.replace_range(name.range(), path);
            message.truncate(message.floor_char_boundary(800));
        }
        result.push(Diagnostic {
            severity: if is_box {
                "box"
            } else if warning {
                "warning"
            } else {
                "error"
            },
            file,
            line: number,
            message,
            context: snippet,
        });
    }
    // stdout ("! ...", "l.3 ...") and stderr ("error: main.tex:3: ...")
    // can arrive in either order. Keep the exact path and the source snippet.
    for (problem, index) in tex_errors {
        if let Some(&target) = located.get(&problem) {
            result[target].context = std::mem::take(&mut result[index].context);
            result[index].message.clear();
        }
    }
    glyphs.append(&mut result);
    let has_cause = result
        .iter()
        .any(|d| d.severity == "error" && !d.message.is_empty() && !failure_summary(&d.message));
    result.retain(|d| !d.message.is_empty() && !(has_cause && failure_summary(&d.message)));
    result
}

#[derive(Clone)]
pub struct Report {
    pub id: u64,
    pub tex: String,
    pub elapsed: Duration,
    pub issues: Vec<Diagnostic>,
    pub pdf: Option<String>,
    pub stamp: Option<[u8; 32]>,
}

impl Report {
    pub fn details(&self, with_issues: bool) -> serde_json::Value {
        let errors = self.issues.iter().filter(|d| d.severity == "error").count();
        let mut value = json!({
            "build_id": self.id,
            "main": self.tex,
            "success": self.pdf.is_some(),
            "pdf": self.pdf,
            "elapsed_ms": self.elapsed.as_millis(),
            "errors": errors,
            "warnings": self.issues.len()-errors
        });
        if with_issues {
            let mut sorted = self.issues.iter().collect::<Vec<_>>();
            sorted.sort_by_key(|d| d.severity != "error");
            let mut remaining = 8_192;
            let mut issues = Vec::new();
            for issue in sorted.into_iter().take(40) {
                let issue = json!(issue);
                let size = issue.to_string().len() + 1;
                if size > remaining {
                    break;
                }
                remaining -= size;
                issues.push(issue);
            }
            value["omitted"] = json!(self.issues.len() - issues.len());
            value["diagnostics"] = json!(issues);
        }
        value
    }
    pub fn current(&self, root: &Path) -> Result<bool> {
        let Some(stamp) = self.stamp else {
            return Ok(false);
        };
        let stem = Path::new(&self.tex)
            .file_stem()
            .context("Missing main filename")?
            .to_string_lossy();
        Ok(source_stamp(root, &self.tex, &format!("{stem}.pdf"))? == stamp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_reports_keep_source_location_and_repeated_context() {
        let lines = [
            r"Overfull \hbox (10.0pt too wide) in paragraph at lines 15--18",
            r"warning: part.tex:8: Underfull \vbox (badness 10000)",
            r"error: x.tex:3: Invalid command",
            "first context",
            "one",
            "two",
            "three",
            r"error: x.tex:3: Invalid command",
            "second context",
        ]
        .map(String::from);
        let items = diagnostics(&lines, "main.tex", &[]);
        assert_eq!(items.len(), 3);
        assert_eq!((items[0].severity, items[0].line), ("box", Some(15)));
        assert_eq!(
            (items[1].severity, items[1].file.as_deref(), items[1].line),
            ("box", Some("part.tex"), Some(8))
        );
        assert!(items[2].context.contains("first context"));
        assert!(items[2].context.contains("second context"));
    }

    #[test]
    fn diagnostics_keep_paths_lines_and_context_in_last_attempt() {
        let log = [
            "error: old message before retry",
            RETRY,
            "warning: ./chapter one.tex:9: warning",
            "warning: ./chapter one.tex:9: warning",
            "error: chapters/một.tex:17: undefined control sequence",
            "! Undefined control sequence.",
            r"l.17 \oops",
        ]
        .map(String::from);
        let d = diagnostics(&log, "", &[]);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].severity, "warning");
        assert_eq!(d[0].file.as_deref(), Some("chapter one.tex"));
        assert_eq!(d[0].line, Some(9));
        assert_eq!(d[1].file.as_deref(), Some("chapters/một.tex"));
        assert!(d[1].context.contains(r"\oops"));
        assert_eq!(d[1].line, Some(17));
    }

    #[test]
    fn tectonic_reports_one_cause_per_source_error() {
        let lines = [
            "! Undefined control sequence.",
            r"l.3 \badprismcommand",
            "",
            "error: main.tex:3: Undefined control sequence",
            "error: something bad happened inside XeTeX, but no output was logged",
            "error: the XeTeX engine had an unrecoverable error",
            "caused by: halted on potentially-recoverable error as specified",
            "Error: Tectonic (exit status: 1) · ! Undefined control sequence.",
        ]
        .map(String::from);
        let issues = diagnostics(&lines, "", &[]);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].file.as_deref(), Some("main.tex"));
        assert_eq!(issues[0].line, Some(3));
        assert_eq!(issues[0].context, r"l.3 \badprismcommand");
        let interleaved = [
            "! Undefined control sequence.",
            "error: main.tex:3: Undefined control sequence",
            "error: the XeTeX engine had an unrecoverable error",
            r"l.3 \badprismcommand",
            "Error: Tectonic (exit status: 1) · error: main.tex:3: Undefined control sequence",
        ]
        .map(String::from);
        assert_eq!(diagnostics(&interleaved, "", &[]), issues);
        // Engine failures without a source diagnostic must remain visible.
        assert!(!diagnostics(&lines[5..], "", &[]).is_empty());
        let other = [
            "error: one.tex:3: Invalid character",
            "error: two.tex:3: Invalid character",
            "error: two.tex:4: Invalid character",
        ]
        .map(String::from);
        assert_eq!(diagnostics(&other, "", &[]).len(), 3);
    }

    #[test]
    fn stamps_track_dependencies_and_ignore_compiler_outputs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let stamp = || source_stamp(dir.path(), "main.tex", "main.pdf");
        fs::write(dir.path().join("main.tex"), "source")?;
        fs::write(dir.path().join("chapter.tex"), "one")?;
        let original = stamp()?;
        fs::write(dir.path().join("main.pdf"), "ignored")?;
        fs::write(dir.path().join("main.synctex.gz"), "ignored")?;
        assert_eq!(stamp()?, original);
        fs::write(dir.path().join("chapter.tex"), "different")?;
        assert_ne!(stamp()?, original);
        let before = stamp()?;
        fs::write(dir.path().join("points.dat"), "2,3")?;
        assert_ne!(stamp()?, before);
        Ok(())
    }
}
