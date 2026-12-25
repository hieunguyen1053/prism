use super::*;
use crate::references::health::{self, Issue, Report};

#[derive(Default)]
pub(super) struct Status {
    report: Option<Report>,
    task: Option<Task<()>>,
    last_tex: String,
    #[cfg(feature = "visual-tests")]
    first_finding: std::rc::Rc<std::cell::Cell<Point<Pixels>>>,
    page: usize,
}

const PAGE: usize = 40;

impl Workspace {
    pub(in crate::workspace) fn refresh_citations(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self
            .active_tab()
            .filter(|t| t.kind == Kind::Tex)
            .map(|t| t.rel.clone())
        {
            self.tools.citations.last_tex = path;
        }
        self.tools.citations.report = None;
        self.tools.citations.page = 0;
        self.tools.citations.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(135))
                .await;
            let Ok(Some((project, bibs))) = this.read_with(cx, |s, _| {
                if s.panel != Panel::Info {
                    return None;
                }
                let mut project = s.reference_project();
                if !s.tools.citations.last_tex.is_empty() {
                    project.active = s.tools.citations.last_tex.clone()
                }
                Some((project, s.bib_buffers()))
            }) else {
                return;
            };
            let report = cx
                .background_spawn(async move { health::check(&project, bibs) })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.tools.citations.report = Some(report);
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

    pub(super) fn health_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let status = &self.tools.citations;
        let mut card = col()
            .w_full()
            .flex_shrink_0()
            .gap(px(8.))
            .rounded(px(12.))
            .bg(p.code)
            .p(px(14.))
            .border_1()
            .border_color(p.border)
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("book-open", 16.))
                    .child(title("Citation health"))
                    .child(spacer())
                    .child(
                        icon_btn("recheck-citations", "refresh-cw", p)
                            .tooltip("Check citations again")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.refresh_citations(cx);
                                cx.notify()
                            })),
                    ),
            );
        let Some(report) = &status.report else {
            return card.child(label("Checking references…", 13., 18.).text_color(p.secondary));
        };
        if !report.root.is_empty() {
            card = card.child(
                label(
                    format!(
                        "{} · {} linked {} · {} findings",
                        report.root,
                        report.bibs,
                        if report.bibs == 1 {
                            "bibliography"
                        } else {
                            "bibliographies"
                        },
                        report.findings.len()
                    ),
                    12.,
                    18.,
                )
                .text_color(p.secondary)
                .truncate(),
            );
        }
        if !report.notes.is_empty() {
            let mut notes = col()
                .id("coverage-notes")
                .gap(px(3.))
                .max_h(px(92.))
                .overflow_y_scroll();
            for note in &report.notes {
                notes = notes.child(
                    label(note.clone(), 12., 17.)
                        .text_color(p.secondary)
                        .flex_shrink_0(),
                )
            }
            card = card.child(title("Incomplete coverage")).child(notes);
        }
        if report.findings.is_empty() && report.notes.is_empty() {
            return card.child(
                label("No missing, duplicate or unused keys found.", 13., 19.)
                    .text_color(p.secondary),
            );
        }
        let mut list = col().max_h(px(246.)).gap(px(4.));
        let mut group = None;
        for (i, f) in report
            .findings
            .iter()
            .enumerate()
            .skip(status.page * PAGE)
            .take(PAGE)
        {
            if group != Some(f.uncertain) {
                group = Some(f.uncertain);
                if f.uncertain {
                    list = list.child(
                        label("Needs verification", 13., 19.)
                            .font_weight(FontWeight::MEDIUM)
                            .flex_shrink_0(),
                    )
                }
            }
            let (text, symbol) = match f.issue {
                Issue::Missing => ("Missing", "circle-alert"),
                Issue::Duplicate => ("Duplicate", "copy"),
                Issue::Unused => ("Unused", "circle"),
            };
            list = list.child(
                row()
                    .id(("citation-finding", i))
                    .p(px(7.))
                    .gap(px(8.))
                    .w_full()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .rounded(px(7.))
                    .hover(move |s| s.bg(p.hover))
                    .child(icon(symbol, 14.).text_color(if f.uncertain {
                        p.muted
                    } else {
                        p.focus
                    }))
                    .child(
                        col()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(2.))
                            .child(
                                row()
                                    .gap(px(10.))
                                    .child(label(text, 13., 18.).text_color(p.secondary))
                                    .child(
                                        label(f.key.clone(), 13., 18.).font_family(MONO).truncate(),
                                    ),
                            )
                            .child(
                                label(format!("{}:{}", f.target.path, f.target.line), 12., 17.)
                                    .truncate()
                                    .text_color(p.muted),
                            ),
                    )
                    .child(icon("arrow-up-right", 14.).text_color(p.muted))
                    .on_click(cx.listener(move |s, _, w, cx| s.open_finding(i, w, cx))),
            );
        }
        #[cfg(feature = "visual-tests")]
        let list = list.on_children_prepainted({
            let first = status.first_finding.clone();
            move |bounds, _, _| {
                if let Some(row) = bounds.first() {
                    first.set(row.center());
                }
            }
        });
        card = card.child(list.id("citation-findings").overflow_y_scroll());
        let pages = report.findings.len().div_ceil(PAGE);
        if pages > 1 {
            card =
                card.child(
                    row()
                        .gap(px(8.))
                        .child(spacer())
                        .child(icon_btn("previous-findings", "chevron-left", p).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.tools.citations.page = s.tools.citations.page.saturating_sub(1);
                                cx.notify()
                            }),
                        ))
                        .child(label(format!("{} / {pages}", status.page + 1), 12., 18.))
                        .child(icon_btn("more-findings", "chevron-right", p).on_click(
                            cx.listener(move |s, _, _, cx| {
                                s.tools.citations.page =
                                    (s.tools.citations.page + 1).min(pages - 1);
                                cx.notify()
                            }),
                        )),
                );
        }
        card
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
        d.until("Four citation findings", |s, _| {
            s.tools
                .citations
                .report
                .as_ref()
                .is_some_and(|r| r.findings.len() == 4)
        })
        .await?;
        d.shot("citation-health")?;
        let at = d.read(|s, _| s.tools.citations.first_finding.get())?;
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
        d.change(|s, w, cx| s.open_finding(1, w, cx))?;
        ensure!(d.read(|s, cx| s.active_tab().unwrap().rel == "health.bib"
            && s.active_editor().unwrap().read(cx).cursor_position().line == 2)?);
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
