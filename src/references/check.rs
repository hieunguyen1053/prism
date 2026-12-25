//! Non-executing checks over the same project and snapshots as Go to Definition.
use super::{
    lookup::{self, KindOfKey},
    *,
};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct Finding {
    pub path: String,
    pub problem: latex::Problem,
    pub severity: &'static str,
}

const MAX_FINDINGS: usize = 2000;

fn dynamic(value: &str) -> bool {
    value.contains(['#', '\\', '{', '}', '$', '\n', '~'])
}

/// Cache only closed-file syntax results. Live tabs already own incremental trees.
#[derive(Default)]
pub struct Cache(BTreeMap<String, ([u8; 32], Vec<latex::Problem>)>);

pub fn run(project: &Project, mut cache: Cache) -> (Vec<Finding>, Cache) {
    use sha2::{Digest, Sha256};
    let mut findings = Vec::new();
    let main = project.main_file().unwrap_or_default();
    let graph = project.graph();
    let sources = Sources {
        main_dir: Path::new(&main).parent().unwrap_or(Path::new("")),
        files: project
            .files
            .iter()
            .map(|e| (Path::new(&e.rel), e))
            .collect(),
    };
    cache
        .0
        .retain(|path, _| graph.texts.contains_key(path) && !project.buffers.contains_key(path));
    let mut labels = BTreeMap::<&str, Vec<&Label>>::new();
    for label in &graph.labels {
        if !dynamic(&label.key) {
            labels.entry(&label.key).or_default().push(label);
        }
    }
    let mut partial = !graph.warnings.is_empty();
    let mut unresolved = Vec::new();
    for (path, text) in &graph.texts {
        if findings.len() >= MAX_FINDINGS {
            break;
        }
        if !project.buffers.contains_key(path) {
            let digest = Sha256::digest(text.as_bytes()).into();
            if cache.0.get(path).is_none_or(|(old, _)| *old != digest) {
                cache.0.insert(
                    path.clone(),
                    (digest, latex::Syntax::new(Kind::Tex, text.clone()).problems),
                );
            }
            for item in &cache.0[path].1 {
                findings.push(Finding {
                    path: path.clone(),
                    severity: "error",
                    problem: item.clone(),
                });
            }
        }
        let lines = text.match_indices('\n').map(|(n, _)| n).collect::<Vec<_>>();
        let finding = |range: Range<usize>, severity, message| Finding {
            path: path.clone(),
            severity,
            problem: latex::Problem {
                line: lines.partition_point(|&n| n < range.start) + 1,
                range,
                message,
            },
        };
        let from = Path::new(path).parent().unwrap_or(Path::new(""));
        let code = latex::code_only(text);
        for arg in args(&code) {
            if findings.len() >= MAX_FINDINGS {
                break;
            }
            if arg.value.is_empty() {
                continue;
            }
            match arg.name {
                "externaldocument" | "import" | "subimport" | "zlabel" => partial = true,
                "label" if dynamic(arg.value) => partial = true,
                "label" => {
                    if let Some(entries) = labels.get(arg.value)
                        && entries.len() > 1
                    {
                        let other = if entries[0].path == *path && entries[0].range == arg.range {
                            entries[1]
                        } else {
                            entries[0]
                        };
                        findings.push(finding(arg.range, "error",
                            format!("Duplicate label “{}”. Also defined at {}:{}. Rename one definition.", brief(arg.value), other.path, other.line)));
                    }
                }
                name if input(name) => {
                    if dynamic(arg.value) {
                        partial = true;
                        findings.push(finding(
                            arg.range,
                            "info",
                            "A macro determines this input. Compile to check the expanded path."
                                .into(),
                        ));
                    } else if sources.resolve(from, arg.value, &["tex", "ltx"]).is_none() {
                        let tex = Path::new(arg.value.trim_matches('"'))
                            .extension()
                            .is_none_or(|ext| ext == "tex" || ext == "ltx");
                        let (level, message) = if tex {
                            (
                                "error",
                                format!(
                                    "Missing project input “{}”. Check the path or create the file.",
                                    brief(arg.value)
                                ),
                            )
                        } else {
                            (
                                "info",
                                format!(
                                    "“{}” is outside the source index. Check installed packages or generated files.",
                                    brief(arg.value)
                                ),
                            )
                        };
                        findings.push(finding(arg.range, level, message));
                    }
                }
                name if lookup::command(name) == Some(KindOfKey::Reference) => {
                    if dynamic(arg.value) {
                        findings.push(finding(arg.range,"info",
                            "This reference depends on expansion. Compile to check the generated key.".into()));
                        continue;
                    }
                    for key in lookup::keys(&arg, KindOfKey::Reference) {
                        if unresolved.len() >= MAX_FINDINGS {
                            break;
                        }
                        if !labels.contains_key(key.name.as_str()) {
                            let message = format!("No local label “{}”.", brief(&key.name));
                            unresolved.push(finding(key.range, "warning", message));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    for mut item in unresolved {
        if partial {
            item.severity = "info";
            item.problem
                .message
                .push_str(" Check macros, missing inputs or external labels during compilation.");
        } else {
            item.problem
                .message
                .push_str(" Check the spelling or add a matching label.");
        }
        findings.push(item);
    }
    findings
        .sort_by(|a, b| (&a.path, a.problem.range.start).cmp(&(&b.path, b.problem.range.start)));
    findings.truncate(MAX_FINDINGS);
    (findings, cache)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(source: &str) -> anyhow::Result<(tempfile::TempDir, Project)> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        project::atomic_write(&root.join("main.tex"), br"\documentclass{article}")?;
        project::atomic_write(&root.join("parts/one.tex"), br"\label{same}")?;
        project::atomic_write(&root.join("draft.tex"), br"\label{same}\input{wrong}")?;
        Ok((
            dir,
            Project {
                files: project::scan(&root)?,
                root,
                active: "main.tex".into(),
                buffers: Files::from([("main.tex".into(), source.into())]),
            },
        ))
    }

    #[test]
    fn corrected_buffers_clear_cross_file_findings_without_a_build() -> anyhow::Result<()> {
        let source = r"\documentclass{article}
Tiếng Việt \input{parts/one}\input{missing}
\label{same}\cref{same, new}";
        let (_dir, mut project) = fixture(source)?;
        let (items, cache) = run(&project, Cache::default());
        assert_eq!(items.len(), 4, "{items:?}");
        assert_eq!(
            items
                .iter()
                .filter(|i| i.problem.message.contains("Duplicate label"))
                .count(),
            2
        );
        assert_eq!(items[0].problem.line, 2);
        assert_eq!(&source[items[0].problem.range.clone()], "missing");
        assert_eq!(&source[items[2].problem.range.clone()], "new");
        assert_eq!(items[2].severity, "info");
        project
            .buffers
            .insert("main.tex".into(), source.replace(r"\input{missing}", ""));
        project
            .buffers
            .insert("parts/one.tex".into(), r"\label{new}".into());
        assert!(run(&project, cache).0.is_empty());
        Ok(())
    }

    #[test]
    fn masks_literals_and_distinguishes_expansion_from_unknown_labels() -> anyhow::Result<()> {
        let source = r"% \label{ok}\input{bad}
\verb|\ref{bad}|
\begin{verbatim}
\label{ok}\ref{bad}\include{missing}\begin{broken}
\end{verbatim}
\label{ok} \ref{ok}\ref{unresolved}\ref{prefix:\macro}";
        let (_dir, mut p) = fixture(source)?;
        let (items, cache) = run(&p, Cache::default());
        assert_eq!(items.len(), 2, "{items:?}");
        assert_eq!(items[0].severity, "warning");
        assert_eq!(&source[items[0].problem.range.clone()], "unresolved");
        assert_eq!(items[1].severity, "info");
        let text = p.buffers.get_mut("main.tex").unwrap();
        text.push_str(r"\externaldocument{another}\input{\chaptername}");
        let (items, _) = run(&p, cache);
        assert_eq!(items.len(), 3);
        assert!(items.iter().all(|i| i.severity == "info"));
        Ok(())
    }

    #[test]
    fn closed_chapter_syntax_uses_fresh_bytes_and_exact_ranges() -> anyhow::Result<()> {
        let (_dir, p) = fixture(r"\input{parts/one}")?;
        let path = p.root.join("parts/one.tex");
        let source = "Chương\n\\begin{figure}x\\end{table}";
        project::atomic_write(&path, source.as_bytes())?;
        let (issues, cache) = run(&p, Cache::default());
        let item = &issues
            .iter()
            .find(|f| f.problem.message.contains("Expected"))
            .unwrap()
            .problem;
        assert_eq!(item.line, 2);
        assert_eq!(&source[item.range.clone()], r"\end{table}");
        project::atomic_write(&path, br"\begin{figure}x\end{figure}")?;
        assert!(run(&p, cache).0.is_empty());
        Ok(())
    }
}
