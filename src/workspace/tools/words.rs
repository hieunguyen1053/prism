use super::*;
use crate::latex::words::{self, Report};
use gpui_component::Disableable;

#[derive(Default)]
pub(super) struct Counts {
    report: Option<Report>,
    pending: Option<Task<()>>,
    active_tex: String,
    sections: bool,
    page: usize,
}

const PAGE: usize = 32;

impl Workspace {
    pub(in crate::workspace) fn update_metrics(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab().filter(|t| t.kind == Kind::Tex) {
            self.tools.counts.active_tex = tab.rel.clone();
        }
        self.tools.counts.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let Ok(Some(project)) = this.read_with(cx, |s, _| {
                if s.panel != Panel::Info {
                    return None;
                }
                let mut p = s.reference_project();
                if !s.tools.counts.active_tex.is_empty() {
                    p.active = s.tools.counts.active_tex.clone()
                }
                Some(p)
            }) else {
                return;
            };
            let report = cx
                .background_spawn(async move { words::estimate(&project) })
                .await;
            let _ = this.update(cx, |s, cx| {
                let state = &mut s.tools.counts;
                if state.report.as_ref().is_none_or(|r| r.main != report.main) {
                    state.page = 0;
                }
                let len = if state.sections {
                    report.sections.len()
                } else {
                    report.files.len()
                };
                state.page = state.page.min(len.saturating_sub(1) / PAGE);
                state.report = Some(report);
                state.pending = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn word_card(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.tools.counts;
        let mut card = col()
            .w_full()
            .flex_shrink_0()
            .gap(px(9.))
            .rounded(px(12.))
            .bg(p.code)
            .p(px(14.))
            .border_1()
            .border_color(p.border)
            .child(
                row()
                    .gap(px(7.))
                    .child(icon("file-text", 16.))
                    .child(title("Word count"))
                    .child(spacer())
                    .child(
                        label(
                            if state.pending.is_some() {
                                "Counting…"
                            } else {
                                "Estimate"
                            },
                            12.,
                            18.,
                        )
                        .text_color(p.secondary),
                    ),
            );
        let Some(r) = &state.report else { return card };
        if r.main.is_empty() {
            return card.child(label(
                "Open a TeX document to estimate its length.",
                13.,
                18.,
            ));
        }
        let c = &r.counts;
        card = card
            .child(
                label(r.main.clone(), 12., 17.)
                    .truncate()
                    .text_color(p.secondary),
            )
            .child(
                row()
                    .items_start()
                    .gap(px(10.))
                    .child(
                        col()
                            .flex_1()
                            .child(
                                label(c.body.to_string(), 26., 32.).font_weight(FontWeight::MEDIUM),
                            )
                            .child(label("Body words", 12., 18.).text_color(p.secondary)),
                    )
                    .child(
                        col()
                            .flex_1()
                            .child(
                                label(c.abstract_words.to_string(), 26., 32.)
                                    .font_weight(FontWeight::MEDIUM),
                            )
                            .child(label("Abstract", 12., 18.).text_color(p.secondary)),
                    ),
            );
        for (name, n) in [
            ("Headings and title", c.headings),
            ("Captions", c.captions),
            ("Manual references", c.references),
        ] {
            card = card.child(
                row()
                    .child(label(name, 13., 18.).text_color(p.secondary))
                    .child(spacer())
                    .child(label(n.to_string(), 13., 18.)),
            );
        }
        if !r.notes.is_empty() {
            let mut notes = col()
                .id("word-notes")
                .gap(px(4.))
                .max_h(px(84.))
                .overflow_y_scroll();
            for note in &r.notes {
                notes = notes.child(
                    label(note.clone(), 12., 17.)
                        .flex_shrink_0()
                        .text_color(p.secondary),
                );
            }
            card = card
                .child(
                    row()
                        .gap(px(6.))
                        .child(icon("circle-alert", 14.))
                        .child(title("Incomplete estimate")),
                )
                .child(notes);
        }
        let len = if state.sections {
            r.sections.len()
        } else {
            r.files.len()
        };
        let mut header = row().gap(px(4.));
        for (sections, id, name) in [
            (false, "word-files", "Files"),
            (true, "word-sections", "Sections"),
        ] {
            header = header.child(
                button(id)
                    .px(px(9.))
                    .h(px(28.))
                    .text_size(px(12.))
                    .when(state.sections == sections, |b| b.bg(p.active))
                    .child(name)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.tools.counts.sections = sections;
                        s.tools.counts.page = 0;
                        cx.notify()
                    })),
            );
        }
        header = header.child(spacer());
        if len > PAGE {
            header = header
                .child(
                    icon_btn("word-prev", "chevron-left", p)
                        .disabled(state.page == 0)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.tools.counts.page = s.tools.counts.page.saturating_sub(1);
                            cx.notify()
                        })),
                )
                .child(label(
                    format!("{}/{}", state.page + 1, len.div_ceil(PAGE)),
                    12.,
                    16.,
                ))
                .child(
                    icon_btn("word-next", "chevron-right", p)
                        .disabled((state.page + 1) * PAGE >= len)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.tools.counts.page += 1;
                            cx.notify()
                        })),
                );
        }
        card = card.child(header);
        let mut rows = col()
            .id("word-breakdown")
            .max_h(px(232.))
            .gap(px(2.))
            .overflow_y_scroll();
        let first = state.page * PAGE;
        let min = r
            .sections
            .iter()
            .map(|section| section.level)
            .min()
            .unwrap_or(0);
        for i in first..len.min(first + PAGE) {
            let (path, line, name, body, indent, detail) = if state.sections {
                let section = &r.sections[i];
                (
                    &section.path,
                    section.line,
                    &section.title,
                    section.body,
                    section.level - min,
                    format!(
                        "{}:{} · body including subsections",
                        section.path, section.line
                    ),
                )
            } else {
                let (path, counts) = r.files.iter().nth(i).unwrap();
                (
                    path,
                    1,
                    path,
                    counts.body,
                    0,
                    format!(
                        "{path}\n{} abstract · {} headings · {} captions · {} references",
                        counts.abstract_words, counts.headings, counts.captions, counts.references
                    ),
                )
            };
            let target = path.clone();
            rows = rows.child(
                row()
                    .id(("word-target", i))
                    .gap(px(8.))
                    .pl(px(6. + indent as f32 * 10.))
                    .pr(px(6.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .when(!state.sections && state.active_tex == *path, |r| {
                        r.bg(p.active)
                    })
                    .hover(|v| v.bg(p.hover))
                    .child(label(name.clone(), 13., 18.).flex_1().truncate())
                    .child(label(body.to_string(), 13., 18.).font_weight(FontWeight::MEDIUM))
                    .tooltip(tip(detail))
                    .on_click(cx.listener(move |s, _, w, cx| s.jump(&target, line, w, cx))),
            );
        }
        if len == 0 {
            rows =
                rows.child(label("No section headings found.", 12., 17.).text_color(p.secondary));
        }
        card.child(rows)
            .child(label(format!("Headings {} · Figures {} · Citations {}\nFormulas · {} inline · {} displayed",r.sections.len(),r.figures,r.citations,r.inline,r.displayed),12.,17.).text_color(p.secondary))
            .child(label("Rows show body words. Sections include their subsections. Each inclusion counts in reading order. Unicode words in formatted prose count. Math, code, comments, citation keys and .bib records are excluded. Macros are not expanded.",12.,17.).text_color(p.muted))
    }

    #[cfg(feature = "visual-tests")]
    pub(in crate::workspace) async fn exercise_words(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let path = crate::exercise::sandbox()?.join("projects/sample/word-chapter.tex");
        let chapter = "\\section{Chương mới}\nĐây là chương.";
        fs::write(&path, chapter)?;
        let main = r"\documentclass{article}
\begin{document}
\begin{abstract}Tóm tắt.\end{abstract}
One \input{word-chapter}
\end{document}";
        let (old, realtime) = d.change(|s, w, cx| {
            let old = s.active_tab().unwrap().syntax.text.clone();
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            s.load_files(cx);
            s.replace(0..old.len(), main.into(), Some(0..0), w, cx);
            s.show_panel(Panel::Info, cx);
            (old, realtime)
        })?;
        d.until("read closed chapter", |s, _| {
            s.tools
                .counts
                .report
                .as_ref()
                .is_some_and(|r| r.counts.body == 4 && r.counts.abstract_words == 2)
        })
        .await?;
        d.change(|s, w, cx| {
            s.open_tab("word-chapter.tex".into(), w, cx);
            s.replace(
                chapter.len()..chapter.len(),
                " Thêm hai.".into(),
                None,
                w,
                cx,
            );
            s.tools.counts.sections = true;
        })?;
        d.until("update live chapter", |s, _| {
            s.tools.counts.report.as_ref().is_some_and(|r| {
                r.counts.body == 6 && r.sections.first().is_some_and(|h| h.body == 5)
            })
        })
        .await?;
        ensure!(
            fs::read_to_string(&path)? == chapter,
            "Word count should run before autosave"
        );
        d.frame().await?;
        d.shot("word-count")?;
        d.change(|s, w, cx| {
            s.tools.counts.sections = false;
            s.close_tab(s.active.unwrap(), w, cx);
            s.open_tab("main.tex".into(), w, cx);
            s.replace(0..main.len(), old, Some(0..0), w, cx);
            s.settings.realtime = realtime;
        })?;
        fs::remove_file(path)?;
        d.change(|s, _, cx| s.load_files(cx))?;
        d.frame().await?;
        eprintln!("✓ word counts from a closed chapter and live Vietnamese edits");
        Ok(())
    }
}
