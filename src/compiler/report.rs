use super::*;
use regex::Regex;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, sync::LazyLock};

/// The TeX file is part of the identity, even for roots with the same basename.
/// Generated PDF and SyncTeX must not invalidate their own build.
pub fn source_stamp(root: &Path, tex: &str, pdf: &str) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    hash.update(tex);
    let sync = Path::new(pdf).with_extension("synctex.gz");
    for entry in project::walk(root) {
        let entry = entry?;
        let rel = entry.path().strip_prefix(root)?;
        if !entry.file_type().is_file() || rel == Path::new(pdf) || rel == sync {
            continue;
        }
        let meta = entry.metadata()?;
        hash.update([0]);
        hash.update(rel.as_os_str().as_encoded_bytes());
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

pub fn diagnostics(lines: &[String]) -> Vec<Diagnostic> {
    static LOCATION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)^(?:(?:warning|error|caused by):\s*)?(.+\.(?:tex|ltx|bib|sty|cls|bst|tikz)):(\d+)(?::|$)").unwrap()
    });
    static LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:l\.|on input line )(\d+)\b").unwrap());
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    // Ignore errors from the offline pass if Tectonic retried with package fetching.
    let start = lines.iter().rposition(|line| line == RETRY).unwrap_or(0);
    for (i, line) in lines.iter().enumerate().skip(start) {
        let text = line.trim();
        let lower = text.to_ascii_lowercase();
        let loc = LOCATION.captures(text);
        let warning = lower.starts_with("warning:")
            || lower.starts_with("latex warning:")
            || lower.starts_with("package warning:")
            || lower.starts_with("package ") && lower.contains(" warning:");
        if !(warning
            || loc.is_some()
            || lower.starts_with("error:")
            || lower.starts_with("! ")
            || lower.starts_with("caused by:"))
        {
            continue;
        }
        if !seen.insert(text) {
            continue;
        }
        let file = loc
            .as_ref()
            .map(|m| m[1].trim_start_matches("./").to_owned());
        let nearby = &lines[i + 1..(i + 5).min(lines.len())];
        let number = loc.as_ref().and_then(|m| m[2].parse().ok()).or_else(|| {
            nearby
                .iter()
                .find_map(|s| LINE.captures(s.trim()).and_then(|m| m[1].parse().ok()))
        });
        result.push(Diagnostic {
            severity: if warning { "warning" } else { "error" },
            file,
            line: number,
            message: limited(text, 800),
            context: nearby
                .iter()
                .map(|l| limited(l, 160))
                .collect::<Vec<_>>()
                .join("\n"),
        });
    }
    result
}

#[derive(Clone)]
pub struct Artifact {
    pub name: String,
    pub data: Arc<Vec<u8>>,
    pub stamp: [u8; 32],
}

#[derive(Clone)]
pub struct Report {
    pub id: u64,
    pub tex: String,
    pub elapsed: Duration,
    pub issues: Vec<Diagnostic>,
    pub artifact: Option<Artifact>,
}

impl Report {
    pub fn summary(&self, with_issues: bool) -> String {
        self.details(with_issues).to_string()
    }

    pub fn details(&self, with_issues: bool) -> serde_json::Value {
        let errors = self.issues.iter().filter(|d| d.severity == "error").count();
        let mut value = json!({
            "build_id": self.id,
            "main": self.tex,
            "success": self.artifact.is_some(),
            "pdf": self.artifact.as_ref().map(|pdf| &pdf.name),
            "elapsed_ms": self.elapsed.as_millis(),
            "errors": errors,
            "warnings": self.issues.len()-errors
        });
        if with_issues {
            let mut sorted = self.issues.iter().collect::<Vec<_>>();
            sorted.sort_by_key(|d| d.severity != "error");
            value["diagnostics"] = json!(sorted.iter().take(40).collect::<Vec<_>>());
            value["omitted"] = json!(self.issues.len().saturating_sub(40));
        }
        value
    }
    pub fn current(&self, root: &Path) -> Result<bool> {
        let Some(pdf) = &self.artifact else {
            return Ok(false);
        };
        Ok(source_stamp(root, &self.tex, &pdf.name)? == pdf.stamp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let d = diagnostics(&log);
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].severity, "warning");
        assert_eq!(d[0].file.as_deref(), Some("chapter one.tex"));
        assert_eq!(d[0].line, Some(9));
        assert_eq!(d[1].file.as_deref(), Some("chapters/một.tex"));
        assert!(d[1].context.contains(r"\oops"));
        assert_eq!(d[2].line, Some(17));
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
