//! Project Git only. Never discover an ancestor repository.
pub mod branches;
pub mod changes;
pub mod comments;
#[cfg(any(test, feature = "visual-tests"))]
pub(crate) mod fixture;
pub mod guided;
pub mod local;
pub(crate) mod privacy;
pub(crate) mod remote;
pub mod sync;
use anyhow::{Context, Result, ensure};
use git2::{Repository, RepositoryOpenFlags};
use std::path::Path;

pub(crate) fn repository(root: &Path) -> Result<Repository> {
    let root = root.canonicalize()?;
    let dot = root.join(".git");
    ensure!(
        dot.exists() && !dot.is_symlink(),
        "Open the top-level folder of a Git checkout."
    );
    let repo = Repository::open_ext(
        &root,
        RepositoryOpenFlags::NO_SEARCH,
        std::iter::empty::<&Path>(),
    )
    .context("Cannot open this Git project.")?;
    ensure!(
        !repo.is_bare()
            && repo.workdir().and_then(|p| p.canonicalize().ok()).as_ref() == Some(&root),
        "Select the Git working directory."
    );
    for dir in [repo.path(), repo.commondir()] {
        let path = dir.canonicalize()?;
        ensure!(
            !path
                .components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case(".prism")),
            "Open the project checkout, not a private repository."
        );
    }
    Ok(repo)
}

fn valid_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 2048
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|s| {
            !s.is_empty()
                && !s.starts_with('.')
                && !s.ends_with(['.', ' '])
                && !s.eq_ignore_ascii_case("node_modules")
        })
}
pub(crate) fn relative(path: &str) -> String {
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    }
}
