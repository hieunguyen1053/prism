use super::view::{HEADER, ROW};
use super::*;
use crate::exercise::{Driver, sandbox};
use gpui_component::scroll::ScrollbarHandle;

impl Workspace {
    pub(in crate::workspace) async fn exercise_outline(d: &mut Driver<'_, Self>) -> Result<()> {
        let root = sandbox()?.join("projects/sample");
        d.until("sample paper", |s, _| {
            s.build.job.is_none() && s.document_outline.rows.len() == 5
        })
        .await?;
        let child = r"Text
\subsection{Study design}
\begin{figure}
\caption{System architecture}
\end{figure}
\begin{table}\caption{Model parameters}\end{table}
\smallskip\begin{equation}\label{eq:loss}L = x^2\end{equation}
\subsection{Đánh giá hiệu quả của phương pháp đề xuất}
";
        fs::write(root.join("child.tex"), child)?;
        let include = "\\input{child}\n";
        let (at, realtime, theme, ratio) = d.change(|s, w, cx| {
            let at = s
                .active_tab()
                .unwrap()
                .syntax
                .text
                .find("\\section{Results}")
                .unwrap();
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            s.load_files(cx);
            s.replace(at..at, include.into(), Some(0..0), w, cx);
            (at, realtime, s.settings.theme.clone(), s.settings.sidebar)
        })?;
        d.until("included chapter", |s, _| {
            s.document_outline.rows.len() == 10
        })
        .await?;
        let scroll = d.read(|s, _| s.document_outline.scroll.clone())?;
        let top = f32::from(scroll.viewport_bounds().top());
        let y = |i: usize| top + (i as f32 + 0.5) * ROW;
        d.click(106., y(3)).await?;
        ensure!(
            d.read(|s, cx| s.active_tab().unwrap().rel == "child.tex"
                && s.active_editor().unwrap().read(cx).cursor_position().line == 1
                && s.document_outline.selected == Some(3))?,
            "Clicking a heading must open the included file at its source line"
        );
        d.key("down").await?;
        ensure!(
            d.read(|s, _| s.document_outline.selected == Some(4))?,
            "Cursor inside figure"
        );
        d.click(46., y(3)).await?;
        ensure!(
            d.read(|s, cx| s.document_outline.selected == Some(3)
                && s.document_outline.rows.len() == 7
                && s.active_editor().unwrap().read(cx).cursor_position().line == 2)?,
            "Closing a branch should select its parent without moving the caret"
        );
        let start = child.find("Study").unwrap();
        d.change(|s, w, cx| s.replace(start..start + 5, "Experimental".into(), None, w, cx))?;
        d.until("renamed folded heading", |s, _| {
            let doc = &s.document_outline;
            doc.targets[3].title == "Experimental design" && doc.rows.len() == 7
        })
        .await?;
        d.click(46., y(3)).await?;
        d.click(100., y(6)).await?;
        ensure!(
            d.read(|s, cx| s.document_outline.selected == Some(6)
                && s.active_editor().unwrap().read(cx).cursor()
                    == s.active_tab()
                        .unwrap()
                        .syntax
                        .text
                        .find("\\begin{equation}")
                        .unwrap())?,
            "Jump to the exact command after other text on the line"
        );
        d.click(106., y(3)).await?;
        d.motion(330., 70., None).await?;
        d.shot("project-outline")?;

        let filter = d.read(|s, _| s.document_outline.filter_button.get())?;
        let x = f32::from(filter.center().x);
        let header = f32::from(filter.center().y);
        d.click(x, header).await?;
        ensure!(
            d.read(|s, _| matches!(s.menu, Some((Popup::OutlineFilter, _))))?,
            "Open filter"
        );
        let figures = f32::from(filter.bottom()) + 4. + 6. + 48.;
        d.click(x - 60., figures).await?;
        ensure!(
            d.read(|s, _| s.document_outline.rows == [0, 1, 2, 3, 5, 6, 7, 8, 9])?,
            "Hide only figures"
        );
        d.shot("outline-filter")?;
        d.click(x - 60., figures).await?;
        d.click(x, header).await?;
        ensure!(
            d.read(|s, _| s.menu.is_none())?,
            "Close filter with its trigger"
        );
        d.click(x, header).await?;
        d.key("escape").await?;
        d.click(x + 30., header).await?;
        ensure!(
            d.read(
                |s, _| s.document_outline.rows.len() == 5 && s.document_outline.selected == Some(2)
            )?,
            "Collapse All"
        );
        d.click(x + 30., header).await?;
        ensure!(
            d.read(|s, _| s.document_outline.rows.len() == 10
                && s.document_outline.selected == Some(3))?,
            "Expand All"
        );

        d.click(80., header).await?;
        ensure!(!d.read(|s, _| s.outline)?, "Close outline");
        d.menu("View", "Toggle Outline").await?;
        ensure!(d.read(|s, _| s.outline)?, "Reopen outline");
        d.drag((110., top - HEADER), (110., top - HEADER - 80.))
            .await?;
        ensure!(d.read(|s, _| s.outline_height > 350.)?, "Resize outline");
        d.motion(330., 70., None).await?;
        for mode in ["Light", "Dark"] {
            for width in [200., 280., 432.] {
                d.change(|s, w, cx| {
                    s.settings.sidebar = width / f32::from(w.viewport_size().width);
                    s.settings.theme = mode.into();
                    s.p(w).apply(w, cx);
                    s.restyle(w, cx);
                })?;
                d.frame().await?;
                ensure!(
                    d.read(|s, _| s.sidebar_width == width)?,
                    "Check sidebar width"
                );
                d.shot(&format!("outline-{}-{width}", mode.to_lowercase()))?;
            }
        }
        d.change(|s, w, cx| {
            s.settings.sidebar = ratio;
            s.settings.theme = theme;
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
        })?;
        d.frame().await?;
        let split = f32::from(scroll.viewport_bounds().top()) - HEADER;
        d.down(110., split, MouseButton::Left, 2).await?;
        d.up(110., split, MouseButton::Left, 2)?;
        d.frame().await?;
        ensure!(
            d.read(|s, _| s.outline_height == 0.)?,
            "Reset outline height"
        );
        d.change(|s, w, cx| {
            let line = s.document_outline.targets.last().unwrap().line;
            s.jump("main.tex", line, w, cx);
        })?;
        d.frame().await?;
        ensure!(
            d.read(|s, _| s.document_outline.selected == Some(9))? && scroll.offset().y < px(0.),
            "Follow cursor below the viewport"
        );

        d.change(|s, w, cx| {
            let i = s.tabs.iter().position(|t| t.rel == "child.tex").unwrap();
            s.close_tab(i, w, cx);
        })?;
        if sandbox()?.join("outline-activity").is_file() {
            // In the standalone run, exercise real list layout and scrolling at the cap.
            let mut chapter = "\\subsection{Setup}\n\\subsubsection{Materials}\n".to_string();
            for i in 1..=9_993 {
                chapter.push_str(&format!("\\subsection{{Experiment {i}}}\n"));
            }
            fs::write(root.join("child.tex"), chapter)?;
            d.change(|s, _, cx| s.load_files(cx))?;
            d.until("last of 10,000 outline items", |s, _| {
                s.document_outline.selected == Some(9_999)
                    && s.document_outline.scroll.is_scrolled_to_end() == Some(true)
            })
            .await?;
            d.shot("outline-long")?;
            scroll.scroll_to_item(0, ScrollStrategy::Top);
            d.frame().await?;
            d.click(46., y(3)).await?;
            ensure!(
                d.read(|s, _| s.document_outline.selected == Some(9_998))?
                    && scroll.offset().y == px(0.),
                "Folding while browsing should not scroll back to the editor location"
            );
            scroll.scroll_to_bottom();
            d.frame().await?;
            d.change(|s, w, cx| {
                let line = s.document_outline.targets[0].line;
                s.jump("main.tex", line, w, cx);
            })?;
            d.frame().await?;
            ensure!(scroll.offset().y == px(0.), "Follow cursor back to the top");
        }
        d.change(|s, w, cx| {
            s.settings.realtime = realtime;
            s.replace(at..at + include.len(), String::new(), Some(0..0), w, cx);
        })?;
        fs::remove_file(root.join("child.tex"))?;
        d.change(|s, _, cx| s.load_files(cx))?;
        d.until("outline restored", |s, _| {
            s.document_outline.rows.len() == 5
        })
        .await?;
        eprintln!("✓ Outline navigation, folding, filters, live edits, sizing and themes");
        Ok(())
    }
}
