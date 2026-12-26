use super::*;
use crate::references::check::{self, Finding};
use gpui_component::input::{RopeExt, TextDecoration};
use lsp_types::{Diagnostic, DiagnosticSeverity};

#[derive(Default)]
pub(super) struct Live {
    pub(super) items: Vec<Finding>,
    pub(super) pending: Option<Task<()>>,
    cache: check::Cache,
}

impl Workspace {
    /// Drop previous work on every edit. Take snapshots only after typing pauses.
    pub(in crate::workspace) fn schedule_check(&mut self, cx: &mut Context<Self>) {
        if !self.tools.live.items.is_empty() {
            self.tools.live.items.clear();
            self.mark_live(cx);
        }
        self.refresh_check(cx);
    }

    pub(in crate::workspace) fn refresh_check(&mut self, cx: &mut Context<Self>) {
        self.tools.live.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            let Ok((project, cache)) = this.update(cx, |s, _| {
                (
                    s.reference_project(),
                    std::mem::take(&mut s.tools.live.cache),
                )
            }) else {
                return;
            };
            let (items, cache) = cx
                .background_spawn(async move { check::run(&project, cache) })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.tools.live.items = items;
                s.tools.live.cache = cache;
                s.mark_live(cx);
                s.tools.live.pending = None;
                cx.notify();
            });
        }));
    }

    pub(in crate::workspace) fn mark_live(&mut self, cx: &mut Context<Self>) {
        let colors = gpui_component::Theme::global(cx);
        let (error, warning, info) = (colors.danger, colors.warning, colors.info);
        for tab in &mut self.tabs {
            let Some(ed) = tab.editor.as_ref().filter(|_| tab.kind == Kind::Tex) else {
                continue;
            };
            // This editor uses Prism's own syntax colours. GPUI paints native
            // diagnostic underlines only with its built-in highlighter enabled.
            let mut marks = Vec::new();
            ed.update(cx, |editor, cx| {
                let text = editor.text().clone();
                let Some(set) = editor.diagnostics_mut() else {
                    return;
                };
                set.reset(&text);
                for item in self.tools.live.items.iter().filter(|f| f.path == tab.rel) {
                    let r = &item.problem.range;
                    let color = match item.severity {
                        "warning" => warning,
                        "info" => info,
                        _ => error,
                    };
                    marks.push(TextDecoration::new(
                        r.clone(),
                        HighlightStyle {
                            underline: Some(UnderlineStyle {
                                thickness: px(1.),
                                color: Some(color),
                                wavy: true,
                            }),
                            ..Default::default()
                        },
                    ));
                    set.push(Diagnostic {
                        range: lsp_types::Range::new(
                            text.offset_to_position(r.start),
                            text.offset_to_position(r.end),
                        ),
                        severity: Some(match item.severity {
                            "warning" => DiagnosticSeverity::WARNING,
                            "info" => DiagnosticSeverity::INFORMATION,
                            _ => DiagnosticSeverity::ERROR,
                        }),
                        source: Some(tr!("problems.code").into()),
                        message: item.problem.message.text_in(&rust_i18n::locale()),
                        ..Default::default()
                    });
                }
                editor.clear_diagnostic_popover(cx);
                cx.notify();
            });
            if let Some(layer) = &tab.diagnostic_marks {
                layer.set(marks, cx);
            } else if !marks.is_empty() {
                tab.diagnostic_marks =
                    Some(ed.update(cx, |e, cx| e.create_decorations_collection(marks, cx)));
            }
        }
    }

    #[cfg(feature = "visual-tests")]
    pub(in crate::workspace) async fn exercise_live(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let bad = r"\documentclass{article}
\begin{document}
Tiếng Việt \input{no-chapter}
\label{same} \label{same}
\ref{gone}
\begin{figure} x \end{table}
\end{document}";
        let good = r"\documentclass{article}
\begin{document}
% \input{no-chapter}
\label{same}\ref{same}
\verb|\label{same}\ref{gone}|
\end{document}";
        let (original, seq, realtime) = d.change(|s, w, cx| {
            let original = s.active_tab().unwrap().syntax.text.clone();
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            s.replace(0..original.len(), bad.into(), Some(0..0), w, cx);
            s.show_panel(Panel::Log, cx);
            (original, s.build.seq, realtime)
        })?;
        d.until("live findings", |s, _| s.tools.live.items.len() == 4)
            .await?;
        let duplicate = tr!("latex.duplicate", label = "same");
        ensure!(
            d.read(|s, cx| {
                s.active_editor()
                    .unwrap()
                    .read(cx)
                    .diagnostics()
                    .is_some_and(|items| {
                        items.len() == 4
                            && items.iter().any(|i| &bad[i.range.clone()] == "no-chapter")
                            && items
                                .iter()
                                .filter(|i| i.message.starts_with(&duplicate))
                                .count()
                                == 2
                    })
                    && s.active_tab()
                        .unwrap()
                        .diagnostic_marks
                        .as_ref()
                        .is_some_and(|m| m.get_ranges(cx).len() == 4)
                    && s.active_tab()
                        .unwrap()
                        .syntax
                        .problems
                        .iter()
                        .any(|i| matches!(i.message, latex::ProblemText::ExpectedEnd { .. }))
            })?,
            "Diagnostic ranges should preserve Unicode offsets"
        );
        d.frame().await?;
        d.shot("live-check")?;
        d.change(|s, w, cx| s.replace(0..bad.len(), good.into(), Some(0..0), w, cx))?;
        d.until("corrected diagnostics", |s, cx| {
            s.tools.live.pending.is_none()
                && s.tools.live.items.is_empty()
                && s.active_tab().unwrap().syntax.problems.is_empty()
                && s.active_editor()
                    .unwrap()
                    .read(cx)
                    .diagnostics()
                    .unwrap()
                    .is_empty()
        })
        .await?;
        ensure!(
            d.read(|s, _| s.build.seq == seq)?,
            "Live checks triggered a build"
        );
        d.change(|s, w, cx| {
            s.replace(0..good.len(), original, Some(0..0), w, cx);
            s.settings.realtime = realtime;
            s.show_panel(Panel::Pdf, cx);
        })?;
        eprintln!("✓ code check, exact ranges, corrections without compiling");
        Ok(())
    }
}
