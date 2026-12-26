//! Branch and tag operations are independent of the GitHub account. Remote
//! branches can be fetched and tracked without publishing local work.
use super::{local::Head, privacy, remote::Remote, repository, sync};
use anyhow::{Context, Result, ensure};
use git2::{BranchType, Oid, Reference, Repository};
use std::path::Path;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Branch {
    pub name: String,
    pub tip: Oid,
    pub remote: bool,
    pub upstream: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Tag {
    pub name: String,
    /// May be the tag object itself for an annotated tag.
    pub object: Oid,
    pub commit: Oid,
}

pub fn tags(repo: &Repository) -> Result<Vec<Tag>> {
    let mut tags = vec![];
    for reference in repo.references_glob("refs/tags/*")? {
        let reference = reference?;
        if let (Some(name), Some(object), Ok(commit)) = (
            reference.name().and_then(|s| s.strip_prefix("refs/tags/")),
            reference.target(),
            reference.peel_to_commit(),
        ) && valid_tag(name)
        {
            tags.push(Tag {
                name: name.into(),
                object,
                commit: commit.id(),
            });
        }
    }
    tags.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(tags)
}

pub struct Branches {
    pub head: Head,
    pub branches: Vec<Branch>,
    pub tags: Vec<Tag>,
    pub remote: Option<Remote>,
}

pub fn list(root: &Path) -> Result<Branches> {
    let repo = repository(root)?;
    let mut branches = vec![];
    for item in repo.branches(None)? {
        let (branch, kind) = item?;
        let (Some(name), Some(tip)) = (branch.name()?, branch.get().target()) else {
            continue;
        };
        if !sync::valid_branch(name) {
            continue;
        }
        let upstream = branch
            .upstream()
            .ok()
            .and_then(|b| b.name().ok().flatten().map(String::from))
            .filter(|name| sync::valid_branch(name));
        branches.push(Branch {
            name: name.into(),
            tip,
            remote: kind == BranchType::Remote,
            upstream,
        });
    }
    branches.sort_by(|a, b| (a.remote, &a.name).cmp(&(b.remote, &b.name)));
    Ok(Branches {
        head: Head::read(&repo)?,
        branches,
        tags: tags(&repo)?,
        remote: Remote::configured(&repo).ok(),
    })
}

pub fn create(root: &Path, expected: &Head, name: &str, track: Option<&Branch>) -> Result<()> {
    ensure!(
        sync::valid_branch(name) && git2::Branch::name_is_valid(name)?,
        "Enter a valid branch name."
    );
    let repo = repository(root)?;
    let _lock = expected.lock(&repo)?;
    ensure!(
        expected.branch.as_deref() != Some(name),
        "Choose a new branch name."
    );
    let id = if let Some(source) = track {
        ensure!(
            source.remote
                && repo
                    .find_branch(&source.name, BranchType::Remote)?
                    .get()
                    .target()
                    == Some(source.tip),
            "Remote branch changed. Refresh and review it."
        );
        source.tip
    } else {
        expected
            .id
            .context("Create an initial commit before branching.")?
    };
    let mut branch = repo
        .branch(name, &repo.find_commit(id)?, false)
        .context("Cannot create this branch. Check for a duplicate name.")?;
    if let Some(source) = track {
        branch
            .set_upstream(Some(&source.name))
            .context("Branch created, but the upstream could not be set. Configure it in Git.")?;
    }
    Ok(())
}

fn available(repo: &Repository, branch: &Branch) -> Result<()> {
    ensure!(
        !branch.remote
            && repo
                .find_branch(&branch.name, BranchType::Local)?
                .get()
                .target()
                == Some(branch.tip),
        "Branch changed. Refresh before continuing."
    );
    let name = format!("refs/heads/{}", branch.name);
    let check = |other: &Repository| -> Result<()> {
        ensure!(
            other.find_reference("HEAD")?.symbolic_target() != Some(&name),
            "Branch already checked out in a worktree."
        );
        Ok(())
    };
    check(&Repository::open(repo.commondir())?)?;
    for worktree in repo.worktrees()?.iter() {
        let tree = repo.find_worktree(worktree.context("Invalid worktree")?)?;
        check(&Repository::open_from_worktree(&tree)?)?;
    }
    Ok(())
}

pub fn switch(root: &Path, expected: &Head, branch: &Branch) -> Result<Vec<String>> {
    let repo = repository(root)?;
    let current = expected
        .id
        .context("Create an initial commit before switching branches.")?;
    ensure!(
        !branch.remote && expected.branch.as_ref() != Some(&branch.name),
        "Select a different local branch."
    );
    let mut tx = expected.lock(&repo)?;
    let target = format!("refs/heads/{}", branch.name);
    tx.lock_ref(&target)?;
    available(&repo, branch)?;
    privacy::checkout(&repo, branch.tip)?;
    privacy::checkout(&repo, current)?;
    tx.set_symbolic_target(
        "HEAD",
        &target,
        None,
        &format!(
            "checkout: moving from {} to {}",
            expected.title(),
            branch.name
        ),
    )?;
    let removed = sync::checkout(&repo, root, current, branch.tip, true)?;
    tx.commit()
        .context("Files updated, but HEAD could not be switched. Inspect Git status.")?;
    Ok(removed)
}

pub fn delete(root: &Path, expected: &Head, branch: &Branch) -> Result<()> {
    let repo = repository(root)?;
    let _lock = expected.lock(&repo)?;
    available(&repo, branch)?;
    let current = expected.id.context("Select a branch with a commit.")?;
    ensure!(
        branch.tip == current || repo.graph_descendant_of(current, branch.tip)?,
        "This branch has unmerged work. Merge it in Git first."
    );
    repo.find_branch(&branch.name, BranchType::Local)?
        .delete()?;
    Ok(())
}

pub fn fetch(root: &Path, remote: &Remote, account: Option<&crate::github::Account>) -> Result<()> {
    ensure!(
        Remote::configured(&repository(root)?)? == *remote,
        "Remote changed. Review again."
    );
    remote.fetch(
        root,
        "refs/heads/*",
        &format!("refs/remotes/{}/*", remote.name),
        account,
    )
}

fn valid_tag(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !privacy::credential(name.as_bytes())
        && Reference::is_valid_name(&format!("refs/tags/{name}"))
}

pub fn create_tag(root: &Path, id: &str, name: &str) -> Result<()> {
    ensure!(valid_tag(name), "Enter a valid Git tag name.");
    let repo = repository(root)?;
    let commit = repo.find_commit(Oid::from_str(id)?)?;
    repo.tag_lightweight(name, commit.as_object(), false)
        .context("Cannot create this tag. Check for a duplicate name.")?;
    Ok(())
}

pub fn delete_tag(root: &Path, tag: &Tag) -> Result<()> {
    let repo = repository(root)?;
    let name = format!("refs/tags/{}", tag.name);
    let mut transaction = repo.transaction()?;
    transaction.lock_ref(&name)?;
    ensure!(
        repo.find_reference(&name)?.target() == Some(tag.object),
        "Tag changed. Review again."
    );
    transaction.remove(&name)?;
    transaction.commit()?;
    Ok(())
}

pub fn push_tag(
    root: &Path,
    remote: &Remote,
    tag: &Tag,
    account: Option<&crate::github::Account>,
) -> Result<()> {
    let repo = repository(root)?;
    let name = format!("refs/tags/{}", tag.name);
    ensure!(
        remote.same_endpoint()
            && Remote::configured(&repo)? == *remote
            && tags(&repo)?.contains(tag),
        "Tag or destination changed. Review again."
    );
    privacy::publication(&repo, tag.commit)?;
    if tag.object != tag.commit {
        let object = repo.find_tag(tag.object)?;
        ensure!(
            object.target_id() == tag.commit
                && !privacy::credential(repo.odb()?.read(tag.object)?.data()),
            "Review this annotated tag in Git before publishing."
        );
    }
    remote.push(root, tag.object, &name, account)
}
