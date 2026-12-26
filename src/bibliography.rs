//! Local bibliography records. Keep the original BibTeX bytes for import,
//! including escaped characters, nested braces and unrecognized fields.
pub mod doi;
use crate::{
    project::{self, Entry, Kind},
    references::lookup,
    zotero::Links,
};
use anyhow::{Context as _, Result, bail, ensure};
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    path::Path,
    sync::LazyLock,
};

#[derive(Debug, Clone)]
pub struct Record {
    pub key: String,
    pub key_range: Range<usize>,
    pub title: String,
    pub author: String,
    pub year: String,
    pub doi: Option<String>,
    pub raw: String,
    pub origin: String,
    pub zotero: bool,
    search: String,
}

fn citekey(bib: &str) -> Option<&str> {
    let (kind, body) = bib.trim_start().strip_prefix('@')?.split_once(['{', '('])?;
    if matches!(
        kind.trim().to_ascii_lowercase().as_str(),
        "string" | "comment" | "preamble"
    ) {
        return None;
    }
    let key = body.split_once(',')?.0.trim();
    (!key.is_empty() && !key.contains(['{', '}', '\n'])).then_some(key)
}

/// Locate an entire entry without consuming a following comment or a manual
/// reference. Braces inside quoted and nested field values are common in TeX.
fn entry_end(bib: &str) -> Option<usize> {
    let start = bib.find(['{', '('])?;
    let parens = bib.as_bytes()[start] == b'(';
    let mut braces = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in bib.char_indices().skip_while(|(n, _)| *n <= start) {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '"' if braces == 0 => quoted = !quoted,
            '{' => braces += 1,
            '}' if braces > 0 => braces -= 1,
            '}' if !parens && !quoted => return Some(i + 1),
            ')' if parens && !quoted && braces == 0 => return Some(i + 1),
            _ => {}
        }
    }
    None
}

// Top-level fields may contain commas in quoted strings or nested TeX.
fn entry_fields(entry: &str) -> Vec<(&str, Range<usize>, Range<usize>)> {
    let Some((_, body)) = entry.split_once(',') else {
        return vec![];
    };
    let base = entry.len() - body.len();
    let body = &body[..body.len().saturating_sub(1)];
    let mut fields = Vec::new();
    let (mut braces, mut quoted, mut escaped, mut from) = (0usize, false, false, 0usize);
    for (i, c) in body
        .char_indices()
        .chain(std::iter::once((body.len(), ',')))
    {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '"' if braces == 0 => quoted = !quoted,
            '{' => braces += 1,
            '}' => braces = braces.saturating_sub(1),
            ',' if !quoted && braces == 0 => {
                if let Some((key, value)) = body[from..i].split_once('=') {
                    let start = base + i - value.trim_start().len();
                    let value = value.trim();
                    let grouped = value.len() >= 2
                        && ((value.starts_with('"') && value.ends_with('"'))
                            || (value.starts_with('{') && value.ends_with('}')));
                    let pad = usize::from(grouped);
                    fields.push((
                        key.trim(),
                        start + pad..start + value.len() - pad,
                        base + from - 1..base + i,
                    ));
                }
                from = i + 1;
            }
            _ => {}
        }
    }
    fields
}

pub fn field_ranges(entry: &str) -> Vec<(&str, Range<usize>)> {
    entry_fields(entry)
        .into_iter()
        .map(|(key, value, _)| (key, value))
        .collect()
}

/// An API key may grant more than bibliographic access. Zotero exporters
/// can include child notes, extra fields and attachment paths in BibTeX.
pub fn citation_export(entry: &str) -> String {
    let mut safe = entry.to_owned();
    for (key, _, span) in entry_fields(entry).into_iter().rev() {
        if matches!(
            key.to_ascii_lowercase().as_str(),
            "note"
                | "notes"
                | "annote"
                | "annotation"
                | "file"
                | "attachment"
                | "attachments"
                | "extra"
        ) {
            safe.replace_range(span, "");
        }
    }
    safe
}

pub fn fields(entry: &str) -> BTreeMap<String, String> {
    field_ranges(entry)
        .into_iter()
        .map(|(name, range)| {
            (
                name.to_ascii_lowercase(),
                entry[range]
                    .replace(['{', '}'], "")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        })
        .collect()
}

pub fn records(path: &str, source: &str, zotero: bool) -> Vec<Record> {
    static HEADER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)%[^\n]*|@[A-Za-z]+\s*[\{\(]").unwrap());
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(head) = HEADER.find_at(source, pos) {
        pos = head.end();
        if head.as_str().starts_with('%') {
            continue;
        }
        let tail = &source[head.start()..];
        let Some(end) = entry_end(tail) else {
            continue;
        };
        pos = head.start() + end;
        let raw = &tail[..end];
        let Some(key) = citekey(raw) else {
            continue;
        };
        if key.contains(['\\', '%', '#']) || key.chars().any(char::is_whitespace) {
            continue;
        }
        let mut fields = fields(raw);
        let title = fields.remove("title").unwrap_or_default();
        let author = fields
            .remove("author")
            .or_else(|| fields.remove("editor"))
            .unwrap_or_default();
        let year = fields
            .remove("year")
            .or_else(|| fields.remove("date"))
            .unwrap_or_default();
        let doi = fields.get("doi").and_then(|v| doi::field_id(v));
        let journal = fields
            .get("journal")
            .or_else(|| fields.get("journaltitle"))
            .map_or("", String::as_str);
        let search = format!(
            "{key} {title} {author} {year} {journal} {}",
            doi.as_deref().unwrap_or("")
        )
        .to_lowercase();
        let key_end = head.start() + raw.split_once(',').unwrap().0.trim_end().len();
        out.push(Record {
            key_range: key_end - key.len()..key_end,
            key: key.into(),
            title,
            author,
            year,
            doi,
            raw: raw.into(),
            origin: path.into(),
            zotero,
            search,
        });
    }
    out
}

impl Record {
    pub fn same_paper(&self, other: &Self) -> bool {
        if let (Some(a), Some(b)) = (&self.doi, &other.doi) {
            return a == b;
        }
        self.key == other.key
            && (self.raw == other.raw
                || (!self.title.is_empty()
                    && self.title.to_lowercase() == other.title.to_lowercase()
                    && (self.year.is_empty() || other.year.is_empty() || self.year == other.year)
                    && (self.author.is_empty()
                        || other.author.is_empty()
                        || self.author.to_lowercase() == other.author.to_lowercase())))
    }

    pub fn matches(&self, query: &str) -> bool {
        query.split_whitespace().all(|s| self.search.contains(s))
    }
}

pub type Files = BTreeMap<String, String>;
pub fn files(root: &Path, inventory: &[Entry], mut open: Files) -> Result<Files> {
    for file in inventory.iter().filter(|e| e.kind == Kind::Bib) {
        if !open.contains_key(&file.rel) {
            open.insert(file.rel.clone(), project::read(root, &file.rel)?);
        }
    }
    Ok(open)
}

pub fn catalog(bibs: &Files) -> Vec<Record> {
    bibs.iter()
        .flat_map(|(path, text)| records(path, text, false))
        .collect()
}

/// An existing DOI takes precedence over the exporter's generated key.
/// Never point a new citation at an unrelated paper just because its key matches.
pub fn existing<'a>(local: &'a [Record], candidate: &Record) -> Result<Option<&'a Record>> {
    let mut matches = local.iter().filter(|r| r.same_paper(candidate));
    if let Some(found) = matches.next() {
        ensure!(
            matches.next().is_none() && local.iter().filter(|r| r.key == found.key).count() == 1,
            "Ambiguous bibliography entry for {}. Resolve duplicates first.",
            found.key
        );
        return Ok(Some(found));
    }
    if let Some(other) = local.iter().find(|r| r.key == candidate.key) {
        bail!(
            "Citation key {} is already used in {}. Resolve the conflict first.",
            other.key,
            other.origin
        );
    }
    Ok(None)
}

/// The first destination is the automatic target. Prefer an explicit selection,
/// then a bibliography declared by the current document, then lexical order.
pub fn destinations(
    files: &Files,
    links: &Links,
    main: Option<&str>,
    declared: &BTreeSet<String>,
) -> Vec<String> {
    let mut paths = files
        .keys()
        .filter(|p| !links.contains(p))
        .cloned()
        .collect::<Vec<_>>();
    paths.sort_by_key(|path| (Some(path.as_str()) != main, !declared.contains(path)));
    if paths.is_empty() {
        let mut path = "references.bib".to_owned();
        let mut n = 2;
        while files
            .keys()
            .chain(links.0.keys())
            .any(|k| k.eq_ignore_ascii_case(&path))
        {
            path = format!("references-{n}.bib");
            n += 1;
        }
        paths.push(path);
    }
    paths
}

/// Return only the current comma-separated key, preserving the rest of the command.
/// An unfinished group is valid here because this runs during typing.
pub fn cite_slot(text: &str, at: usize) -> Option<Range<usize>> {
    static CITE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\([A-Za-z]+)\*?(?:\s*\[[^\]]*\])*\s*\{\z").unwrap());
    let before = text.get(..at)?;
    let brace = before.rfind('{')?;
    if before[brace + 1..].contains(['}', '\\', '%']) {
        return None;
    }
    // Avoid masking the document during ordinary typing. An unfinished
    // citation must never make the rest of the paragraph a search query.
    let prefix = &before[..=brace];
    let matched = CITE.captures(prefix)?;
    let cmd = matched.get(0)?;
    if lookup::command(&matched[1]) != Some(lookup::KindOfKey::Citation)
        || before.as_bytes()[..cmd.start()]
            .iter()
            .rev()
            .take_while(|&&b| b == b'\\')
            .count()
            % 2
            != 0
        || !crate::latex::code_only(prefix).ends_with(cmd.as_str())
    {
        return None;
    }
    let left = before[cmd.end()..]
        .rfind(',')
        .map_or(cmd.end(), |i| cmd.end() + i + 1);
    if before[left..].trim_start().contains(['\r', '\n']) {
        return None;
    }
    let tail = &text[at..];
    let end = tail
        .find([',', '}', '{', '\r', '\n', '\\', '%'])
        .filter(|&i| {
            tail[i..].starts_with([',', '}']) && !tail[..i].trim_end().contains(char::is_whitespace)
        })
        .map_or(at, |i| at + i);
    let slot = &text[left..end];
    let start = (end - slot.trim_start().len()).min(at);
    Some(start..(left + slot.trim_end().len()).max(start))
}

pub fn citation_text(source: &str, range: &Range<usize>, key: String, inside: bool) -> String {
    if !inside {
        format!("\\cite{{{key}}}")
    } else if source[range.end..].trim_start().starts_with([',', '}']) {
        key
    } else {
        format!("{key}}}")
    }
}

pub fn append(source: &str, entry: &Record) -> String {
    let nl = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut text = source.to_owned();
    if !source.is_empty() {
        if !source.ends_with('\n') {
            text.push_str(nl)
        }
        text.push_str(nl);
    }
    text.push_str(&entry.raw.replace("\r\n", "\n").replace('\n', nl));
    text.push_str(nl);
    text
}

pub fn validate_import(bibs: &Files, chosen: &str, entry: &Record, preview: &Files) -> Result<()> {
    ensure!(
        Kind::from_name(chosen) == Some(Kind::Bib),
        "Choose a BibTeX file."
    );
    ensure!(
        bibs.get(chosen) == preview.get(chosen),
        "Bibliography changed. Reopen the preview."
    );
    ensure!(
        bibs.contains_key(chosen)
            || chosen == "references.bib"
            || chosen
                .strip_prefix("references-")
                .and_then(|p| p.strip_suffix(".bib"))
                .is_some_and(|n| n.parse::<usize>().is_ok()),
        "Unknown bibliography."
    );
    if !entry.zotero && entry.origin == doi::SOURCE {
        return doi::Existing::new(catalog(bibs)).check(entry);
    }
    ensure!(
        existing(&catalog(bibs), entry)?.is_none(),
        "Citation key {} already exists.",
        entry.key
    );
    Ok(())
}

/// Another bibliography may have acquired the same key or DOI while the
/// import preview was open. Recheck the entire project before applying it.
pub fn verify_proposal(files: &Files, proposal: &crate::review::Proposal) -> Result<()> {
    let before = proposal.before.as_deref().unwrap_or("");
    ensure!(
        files.get(&proposal.path) == proposal.before.as_ref(),
        "Bibliography changed. Request a new import."
    );
    let added = proposal
        .after
        .strip_prefix(before)
        .context("Expected a bibliography addition")?;
    let entries = records("", added, true);
    ensure!(
        entries.len() == 1 && append(before, &entries[0]) == proposal.after,
        "Expected a single BibTeX entry."
    );
    validate_import(files, &proposal.path, &entries[0], files)
}

pub fn write_import(root: &Path, chosen: &str, before: Option<&String>, text: &str) -> Result<()> {
    let path = project::project_path(root, chosen)?;
    if let Some(expected) = before {
        ensure!(
            &project::read(root, chosen)? == expected,
            "Bibliography changed before import."
        );
        project::atomic_write(&path, text.as_bytes())
    } else {
        use std::io::Write;
        let mut f =
            tempfile::NamedTempFile::new_in(path.parent().context("Missing project folder")?)?;
        f.write_all(text.as_bytes())?;
        f.persist_noclobber(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn citation_slots_are_code_only() {
        for src in [
            r"% \cite{private",
            r"\\cite{no",
            r"\verb|\cite{no",
            r"\begin{minted}{x} \cite{no",
            r"\ref{no",
            r"\cite{done} text",
            r"\citestyle{no",
            r"\cite{a,% private",
        ] {
            assert!(cite_slot(src, src.len()).is_none(), "{src}");
        }
        for cmd in [
            "cite",
            "citep",
            "citet",
            "parencite",
            "textcite",
            "Citeauthor",
        ] {
            let source = format!(r"\{cmd}*[see][p. 7]{{alpha, Ngô, beta}}");
            let pos = source.find("Ngô").unwrap();
            assert_eq!(&source[cite_slot(&source, pos + 1).unwrap()], "Ngô");
        }
        let source = r"\cite{";
        assert_eq!(
            cite_slot(source, source.len()),
            Some(source.len()..source.len())
        );
        let mut text = String::from(r"\cite{lov private words, more text");
        let range = cite_slot(&text, 9).unwrap();
        assert_eq!(&text[range.clone()], "lov");
        let key = citation_text(&text, &range, "lovelace".into(), true);
        text.replace_range(range, &key);
        assert_eq!(text, r"\cite{lovelace} private words, more text");
        let continued = "\\cite{unfinished\nnew paragraph";
        assert!(cite_slot(continued, continued.len()).is_none());
    }
    #[test]
    fn destinations_and_duplicate_detection() -> Result<()> {
        use crate::zotero::{Library, Link};
        let mut files = Files::new();
        let mut links = Links::default();
        let declared = BTreeSet::from(["z.bib".to_string()]);
        assert_eq!(
            destinations(&files, &links, None, &declared),
            ["references.bib"]
        );
        files.insert(
            "references.bib".into(),
            "@book{existing,doi={10.1000/Test}}".into(),
        );
        links.0.insert(
            "references.bib".into(),
            Link::new("42".into(), Library::personal("42"), ""),
        );
        assert_eq!(
            destinations(&files, &links, None, &declared),
            ["references-2.bib"]
        );
        files.insert("a.bib".into(), String::new());
        files.insert("z.bib".into(), String::new());
        assert_eq!(
            destinations(&files, &links, None, &declared),
            ["z.bib", "a.bib"]
        );
        assert_eq!(
            destinations(&files, &links, Some("a.bib"), &declared)[0],
            "a.bib"
        );
        let local = catalog(&files);
        let paper = records(
            "test",
            "@book{other,doi={https://doi.org/10.1000/test}}",
            true,
        )
        .remove(0);
        assert_eq!(existing(&local, &paper)?.unwrap().key, "existing");
        let clash = records("test", "@book{existing,doi={10.1000/other}}", true).remove(0);
        assert!(existing(&local, &clash).is_err());
        Ok(())
    }
    #[test]
    fn search_fields_multicite_and_import_once() -> Result<()> {
        let raw =
            r#"@article{zzz, title={An {Unrelated}, Long Title}, author="Trần, Hà", year=2026}"#;
        let record = records("test", raw, true).pop().unwrap();
        assert!(record.matches("title trần 2026"));
        assert!(record.matches("unrelated"));
        assert_eq!(record.author, "Trần, Hà");
        let mut text = r"Đọc \cite[see]{alpha, zz , gamma} now".to_string();
        let slot = cite_slot(&text, text.find("zz").unwrap() + 1).unwrap();
        text.replace_range(slot, &record.key);
        assert_eq!(text, r"Đọc \cite[see]{alpha, zzz , gamma} now");
        let source = "% keep\r\n@book{alpha,title={Test}}\r\n";
        let bibs = Files::from([("chosen.bib".into(), source.to_owned())]);
        validate_import(&bibs, "chosen.bib", &record, &bibs)?;
        let added = append(source, &record);
        assert!(added.starts_with(source) && added.ends_with("\r\n"));
        let newer = Files::from([("chosen.bib".into(), added)]);
        assert!(validate_import(&newer, "chosen.bib", &record, &newer).is_err());
        assert!(validate_import(&newer, "chosen.bib", &record, &bibs).is_err());
        Ok(())
    }
}
