//! Snapshot store. All objects and refs live under .prism/history.git.
//! No repository discovery, checkout or changes to the user's Git index.
use anyhow::{Context, Result, ensure};
use git2::{Index, IndexEntry, IndexTime, Oid, Repository, Signature};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

use crate::project::{self, Kind};

static WRITE: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub id: String,
    pub when: i64,
    pub message: String,
    pub labels: Vec<String>,
    pub changed: Vec<String>,
}

fn repository(root: &Path) -> Result<Repository> {
    let dir = root.join(".prism");
    let path = dir.join("history.git");
    ensure!(
        !dir.is_symlink() && !path.is_symlink(),
        "Unsafe project history directory"
    );
    fs::create_dir_all(dir)?;
    if !path.exists() {
        Ok(Repository::init_bare(path)?)
    } else {
        Ok(Repository::open_bare(path)?)
    }
}

fn record(root: &Path, reason: &str) -> Result<Option<String>> {
    let repo = repository(root)?;
    let mut index = Index::new()?;
    for file in project::scan(root)? {
        if matches!(file.kind, Kind::Pdf | Kind::Document | Kind::Folder) {
            continue;
        }
        let path = project::project_path(root, &file.rel)?;
        let id = repo.blob_path(&path)?;
        #[cfg(unix)]
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            if fs::metadata(&path)?.permissions().mode() & 0o111 == 0 {
                0o100644
            } else {
                0o100755
            }
        };
        #[cfg(windows)]
        let mode = 0o100644;
        index.add(&IndexEntry {
            ctime: IndexTime::new(0, 0),
            mtime: IndexTime::new(0, 0),
            dev: 0,
            ino: 0,
            mode,
            uid: 0,
            gid: 0,
            file_size: file.size as u32,
            id,
            flags: 0,
            flags_extended: 0,
            path: file.rel.into_bytes(),
        })?;
    }
    let tree = repo.find_tree(index.write_tree_to(&repo)?)?;
    let previous = match repo.head() {
        Ok(head) => Some(head.peel_to_commit()?),
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => None,
        Err(e) => return Err(e.into()),
    };
    if previous.as_ref().is_some_and(|p| p.tree_id() == tree.id()) {
        return Ok(None);
    }
    let author = Signature::now("Prism", "history@prism.local")?;
    let parents = previous.iter().collect::<Vec<_>>();
    Ok(Some(
        repo.commit(Some("HEAD"), &author, &author, reason, &tree, &parents)?
            .to_string(),
    ))
}

pub fn snapshot(root: &Path, reason: &str) -> Result<Option<String>> {
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    record(root, reason)
}

pub fn list(root: &Path, limit: usize) -> Result<Vec<Snapshot>> {
    let repo = repository(root)?;
    if repo.is_empty()? {
        return Ok(vec![]);
    }
    let mut tags: BTreeMap<Oid, Vec<String>> = BTreeMap::new();
    for tag in repo.tag_names(None)?.iter().flatten() {
        if let Ok(c) = repo
            .revparse_single(&format!("refs/tags/{tag}"))?
            .peel_to_commit()
        {
            tags.entry(c.id()).or_default().push(tag.into());
        }
    }
    let mut out = vec![];
    let mut walk = repo.revwalk()?;
    walk.push_head()?;
    for oid in walk.take(limit) {
        let c = repo.find_commit(oid?)?;
        let prev = c.parent(0).ok().map(|p| p.tree()).transpose()?;
        let diff = repo.diff_tree_to_tree(prev.as_ref(), Some(&c.tree()?), None)?;
        let changed = if prev.is_none() {
            Vec::new()
        } else {
            diff.deltas()
                .filter_map(|d| {
                    d.new_file()
                        .path()
                        .or_else(|| d.old_file().path())
                        .map(|s| s.to_string_lossy().into_owned())
                })
                .collect()
        };
        out.push(Snapshot {
            id: c.id().to_string(),
            when: c.time().seconds(),
            message: c.message().unwrap_or("").trim().into(),
            labels: tags.remove(&c.id()).unwrap_or_default(),
            changed,
        });
    }
    Ok(out)
}

/// A restore creates a new visible line of history. Older snapshots remain
/// in the underlying repository so a user can still recover them.
pub fn linear(all: Vec<Snapshot>) -> Vec<Snapshot> {
    let mut out = vec![];
    let mut skip: Option<String> = None;
    for s in all {
        if skip.as_ref().is_some_and(|sha| !s.id.starts_with(sha)) {
            continue;
        }
        skip = s
            .message
            .strip_prefix("[restore] Restored to ")
            .filter(|id| id.len() >= 7 && id.chars().all(|x| x.is_ascii_hexdigit()))
            .map(String::from);
        out.push(s);
    }
    out
}
pub fn label(root: &Path, id: &str, name: &str, remove: bool) -> Result<()> {
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let repo = repository(root)?;
    let name = name.trim();
    ensure!(
        git2::Reference::is_valid_name(&format!("refs/tags/{name}")),
        "Invalid label name"
    );
    if remove {
        repo.tag_delete(name)?;
    } else {
        let c = repo.find_commit(Oid::from_str(id)?)?;
        repo.tag_lightweight(name, c.as_object(), false)?;
    }
    Ok(())
}

pub fn content(root: &Path, id: &str, path: &str) -> Result<Option<Vec<u8>>> {
    let repo = repository(root)?;
    let tree = repo.find_commit(Oid::from_str(id)?)?.tree()?;
    match tree.get_path(Path::new(path)) {
        Ok(e) => Ok(Some(repo.find_blob(e.id())?.content().to_vec())),
        Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn entries(repo: &Repository, id: Oid) -> Result<BTreeMap<String, (Oid, u32)>> {
    let mut index = Index::new()?;
    index.read_tree(&repo.find_commit(id)?.tree()?)?;
    index
        .iter()
        .map(|e| Ok((String::from_utf8(e.path)?, (e.id, e.mode))))
        .collect()
}

pub fn differences(root: &Path, id: &str, to: Option<&str>) -> Result<Vec<String>> {
    let repo = repository(root)?;
    let previous = repo.find_commit(Oid::from_str(id)?)?.tree()?;
    let head = match to {
        Some(s) => repo.find_commit(Oid::from_str(s)?)?.tree()?,
        None => repo.head()?.peel_to_tree()?,
    };
    let diff = repo.diff_tree_to_tree(Some(&previous), Some(&head), None)?;
    Ok(diff
        .deltas()
        .filter_map(|d| {
            d.new_file()
                .path()
                .or_else(|| d.old_file().path())
                .map(|s| s.to_string_lossy().into_owned())
        })
        .collect())
}

pub fn restore(root: &Path, id: &str) -> Result<()> {
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let repo = repository(root)?;
    let wanted = entries(&repo, Oid::from_str(id)?)?;
    record(root, "[restore] Before restore")?;
    let current = entries(&repo, repo.head()?.peel_to_commit()?.id())?;
    let mut writes: Vec<(PathBuf, Oid, u32)> = vec![];
    let mut deletes = vec![];
    for (rel, (oid, mode)) in &wanted {
        ensure!(
            *mode == 0o100644 || *mode == 0o100755,
            "Unsupported history mode"
        );
        if current.get(rel) != Some(&(*oid, *mode)) {
            let file = project::project_path(root, rel)?;
            ensure!(
                !file.is_dir(),
                "Cannot replace directory {}",
                file.display()
            );
            repo.find_blob(*oid)?;
            writes.push((file, *oid, *mode));
        }
    }
    for rel in current.keys().filter(|p| !wanted.contains_key(*p)) {
        deletes.push(project::project_path(root, rel)?);
    }
    for (file, oid, mode) in writes {
        project::atomic_write(&file, repo.find_blob(oid)?.content())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(file, fs::Permissions::from_mode(mode & 0o777))?;
        }
        #[cfg(windows)]
        let _ = (file, mode);
    }
    for path in deletes {
        fs::remove_file(&path).with_context(|| format!("Cannot restore {}", path.display()))?;
    }
    record(root, &format!("[restore] Restored to {}", &id[..8]))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_project_leaves_parent_git_and_ignored_files_alone() -> Result<()> {
        let parent = tempfile::tempdir()?;
        let parent_repo = Repository::init(parent.path())?;
        let root = parent.path().join("science");
        fs::create_dir(&root)?;
        fs::write(root.join("main.tex"), "first")?;
        fs::write(root.join("image.png"), [0, 1, 2])?;
        let id = snapshot(&root, "initial")?.unwrap();
        assert!(snapshot(&root, "still initial")?.is_none());
        fs::write(root.join("main.pdf"), "compiled")?;
        fs::write(root.join("main.tex"), "second")?;
        fs::write(root.join("new.bib"), "new")?;
        fs::remove_file(root.join("image.png"))?;
        snapshot(&root, "changed")?;
        label(&root, &id, "checkpoint", false)?;
        assert_eq!(list(&root, 50)?[1].labels, ["checkpoint"]);
        assert_eq!(differences(&root, &id, None)?.len(), 3);
        assert_eq!(content(&root, &id, "main.tex")?.unwrap(), b"first");
        restore(&root, &id)?;
        assert_eq!(project::read(&root, "main.tex")?, "first");
        assert_eq!(fs::read(root.join("image.png"))?, [0, 1, 2]);
        assert!(root.join("main.pdf").is_file());
        assert!(!root.join("new.bib").exists());
        assert_eq!(list(&root, 50)?.len(), 3);
        let line = linear(list(&root, 50)?);
        assert_eq!(line.len(), 2);
        assert_eq!(line[1].id, id);
        assert!(differences(&root, &id, Some(&line[0].id))?.is_empty());
        assert!(parent_repo.is_empty()?);
        assert!(parent_repo.index()?.is_empty());
        assert!(!root.join(".git").exists());
        Ok(())
    }
}
