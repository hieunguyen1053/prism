use super::*;

impl Workspace {
    pub(in crate::workspace) fn can_toggle_draft(&self) -> bool {
        self.build.job.is_none()
            && (self.build.draft || self.files.iter().any(|f| f.kind == Kind::Tex))
    }

    pub(in crate::workspace) fn toggle_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_toggle_draft() {
            return;
        }
        if self.pdf_window.is_none() {
            self.show_panel(Panel::Pdf, cx);
        }
        self.build.draft = !self.build.draft;
        self.compile(true, w, cx);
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
            let message = if self.build.draft {
                tr!("export.draft")
            } else {
                tr!("export.recompile")
            };
            self.msg(message, true, cx);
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
                let _ = this.update(cx, |s, cx| s.error(tr!("export.changed"), cx));
                return;
            }
            let result = cx
                .background_spawn(async move { copy_final(&root, &report, &bytes, &dest) })
                .await;
            let _ = this.update(cx, |s, cx| match result {
                Ok(()) => s.msg(tr!("export.saved"), false, cx),
                Err(e) => s.error(e, cx),
            });
        })
        .detach();
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn open_compile_menu(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<Point<Pixels>> {
        let [main, arrow] = d.read(|s, _| s.preview.compile_buttons.get())?;
        let trigger = arrow.center();
        let seq = d.read(|s, _| s.build.seq)?;
        d.click(trigger.x.into(), trigger.y.into()).await?;
        let at = d
            .read(|s, _| match s.menu {
                Some((Popup::Compile, at)) if s.build.seq == seq => Some(at),
                _ => None,
            })?
            .context("Arrow should open compile options without compiling")?;
        ensure!(
            at.x == main.left() - px(1.) && at.y == main.bottom() + px(1.),
            "Compile options must align with the split button"
        );
        Ok(at + point(px(100.), px(26.)))
    }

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
        ensure!(d.read(|s, _| !s.build.draft)?, "Start in normal mode");
        Self::open_compile_menu(d).await?;
        d.shot("compile-options")?;
        let arrow = d.read(|s, _| s.preview.compile_buttons.get()[1].center())?;
        d.click(arrow.x.into(), arrow.y.into()).await?;
        ensure!(
            d.read(|s, _| s.menu.is_none())?,
            "Toggle compile options off"
        );
        Self::open_compile_menu(d).await?;
        d.click(1150., 280.).await?;
        ensure!(d.read(|s, _| s.menu.is_none())?, "Dismiss options outside");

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
            realtime
        })?;
        let item = Self::open_compile_menu(d).await?;
        d.click(item.x.into(), item.y.into()).await?;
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
        let seq = d.read(|s, _| s.build.seq)?;
        let main = d.read(|s, _| s.preview.compile_buttons.get()[0].center())?;
        d.click(main.x.into(), main.y.into()).await?;
        d.until("toolbar draft", |s, _| s.build.job.is_none())
            .await?;
        ensure!(
            d.read(|s, _| s.build.seq == seq + 1 && s.preview.draft && s.build.error.is_none())?,
            "Main button should recompile exactly one draft"
        );
        Self::open_compile_menu(d).await?;
        d.shot("draft-options")?;
        d.key("cmd-enter").await?;
        d.until("keyboard draft", |s, _| s.build.job.is_none())
            .await?;
        ensure!(
            d.read(|s, _| s.menu.is_none()
                && s.build.seq == seq + 2
                && s.preview.draft
                && s.build.draft
                && s.build.error.is_none()
                && s.build.report.is_none()
                && !s.can_export_final())?,
            "Recompile shortcut must respect the selected mode"
        );

        let invalid = r"\prismUndefined";
        d.change(|s, w, cx| {
            s.replace(0..0, invalid.into(), None, w, cx);
            s.compile(false, w, cx);
        })?;
        d.until("failed draft", |s, _| {
            s.build.job.is_none() && s.build.error.is_some()
        })
        .await?;
        ensure!(
            d.read(|s, _| s.build.draft && s.preview.draft)?,
            "Failed draft changed mode"
        );
        let seq = d.change(|s, w, cx| {
            s.settings.realtime = true;
            s.replace(0..invalid.len(), String::new(), Some(0..0), w, cx);
            s.build.seq
        })?;
        d.until("automatic draft after fixing source", |s, _| {
            s.build.seq > seq && s.build.job.is_none()
        })
        .await?;
        ensure!(
            d.read(|s, _| s.build.error.is_none()
                && s.build.draft
                && s.preview.draft
                && s.build.report.is_none()
                && !s.can_export_final())?
                && fs::read(&pdf)? == saved
                && fs::read(&sync)? == map,
            "Automatic draft must preserve the published PDF and SyncTeX"
        );
        d.change(|s, _, _| s.settings.realtime = false)?;
        let item = Self::open_compile_menu(d).await?;
        d.click(item.x.into(), item.y.into()).await?;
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
        d.change(|s, w, cx| -> Result<()> {
            s.toggle_draft(w, cx);
            ensure!(!s.can_toggle_draft(), "Do not switch modes mid-build");
            s.interrupt_build(cx);
            ensure!(
                s.build.draft && !s.preview.draft && !s.can_export_final(),
                "Cancelling the first draft must keep draft mode selected"
            );
            let (tx, _) = std::sync::mpsc::channel();
            ensure!(
                s.check_manuscript("main.tex", tx, w, cx).is_err()
                    && s.build.agent_reply.is_none()
                    && s.build.job.is_none(),
                "Draft must never be used for manuscript validation"
            );
            s.replace(0..source.len(), original, Some(0..0), w, cx);
            Ok(())
        })??;
        fs::remove_file(image)?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.toggle_draft(w, cx);
            s.settings.realtime = realtime;
        })?;
        d.until("restore final", |s, _| {
            s.build.job.is_none() && s.build.error.is_none()
        })
        .await?;
        eprintln!(
            "✓ Draft menu, toolbar, shortcut, auto compile, failure, cancellation and final-only export"
        );
        Ok(())
    }
}

fn copy_final(root: &Path, report: &compiler::Report, bytes: &[u8], dest: &Path) -> Result<()> {
    ensure!(
        dest.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
            && !dest.is_symlink(),
        "{}",
        tr!("export.destination")
    );
    let name = report.pdf.as_deref().context(tr!("export.missing"))?;
    let output = project::project_path(root, name)?;
    ensure!(
        report.current(root)? && fs::read(&output)? == bytes,
        "{}",
        tr!("export.outdated")
    );
    if dest != output {
        project::atomic_write(dest, bytes)?
    }
    Ok(())
}
