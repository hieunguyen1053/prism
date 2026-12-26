use super::*;
use crate::vcs::fixture;

fn selection(review: &Review, paths: &[&str]) -> Send {
    Send {
        create: None,
        paths: paths.iter().map(|s| s.to_string()).collect(),
        message: String::new(),
        identity: review
            .identity
            .clone()
            .unwrap_or(("Researcher".into(), "test@example.invalid".into())),
    }
}

#[test]
fn review_is_read_only_and_skips_build_outputs_and_secrets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    for (path, data) in [
        ("main.tex", "paper"),
        ("figure.pdf", "plot"),
        ("main.pdf", "output"),
        ("main.aux", "build"),
        ("notes.tex", "api_key=abcdefghijklmn"),
        (".gitignore", "secret.tex"),
        ("secret.tex", "private"),
    ] {
        fs::write(p.join(path), data)?;
    }
    let r = inspect(p, None)?;
    assert_eq!(
        r.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
        ["figure.pdf", "main.tex"]
    );
    assert!(!p.join(".git").exists());
    Ok(())
}

#[test]
fn publish_selected_files_without_staging_the_rest() -> Result<()> {
    let (_dir, left, _, bare) = fixture::pair()?;
    fs::write(left.join("main.tex"), "new version")?;
    fs::write(left.join("chapter.tex"), "pending")?;
    let r = inspect(&left, None)?;
    assert_eq!(r.files.len(), 2);
    send(&left, &r, &selection(&r, &["main.tex"]), None)?;
    let remote = git2::Repository::open_bare(bare)?;
    let commit = remote.head()?.peel_to_commit()?;
    assert_eq!(commit.message(), Some("Update main.tex"));
    let data = |path: &str| -> Result<_> {
        Ok(remote
            .find_blob(commit.tree()?.get_path(Path::new(path))?.id())?
            .content()
            .to_vec())
    };
    assert_eq!(data("main.tex")?, b"new version");
    assert_eq!(data("chapter.tex")?, b"A chapter.\n");
    let remaining = inspect(&left, None)?;
    assert_eq!(remaining.files[0].path, "chapter.tex");
    assert_eq!(remaining.outgoing.count, 0);
    Ok(())
}

#[test]
fn staged_work_and_file_changes_abort_publication() -> Result<()> {
    let (_dir, left, _, _) = fixture::pair()?;
    fs::write(left.join("main.tex"), "new version")?;
    let r = inspect(&left, None)?;
    let request = selection(&r, &["main.tex"]);
    let before = fs::read(left.join(".git/index"))?;
    fs::write(left.join("main.tex"), "late change")?;
    assert!(send(&left, &r, &request, None).is_err());
    assert_eq!(before, fs::read(left.join(".git/index"))?);
    fs::write(left.join("main.tex"), "new version")?;
    local::changes(&left)?.stage(&left, None, true)?;
    let staged = fs::read(left.join(".git/index"))?;
    assert!(inspect(&left, None)?.blocked.is_some());
    assert!(send(&left, &r, &request, None).is_err());
    assert_eq!(staged, fs::read(left.join(".git/index"))?);
    Ok(())
}

#[test]
fn diverged_and_incoming_updates_are_not_sent_automatically() -> Result<()> {
    let (_dir, left, right, _) = fixture::pair()?;
    fs::write(right.join("main.tex"), "collaborator")?;
    fixture::commit(&right, &["main.tex"])?;
    repository(&right)?
        .find_remote("origin")?
        .push(&["refs/heads/main:refs/heads/main"], None)?;
    let incoming = inspect(&left, None)?;
    assert_eq!(incoming.incoming.count, 1);
    assert!(!incoming.diverged());
    fs::write(left.join("main.tex"), "local")?;
    let review = inspect(&left, None)?;
    assert!(review.diverged());
    assert!(send(&left, &review, &selection(&review, &["main.tex"]), None).is_err());
    assert_eq!(fs::read(left.join("main.tex"))?, b"local");
    Ok(())
}

#[test]
fn empty_remote_and_retry_a_local_commit_without_duplication() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("paper");
    fs::create_dir(&root)?;
    fs::write(root.join("main.tex"), "paper")?;
    local::init(&root)?;
    let repo = repository(&root)?;
    let bare = dir.path().join("empty.git");
    let remote = git2::Repository::init_bare(&bare)?;
    remote.set_head("refs/heads/main")?;
    repo.remote("origin", bare.to_str().unwrap())?;
    let r = inspect(&root, None)?;
    let hook = repo.path().join("hooks/pre-push");
    fs::create_dir_all(hook.parent().unwrap())?;
    fs::write(&hook, "")?;
    assert!(send(&root, &r, &selection(&r, &["main.tex"]), None).is_err());
    let local = repo.head()?.peel_to_commit()?.id();
    fs::remove_file(hook)?;
    let retry = inspect(&root, None)?;
    assert!(retry.files.is_empty());
    assert_eq!(retry.outgoing.count, 1);
    send(&root, &retry, &selection(&retry, &[]), None)?;
    assert_eq!(local, remote.head()?.peel_to_commit()?.id());
    assert_eq!(repo.head()?.peel_to_commit()?.id(), local);
    Ok(())
}

#[test]
fn first_publication_creates_only_on_confirmation_and_keeps_other_files_local() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("paper");
    fs::create_dir(&root)?;
    fs::write(root.join("main.tex"), "First version")?;
    fs::write(root.join("notes.txt"), "do not publish")?;
    fs::write(root.join("main.pdf"), "generated")?;
    let mut review = inspect(&root, None)?;
    review.identity = None;
    let mut request = selection(&review, &["main.tex"]);
    request.create = Some(NewRepository {
        owner: "fixture".into(),
        name: "paper".into(),
        private: true,
        description: String::new(),
    });
    request.message = "Bản gửi thầy".into();
    let remote_path = dir.path().join("empty.git");
    let remote = git2::Repository::init_bare(&remote_path)?;
    remote.set_head("refs/heads/main")?;
    request.identity.1.clear();
    assert!(send_with(&root, &review, &request, None, |_| panic!("invalid author")).is_err());
    request.identity.1 = "53+researcher@users.noreply.github.com".into();
    fs::write(root.join("main.tex"), "Updated while reviewing")?;
    assert!(send_with(&root, &review, &request, None, |_| panic!("stale review")).is_err());
    assert!(!root.join(".git").exists());
    fs::write(root.join("main.tex"), "First version")?;
    send_with(&root, &review, &request, None, |create| {
        assert!(create.private);
        local::init(&root)?;
        repository(&root)?.remote("origin", remote_path.to_str().unwrap())?;
        Ok(format!("{}/{}", create.owner, create.name))
    })?;
    let first = remote.head()?.peel_to_commit()?;
    assert_eq!(first.author().email(), Some(request.identity.1.as_str()));
    assert_eq!(first.message(), Some("Bản gửi thầy"));
    assert_eq!(first.tree()?.len(), 1);
    assert!(first.tree()?.get_name("main.tex").is_some());
    assert!(fs::read_to_string(root.join("notes.txt"))? == "do not publish");
    assert!(
        inspect(&root, None)?
            .files
            .iter()
            .any(|f| f.path == "notes.txt")
    );
    Ok(())
}

#[test]
fn publishing_refuses_a_different_destination_or_changed_ignore_rules() -> Result<()> {
    let (d, root, _, _) = fixture::pair()?;
    let repo = repository(&root)?;
    fs::write(root.join("draft.tex"), "private notes")?;
    let review = inspect(&root, None)?;
    let req = selection(&review, &["draft.tex"]);
    let first = repo.head()?.target();
    fs::write(root.join(".gitignore"), "draft.tex\n")?;
    assert!(send(&root, &review, &req, None).is_err());
    assert_eq!(first, repo.head()?.target());
    fs::remove_file(root.join(".gitignore"))?;
    let other = d.path().join("other.git");
    let other_repo = git2::Repository::init_bare(&other)?;
    repo.remote_set_url("origin", other.to_str().unwrap())?;
    assert!(send(&root, &review, &req, None).is_err());
    assert!(other_repo.is_empty()?);
    assert_eq!(first, repo.head()?.target());
    Ok(())
}
