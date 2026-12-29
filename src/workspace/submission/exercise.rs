use super::*;
use crate::exercise::{Driver, sandbox};

const ARTICLE: &str = r"\documentclass{article}
\usepackage[margin=1in]{geometry}
\title{Light in the Urban Canopy}
\author{Urban Ecology Lab}
\date{}
\begin{document}
\maketitle
\section{Study design}
We measured sunlight along two routes \cite{light}.
\newpage
\input{chapters/results}
\bibliographystyle{ieeetr}
\bibliography{sources}
\end{document}";

async fn step(d: &mut Driver<'_, Workspace>, expected: Step) -> Result<()> {
    d.until("submission job", |s, _| s.submission.job.is_none())
        .await?;
    let (dialog, step, error) = d.read(|s, _| {
        (
            s.dialog.clone(),
            s.submission.step,
            s.submission.error.clone(),
        )
    })?;
    ensure!(
        dialog == Some(Dialog::Submission) && step == expected && error.is_none(),
        "Expected {expected:?}, found {dialog:?} {step:?}: {error:?}"
    );
    Ok(())
}

impl Workspace {
    pub(in crate::workspace) async fn exercise_publishing(d: &mut Driver<'_, Self>) -> Result<()> {
        d.until("initial build", |s, _| s.build.job.is_none())
            .await?;
        let dir = sandbox()?;
        let root = dir.join("projects/sample");
        project::atomic_write(
            &root.join("chapters/results.tex"),
            br"\section{Results}The canopy reduced light at noon.",
        )?;
        fs::write(
            root.join("sources.bib"),
            "@book{light, title={Brightness}, author={White, Alice}, publisher={Prism}, year={2026}}",
        )?;
        fs::write(root.join("notes.txt"), "Internal notes")?;
        d.change(|s, w, cx| {
            s.settings.realtime = false;
            s.settings.auto_format = false;
            s.settings.theme = "Light".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
            s.load_files(cx);
            let len = s.active_tab().unwrap().syntax.text.len();
            s.replace(0..len, ARTICLE.to_string(), Some(0..0), w, cx);
            s.compile(false, w, cx);
        })?;
        d.until("paper", |s, _| {
            s.build.job.is_none() && s.preview.page_count() == Some(2)
        })
        .await?;
        let pdf = fs::read(root.join("main.pdf"))?;
        let sync = fs::read(root.join("main.synctex.gz"))?;
        let build = d.read(|s, _| s.build.seq)?;
        d.menu("File", "Submit…").await?;
        step(d, Step::Choose).await?;
        d.shot("publishing-choose")?;
        d.key("enter").await?;
        step(d, Step::Review).await?;
        ensure!(d.read(|s, _| {
            let state = &s.submission;
            let m = state.manifest.as_ref().unwrap();
            state
                .selection
                .iter()
                .any(|&i| m.files[i].path == "main.bbl")
                && !state
                    .selection
                    .iter()
                    .any(|&i| m.files[i].path.ends_with(".bib"))
        })?);
        d.shot("publishing-files")?;
        d.key("enter").await?;
        step(d, Step::Summary).await?;
        ensure!(d.read(|s, _| {
            s.submission
                .package
                .as_ref()
                .is_some_and(|p| p.pages == 2 && p.report.compiled)
        })?);
        d.shot("publishing-checked")?;
        d.key("p").await?;
        step(d, Step::Preview).await?;
        d.key("right").await?;
        step(d, Step::Preview).await?;
        ensure!(d.read(|s, _| s.submission.page == 1 && s.submission.preview.is_some())?);
        d.shot("publishing-preview")?;
        d.key("w").await?;
        ensure!(d.read(|s, _| s.submission.fit_width)?);
        d.shot("publishing-fit-width")?;
        d.key("escape").await?;
        let dest = root.join("sample-arxiv.zip");
        d.change(|s, _, cx| s.save_submission(dest.clone(), cx))?;
        step(d, Step::Saved).await?;
        let archive = zip::ZipArchive::new(fs::File::open(dest)?)?;
        ensure!(
            archive.len() == 3
                && archive
                    .file_names()
                    .any(|name| name.is_ok_and(|n| n == "chapters/results.tex"))
        );
        d.shot("publishing-exported")?;
        d.key("escape").await?;

        ensure!(d.read(|s, _| s.build.seq == build)?);
        d.menu("Tools", "Toggle Draft Preview").await?;
        d.until("draft preview", |s, _| {
            s.build.job.is_none() && s.preview.draft
        })
        .await?;
        let (build, owner) = d.change(|s, _, cx| (s.build.seq, cx.weak_entity()))?;
        d.menu("View", "Open PDF in Separate Window").await?;
        d.until("separate viewer", |s, _| s.pdf_window.is_some())
            .await?;
        let handle = d.read(|s, _| s.pdf_window.as_ref().unwrap().handle)?;
        let mut window = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut viewer = Driver::new(owner, &mut window);
        viewer.frame().await?;
        viewer.menu("File", "Submit…").await?;
        step(d, Step::Choose).await?;
        d.key("enter").await?;
        step(d, Step::Review).await?;
        ensure!(d.read(|s, _| s.submission.report().compiled
            && s.preview.draft
            && s.build.seq == build)?);
        d.shot("publishing-from-viewer")?;
        d.key("escape").await?;
        d.menu("View", "Dock PDF").await?;
        d.until("dock PDF", |s, _| s.pdf_window.is_none()).await?;

        d.key("cmd-shift-p").await?;
        d.type_text("academic publishing").await?;
        d.key("enter").await?;
        step(d, Step::Choose).await?;
        d.key("right").await?;
        d.cx.update(|w, _| w.resize(size(px(800.), px(600.))))?;
        d.change(|s, w, cx| {
            s.settings.theme = "Dark".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
            s.settings.language = *crate::i18n::Language::ALL
                .iter()
                .find(|l| l.code == "vi")
                .unwrap();
            s.settings.language.apply(cx);
        })?;
        d.frame().await?;
        d.shot("publishing-journal-vi")?;
        d.key("enter").await?;
        step(d, Step::Review).await?;
        ensure!(d.read(|s, _| {
            let state = &s.submission;
            let m = state.manifest.as_ref().unwrap();
            state.profile == SubmissionProfile::Journal
                && state
                    .selection
                    .iter()
                    .any(|&i| m.files[i].path == "sources.bib")
                && m.files.iter().any(|f| f.origin == Origin::ManuscriptPdf)
        })?);
        d.shot("publishing-review-vi")?;
        d.key("tab").await?;
        ensure!(d.read(|s, _| s.submission.diagnostics)?);
        d.key("tab").await?;
        d.key("down").await?;
        d.key("space").await?;
        ensure!(d.read(|s, _| s.submission.folded.contains("chapters"))?);
        d.key("space").await?;
        d.key("down").await?;
        d.key("space").await?;
        d.key("enter").await?;
        step(d, Step::Summary).await?;
        ensure!(d.read(|s, _| !s.submission.package.as_ref().unwrap().report.compiled)?);
        d.shot("publishing-failure")?;
        let dest = dir.join("sample-journal.zip");
        d.change(|s, _, cx| s.save_submission(dest.clone(), cx))?;
        d.until("blocked unconfirmed export", |s, _| {
            s.submission.job.is_none() && s.submission.error.is_some()
        })
        .await?;
        ensure!(!dest.exists());
        d.key("enter").await?;
        step(d, Step::Confirm).await?;
        d.shot("publishing-confirm")?;
        d.key("escape").await?;
        step(d, Step::Summary).await?;
        d.key("enter").await?;
        d.change(|s, _, cx| s.save_submission(dest.clone(), cx))?;
        step(d, Step::Saved).await?;
        ensure!(dest.is_file());
        d.key("escape").await?;
        d.change(|s, w, cx| s.open_submission(w, cx))?;
        d.key("enter").await?;
        step(d, Step::Review).await?;
        fs::write(root.join("notes.txt"), "Changed notes")?;
        d.until("invalidated selection", |s, _| {
            s.submission.step == Step::Choose && s.submission.error.is_some()
        })
        .await?;
        d.shot("publishing-changed")?;
        d.change(|s, w, cx| {
            s.prepare_submission(cx);
            s.dismiss(w, cx);
        })?;
        d.frame().await?;
        ensure!(d.read(|s, _| s.dialog.is_none()
            && s.build.seq == build
            && s.submission.manifest.is_none())?);
        fs::write(
            root.join("chapters/results.tex"),
            r"\input{missing-section}",
        )?;
        d.change(|s, w, cx| s.open_submission(w, cx))?;
        d.key("enter").await?;
        step(d, Step::Review).await?;
        d.key("tab").await?;
        d.key("down").await?;
        d.shot("publishing-problems")?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, _| s.dialog.is_none()
                && s.active_tab()
                    .is_some_and(|t| t.rel == "chapters/results.tex"))?,
            "Problem should open the affected chapter"
        );
        ensure!(
            fs::read(root.join("main.pdf"))? == pdf
                && fs::read(root.join("main.synctex.gz"))? == sync
        );
        Ok(())
    }
}
