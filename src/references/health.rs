use super::lookup::{self, KindOfKey, Target};
use super::*;
use crate::bibliography;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Issue {
    Missing,
    Duplicate,
    Unused,
}

pub struct Finding {
    pub issue: Issue,
    pub key: String,
    pub target: Target,
    pub uncertain: bool,
}

#[derive(Default)]
pub struct Report {
    pub root: String,
    pub findings: Vec<Finding>,
    pub notes: Vec<String>,
    pub bibs: usize,
}

#[derive(Default)]
struct Index {
    uses: BTreeMap<String, Vec<Target>>,
    definitions: BTreeMap<String, Vec<Target>>,
    linked: BTreeSet<String>,
    all: bool,
    notes: BTreeSet<String>,
}

struct Lines(Vec<usize>);
impl Lines {
    fn new(text: &str) -> Self {
        Self(text.match_indices('\n').map(|(i, _)| i).collect())
    }
    fn target(&self, path: &str, range: Range<usize>) -> Target {
        Target {
            path: path.into(),
            line: self.0.partition_point(|&n| n < range.start) + 1,
            range,
            title: String::new(),
            description: String::new(),
            formula: None,
        }
    }
}

pub fn resources(arg: &Arg<'_>) -> bool {
    matches!(
        arg.name,
        "bibliography" | "addbibresource" | "addglobalbib" | "addsectionbib"
    )
}

impl Index {
    fn source(&mut self, sources: &Sources<'_>, path: &str, text: &str) {
        let from = Path::new(path).parent().unwrap_or(Path::new(""));
        let lines = Lines::new(text);
        let code = latex::code_only(text);
        for arg in args(&code) {
            if resources(&arg) {
                for name in arg.value.split(',') {
                    if let Some(rel) = sources.resolve(from, name, &["bib"]) {
                        self.linked.insert(rel.to_string());
                    } else {
                        self.notes
                            .insert(format!("{path} · unresolved bibliography {}", brief(name)));
                    }
                }
            } else if arg.name == "bibitem" {
                self.definitions
                    .entry(arg.value.into())
                    .or_default()
                    .push(lines.target(path, arg.range));
            } else if lookup::command(arg.name) == Some(KindOfKey::Citation) {
                let keys = lookup::keys(&arg, KindOfKey::Citation);
                if keys.len() != arg.value.split(',').count() {
                    self.notes
                        .insert(format!("{path} · incomplete or dynamic citation"));
                }
                for key in keys {
                    if key.name == "*" && arg.name == "nocite" {
                        self.all = true;
                        continue;
                    }
                    self.uses
                        .entry(key.name)
                        .or_default()
                        .push(lines.target(path, key.range));
                }
            } else if arg.name.to_ascii_lowercase().contains("cite")
                && !matches!(arg.name, "citestyle" | "setcitestyle")
            {
                self.notes.insert(format!(
                    "{path} · unrecognized citation command \\{}",
                    arg.name
                ));
            }
        }
    }

    fn bib(&mut self, path: &str, text: &str) {
        let lines = Lines::new(text);
        for entry in bibliography::records(path, text, false) {
            self.definitions
                .entry(entry.key)
                .or_default()
                .push(lines.target(path, entry.key_range));
        }
    }

    fn finish(self, root: String) -> Report {
        let uncertain = !self.notes.is_empty();
        let mut report = Report {
            root,
            notes: self.notes.into_iter().collect(),
            bibs: self.linked.len(),
            ..Default::default()
        };
        for (key, sites) in &self.uses {
            if !self.definitions.contains_key(key) {
                for target in sites {
                    report.findings.push(Finding {
                        issue: Issue::Missing,
                        key: key.clone(),
                        target: target.clone(),
                        uncertain,
                    });
                }
            }
        }
        for (key, defs) in self.definitions {
            let (issue, uncertain) = if defs.len() > 1 {
                (Issue::Duplicate, false)
            } else if !self.all && !self.uses.contains_key(&key) {
                (Issue::Unused, uncertain)
            } else {
                continue;
            };
            for target in defs {
                report.findings.push(Finding {
                    issue,
                    key: key.clone(),
                    target,
                    uncertain,
                })
            }
        }
        report.findings.sort_by_key(|a| (a.uncertain, a.issue));
        report
    }
}

fn scan_sources(project: &Project, root: &str) -> Index {
    let graph = project.graph();
    let sources = Sources {
        main_dir: Path::new(root).parent().unwrap_or(Path::new("")),
        files: project
            .files
            .iter()
            .filter(|e| e.kind == Kind::Bib)
            .map(|e| (Path::new(&e.rel), e))
            .collect(),
    };
    let mut index = Index::default();
    index.notes.extend(graph.warnings);
    for (path, text) in graph.texts {
        index.source(&sources, &path, &text)
    }
    index
}

/// Use the same root, unsaved documents and resource resolution as Citation Health.
pub fn declared(project: &Project) -> BTreeSet<String> {
    project
        .main_file()
        .map(|root| scan_sources(project, &root).linked)
        .unwrap_or_default()
}

pub fn check(project: &Project, mut buffers: Files) -> Report {
    let Some(root) = project.main_file() else {
        return Report {
            notes: vec!["No active TeX document".into()],
            ..Default::default()
        };
    };
    let mut index = scan_sources(project, &root);
    for path in index.linked.clone() {
        let text = buffers
            .remove(&path)
            .or_else(|| project::read(&project.root, &path).ok());
        if let Some(text) = text {
            index.bib(&path, &text.replace("\r\n", "\n"))
        } else {
            index.notes.insert(format!("Could not read {path}"));
        }
    }
    index.finish(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_only_linked_sources_and_tracks_edits() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let main = r"\documentclass{article}\input{parts/chapter}
\bibliography{one,two} \addbibresource[location=local]{one.bib}
\nocite{listed} % \cite{comment}
\verb|\cite{literal}|
\bibitem{inline}X\cite{inline}";
        let chapter = "Đọc\n\\citep[see]{used, unknown,dup}";
        project::atomic_write(&root.join("main.tex"), main.as_bytes())?;
        project::atomic_write(&root.join("parts/chapter.tex"), chapter.as_bytes())?;
        project::atomic_write(
            &root.join("one.bib"),
            b"@book{used,}\n@book{dup,}\r\n@book{listed,}",
        )?;
        project::atomic_write(&root.join("two.bib"), b"@book{dup,}\n@book{extra,}")?;
        project::atomic_write(&root.join("unlinked.bib"), b"@book{unknown,}")?;
        let mut p = Project {
            files: project::scan(&root)?,
            root,
            selected: None,
            active: "main.tex".into(),
            buffers: Files::new(),
        };
        let report = check(&p, Files::new());
        assert_eq!(report.bibs, 2);
        assert!(report.notes.is_empty());
        assert_eq!(
            report
                .findings
                .iter()
                .map(|f| (&*f.key, f.issue))
                .collect::<Vec<_>>(),
            [
                ("unknown", Issue::Missing),
                ("dup", Issue::Duplicate),
                ("dup", Issue::Duplicate),
                ("extra", Issue::Unused)
            ]
        );
        let target = &report.findings[0].target;
        assert_eq!(target.path, "parts/chapter.tex");
        assert_eq!(target.line, 2);
        assert_eq!(&chapter[target.range.clone()], "unknown");
        p.buffers.insert(
            "parts/chapter.tex".into(),
            r"\cite{used,dup}\nocite{*}".into(),
        );
        let fixed = Files::from([("two.bib".into(), "@book{extra,}".into())]);
        assert!(check(&p, fixed).findings.is_empty());
        p.buffers.insert(
            "main.tex".into(),
            format!("{main}\n\\input{{missing}}\\cite{{bad}}"),
        );
        let report = check(&p, Files::new());
        assert!(!report.notes.is_empty());
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.uncertain && f.key == "bad")
        );
        assert!(
            report
                .findings
                .iter()
                .any(|f| !f.uncertain && f.issue == Issue::Duplicate)
        );
        Ok(())
    }
}
