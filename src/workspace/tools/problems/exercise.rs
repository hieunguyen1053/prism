use super::*;
use gpui_component::scroll::ScrollbarHandle;

impl Workspace {
    pub(in crate::workspace) async fn exercise_problems(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        d.until("initial compile", |s, _| {
            s.build.job.is_none() && s.active_tab().is_some()
        })
        .await?;
        Self::exercise_guide(d).await?;
        let path = crate::exercise::sandbox()?.join("projects/sample/chapter-problem.tex");
        let bad = "First line.\n\\prismUnknownCommand\n";
        let source = r"\documentclass{article}
\begin{document}
\input{chapter-problem}
\label{duplicate}\label{duplicate}
\ref{unresolved}
\end{document}";
        fs::write(&path, bad)?;
        let (old, realtime) = d.change(|s, w, cx| {
            let old = s.active_tab().unwrap().syntax.text.clone();
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            s.load_files(cx);
            s.replace(0..old.len(), source.into(), Some(0..0), w, cx);
            s.show_panel(Panel::Log, cx);
            s.choose_filter(Filter::Errors, cx);
            s.compile(false, w, cx);
            (old, realtime)
        })?;
        d.until("failed build plus editor issues", |s, _| {
            s.build.job.is_none() && s.build.error.is_some() && s.tools.live.pending.is_none()
        })
        .await?;
        let items = d.read(|s, _| {
            s.listed_problems()
                .iter()
                .map(Item::details)
                .collect::<Vec<_>>()
        })?;
        ensure!(
            items
                .iter()
                .any(|item| item.contains("chapter-problem.tex:2")),
            "Closed chapter should be linked {items:?}"
        );
        let scroll = d.read(|s, _| s.tools.problems.scroll.clone())?;
        let first = scroll.bounds_for_item(0).context("First diagnostic")?;
        let x = f32::from(first.left());
        let y = f32::from(first.center().y);
        d.click(x + 23., y).await?;
        ensure!(
            d.read(|s, _| s.tools.problems.expanded.len() == 1
                && s.tools.problems.selected.is_none()
                && s.active_tab().unwrap().rel == "main.tex")?,
            "Disclosure must not jump to the closed file"
        );
        d.click(x + 74., 365.).await?;
        ensure!(
            d.read(|s, _| s.dialog == Some(Dialog::ErrorReference)
                && s.tools.problems.expanded.len() == 1
                && s.active_tab().unwrap().rel == "main.tex")?,
            "Learn more opens the bundled guide without navigating away"
        );
        d.shot("problem-guide")?;
        d.key("escape").await?;
        d.click(x + 23., y).await?;
        ensure!(
            d.read(|s, _| s.tools.problems.expanded.is_empty())?,
            "Collapse details"
        );
        d.key("f8").await?;
        ensure!(
            d.read(|s, cx| s.active_tab().unwrap().rel == "chapter-problem.tex"
                && s.active_editor().unwrap().read(cx).cursor_position().line == 1
                && s.tools.problems.expanded.is_empty())?,
            "F8 should navigate without expanding"
        );
        d.motion(330., 70., None).await?;
        d.shot("problems")?;
        d.click(x + 23., y).await?;
        d.key("f8").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().rel == "main.tex"
                && s.tools.problems.expanded.len() == 1)?,
            "F8 to live issue should preserve open details"
        );
        d.key("shift-f8").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().rel == "chapter-problem.tex")?,
            "Shift+F8 to closed chapter"
        );
        let second = scroll.bounds_for_item(1).context("Second diagnostic")?;
        d.click(x + 23., f32::from(second.top()) + 35.).await?;
        ensure!(
            d.read(|s, _| s.tools.problems.expanded.len() == 2
                && s.active_tab().unwrap().rel == "chapter-problem.tex")?,
            "Independent disclosures"
        );
        d.click(x + 100., f32::from(second.top()) + 25.).await?;
        ensure!(
            d.read(|s, _| s.tools.problems.expanded.len() == 2
                && s.active_tab().unwrap().rel == "main.tex")?,
            "Click message to navigate"
        );
        d.click(f32::from(first.right()) - 24., y).await?;
        ensure!(
            d.read(|s, cx| s.active_tab().unwrap().rel == "chapter-problem.tex"
                && s.active_editor().unwrap().read(cx).selected_range()
                    == latex::line_range(bad, 2))?,
            "Crosshair should select the source line"
        );
        d.click(x + 23., f32::from(second.top()) + 35.).await?;
        let raw = scroll.bounds_for_item(items.len()).context("Raw logs")?;
        d.click(x + 60., f32::from(raw.center().y)).await?;
        ensure!(
            d.read(|s, _| s.tools.problems.raw_open && s.dialog.is_none())?,
            "Inline raw logs"
        );
        let raw_scroll = d.read(|s, _| s.tools.problems.raw_scroll.clone())?;
        ensure!(
            raw_scroll.content_size().width > raw_scroll.viewport_bounds().size.width,
            "Long lines beyond the first log line must be reachable"
        );
        d.shot("problems-raw")?;
        d.click(x + 60., f32::from(raw.center().y + scroll.offset().y))
            .await?;
        ensure!(
            d.read(|s, _| !s.tools.problems.raw_open)?,
            "Collapse raw logs"
        );
        let menu = d.read(|s, _| s.problem_menu_bounds().center())?;
        d.click(menu.x.into(), menu.y.into()).await?;
        ensure!(
            d.read(|s, _| matches!(s.menu, Some((Popup::ProblemActions, _))))?,
            "Problem actions"
        );
        d.shot("problems-actions")?;
        d.click(menu.x.into(), menu.y.into()).await?;
        ensure!(d.read(|s, _| s.menu.is_none())?, "Dismiss problem actions");
        d.click(x + 28., menu.y.into()).await?;
        ensure!(
            d.read(|s, _| s.tools.problems.filter == Filter::All
                && s.tools.problems.expanded.len() == 1)?,
            "Filter preserves details"
        );
        d.motion(330., 70., None).await?;
        let (ratio, theme) = d.read(|s, _| (s.settings.editor, s.settings.theme.clone()))?;
        // Tectonic may stop before reporting box warnings on a failed build.
        // Include a long one to test the merged Info tab and its narrow layout.
        d.change(|s, _, _| {
            s.build
                .report
                .as_mut()
                .unwrap()
                .issues
                .push(compiler::Diagnostic {
                    severity: "box",
                    file: Some("main.tex".into()),
                    line: Some(5),
                    message: r"Overfull \hbox (50.3956pt too wide) in paragraph at lines 5--6"
                        .into(),
                    context: String::new(),
                });
        })?;
        for (mode, width) in [
            ("Light", 440.),
            ("Dark", 440.),
            ("Dark", 320.),
            ("Light", MIN_PANE),
        ] {
            d.change(|s, w, cx| {
                let space = pane_space(w.viewport_size().width.into(), s.sidebar_width);
                s.settings.editor = (space - width) / space;
                s.settings.theme = mode.into();
                s.p(w).apply(w, cx);
                s.restyle(w, cx);
            })?;
            d.frame().await?;
            ensure!(
                scroll.bounds().size.width == px(width),
                "Problems width {width}"
            );
            d.shot(&format!("problems-{}-{width}", mode.to_lowercase()))?;
        }
        let narrow = scroll.bounds();
        d.click(
            f32::from(narrow.right()) - 90.,
            f32::from(narrow.top()) - 21.,
        )
        .await?;
        ensure!(
            d.read(|s, _| s.tools.problems.filter == Filter::Info
                && s.listed_problems()
                    .iter()
                    .any(|item| item.key.severity == "box"))?,
            "Second row of filter pills includes Info and box warnings"
        );
        d.click(
            f32::from(narrow.left()) + 17.,
            f32::from(narrow.top()) + 40.,
        )
        .await?;
        ensure!(
            d.read(|s, _| s
                .tools
                .problems
                .expanded
                .iter()
                .any(|key| key.severity == "box")
                && s.active_tab().unwrap().rel == "chapter-problem.tex")?,
            "Open the full warning without navigating"
        );
        d.shot("problems-box")?;
        d.change(|s, w, cx| {
            s.settings.editor = ratio;
            s.settings.theme = theme;
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
            s.choose_filter(Filter::Errors, cx);
            s.replace(0..bad.len(), "Fixed chapter.".into(), Some(0..0), w, cx);
            s.compile(false, w, cx);
        })?;
        d.until("successful rebuild with live errors", |s, _| {
            s.build.job.is_none() && s.tools.live.pending.is_none() && s.build.error.is_none()
        })
        .await?;
        ensure!(
            d.read(|s, _| {
                let items = s.listed_problems();
                s.tools.problems.expanded.is_empty()
                    && items.len() == 2
                    && items.iter().all(|item| {
                        item.source == "Editor" && item.key.message.contains("Duplicate label")
                    })
            })?,
            "Replace stale build errors and retain editor findings"
        );
        d.change(|s, w, cx| {
            s.choose_filter(Filter::All, cx);
            s.close_tab(s.active.unwrap(), w, cx);
            s.open_tab("main.tex".into(), w, cx);
            s.replace(0..source.len(), old, Some(0..0), w, cx);
            s.show_panel(Panel::Pdf, cx);
        })?;
        fs::remove_file(path)?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.settings.realtime = realtime;
            s.compile(false, w, cx);
        })?;
        d.until("restore preview", |s, _| {
            s.build.job.is_none() && s.build.error.is_none()
        })
        .await?;
        eprintln!("✓ filtered Problems, F8 across files, successful rebuild with editor findings");
        Ok(())
    }
}
