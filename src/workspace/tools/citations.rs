use super::*;
use crate::references::health::{self, Finding, Issue, Report};
use gpui_component::Disableable as _;

#[derive(Default)]
pub(super) struct Status {
    report: Option<Report>,
    task: Option<Task<()>>,
    last_tex: String,
    #[cfg(feature = "visual-tests")]
    finding_points: [std::rc::Rc<std::cell::Cell<Point<Pixels>>>; 2],
    page: usize,
}

const PAGE: usize = 40;

impl Status {
    pub(super) fn close(&mut self) {
        self.task = None;
        self.report = None;
        self.page = 0;
    }
}

impl Workspace {
    pub(in crate::workspace) fn citation_tab_changed(&mut self, cx: &mut Context<Self>) {
        // A bibliography tab still belongs to the last TeX document the user visited.
        if let Some(path) = self
            .active_tab()
            .filter(|t| t.kind == Kind::Tex)
            .map(|t| t.rel.clone())
        {
            self.tools.citations.last_tex = path;
        }
        if self.panel == Panel::CitationHealth {
            self.refresh_citations(cx);
        }
    }

    pub(super) fn refresh_citations(&mut self, cx: &mut Context<Self>) {
        self.tools.citations.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(135))
                .await;
            let Ok((project, bibs)) = this.read_with(cx, |s, _| {
                let mut project = s.reference_project();
                if !s.active_tab().is_some_and(|t| t.kind == Kind::Tex)
                    && !s.tools.citations.last_tex.is_empty()
                {
                    project.active = s.tools.citations.last_tex.clone()
                }
                (project, s.bib_buffers())
            }) else {
                return;
            };
            let report = cx
                .background_spawn(async move { health::check(&project, bibs) })
                .await;
            let _ = this.update(cx, |s, cx| {
                let status = &mut s.tools.citations;
                status.task = None;
                status.page = if status
                    .report
                    .as_ref()
                    .is_some_and(|r| r.root == report.root)
                {
                    status
                        .page
                        .min(report.findings.len().saturating_sub(1) / PAGE)
                } else {
                    0
                };
                status.report = Some(report);
                cx.notify()
            });
        }));
    }

    fn open_finding(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self
            .tools
            .citations
            .report
            .as_ref()
            .and_then(|r| r.findings.get(i))
        else {
            return;
        };
        let (key, target) = (f.key.clone(), f.target.clone());
        self.visit_target(&key, &target, w, cx);
    }

    fn finding_row(
        &self,
        i: usize,
        f: &Finding,
        narrow: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let location = format!("{}:{}", f.target.path, f.target.line);
        let key = label(f.key.clone(), 13., 18.)
            .font_family(MONO)
            .truncate()
            .text_ellipsis_middle();
        let source = label(location.clone(), 12., 18.)
            .text_color(p.secondary)
            .truncate()
            .text_ellipsis_start();
        let details = if narrow {
            col().gap(px(2.)).child(key).child(source)
        } else {
            row()
                .gap(px(10.))
                .child(key.flex_1())
                .child(source.max_w(relative(0.5)))
        };
        let line = row();
        #[cfg(feature = "visual-tests")]
        let line = line.when_some(
            self.tools.citations.finding_points.get(i).cloned(),
            |line, at| {
                line.on_children_prepainted(move |bounds, _, _| {
                    if let Some(details) = bounds.first() {
                        at.set(details.center());
                    }
                })
            },
        );
        line.id(("citation-finding", i))
            .pl(px(43.))
            .pr(px(20.))
            .h(px(if narrow { 52. } else { 36. }))
            .gap(px(10.))
            .flex_shrink_0()
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .child(details.flex_1())
            .child(icon("arrow-up-right", 14.).text_color(p.muted))
            .tooltip(tip(format!("{} · {location}", f.key)))
            .on_click(cx.listener(move |s, _, w, cx| s.open_finding(i, w, cx)))
    }

    pub(super) fn health_panel(&self, narrow: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let status = &self.tools.citations;
        let mut panel = col().flex_1();
        let Some(report) = &status.report else {
            return panel.child(
                label(tr!("citations.checking"), 13., 20.)
                    .p(px(20.))
                    .text_color(p.secondary),
            );
        };
        let mut summary = col().flex_1().gap(px(3.));
        if !report.root.is_empty() {
            let bibs = report.bibs;
            let count = report.findings.len();
            let sources = if bibs == 1 {
                "bibliography"
            } else {
                "bibliographies"
            };
            let findings = if count == 1 { "finding" } else { "findings" };
            let linked = if narrow { "" } else { "linked " };
            summary = summary
                .child(title(report.root.clone()).truncate().text_ellipsis_start())
                .child(
                    label(
                        format!("{bibs} {linked}{sources} · {count} {findings}"),
                        12.,
                        18.,
                    )
                    .text_color(p.secondary),
                );
        } else {
            summary = summary.child(title(tr!("citations.unavailable_check")));
        }
        panel = panel.child(
            row()
                .flex_shrink_0()
                .pl(px(20.))
                .pr(px(12.))
                .py(px(16.))
                .gap(px(8.))
                .border_b_1()
                .border_color(p.border)
                .child(summary)
                .child(
                    icon_btn("recheck-citations", "refresh-cw", p)
                        .tooltip(tr!("citations.retry"))
                        .disabled(status.task.is_some())
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.refresh_citations(cx);
                            cx.notify()
                        })),
                ),
        );
        let mut list = col()
            .id(("citation-findings", status.page))
            .flex_1()
            .pb(px(16.))
            .overflow_y_scroll();
        if report.findings.is_empty() && report.notes.is_empty() {
            return panel.child(
                row()
                    .p(px(20.))
                    .gap(px(8.))
                    .items_start()
                    .child(icon("circle-check", 16.).text_color(rgb(if p.dark {
                        0x86efac
                    } else {
                        0x15803d
                    })))
                    .child(
                        label(tr!("citations.success"), 13., 19.)
                            .flex_1()
                            .text_color(p.secondary),
                    ),
            );
        }
        if !report.notes.is_empty() {
            let mut notes = col().px(px(20.)).pt(px(16.)).gap(px(6.)).flex_shrink_0();
            if !report.root.is_empty() {
                notes = notes.child(title(tr!("citations.incomplete")));
            }
            for note in &report.notes {
                notes = notes.child(label(note.clone(), 13., 18.).text_color(p.secondary));
            }
            list = list.child(notes);
        }
        let mut group = None;
        for (i, f) in report
            .findings
            .iter()
            .enumerate()
            .skip(status.page * PAGE)
            .take(PAGE)
        {
            if group != Some((f.issue, f.uncertain)) {
                group = Some((f.issue, f.uncertain));
                let (name, symbol, color) = match f.issue {
                    Issue::Missing => (
                        tr!("citations.missing"),
                        "circle-alert",
                        rgb(if p.dark { 0xfca5a5 } else { 0xb4232b }).into(),
                    ),
                    Issue::Duplicate => (
                        tr!("citations.duplicate"),
                        "copy",
                        rgb(if p.dark { 0xfbbf24 } else { 0xb45309 }).into(),
                    ),
                    Issue::Unused => (tr!("citations.unused"), "circle", p.muted),
                };
                list = list.child(
                    row()
                        .px(px(20.))
                        .pt(px(18.))
                        .pb(px(4.))
                        .gap(px(8.))
                        .flex_shrink_0()
                        .child(icon(symbol, 15.).text_color(if f.uncertain {
                            p.muted
                        } else {
                            color
                        }))
                        .child(title(name))
                        .when(f.uncertain, |s| {
                            s.child(
                                label(tr!("citations.verify"), 12., 18.).text_color(p.secondary),
                            )
                        }),
                );
            }
            list = list.child(self.finding_row(i, f, narrow, p, cx));
        }
        panel = panel.child(list);
        let pages = report.findings.len().div_ceil(PAGE);
        if pages > 1 {
            panel = panel.child(
                row()
                    .px(px(12.))
                    .h(px(44.))
                    .gap(px(8.))
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(p.border)
                    .child(spacer())
                    .child(
                        icon_btn("previous-findings", "chevron-left", p)
                            .tooltip(tr!("common.previous_page"))
                            .disabled(status.page == 0)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.tools.citations.page = s.tools.citations.page.saturating_sub(1);
                                cx.notify()
                            })),
                    )
                    .child(label(format!("{} / {pages}", status.page + 1), 12., 18.))
                    .child(
                        icon_btn("more-findings", "chevron-right", p)
                            .tooltip(tr!("common.next_page"))
                            .disabled(status.page + 1 == pages)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.tools.citations.page =
                                    (s.tools.citations.page + 1).min(pages - 1);
                                cx.notify()
                            })),
                    ),
            );
        }
        panel
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_health(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let bib = root.join("health.bib");
        fs::write(
            &bib,
            "@book{one,}\n@book{both,}\n@book{both,}\n@book{unused,}",
        )?;
        let source = r"\documentclass{article}
\bibliography{health}
\cite{one, missing, both}";
        let (original, realtime) = d.change(|s, w, cx| {
            let original = s.active_tab().unwrap().syntax.text.clone();
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            s.load_files(cx);
            s.replace(0..original.len(), source.into(), Some(0..0), w, cx);
            (original, realtime)
        })?;
        ensure!(
            d.read(|s, _| s.panel == Panel::Info
                && s.tools.citations.task.is_none()
                && s.tools.citations.report.is_none())?,
            "Project Info should only update document statistics"
        );
        d.click(1120., 41.).await?;
        ensure!(
            d.read(|s, _| s.panel == Panel::CitationHealth)?,
            "Open Citation Health"
        );
        d.until("Four citation findings", |s, _| {
            s.tools
                .citations
                .report
                .as_ref()
                .is_some_and(|r| r.findings.len() == 4)
        })
        .await?;
        d.shot("citation-health")?;
        let at = d.read(|s, _| s.tools.citations.finding_points[0].get())?;
        d.click(at.x.into(), at.y.into()).await?;
        ensure!(d.read(
            |s, cx| &source[s.active_editor().unwrap().read(cx).selected_range()] == "missing"
        )?);
        d.change(|s, w, cx| {
            let range = s.active_editor().unwrap().read(cx).selected_range();
            s.replace(range, "unused".into(), None, w, cx)
        })?;
        d.until("Refresh after unsaved fix", |s, _| {
            s.tools.citations.report.as_ref().is_some_and(|r| {
                r.findings.len() == 2 && r.findings.iter().all(|f| f.issue == Issue::Duplicate)
            })
        })
        .await?;
        let at = d.read(|s, _| s.tools.citations.finding_points[1].get())?;
        d.click(at.x.into(), at.y.into()).await?;
        ensure!(d.read(|s, cx| s.active_tab().unwrap().rel == "health.bib"
            && s.active_editor().unwrap().read(cx).cursor_position().line == 2)?);
        d.change(|s, w, cx| {
            s.replace(
                0..s.active_tab().unwrap().syntax.text.len(),
                "@book{one,}\n@book{both,}\n@book{unused,}".into(),
                None,
                w,
                cx,
            )
        })?;
        d.until("Refresh after editing the linked bibliography", |s, _| {
            s.tools.citations.report.as_ref().is_some_and(|r| {
                r.root == "main.tex" && r.bibs == 1 && r.findings.is_empty() && r.notes.is_empty()
            })
        })
        .await?;
        d.shot("citation-health-clean")?;
        let end = d.read(|s, _| s.active_tab().unwrap().syntax.text.len())?;
        let extra = (0..=PAGE)
            .map(|i| format!("\n@book{{extra{i:03},}}"))
            .collect();
        d.change(|s, w, cx| s.replace(end..end, extra, None, w, cx))?;
        d.until("Two pages of unused entries", |s, _| {
            s.tools
                .citations
                .report
                .as_ref()
                .is_some_and(|r| r.findings.len() == PAGE + 1)
        })
        .await?;
        d.click(1356., 862.).await?;
        ensure!(
            d.read(|s, _| s.tools.citations.page == 1)?,
            "Next page of findings"
        );
        d.click(1356., 100.).await?;
        d.until("Recheck the current page", |s, _| {
            s.tools.citations.task.is_none()
        })
        .await?;
        ensure!(
            d.read(|s, _| s.tools.citations.page == 1)?,
            "Keep the page on refresh"
        );
        d.change(|s, w, cx| {
            s.replace(
                end..s.active_tab().unwrap().syntax.text.len(),
                String::new(),
                None,
                w,
                cx,
            )
        })?;
        d.until(
            "Return to the first page after removing unused entries",
            |s, _| {
                s.tools.citations.page == 0
                    && s.tools
                        .citations
                        .report
                        .as_ref()
                        .is_some_and(|r| r.findings.is_empty())
            },
        )
        .await?;
        d.click(1000., 41.).await?;
        ensure!(
            d.read(|s, _| s.panel == Panel::Info
                && s.tools.citations.task.is_none()
                && s.tools.citations.report.is_none())?,
            "Leave Citation Health"
        );
        d.change(|s, w, cx| s.close_tab(s.active.unwrap(), w, cx))?;
        fs::remove_file(bib)?;
        d.change(|s, w, cx| {
            s.open_tab("main.tex".into(), w, cx);
            s.load_files(cx);
            s.replace(
                0..s.active_tab().unwrap().syntax.text.len(),
                original,
                Some(0..0),
                w,
                cx,
            );
            s.settings.realtime = realtime;
        })?;
        d.frame().await?;
        eprintln!("✓ citation health, links and live correction");
        Ok(())
    }
}
