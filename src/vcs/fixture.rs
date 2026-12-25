//! Git fixtures create their own checkout inside a temporary test directory.
use super::*;
use git2::{Oid, RepositoryInitOptions, Signature};
#[cfg(test)]
use std::{fs, path::PathBuf};

pub fn init(root: &Path, files: &[&str]) -> Result<Oid> {
    ensure!(!root.join(".git").exists(), "Test checkout already exists");
    let mut options = RepositoryInitOptions::new();
    options.initial_head("main");
    let repo = Repository::init_opts(root, &options)?;
    repo.config()?.set_str("user.name", "Test Author")?;
    commit(root, files)
}

pub fn commit(root: &Path, files: &[&str]) -> Result<Oid> {
    let repo = repository(root)?;
    let mut index = repo.index()?;
    for name in files {
        index.add_path(Path::new(name))?;
    }
    index.write()?;
    let tree = repo.find_tree(index.write_tree()?)?;
    let signature = Signature::now("Test Author", "author@example.invalid")?;
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    Ok(repo.commit(
        Some("HEAD"),
        &signature,
        &signature,
        "Test manuscript",
        &tree,
        &parent.iter().collect::<Vec<_>>(),
    )?)
}

#[cfg(test)]
pub fn pair() -> Result<(tempfile::TempDir, PathBuf, PathBuf, PathBuf)> {
    let dir = tempfile::tempdir()?;
    let left = dir.path().join("left");
    let right = dir.path().join("right");
    let bare = dir.path().join("shared.git");
    fs::create_dir(&left)?;
    fs::write(
        left.join("main.tex"),
        "First line\nSelected claim.\nLast line\n",
    )?;
    fs::write(left.join("chapter.tex"), "A chapter.\n")?;
    init(&left, &["main.tex", "chapter.tex"])?;
    let repo = repository(&left)?;
    let remote = Repository::init_bare(&bare)?;
    remote.set_head("refs/heads/main")?;
    repo.remote("origin", bare.to_str().unwrap())?
        .push(&["refs/heads/main:refs/heads/main"], None)?;
    let cloned = Repository::clone(bare.to_str().unwrap(), &right)?;
    cloned.config()?.set_str("user.name", "Collaborator")?;
    Ok((dir, left, right, bare))
}
