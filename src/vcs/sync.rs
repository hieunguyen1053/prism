//! Compare a project branch to the last fetched upstream. Reading status never
//! contacts a remote. Fetch, fast-forward and publication are separate actions.
use super::{privacy, relative, remote::Remote, repository};
use crate::review::{EditPreview, Proposal};
use anyhow::{Context, Result, bail, ensure};
use git2::{
    Delta, ErrorCode, Oid, Reference, Repository, RepositoryState, StatusOptions,
    build::CheckoutBuilder,
};
use std::path::Path;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Fetch,
    Pull,
    Push,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    pub branch: String,
    pub local: Oid,
    pub remote: Remote,
    pub upstream: String,
    pub fetched: Option<Oid>,
    pub set_upstream: bool,
    pub(super) push_remote_matches: bool,
}

impl Target {
    pub fn name(&self) -> String {
        format!("{}/{}", self.remote.name, self.upstream)
    }
    fn tracking_ref(&self) -> String {
        format!("refs/remotes/{}", self.name())
    }
    fn remote_ref(&self) -> String {
        format!("refs/heads/{}", self.upstream)
    }
}

pub struct Status {
    pub branch: String,
    pub local: Option<Oid>,
    pub has_remote: bool,
    pub destination: Option<String>,
    pub work: Worktree,
    pub comparison: Result<Comparison, String>,
}

#[derive(Default)]
pub struct Worktree {
    pub staged: usize,
    pub modified: usize,
    pub untracked: usize,
    pub conflicts: usize,
    pub in_progress: bool,
    pub paths: Vec<String>,
}

pub struct Comparison {
    pub target: Target,
    pub incoming: Summary,
    pub outgoing: Summary,
}

#[derive(Default)]
pub struct Summary {
    pub count: usize,
    pub commits: Vec<String>,
    pub files: Vec<File>,
    pub total_files: usize,
}

#[derive(Clone)]
pub struct File {
    pub path: String,
    pub kind: &'static str,
    before: Option<Oid>,
    after: Option<Oid>,
}

impl File {
    pub fn preview(&self, root: &Path) -> Result<EditPreview> {
        let repo = repository(root)?;
        let text = |id: Oid| -> Result<String> {
            let (size, _) = repo.odb()?.read_header(id)?;
            ensure!(size <= 2 * 1024 * 1024, "Large file. Review it in Git.");
            let blob = repo.find_blob(id)?;
            ensure!(!blob.is_binary(), "Binary file. Review it in Git.");
            ensure!(
                !privacy::credential(blob.content()),
                "Preview hidden for a possible credential."
            );
            Ok(std::str::from_utf8(blob.content())
                .context("Preview requires UTF-8 text.")?
                .to_owned())
        };
        let proposal = Proposal {
            path: self.path.clone(),
            before: self.before.map(text).transpose()?,
            after: self.after.map(text).transpose()?.unwrap_or_default(),
            tool: "Git".into(),
        };
        Ok(proposal.preview())
    }
}

pub(crate) fn worktree(repo: &Repository) -> Result<Worktree> {
    use git2::Status as S;
    let mut options = StatusOptions::new();
    options
        .update_index(false)
        .include_ignored(false)
        .include_untracked(true)
        .recurse_untracked_dirs(false)
        .exclude_submodules(true)
        .include_unreadable(true);
    let mut work = Worktree {
        in_progress: repo.state() != RepositoryState::Clean
            || repo.path().join("index.lock").try_exists()?,
        ..Default::default()
    };
    let staged = S::INDEX_NEW
        | S::INDEX_DELETED
        | S::INDEX_MODIFIED
        | S::INDEX_RENAMED
        | S::INDEX_TYPECHANGE;
    let modified =
        S::WT_DELETED | S::WT_MODIFIED | S::WT_RENAMED | S::WT_TYPECHANGE | S::WT_UNREADABLE;
    for e in repo.statuses(Some(&mut options))?.iter() {
        let status = e.status();
        let path = e.path().filter(|p| privacy::visible(p));
        if status == S::WT_NEW && path.is_none() {
            continue;
        }
        work.staged += usize::from(status.intersects(staged));
        work.modified += usize::from(status.intersects(modified));
        work.untracked += usize::from(status.is_wt_new());
        work.conflicts += usize::from(status.is_conflicted());
        if work.paths.len() < 16 {
            let kind = if status.is_conflicted() {
                "Conflict"
            } else if status.intersects(staged) && status.intersects(modified | S::WT_NEW) {
                "Staged + edited"
            } else if status.intersects(staged) {
                "Staged"
            } else if status.is_wt_new() {
                "Untracked"
            } else if status.is_wt_deleted() {
                "Deleted"
            } else {
                "Modified"
            };
            work.paths
                .push(format!("{kind}  ·  {}", path.unwrap_or("Private path")));
        }
    }
    Ok(work)
}

pub(super) fn valid_branch(branch: &str) -> bool {
    !branch.is_empty()
        && branch.len() <= 256
        && !branch.starts_with('-')
        && !branch.starts_with("refs/")
        && !branch.eq_ignore_ascii_case("prism-comments") // Reserved by older discussion clients.
        && !branch.eq_ignore_ascii_case("HEAD")
        && !privacy::credential(branch.as_bytes())
        && Reference::is_valid_name(&format!("refs/heads/{branch}"))
}

fn target(repo: &Repository) -> Result<Target> {
    let head = repo
        .head()
        .context("Create the first commit in Changes before syncing.")?;
    ensure!(
        head.is_branch(),
        "Detached HEAD. Check out a project branch in Git."
    );
    let branch = head
        .shorthand()
        .filter(|name| valid_branch(name))
        .context("Select a manuscript branch in Git.")?;
    let local = head.peel_to_commit()?.id();
    let remote = Remote::configured(repo)?;
    let config = repo.config()?;
    let merge_key = format!("branch.{branch}.merge");
    let missing = |key: &str| {
        config
            .get_entry(key)
            .is_err_and(|e| e.code() == ErrorCode::NotFound)
    };
    let set_upstream = missing(&merge_key) && missing(&format!("branch.{branch}.remote"));
    let upstream = match config.get_string(&merge_key) {
        Ok(s) => s
            .strip_prefix("refs/heads/")
            .filter(|name| valid_branch(name))
            .context("Choose a manuscript branch as upstream.")?
            .to_owned(),
        Err(e) if e.code() == ErrorCode::NotFound => branch.to_owned(),
        _ => bail!("Cannot read the upstream branch."),
    };
    let push_remote_matches = config
        .get_string(&format!("branch.{branch}.pushRemote"))
        .or_else(|_| config.get_string("remote.pushDefault"))
        .map_or(true, |name| name == remote.name);
    let mut value = Target {
        branch: branch.to_owned(),
        local,
        remote,
        upstream,
        fetched: None,
        set_upstream,
        push_remote_matches,
    };
    let tracking = value.tracking_ref();
    ensure!(
        Reference::is_valid_name(&tracking),
        "Invalid Git tracking branch."
    );
    match repo.find_reference(&tracking) {
        Ok(reference) => {
            let id = reference
                .target()
                .context("Choose a direct tracking branch in Git.")?;
            repo.find_commit(id)
                .context("Tracking branch missing a commit. Fetch with Git first.")?;
            value.fetched = Some(id);
        }
        Err(e) if e.code() == ErrorCode::NotFound => (),
        Err(_) => bail!("Cannot read the tracking branch."),
    }
    Ok(value)
}

pub(super) fn summary(
    repo: &Repository,
    tip: Oid,
    other: Option<Oid>,
    base: Option<Oid>,
) -> Result<Summary> {
    let mut walk = repo.revwalk()?;
    walk.push(tip)?;
    if let Some(id) = other {
        walk.hide(id)?;
    }
    let mut summary = Summary::default();
    for id in walk {
        let id = id?;
        summary.count += 1;
        if summary.commits.len() == 8 {
            continue;
        }
        let commit = repo.find_commit(id)?;
        let title = commit
            .summary()
            .filter(|s| !privacy::credential(s.as_bytes()))
            .unwrap_or("Commit");
        summary.commits.push(format!(
            "{}  {}",
            &id.to_string()[..8],
            title
                .chars()
                .filter(|c| !c.is_control())
                .take(140)
                .collect::<String>()
        ));
    }
    if summary.count == 0 {
        return Ok(summary);
    }
    let before = base.map(|id| repo.find_commit(id)?.tree()).transpose()?;
    let after = repo.find_commit(tip)?.tree()?;
    let diff = repo.diff_tree_to_tree(before.as_ref(), Some(&after), None)?;
    summary.total_files = diff.deltas().len();
    for delta in diff.deltas() {
        if summary.files.len() == 32 {
            break;
        }
        let Some(path) = delta
            .new_file()
            .path()
            .or(delta.old_file().path())
            .and_then(Path::to_str)
            .map(relative)
            .filter(|s| privacy::visible(s))
        else {
            continue;
        };
        let kind = match delta.status() {
            Delta::Added => "Added",
            Delta::Deleted => "Deleted",
            _ => "Modified",
        };
        summary.files.push(File {
            path,
            kind,
            before: (!delta.old_file().id().is_zero()).then(|| delta.old_file().id()),
            after: (!delta.new_file().id().is_zero()).then(|| delta.new_file().id()),
        });
    }
    Ok(summary)
}

fn comparison(repo: &Repository) -> Result<Comparison> {
    let target = target(repo)?;
    let mut incoming = Summary::default();
    let mut outgoing = Summary::default();
    if target.fetched != Some(target.local) {
        let base = match target.fetched {
            Some(remote) => match repo.merge_base(target.local, remote) {
                Ok(id) => Some(id),
                Err(e) if e.code() == ErrorCode::NotFound => None,
                Err(e) => return Err(e.into()),
            },
            None => None,
        };
        if let Some(remote) = target.fetched {
            incoming = summary(repo, remote, Some(target.local), base)?;
        }
        outgoing = summary(repo, target.local, target.fetched, base)?;
    }
    Ok(Comparison {
        target,
        incoming,
        outgoing,
    })
}

pub fn status(root: &Path) -> Result<Status> {
    let repo = repository(root)?;
    let head = repo.find_reference("HEAD")?;
    let branch = head
        .symbolic_target()
        .and_then(|s| s.strip_prefix("refs/heads/"))
        .map(|s| {
            if privacy::credential(s.as_bytes()) {
                "Private branch"
            } else {
                s
            }
        })
        .unwrap_or("Detached HEAD")
        .to_owned();
    let local = head.resolve().ok().and_then(|r| r.target());
    Ok(Status {
        branch,
        local,
        has_remote: !repo.remotes()?.is_empty(),
        destination: Remote::configured(&repo).ok().map(|r| r.destination(false)),
        work: worktree(&repo)?,
        comparison: comparison(&repo).map_err(|e| e.to_string()),
    })
}

impl Status {
    pub fn allowed(&self, action: Action) -> Result<&Target> {
        let cmp = self
            .comparison
            .as_ref()
            .map_err(|message| anyhow::anyhow!("{message}"))?;
        if action == Action::Fetch {
            return Ok(&cmp.target);
        }
        ensure!(
            !self.work.in_progress && self.work.conflicts == 0,
            "Resolve conflicts or finish the Git operation first."
        );
        ensure!(
            cmp.incoming.count == 0 || cmp.outgoing.count == 0,
            "Branches diverged. Resolve the differences in Git and fetch again."
        );
        if action == Action::Pull {
            ensure!(
                cmp.incoming.count > 0 && cmp.outgoing.count == 0,
                "Fetch and review incoming commits before pulling."
            );
            ensure!(
                self.work.staged == 0 && self.work.modified == 0,
                "Commit or set aside tracked changes in Git before pulling."
            );
        } else {
            ensure!(
                cmp.outgoing.count > 0 && cmp.incoming.count == 0,
                "No outgoing commits are ready to publish."
            );
            ensure!(
                cmp.target.remote.same_endpoint() && cmp.target.push_remote_matches,
                "Fetch and push destinations differ. Review the destination in Git before publishing."
            );
        }
        Ok(&cmp.target)
    }
}

fn matches_preview(repo: &Repository, expected: &Target) -> Result<()> {
    ensure!(
        &target(repo)? == expected,
        "Branch, commit or remote changed. Review the updated comparison and confirm again."
    );
    Ok(())
}

pub fn fetch(
    root: &Path,
    expected: &Target,
    account: Option<&crate::github::Account>,
) -> Result<()> {
    let repo = repository(root)?;
    matches_preview(&repo, expected)?;
    expected.remote.fetch(
        root,
        &expected.remote_ref(),
        &expected.tracking_ref(),
        account,
    )
}

pub struct ReadyPull(Target);

/// Recheck the server before checkout. A newer commit requires a fresh preview.
/// The GUI checks unsaved buffers again after this network call returns.
pub fn prepare_pull(
    root: &Path,
    expected: &Target,
    account: Option<&crate::github::Account>,
) -> Result<ReadyPull> {
    let state = status(root)?;
    ensure!(
        state.allowed(Action::Pull)? == expected,
        "Branch changed. Review again before pulling."
    );
    fetch(root, expected, account)?;
    let repo = repository(root)?;
    matches_preview(&repo, expected)?;
    privacy::checkout(&repo, expected.local)?;
    privacy::checkout(
        &repo,
        expected.fetched.context("Fetch the upstream first.")?,
    )?;
    Ok(ReadyPull(expected.clone()))
}

pub fn push(
    root: &Path,
    expected: &Target,
    account: Option<&crate::github::Account>,
) -> Result<()> {
    let state = status(root)?;
    ensure!(
        state.allowed(Action::Push)? == expected,
        "Branch changed. Review again before pushing."
    );
    let repo = repository(root)?;
    privacy::publication(&repo, expected.local)?;
    matches_preview(&repo, expected)?;
    // The refspec contains the reviewed object id and one branch. Git rejects
    // a non-fast-forward even if another author pushed during this operation.
    expected
        .remote
        .push(root, expected.local, &expected.remote_ref(), account)?;
    let tracking = expected.tracking_ref();
    let log = "Prism: published reviewed branch";
    match expected.fetched {
        Some(old) => repo.reference_matching(&tracking, expected.local, true, old, log),
        None => repo.reference(&tracking, expected.local, false, log),
    }
    .context("Published. Fetch to refresh the local tracking branch.")?;
    // Equivalent to 'git push -u' for a branch without tracking configuration.
    // Leave any upstream chosen by another Git client during the push alone.
    if expected.set_upstream {
        let mut pushed = expected.clone();
        pushed.fetched = Some(expected.local);
        if target(&repo).is_ok_and(|current| current == pushed) {
            repo.find_branch(&expected.branch, git2::BranchType::Local)?
                .set_upstream(Some(&expected.name()))
                .context("Published. Set the upstream branch in Git to enable tracking.")?;
        }
    }
    Ok(())
}

impl ReadyPull {
    pub fn apply(self, root: &Path) -> Result<Vec<String>> {
        let expected = self.0;
        let repo = repository(root)?;
        let current = format!("refs/heads/{}", expected.branch);
        let mut transaction = repo.transaction()?;
        // Only the current local branch moves. Hold HEAD and both refs steady
        // from the last validation through the worktree and index update.
        for reference in ["HEAD", &current, &expected.tracking_ref()] {
            transaction
                .lock_ref(reference)
                .context("Git is busy. Refresh and retry.")?;
        }
        matches_preview(&repo, &expected)?;
        let work = worktree(&repo)?;
        ensure!(
            !work.in_progress
                && work.staged == 0
                && work.modified == 0
                && work.conflicts == 0
                && !repo.index()?.has_conflicts(),
            "The working tree or index changed. Review it in Git before pulling."
        );
        let incoming = expected.fetched.context("Fetch the upstream first.")?;
        ensure!(
            repo.graph_descendant_of(incoming, expected.local)?,
            "Pull requires a fast-forward. Resolve differences in Git."
        );
        let signature = repo
            .signature()
            .or_else(|_| git2::Signature::now("Prism", "prism@localhost"))?;
        transaction.set_target(
            &current,
            incoming,
            Some(&signature),
            "Prism: fast-forward reviewed branch",
        )?;
        let deleted = checkout(&repo, root, expected.local, incoming, true)?;
        transaction.commit().context(
            "Files updated but the branch could not advance. Inspect Git status before continuing.",
        )?;
        Ok(deleted)
    }
}

/// Shared, non-forcing checkout for pull, branch switch and worktree-only restore.
/// The caller holds the relevant reference locks. Never replace untracked files,
/// including ignored compiler output, or silently apply a sparse checkout.
pub(crate) fn checkout(
    repo: &Repository,
    root: &Path,
    original_id: Oid,
    incoming: Oid,
    update_index: bool,
) -> Result<Vec<String>> {
    let state = worktree(repo)?;
    ensure!(
        !state.in_progress && state.staged == 0 && state.modified == 0 && state.conflicts == 0,
        "Commit or set aside local changes and resolve conflicts before updating files."
    );
    let commit = repo.find_commit(incoming)?;
    let tree = commit.tree()?;
    let original = repo.find_commit(original_id)?.tree()?;
    let diff = repo.diff_tree_to_tree(Some(&original), Some(&tree), None)?;
    let index = repo.index()?;
    let mut deleted = Vec::new();
    for delta in diff.deltas() {
        let path = delta
            .new_file()
            .path()
            .and_then(Path::to_str)
            .context("Unsupported path. Review this change in Git.")?;
        let file = crate::project::project_path(root, path)?;
        if delta.status() == Delta::Added {
            ensure!(
                !file.try_exists()?,
                "An incoming file would replace a local file. Review the conflict in Git."
            );
        } else {
            let entry = index
                .get_path(Path::new(path), 0)
                .context("Index changed. Review it in Git.")?;
            ensure!(
                entry.id == delta.old_file().id()
                    && entry.flags & git2::IndexEntryFlag::VALID.bits() == 0
                    && entry.flags_extended & git2::IndexEntryExtendedFlag::SKIP_WORKTREE.bits()
                        == 0,
                "Review locally ignored or sparse checkout changes in Git before switching revisions."
            );
            if delta.status() == Delta::Deleted {
                deleted.push(relative(path));
            }
        }
    }
    let mut checkout = CheckoutBuilder::new();
    checkout
        .safe()
        .update_index(update_index)
        .overwrite_ignored(false)
        .remove_untracked(false)
        .allow_conflicts(false);
    repo.checkout_tree(tree.as_object(), Some(&mut checkout))
        .context(
            "Cannot update files safely. Check for conflicting local files or a locked index.",
        )?;
    Ok(deleted)
}
