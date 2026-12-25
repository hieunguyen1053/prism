//! Local bibliography records. Keep the original BibTeX bytes for import,
//! including escaped characters, nested braces and unrecognized fields.
pub mod doi;
use crate::{
    project::{self, Entry, Kind},
    storage::Store,
    zotero,
};
use anyhow::{Context as _, Result, ensure};
use regex::Regex;
use std::{collections::BTreeMap, ops::Range, path::Path, sync::LazyLock};

#[derive(Debug, Clone)]
pub struct Record {
    pub key: String,
    pub key_range: Range<usize>,
    pub title: String,
    pub author: String,
    pub year: String,
    pub raw: String,
    pub origin: String,
    pub zotero: bool,
    search: String,
}

// Top-level fields may contain commas in quoted strings or nested TeX.
pub fn field_ranges(entry: &str) -> Vec<(&str, Range<usize>)> {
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
                    fields.push((key.trim(), start + pad..start + value.len() - pad));
                }
                from = i + 1;
            }
            _ => {}
        }
    }
    fields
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
        let Some(end) = zotero::entry_end(tail) else {
            continue;
        };
        pos = head.start() + end;
        let raw = &tail[..end];
        let Some(key) = zotero::citekey(raw) else {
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
        let search = format!("{key} {title} {author} {year}").to_lowercase();
        let key_end = head.start() + raw.split_once(',').unwrap().0.trim_end().len();
        out.push(Record {
            key_range: key_end - key.len()..key_end,
            key: key.into(),
            title,
            author,
            year,
            raw: raw.into(),
            origin: path.into(),
            zotero,
            search,
        });
    }
    out
}

impl Record {
    pub fn matches(&self, query: &str) -> bool {
        query.split_whitespace().all(|s| self.search.contains(s))
    }
}

pub fn synced(store: &Store, root: &Path, user: &str) -> Result<Vec<zotero::Synced>> {
    let prefix = format!("collection:{}:{user}:", root.display());
    let mut stmt = store
        .db
        .prepare("SELECT data FROM state WHERE substr(key,1,length(?1))=?1 ORDER BY key")?;
    let rows = stmt.query_map([prefix], |row| row.get::<_, Vec<u8>>(0))?;
    rows.map(|r| Ok(serde_json::from_slice(&r?)?)).collect()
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

pub fn catalog(bibs: &Files, collections: &[zotero::Synced]) -> Vec<Record> {
    let mut entries = bibs
        .iter()
        .flat_map(|(path, text)| records(path, text, false))
        .collect::<Vec<_>>();
    let mut known = entries
        .iter()
        .map(|e| e.key.clone())
        .collect::<std::collections::HashSet<_>>();
    for c in collections {
        for entry in c.entries.values() {
            for item in records(&format!("Zotero · {}", c.name), entry, true) {
                if known.insert(item.key.clone()) {
                    entries.push(item);
                }
            }
        }
    }
    entries
}

/// Return only the current comma-separated key, preserving the rest of the command.
pub fn cite_slot(text: &str, at: usize) -> Option<Range<usize>> {
    static CITE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\[A-Za-z]*[cC]ite[A-Za-z]*\*?(?:\s*\[[^\]]*\])*\s*\{").unwrap()
    });
    let before = text.get(..at)?;
    let cmd = CITE.find_iter(before).last()?;
    if before[cmd.end()..].contains(['{', '}']) {
        return None;
    }
    let left = before[cmd.end()..]
        .rfind(',')
        .map_or(cmd.end(), |i| cmd.end() + i + 1);
    let end = at
        + text[at..]
            .find([',', '}', '{', '\n'])
            .unwrap_or(text.len() - at);
    let slot = &text[left..end];
    let start = end - slot.trim_start().len();
    Some(start..(left + slot.trim_end().len()).max(start))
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
        bibs.contains_key(chosen) || (bibs.is_empty() && chosen == "references.bib"),
        "Unknown bibliography."
    );
    if entry.origin == doi::SOURCE {
        return doi::Existing::new(catalog(bibs, &[])).check(entry);
    }
    ensure!(
        !catalog(bibs, &[]).iter().any(|e| e.key == entry.key),
        "Citation key {} already exists.",
        entry.key
    );
    Ok(())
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
    #[test]
    fn scoped_collections_and_open_bibs() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let store = Store::at(root.join("home"))?;
        let c = zotero::Synced {
            entries: BTreeMap::from([("ID".into(), "@book{abc,title={Paper}}".into())]),
            ..Default::default()
        };
        store.set(&format!("collection:{}:42:sample", root.display()), &c)?;
        assert!(synced(&store, root, "4")?.is_empty());
        assert_eq!(synced(&store, root, "42")?.len(), 1);
        let bibs = Files::from([("a.bib".into(), "@book{abc,title={Changed}}".to_string())]);
        let entries = catalog(&bibs, &[c]);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "Changed");
        Ok(())
    }
}
