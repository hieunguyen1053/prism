//! Preview exact source edits and validate a fresh snapshot before writing.
use super::lookup::{self, Key, KindOfKey};
use super::*;
use crate::bibliography;
use anyhow::{Context as _, Result, bail, ensure};
use std::collections::BTreeMap;

pub struct Buffer {
    pub source: String,
    pub saved: String,
}
pub type Buffers = BTreeMap<String, Buffer>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub kind: KindOfKey,
    pub name: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Site {
    pub range: Range<usize>,
    pub definition: bool,
    pub line: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Edit {
    pub before: String,
    pub after: String,
    pub sites: Vec<Site>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub symbol: Symbol,
    pub replacement: String,
    pub edits: BTreeMap<String, Edit>,
}

fn entries(path: &str, text: &str) -> Vec<(Key, bool)> {
    let mut out = Vec::new();
    if Kind::from_name(path) == Some(Kind::Bib) {
        for r in bibliography::records(path, text, false) {
            let start = r.key_range.end - r.raw.split_once(',').unwrap().0.trim_end().len();
            out.push((
                Key {
                    kind: KindOfKey::Citation,
                    name: r.key,
                    range: r.key_range,
                },
                true,
            ));
            for (field, range) in bibliography::field_ranges(&r.raw) {
                if !matches!(
                    field.to_ascii_lowercase().as_str(),
                    "crossref" | "xref" | "xdata" | "related"
                ) {
                    continue;
                }
                let arg = Arg {
                    name: field,
                    value: &r.raw[range.clone()],
                    range: start + range.start..start + range.end,
                };
                out.extend(
                    lookup::keys(&arg, KindOfKey::Citation)
                        .into_iter()
                        .map(|k| (k, false)),
                );
            }
        }
    } else {
        let code = latex::code_only(text);
        for arg in args(&code) {
            let (kind, definition) = match arg.name {
                "label" => (KindOfKey::Reference, true),
                "bibitem" => (KindOfKey::Citation, true),
                _ => {
                    if let Some(kind) = lookup::command(arg.name) {
                        (kind, false)
                    } else {
                        continue;
                    }
                }
            };
            out.extend(
                lookup::keys(&arg, kind)
                    .into_iter()
                    .map(|k| (k, definition)),
            );
        }
        // Hyperref names its label in an optional argument, outside its displayed text.
        static HYPER: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\\\\|\\hyperref\s*\[([^\[\]\\\s]+)\]").unwrap());
        for offset in HYPER.captures_iter(&code).filter_map(|cap| cap.get(1)) {
            out.push((
                Key {
                    kind: KindOfKey::Reference,
                    name: offset.as_str().into(),
                    range: offset.range(),
                },
                false,
            ));
        }
    }
    out
}

fn valid(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 256
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || ":-._/+".contains(c))
}

pub fn at(path: &str, source: &str, offset: usize) -> Option<Symbol> {
    let (key, _) = entries(path, source).into_iter().find(|(key, _)| {
        key.range.start <= offset && offset <= key.range.end && valid(&key.name)
    })?;
    Some(Symbol {
        kind: key.kind,
        name: key.name,
    })
}

pub fn prepare(root: &Path, open: &Buffers, symbol: &Symbol, replacement: &str) -> Result<Plan> {
    ensure!(
        valid(replacement) && replacement != symbol.name,
        "Use a different key with letters, digits or :-._/+"
    );
    let mut edits = BTreeMap::new();
    let mut definitions = 0usize;
    let mut inventory = project::scan(root)?;
    inventory.retain(|e| matches!(e.kind, Kind::Tex | Kind::Style | Kind::Bib));
    ensure!(
        open.keys().all(|p| inventory.iter().any(|e| &e.rel == p)),
        "A source file was moved or deleted. Reload the project."
    );
    for entry in inventory {
        let path = entry.rel;
        let disk = project::read(root, &path)?;
        let before = if let Some(b) = open.get(&path) {
            ensure!(
                b.saved == disk,
                "{path} changed on disk. Resolve the conflict before renaming."
            );
            b.source.clone()
        } else {
            disk
        };
        let mut sites = Vec::new();
        for (key, definition) in entries(&path, &before) {
            if key.kind != symbol.kind {
                continue;
            }
            ensure!(
                key.name != replacement,
                "{replacement} is already used in {path}."
            );
            if key.name != symbol.name {
                continue;
            }
            ensure!(
                before.get(key.range.clone()) == Some(&symbol.name),
                "Cannot safely change a computed key in {path}."
            );
            definitions += usize::from(definition);
            sites.push(Site {
                line: 0,
                definition,
                range: key.range,
            })
        }
        if sites.is_empty() {
            continue;
        }
        sites.sort_by_key(|s| s.range.start);
        let mut after = String::new();
        let (mut cursor, mut line) = (0, 1);
        for site in &mut sites {
            ensure!(
                site.range.start >= cursor,
                "Overlapping references in {path}."
            );
            let prefix = &before[cursor..site.range.start];
            line += prefix.bytes().filter(|b| *b == b'\n').count();
            site.line = line;
            after.push_str(prefix);
            after.push_str(replacement);
            cursor = site.range.end
        }
        after.push_str(&before[cursor..]);
        edits.insert(
            path,
            Edit {
                before,
                after,
                sites,
            },
        );
    }
    ensure!(definitions > 0, "No definition found for {}.", symbol.name);
    ensure!(
        definitions == 1,
        "Multiple definitions for {}. Resolve them before renaming.",
        symbol.name
    );
    Ok(Plan {
        symbol: symbol.clone(),
        replacement: replacement.to_owned(),
        edits,
    })
}

pub fn inverse(root: &Path, open: &Buffers, plan: &Plan) -> Result<Plan> {
    let symbol = Symbol {
        kind: plan.symbol.kind,
        name: plan.replacement.clone(),
    };
    let undo = prepare(root, open, &symbol, &plan.symbol.name)?;
    ensure!(
        undo.edits.len() == plan.edits.len()
            && undo
                .edits
                .iter()
                .all(|(p, e)| plan.edits.get(p).is_some_and(|prior| prior
                    .after
                    .replace("\r\n", "\n")
                    == e.before.replace("\r\n", "\n")
                    && prior.before.replace("\r\n", "\n") == e.after.replace("\r\n", "\n"))),
        "The renamed files changed. Review a new rename instead."
    );
    Ok(undo)
}

// Open editors are applied synchronously by the caller only once every disk
// write has succeeded. Roll back just our own writes on a late failure.
pub fn apply_disk(root: &Path, open: &Buffers, plan: &Plan) -> Result<()> {
    let fresh = prepare(root, open, &plan.symbol, &plan.replacement)?;
    ensure!(
        &fresh == plan,
        "References changed since the preview. Review again."
    );
    let mut applied = Vec::<(&str, &Edit)>::new();
    for (path, edit) in &plan.edits {
        if open.contains_key(path) {
            continue;
        }
        let result = (|| -> Result<()> {
            let dest = project::project_path(root, path)?;
            ensure!(
                project::read(root, path)? == edit.before,
                "{path} changed during rename."
            );
            project::atomic_write(&dest, edit.after.as_bytes())
        })();
        if let Err(error) = result {
            let mut failures = Vec::new();
            for (prior, change) in applied.into_iter().rev() {
                let rollback = project::project_path(root, prior).and_then(|dest| {
                    ensure!(project::read(root, prior)? == change.after, "File changed");
                    project::atomic_write(&dest, change.before.as_bytes())
                });
                if rollback.is_err() {
                    failures.push(prior)
                }
            }
            if !failures.is_empty() {
                bail!(
                    "{error}. Check these files after a partial rollback: {}",
                    failures.join(", ")
                )
            }
            return Err(error).context("Could not apply the rename");
        }
        applied.push((path, edit));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_edits_open_buffers_rollback_and_stale_preview() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let main = r"Đọc \citep[see]{old,older, old} and \cite{other} % \cite{old}
\verb|\cite{old}| \begin{verbatim}\cite{old}\end{verbatim}
\label{old} \ref{old}";
        let bib =
            "@book{old, title={old}}\r\n@book{other, crossref = {old}, title={crossref={old}}}\r\n";
        let chapter = r"\nocite{old}";
        project::atomic_write(&root.join("main.tex"), b"disk")?;
        project::atomic_write(&root.join("lib.bib"), bib.as_bytes())?;
        project::atomic_write(&root.join("part.tex"), chapter.as_bytes())?;
        let mut open = Buffers::from([(
            "main.tex".into(),
            Buffer {
                source: main.into(),
                saved: "disk".into(),
            },
        )]);
        let sym = at("lib.bib", bib, 7).unwrap();
        let p = prepare(root, &open, &sym, "renamed")?;
        assert_eq!(p.edits.len(), 3);
        assert_eq!(
            p.edits["main.tex"].after,
            main.replacen("old,older, old", "renamed,older, renamed", 1)
        );
        assert_eq!(
            p.edits["lib.bib"].after,
            "@book{renamed, title={old}}\r\n@book{other, crossref = {renamed}, title={crossref={old}}}\r\n"
        );
        assert!(prepare(root, &open, &sym, "other").is_err());
        assert!(prepare(root, &open, &sym, "unsafe,key").is_err());
        assert_eq!(project::read(root, "lib.bib")?, bib);
        project::atomic_write(&root.join("part.tex"), b"newer edit")?;
        assert!(apply_disk(root, &open, &p).is_err());
        assert_eq!(project::read(root, "lib.bib")?, bib);
        project::atomic_write(&root.join("part.tex"), chapter.as_bytes())?;
        apply_disk(root, &open, &p)?;
        assert_eq!(project::read(root, "main.tex")?, "disk");
        assert_eq!(project::read(root, "part.tex")?, r"\nocite{renamed}");
        open.get_mut("main.tex").unwrap().source = p.edits["main.tex"].after.clone();
        let undo = inverse(root, &open, &p)?;
        apply_disk(root, &open, &undo)?;
        assert_eq!(undo.edits["main.tex"].after, main);
        assert_eq!(project::read(root, "lib.bib")?, bib);
        assert_eq!(project::read(root, "part.tex")?, chapter);
        Ok(())
    }

    #[test]
    fn label_namespace_and_ambiguous_definitions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let source = r"\label{a} \cref{a,b} \hyperref[a]{display} \cite{a} % \label{a}";
        project::atomic_write(&root.join("main.tex"), source.as_bytes())?;
        let sym = at("main.tex", source, 7).unwrap();
        let p = prepare(root, &Buffers::new(), &sym, "intro")?;
        assert_eq!(
            p.edits["main.tex"].after,
            r"\label{intro} \cref{intro,b} \hyperref[intro]{display} \cite{a} % \label{a}"
        );
        project::atomic_write(&root.join("other.tex"), br"\label{a}")?;
        assert!(apply_disk(root, &Buffers::new(), &p).is_err());
        assert_eq!(project::read(root, "main.tex")?, source);
        Ok(())
    }
}
