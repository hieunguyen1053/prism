use super::*;

fn fixture() -> Result<(tempfile::TempDir, Archive)> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("project");
    fs::create_dir(&root)?;
    let home = Some(dir.path().join(".prism"));
    Ok((dir, Archive { root, home }))
}

fn contents(a: &Archive, rel: &str) -> Result<Vec<String>> {
    a.list(rel)?.iter().map(|e| a.content(rel, &e.id)).collect()
}

#[test]
fn history_lives_in_the_user_profile_and_leaves_legacy_folders_alone() -> Result<()> {
    let (_dir, a) = fixture()?;
    let profile = std::env::var_os("PRISM_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::home_dir().unwrap().join(".prism"));
    // Resolve the default location without touching a real profile.
    assert_eq!(Archive::new(&a.root).home, Some(profile));
    let old = a.root.join(".prism/history.git");
    fs::create_dir_all(&old)?;
    fs::write(old.join("HEAD"), "untouched")?;
    a.create(&Options::default(), "file.tex", "hello", "draft")?;
    let file = a.history("file.tex")?;
    assert!(
        file.dir
            .starts_with(a.home.as_ref().unwrap().join("History"))
    );
    assert!(file.dir.join("entries.json").is_file());
    assert_eq!(a.files()?.len(), 1);
    a.clear_project()?;
    assert_eq!(fs::read_to_string(old.join("HEAD"))?, "untouched");
    assert_eq!(fs::read_dir(&old)?.count(), 1);
    Ok(())
}

#[test]
fn external_changes_and_damaged_snapshots_get_a_fresh_baseline() -> Result<()> {
    let (_dir, a) = fixture()?;
    let rel = "file.tex";
    let save = |before, after, when| {
        a.record(
            &Options::default(),
            rel,
            before,
            Some(after),
            Source::Saved,
            when,
        )
    };
    save(None, "first", 20)?;
    save(Some("external"), "next", 21)?;
    assert_eq!(contents(&a, rel)?, ["next", "external", "first"]);
    let file = a.history(rel)?;
    fs::write(file.dir.join(&file.data.entries[0].id), "broken")?;
    save(Some("next"), "another", 22)?;
    let rows = a.list(rel)?;
    assert_eq!(rows[1].source, Source::Original);
    assert_eq!(a.content(rel, &rows[1].id)?, "next");
    assert_eq!(a.content(rel, &rows[0].id)?, "another");
    Ok(())
}

#[test]
fn upgrades_settings_and_keeps_the_original_during_autosave() -> Result<()> {
    let old: crate::storage::Settings = serde_json::from_str(r#"{"theme":"Dark"}"#)?;
    let options = old.local_history;
    assert_eq!(options, Options::default());
    assert_eq!(
        (
            options.merge_window,
            options.max_entries,
            options.max_file_size_kb
        ),
        (10, 50, 256)
    );
    let (_dir, a) = fixture()?;
    let rel = "chapters/đầu.tex";
    assert!(a.list(rel)?.is_empty());
    assert!(!a.base()?.exists());
    let save =
        |before, after, at| a.record(&options, rel, Some(before), Some(after), Source::Saved, at);
    save("Bản đầu\r\n", "one\r\n", 1_000)?;
    save("one\r\n", "two\r\n", 10_000)?;
    save("two\r\n", "three\r\n", 21_000)?;
    save("three\r\n", "three\r\n", 22_000)?;
    let reopened = Archive {
        root: a.root.clone(),
        home: a.home.clone(),
    };
    assert_eq!(
        contents(&reopened, rel)?,
        ["three\r\n", "two\r\n", "Bản đầu\r\n"]
    );
    let entries = a.list(rel)?;
    assert_eq!(entries.last().unwrap().source, Source::Original);
    assert!(entries[0].id.ends_with(".tex"));
    assert!(!a.root.join(".git").exists());
    assert!(!a.root.join(".prism").exists());
    assert!(fs::read_dir(&a.root)?.next().is_none());
    Ok(())
}

#[test]
fn names_sources_merging_and_retention_are_file_local() -> Result<()> {
    let (_dir, a) = fixture()?;
    let rel = "main.tex";
    let mut options = Options::default();
    a.record(&options, rel, None, Some("a"), Source::Saved, 1)?;
    a.rename(rel, &a.list(rel)?[0].id, "Origin")?;
    for (i, (old, new, source)) in [
        ("a", "b", Source::Saved),
        ("b", "c", Source::AiEdit),
        ("c", "b", Source::AiReverted),
        ("b", "d", Source::Refactor),
    ]
    .into_iter()
    .enumerate()
    {
        a.record(&options, rel, Some(old), Some(new), source, i as i64 + 2)?;
    }
    assert_eq!(contents(&a, rel)?, ["d", "b", "c", "b", "a"]);
    assert_eq!(a.list(rel)?[4].title(), "Origin");
    a.create(&options, rel, "d", "Before submission")?;
    assert_eq!(a.list(rel)?[0].title(), "Before submission");
    assert!(a.create(&options, rel, "d", "\n ").is_err());
    a.record(
        &options,
        "notes.tex",
        None,
        Some("separate"),
        Source::Saved,
        7,
    )?;
    options.max_entries = 3;
    options.merge_window = 0;
    a.record(&options, rel, Some("d"), Some("e"), Source::Saved, 8)?;
    a.record(&options, rel, Some("e"), Some("f"), Source::Saved, 9)?;
    assert_eq!(contents(&a, rel)?, ["f", "e", "d"]);
    let file = a.history(rel)?;
    assert_eq!(fs::read_dir(&file.dir)?.count(), 4);
    assert_eq!(contents(&a, "notes.tex")?, ["separate"]);
    let deleted = &a.list(rel)?[1].id;
    a.delete(rel, deleted)?;
    assert!(!file.dir.join(deleted).exists());
    assert!(a.delete(rel, deleted).is_err());
    assert_eq!(contents(&a, rel)?, ["f", "d"]);
    Ok(())
}

#[test]
fn exclusions_and_private_data_never_create_snapshots() -> Result<()> {
    let (_dir, a) = fixture()?;
    let mut opt = Options {
        max_file_size_kb: 1,
        exclude: "drafts/**\n*.secret.tex\n**/private/**".into(),
        ..Default::default()
    };
    for path in [
        "../a.tex",
        "/file.tex",
        ".prism/x.tex",
        ".git/x",
        ".github/x.tex",
        "cache/.key",
        "notes.aux",
        "paper.run.xml",
        "paper.pdf",
        "secrets.txt",
        "fig.png",
        "drafts/note.tex",
        "lib/key.secret.tex",
        "docs/private/notes.tex",
    ] {
        a.record(&opt, path, None, Some("private"), Source::Saved, 1)?;
        assert!(a.create(&opt, path, "contents", "name").is_err(), "{path}");
    }
    for text in [
        "\0data",
        "api_key = abcdefghijklmnopqrstuvwxyz",
        &"a".repeat(1025),
    ] {
        a.record(&opt, "main.tex", None, Some(text), Source::Saved, 2)?;
    }
    opt.enabled = false;
    a.record(&opt, "main.tex", None, Some("disabled"), Source::Saved, 3)?;
    assert!(!a.base()?.exists());
    opt.enabled = true;
    a.record(
        &opt,
        "main.tex",
        None,
        Some(&"a".repeat(1024)),
        Source::Saved,
        4,
    )?;
    opt.enabled = false;
    assert_eq!(a.list("main.tex")?.len(), 1);
    opt.enabled = true;
    opt.exclude = "[".into();
    assert!(
        a.record(&opt, "main.tex", None, Some("excluded"), Source::Saved, 5)
            .is_err()
    );
    assert_eq!(a.list("main.tex")?.len(), 1);
    Ok(())
}

#[test]
fn move_folder_delete_and_find_are_scoped_to_the_project() -> Result<()> {
    let (dir, a) = fixture()?;
    let b = Archive {
        root: dir.path().join("other"),
        home: a.home.clone(),
    };
    fs::create_dir(&b.root)?;
    let save = |arc: &Archive, rel, text, t| {
        arc.record(&Options::default(), rel, None, Some(text), Source::Saved, t)
    };
    save(&b, "chapters/a.tex", "other", 1)?;
    save(&a, "chapters/a.tex", "first", 3)?;
    save(&a, "chapters/nested/b.tex", "second", 4)?;
    save(&a, "chapters2/a.tex", "unrelated", 2)?;
    save(&a, "new/a.tex", "older", 1)?;
    a.relocate("chapters", "new", true, 50)?;
    a.relocate("new/a.tex", "new/renamed.tex", false, 50)?;
    assert_eq!(contents(&a, "new/renamed.tex")?, ["first", "older"]);
    assert_eq!(contents(&a, "new/nested/b.tex")?, ["second"]);
    assert_eq!(contents(&a, "chapters2/a.tex")?, ["unrelated"]);
    assert!(a.list("chapters/a.tex")?.is_empty());
    assert_eq!(a.files()?.len(), 3);
    a.clear_project()?;
    assert!(a.files()?.is_empty());
    assert_eq!(contents(&b, "chapters/a.tex")?, ["other"]);
    Ok(())
}

#[test]
fn restore_preserves_draft_disk_and_deleted_files_and_rejects_stale_previews() -> Result<()> {
    let (_dir, a) = fixture()?;
    let rel = "chapters/main.tex";
    let options = Options::default();
    a.record(&options, rel, Some("first\r\n"), None, Source::Deleted, 2)?;
    let selected = a.list(rel)?[0].id.clone();
    let mut plan = Restore {
        rel: rel.into(),
        disk: None,
        draft: None,
        contents: "first\r\n".into(),
        local_id: Some(selected.clone()),
    };
    assert!(a.restore(&plan, &options)?.is_none());
    assert_eq!(a.disk(rel)?, Some("first\r\n".into()));
    assert!(a.restore(&plan, &options).is_err());
    fs::write(a.root.join(rel), "disk")?;
    plan.disk = a.disk(rel)?;
    plan.draft = Some("unsaved".into());
    fs::write(a.root.join(rel), "another writer")?;
    assert!(a.restore(&plan, &options).is_err());
    assert_eq!(a.disk(rel)?.unwrap(), "another writer");
    plan.disk = a.disk(rel)?;
    a.restore(&plan, &options)?;
    assert_eq!(
        &contents(&a, rel)?[..3],
        ["first\r\n", "unsaved", "another writer"]
    );
    assert_eq!(a.list(rel)?[0].source, Source::Restored);
    assert_eq!(a.list(rel)?[1].source, Source::Unsaved);
    assert_eq!(a.list(rel)?[2].source, Source::BeforeRestore);
    a.delete(rel, &selected)?;
    plan.disk = a.disk(rel)?;
    assert!(a.restore(&plan, &options).is_err());
    Ok(())
}

#[test]
fn restore_respects_capture_settings_and_keeps_both_safety_copies() -> Result<()> {
    let (_dir, a) = fixture()?;
    let rel = "main.tex";
    let mut opt = Options {
        max_entries: 1,
        max_file_size_kb: 1,
        ..Default::default()
    };
    let mut plan = Restore {
        rel: rel.into(),
        disk: None,
        draft: None,
        contents: "x".repeat(1025),
        local_id: None,
    };
    a.restore(&plan, &opt)?;
    assert!(a.list(rel)?.is_empty());
    assert_eq!(a.disk(rel)?.unwrap(), plan.contents);
    fs::write(a.root.join(rel), "disk")?;
    plan.disk = a.disk(rel)?;
    plan.draft = Some("draft".into());
    plan.contents = "restored".into();
    a.restore(&plan, &opt)?;
    assert_eq!(contents(&a, rel)?, ["restored", "draft", "disk"]);
    opt.enabled = false;
    opt.max_entries = 50;
    plan.disk = a.disk(rel)?;
    plan.draft = None;
    plan.contents = "disabled".into();
    a.restore(&plan, &opt)?;
    assert_eq!(a.disk(rel)?.unwrap(), "disabled");
    assert_eq!(a.list(rel)?[0].source, Source::BeforeRestore);
    assert!(contents(&a, rel)?.iter().all(|s| s != "disabled"));
    Ok(())
}

#[test]
fn refusing_an_unsafe_backup_never_overwrites_the_document() -> Result<()> {
    let (_dir, a) = fixture()?;
    let path = a.root.join("main.tex");
    fs::write(&path, "current")?;
    let plan = Restore {
        rel: "main.tex".into(),
        contents: "old".into(),
        disk: Some("current".into()),
        draft: Some("password = abcdefghijklmnop".into()),
        local_id: None,
    };
    assert!(a.restore(&plan, &Options::default()).is_err());
    assert_eq!(fs::read_to_string(path)?, "current");
    assert!(a.list("main.tex")?.is_empty());
    Ok(())
}

#[test]
fn corrupt_manifest_or_snapshot_cannot_redirect_reads_or_deletes() -> Result<()> {
    let (_dir, a) = fixture()?;
    let rel = "file.tex";
    a.create(&Options::default(), rel, "a", "test")?;
    let file = a.history(rel)?;
    let id = &file.data.entries[0].id;
    fs::write(file.dir.join(id), "changed")?;
    assert!(a.content(rel, id).is_err());
    let sentinel = a.base()?.join("safe.tex");
    fs::write(&sentinel, "safe")?;
    let manifest = file.dir.join("entries.json");
    let tampered = fs::read_to_string(&manifest)?.replace(id, "../safe.tex");
    fs::write(&manifest, tampered.as_bytes())?;
    assert!(a.delete(rel, "../safe.tex").is_err());
    assert!(a.create(&Options::default(), rel, "b", "test").is_err());
    assert_eq!(fs::read_to_string(&manifest)?, tampered);
    assert_eq!(fs::read_to_string(&sentinel)?, "safe");
    Ok(())
}

#[cfg(unix)]
#[test]
fn linked_projects_and_archives_are_rejected() -> Result<()> {
    use std::os::unix::fs::symlink;
    let (dir, a) = fixture()?;
    let rel = "file.tex";
    symlink(dir.path().join("elsewhere"), a.root.join(rel))?;
    assert!(a.create(&Options::default(), rel, "a", "test").is_err());
    fs::remove_file(a.root.join(rel))?;
    symlink(dir.path(), a.base()?.join(resource_id(&a.root.join(rel))))?;
    assert!(a.create(&Options::default(), rel, "a", "test").is_err());
    assert!(!dir.path().join("entries.json").exists());
    Ok(())
}

#[test]
fn queue_drains_in_order_when_the_window_closes() -> Result<()> {
    let (_dir, a) = fixture()?;
    for i in 0..60 {
        let a = a.clone();
        drop(worker::submit(move || {
            a.record(
                &Options::default(),
                "main.tex",
                None,
                Some(&i.to_string()),
                Source::Saved,
                i * 11_000,
            )
        }));
    }
    worker::flush()?;
    let rows = contents(&a, "main.tex")?;
    assert_eq!(rows.len(), 50);
    assert_eq!(rows[0], "59");
    assert_eq!(rows[49], "10");
    Ok(())
}
