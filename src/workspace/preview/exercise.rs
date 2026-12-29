use super::*;
use crate::exercise::{Driver, sandbox};

const MAIN: &str = r"\documentclass[11pt]{article}
\usepackage[margin=1in]{geometry}

\title{Mapping the Urban Canopy}
\author{Urban Ecology Lab}
\date{}

\begin{document}
\maketitle

\begin{abstract}
We compare street temperatures in shaded and
unshaded areas across three neighbourhoods.
Tree cover reduced afternoon heat most on
streets with little wind.
\end{abstract}

\section{Introduction}
Street trees change how people experience
summer heat. We studied whether the effects
of shade vary with local wind speed.

\section{Methods}
We sampled twelve routes at noon and again
at four in the afternoon.\footnote{All times
are local.}

\subsection{Temperature readings}
Each sensor recorded the difference between
paired readings, $\Delta T = T_s - T_u$.

\newpage
\input{results}

\newpage
\section{Discussion}
The results suggest a practical way to choose
where to plant new trees.
\end{document}
";

const RESULTS: &str = r"\section{Results}
Shaded streets were cooler in all three neighbourhoods.
We observed the largest difference in the afternoon.
\begin{table}[h]
\centering
\begin{tabular}{lr}
Time & Difference \\
Noon & 1.2 \\
Afternoon & 2.3
\end{tabular}
\caption{Average temperature differences}
\end{table}
";

impl Workspace {
    pub(in crate::workspace) async fn exercise_manuscript(d: &mut Driver<'_, Self>) -> Result<()> {
        d.until("initial compilation", |s, _| s.build.job.is_none())
            .await?;
        let root = sandbox()?.join("projects/sample");
        fs::write(root.join("results.tex"), RESULTS)?;
        d.change(|s, w, cx| {
            s.settings.realtime = false;
            s.settings.auto_format = false;
            s.settings.theme = "Light".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
            s.load_files(cx);
            let len = s.active_tab().unwrap().syntax.text.len();
            s.replace(0..len, MAIN.to_string(), Some(0..0), w, cx);
            s.compile(false, w, cx);
        })?;
        d.until("three pages", |s, _| {
            s.build.job.is_none() && s.preview.page_count() == Some(3) && s.preview.has_raster()
        })
        .await?;
        d.shot("pdf-docked")?;
        let (original_width, seq, owner) = d.change(|s, _, cx| {
            s.preview.zoom = Zoom::Percent(1.);
            cx.notify();
            (s.editor_width, s.build.seq, cx.weak_entity())
        })?;
        d.frame().await?;
        d.change(|s, _, cx| {
            s.preview.go(1);
            cx.notify();
        })?;
        d.frame().await?;
        d.menu("View", "Open PDF in Separate Window").await?;
        d.until("PDF in another window", |s, cx| {
            s.pdf_window.is_some() && cx.windows().len() == 2 && s.editor_width > original_width
        })
        .await?;
        let handle = d.read(|s, _| s.pdf_window.as_ref().unwrap().handle)?;
        ensure!(handle != d.cx.window_handle());
        let mut window = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut viewer = Driver::new(owner.clone(), &mut window);
        viewer
            .until("raster in the separate PDF", |s, _| s.preview.has_raster())
            .await?;
        viewer.shot("pdf-window")?;
        let original_size = viewer.cx.update(|w, _| w.viewport_size())?;
        d.shot("editor-expanded")?;
        ensure!(
            d.read(|s, _| s.preview.page == 1
                && s.preview.zoom == Zoom::Percent(1.)
                && s.build.seq == seq)?,
            "Preserve the viewport without a new build"
        );
        d.change(|s, w, cx| s.detach_pdf(w, cx))?;
        ensure!(
            d.read(|_, cx| cx.windows().len() == 2)?,
            "No duplicate viewer"
        );
        let bar = crate::menus::height();
        let page_x = f32::from(original_size.width) - 255.;
        viewer.click(page_x, bar + 24.).await?;
        ensure!(
            d.read(|s, _| s.preview.editing_page)?,
            "Edit page in viewer"
        );
        viewer.type_text("1").await?;
        viewer.key("enter").await?;
        ensure!(
            d.read(|s, _| !s.preview.editing_page && s.preview.page == 0)?,
            "Page input navigates the separate PDF"
        );
        viewer.click(page_x, bar + 24.).await?;
        viewer.type_text("2").await?;
        viewer.key("enter").await?;
        ensure!(d.read(|s, _| s.preview.page == 1)?, "Return to page two");
        viewer.key("cmd-=").await?;
        ensure!(
            d.read(|s, _| s.preview.zoom == Zoom::Percent(1.25))?,
            "Zoom the separate viewer"
        );
        viewer.key("cmd-0").await?;
        d.menu("Tools", "Project Info").await?;
        d.until("Tools while detached", |s, _| {
            s.panel == Panel::Info && s.editor_width == original_width && s.metrics_ready()
        })
        .await?;
        d.shot("word-count")?;
        Self::exercise_word_limits(d).await?;
        let node = d
            .read(|s, _| s.preview.map.forward("results.tex", 2))?
            .context("Results SyncTeX")?;
        let (x, y) = viewer.read(|s, _| {
            let p = &s.preview;
            let b = p.pages[node.page - 1].bounds.get();
            (
                f32::from(b.left()) + p.scale * node.x,
                f32::from(b.top()) + p.scale * node.y,
            )
        })?;
        viewer.down(x, y, MouseButton::Left, 2).await?;
        viewer.up(x, y, MouseButton::Left, 2)?;
        d.until("inverse search in editor", |s, _| {
            s.active_tab().is_some_and(|t| t.rel == "results.tex")
        })
        .await?;
        d.menu("View", "Show in PDF").await?;
        viewer.frame().await?;
        ensure!(
            d.read(
                |s, _| s.preview.highlight.is_some_and(|(i, _)| i == 1) && s.panel == Panel::Info
            )?,
            "Forward search keeps Tools open"
        );
        viewer.shot("pdf-search")?;
        let (start, end) = viewer.read(|s, _| {
            let p = &s.preview;
            let page = &p.pages[1];
            let raster = page.raster.as_ref().unwrap();
            let pos = |i: usize| {
                let rect = raster.glyphs[i].bounds;
                (
                    f32::from(page.bounds.get().left()) + (rect.x + rect.w / 2.) * p.scale,
                    f32::from(page.bounds.get().top()) + (rect.y + rect.h / 2.) * p.scale,
                )
            };
            (pos(10), pos(24))
        })?;
        viewer.drag(start, end).await?;
        ensure!(
            viewer.read(|s, _| s
                .preview
                .selected
                .as_ref()
                .is_some_and(|(page, sel)| *page == 1 && sel.text.len() >= 10))?,
            "Select text in viewer"
        );
        viewer.shot("pdf-selected")?;
        let at = viewer.read(|s, _| s.preview.toolbar_anchor().unwrap().0)?;
        viewer
            .click(f32::from(at.x) + 46., f32::from(at.y) + 26.)
            .await?;
        viewer.type_text("explain this").await?;
        viewer.dispatch_key("cmd-w")?;
        d.until(
            "PDF question follows the selection while docking",
            |s, cx| {
                s.pdf_window.is_none()
                    && value(&s.preview_prompt, cx) == "explain this"
                    && value(&s.selection_input, cx).is_empty()
            },
        )
        .await?;
        d.menu("View", "Open PDF in Separate Window").await?;
        d.until("reopen with the same selection", |s, cx| {
            s.pdf_window.is_some() && value(&s.preview_prompt, cx) == "explain this"
        })
        .await?;
        let handle = d.read(|s, _| s.pdf_window.as_ref().unwrap().handle)?;
        let mut window = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut viewer = Driver::new(owner.clone(), &mut window);
        d.menu("Tools", "Project Info").await?;
        viewer.frame().await?;
        viewer.shot("pdf-question")?;
        viewer.key("escape").await?;
        ensure!(
            viewer.read(|s, _| s.preview.selected.is_none())?,
            "Dismiss viewer selection"
        );
        viewer.key("cmd-x").await?;
        ensure!(viewer.read(|s, _| s.preview.capture)?, "Capture in viewer");
        viewer.drag(start, (end.0 + 30., end.1 + 28.)).await?;
        d.until("Capture in the project chat", |s, cx| {
            s.chat.pins.len() == 1 && s.chat.draft(cx).is_empty()
        })
        .await?;
        d.change(|s, w, cx| s.remove_pin(0, w, cx))?;
        let arrow = viewer.read(|s, _| s.preview.compile_buttons.get()[1].center())?;
        viewer.click(arrow.x.into(), arrow.y.into()).await?;
        ensure!(
            d.read(|s, _| s.pdf_window_menu())?,
            "Compile options in viewer"
        );
        viewer.shot("pdf-options")?;
        // Settings opened from the detached viewer must still target the
        // project. Exercise the compiler and package rows below draft mode.
        for offset in [56., 88.] {
            let at = viewer.read(|s, _| s.menu.as_ref().unwrap().1)?;
            viewer
                .click(f32::from(at.x) + 80., f32::from(at.y) + offset)
                .await?;
            d.until("Compiler settings from the PDF window", |s, cx| {
                s.menu.is_none() && s.pdf_window.is_some() && settings::current(cx).is_some()
            })
            .await?;
            let (handle, view) = d.read(|_, cx| settings::current(cx))?.unwrap();
            let mut settings_cx = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
            let mut prefs = Driver::new(view, &mut settings_cx);
            prefs
                .until("Project compiler controls", |s, _| {
                    s.has_control("Compiler") && s.has_control("Strict offline mode")
                })
                .await?;
            prefs.dispatch_key("cmd-w")?;
            d.until("Return to the detached PDF", |s, cx| {
                settings::current(cx).is_none() && s.pdf_window.is_some()
            })
            .await?;
            viewer.click(arrow.x.into(), arrow.y.into()).await?;
        }
        viewer.key("enter").await?;
        d.until("Draft mode from viewer", |s, _| {
            s.build.draft && s.preview.draft && s.build.job.is_none()
        })
        .await?;
        viewer.frame().await?;
        viewer.shot("pdf-draft")?;
        viewer.click(arrow.x.into(), arrow.y.into()).await?;
        viewer.key("enter").await?;
        d.until("Return to final PDF", |s, _| {
            !s.build.draft && !s.preview.draft && s.build.job.is_none() && s.panel == Panel::Info
        })
        .await?;
        let good = d.read(|s, _| s.preview.data.clone())?;
        d.change(|s, w, cx| {
            let editor = s.active_editor().unwrap();
            editor.update(cx, |e, cx| e.focus(w, cx));
        })?;
        d.type_text("saved ").await?;
        d.until("live word count from the unsaved editor", |s, _| {
            s.active_tab()
                .is_some_and(|t| t.dirty && t.syntax.text.contains("saved"))
                && s.counts_report_body() == Some(94)
        })
        .await?;
        d.change(|s, w, cx| {
            let len = s.active_tab().unwrap().syntax.text.len();
            s.replace(
                0..len,
                format!("\\invalidPreviewCommand\n{RESULTS}"),
                None,
                w,
                cx,
            )
        })?;
        viewer.key("cmd-enter").await?;
        d.until("Failed build keeps the previous PDF", |s, _| {
            s.build.job.is_none() && s.build.error.is_some() && Arc::ptr_eq(&s.preview.data, &good)
        })
        .await?;
        viewer.frame().await?;
        viewer.shot("pdf-error")?;
        viewer
            .click(
                f32::from(original_size.width) / 2.,
                f32::from(original_size.height) - 28.,
            )
            .await?;
        d.until(
            "failed build banner opens the log in the project",
            |s, _| s.panel == Panel::Log && s.pdf_window.is_some(),
        )
        .await?;
        d.change(|s, w, cx| {
            let len = s.active_tab().unwrap().syntax.text.len();
            s.replace(0..len, RESULTS.to_string(), Some(0..0), w, cx);
        })?;
        let seq = d.read(|s, _| s.build.seq)?;
        ensure!(
            d.read(|s, _| s
                .active_tab()
                .is_some_and(|t| t.rel == "results.tex" && t.syntax.text == RESULTS))?,
            "Restore Results"
        );
        ensure!(
            d.change(|_, w, _| w.window_handle())? == d.cx.window_handle(),
            "Editor subscriptions belong to the project window"
        );
        ensure!(
            viewer
                .cx
                .update(|w, cx| w.is_action_available(&crate::menus::Compile, cx))?,
            "Recompile stays enabled after a failed build"
        );
        viewer.key("cmd-enter").await?;
        d.until("single shared build", |s, _| {
            s.build.seq == seq + 1 && s.build.job.is_none() && s.build.error.is_none()
        })
        .await?;
        viewer
            .until("raster after recompile", |s, _| s.preview.has_raster())
            .await?;
        viewer.dispatch_key("cmd-w")?;
        d.until("close the viewer to dock it", |s, cx| {
            s.pdf_window.is_none() && s.panel == Panel::Pdf && cx.windows().len() == 1
        })
        .await?;
        ensure!(
            d.read(|s, _| s.preview.page == 1
                && s.preview.zoom == Zoom::Percent(1.)
                && s.editor_width == original_width)?,
            "Restore the preview on close"
        );
        d.click(1320., bar + 40.).await?;
        d.until("reopen from the toolbar", |s, _| s.pdf_window.is_some())
            .await?;
        let second = d.read(|s, _| s.pdf_window.as_ref().unwrap().handle)?;
        let mut reopened = second.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut viewer = Driver::new(owner.clone(), &mut reopened);
        viewer.frame().await?;
        let after = viewer.cx.update(|w, _| w.viewport_size())?;
        ensure!(
            original_size == after,
            "No title bar height drift {original_size:?} -> {after:?}"
        );
        let small = size(px(420.), px(576.));
        viewer.cx.update(|w, _| w.resize(small))?;
        viewer.frame().await?;
        viewer.shot("pdf-window-narrow")?;
        d.change(|s, _, cx| {
            s.preview.go(1);
            s.set_zoom(false, Zoom::Width, cx);
        })?;
        viewer.frame().await?;
        let scale = viewer.read(|s, _| s.preview.scale)?;
        ensure!(
            scale < 1. && viewer.read(|s, _| s.preview.page == 1)?,
            "Fit page two to the narrow window"
        );
        viewer.shot("pdf-fit")?;
        d.menu("View", "Dock PDF").await?;
        d.until("dock from the project menu", |s, cx| {
            s.pdf_window.is_none() && cx.windows().len() == 1
        })
        .await?;
        d.key("cmd-shift-p").await?;
        d.type_text("detach pdf").await?;
        d.key("enter").await?;
        d.until("detach from the command palette", |s, _| {
            s.pdf_window.is_some()
        })
        .await?;
        let handle = d.read(|s, _| s.pdf_window.as_ref().unwrap().handle)?;
        let restored_size = handle.update(&mut *d.cx, |_, w, _| w.viewport_size())?;
        ensure!(
            restored_size == small,
            "Restore resized viewer {small:?} -> {restored_size:?}"
        );
        ensure!(
            d.read(|s, _| s.preview.zoom == Zoom::Width
                && s.preview.page == 1
                && (s.preview.scale - scale).abs() < 0.001)?,
            "Preserve the current page and fit mode after docking"
        );
        d.change(|s, w, cx| s.open_tab("main.pdf".into(), w, cx))?;
        d.frame().await?;
        ensure!(
            d.read(|s, _| s.pdf_ref(true).is_some() && s.pdf_window.is_some())?,
            "PDF files opened as tabs stay in the editor"
        );
        d.key("cmd-shift-p").await?;
        d.type_text("dock pdf").await?;
        d.key("enter").await?;
        d.until("dock from palette with inline PDF", |s, cx| {
            s.pdf_window.is_none() && s.pdf_ref(true).is_some() && cx.windows().len() == 1
        })
        .await?;
        eprintln!(
            "✓ Separate window, editor layout, zoom, SyncTeX, recompile, last good PDF and docking"
        );
        let other = sandbox()?.join("projects/second");
        fs::create_dir(&other)?;
        fs::write(other.join("sources.bib"), "")?;
        d.change(|s, _, cx| {
            crate::open(
                s.store.clone(),
                crate::Start::Project(other.clone(), None),
                cx,
            )
        })?;
        d.until("second project", |_, cx| {
            cx.global::<crate::OpenProjects>()
                .ready
                .contains_key(&other)
        })
        .await?;
        let (handle, project) =
            d.read(|_, cx| cx.global::<crate::OpenProjects>().ready[&other].clone())?;
        let mut project_window = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut project = Driver::new(project, &mut project_window);
        project.frame().await?;
        project.menu("View", "Open PDF in Separate Window").await?;
        project
            .until("separate empty preview", |s, cx| {
                s.pdf_window.is_some()
                    && s.preview.page_count().is_none()
                    && cx.windows().len() == 3
            })
            .await?;
        project.dispatch_key("cmd-w")?;
        d.until("closing a project closes just its viewer", |s, cx| {
            !s.quitting && cx.windows().len() == 1
        })
        .await?;
        eprintln!("✓ Closing another project closes its viewer and leaves this project open");
        Ok(())
    }
}
