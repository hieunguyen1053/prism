//! Project versions are commits reachable from HEAD. Comparing a merge uses
//! its first parent, not the next item in a time-sorted history list.
use crate::vcs::{branches, local::Head, privacy, relative, repository, sync};
use anyhow::{Context, Result, ensure};
use git2::{Oid, Repository};
use similar::{ChangeTag, TextDiff};
use std::{collections::HashMap, path::Path, sync::Arc, time::Duration};

#[derive(Clone, Debug)]
pub struct Revision {
    pub id: String,
    pub parent: Option<String>,
    pub when: i64,
    pub message: String,
    pub author: String,
    pub tags: Vec<String>,
}

pub fn list(root: &Path, limit: usize) -> Result<Vec<Revision>> {
    revisions(root, None, limit)
}

/// Timeline only offers commits with a readable version of the selected file.
pub fn for_file(root: &Path, rel: &str, limit: usize) -> Result<Vec<Revision>> {
    ensure!(privacy::visible(rel), "Private file.");
    revisions(root, Some(Path::new(rel)), limit)
}

fn revisions(root: &Path, path: Option<&Path>, limit: usize) -> Result<Vec<Revision>> {
    let repo = repository(root)?;
    let Some(tip) = Head::read(&repo)?.id else {
        return Ok(vec![]);
    };
    let mut tags = HashMap::<Oid, Vec<String>>::new();
    if path.is_none() {
        for tag in branches::tags(&repo)? {
            tags.entry(tag.commit).or_default().push(tag.name);
        }
    }
    let mut walk = repo.revwalk()?;
    walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::TIME)?;
    walk.push(tip)?;
    let mut out = Vec::new();
    for id in walk {
        if out.len() == limit {
            break;
        }
        let c = repo.find_commit(id?)?;
        if let Some(path) = path {
            let blob = |tree: git2::Tree<'_>| {
                tree.get_path(path)
                    .ok()
                    .filter(|e| matches!(e.filemode(), 0o100644 | 0o100755))
                    .map(|e| e.id())
            };
            let Some(version) = blob(c.tree()?) else {
                continue;
            };
            if c.parent_count() > 0 && blob(c.parent(0)?.tree()?) == Some(version) {
                continue;
            }
        }
        let title = |s: Option<&str>, fallback: &str| {
            s.filter(|s| !privacy::credential(s.as_bytes()))
                .unwrap_or(fallback)
                .chars()
                .filter(|c| !c.is_control())
                .take(180)
                .collect::<String>()
        };
        out.push(Revision {
            id: c.id().to_string(),
            parent: c.parent_id(0).ok().map(|id| id.to_string()),
            when: c.time().seconds(),
            message: title(c.summary(), "Untitled commit"),
            author: title(c.author().name(), "Author"),
            tags: tags.remove(&c.id()).unwrap_or_default(),
        });
    }
    Ok(out)
}

fn tree<'a>(repo: &'a Repository, id: &str) -> Result<git2::Tree<'a>> {
    Ok(repo.find_commit(Oid::from_str(id)?)?.tree()?)
}

pub fn content(root: &Path, id: &str, path: &str) -> Result<Vec<u8>> {
    let repo = repository(root)?;
    let tree = tree(&repo, id)?;
    let entry = match tree.get_path(Path::new(path)) {
        Ok(e) => e,
        Err(e) if e.code() == git2::ErrorCode::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        privacy::visible(path) && matches!(entry.filemode(), 0o100644 | 0o100755),
        "Use Git to review private or unsupported files."
    );
    ensure!(
        repo.odb()?.read_header(entry.id())?.0 <= 4 * 1024 * 1024,
        "Use Git to review files over 4 MiB."
    );
    let blob = repo.find_blob(entry.id())?;
    ensure!(
        !privacy::credential(blob.content()),
        "Preview hidden for a possible credential."
    );
    Ok(blob.content().to_owned())
}

pub fn differences(root: &Path, from: Option<&str>, to: &str) -> Result<Vec<String>> {
    let repo = repository(root)?;
    let before = from.map(|id| tree(&repo, id)).transpose()?;
    let after = tree(&repo, to)?;
    let diff = repo.diff_tree_to_tree(before.as_ref(), Some(&after), None)?;
    diff.deltas()
        .map(|d| {
            let path = d
                .new_file()
                .path()
                .and_then(Path::to_str)
                .context("Review this path in Git.")?;
            let path = relative(path);
            ensure!(privacy::visible(&path), "Review private history in Git.");
            Ok(path)
        })
        .collect()
}

#[derive(Clone)]
pub struct Restore {
    pub head: Head,
    pub target: Oid,
    pub files: Arc<[String]>,
}

pub fn prepare_restore(root: &Path, id: &str) -> Result<Restore> {
    let repo = repository(root)?;
    let head = Head::read(&repo)?;
    let current = head.id.context("Create an initial commit first.")?;
    let target = Oid::from_str(id)?;
    ensure!(
        current == target || repo.graph_descendant_of(current, target)?,
        "Branch changed. Refresh history."
    );
    let files = differences(root, Some(&current.to_string()), id)?;
    ensure!(!files.is_empty(), "The selected version matches HEAD.");
    let work = sync::worktree(&repo)?;
    ensure!(
        work.modified == 0 && work.staged == 0 && work.conflicts == 0 && !work.in_progress,
        "Commit or set aside your changes before restoring a version."
    );
    privacy::checkout(&repo, current)?;
    privacy::checkout(&repo, target)?;
    Ok(Restore {
        head,
        target,
        files: files.into(),
    })
}

impl Restore {
    pub fn apply(&self, root: &Path) -> Result<Vec<String>> {
        let repo = repository(root)?;
        let _lock = self.head.lock(&repo)?;
        sync::checkout(
            &repo,
            root,
            self.head.id.context("Missing HEAD")?,
            self.target,
            false,
        )
    }
}

/// A diff pins both endpoints and the complete list of changed paths. Paging
/// through files must not follow a branch that moved after the initial click.
pub struct Diff {
    pub id: String,
    pub title: String,
    pub names: Arc<[String]>,
    pub restore: Option<Restore>,
    from: Option<String>,
}

pub struct Page {
    pub diff: Arc<Diff>,
    pub index: usize,
    pub lines: Vec<(ChangeTag, String)>,
}

impl Diff {
    pub fn commit(root: &Path, revision: Revision) -> Result<Option<Page>> {
        let names = differences(root, revision.parent.as_deref(), &revision.id)?;
        if names.is_empty() {
            return Ok(None);
        }
        let diff = Arc::new(Self {
            id: revision.id,
            from: revision.parent,
            title: revision.message,
            names: names.into(),
            restore: None,
        });
        diff.page(root, 0).map(Some)
    }

    pub fn restore(root: &Path, id: String) -> Result<Page> {
        let plan = prepare_restore(root, &id)?;
        let diff = Arc::new(Self {
            id,
            from: plan.head.id.map(|id| id.to_string()),
            title: "Preview restore".into(),
            names: plan.files.clone(),
            restore: Some(plan),
        });
        diff.page(root, 0)
    }

    pub fn page(self: &Arc<Self>, root: &Path, index: usize) -> Result<Page> {
        let file = self.names.get(index).context("Select a changed file.")?;
        let before = self
            .from
            .as_deref()
            .map(|parent| content(root, parent, file))
            .transpose();
        let current = content(root, &self.id, file);
        let mut lines = Vec::new();
        match (before, current) {
            (Ok(before), Ok(after)) => {
                let before = before.unwrap_or_default();
                if !before.contains(&0)
                    && !after.contains(&0)
                    && let (Ok(a), Ok(b)) =
                        (std::str::from_utf8(&before), std::str::from_utf8(&after))
                {
                    let diff = TextDiff::configure()
                        .timeout(Duration::from_millis(200))
                        .diff_lines(a, b);
                    for hunk in diff.unified_diff().context_radius(3).iter_hunks() {
                        if !lines.is_empty() {
                            lines.push((ChangeTag::Equal, "…".into()));
                        }
                        for change in hunk.iter_changes() {
                            if lines.len() >= 2000 {
                                break;
                            }
                            let text = change.value().trim_end_matches('\n');
                            let mut text = text.to_owned();
                            if text.len() > 8192 {
                                text.truncate(text.floor_char_boundary(8192));
                                text.push('…');
                            }
                            lines.push((change.tag(), text));
                        }
                        if lines.len() >= 2000 {
                            lines.push((
                                ChangeTag::Equal,
                                "Preview truncated. Review the full diff in Git.".into(),
                            ));
                            break;
                        }
                    }
                    if lines.is_empty() {
                        lines.push((ChangeTag::Equal, "No text changes".into()));
                    }
                } else {
                    lines.push((
                        ChangeTag::Equal,
                        format!("Binary file · {} → {} bytes", before.len(), after.len()),
                    ));
                }
            }
            (Err(e), _) | (_, Err(e)) => lines.push((ChangeTag::Equal, e.to_string())),
        }
        Ok(Page {
            diff: self.clone(),
            index,
            lines,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vcs::fixture;
    use std::fs;

    #[test]
    fn file_history_skips_unrelated_commits_without_touching_the_index() -> Result<()> {
        let (_dir, root, _, _) = fixture::pair()?;
        let first = list(&root, 1)?.remove(0);
        fs::write(root.join("chapter.tex"), "Chapter change\n")?;
        fixture::commit(&root, &["chapter.tex"])?;
        fs::write(root.join("main.tex"), "Main change\n")?;
        let last = fixture::commit(&root, &["main.tex"])?;
        let index = fs::read(root.join(".git/index"))?;
        let rows = for_file(&root, "main.tex", 50)?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, last.to_string());
        assert_eq!(rows[1].id, first.id);
        assert_eq!(for_file(&root, "chapter.tex", 1)?.len(), 1);
        assert!(for_file(&root, "untracked.tex", 50)?.is_empty());
        assert_eq!(index, fs::read(root.join(".git/index"))?);
        Ok(())
    }

    #[test]
    fn pages_remain_pinned_and_stale_restores_refuse_a_new_head() -> Result<()> {
        let (_dir, root, _, _) = fixture::pair()?;
        let prior = list(&root, 1)?.remove(0);
        fs::write(root.join("chapter.tex"), "Second chapter\n")?;
        fs::write(root.join("main.tex"), "Second main\n")?;
        let second = fixture::commit(&root, &["chapter.tex", "main.tex"])?;
        let page = Diff::commit(&root, list(&root, 1)?.remove(0))?.unwrap();
        assert_eq!(page.diff.id, second.to_string());
        assert_eq!(page.diff.names.len(), 2);
        assert_eq!(page.diff.names[0], "chapter.tex");
        let restore = Diff::restore(&root, prior.id)?;
        fs::write(root.join("main.tex"), "Third revision\n")?;
        let third = fixture::commit(&root, &["main.tex"])?;
        let next = page.diff.page(&root, 1)?;
        assert!(
            next.lines
                .contains(&(ChangeTag::Insert, "Second main".into()))
        );
        assert!(!next.lines.iter().any(|(_, text)| text.contains("Third")));
        assert!(next.diff.page(&root, 2).is_err());
        assert!(restore.diff.restore.as_ref().unwrap().apply(&root).is_err());
        assert_eq!(repository(&root)?.head()?.target(), Some(third));
        assert_eq!(
            fs::read_to_string(root.join("main.tex"))?,
            "Third revision\n"
        );
        Ok(())
    }

    #[test]
    fn merge_uses_first_parent_and_bounds_unicode_previews() -> Result<()> {
        let (_dir, root, _, _) = fixture::pair()?;
        let repo = repository(&root)?;
        let first = repo.head()?.peel_to_commit()?;
        let signature = git2::Signature::now("Tester", "test@example.invalid")?;
        let mut tree = repo.treebuilder(Some(&first.tree()?))?;
        let long = "Tài liệu ".repeat(2400);
        tree.insert("main.tex", repo.blob(long.as_bytes())?, 0o100644)?;
        let after = repo.find_tree(tree.write()?)?;
        let side = repo.commit(
            None,
            &signature,
            &signature,
            "Other branch",
            &after,
            &[&first],
        )?;
        let merge = repo.commit(
            Some("HEAD"),
            &signature,
            &signature,
            "Merge",
            &after,
            &[&first, &repo.find_commit(side)?],
        )?;
        let revision = list(&root, 1)?.remove(0);
        assert_eq!(revision.id, merge.to_string());
        assert_eq!(
            revision.parent.as_deref(),
            Some(first.id().to_string().as_str())
        );
        let page = Diff::commit(&root, revision)?.unwrap();
        assert_eq!(page.diff.names[0], "main.tex");
        assert!(page.lines.iter().any(|(kind, text)| {
            *kind == ChangeTag::Insert && text.ends_with('…') && text.len() <= 8195
        }));
        Ok(())
    }
}
