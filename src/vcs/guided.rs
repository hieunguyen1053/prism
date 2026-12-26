//! GitHub Sync for authors. Capture a review without initializing Git, and
//! publish only the reviewed branch, history and selected working-tree bytes.
use super::{local, privacy, relative, remote::Remote, repository, sync};
use crate::{
    github::{Account, NewRepository},
    local_history::{
        Archive,
        snapshots::{Outputs, input_file},
    },
    project,
    review::{EditPreview, Proposal},
};
use anyhow::{Context, Result, ensure};
use git2::{ObjectType, Oid};
use std::{collections::HashSet, fs, path::Path};

#[derive(Clone)]
pub struct Item {
    pub path: String,
    pub kind: &'static str,
    hash: Option<Oid>,
    file: Option<local::File>,
}

impl Item {
    fn inspect(
        root: &Path,
        path: String,
        file: Option<local::File>,
        outputs: &Outputs,
    ) -> Result<Option<Self>> {
        if !input_file(root, &path) {
            return Ok(None);
        }
        let hash = if file.as_ref().is_some_and(|f| f.kind == "Deleted") {
            None
        } else {
            let disk = project::project_path(root, &path)?;
            let meta = disk.metadata()?;
            if !meta.is_file() || meta.len() > 100 * 1024 * 1024 || outputs.contains(&path, &meta) {
                return Ok(None);
            }
            let bytes = fs::read(disk)?;
            if privacy::credential(&bytes) {
                return Ok(None);
            }
            Some(Oid::hash_object(ObjectType::Blob, &bytes)?)
        };
        let kind = match file.as_ref().map(|f| f.kind) {
            Some("Modified") => "Edited",
            Some("Deleted") => "Removed",
            _ => "Added",
        };
        Ok(Some(Self {
            path,
            kind,
            hash,
            file,
        }))
    }

    pub fn preview(&self, root: &Path) -> Result<EditPreview> {
        if let Some(file) = &self.file {
            return file.preview(root);
        }
        let path = project::project_path(root, &self.path)?;
        ensure!(
            path.metadata()?.len() <= 2 * 1024 * 1024,
            "Preview unavailable for large files."
        );
        let bytes = fs::read(path)?;
        ensure!(
            Some(Oid::hash_object(ObjectType::Blob, &bytes)?) == self.hash
                && !privacy::credential(&bytes),
            "File changed. Check for updates."
        );
        ensure!(
            !bytes.contains(&0),
            "Binary file. Open the file in Prism to inspect it."
        );
        Ok(Proposal {
            path: self.path.clone(),
            before: None,
            after: String::from_utf8(bytes)?,
            tool: "GitHub".into(),
        }
        .preview())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Staged,
    Existing,
    LocalEdits,
}

pub struct Review {
    pub files: Vec<Item>,
    pub skipped: usize,
    pub destination: Option<String>,
    pub private: Option<bool>,
    pub identity: Option<(String, String)>,
    pub incoming: sync::Summary,
    pub outgoing: sync::Summary,
    pub target: Option<sync::Target>,
    pub blocked: Option<Block>,
    remote: Option<Remote>,
    head: Option<local::Head>,
}

impl Review {
    pub fn branch(&self) -> &str {
        self.target
            .as_ref()
            .map(|t| t.upstream.as_str())
            .or_else(|| self.head.as_ref().map(local::Head::title))
            .unwrap_or("main")
    }
    pub fn diverged(&self) -> bool {
        self.incoming.count > 0 && (self.outgoing.count > 0 || !self.files.is_empty())
    }
    pub fn pending(&self) -> bool {
        self.outgoing.count > 0 || !self.files.is_empty()
    }
}

fn identity(repo: Option<&git2::Repository>) -> Option<(String, String)> {
    let cfg = match repo {
        Some(repo) => repo.config().ok()?,
        None => git2::Config::open_default().ok()?,
    };
    let name = cfg.get_string("user.name").ok()?;
    let email = cfg.get_string("user.email").ok()?;
    (!name.trim().is_empty() && !email.trim().is_empty()).then_some((name, email))
}

pub fn inspect(root: &Path, account: Option<&Account>) -> Result<Review> {
    let outputs = Archive::new(root).known_outputs().unwrap_or_default();
    let mut review = Review {
        files: vec![],
        skipped: 0,
        destination: None,
        private: None,
        identity: None,
        incoming: Default::default(),
        outgoing: Default::default(),
        target: None,
        blocked: None,
        remote: None,
        head: None,
    };
    if !root.join(".git").try_exists()? {
        review.identity = identity(None);
        for item in ignore::WalkBuilder::new(root)
            .require_git(false)
            .parents(false)
            .git_global(false)
            .ignore(false)
            .build()
        {
            let item = item?;
            if !item.file_type().is_some_and(|m| m.is_file()) {
                continue;
            }
            let path = relative(
                item.path()
                    .strip_prefix(root)?
                    .to_str()
                    .context("Invalid file name")?,
            );
            if let Some(file) = Item::inspect(root, path, None, &outputs)? {
                review.files.push(file);
            } else {
                review.skipped += 1;
            }
        }
        review.files.sort_by(|a, b| a.path.cmp(&b.path));
        return Ok(review);
    }
    let repo = repository(root)?;
    let changes = local::changes(root)?;
    review.head = Some(changes.head.clone());
    review.identity = identity(Some(&repo));
    if !changes.untouched() || changes.head.branch.is_none() {
        review.blocked = Some(Block::Staged);
    }
    review.skipped = changes.skipped;
    for entry in changes.unstaged {
        if let Some(file) = Item::inspect(root, entry.path.clone(), Some(entry), &outputs)? {
            review.files.push(file);
        } else {
            review.skipped += 1;
        }
    }
    if repo.remotes()?.is_empty() {
        if let Some(id) = changes.head.id {
            review.outgoing = sync::summary(&repo, id, None, None)?;
        }
        return Ok(review);
    }
    let remote = Remote::configured(&repo)?;
    let full_name = remote.github_name()?.to_owned();
    if let Some(account) = account {
        review.private = Some(account.repository(&full_name)?.private);
    }
    review.destination = Some(full_name);
    review.remote = Some(remote.clone());
    if changes.head.id.is_none() {
        if remote.branch_exists(root, changes.head.title(), account)? {
            review.blocked = Some(Block::Existing);
        }
        return Ok(review);
    }
    let target = sync::status(root)?.allowed(sync::Action::Fetch)?.clone();
    ensure!(
        target.remote == remote
            && Some(target.local) == changes.head.id
            && target.branch == changes.head.title()
            && target.push_remote_matches,
        "The destination has changed. Review it in Advanced Git."
    );
    if target.fetched.is_some() || remote.branch_exists(root, &target.upstream, account)? {
        sync::fetch(root, &target, account)?;
    }
    let state = sync::status(root)?;
    let cmp = state.comparison.map_err(anyhow::Error::msg)?;
    let mut expected = target;
    expected.fetched = cmp.target.fetched;
    ensure!(
        expected == cmp.target,
        "The project changed. Check for updates again."
    );
    review.target = Some(cmp.target);
    review.incoming = cmp.incoming;
    review.outgoing = cmp.outgoing;
    if review.incoming.count > 0 && (state.work.staged > 0 || state.work.modified > 0) {
        review.blocked.get_or_insert(Block::LocalEdits);
    }
    Ok(review)
}

pub struct Send {
    pub create: Option<NewRepository>,
    pub paths: HashSet<String>,
    pub message: String,
    pub identity: (String, String),
}

type SelectedFiles = Vec<(String, Option<Oid>)>;

impl Send {
    // Validate locally before changing screens, creating a repository or
    // writing an index. Keep invalid form input available for correction.
    pub fn validate(&self, review: &Review) -> Result<(SelectedFiles, String)> {
        if let Some(project) = &self.create {
            project.validate()?;
            ensure!(
                review.remote.is_none(),
                "This project is already connected."
            );
        } else {
            ensure!(review.remote.is_some(), "Create a GitHub repository first.");
        }
        ensure!(
            review.blocked.is_none() && review.incoming.count == 0,
            "Review both versions first."
        );
        let selected: Vec<_> = review
            .files
            .iter()
            .filter(|f| self.paths.contains(&f.path))
            .map(|f| (f.path.clone(), f.hash))
            .collect();
        ensure!(
            selected.len() == self.paths.len()
                && (!selected.is_empty() || review.outgoing.count > 0),
            "Select files to send."
        );
        let message = match (self.message.trim(), selected.as_slice()) {
            ("", [(name, _)]) => format!("Update {name}"),
            ("", _) => format!("Update {} manuscript files", selected.len()),
            (text, _) => text.to_owned(),
        };
        ensure!(
            !message.contains('\0') && !privacy::credential(message.as_bytes()),
            "Remove possible credentials from the description."
        );
        if !selected.is_empty() {
            let (name, email) = &self.identity;
            ensure!(
                !name.trim().is_empty()
                    && email.contains('@')
                    && !email.chars().any(char::is_whitespace)
                    && ![name, email]
                        .iter()
                        .any(|v| v.contains(['<', '>', '\n', '\r', '\0'])
                            || privacy::credential(v.as_bytes())),
                "Enter a valid author name and email."
            );
            git2::Signature::now(name, email)?;
        }
        Ok((selected, message))
    }
}

pub fn send(root: &Path, review: &Review, request: &Send, account: Option<&Account>) -> Result<()> {
    send_with(root, review, request, account, |project| {
        account
            .context("Connect GitHub first.")?
            .create(root, project)
    })
}

fn send_with(
    root: &Path,
    review: &Review,
    request: &Send,
    account: Option<&Account>,
    create: impl FnOnce(&NewRepository) -> Result<String>,
) -> Result<()> {
    let (selected, message) = request.validate(review)?;
    for (name, hash) in &selected {
        let path = project::project_path(root, name)?;
        ensure!(
            match hash {
                Some(oid) => path.is_file() && Oid::hash_file(ObjectType::Blob, &path)? == *oid,
                None => !path.try_exists()?,
            },
            "{name} changed. Review the files again."
        );
    }
    if let Some(head) = &review.head {
        let repo = repository(root)?;
        ensure!(
            local::Head::read(&repo)? == *head && local::changes(root)?.untouched(),
            "Local changes need another review."
        );
        if let Some(id) = head.id {
            privacy::publication(&repo, id)?;
        }
        if let Some(target) = &review.target {
            ensure!(
                sync::status(root)?.allowed(sync::Action::Fetch)? == target,
                "Destination changed. Review again."
            );
        }
    } else {
        ensure!(
            !root.join(".git").try_exists()?,
            "Git was initialized elsewhere. Review again."
        );
    }
    let remote = if let Some(project) = &request.create {
        let created = create(project)?;
        let remote = Remote::configured(&repository(root)?)?;
        ensure!(
            remote.github_name()?.eq_ignore_ascii_case(&created),
            "Review the new destination."
        );
        remote
    } else {
        let remote = review
            .remote
            .clone()
            .context("Create a GitHub repository first.")?;
        ensure!(
            remote == Remote::configured(&repository(root)?)?,
            "GitHub destination changed. Review again."
        );
        if let Some(account) = account {
            ensure!(
                Some(account.repository(remote.github_name()?)?.private) == review.private,
                "Repository visibility changed. Review again."
            );
        }
        remote
    };
    let repo = repository(root)?;
    let changes = local::changes(root)?;
    let head = review.head.clone().unwrap_or(local::Head {
        branch: Some("main".into()),
        id: None,
    });
    ensure!(
        head == changes.head && changes.untouched(),
        "Project changed. Review again."
    );
    let id = if selected.is_empty() {
        head.id.context("Select files for the first version.")?
    } else {
        if review.identity.is_none() {
            let mut local = repo.config()?.open_level(git2::ConfigLevel::Local)?;
            local.set_str("user.name", &request.identity.0)?;
            local.set_str("user.email", &request.identity.1)?;
        }
        ensure!(
            identity(Some(&repo)).as_ref() == Some(&request.identity),
            "Author changed. Review again."
        );
        changes.write_commit(root, &message, Some(&selected))?
    };
    let state = sync::status(root)?;
    let target = state.allowed(sync::Action::Push)?;
    ensure!(
        target.local == id
            && target.remote == remote
            && target.upstream == review.branch()
            && target.fetched == review.target.as_ref().and_then(|t| t.fetched),
        "Changes saved locally. Review the destination again."
    );
    sync::push(root, target, account)
        .context("Changes saved locally. Check GitHub before retrying.")
}

#[cfg(test)]
mod tests;
