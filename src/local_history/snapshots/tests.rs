use super::*;

fn fixture() -> Result<(tempfile::TempDir, Archive, Options)> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("paper");
    fs::create_dir_all(root.join("figures"))?;
    fs::write(root.join("main.tex"), "draft")?;
    fs::write(root.join("figures/paper.png"), [0, 1, 2, 3])?;
    let home = Some(dir.path().join("profile"));
    Ok((dir, Archive { root, home }, Options::default()))
}

#[test]
fn fixed_windows_keep_original_and_deduplicate_assets() -> Result<()> {
    let (_d, a, o) = fixture()?;
    for (time, content) in [
        (1, "first"),
        (2, "second"),
        (270_000, "third"),
        (301_000, "fourth"),
    ] {
        fs::write(a.root.join("main.tex"), content)?;
        a.capture(&o, "You", time)?;
    }
    let versions = a.project_versions()?;
    assert_eq!(versions.len(), 3);
    assert_eq!(versions[1].when, 270_000);
    assert_eq!(a.snapshot_bytes(&versions[2].files["main.tex"])?, b"first");
    assert_eq!(
        a.snapshot_db()?
            .query_row("SELECT count(*) FROM objects", [], |r| r.get::<_, i64>(0))?,
        4
    );
    assert!(!a.root.join(".git").exists());
    Ok(())
}

#[test]
fn labels_pin_versions_through_pruning_and_can_be_edited() -> Result<()> {
    let (_d, a, mut o) = fixture()?;
    o.max_entries = 1;
    a.capture(&o, "You", 1)?;
    let id = a.project_versions()?[0].id;
    a.change_label(id, None, Some("Draft"))?;
    a.change_label(id, None, Some("Thesis"))?;
    a.change_label(id, Some("Draft"), Some("Submission"))?;
    assert!(a.change_label(id, None, Some("Submission")).is_err());
    a.change_label(id, Some("Thesis"), None)?;
    for i in 1..6 {
        fs::write(a.root.join("main.tex"), i.to_string())?;
        a.capture(&o, "You", i * GROUP_MS)?;
    }
    let versions = a.project_versions()?;
    assert_eq!(versions.len(), 3);
    assert_eq!(versions[2].labels, ["Submission"]);
    a.clear_project()?;
    assert!(a.project_versions()?.is_empty());
    Ok(())
}

#[test]
fn restores_project_and_single_file_and_undo_is_stale_safe() -> Result<()> {
    let (_d, a, o) = fixture()?;
    let p = |path: &str| a.root.join(path);
    a.capture(&o, "You", 1)?;
    let target = a.project_versions()?.remove(0);
    fs::write(p("main.tex"), "revised")?;
    fs::write(p("refs.bib"), "entry")?;
    fs::remove_file(p("figures/paper.png"))?;
    let file = a.prepare_project_restore(&o, &target, Some("figures/paper.png"))?;
    a.restore_project(&o, &file)?;
    assert_eq!(fs::read(p("figures/paper.png"))?, [0, 1, 2, 3]);
    assert_eq!(fs::read(p("main.tex"))?, b"revised");
    let all = a.prepare_project_restore(&o, &target, None)?;
    assert_eq!(all.removed(), ["refs.bib"]);
    a.restore_project(&o, &all)?;
    assert!(!p("refs.bib").exists());
    assert_eq!(fs::read(p("main.tex"))?, b"draft");
    a.restore_project(&o, &all.reverse())?;
    assert_eq!(fs::read(p("refs.bib"))?, b"entry");
    assert_eq!(fs::read(p("main.tex"))?, b"revised");
    fs::write(p("refs.bib"), "external")?;
    assert!(a.restore_project(&o, &all).is_err());
    assert_eq!(fs::read(p("main.tex"))?, b"revised");
    assert_eq!(fs::read(p("refs.bib"))?, b"external");
    Ok(())
}

#[test]
fn excluded_private_and_generated_files_never_enter_zip_or_get_removed() -> Result<()> {
    let (d, a, mut o) = fixture()?;
    o.exclude = "notes/**".into();
    fs::create_dir(a.root.join("notes"))?;
    for path in [
        "main.pdf",
        "main.aux",
        "notes/idea.tex",
        ".env",
        "password.tex",
    ] {
        fs::write(
            a.root.join(path),
            if path == "password.tex" {
                "api_key=abcdefghijklmn"
            } else {
                "outside"
            },
        )?;
    }
    fs::write(a.root.join("figures/plot.pdf"), b"%PDF\x00")?;
    a.capture(&o, "You", 1)?;
    let v = a.project_versions()?.remove(0);
    let zip = d.path().join("export.zip");
    a.export_version(&v, &zip)?;
    let mut z = zip::ZipArchive::new(fs::File::open(zip)?)?;
    assert_eq!(z.len(), 3);
    let mut data = vec![];
    z.by_name("figures/plot.pdf")?.read_to_end(&mut data)?;
    assert_eq!(data, b"%PDF\x00");
    o.exclude.clear();
    fs::write(a.root.join("password.tex"), "public")?;
    fs::write(a.root.join("main.tex"), "revised")?;
    let plan = a.prepare_project_restore(&o, &v, None)?;
    assert_eq!(plan.changes.len(), 1);
    a.restore_project(&o, &plan)?;
    assert!(a.root.join("notes/idea.tex").exists());
    assert!(a.root.join("password.tex").exists());
    Ok(())
}

#[test]
fn disabled_recording_and_tampered_blob() -> Result<()> {
    let (_d, a, mut o) = fixture()?;
    o.enabled = false;
    a.capture(&o, "You", 1)?;
    assert!(!a.snapshot_path()?.exists());
    o.enabled = true;
    a.capture(&o, "You", 2)?;
    let v = a.project_versions()?.remove(0);
    fs::write(a.root.join("main.tex"), "revised")?;
    let plan = a.prepare_project_restore(&o, &v, None)?;
    a.snapshot_db()?.execute(
        "UPDATE objects SET data=x'00' WHERE hash=?1",
        [&v.files["main.tex"]],
    )?;
    assert!(a.restore_project(&o, &plan).is_err());
    assert_eq!(fs::read(a.root.join("main.tex"))?, b"revised");
    Ok(())
}

#[test]
fn deleting_and_renaming_preserve_the_last_saved_contents_in_a_window() -> Result<()> {
    let (_d, a, o) = fixture()?;
    a.capture(&o, "You", 1)?;
    fs::write(a.root.join("main.tex"), "new contents")?;
    fs::write(a.root.join("figures/paper.png"), [0, 1, 2, 8])?;
    a.capture(&o, "You", 2)?;
    fs::rename(a.root.join("main.tex"), a.root.join("thesis.tex"))?;
    a.capture(&o, "You", 3)?;
    fs::remove_file(a.root.join("figures/paper.png"))?;
    a.capture(&o, "You", 4)?;
    let v = a.project_versions()?;
    assert_eq!(v.len(), 4);
    assert_eq!(a.snapshot_bytes(&v[2].files["main.tex"])?, b"new contents");
    assert_eq!(
        a.snapshot_bytes(&v[1].files["figures/paper.png"])?,
        [0, 1, 2, 8]
    );
    let plan = a.prepare_project_restore(&o, &v[2], None)?;
    a.restore_project(&o, &plan)?;
    assert_eq!(fs::read(a.root.join("figures/paper.png"))?, [0, 1, 2, 8]);
    assert_eq!(fs::read(a.root.join("main.tex"))?, b"new contents");
    assert!(!a.root.join("thesis.tex").exists());
    Ok(())
}

#[test]
fn changing_a_file_after_confirmation_never_overwrites_unreviewed_data() -> Result<()> {
    let (_d, a, o) = fixture()?;
    a.capture(&o, "You", 1)?;
    let target = a.project_versions()?.remove(0);
    fs::write(a.root.join("main.tex"), "reviewed")?;
    fs::remove_file(a.root.join("figures/paper.png"))?;
    let plan = a.prepare_project_restore(&o, &target, None)?;
    fs::write(a.root.join("figures/paper.png"), [0, 10])?;
    assert!(a.restore_project(&o, &plan).is_err());
    assert_eq!(fs::read(a.root.join("figures/paper.png"))?, [0, 10]);
    assert_eq!(fs::read(a.root.join("main.tex"))?, b"reviewed");
    Ok(())
}

#[test]
fn profile_inside_project_does_not_create_history_or_a_lock() -> Result<()> {
    let (_d, mut a, o) = fixture()?;
    a.home = Some(a.root.join("profile"));
    assert!(a.capture(&o, "You", 1).is_err());
    assert!(!a.root.join("profile").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn restore_does_not_follow_links_created_after_preview() -> Result<()> {
    let (d, a, o) = fixture()?;
    a.capture(&o, "You", 1)?;
    let v = a.project_versions()?.remove(0);
    fs::remove_dir_all(a.root.join("figures"))?;
    let plan = a.prepare_project_restore(&o, &v, None)?;
    let outside = d.path().join("elsewhere");
    fs::create_dir(&outside)?;
    std::os::unix::fs::symlink(&outside, a.root.join("figures"))?;
    assert!(a.restore_project(&o, &plan).is_err());
    assert!(!outside.join("paper.png").exists());
    Ok(())
}

#[test]
fn recovering_the_main_source_leaves_its_compiled_pdf_in_place() -> Result<()> {
    let (_d, a, o) = fixture()?;
    let pdf = a.root.join("main.pdf");
    fs::write(&pdf, b"last successful build")?;
    a.capture(&o, "You", 1)?;
    let target = a.project_versions()?.remove(0);
    fs::remove_file(a.root.join("main.tex"))?;
    for choice in [Some("main.tex"), None] {
        let plan = a.prepare_project_restore(&o, &target, choice)?;
        assert_eq!(plan.changes.len(), 1);
        a.restore_project(&o, &plan)?;
        assert_eq!(fs::read(&pdf)?, b"last successful build");
        a.restore_project(&o, &plan.reverse())?;
        assert!(!a.root.join("main.tex").exists());
        assert_eq!(fs::read(&pdf)?, b"last successful build");
    }
    Ok(())
}

#[test]
fn restoring_away_a_new_source_keeps_its_output_out_of_history() -> Result<()> {
    let (_d, a, o) = fixture()?;
    a.capture(&o, "You", 1)?;
    let target = a.project_versions()?.remove(0);
    let pdf = a.root.join("chapter.pdf");
    let tex = a.root.join("chapter.tex");
    fs::write(&tex, "New chapter")?;
    fs::write(&pdf, b"last successful build")?;
    let plan = a.prepare_project_restore(&o, &target, None)?;
    assert_eq!(plan.removed(), ["chapter.tex"]);
    a.restore_project(&o, &plan)?;
    assert!(!tex.exists());
    assert_eq!(fs::read(&pdf)?, b"last successful build");
    assert!(a.known_outputs()?.contains("chapter.pdf", &pdf.metadata()?));
    assert!(!a.project_versions()?[0].files.contains_key("chapter.pdf"));
    a.restore_project(&o, &plan.reverse())?;
    assert_eq!(fs::read_to_string(&tex)?, "New chapter");
    assert_eq!(fs::read(&pdf)?, b"last successful build");
    // A new input using the old path is a genuine source.
    fs::remove_file(&tex)?;
    fs::write(&pdf, b"replacement figure")?;
    a.capture(&o, "You", 2)?;
    assert!(!a.known_outputs()?.contains("chapter.pdf", &pdf.metadata()?));
    assert!(a.project_versions()?[0].files.contains_key("chapter.pdf"));
    Ok(())
}

#[test]
fn project_restore_and_undo_leave_head_and_staging_unchanged() -> Result<()> {
    let (_d, a, o) = fixture()?;
    let head = crate::vcs::fixture::init(&a.root, &["main.tex", "figures/paper.png"])?;
    let repo = git2::Repository::open(&a.root)?;
    let path = a.root.join("main.tex");
    a.capture(&o, "You", 1)?;
    let target = a.project_versions()?.remove(0);
    fs::write(&path, "staged")?;
    let mut index = repo.index()?;
    index.add_path(Path::new("main.tex"))?;
    index.write()?;
    let staged = fs::read(repo.path().join("index"))?;
    fs::write(&path, "newer local edits")?;
    let plan = a.prepare_project_restore(&o, &target, None)?;
    for (operation, expected) in [
        (plan.clone(), "draft"),
        (plan.reverse(), "newer local edits"),
    ] {
        a.restore_project(&o, &operation)?;
        assert_eq!(fs::read_to_string(&path)?, expected);
        assert_eq!(fs::read(repo.path().join("index"))?, staged);
        assert_eq!(repo.head()?.target(), Some(head));
    }
    Ok(())
}
