//! Changes is a view of the real index. A path can occur in both lists when
//! the author edits it again after staging. Only an explicit commit moves HEAD.
use super::{privacy, relative, repository, sync};
use crate::{
    project,
    review::{EditPreview, Proposal},
};
use anyhow::{Context, Result, ensure};
use git2::{
    Delta, Index, ObjectType, Oid, Repository, RepositoryInitOptions, RepositoryState,
    StatusOptions,
};
use std::{fs, path::Path, time::SystemTime};

pub fn init(root: &Path) -> Result<()> {
    let root = root.canonicalize()?;
    ensure!(
        root.is_dir() && fs::symlink_metadata(root.join(".git")).is_err(),
        "This folder already has Git metadata. Refresh or open the repository root."
    );
    let mut options = RepositoryInitOptions::new();
    options
        .no_reinit(true)
        .external_template(false)
        .initial_head("main");
    Repository::init_opts(root, &options).context("Could not initialize this project in Git.")?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub branch: Option<String>,
    pub id: Option<Oid>,
}

impl Head {
    pub(crate) fn read(repo: &Repository) -> Result<Self> {
        let head = repo.find_reference("HEAD")?;
        let branch = head
            .symbolic_target()
            .and_then(|name| name.strip_prefix("refs/heads/"))
            .filter(|b| sync::valid_branch(b))
            .map(str::to_owned);
        let id = match repo.head() {
            Ok(head) => Some(head.peel_to_commit()?.id()),
            Err(e) if e.code() == git2::ErrorCode::UnbornBranch => None,
            Err(e) => return Err(e.into()),
        };
        Ok(Self { branch, id })
    }

    pub fn title(&self) -> &str {
        self.branch
            .as_deref()
            .unwrap_or_else(|| tr!("git.detached"))
    }

    pub(crate) fn lock<'a>(&self, repo: &'a Repository) -> Result<git2::Transaction<'a>> {
        let mut txn = repo.transaction()?;
        txn.lock_ref("HEAD")?;
        if let Some(name) = &self.branch {
            txn.lock_ref(&format!("refs/heads/{name}"))?;
        }
        ensure!(
            Self::read(repo)? == *self,
            "HEAD changed. Refresh and review the branch again."
        );
        Ok(txn)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub kind: &'static str,
    pub staged: bool,
    before: Option<Oid>,
    after: Option<Oid>,
    disk: Option<(u64, SystemTime)>,
}

impl File {
    fn stamp(root: &Path, path: &str) -> Result<(u64, SystemTime)> {
        let meta = project::project_path(root, path)?.symlink_metadata()?;
        ensure!(meta.is_file(), "Use Git to review this type of file.");
        Ok((meta.len(), meta.modified()?))
    }

    pub fn preview(&self, root: &Path) -> Result<EditPreview> {
        let repo = repository(root)?;
        let blob = |oid: Oid| -> Result<String> {
            ensure!(
                repo.odb()?.read_header(oid)?.0 <= 2 * 1024 * 1024,
                "Use Git to review large files."
            );
            let data = repo.find_blob(oid)?;
            checked_text(data.content())
        };
        let after = if let Some(stamp) = self.disk {
            ensure!(
                Self::stamp(root, &self.path)? == stamp,
                "File changed. Refresh before reviewing."
            );
            ensure!(stamp.0 <= 2 * 1024 * 1024, "Use Git to review large files.");
            checked_text(&fs::read(project::project_path(root, &self.path)?)?)?
        } else {
            self.after.map(blob).transpose()?.unwrap_or_default()
        };
        Ok(Proposal {
            path: self.path.clone(),
            before: self.before.map(blob).transpose()?,
            after,
            tool: "Git".into(),
        }
        .preview())
    }
}

fn checked_text(data: &[u8]) -> Result<String> {
    ensure!(
        !data.contains(&0) && !privacy::credential(data),
        "Preview unavailable for binary data or possible credentials."
    );
    Ok(std::str::from_utf8(data)
        .context("Preview requires UTF-8 text.")?
        .to_owned())
}

#[derive(Clone, Debug)]
pub struct Changes {
    pub head: Head,
    pub staged: Vec<File>,
    pub unstaged: Vec<File>,
    pub skipped: usize,
    pub blocked: Option<&'static str>,
    index: Option<Oid>,
    hidden_staged: bool,
}

fn index_id(repo: &Repository) -> Result<Option<Oid>> {
    let path = repo.path().join("index");
    if !path.try_exists()? {
        return Ok(None);
    }
    ensure!(
        !path.is_symlink(),
        "Open a repository with a regular Git index."
    );
    Ok(Some(Oid::hash_file(ObjectType::Blob, path)?))
}

pub fn changes(root: &Path) -> Result<Changes> {
    let repo = repository(root)?;
    let mut list = Changes {
        head: Head::read(&repo)?,
        staged: vec![],
        unstaged: vec![],
        skipped: 0,
        blocked: if repo.path().join("index.lock").try_exists()? {
            Some("The Git index is locked. Wait for the other Git operation and refresh.")
        } else if repo.state() != RepositoryState::Clean || repo.index()?.has_conflicts() {
            Some("Resolve Git conflicts or finish the current Git operation first.")
        } else {
            None
        },
        index: index_id(&repo)?,
        hidden_staged: false,
    };
    let mut options = StatusOptions::new();
    options
        .update_index(false)
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .include_unreadable(true)
        .renames_head_to_index(false)
        .renames_index_to_workdir(false);
    for entry in repo.statuses(Some(&mut options))?.iter() {
        for (staged, delta) in [
            (true, entry.head_to_index()),
            (false, entry.index_to_workdir()),
        ] {
            let Some(delta) = delta else { continue };
            if delta.status() == Delta::Unmodified {
                continue;
            }
            let path = delta.new_file().path().and_then(Path::to_str).map(relative);
            let Some(path) = path.filter(|p| {
                privacy::visible(p)
                    && !p.ends_with('/')
                    && !p.split('/').any(|c| c.eq_ignore_ascii_case("node_modules"))
                    && [delta.old_file(), delta.new_file()].iter().all(|f| {
                        matches!(
                            f.mode(),
                            git2::FileMode::Unreadable
                                | git2::FileMode::Blob
                                | git2::FileMode::BlobExecutable
                        )
                    })
            }) else {
                list.skipped += 1;
                list.hidden_staged |= staged;
                continue;
            };
            let kind = match delta.status() {
                Delta::Added => "Added",
                Delta::Untracked => "Untracked",
                Delta::Deleted => "Deleted",
                Delta::Modified => "Modified",
                _ => {
                    list.skipped += 1;
                    list.hidden_staged |= staged;
                    continue;
                }
            };
            let disk = if !staged && delta.status() != Delta::Deleted {
                match File::stamp(root, &path) {
                    Ok(stamp) => Some(stamp),
                    Err(_) => {
                        list.skipped += 1;
                        continue;
                    }
                }
            } else {
                None
            };
            let file = File {
                path,
                kind,
                staged,
                disk,
                before: (!delta.old_file().id().is_zero()).then(|| delta.old_file().id()),
                after: (staged && !delta.new_file().id().is_zero()).then(|| delta.new_file().id()),
            };
            if staged {
                list.staged.push(file)
            } else {
                list.unstaged.push(file)
            }
        }
    }
    ensure!(
        index_id(&repo)? == list.index,
        "Git index changed. Refresh to review it."
    );
    Ok(list)
}

impl Changes {
    pub(super) fn check_index(&self, repo: &Repository) -> Result<()> {
        ensure!(
            self.blocked.is_none()
                && repo.state() == RepositoryState::Clean
                && !repo.path().join("index.lock").try_exists()?
                && index_id(repo)? == self.index
                && !repo.index()?.has_conflicts(),
            "Git index changed or is busy. Refresh and review it before continuing."
        );
        Ok(())
    }

    /// Only paths shown in the reviewed list are eligible, even for Stage All.
    pub fn stage(&self, root: &Path, path: Option<&str>, stage: bool) -> Result<()> {
        let repo = repository(root)?;
        let _locked = self.head.lock(&repo)?;
        self.check_index(&repo)?;
        let mut index = repo.index()?;
        let mut baseline = Index::new()?;
        if !stage && let Some(id) = self.head.id {
            baseline.read_tree(&repo.find_commit(id)?.tree()?)?;
        }
        let files = if stage { &self.unstaged } else { &self.staged };
        let mut count = 0;
        for file in files.iter().filter(|f| path.is_none_or(|p| p == f.path)) {
            let name = Path::new(&file.path);
            if !stage {
                if let Some(original) = baseline.get_path(name, 0) {
                    index.add(&original)?;
                } else {
                    index.remove_path(name)?;
                }
            } else if let Some(stamp) = file.disk {
                ensure!(
                    File::stamp(root, &file.path)? == stamp,
                    "File changed. Refresh before staging."
                );
                ensure!(
                    file.before.is_some() || !repo.status_should_ignore(name)?,
                    "This file is now ignored."
                );
                index.add_path(name)?;
                ensure!(
                    File::stamp(root, &file.path)? == stamp,
                    "File changed while staging. Refresh and retry."
                );
            } else {
                ensure!(
                    !project::project_path(root, &file.path)?.try_exists()?,
                    "File reappeared. Refresh before staging."
                );
                index.remove_path(name)?;
            }
            count += 1;
        }
        ensure!(count > 0, "No matching changes. Refresh Git status.");
        self.check_index(&repo)?;
        index
            .write()
            .context("Could not update the Git index. Check for another Git operation.")
    }

    pub(super) fn untouched(&self) -> bool {
        !self.hidden_staged && self.staged.is_empty() && self.blocked.is_none()
    }

    pub fn can_commit(&self) -> Result<()> {
        ensure!(
            self.blocked.is_none(),
            "Resolve the current Git operation before committing."
        );
        ensure!(
            self.head.branch.is_some(),
            "Switch to a local branch before committing."
        );
        ensure!(
            !self.hidden_staged,
            "Review private or unsupported staged paths in Git before committing."
        );
        ensure!(!self.staged.is_empty(), "Stage files to commit.");
        Ok(())
    }

    pub fn commit(&self, root: &Path, message: &str) -> Result<Oid> {
        self.can_commit()?;
        self.write_commit(root, message, None)
    }

    /// Guided publication prepares just the reviewed files in memory. Never
    /// replace another client's staged work or publish a later edit.
    pub(super) fn write_commit(
        &self,
        root: &Path,
        message: &str,
        selected: Option<&[(String, Option<Oid>)]>,
    ) -> Result<Oid> {
        let message = message.trim();
        ensure!(
            !message.is_empty() && !message.contains('\0'),
            "Enter a commit message."
        );
        let repo = repository(root)?;
        let mut txn = self.head.lock(&repo)?;
        self.check_index(&repo)?;
        let cfg = repo.config()?;
        let hooks = cfg
            .get_path("core.hooksPath")
            .map(|dir| root.join(dir))
            .unwrap_or_else(|_| repo.commondir().join("hooks"));
        ensure!(
            !cfg.get_bool("commit.gpgsign").unwrap_or(false)
                && ![
                    "pre-commit",
                    "prepare-commit-msg",
                    "commit-msg",
                    "post-commit"
                ]
                .iter()
                .any(|name| hooks.join(name).exists()),
            "Use Git to commit with the configured signing or commit hooks."
        );
        let signature = repo
            .signature()
            .context("Configure user.name and user.email in Git before committing.")?;
        let mut index = repo.index()?;
        if let Some(files) = selected {
            ensure!(
                self.untouched() && self.head.branch.is_some(),
                "Finish staged work in Advanced Git first."
            );
            for (path, hash) in files {
                let item = self
                    .unstaged
                    .iter()
                    .find(|f| f.path == *path)
                    .context("File changed. Review again.")?;
                let name = Path::new(path);
                let disk = project::project_path(root, path)?;
                if let Some(hash) = hash {
                    ensure!(
                        item.disk == Some(File::stamp(root, path)?)
                            && (item.before.is_some() || !repo.status_should_ignore(name)?),
                        "File changed or is now ignored. Review again."
                    );
                    ensure!(
                        Oid::hash_file(ObjectType::Blob, &disk)? == *hash,
                        "File changed. Review again."
                    );
                    index.add_path(name)?;
                    ensure!(
                        index.get_path(name, 0).is_some_and(|e| e.id == *hash),
                        "Git filters changed the reviewed file. Use Advanced Git."
                    );
                } else {
                    ensure!(
                        item.kind == "Deleted" && !disk.try_exists()?,
                        "File reappeared. Review again."
                    );
                    index.remove_path(name)?;
                }
            }
        }
        let tree = repo.find_tree(index.write_tree()?)?;
        let parent = self.head.id.map(|id| repo.find_commit(id)).transpose()?;
        ensure!(
            parent.as_ref().is_none_or(|p| p.tree_id() != tree.id()),
            "No staged changes."
        );
        let id = repo.commit(
            None,
            &signature,
            &signature,
            message,
            &tree,
            &parent.iter().collect::<Vec<_>>(),
        )?;
        if selected.is_some() {
            privacy::publication(&repo, id)?;
        }
        self.check_index(&repo)?;
        if selected.is_some() {
            index.write()?;
        }
        txn.set_target(
            &format!("refs/heads/{}", self.head.title()),
            id,
            Some(&signature),
            &format!("commit: {}", message.lines().next().unwrap_or_default()),
        )?;
        txn.commit()
            .context("Could not advance the branch. Refresh Git status.")?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests;
