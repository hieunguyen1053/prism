use super::*;
use crate::bibliography;
use anyhow::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KindOfKey {
    Citation,
    Reference,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub kind: KindOfKey,
    pub name: String,
    pub range: Range<usize>,
}

pub fn command(name: &str) -> Option<KindOfKey> {
    match name {
        "ref" | "autoref" | "eqref" | "pageref" | "cref" | "Cref" | "vref" | "nameref"
        | "subref" | "Vref" => Some(KindOfKey::Reference),
        _ if matches!(
            name.to_ascii_lowercase().as_str(),
            "cite"
                | "nocite"
                | "citep"
                | "citet"
                | "citealp"
                | "citealt"
                | "citeauthor"
                | "citeyear"
                | "citeyearpar"
                | "citetitle"
                | "citedate"
                | "citeurl"
                | "citefield"
                | "parencite"
                | "textcite"
                | "footcite"
                | "footcitetext"
                | "smartcite"
                | "supercite"
                | "autocite"
                | "fullcite"
                | "footfullcite"
                | "citeasnoun"
                | "citeyearnp"
                | "shortcite"
                | "longcite"
        ) =>
        {
            Some(KindOfKey::Citation)
        }
        _ => None,
    }
}

pub fn keys(arg: &Arg<'_>, kind: KindOfKey) -> Vec<Key> {
    let mut start = arg.range.start;
    let mut keys = Vec::new();
    for part in arg.value.split(',') {
        let name = part.trim();
        let end = start + part.trim_end().len();
        if !name.is_empty() && !name.contains(['{', '}', '\\', '#', '\n']) {
            keys.push(Key {
                kind,
                name: name.to_owned(),
                range: end - name.len()..end,
            });
        }
        start += part.len() + 1;
    }
    keys
}

pub fn at(text: &str, offset: usize) -> Option<Key> {
    let code = latex::code_only(text);
    args(&code)
        .filter(|a| a.range.start <= offset && offset <= a.range.end)
        .filter_map(|a| Some(keys(&a, command(a.name)?)))
        .flatten()
        .find(|k| k.range.start <= offset && offset <= k.range.end)
}

#[derive(Debug, Clone)]
pub struct Target {
    pub path: String,
    pub range: Range<usize>,
    pub line: usize,
    pub title: String,
    pub description: String,
    pub formula: Option<String>,
}

fn formula(text: &str, offset: usize) -> Option<String> {
    let syntax = latex::Syntax::new(Kind::Tex, text.to_owned());
    let range = syntax
        .math
        .iter()
        .find(|r| r.contains(&offset) && r.len() < 4096)?;
    static LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\label\s*\{[^{}]*\}").unwrap());
    Some(LABEL.replace_all(&text[range.clone()], "").into_owned())
}

pub fn targets(project: &Project, bibs: Files, key: &Key) -> Result<Vec<Target>> {
    let mut out = Vec::new();
    match key.kind {
        KindOfKey::Reference => {
            let graph = project.graph();
            for l in graph.labels.into_iter().filter(|l| l.key == key.name) {
                let text = &graph.texts[&l.path];
                let formula = if l.kind == "Equation" && out.is_empty() {
                    formula(text, l.range.start)
                } else {
                    None
                };
                let description = if l.context.is_empty() {
                    let line = text.lines().nth(l.line - 1).unwrap_or_default();
                    brief(line)
                } else {
                    l.context
                };
                out.push(Target {
                    path: l.path,
                    range: l.range,
                    line: l.line,
                    title: l.kind,
                    description,
                    formula,
                })
            }
        }
        KindOfKey::Citation => {
            for (path, text) in bibliography::files(&project.root, &project.files, bibs)? {
                let text = text.replace("\r\n", "\n");
                for entry in bibliography::records(&path, &text, false)
                    .into_iter()
                    .filter(|e| e.key == key.name)
                {
                    let line = latex::line_col(&text, entry.key_range.start).0;
                    let description = [entry.author, entry.year]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    out.push(Target {
                        path: path.clone(),
                        range: entry.key_range,
                        line,
                        title: if entry.title.is_empty() {
                            entry.key
                        } else {
                            entry.title
                        },
                        description,
                        formula: None,
                    });
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_at_multicitation_ignores_comments_and_literals() {
        assert!(at(r"\excite{foo}", 9).is_none());
        let s = r"Đọc \citep[see][p. 6]{left, tác-giả, right} \verb|\ref{bad}| % \cite{hidden}";
        let key = at(s, s.find("tác").unwrap()).unwrap();
        assert_eq!(key.name, "tác-giả");
        assert_eq!(&s[key.range], "tác-giả");
        assert!(at(s, s.find("hidden").unwrap()).is_none());
        assert!(at(s, s.find("bad").unwrap()).is_none());
    }
    #[test]
    fn duplicate_bibs_unsaved_labels_and_equations() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let body = r"\documentclass{article}
\begin{figure}\caption{Overview}\label{fig:one}\end{figure}
\begin{equation}E=mc^2\label{eq:one}\end{equation}";
        project::atomic_write(&root.join("main.tex"), b"")?;
        let p = Project {
            files: project::scan(&root)?,
            root,
            selected: None,
            active: "main.tex".into(),
            buffers: Files::from([("main.tex".into(), body.into())]),
        };
        let bib = "% first\r\n@article{article, author={Trần}, year=2025, title={Results}}";
        let b = Files::from([("a.bib".into(), bib.into()), ("b.bib".into(), bib.into())]);
        let refs = targets(&p, b, &at(r"\cite{article}", 8).unwrap())?;
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].description, "Trần · 2025");
        assert_eq!(refs[0].title, "Results");
        assert_eq!(refs[0].line, 2);
        assert_eq!(&bib.replace("\r\n", "\n")[refs[0].range.clone()], "article");
        assert!(targets(&p, Files::new(), &at(r"\ref{missing}", 6).unwrap())?.is_empty());
        assert_eq!(
            targets(&p, Files::new(), &at(r"\ref{fig:one}", 6).unwrap())?[0].description,
            "Overview"
        );
        assert_eq!(
            targets(&p, Files::new(), &at(r"\eqref{eq:one}", 8).unwrap())?[0]
                .formula
                .as_deref(),
            Some(r"\begin{equation}E=mc^2\end{equation}")
        );
        Ok(())
    }
}
