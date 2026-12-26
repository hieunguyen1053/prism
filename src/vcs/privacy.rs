//! A push publishes reachable history, including files deleted in later commits.
//! Refuse private paths, symlinks and recognizable credentials before transfer.
use anyhow::{Context, Result, ensure};
use git2::{Oid, Repository};
use regex::bytes::Regex;
use std::{collections::HashSet, sync::LazyLock};

pub(crate) fn credential(bytes: &[u8]) -> bool {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i-u)-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----",
            r"|\b(?:github_pat_|gh[pousr]_|sk-(?:proj-)?)[A-Za-z0-9_-]{20,}",
            r"|https?://[^\s/@]{1,128}:[^\s/@]{1,256}@",
            r#"|(?:api[_-]?key|client[_-]?secret|password|access[_-]?token|refresh[_-]?token)["']?\s*[:=]\s*["']?[a-z0-9._/+~-]{12,}"#,
            r"|(?:authorization\s*:\s*bearer\s+)[a-z0-9._/+~-]{12,}"
        )).expect("fixed credential pattern")
    });
    PATTERN.is_match(bytes)
}

fn public_component(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if name.is_empty()
        || name.contains([':', '\\'])
        || name.ends_with(['.', ' '])
        || name.chars().any(char::is_control)
        || credential(name.as_bytes())
    {
        return false;
    }
    if name.starts_with('.')
        && !matches!(
            name.as_str(),
            ".gitignore" | ".editorconfig" | ".gitattributes" | ".github"
        )
    {
        return false;
    }
    if matches!(
        name.as_str(),
        "prism-comments.json"
            | "history.git"
            | "id_rsa"
            | "id_ed25519"
            | "id_dsa"
            | "id_ecdsa"
            | "credentials"
            | "secrets"
            | "token"
    ) {
        return false;
    }
    ![
        "credentials.",
        "secrets.",
        "token.",
        "service-account.",
        "client_secret",
    ]
    .iter()
    .any(|start| name.starts_with(start))
        && ![
            ".key",
            ".pem",
            ".pfx",
            ".p12",
            ".keychain",
            ".env",
            ".jks",
            ".kdbx",
        ]
        .iter()
        .any(|end| name.ends_with(end))
}

pub(crate) fn visible(path: &str) -> bool {
    path.len() <= 2048 && path.trim_end_matches('/').split('/').all(public_component)
}

#[derive(Default)]
struct Checked {
    seen: HashSet<Oid>,
    bytes: usize,
    entries: usize,
}
impl Checked {
    fn inspect(&mut self, repo: &Repository, tree: Oid, depth: usize) -> Result<()> {
        ensure!(
            depth <= 64,
            "Deep directory tree. Review the project with Git."
        );
        if !self.seen.insert(tree) {
            return Ok(());
        }
        for entry in &repo.find_tree(tree)? {
            self.entries += 1;
            ensure!(
                self.entries <= 2_000_000,
                "Large history. Review it with Git before syncing."
            );
            ensure!(
                entry.name().is_some_and(public_component),
                "Private or unsupported files in Git history. Review them in Git before syncing."
            );
            match entry.filemode() {
                0o040000 => self.inspect(repo, entry.id(), depth + 1)?,
                0o100644 | 0o100755 => {
                    if self.seen.insert(entry.id()) {
                        let (size, _) = repo.odb()?.read_header(entry.id())?;
                        self.bytes = self.bytes.saturating_add(size);
                        ensure!(
                            size <= 100 * 1024 * 1024 && self.bytes <= 1024 * 1024 * 1024,
                            "Large Git objects. Review the history in Git before syncing."
                        );
                        let blob = repo.find_blob(entry.id())?;
                        ensure!(
                            !credential(blob.content()),
                            "Possible credential in Git history. Review and remove it in Git before syncing."
                        );
                    }
                }
                _ => anyhow::bail!("Review symbolic links and submodules in Git before syncing."),
            }
        }
        Ok(())
    }
}

pub(super) fn publication(repo: &Repository, head: Oid) -> Result<()> {
    // An upstream ref may have been rewritten or point at another server.
    // Inspect all reachable commits, even on the first push to a new branch.
    ensure!(
        !repo.is_shallow(),
        "Review the full project history in Git before pushing."
    );
    let mut checked = Checked::default();
    let mut walk = repo.revwalk()?;
    walk.push(head)?;
    for (i, id) in walk.enumerate() {
        ensure!(
            i < 50_000,
            "Large history. Review it with Git before publishing."
        );
        let commit = repo.find_commit(id?)?;
        ensure!(
            !credential(commit.message_raw_bytes()) && !credential(commit.raw_header_bytes()),
            "Possible credential in commit metadata. Review history before publishing."
        );
        checked.inspect(repo, commit.tree_id(), 0)?;
    }
    Ok(())
}

pub(crate) fn checkout(repo: &Repository, head: Oid) -> Result<()> {
    Checked::default().inspect(
        repo,
        repo.find_commit(head)
            .context("Fetch the selected branch first.")?
            .tree_id(),
        0,
    )
}
