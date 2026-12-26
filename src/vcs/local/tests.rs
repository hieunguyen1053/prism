use super::*;
use crate::{
    history,
    vcs::{branches, fixture},
};
use std::process::Command;

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .args(args)
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn identity(root: &Path) -> Result<()> {
    let mut cfg = repository(root)?.config()?;
    cfg.set_str("user.name", "Prism Tester")?;
    cfg.set_str("user.email", "test@example.invalid")?;
    cfg.set_bool("commit.gpgsign", false)?;
    Ok(())
}

#[test]
fn initialize_stage_unstage_and_commit_only_the_index() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let parent = Repository::init(folder.path())?;
    let project = folder.path().join("nested");
    let root = project.as_path();
    fs::create_dir_all(root.join("chapters"))?;
    fs::write(root.join(".gitignore"), "*.pdf\n")?;
    fs::write(root.join("main.pdf"), "Output")?;
    fs::write(root.join("main.tex"), "First\n")?;
    fs::write(root.join(".env"), "private")?;
    fs::write(root.join("chapters/intro.tex"), "Introduction\n")?;
    assert!(changes(root).is_err());
    assert!(history::list(root, 10).is_err());
    assert!(!root.join(".git").exists());
    init(root)?;
    identity(root)?;
    assert!(init(root).is_err());
    assert!(history::list(root, 50)?.is_empty());
    let data = changes(root)?;
    assert_eq!(data.head.title(), "main");
    assert_eq!(data.unstaged.len(), 3, "{data:?}");
    assert!(data.commit(root, "Empty").is_err());
    data.stage(root, None, true)?;
    let staged = changes(root)?;
    assert_eq!(staged.staged.len(), 3);
    assert!(staged.unstaged.is_empty());
    assert!(staged.commit(root, " ").is_err());
    staged.stage(root, Some("chapters/intro.tex"), false)?;
    let ready = changes(root)?;
    assert_eq!(ready.staged.len(), 2);
    fs::write(root.join("main.tex"), "Later edit\n")?;
    let both = changes(root)?;
    let earlier = both.staged.iter().find(|f| f.path == "main.tex").unwrap();
    let later = both.unstaged.iter().find(|f| f.path == "main.tex").unwrap();
    assert_eq!(earlier.preview(root)?.additions, 1);
    let after = later.preview(root)?;
    assert_eq!((after.additions, after.deletions), (1, 1));
    let id = ready.commit(root, "Initial manuscript")?;
    assert_eq!(
        git(root, &["log", "-1", "--format=%H %s"])?,
        format!("{id} Initial manuscript")
    );
    assert_eq!(git(root, &["show", "HEAD:main.tex"])?, "First");
    assert_eq!(git(root, &["reflog", "-1", "--format=%H"])?, id.to_string());
    assert_eq!(git(root, &["ls-files"])?, ".gitignore\nmain.tex");
    assert_eq!(fs::read_to_string(root.join("main.tex"))?, "Later edit\n");
    assert!(parent.is_empty()? && parent.index()?.is_empty());
    assert!(git(root, &["for-each-ref", "refs/prism/"])?.is_empty());
    assert!(!root.join(".prism").exists());
    assert_eq!(history::list(root, 50)?[0].message, "Initial manuscript");
    assert_eq!(history::differences(root, None, &id.to_string())?.len(), 2);
    Ok(())
}

#[test]
fn staging_and_commit_reject_stale_reviews_and_protect_private_files() -> Result<()> {
    let (_d, root, _, _) = fixture::pair()?;
    let file = root.join("chapter.tex");
    fs::write(&file, "Stage me\n")?;
    let seen = changes(&root)?;
    fs::write(&file, "Changed in another app\n")?;
    assert!(seen.stage(&root, None, true).is_err());
    changes(&root)?.stage(&root, None, true)?;
    let ready = changes(&root)?;
    fs::write(root.join(".env"), "Private text")?;
    let repo = repository(&root)?;
    let mut index = repo.index()?;
    index.add_path(Path::new(".env"))?;
    index.write()?;
    assert!(ready.commit(&root, "stale").is_err());
    assert!(ready.stage(&root, None, false).is_err());
    assert!(changes(&root)?.can_commit().is_err());
    assert_eq!(
        git(&root, &["diff", "--cached", "--name-only"])?,
        ".env\nchapter.tex"
    );
    Ok(())
}

#[test]
fn history_tags_and_worktree_only_restore_are_visible_in_git() -> Result<()> {
    let (_d, root, _, bare) = fixture::pair()?;
    identity(&root)?;
    let first = changes(&root)?.head.id.unwrap();
    fs::write(root.join("main.tex"), "Revised\n")?;
    fs::write(root.join("new.bib"), "New\n")?;
    fs::remove_file(root.join("chapter.tex"))?;
    let dirty = changes(&root)?;
    dirty.stage(&root, None, true)?;
    let staged = changes(&root)?;
    staged.stage(&root, None, false)?;
    assert_eq!(changes(&root)?.unstaged.len(), 3);
    assert!(git(&root, &["diff", "--cached", "--name-only"])?.is_empty());
    changes(&root)?.stage(&root, None, true)?;
    let last = changes(&root)?.commit(&root, "Revised text")?;
    let name = "submission/draft-1";
    branches::create_tag(&root, &first.to_string(), name)?;
    assert!(branches::create_tag(&root, &last.to_string(), name).is_err());
    let state = branches::list(&root)?;
    let tag = &state.tags[0];
    assert_eq!(git(&root, &["tag"])?, name);
    let revisions = history::list(&root, 50)?;
    assert_eq!(revisions.len(), 2);
    assert_eq!(
        revisions[0].parent.as_deref(),
        Some(first.to_string().as_str())
    );
    assert_eq!(revisions[1].tags, [name]);
    assert_eq!(
        history::content(&root, &last.to_string(), "main.tex")?,
        b"Revised\n"
    );
    let index = fs::read(root.join(".git/index"))?;
    let plan = history::prepare_restore(&root, &first.to_string())?;
    assert_eq!(plan.files.len(), 3);
    fs::write(root.join("chapter.tex"), "Local untracked\n")?;
    assert!(plan.apply(&root).is_err());
    assert_eq!(
        fs::read_to_string(root.join("chapter.tex"))?,
        "Local untracked\n"
    );
    fs::remove_file(root.join("chapter.tex"))?;
    fs::write(root.join("main.tex"), "Other edit")?;
    assert!(plan.apply(&root).is_err());
    fs::write(root.join("main.tex"), "Revised\n")?;
    plan.apply(&root)?;
    assert_eq!(fs::read(root.join(".git/index"))?, index);
    assert_eq!(git(&root, &["rev-parse", "HEAD"])?, last.to_string());
    assert!(git(&root, &["diff", "--cached", "--name-only"])?.is_empty());
    assert_eq!(
        fs::read_to_string(root.join("chapter.tex"))?,
        "A chapter.\n"
    );
    assert!(!root.join("new.bib").exists());
    assert_eq!(history::list(&root, 50)?.len(), 2);
    assert!(history::prepare_restore(&root, &first.to_string()).is_err());
    let remote = Repository::open_bare(bare)?;
    assert!(
        remote
            .refname_to_id("refs/tags/submission/draft-1")
            .is_err()
    );
    branches::push_tag(&root, state.remote.as_ref().unwrap(), tag, None)?;
    assert_eq!(remote.refname_to_id("refs/tags/submission/draft-1")?, first);
    branches::delete_tag(&root, tag)?;
    assert!(git(&root, &["tag"])?.is_empty());
    assert_eq!(remote.refname_to_id("refs/tags/submission/draft-1")?, first);
    Ok(())
}

#[test]
fn switch_and_track_branches_without_overwriting_local_work() -> Result<()> {
    let (_d, root, right, _) = fixture::pair()?;
    identity(&root)?;
    let before = changes(&root)?.head;
    branches::create(&root, &before, "draft", None)?;
    let branch = |name: &str| -> Result<branches::Branch> {
        branches::list(&root)?
            .branches
            .into_iter()
            .find(|b| b.name == name)
            .context("Branch missing")
    };
    let draft = branch("draft")?;
    let main = branch("main")?;
    branches::switch(&root, &before, &draft)?;
    assert_eq!(git(&root, &["branch", "--show-current"])?, "draft");
    let file = root.join("main.tex");
    fs::write(&file, "Draft\n")?;
    let data = changes(&root)?;
    assert!(branches::switch(&root, &data.head, &main).is_err());
    data.stage(&root, None, true)?;
    let tip = changes(&root)?.commit(&root, "Draft")?;
    let status = sync::status(&root)?;
    sync::push(&root, status.allowed(sync::Action::Push)?, None)?;
    assert_eq!(
        git(&root, &["rev-parse", "--abbrev-ref", "@{upstream}"])?,
        "origin/draft"
    );
    branches::switch(&root, &changes(&root)?.head, &main)?;
    assert_eq!(git(&root, &["branch", "--show-current"])?, "main");
    assert!(fs::read_to_string(&file)?.contains("First line"));
    assert!(branches::delete(&root, &before, &branch("draft")?).is_err());
    let list = branches::list(&right)?;
    branches::fetch(&right, list.remote.as_ref().unwrap(), None)?;
    let tracked = branches::list(&right)?
        .branches
        .into_iter()
        .find(|b| b.name == "origin/draft")
        .unwrap();
    branches::create(&right, &list.head, "my-draft", Some(&tracked))?;
    assert_eq!(
        git(&right, &["rev-parse", "my-draft@{upstream}"])?,
        tip.to_string()
    );
    branches::create(&root, &before, "merged", None)?;
    branches::delete(&root, &before, &branch("merged")?)?;
    assert!(branch("merged").is_err());
    Ok(())
}

#[test]
fn native_notes_are_grouped_by_original_commit_and_leave_default_notes_alone() -> Result<()> {
    use crate::vcs::comments::{self, Anchor, Change, NOTES};
    let (_dir, root, _, _) = fixture::pair()?;
    identity(&root)?;
    let repo = repository(&root)?;
    let original = repo.head()?.peel_to_commit()?.id();
    let author = repo.signature()?;
    repo.note(
        &author,
        &author,
        Some("refs/notes/commits"),
        original,
        "Reviewer",
        false,
    )?;
    let record = |thread: Option<&str>, action| {
        comments::record(&root, comments::load(&root)?.tip, thread, action)
    };
    let anchor = || -> Result<Anchor> {
        let source = fs::read_to_string(root.join("main.tex"))?;
        Anchor::new(&comments::load(&root)?.revision, "main.tex", &source, 0..5)
    };
    let thread = record(None, Change::Start(anchor()?, "First thread".into()))?;
    fs::write(root.join("main.tex"), "Later text\n")?;
    let new = fixture::commit(&root, &["main.tex"])?;
    record(Some(&thread), Change::Reattach(anchor()?))?;
    record(Some(&thread), Change::Reply("Follow up".into()))?;
    record(None, Change::Start(anchor()?, "Second thread".into()))?;
    let note = |id: Oid| {
        git(
            &root,
            &["notes", "--ref=prism-comments", "show", &id.to_string()],
        )
    };
    let old_note = note(original)?;
    assert_eq!(
        repo.find_note(Some(NOTES), original)?.message(),
        Some(old_note.as_str())
    );
    assert!(old_note.contains("First thread") && old_note.contains("Follow up"));
    assert!(!old_note.contains("Second thread"));
    assert!(note(new)?.contains("Second thread"));
    assert!(!note(new)?.contains("Follow up"));
    assert_eq!(
        git(
            &root,
            &["notes", "--ref=commits", "show", &original.to_string()]
        )?,
        "Reviewer"
    );
    assert_eq!(
        comments::load(&root)?.threads[0].anchor.revision,
        new.to_string()
    );
    assert_eq!(history::list(&root, 100)?.len(), 2);
    assert!(git(&root, &["for-each-ref", "refs/prism/"])?.is_empty());
    Ok(())
}

#[test]
fn importing_a_checkout_is_atomic_and_never_reuses_an_existing_folder() -> Result<()> {
    use crate::vcs::remote::Remote;
    let (dir, left, _, bare) = fixture::pair()?;
    let parent = dir.path().join("projects");
    let url = bare.to_str().unwrap();
    let cloned = Remote::clone_into(url, &parent, "article", None)?;
    assert_eq!(cloned, parent.canonicalize()?.join("article"));
    assert_eq!(
        fs::read(cloned.join("main.tex"))?,
        fs::read(left.join("main.tex"))?
    );
    assert_eq!(
        git(&cloned, &["rev-parse", "HEAD"])?,
        git(&left, &["rev-parse", "HEAD"])?
    );
    assert!(git(&cloned, &["status", "--porcelain"])?.is_empty());
    assert!(sync::status(&cloned)?.has_remote);
    fs::write(cloned.join("main.tex"), "New local edits")?;
    assert!(Remote::clone_into(url, &parent, "article", None).is_err());
    assert_eq!(
        fs::read_to_string(cloned.join("main.tex"))?,
        "New local edits"
    );
    assert!(Remote::clone_into(url, &parent, "../outside", None).is_err());
    assert!(!cloned.join(".prism").exists());

    fs::write(left.join(".env"), "Private file")?;
    fixture::commit(&left, &[".env"])?;
    assert!(Remote::clone_into(left.to_str().unwrap(), &parent, "unsafe", None).is_err());
    assert_eq!(fs::read_dir(parent)?.count(), 1);
    let empty = Repository::init_bare(dir.path().join("empty.git"))?;
    empty.set_head("refs/heads/main")?;
    let root = Remote::clone_into(empty.path().to_str().unwrap(), dir.path(), "empty", None)?;
    assert!(changes(&root)?.head.id.is_none());
    assert!(sync::status(&root)?.has_remote);
    Ok(())
}

#[test]
fn commit_honors_index_locks_signing_and_project_hooks() -> Result<()> {
    let (_dir, root, _, _) = fixture::pair()?;
    identity(&root)?;
    let repo = repository(&root)?;
    let head = repo.head()?.target();
    fs::write(root.join("chapter.tex"), "Draft\n")?;
    changes(&root)?.stage(&root, None, true)?;
    let ready = changes(&root)?;
    let index = fs::read(repo.path().join("index"))?;
    let lock = repo.path().join("index.lock");
    fs::write(&lock, "Owned by another Git process")?;
    assert!(changes(&root)?.can_commit().is_err());
    assert!(ready.commit(&root, "Do not bypass a lock").is_err());
    assert!(ready.stage(&root, None, false).is_err());
    assert_eq!(fs::read_to_string(&lock)?, "Owned by another Git process");
    fs::remove_file(lock)?;
    repo.config()?.set_bool("commit.gpgsign", true)?;
    assert!(ready.commit(&root, "Do not bypass signing").is_err());
    repo.config()?.set_bool("commit.gpgsign", false)?;
    repo.config()?.set_str("core.hooksPath", ".hooks")?;
    fs::create_dir(root.join(".hooks"))?;
    fs::write(root.join(".hooks/pre-commit"), "test fixture")?;
    assert!(ready.commit(&root, "Do not bypass hooks").is_err());
    assert_eq!(repo.head()?.target(), head);
    assert_eq!(fs::read(repo.path().join("index"))?, index);
    Ok(())
}
