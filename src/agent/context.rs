//! A fresh, bounded map of document structure and matching lines for each turn.
//! Inspecting a prefix here never counts as a tool Read for editing.
use super::{Turn, actions, tools};
use crate::{
    project::{self, Entry, Kind},
    reader,
};
use anyhow::Result;
use serde::Serialize;
use serde_json::json;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    ops::ControlFlow,
    path::Path,
    time::{Duration, Instant},
};
use tree_sitter::{ParseOptions, Parser};

const SOURCE_BYTES: usize = 2 * 1024 * 1024;
const MAX_SOURCES: usize = 256;
const OUTLINE_BYTES: usize = 10 * 1024;
const PATH_BYTES: usize = 8 * 1024;

#[derive(Default, Serialize)]
struct Outline<'a> {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    includes: Vec<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    headings: Vec<(usize, String)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    labels: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    citations: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    term_lines: BTreeMap<String, usize>,
}

// Only return words the author already typed and their first line numbers.
// Common words shared by most sources are filtered once the scan is complete.
fn term_lines(text: &str, terms: &HashSet<&str>) -> BTreeMap<String, usize> {
    let mut hits = BTreeMap::new();
    if !terms.is_empty() {
        let mut pending = terms.clone();
        for (i, line) in text.to_lowercase().lines().enumerate() {
            if line.trim_start().starts_with('%') {
                continue;
            }
            for word in line.split(|c: char| !c.is_alphanumeric()) {
                if let Some(term) = pending.take(word) {
                    hits.insert(term.to_owned(), i + 1);
                    if pending.is_empty() {
                        return hits;
                    }
                }
            }
        }
    }
    hits
}

// Resolve only names already present in the visible file inventory. Even a
// malicious TeX argument cannot cause a filesystem lookup outside the project.
struct Sources<'a> {
    files: HashMap<&'a Path, &'a Entry>,
    main_dir: &'a Path,
}

impl<'a> Sources<'a> {
    fn resolve(&self, from: &Path, arg: &str, extensions: &[&str]) -> Option<&'a str> {
        let name = arg.trim().trim_matches('"');
        if name.is_empty() || name.len() > 1024 || name.contains(['\\', '#', '\0']) {
            return None;
        }
        for dir in [self.main_dir, from, Path::new("")] {
            let Some(path) = project::source_reference(dir, name) else {
                continue;
            };
            if let Some(file) = self.files.get(path.as_path()) {
                return Some(&file.rel);
            }
            for extension in extensions {
                let mut candidate = path.clone();
                candidate.add_extension(extension);
                if let Some(file) = self.files.get(candidate.as_path()) {
                    return Some(&file.rel);
                }
            }
        }
        None
    }

    fn outline(&self, tree: &tree_sitter::Tree, file: &Entry, text: &str) -> Outline<'a> {
        let from = Path::new(&file.rel).parent().unwrap_or(Path::new(""));
        let mut out = Outline::default();
        let mut cursor = tree.walk();
        loop {
            let node = cursor.node();
            let field = |name| {
                let group = node.child_by_field_name(name)?;
                text.get(group.byte_range())?
                    .strip_prefix('{')?
                    .strip_suffix('}')
                    .map(str::trim)
            };
            let mut link = |arg: &str, extensions: &[&str]| {
                if out.includes.len() < 96
                    && let Some(rel) = self.resolve(from, arg, extensions)
                    && !out.includes.contains(&rel)
                {
                    out.includes.push(rel);
                }
            };
            match node.kind() {
                "latex_include" => link(field("path").unwrap_or_default(), &["tex", "ltx"]),
                "import_include" => {
                    if let (Some(dir), Some(name)) = (field("directory"), field("file")) {
                        link(&format!("{dir}/{name}"), &["tex", "ltx"]);
                    }
                }
                "class_include" => link(field("path").unwrap_or_default(), &["cls"]),
                "bibstyle_include" => link(field("path").unwrap_or_default(), &["bst"]),
                "biblatex_include" => link(field("glob").unwrap_or_default(), &["bib"]),
                "package_include" | "bibtex_include" => {
                    let ext = if node.kind() == "package_include" {
                        "sty"
                    } else {
                        "bib"
                    };
                    for arg in field("paths").unwrap_or_default().split(',') {
                        link(arg, &[ext]);
                    }
                }
                "graphics_include" => link(
                    field("path").unwrap_or_default(),
                    &["pdf", "png", "jpg", "jpeg"],
                ),
                "title_declaration" | "part" | "chapter" | "section" | "subsection" => {
                    if out.headings.len() < 10
                        && let Some(title) = field("text")
                    {
                        let title = &title[..title.floor_char_boundary(160)];
                        out.headings.push((
                            node.start_position().row + 1,
                            title.replace(['\n', '\r'], " "),
                        ));
                    }
                }
                "label_definition" | "citation" => {
                    let (list, key) = if node.kind() == "citation" {
                        (&mut out.citations, "keys")
                    } else {
                        (&mut out.labels, "name")
                    };
                    for item in field(key).unwrap_or_default().split(',').map(str::trim) {
                        if list.len() < 12
                            && (1..=96).contains(&item.len())
                            && !list.iter().any(|s| s == item)
                        {
                            list.push(item.to_owned());
                        }
                    }
                }
                _ => {}
            }
            if cursor.goto_first_child() {
                continue;
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    return out;
                }
            }
        }
    }
}

fn prefix(turn: &Turn, file: &Entry, limit: usize) -> Option<String> {
    let path = project::project_path(&turn.root, &file.rel).ok()?;
    reader::text_prefix(&path, limit).ok()
}

fn collect_outlines<'a>(
    turn: &Turn,
    files: &'a [Entry],
    main: Option<&'a str>,
    focus: &[&'a Entry],
    request: &str,
) -> HashMap<&'a str, Outline<'a>> {
    let mut outlines = HashMap::new();
    let mut parser = Parser::new();
    if !tools::permits(&turn.allowed, "Read")
        || parser
            .set_language(&tree_sitter_latex::LANGUAGE.into())
            .is_err()
    {
        return outlines;
    }
    let sources = Sources {
        files: files.iter().map(|f| (Path::new(&f.rel), f)).collect(),
        main_dir: main
            .and_then(|s| Path::new(s).parent())
            .unwrap_or(Path::new("")),
    };
    let terms = request
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.len() <= 64 && word.chars().count() >= 3)
        .take(24)
        .collect::<HashSet<_>>();
    let mut frequency = HashMap::<String, usize>::new();
    // Visit the main document, named files and active tab before following
    // links breadth first. Then inspect other TeX sources.
    let mut queue = VecDeque::from(focus.to_vec());
    let mut rest = files.iter().filter(|f| f.kind == Kind::Tex);
    let mut seen = HashSet::new();
    let mut remaining = SOURCE_BYTES;
    let deadline = Instant::now() + Duration::from_millis(600);
    let mut timeout = |_: &tree_sitter::ParseState| {
        if Instant::now() >= deadline {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    while let Some(file) = queue.pop_front().or_else(|| rest.next()) {
        if remaining == 0 || seen.len() >= MAX_SOURCES || Instant::now() >= deadline {
            break;
        }
        if !matches!(file.kind, Kind::Tex | Kind::Style | Kind::Bib)
            || !seen.insert(file.rel.as_str())
        {
            continue;
        }
        let limit = remaining.min(if file.kind == Kind::Bib {
            64 * 1024
        } else {
            256 * 1024
        });
        remaining -= limit.min(file.size as usize);
        let Some(text) = prefix(turn, file, limit) else {
            continue;
        };
        let mut outline = if file.kind == Kind::Bib {
            Outline::default()
        } else {
            let Some(tree) = parser.parse_with_options(
                &mut |offset, _| &text.as_bytes()[offset..],
                None,
                Some(ParseOptions::new().progress_callback(&mut timeout)),
            ) else {
                break;
            };
            sources.outline(&tree, file, &text)
        };
        outline.term_lines = term_lines(&text, &terms);
        for term in outline.term_lines.keys() {
            *frequency.entry(term.clone()).or_default() += 1;
        }
        for &path in &outline.includes {
            if !seen.contains(path) {
                queue.push_back(sources.files[Path::new(path)]);
            }
        }
        outlines.insert(file.rel.as_str(), outline);
    }
    let threshold = (outlines.len() / 2).max(1);
    for outline in outlines.values_mut() {
        outline
            .term_lines
            .retain(|word, _| frequency[word] <= threshold);
    }
    outlines
}

pub(super) fn snapshot(turn: &Turn) -> Result<serde_json::Value> {
    let mut files = project::scan(&turn.root)?;
    files.retain(|f| f.kind != Kind::Folder && actions::writable(&f.rel).is_ok());
    let active = files
        .iter()
        .find(|f| f.rel == turn.active)
        .map(|f| f.rel.as_str());
    let mut headers = MAX_SOURCES;
    let mut outside = false;
    let main = if tools::permits(&turn.allowed, "Read") {
        project::tex_root_with(&turn.root, &files, &turn.active, |file| {
            headers = headers.checked_sub(1)?;
            let text = prefix(turn, file, 16 * 1024)?;
            if file.rel == turn.active
                && let Some(target) = project::declared_root(&text)
            {
                let dir = Path::new(&file.rel).parent().unwrap_or(Path::new(""));
                outside = !Path::new(target).starts_with(&turn.root)
                    && project::source_reference(dir, target).is_none();
            }
            Some(text)
        })
    } else {
        None
    };
    let main = main.as_deref().filter(|_| !outside);
    let message = turn.transcript.messages.last();
    let request = message.map_or(String::new(), |m| {
        m.text[..m.text.floor_char_boundary(8192)].to_lowercase()
    });
    let pins = message
        .into_iter()
        .flat_map(|m| &m.context)
        .filter_map(|p| {
            p.label.strip_prefix('$').or_else(|| {
                p.label
                    .strip_prefix('@')?
                    .split_once(':')
                    .map(|(name, _)| name)
            })
        })
        .collect::<HashSet<_>>();
    let mut priority = files.iter().collect::<Vec<_>>();
    let focus = |f: &&Entry| {
        if Some(f.rel.as_str()) == main {
            0
        } else if Some(f.rel.as_str()) == active || pins.contains(f.rel.as_str()) {
            1
        } else if request.contains(&f.rel.to_lowercase()) {
            2
        } else if request.contains(&f.name().to_lowercase()) {
            3
        } else {
            4
        }
    };
    priority.sort_by_cached_key(focus);
    let first = priority.partition_point(|f| focus(f) < 4);
    let mut indexed = collect_outlines(turn, &files, main, &priority[..first], &request);
    let linked = indexed
        .values()
        .flat_map(|o| o.includes.iter().copied())
        .collect::<HashSet<_>>();
    priority[first..].sort_by_cached_key(|f| {
        let hits = indexed
            .get(f.rel.as_str())
            .map_or(0, |o| o.term_lines.len());
        let group = if linked.contains(f.rel.as_str()) {
            0
        } else if f.kind == Kind::Tex {
            1
        } else if matches!(f.kind, Kind::Bib | Kind::Style) {
            2
        } else {
            3
        };
        (Reverse(hits), group)
    });

    let mut outlines = serde_json::Map::new();
    let mut outline_budget = OUTLINE_BYTES;
    let mut paths = Vec::new();
    let mut path_budget = PATH_BYTES;
    for file in priority {
        if path_budget < 4 && indexed.is_empty() {
            break;
        }
        let cost = json!(&file.rel).to_string().len() + 1;
        if cost <= path_budget {
            path_budget -= cost;
            paths.push(&file.rel);
        }
        if let Some(mut outline) = indexed.remove(file.rel.as_str()) {
            // A long list of chapter paths must leave space for the other
            // sources. Apply the wire budget after following all those links.
            let mut link_budget = OUTLINE_BYTES / 3;
            outline.includes.retain(|path| {
                let cost = json!(path).to_string().len() + 1;
                if cost > link_budget {
                    return false;
                }
                link_budget -= cost;
                true
            });
            let value = serde_json::to_value(outline)?;
            let size = cost + value.to_string().len() + 1;
            if size <= outline_budget && value.as_object().is_some_and(|o| !o.is_empty()) {
                outline_budget -= size;
                outlines.insert(file.rel.clone(), value);
            }
        }
    }
    let latex = turn
        .latex
        .as_ref()
        .filter(|report| {
            Some(report.tex.as_str()) == main && report.current(&turn.root).unwrap_or(false)
        })
        .map(|report| report.details(true));
    Ok(json!({
        "latex_check": latex,
        "main_tex": main,
        "main_outside_project": outside,
        "active_file": active,
        "outline": outlines,
        "files": paths,
        "omitted_files": files.len() - paths.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{agent::tests::new_turn, conversation::Attachment};
    use std::fs;

    #[test]
    fn root_directives_respect_the_opened_folder_and_resolve_duplicate_names() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let folder = root.join("book");
        project::atomic_write(&root.join("a/main.tex"), br"\documentclass{article}")?;
        project::atomic_write(&folder.join("main.tex"), br"\documentclass{book}")?;
        project::atomic_write(
            &folder.join("chapters/intro.tex"),
            b"% !TeX root = ../main.tex",
        )?;
        let mut turn = new_turn(&root, "http://localhost:1/v1", "local", true);
        turn.active = "book/chapters/intro.tex".into();
        let full = snapshot(&turn)?;
        assert_eq!(full["main_tex"], "book/main.tex");
        assert_eq!(full["main_outside_project"], false);

        turn.root = folder.join("chapters");
        turn.active = "intro.tex".into();
        let partial = snapshot(&turn)?;
        assert_eq!(partial["main_outside_project"], true);
        assert!(partial["main_tex"].is_null());
        assert_eq!(partial["files"], json!(["intro.tex"]));
        assert!(!partial.to_string().contains("main.tex"));
        Ok(())
    }

    #[test]
    fn follows_the_document_across_closed_files_without_authorizing_edits() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        for (path, text) in [
            (
                "paper.tex",
                r"\documentclass{local}
\usepackage{amsmath,custom}
\input{preamble}
\begin{document}
\include{chapters/intro}
\import{chapters/}{end}
\bibliography{refs,more}
\end{document}",
            ),
            (
                "preamble.tex",
                r"\addbibresource[location=local]{extra.bib}",
            ),
            (
                "chapters/intro.tex",
                r"% !TeX root = ../paper.tex
\chapter{Mở đầu}\label{ch:intro}
Body text stays local. \cite{key1,key2}
% \input{ignored}
\input{nested}",
            ),
            ("chapters/nested.tex", r"\section{Nested}\input{../paper}"),
            ("chapters/end.tex", r"\section{Kết luận}"),
            ("ignored.tex", ""),
            ("custom.sty", r"\RequirePackage{other}"),
            ("other.sty", ""),
            ("local.cls", ""),
            ("refs.bib", "Do not upload the database"),
            ("more.bib", ""),
            ("extra.bib", ""),
            ("main.tex", r"\documentclass{book}"),
        ] {
            project::atomic_write(&root.join(path), text.as_bytes())?;
        }
        let mut turn = new_turn(&root, "http://localhost:1/v1", "local", true);
        turn.active = "chapters/intro.tex".into();
        let map = snapshot(&turn)?;
        assert_eq!(map["main_tex"], "paper.tex");
        assert_eq!(map["active_file"], turn.active);
        let outline = &map["outline"];
        assert_eq!(
            outline["paper.tex"]["includes"],
            json!([
                "local.cls",
                "custom.sty",
                "preamble.tex",
                "chapters/intro.tex",
                "chapters/end.tex",
                "refs.bib",
                "more.bib"
            ])
        );
        assert_eq!(outline["preamble.tex"]["includes"], json!(["extra.bib"]));
        assert_eq!(outline["custom.sty"]["includes"], json!(["other.sty"]));
        assert_eq!(
            outline["chapters/intro.tex"]["includes"],
            json!(["chapters/nested.tex"])
        );
        assert_eq!(
            outline["chapters/nested.tex"]["includes"],
            json!(["paper.tex"])
        );
        assert_eq!(
            outline["chapters/intro.tex"]["headings"],
            json!([[2, "Mở đầu"]])
        );
        assert_eq!(outline["chapters/intro.tex"]["labels"], json!(["ch:intro"]));
        assert_eq!(
            outline["chapters/intro.tex"]["citations"],
            json!(["key1", "key2"])
        );
        assert!(!map.to_string().contains("Body text"));
        assert!(!map.to_string().contains("upload the database"));
        assert!(turn.transcript.observed.lock().unwrap().is_empty());
        Ok(())
    }

    #[test]
    fn keeps_relevant_paths_in_large_projects_and_respects_read_scope() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("project");
        fs::create_dir(&root)?;
        for i in 0..420 {
            fs::write(
                root.join(format!("a-long-unrelated-chapter-{i}.tex")),
                r"\section{Unrelated}",
            )?;
        }
        fs::write(
            root.join("main.tex"),
            r"\documentclass{book}\input{z-linked}",
        )?;
        fs::write(
            root.join("z-linked.tex"),
            r"\section{Linked}\input{../private}",
        )?;
        fs::write(root.join("z-open.tex"), r"\chapter{Open}")?;
        fs::write(root.join("z-mentioned.tex"), r"\chapter{Mentioned}")?;
        fs::write(root.join("z-pinned.tex"), r"\chapter{Pinned}")?;
        let matched = "a-long-unrelated-chapter-200.tex";
        fs::write(
            root.join(matched),
            "Chapter text\nCác mô hình Entropy và dữ liệu.",
        )?;
        fs::write(root.join(".hidden.tex"), r"\chapter{Hidden}")?;
        fs::write(root.join("secret.key"), "private")?;
        fs::write(tmp.path().join("private.tex"), r"\chapter{Private}")?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(tmp.path().join("private.tex"), root.join("alias.tex"))?;
        let mut turn = new_turn(&root, "http://localhost:1/v1", "local", true);
        turn.active = "z-open.tex".into();
        let user = &mut turn.transcript.messages[0];
        user.text = "Review z-mentioned.tex and the section about entropy".into();
        user.context
            .push(Attachment::text("$z-pinned.tex".into(), "content".into()));
        let map = snapshot(&turn)?;
        assert!(map["omitted_files"].as_u64().unwrap() > 0);
        assert_eq!(map["outline"][matched]["term_lines"]["entropy"], 2);
        assert!(map.to_string().len() < PATH_BYTES + OUTLINE_BYTES + 256);
        for path in [
            "main.tex",
            "z-open.tex",
            "z-linked.tex",
            "z-mentioned.tex",
            "z-pinned.tex",
        ] {
            assert!(
                map["files"].as_array().unwrap().contains(&json!(path)),
                "{path}"
            );
            assert!(map["outline"].get(path).is_some(), "{path}");
        }
        for name in [
            "private",
            "Private",
            "alias.tex",
            "secret.key",
            ".hidden.tex",
        ] {
            assert!(!map.to_string().contains(name));
        }
        turn.allowed = vec!["Glob".into()];
        let restricted = snapshot(&turn)?;
        assert_eq!(restricted["outline"], json!({}));
        assert!(restricted["main_tex"].is_null());
        Ok(())
    }

    #[test]
    fn finds_terms_in_unopened_sources_without_sending_paragraphs() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        fs::write(
            root.join("main.tex"),
            r"\documentclass{book}\input{a}\input{b}\bibliography{refs}",
        )?;
        fs::write(root.join("a.tex"), "Chương đầu")?;
        fs::write(
            root.join("b.tex"),
            "% Entropy\nChương khác\nCác mô hình Entropy và dữ liệu.",
        )?;
        fs::write(
            root.join("refs.bib"),
            "@book{shannon1948, title = {Communication}}",
        )?;
        let mut turn = new_turn(root, "http://localhost:1/v1", "local", true);
        turn.active = "a.tex".into();
        turn.transcript.messages[0].text = "Kiểm tra entropy, dữ liệu và Shannon1948".into();
        let map = snapshot(&turn)?;
        assert_eq!(
            map["outline"]["b.tex"]["term_lines"],
            json!({"entropy":3, "liệu":3})
        );
        assert_eq!(map["outline"]["refs.bib"]["term_lines"]["shannon1948"], 1);
        assert!(!map.to_string().contains("mô hình"));
        assert!(!map.to_string().contains("Communication"));
        Ok(())
    }
}
