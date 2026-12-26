//! Compare a pinned commit with saved worktree bytes, including staged work.
//! The index is read only. Accepting records an identity in local app storage.
use super::{relative, repository, valid_path};
use crate::{
    project,
    review::{EditPreview, PreviewLine},
};
use anyhow::{Context, Result, bail, ensure};
use git2::{DiffOptions, Oid, Patch, Repository};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use similar::ChangeTag;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    ops::Range,
    path::Path,
    sync::Arc,
};

const MAX_FILE: u64 = 4 * 1024 * 1024;
const MAX_REVIEW: usize = 64 * 1024 * 1024;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Decisions {
    pub baseline: String,
    accepted: BTreeSet<String>,
}

impl Decisions {
    pub fn accept(&mut self, change: &Change) {
        self.accepted.insert(change.key.clone());
    }
}

pub struct Review {
    pub baseline: String,
    pub title: String,
    pub changes: Vec<Change>,
    pub skipped: usize,
    pub accepted: usize,
    pub revisions: Vec<(String, String)>,
}

struct Source {
    path: String,
    head: Oid,
    index: Option<Oid>,
    before: Option<String>,
    after: Option<String>,
}

pub struct Change {
    pub key: String,
    pub line: usize,
    pub end: usize,
    source: Arc<Source>,
    old: Range<usize>,
    new: Range<usize>,
}

fn eligible(name: &str) -> bool {
    valid_path(name)
        && name.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "tex"
                    | "ltx"
                    | "bib"
                    | "sty"
                    | "cls"
                    | "bst"
                    | "def"
                    | "tikz"
                    | "md"
                    | "txt"
                    | "csv"
                    | "tsv"
                    | "dtx"
                    | "ins"
            )
        })
}

fn saved(root: &Path, name: &str) -> Result<Option<String>> {
    let path = project::project_path(root, name)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    ensure!(
        path.is_file() && path.metadata()?.len() <= MAX_FILE,
        "Unsupported or large source"
    );
    Ok(Some(project::read(root, name)?))
}

fn offsets(text: &str) -> Vec<usize> {
    let mut positions = vec![0];
    positions.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    if positions.last() != Some(&text.len()) {
        positions.push(text.len());
    }
    positions
}

fn span(offsets: &[usize], start: u32, count: u32) -> Result<(usize, Range<usize>)> {
    // Zero-length ranges are anchored *after* the given line in Git patches.
    let first = if count == 0 {
        start
    } else {
        start.saturating_sub(1)
    } as usize;
    let last = first + count as usize;
    ensure!(last < offsets.len(), "Invalid Git line range");
    Ok((first + 1, offsets[first]..offsets[last]))
}

fn worktree_text(s: &str) -> String {
    s.replace("\r\n", "\n")
}

fn patches(source: Arc<Source>, state: &Decisions, review: &mut Review) -> Result<()> {
    let before = source.before.as_deref().unwrap_or_default();
    let after = source.after.as_deref().unwrap_or_default();
    let (a, b) = (worktree_text(before), worktree_text(after));
    if a == b && source.before.is_some() == source.after.is_some() {
        return Ok(());
    }
    let (old_offsets, new_offsets) = (offsets(before), offsets(after));
    let name = Some(Path::new(&source.path));
    let mut options = DiffOptions::new();
    options.context_lines(0).interhunk_lines(0).force_text(true);
    let patch = Patch::from_buffers(a.as_bytes(), name, b.as_bytes(), name, Some(&mut options))?;
    let count = patch.num_hunks();
    ensure!(
        count > 0 || (before.is_empty() && after.is_empty()),
        "No text patch for this change"
    );
    for n in 0..count.max(1) {
        let (line, end, old, new) = if count == 0 {
            (1, 1, 0..0, 0..0)
        } else {
            let (h, _) = patch.hunk(n)?;
            let (_, old) = span(&old_offsets, h.old_start(), h.old_lines())?;
            let (line, new) = span(&new_offsets, h.new_start(), h.new_lines())?;
            (line, line + h.new_lines() as usize, old, new)
        };
        // Use the old coordinates, never a worktree line number that shifts
        // when an earlier hunk is rejected. A newly edited hunk has a new key.
        let key = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                &review.baseline,
                &source.path,
                source.before.is_some(),
                source.after.is_some(),
                old.start,
                old.end,
                &before[old.clone()],
                &after[new.clone()]
            ))?)
        );
        if state.accepted.contains(&key) {
            review.accepted += 1;
        } else {
            ensure!(
                review.changes.len() < 16000,
                "Choose a closer baseline. Too many changes to show."
            );
            review.changes.push(Change {
                key,
                line,
                end,
                source: source.clone(),
                old,
                new,
            });
        }
    }
    Ok(())
}

fn head(repo: &Repository) -> Result<Oid> {
    Ok(repo.head()?.peel_to_commit()?.id())
}

fn title(commit: &git2::Commit) -> String {
    commit
        .summary()
        .unwrap_or("Untitled revision")
        .chars()
        .take(120)
        .collect()
}

pub fn scan(root: &Path, revision: &str, state: &Decisions) -> Result<Review> {
    let repo = repository(root)?;
    let current = head(&repo)?;
    let request = revision.trim();
    let request = if request.is_empty() { "HEAD" } else { request };
    ensure!(
        request.len() <= 256
            && !request.contains(['\0', ':'])
            && !request.starts_with("refs/prism/")
            && !request.starts_with("refs/notes/")
            && !request.starts_with("notes/"),
        "Choose a Git commit, tag or branch."
    );
    let commit = repo
        .revparse_single(request)
        .and_then(|o| o.peel_to_commit())
        .context("Unknown baseline. Choose a Git commit, tag or branch.")?;
    let tree = commit.tree()?;
    ensure!(
        (tree.get_name("prism-comments.json").is_none() || tree.len() != 1)
            && !super::comments::is_discussion(&repo, commit.id())?,
        "Choose a manuscript revision."
    );
    let mut review = Review {
        baseline: commit.id().to_string(),
        title: title(&commit),
        accepted: 0,
        skipped: 0,
        changes: vec![],
        revisions: vec![],
    };
    let mut walk = repo.revwalk()?;
    walk.push(current)?;
    for id in walk.take(16) {
        let entry = repo.find_commit(id?)?;
        review
            .revisions
            .push((entry.id().to_string(), title(&entry)));
    }
    let index = repo.index()?;
    ensure!(
        !index.has_conflicts(),
        "Resolve Git conflicts before reviewing worktree changes."
    );
    let mut options = DiffOptions::new();
    options.update_index(false).ignore_submodules(true);
    let changed = repo.diff_tree_to_workdir_with_index(Some(&tree), Some(&mut options))?;
    let mut files = BTreeMap::<String, Option<Oid>>::new();
    for delta in changed.deltas() {
        let Some(path) = delta
            .new_file()
            .path()
            .or(delta.old_file().path())
            .and_then(Path::to_str)
        else {
            review.skipped += 1;
            continue;
        };
        let path = relative(path);
        if !eligible(&path) {
            continue;
        }
        if let Ok(entry) = tree.get_path(Path::new(&path)) {
            if !matches!(entry.filemode(), 0o100644 | 0o100755) {
                review.skipped += 1;
                continue;
            }
            files.insert(path, Some(entry.id()));
        } else {
            files.insert(path, None);
        }
    }
    // Read new, visible manuscript files without asking Git to enumerate
    // untracked app history, ignored directories or generated artifacts.
    for entry in project::scan(root)? {
        let rel = relative(&entry.rel);
        if entry.kind.is_text()
            && eligible(&rel)
            && index.get_path(Path::new(&rel), 0).is_none()
            && !repo.status_should_ignore(Path::new(&rel))?
            && !files.contains_key(&rel)
        {
            let old = tree.get_path(Path::new(&rel)).ok().map(|e| e.id());
            files.insert(rel, old);
        }
    }
    let mut bytes = 0;
    for (path, old) in files {
        let before = if let Some(id) = old {
            let blob = repo.find_blob(id)?;
            if blob.size() as u64 > MAX_FILE || blob.is_binary() {
                review.skipped += 1;
                continue;
            }
            let Ok(text) = std::str::from_utf8(blob.content()) else {
                review.skipped += 1;
                continue;
            };
            Some(text.to_string())
        } else {
            None
        };
        let Ok(after) = saved(root, &path) else {
            review.skipped += 1;
            continue;
        };
        if before == after {
            continue;
        }
        bytes += before.as_ref().map_or(0, String::len) + after.as_ref().map_or(0, String::len);
        ensure!(
            bytes <= MAX_REVIEW,
            "Review exceeds 64 MiB. Choose a more recent baseline."
        );
        let source = Arc::new(Source {
            index: index.get_path(Path::new(&path), 0).map(|e| e.id),
            path,
            head: current,
            before,
            after,
        });
        patches(source, state, &mut review)?;
    }
    ensure!(
        head(&repo)? == current,
        "The Git branch changed during review. Refresh."
    );
    Ok(review)
}

impl Change {
    pub fn path(&self) -> &str {
        &self.source.path
    }
    pub fn added_file(&self) -> bool {
        self.source.before.is_none()
    }
    pub fn deleted_file(&self) -> bool {
        self.source.after.is_none()
    }
    pub fn working(&self) -> Option<&str> {
        self.source.after.as_deref()
    }

    pub fn preview(&self) -> EditPreview {
        let before = self.source.before.as_deref().unwrap_or_default();
        let after = self.source.after.as_deref().unwrap_or_default();
        let mut view = EditPreview {
            path: self.path().to_owned(),
            creating: self.added_file(),
            additions: 0,
            deletions: 0,
            lines: vec![],
        };
        let old_line = before[..self.old.start]
            .bytes()
            .filter(|&b| b == b'\n')
            .count()
            + 1;
        for (i, line) in before[self.old.clone()].split_inclusive('\n').enumerate() {
            view.deletions += 1;
            view.lines.push(PreviewLine {
                number: old_line + i,
                tag: ChangeTag::Delete,
                separated: false,
                text: line.into(),
            });
        }
        for (i, line) in after[self.new.clone()].split_inclusive('\n').enumerate() {
            view.additions += 1;
            view.lines.push(PreviewLine {
                number: self.line + i,
                tag: ChangeTag::Insert,
                separated: false,
                text: line.into(),
            });
        }
        view
    }

    pub fn verify(&self, root: &Path) -> Result<()> {
        let repo = repository(root)?;
        let index = repo.index()?;
        ensure!(
            head(&repo)? == self.source.head
                && !index.has_conflicts()
                && index.get_path(Path::new(self.path()), 0).map(|e| e.id) == self.source.index
                && saved(root, self.path())? == self.source.after,
            "{} changed since review. Refresh to inspect the latest version.",
            self.path()
        );
        Ok(())
    }

    pub fn reject(&self, root: &Path, confirmed_removal: bool) -> Result<()> {
        let path = project::project_path(root, self.path())?;
        match (&self.source.before, &self.source.after) {
            (None, Some(_)) => {
                ensure!(confirmed_removal, "Confirm moving this new file to Trash.");
                self.verify(root)?;
                trash::delete(path).context("Could not move this file to Trash.")?;
            }
            (Some(original), None) => {
                self.verify(root)?;
                let parent = path.parent().context("Missing folder")?;
                fs::create_dir_all(parent)?;
                let mut file = tempfile::NamedTempFile::new_in(parent)?;
                file.write_all(original.as_bytes())?;
                file.persist_noclobber(path)
                    .context("File reappeared. Refresh the review.")?;
            }
            (Some(before), Some(after)) => {
                let mut text = after.clone();
                let mut original = worktree_text(&before[self.old.clone()]);
                if after.contains("\r\n") {
                    original = original.replace('\n', "\r\n");
                }
                text.replace_range(self.new.clone(), &original);
                self.verify(root)?;
                project::atomic_write(&path, text.as_bytes())?;
            }
            _ => bail!("No change to reject."),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Store;
    use crate::vcs::fixture;
    const BASE: &str = "First\nKeep\nSecond\nEnd\n";

    fn chapter() -> Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("chapter.tex"), BASE)?;
        fs::write(dir.path().join("main.tex"), "Untouched\n")?;
        fixture::init(dir.path(), &["chapter.tex", "main.tex"])?;
        Ok(dir)
    }

    #[test]
    fn two_hunks_with_staged_edits_and_persisted_acceptance() -> Result<()> {
        let dir = chapter()?;
        let root = dir.path();
        let chapter = root.join("chapter.tex");
        let repo = repository(root)?;
        let original = head(&repo)?;
        fs::write(&chapter, BASE.replace("First", "Đầu tiên"))?;
        let mut index = repo.index()?;
        index.add_path(Path::new("chapter.tex"))?;
        index.write()?;
        let staged = fs::read(repo.path().join("index"))?;
        let edited = "Đầu tiên\nKeep\nRevised\nEnd\n";
        fs::write(&chapter, edited)?;
        fs::write(root.join("main.tex"), "Other work\n")?;
        let mut choices = Decisions::default();
        let review = scan(root, "HEAD", &choices)?;
        assert_eq!(review.changes.len(), 3);
        assert_eq!(review.changes[0].path(), "chapter.tex");
        assert_eq!(review.changes[1].line, 3);
        choices.baseline = review.baseline.clone();
        choices.accept(&review.changes[0]);
        assert_eq!(fs::read_to_string(&chapter)?, edited);
        review.changes[1].reject(root, false)?;
        assert_eq!(
            fs::read_to_string(&chapter)?,
            BASE.replace("First", "Đầu tiên")
        );
        let storage = tempfile::tempdir()?;
        Store::at(storage.path().into())?.set("review", &choices)?;
        let restored: Decisions = Store::at(storage.path().into())?.get("review");
        let remaining = scan(root, &restored.baseline, &restored)?;
        assert_eq!(remaining.accepted, 1);
        assert_eq!(remaining.changes.len(), 1);
        assert_eq!(remaining.changes[0].path(), "main.tex");
        assert_eq!(fs::read_to_string(root.join("main.tex"))?, "Other work\n");
        assert_eq!(fs::read(repo.path().join("index"))?, staged);
        assert_eq!(head(&repo)?, original);
        fs::write(&chapter, "Another revision\nKeep\nSecond\nEnd\n")?;
        assert_eq!(scan(root, "HEAD", &restored)?.changes.len(), 2);
        Ok(())
    }

    #[test]
    fn no_overwrite_after_a_disk_index_or_branch_change() -> Result<()> {
        let dir = chapter()?;
        let root = dir.path();
        let file = root.join("chapter.tex");
        let repo = repository(root)?;
        let modified = "Different\n";
        fs::write(&file, modified)?;
        let state = Decisions::default();
        let first = scan(root, "main", &state)?;
        fs::write(&file, "Concurrent edit\n")?;
        assert!(first.changes[0].reject(root, false).is_err());
        assert_eq!(fs::read_to_string(&file)?, "Concurrent edit\n");
        fs::write(&file, modified)?;
        let mut index = repo.index()?;
        index.add_path(Path::new("chapter.tex"))?;
        index.write()?;
        assert!(first.changes[0].reject(root, false).is_err());
        let second = scan(root, "HEAD", &state)?;
        fixture::commit(root, &["chapter.tex"])?;
        assert!(second.changes[0].reject(root, false).is_err());
        assert_eq!(fs::read_to_string(file)?, modified);
        assert!(scan(root, "HEAD", &state)?.changes.is_empty());
        let previous = scan(root, "HEAD~1", &state)?;
        assert_eq!(previous.baseline, first.baseline);
        assert_eq!(previous.changes.len(), 1);
        assert!(scan(root, "missing-ref", &state).is_err());
        Ok(())
    }

    #[test]
    fn added_deleted_ignored_and_private_sources() -> Result<()> {
        let dir = chapter()?;
        let root = dir.path();
        fs::remove_file(root.join("chapter.tex"))?;
        fs::write(root.join("new.tex"), "New file\n")?;
        fs::write(root.join(".gitignore"), "ignored.tex\n")?;
        fs::write(root.join("ignored.tex"), "Excluded\n")?;
        fs::create_dir_all(root.join(".prism/history.git"))?;
        fs::write(root.join(".prism/history.git/private.tex"), "Private\n")?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("main.tex"), root.join("alias.tex"))?;
        let changes = scan(root, "HEAD", &Decisions::default())?.changes;
        assert_eq!(changes.len(), 2);
        assert!(changes[0].deleted_file());
        assert!(changes[1].added_file());
        assert!(changes[1].reject(root, false).is_err());
        assert_eq!(fs::read_to_string(root.join("new.tex"))?, "New file\n");
        changes[0].reject(root, false)?;
        assert_eq!(fs::read_to_string(root.join("chapter.tex"))?, BASE);
        Ok(())
    }

    #[test]
    fn git_ranges_for_insert_delete_eof_and_crlf() -> Result<()> {
        let dir = chapter()?;
        let root = dir.path();
        let file = root.join("chapter.tex");
        let mut choices = Decisions::default();
        for text in [
            "Before\nFirst\nKeep\nSecond\nEnd\n",
            "First\nKeep\nSecond\nEnd\nTail",
            "First\nSecond\nEnd\n",
            "First\nKeep\nSecond\nEnd",
            "",
        ] {
            fs::write(&file, text)?;
            let review = scan(root, "HEAD", &choices)?;
            assert_eq!(review.changes.len(), 1, "{text:?}");
            review.changes[0].reject(root, false)?;
            assert_eq!(fs::read_to_string(&file)?, BASE);
        }
        fs::write(&file, "Added\r\nFirst\r\nKeep\r\nUpdated\r\nEnd\r\n")?;
        let review = scan(root, "HEAD", &choices)?;
        assert_eq!(review.changes.len(), 2);
        choices.accept(&review.changes[1]);
        review.changes[0].reject(root, false)?;
        let after = scan(root, "HEAD", &choices)?;
        assert_eq!(after.accepted, 1);
        assert!(after.changes.is_empty());
        assert_eq!(
            fs::read_to_string(&file)?,
            "First\r\nKeep\r\nUpdated\r\nEnd\r\n"
        );
        Ok(())
    }
}
