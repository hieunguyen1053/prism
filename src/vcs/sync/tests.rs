use super::*;
use crate::vcs::fixture;
use std::fs;

fn current(root: &Path) -> Result<Target> {
    target(&repository(root)?)
}

#[test]
fn two_checkouts_exchange_commits_using_reviewed_branches() -> Result<()> {
    let (_dir, left, right, bare) = fixture::pair()?;
    let initial = current(&right)?;
    let file = left.join("chapter.tex");
    let edit = "A carefully revised chapter.\n";
    fs::write(&file, edit)?;
    let commit = fixture::commit(&left, &["chapter.tex"])?;
    let outgoing = status(&left)?.comparison.map_err(anyhow::Error::msg)?;
    assert_eq!(outgoing.outgoing.count, 1);
    assert_eq!(outgoing.incoming.count, 0);
    assert_eq!(outgoing.outgoing.files[0].path, "chapter.tex");
    let patch = outgoing.outgoing.files[0].preview(&left)?;
    assert_eq!((patch.additions, patch.deletions), (1, 1));
    assert_eq!(
        Repository::open_bare(&bare)?.head()?.target(),
        Some(initial.local)
    );
    push(&left, &outgoing.target, None)?;
    assert_eq!(current(&left)?.fetched, Some(commit));
    assert_eq!(current(&right)?.fetched, Some(initial.local));
    let old_index = fs::read(right.join(".git/index"))?;
    let old_file = fs::read(right.join("chapter.tex"))?;
    fetch(&right, &initial, None)?;
    assert_eq!(fs::read(right.join(".git/index"))?, old_index);
    assert_eq!(fs::read(right.join("chapter.tex"))?, old_file);
    let cmp = status(&right)?.comparison.map_err(anyhow::Error::msg)?;
    assert_eq!((cmp.incoming.count, cmp.outgoing.count), (1, 0));
    assert_eq!(cmp.incoming.commits.len(), 1);
    assert_eq!(cmp.incoming.files[0].kind, "Modified");
    assert_eq!(cmp.target.name(), "origin/main");
    prepare_pull(&right, &cmp.target, None)?.apply(&right)?;
    assert_eq!(fs::read_to_string(right.join("chapter.tex"))?, edit);
    assert_eq!(current(&right)?.local, commit);
    assert_eq!(status(&right)?.work.modified, 0);
    assert_eq!(status(&right)?.work.staged, 0);
    fs::write(right.join("main.tex"), "Review complete.\n")?;
    fixture::commit(&right, &["main.tex"])?;
    push(&right, &current(&right)?, None)?;
    fetch(&left, &current(&left)?, None)?;
    prepare_pull(&left, &current(&left)?, None)?.apply(&left)?;
    assert_eq!(
        fs::read_to_string(left.join("main.tex"))?,
        "Review complete.\n"
    );
    Ok(())
}

fn publish_chapter(root: &Path, body: &str) -> Result<Oid> {
    fs::write(root.join("chapter.tex"), body)?;
    let commit = fixture::commit(root, &["chapter.tex"])?;
    push(root, &current(root)?, None)?;
    Ok(commit)
}

fn stage(root: &Path, name: &str, text: &str) -> Result<Vec<u8>> {
    fs::write(root.join(name), text)?;
    let repo = repository(root)?;
    let mut index = repo.index()?;
    index.add_path(Path::new(name))?;
    index.write()?;
    Ok(fs::read(repo.path().join("index"))?)
}

#[test]
fn divergent_histories_never_force_or_merge_and_keep_local_work() -> Result<()> {
    let (_dir, left, right, bare) = fixture::pair()?;
    let remote = publish_chapter(&left, "Left version\n")?;
    fs::write(right.join("chapter.tex"), "Right version\n")?;
    let local = fixture::commit(&right, &["chapter.tex"])?;
    let index = stage(&right, "main.tex", "Staged version\n")?;
    fs::write(right.join("main.tex"), "Working version\n")?;
    let stale = current(&right)?;
    assert!(push(&right, &stale, None).is_err());
    fetch(&right, &stale, None)?;
    let state = status(&right)?;
    let cmp = state.comparison.as_ref().unwrap();
    assert_eq!((cmp.outgoing.count, cmp.incoming.count), (1, 1));
    assert_eq!((state.work.staged, state.work.modified), (1, 1));
    assert!(state.allowed(Action::Pull).is_err());
    assert!(state.allowed(Action::Push).is_err());
    assert!(prepare_pull(&right, &cmp.target, None).is_err());
    assert!(push(&right, &cmp.target, None).is_err());
    assert_eq!(current(&right)?.local, local);
    assert_eq!(Repository::open_bare(&bare)?.head()?.target(), Some(remote));
    assert_eq!(fs::read(right.join(".git/index"))?, index);
    assert_eq!(
        fs::read_to_string(right.join("main.tex"))?,
        "Working version\n"
    );
    assert_eq!(
        fs::read_to_string(right.join("chapter.tex"))?,
        "Right version\n"
    );
    Ok(())
}

#[test]
fn a_commit_after_confirmation_a_changed_branch_or_a_late_edit_stops_pull() -> Result<()> {
    let (_dir, left, right, _) = fixture::pair()?;
    let old = current(&right)?;
    let original = fs::read(right.join("chapter.tex"))?;
    publish_chapter(&left, "Incoming edit\n")?;
    fetch(&right, &old, None)?;
    let cmp = current(&right)?;
    publish_chapter(&left, "Newer edit\n")?;
    assert!(prepare_pull(&right, &cmp, None).is_err());
    let newest = current(&right)?;
    assert_ne!(cmp.fetched, newest.fetched);
    let pending = prepare_pull(&right, &newest, None)?;
    let repo = repository(&right)?;
    repo.branch("draft", &repo.find_commit(old.local)?, false)?;
    repo.set_head("refs/heads/draft")?;
    assert!(pending.apply(&right).is_err());
    repo.set_head("refs/heads/main")?;
    let pending = prepare_pull(&right, &newest, None)?;
    let index = stage(&right, "main.tex", "Staged work\n")?;
    assert!(pending.apply(&right).is_err());
    assert!(prepare_pull(&right, &newest, None).is_err());
    assert_eq!(fs::read(repo.path().join("index"))?, index);
    assert_eq!(fs::read(right.join("chapter.tex"))?, original);
    assert_eq!(current(&right)?.local, old.local);
    Ok(())
}

#[test]
fn incoming_path_collision_with_ignored_file_preserves_it_and_head() -> Result<()> {
    let (_dir, left, right, _) = fixture::pair()?;
    fs::write(left.join("notes.tex"), "Incoming\n")?;
    fixture::commit(&left, &["notes.tex"])?;
    push(&left, &current(&left)?, None)?;
    fetch(&right, &current(&right)?, None)?;
    let cmp = current(&right)?;
    let pending = prepare_pull(&right, &cmp, None)?;
    fs::write(right.join(".git/info/exclude"), "notes.tex\n")?;
    fs::write(right.join("notes.tex"), "Ignored local file\n")?;
    let index = fs::read(right.join(".git/index"))?;
    assert!(pending.apply(&right).is_err());
    assert_eq!(current(&right)?.local, cmp.local);
    assert_eq!(fs::read(right.join(".git/index"))?, index);
    assert_eq!(
        fs::read_to_string(right.join("notes.tex"))?,
        "Ignored local file\n"
    );
    Ok(())
}

#[test]
fn offline_authentication_and_credential_urls_preserve_the_checkout() -> Result<()> {
    let (dir, left, _, bare) = fixture::pair()?;
    let initial = current(&left)?;
    let index = stage(&left, "chapter.tex", "Pending\n")?;
    fs::write(left.join("chapter.tex"), "Local edit\n")?;
    fs::rename(&bare, dir.path().join("offline.git"))?;
    fs::create_dir(&bare)?;
    assert!(fetch(&left, &initial, None).is_err());
    let repo = repository(&left)?;
    for url in [
        "https://example:do-not-display@github.com/writer/book.git",
        "https://github.com/writer/book.git?secret=do-not-display",
        "http://example.invalid/public.git",
    ] {
        repo.remote_set_url("origin", url)?;
        let state = status(&left)?;
        assert_eq!(state.branch, "main");
        assert_eq!(state.local, Some(initial.local));
        assert_eq!(state.work.staged, 1);
        assert!(
            state
                .comparison
                .as_ref()
                .is_err_and(|e| !e.contains("do-not-display"))
        );
        assert!(fetch(&left, &initial, None).is_err());
    }
    for stderr in [
        "fatal: Authentication failed for do-not-display",
        "Permission denied (publickey): do-not-display",
        "HTTP 401 do-not-display",
    ] {
        let error = crate::vcs::remote::transport_error(stderr, true).to_string();
        assert!(error.contains("authentication") && !error.contains("do-not-display"));
    }
    assert_eq!(fs::read(repo.path().join("index"))?, index);
    assert_eq!(
        fs::read_to_string(left.join("chapter.tex"))?,
        "Local edit\n"
    );
    Ok(())
}

#[test]
fn deleting_a_private_file_from_the_tip_does_not_publish_its_history() -> Result<()> {
    for name in [
        ".prism/history.git/objects/private.tex",
        "archive/.env.local",
        "keys/private.pem",
        "prism-comments.json",
        "credentials.json",
        "notes.tex",
    ] {
        let (_dir, left, _, bare) = fixture::pair()?;
        let before = current(&left)?.local;
        let private = left.join(name);
        fs::create_dir_all(private.parent().unwrap())?;
        fs::write(
            &private,
            if name == "notes.tex" {
                "-----BEGIN PRIVATE KEY-----\nfixture\n"
            } else {
                "private data"
            },
        )?;
        let hidden = fixture::commit(&left, &[name])?;
        fs::remove_file(&private)?;
        let repo = repository(&left)?;
        let mut index = repo.index()?;
        index.remove_path(Path::new(name))?;
        index.write()?;
        fs::write(left.join("chapter.tex"), "Revised chapter\n")?;
        fixture::commit(&left, &["chapter.tex"])?;
        assert!(push(&left, &current(&left)?, None).is_err(), "{name}");
        let remote = Repository::open_bare(&bare)?;
        assert_eq!(remote.head()?.target(), Some(before));
        assert!(remote.find_commit(hidden).is_err());
    }
    Ok(())
}

#[test]
fn first_push_only_publishes_the_named_branch_with_no_discussion_or_snapshots() -> Result<()> {
    let (_dir, left, _, bare) = fixture::pair()?;
    let initial = current(&left)?.local;
    let repo = repository(&left)?;
    repo.branch("draft", &repo.find_commit(initial)?, false)?;
    repo.set_head("refs/heads/draft")?;
    let mut cfg = repo.config()?;
    cfg.set_str("branch.draft.remote", "origin")?;
    cfg.set_str("branch.draft.merge", "refs/heads/editor/review")?;
    let quote = "A chapter.";
    let anchor = crate::vcs::comments::Anchor::new(
        &initial.to_string(),
        "chapter.tex",
        quote,
        0..quote.len(),
    )?;
    crate::vcs::comments::record(
        &left,
        None,
        None,
        crate::vcs::comments::Change::Start(anchor, "Private discussion".into()),
    )?;
    let private = repo.refname_to_id(crate::vcs::comments::NOTES)?;
    fs::create_dir_all(left.join(".prism/history.git"))?;
    fs::write(
        left.join(".prism/history.git/local.tex"),
        "Private snapshot\n",
    )?;
    fs::write(left.join(".env"), "Private credential\n")?;
    fs::write(left.join("chapter.tex"), "Review copy\n")?;
    let draft = fixture::commit(&left, &["chapter.tex"])?;
    let status = status(&left)?;
    assert_eq!(status.work.untracked, 0);
    let target = status.allowed(Action::Push)?;
    assert_eq!(target.name(), "origin/editor/review");
    assert_eq!(target.fetched, None);
    let staged = stage(&left, "main.tex", "Unpublished staged material\n")?;
    push(&left, target, None)?;
    assert_eq!(fs::read(repo.path().join("index"))?, staged);
    let remote = Repository::open_bare(&bare)?;
    assert_eq!(remote.refname_to_id("refs/heads/editor/review")?, draft);
    assert_eq!(remote.head()?.target(), Some(initial));
    assert!(remote.find_commit(private).is_err());
    assert!(remote.find_reference(crate::vcs::comments::NOTES).is_err());
    assert!(remote.find_reference("refs/heads/draft").is_err());
    assert_eq!(remote.find_commit(draft)?.tree()?.len(), 2);
    cfg.set_str("branch.draft.merge", "refs/heads/prism-comments")?;
    assert!(current(&left).is_err());
    cfg.set_str("branch.draft.merge", "refs/heads/other")?;
    assert!(push(&left, target, None).is_err());
    Ok(())
}

#[test]
fn unresolved_index_and_conflict_markers_survive_status_and_fetch() -> Result<()> {
    let (_dir, left, right, _) = fixture::pair()?;
    let incoming = publish_chapter(&left, "First author\n")?;
    fs::write(right.join("chapter.tex"), "Second author\n")?;
    fixture::commit(&right, &["chapter.tex"])?;
    fetch(&right, &current(&right)?, None)?;
    let repo = repository(&right)?;
    let other = repo.find_annotated_commit(incoming)?;
    repo.merge(&[&other], None, None)?;
    assert!(repo.index()?.has_conflicts());
    let conflict = fs::read(right.join("chapter.tex"))?;
    let index = fs::read(repo.path().join("index"))?;
    let view = status(&right)?;
    assert_eq!(view.work.conflicts, 1);
    assert!(view.work.in_progress && view.work.paths.iter().any(|p| p.contains("Conflict")));
    assert!(view.allowed(Action::Pull).is_err());
    assert!(view.allowed(Action::Push).is_err());
    fetch(&right, view.allowed(Action::Fetch)?, None)?;
    assert_eq!(fs::read(repo.path().join("index"))?, index);
    assert_eq!(fs::read(right.join("chapter.tex"))?, conflict);
    Ok(())
}

#[test]
fn fast_forward_reports_only_reviewed_deletions_and_leaves_untracked_files() -> Result<()> {
    let (_dir, left, right, _) = fixture::pair()?;
    let repo = repository(&left)?;
    fs::remove_file(left.join("chapter.tex"))?;
    let mut index = repo.index()?;
    index.remove_path(Path::new("chapter.tex"))?;
    index.write()?;
    fixture::commit(&left, &["main.tex"])?;
    push(&left, &current(&left)?, None)?;
    fs::write(right.join("notes.tex"), "Untracked\n")?;
    fetch(&right, &current(&right)?, None)?;
    let lost = prepare_pull(&right, &current(&right)?, None)?.apply(&right)?;
    assert_eq!(lost, ["chapter.tex"]);
    assert!(!right.join("chapter.tex").exists());
    assert_eq!(fs::read_to_string(right.join("notes.tex"))?, "Untracked\n");
    Ok(())
}

#[test]
fn separate_publish_endpoint_and_project_hook_require_external_git() -> Result<()> {
    let (dir, left, _, bare) = fixture::pair()?;
    let other = dir.path().join("alternate.git");
    let alternate = Repository::init_bare(&other)?;
    let repo = repository(&left)?;
    let initial = current(&left)?.local;
    fs::write(left.join("main.tex"), "Edited\n")?;
    fixture::commit(&left, &["main.tex"])?;
    repo.remote_set_pushurl("origin", Some(other.to_str().unwrap()))?;
    assert!(status(&left)?.allowed(Action::Push).is_err());
    assert!(push(&left, &current(&left)?, None).is_err());
    assert!(alternate.is_empty()?);
    repo.remote_set_pushurl("origin", None)?;
    let hooks = repo.path().join("custom-hooks");
    fs::create_dir(&hooks)?;
    fs::write(hooks.join("pre-push"), "Test hook")?;
    repo.config()?
        .set_str("core.hooksPath", hooks.to_str().unwrap())?;
    assert!(
        push(&left, &current(&left)?, None)
            .unwrap_err()
            .to_string()
            .contains("hook")
    );
    assert_eq!(
        Repository::open_bare(&bare)?.head()?.target(),
        Some(initial)
    );
    Ok(())
}
