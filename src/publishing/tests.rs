use super::*;
use crate::project::atomic_write;
use std::io;
use std::sync::atomic::AtomicBool;
use zip::ZipArchive;

static FLAG: AtomicBool = AtomicBool::new(false);
const RUN: &AtomicBool = &FLAG;

fn setup() -> Result<(TempDir, PathBuf)> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    atomic_write(
        &root.join("main.tex"),
        br"\documentclass{article}
\usepackage{custom}
\begin{document}
\input{chapters/results}
\bibliographystyle{ieeetr}
\bibliography{sources}
\end{document}",
    )?;
    atomic_write(
        &root.join("chapters/results.tex"),
        br"Results \cite{light}.",
    )?;
    fs::write(root.join("custom.sty"), "% Local style")?;
    fs::write(
        root.join("sources.bib"),
        "@book{light, title={Brightness}, author={White, Alice}, publisher={Prism}, year={2026}}",
    )?;
    fs::write(root.join("notes.tex"), "Extra")?;
    fs::write(root.join("main.pdf"), "last good PDF")?;
    fs::write(root.join("main.synctex.gz"), "last good map")?;
    fs::write(root.join("main.bbl"), "unrelated old bibliography")?;
    fs::write(root.join("main.aux"), "old references")?;
    fs::write(root.join("AGENTS.md"), "never include")?;
    fs::write(root.join(".hidden.tex"), "private")?;
    fs::write(root.join("private.txt"), "-----BEGIN PRIVATE KEY-----")?;
    atomic_write(&root.join(".git/config"), b"never include")?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("sources.bib"), root.join("link.bib"))?;
    Ok((temp, root))
}

fn prepare(
    root: &Path,
    profile: SubmissionProfile,
    engine: CompilerEngine,
) -> Result<SubmissionManifest> {
    SubmissionManifest::prepare(root.to_owned(), "main.tex".into(), engine, profile, RUN)
}

#[test]
fn offline_packages_use_current_references_and_preserve_preview() -> Result<()> {
    let (_temp, root) = setup()?;
    for engine in CompilerEngine::ALL {
        for profile in [SubmissionProfile::Arxiv, SubmissionProfile::Journal] {
            let journal = profile == SubmissionProfile::Journal;
            let m = prepare(&root, profile, engine)?;
            ensure!(m.report.compiled, "{engine:?} {:?}", m.report.issues);
            let mut selection = m.selection();
            let chosen = |name| selection.iter().any(|&i| m.files[i].path == name);
            for path in ["main.tex", "chapters/results.tex", "main.bbl", "custom.sty"] {
                ensure!(
                    chosen(path),
                    "Missing {path} for {engine:?} {:?}",
                    m.report.issues
                );
            }
            assert_eq!(chosen("sources.bib"), journal);
            assert!(!chosen("notes.tex"));
            assert!(!chosen("main.pdf"));
            assert_eq!(m.files.len(), 6 + journal as usize);
            if journal {
                selection.insert(
                    m.files
                        .iter()
                        .position(|f| f.origin == Origin::ManuscriptPdf)
                        .unwrap(),
                );
            }
            let package = m.verify(&selection, RUN)?;
            ensure!(
                package.report.compiled,
                "{engine:?} {:?}",
                package.report.issues
            );
            let page = crate::pdf::render_page(package.preview.as_ref().unwrap(), 0, 600, false)?;
            let text: String = page.glyphs.iter().map(|g| g.value).collect();
            ensure!(
                text.to_lowercase().contains("brightness"),
                "{engine:?} {profile:?} {text} {:?}",
                package.report.issues
            );
            let out = tempfile::tempdir()?;
            let dest = out.path().join(profile.name(&root));
            package.stage(&dest, false, RUN)?.persist_noclobber(&dest)?;
            let mut zip = ZipArchive::new(fs::File::open(dest)?)?;
            assert_eq!(zip.len(), selection.len());
            assert!(
                zip.by_name("main.bbl")?
                    .bytes()
                    .collect::<io::Result<Vec<_>>>()?
                    .windows(10)
                    .any(|s| s == b"Brightness")
            );
            if journal {
                let mut prefix = [0; 4];
                zip.by_name("main.pdf")?.read_exact(&mut prefix)?;
                assert_eq!(&prefix, b"%PDF");
            }
        }
    }
    assert_eq!(
        fs::read(root.join("main.bbl"))?,
        b"unrelated old bibliography"
    );
    assert_eq!(fs::read(root.join("main.pdf"))?, b"last good PDF");
    assert_eq!(fs::read(root.join("main.synctex.gz"))?, b"last good map");
    Ok(())
}

#[test]
fn unsafe_stale_and_cancelled_packages_do_not_export() -> Result<()> {
    let (_temp, root) = setup()?;
    let mut m = prepare(&root, SubmissionProfile::Arxiv, CompilerEngine::Tectonic)?;
    let mut selection = m.selection();
    let main = m
        .files
        .iter()
        .position(|f| f.origin == Origin::Main)
        .unwrap();
    assert!(m.verify(&selection, &AtomicBool::new(true)).is_err());
    selection.remove(&main);
    assert!(m.verify(&selection, RUN).is_err());
    selection.insert(main);
    m.files[main].path = "../outside.tex".into();
    assert!(m.verify(&selection, RUN).is_err());
    m.files[main].path = "main.tex".into();
    fs::write(
        root.join("chapters/results.tex"),
        "changed by another program",
    )?;
    assert!(m.verify(&selection, RUN).is_err());
    for rel in [
        ".git/config",
        ".prism/data.tex",
        "a/../b",
        "a/.hidden.tex",
        "a/creDentials.json",
        "x.pem",
        "D:/evil.tex",
        "/etc/passwd",
        "a\\test.tex",
    ] {
        assert!(!safe_path(rel), "{rel}");
    }
    Ok(())
}

#[test]
fn incomplete_zip_requires_explicit_confirmation() -> Result<()> {
    let (_temp, root) = setup()?;
    let m = prepare(&root, SubmissionProfile::Arxiv, CompilerEngine::Tectonic)?;
    let mut selection = m.selection();
    selection.retain(|&i| m.files[i].path != "chapters/results.tex");
    let package = m.verify(&selection, RUN)?;
    assert!(!package.report.compiled);
    assert!(package.report.issues.iter().any(|d| d.severity == "error"));
    let dest = root.join("submission.zip");
    assert!(package.stage(&dest, false, RUN).is_err());
    assert!(
        package
            .stage(&dest.with_extension("tex"), true, RUN)
            .is_err()
    );
    let pending = package.stage(&dest, true, RUN)?;
    fs::write(&dest, b"keep me")?;
    assert!(pending.persist_noclobber(&dest).is_err());
    assert_eq!(fs::read(&dest)?, b"keep me");
    Ok(())
}

#[test]
fn figure_paths_sources_and_supplementary_files() -> Result<()> {
    let (_temp, root) = setup()?;
    fs::write(
        root.join("main.tex"),
        r"\documentclass{article}
\usepackage{graphicx}
\graphicspath{{plots/}}
\begin{document}
% \includegraphics{old}
\includegraphics[width=2cm]{plot}
\includegraphics{missing}
\input{\variable}
\end{document}",
    )?;
    atomic_write(
        &root.join("plots/plot.pdf"),
        include_bytes!("../../assets/templates/research-article.pdf"),
    )?;
    fs::write(root.join("old.pdf"), "old")?;
    fs::write(root.join("data.csv"), "1,2")?;
    let m = prepare(&root, SubmissionProfile::Arxiv, CompilerEngine::Tectonic)?;
    let selection = m.selection();
    let names: Vec<_> = selection
        .iter()
        .map(|&i| m.files[i].path.as_str())
        .collect();
    assert_eq!(names, ["main.tex", "plots/plot.pdf"]);
    assert!(
        m.report
            .issues
            .iter()
            .any(|d| d.message.contains("missing"))
    );
    assert!(m.files.iter().any(|f| f.path == "data.csv"));
    Ok(())
}

#[test]
fn a_nested_main_preserves_paths_and_can_switch_to_bib_sources() -> Result<()> {
    let (_temp, root) = setup()?;
    let main = "manuscript/paper.tex";
    atomic_write(
        &root.join(main),
        br"\documentclass{article}
\begin{document}
\input{sections/result}
\bibliographystyle{ieeetr}
\bibliography{sources}
\end{document}",
    )?;
    atomic_write(
        &root.join("manuscript/sections/result.tex"),
        br"Nested chapter \cite{light}.",
    )?;
    fs::copy(
        root.join("sources.bib"),
        root.join("manuscript/sources.bib"),
    )?;
    let m = SubmissionManifest::prepare(
        root.clone(),
        main.into(),
        CompilerEngine::Tectonic,
        SubmissionProfile::Arxiv,
        RUN,
    )?;
    let mut selection = m.selection();
    let names = |selection: &Selection| {
        selection
            .iter()
            .map(|&i| m.files[i].path.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&selection),
        [
            "manuscript/paper.bbl",
            "manuscript/paper.tex",
            "manuscript/sections/result.tex"
        ]
    );
    let p = m.verify(&selection, RUN)?;
    ensure!(p.report.compiled, "{:?}", p.report.issues);
    selection.retain(|&i| m.files[i].origin != Origin::Generated);
    let missing = m.verify(&selection, RUN)?;
    ensure!(!missing.report.compiled);
    assert!(
        missing
            .report
            .issues
            .iter()
            .any(|i| i.message == tr!("submit.missing_bib"))
    );
    selection.insert(
        m.files
            .iter()
            .position(|f| f.path == "manuscript/sources.bib")
            .unwrap(),
    );
    let replaced = m.verify(&selection, RUN)?;
    ensure!(replaced.report.compiled, "{:?}", replaced.report.issues);
    assert_eq!(
        names(&selection),
        [
            "manuscript/paper.tex",
            "manuscript/sections/result.tex",
            "manuscript/sources.bib"
        ]
    );
    assert!(!root.join("manuscript/paper.bbl").exists());
    Ok(())
}

#[test]
fn source_issues_are_localized_and_a_failed_preflight_never_reuses_outputs() -> Result<()> {
    let (_temp, root) = setup()?;
    fs::write(
        root.join("chapters/results.tex"),
        r"\label{a}
\label{a}
See \ref{unknown}, \cite{phantom}.
\input{missing-chapter}",
    )?;
    let m = prepare(&root, SubmissionProfile::Journal, CompilerEngine::Tectonic)?;
    assert!(!m.report.compiled);
    let issues = &m.report.issues;
    for (line, needle) in [
        (2, "a"),
        (3, "unknown"),
        (3, "phantom"),
        (4, "missing-chapter"),
    ] {
        ensure!(
            issues.iter().any(|i| i
                .file
                .as_deref()
                .is_some_and(|p| relative(p) == "chapters/results.tex")
                && i.line == Some(line)
                && i.message.contains(needle)),
            "Line {line} {needle}: {issues:?}"
        );
    }
    assert!(
        m.files
            .iter()
            .all(|f| !matches!(f.origin, Origin::Generated | Origin::ManuscriptPdf))
    );
    assert!(
        m.selection()
            .iter()
            .any(|&i| m.files[i].path == "sources.bib")
    );
    Ok(())
}

#[test]
fn changing_the_snapshot_or_zip_cannot_bypass_review() -> Result<()> {
    let (_temp, root) = setup()?;
    let m = prepare(&root, SubmissionProfile::Arxiv, CompilerEngine::Tectonic)?;
    let selection = m.selection();
    let package = m.verify(&selection, RUN)?;
    let dest = root.join("export.zip");
    package.zip.as_file().set_len(10)?;
    assert!(package.stage(&dest, true, RUN).is_err());
    assert!(!dest.exists());
    fs::write(m.snapshot.path().join("chapters/results.tex"), "substitute")?;
    assert!(m.verify(&selection, RUN).is_err());
    Ok(())
}

#[test]
fn manual_supplements_and_pdf_figures_survive_the_bbl_only_build() -> Result<()> {
    let (_temp, root) = setup()?;
    fs::write(
        root.join("main.tex"),
        br"\documentclass{article}
\usepackage{graphicx}
\begin{document}
\input{chapters/results}
\includegraphics[width=2cm]{figures/chart.pdf}
\bibliographystyle{ieeetr}
\bibliography{sources}
\end{document}",
    )?;
    atomic_write(
        &root.join("figures/chart.pdf"),
        include_bytes!("../../assets/templates/research-article.pdf"),
    )?;
    atomic_write(&root.join("data/sample.csv"), b"year,value\n2026,1")?;
    let m = prepare(&root, SubmissionProfile::Arxiv, CompilerEngine::Tectonic)?;
    let mut selection = m.selection();
    ensure!(
        selection
            .iter()
            .any(|&i| m.files[i].path == "figures/chart.pdf")
    );
    assert!(
        selection.insert(
            m.files
                .iter()
                .position(|f| f.path == "data/sample.csv")
                .unwrap()
        )
    );
    let p = m.verify(&selection, RUN)?;
    ensure!(p.report.compiled, "{:?}", p.report.issues);
    let dest = root.join("results.zip");
    p.stage(&dest, false, RUN)?.persist_noclobber(&dest)?;
    let mut zip = ZipArchive::new(fs::File::open(dest)?)?;
    let mut csv = String::new();
    zip.by_name("data/sample.csv")?.read_to_string(&mut csv)?;
    assert_eq!(csv, "year,value\n2026,1");
    assert!(zip.by_name("figures/chart.pdf").is_ok());
    assert!(zip.by_name("main.pdf").is_err());
    assert!(zip.by_name("sources.bib").is_err());
    Ok(())
}

#[test]
fn a_missing_database_cannot_produce_a_verified_empty_bibliography() -> Result<()> {
    let (_temp, root) = setup()?;
    fs::remove_file(root.join("sources.bib"))?;
    for engine in CompilerEngine::ALL {
        let m = prepare(&root, SubmissionProfile::Arxiv, engine)?;
        let p = m.verify(&m.selection(), RUN)?;
        ensure!(
            !p.report.compiled,
            "{engine:?}: {:?} -> {:?}",
            m.report.issues,
            p.report.issues
        );
        assert!(!m.files.iter().any(|f| f.origin == Origin::Generated));
    }
    Ok(())
}

#[test]
fn dynamic_chapters_are_recorded_and_scanned_without_sharing_the_input_map() -> Result<()> {
    let (_temp, root) = setup()?;
    fs::write(
        root.join("main.tex"),
        br"\documentclass{article}
\newcommand{\chapterfile}{chapters/results}
\begin{document}
\input{\chapterfile}
\end{document}",
    )?;
    fs::write(
        root.join("chapters/results.tex"),
        br"Via a macro. \input chapters/detail.tex
",
    )?;
    fs::write(root.join("chapters/detail.tex"), "Nested input.")?;
    for engine in CompilerEngine::ALL {
        let m = prepare(&root, SubmissionProfile::Arxiv, engine)?;
        let selection = m.selection();
        let selected: Vec<_> = selection
            .iter()
            .map(|&i| m.files[i].path.as_str())
            .collect();
        ensure!(
            selected == ["chapters/detail.tex", "chapters/results.tex", "main.tex"],
            "{engine:?}: {selected:?} {:?}",
            m.report.issues
        );
        ensure!(m.verify(&selection, RUN)?.report.compiled);
    }
    assert_eq!(fs::read(root.join("main.synctex.gz"))?, b"last good map");
    // A missing file stops compilation. Literal unbraced inputs are still selected.
    fs::write(
        root.join("main.tex"),
        br"\documentclass{article}
\begin{document}
\input chapters/detail.tex
\input{absent}
\end{document}",
    )?;
    let m = prepare(&root, SubmissionProfile::Journal, CompilerEngine::Tectonic)?;
    assert!(!m.report.compiled);
    assert!(
        m.selection()
            .iter()
            .any(|&i| m.files[i].path == "chapters/detail.tex")
    );
    Ok(())
}
