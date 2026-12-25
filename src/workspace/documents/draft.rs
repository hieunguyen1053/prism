use super::*;

impl Workspace {
    pub(in crate::workspace) fn toggle_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.build.job.is_some() {
            return;
        }
        self.show_panel(Panel::Pdf, cx);
        if self.build.draft {
            self.compile(true, w, cx)
        } else {
            self.build.draft = true;
            if let Err(err) = self.begin_build(false, None, w, cx) {
                self.build.draft = false;
                self.error(err, cx);
            }
        }
    }

    pub(in crate::workspace) fn can_export_final(&self) -> bool {
        !self.preview.draft
            && !self.build.draft
            && self.build.job.is_none()
            && !self.tabs.iter().any(|t| t.dirty)
            && self.build.report.as_ref().is_some_and(|r| {
                r.pdf.as_ref() == Some(&self.preview.file) && r.id == self.build.seq
            })
    }

    pub(in crate::workspace) fn export_final(&mut self, cx: &mut Context<Self>) {
        if !self.can_export_final() {
            self.msg(
                "Recompile normally to export an up-to-date final PDF.",
                true,
                cx,
            );
            return;
        }
        let report = self.build.report.clone().unwrap();
        let root = self.root.clone();
        let bytes = self.preview.data.clone();
        let name = format!(
            "{}-final.pdf",
            Path::new(&self.preview.file)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
        );
        let rx = cx.prompt_for_new_path(&root, Some(&name));
        cx.spawn(async move |this, cx| {
            let dest = match rx.await {
                Ok(Ok(Some(dest))) => dest,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(err)) => {
                    let _ = this.update(cx, |s, cx| s.error(err, cx));
                    return;
                }
            };
            let valid = this.read_with(cx, |s, _| {
                s.can_export_final()
                    && s.build.seq == report.id
                    && Arc::ptr_eq(&s.preview.data, &bytes)
            });
            if !valid.unwrap_or(false) {
                let _ = this.update(cx, |s, cx| {
                    s.error("Preview changed. Recompile and export again.", cx)
                });
                return;
            }
            let result = cx
                .background_spawn(async move { copy_final(&root, &report, &bytes, &dest) })
                .await;
            let _ = this.update(cx, |s, cx| match result {
                Ok(()) => s.msg("Final PDF exported.", false, cx),
                Err(e) => s.error(e, cx),
            });
        })
        .detach();
    }

    #[cfg(feature = "visual-tests")]
    pub(in crate::workspace) async fn exercise_draft(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let image = root.join("draft-figure.png");
        let file = root.join("main.tex");
        let sync = root.join("main.synctex.gz");
        let pdf = root.join("main.pdf");
        let original = fs::read_to_string(&file)?;
        let (saved, map) = (fs::read(&pdf)?, fs::read(&sync)?);
        image::RgbImage::from_pixel(360, 220, image::Rgb([30u8, 120, 195])).save(&image)?;
        let source = r"\documentclass{article}
\usepackage{graphicx}
\begin{document}
\section{Image preview}
\includegraphics[width=\linewidth]{draft-figure.png}
\end{document}";
        let realtime = d.change(|s, w, cx| {
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            s.load_files(cx);
            s.replace(0..original.len(), source.into(), Some(0..0), w, cx);
            s.toggle_draft(w, cx);
            realtime
        })?;
        d.until("draft preview", |s, _| s.build.job.is_none())
            .await?;
        ensure!(
            d.read(|s, _| s.build.error.is_none()
                && s.preview.draft
                && s.build.draft
                && !s.can_export_final()
                && s.build.report.is_none())?,
            "Draft leaked into final output"
        );
        ensure!(
            fs::read_to_string(&file)? == original
                && fs::read(&pdf)? == saved
                && fs::read(&sync)? == map,
            "Draft changed project files"
        );
        d.frame().await?;
        d.frame().await?;
        d.shot("draft-preview")?;
        d.key("cmd-enter").await?;
        d.until("normal build", |s, _| s.build.job.is_none())
            .await?;
        ensure!(
            d.read(|s, _| s.can_export_final())?,
            "Final should become exportable again"
        );
        let export = root.join("export-check.pdf");
        d.read(|s, _| {
            copy_final(
                &s.root,
                s.build.report.as_ref().unwrap(),
                &s.preview.data,
                &export,
            )
        })??;
        ensure!(
            fs::read(&export)? == fs::read(&pdf)? && fs::read(&pdf)? != saved,
            "Export final PDF"
        );
        fs::remove_file(export)?;
        d.frame().await?;
        d.frame().await?;
        d.shot("final-preview")?;
        d.change(|s, w, cx| {
            s.toggle_draft(w, cx);
            s.interrupt_build(cx);
            s.replace(0..source.len(), original, Some(0..0), w, cx);
            s.settings.realtime = realtime;
        })?;
        fs::remove_file(image)?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.compile(false, w, cx)
        })?;
        d.until("restore final", |s, _| {
            s.build.job.is_none() && s.build.error.is_none()
        })
        .await?;
        eprintln!(
            "✓ draft with unsaved source, isolated output, normal rebuild and final-only export"
        );
        Ok(())
    }
}

fn copy_final(root: &Path, report: &compiler::Report, bytes: &[u8], dest: &Path) -> Result<()> {
    ensure!(
        dest.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
            && !dest.is_symlink(),
        "Choose a PDF destination."
    );
    let name = report
        .pdf
        .as_deref()
        .context("Recompile to generate a final PDF.")?;
    let output = project::project_path(root, name)?;
    ensure!(
        report.current(root)? && fs::read(&output)? == bytes,
        "Sources or output changed. Recompile before exporting."
    );
    if dest != output {
        project::atomic_write(dest, bytes)?
    }
    Ok(())
}
