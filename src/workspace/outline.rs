use super::*;
use crate::latex::{Heading, OutlineKind};
use std::collections::HashMap;

pub(super) struct Target {
    pub path: String,
    pub title: String,
    pub level: usize,
    pub line: usize,
}

#[derive(Default)]
pub(super) struct Outline {
    pub targets: Vec<Target>,
    pub warnings: Vec<String>,
    refresh: Option<Task<()>>,
    cache: Cache,
}

type Cache = HashMap<String, (Entry, Arc<Vec<Heading>>)>;
type Buffers = HashMap<String, (String, Arc<Vec<Heading>>)>;

#[derive(Default)]
struct Walk {
    targets: Vec<Target>,
    warnings: Vec<String>,
    cache: Cache,
    level: Option<usize>,
    depth: HashSet<String>,
    visits: usize,
}

impl Walk {
    fn visit(&mut self, root: &Path, sources: &project::Sources<'_>, open: &Buffers, path: &str) {
        // Bound expansion even for graphs which repeatedly include the same subtree.
        if self.visits >= 1024 || self.depth.len() >= 64 || !self.depth.insert(path.to_owned()) {
            self.warnings
                .push(format!("Skipped repeated or deeply nested input {path}"));
            return;
        }
        self.visits += 1;
        let headings = if let Some((_, items)) = open.get(path) {
            items.clone()
        } else if let Some((_, items)) = self.cache.get(path) {
            items.clone()
        } else {
            let Some(file) = sources
                .files
                .get(Path::new(path))
                .copied()
                .filter(|e| e.kind == Kind::Tex && e.size <= 4 * 1024 * 1024)
            else {
                self.warnings.push(format!("Skipped {path}"));
                self.depth.remove(path);
                return;
            };
            let Ok(text) = project::read(root, path) else {
                self.warnings.push(format!("Cannot read {path}"));
                self.depth.remove(path);
                return;
            };
            let items = Arc::new(latex::Syntax::new(Kind::Tex, text).outline);
            self.cache
                .insert(path.to_owned(), (file.clone(), items.clone()));
            items
        };
        for h in headings.iter() {
            if self.targets.len() >= 10000 || self.warnings.len() >= 1000 {
                if !self
                    .warnings
                    .last()
                    .is_some_and(|s| s == "Outline truncated")
                {
                    self.warnings.push("Outline truncated".into());
                }
                break;
            }
            let level = match h.kind {
                OutlineKind::Include => {
                    let from = Path::new(path).parent().unwrap_or(Path::new(""));
                    if let Some(rel) = sources.resolve(from, &h.title, &["tex", "ltx"]) {
                        self.visit(root, sources, open, rel);
                    } else {
                        self.warnings.push(format!(
                            "{}:{} · unresolved input {}",
                            path, h.line, h.title
                        ));
                    }
                    continue;
                }
                OutlineKind::Section(level) => {
                    self.level = Some(level);
                    level
                }
                OutlineKind::Object => self.level.map_or(0, |l| l + 1),
            };
            self.targets.push(Target {
                path: path.to_owned(),
                line: h.line,
                title: h.title.clone(),
                level,
            });
        }
        self.depth.remove(path);
    }

    fn build(root: &Path, files: &[Entry], active: &str, open: Buffers, mut cache: Cache) -> Self {
        let Some(main) = project::tex_root_with(root, files, active, |e| {
            open.get(&e.rel).map(|(head, _)| head.clone()).or_else(|| {
                crate::reader::text_prefix(&project::project_path(root, &e.rel).ok()?, 65536).ok()
            })
        }) else {
            return Self::default();
        };
        let sources = project::Sources {
            files: files
                .iter()
                .filter(|file| file.kind == Kind::Tex)
                .map(|f| (Path::new(&f.rel), f))
                .collect(),
            main_dir: Path::new(&main).parent().unwrap_or(Path::new("")),
        };
        cache.retain(|rel, (entry, _)| {
            sources
                .files
                .get(Path::new(rel))
                .is_some_and(|&e| e == entry)
        });
        let mut result = Self {
            cache,
            ..Default::default()
        };
        result.visit(root, &sources, &open, &main);
        let min = result.targets.iter().map(|t| t.level).min().unwrap_or(0);
        for t in &mut result.targets {
            t.level -= min;
        }
        result
    }
}

impl Workspace {
    pub(super) fn update_outline(&mut self, cx: &mut Context<Self>) {
        self.document_outline.refresh = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let Ok((root, files, active, open, cache)) = this.read_with(cx, |s, _| {
                let open = s
                    .tabs
                    .iter()
                    .filter(|t| t.kind == Kind::Tex && !t.large)
                    .map(|t| {
                        let text = &t.syntax.text;
                        (
                            t.rel.clone(),
                            (
                                text[..text.floor_char_boundary(65536.min(text.len()))].to_string(),
                                Arc::new(t.syntax.outline.clone()),
                            ),
                        )
                    })
                    .collect();
                (
                    s.root.clone(),
                    s.files.clone(),
                    s.active_tab().map(|t| t.rel.clone()).unwrap_or_default(),
                    open,
                    s.document_outline.cache.clone(),
                )
            }) else {
                return;
            };
            let result = cx
                .background_spawn(async move { Walk::build(&root, &files, &active, open, cache) })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.document_outline.targets = result.targets;
                s.document_outline.warnings = result.warnings;
                s.document_outline.cache = result.cache;
                cx.notify();
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, Buffers, Kind, Walk, fs, latex, project};

    #[test]
    fn outline_follows_nested_includes_in_place_and_prefers_live_headings() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        fs::create_dir(root.join("chapters"))?;
        fs::write(
            root.join("main.tex"),
            r"\documentclass{book}
\chapter{First}\input{chapters/one}\input{missing}\chapter{Last}",
        )?;
        fs::write(
            root.join("chapters/one.tex"),
            r"\section{Middle}\input{two}
\begin{figure}\caption{A plot}\end{figure}
\begin{table}\label{tab:key}\end{table}
\begin{equation}\label{eq:key}a=b\end{equation}",
        )?;
        fs::write(root.join("chapters/two.tex"), r"\subsection{Old}")?;
        let files = project::scan(root)?;
        let draft = "Text\n\\subsection{Việt Nam}\n\\input{main}".to_owned();
        let open = Buffers::from([(
            "chapters/two.tex".to_owned(),
            (
                draft.clone(),
                Arc::new(latex::Syntax::new(Kind::Tex, draft).outline),
            ),
        )]);
        let result = Walk::build(root, &files, "chapters/two.tex", open, Default::default());
        let titles = result
            .targets
            .iter()
            .map(|t| t.title.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            titles,
            [
                "First",
                "Middle",
                "Việt Nam",
                "Figure · A plot",
                "Table · tab:key",
                "Equation · eq:key",
                "Last"
            ]
        );
        assert_eq!(result.warnings.len(), 2);
        let nested = &result.targets[2];
        assert_eq!(
            (&*nested.path, nested.line, nested.level),
            ("chapters/two.tex", 2, 2)
        );
        Ok(())
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(super) async fn exercise_outline(d: &mut crate::exercise::Driver<'_, Self>) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        fs::write(root.join("child.tex"), "Text\n\\section{Nested title}\n")?;
        let include = "\\input{child}\n";
        let at = d.read(|s, _| {
            s.active_tab()
                .unwrap()
                .syntax
                .text
                .find("\\end{document}")
                .unwrap()
        })?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.replace(at..at, include.into(), None, w, cx);
        })?;
        d.until("closed chapter", |s, _| {
            s.document_outline
                .targets
                .iter()
                .any(|h| h.title == "Nested title")
        })
        .await?;
        d.change(|s, w, cx| {
            let h = s
                .document_outline
                .targets
                .iter()
                .find(|h| h.title == "Nested title")
                .unwrap();
            s.jump(&h.path.clone(), h.line, w, cx);
        })?;
        ensure!(
            d.read(|s, cx| s.active_tab().unwrap().rel == "child.tex"
                && s.active_editor().unwrap().read(cx).cursor_position().line == 1)?,
            "Jump to nested heading"
        );
        d.change(|s, w, cx| s.replace(14..20, "Edited".into(), None, w, cx))?;
        d.until("unsaved heading", |s, _| {
            s.document_outline
                .targets
                .iter()
                .any(|h| h.title == "Edited title")
        })
        .await?;
        d.shot("project-outline")?;
        d.change(|s, w, cx| {
            s.close_tab(s.active.unwrap(), w, cx);
            s.open_tab("main.tex".into(), w, cx);
            s.replace(at..at + include.len(), String::new(), Some(0..0), w, cx);
        })?;
        fs::remove_file(root.join("child.tex"))?;
        d.change(|s, _, cx| s.load_files(cx))?;
        d.until("outline restored", |s, _| {
            !s.document_outline
                .targets
                .iter()
                .any(|h| h.path == "child.tex")
        })
        .await
    }
}
