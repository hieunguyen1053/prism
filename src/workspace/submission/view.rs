use super::*;
use crate::i18n::count;
use gpui_component::{Disableable as _, scroll::Scrollbar};

fn size_label(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1048576 => format!("{:.1} KiB", bytes as f64 / 1024.),
        _ => format!("{:.1} MiB", bytes as f64 / 1048576.),
    }
}

fn note(symbol: &str, text: impl Into<SharedString>, color: Hsla) -> Div {
    row()
        .items_start()
        .gap(px(8.))
        .text_color(color)
        .child(div().pt(px(2.)).child(icon(symbol, 15.)))
        .child(label(text, 13., 19.).flex_1().whitespace_normal())
}

impl SubmissionProfile {
    fn title(self) -> &'static str {
        match self {
            Self::Arxiv => "arXiv",
            Self::Journal => tr!("submit.journal"),
        }
    }
}

impl State {
    fn selected_size(&self) -> u64 {
        let Some(m) = self.manifest.as_ref() else {
            return 0;
        };
        self.selection.iter().map(|&i| m.files[i].size).sum()
    }

    fn heading(&self) -> &'static str {
        match self.step {
            Step::Choose => tr!("submit.title"),
            Step::Review => tr!("submit.review"),
            Step::Summary if self.report().compiled => tr!("submit.ready"),
            Step::Summary | Step::Confirm => tr!("submit.unverified"),
            Step::Preview => tr!("common.preview"),
            Step::Saved => tr!("submit.saved"),
        }
    }

    fn action(&self) -> &'static str {
        match self.step {
            Step::Choose => tr!("settings.continue"),
            Step::Review => tr!("submit.verify"),
            Step::Summary if !self.report().compiled => tr!("settings.continue"),
            Step::Confirm => tr!("submit.save_anyway"),
            Step::Summary => tr!("submit.save"),
            Step::Preview => tr!("common.back"),
            Step::Saved => tr!("submit.reveal"),
        }
    }

    fn choose(&self, p: Palette, cx: &mut Context<Workspace>) -> Div {
        let mut list = col().gap(px(10.));
        for (profile, symbol, description) in [
            (
                SubmissionProfile::Arxiv,
                "file-text",
                tr!("submit.arxiv_note"),
            ),
            (
                SubmissionProfile::Journal,
                "book-open",
                tr!("submit.journal_note"),
            ),
        ] {
            let selected = self.profile == profile;
            list = list.child(
                result_row(("submission-profile", profile as usize), selected, p)
                    .aria_label(format!("{} · {description}", profile.title()))
                    .p(px(14.))
                    .gap(px(12.))
                    .border_1()
                    .border_color(if selected { p.accent } else { p.border })
                    .child(icon(symbol, 20.).text_color(if selected {
                        p.accent
                    } else {
                        p.secondary
                    }))
                    .child(
                        col()
                            .flex_1()
                            .gap(px(3.))
                            .child(title(profile.title()).text_color(p.text))
                            .child(
                                label(description, 13., 19.)
                                    .text_color(p.secondary)
                                    .whitespace_normal(),
                            ),
                    )
                    .child(
                        icon(if selected { "circle-dot" } else { "circle" }, 18.)
                            .text_color(if selected { p.accent } else { p.muted }),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if s.submission.job.is_none() {
                            s.submission.profile = profile;
                            cx.notify();
                        }
                    })),
            );
        }
        list.child(note("lock-keyhole", tr!("submit.local"), p.secondary))
    }
}

impl Workspace {
    fn submission_file_row(&self, i: usize, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let state = &self.submission;
        let m = state.manifest.as_ref().unwrap();
        let row = result_row(("submission-file", i), state.cursor == Some(i), p)
            .h(px(34.))
            .w_full()
            .px(px(8.))
            .gap(px(9.))
            .on_click(cx.listener(move |s, _, _, cx| {
                s.submission.toggle(i);
                cx.notify();
            }));
        let index = match state.rows[i] {
            Row::Folder { first, end } => {
                let path = &m.files[first].path[..end];
                let folded = state.folded.contains(path);
                let level = path.matches('/').count().min(5);
                return row
                    .aria_label(path.to_owned())
                    .tooltip(tip(path.to_owned()))
                    .pl(px(8. + 18. * level as f32))
                    .child(
                        icon(
                            if folded {
                                "chevron-right"
                            } else {
                                "chevron-down"
                            },
                            14.,
                        )
                        .text_color(p.secondary),
                    )
                    .child(
                        icon(if folded { "folder" } else { "folder-open" }, 16.)
                            .text_color(p.secondary),
                    )
                    .child(
                        label(basename(path).to_owned(), 13., 19.)
                            .font_weight(FontWeight::MEDIUM)
                            .truncate(),
                    );
            }
            Row::File(i) => i,
        };
        let file = &m.files[index];
        let checked = state.selection.contains(&index);
        let locked = file.origin == Origin::Main;
        let reason = match file.origin {
            _ if self
                .links
                .contains(&file.path.replace('/', std::path::MAIN_SEPARATOR_STR)) =>
            {
                tr!("zotero.from")
            }
            Origin::Main => tr!("compiler.main"),
            Origin::Dependency => tr!("submit.required"),
            Origin::Bibliography => tr!("history.bib"),
            Origin::Generated | Origin::ManuscriptPdf => tr!("submit.generated"),
            Origin::Supplement => tr!("submit.extra"),
        };
        let status = if checked {
            tr!("submit.included")
        } else {
            tr!("submit.excluded")
        };
        let size = size_label(file.size);
        let description = format!("{} · {reason} · {size} · {status}", file.path);
        let depth = file.path.matches('/').count().min(5);
        row.aria_label(description.clone())
            .tooltip(tip(description))
            .pl(px(8. + 18. * depth as f32))
            .child(
                icon(
                    if locked {
                        "lock-keyhole"
                    } else if checked {
                        "square-check"
                    } else {
                        "square"
                    },
                    16.,
                )
                .text_color(if checked { p.accent } else { p.muted }),
            )
            .child(
                label(basename(&file.path).to_owned(), 13., 19.)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(if checked { p.text } else { p.secondary }),
            )
            .child(
                label(reason, 12., 18.)
                    .text_color(p.secondary)
                    .max_w(relative(0.34))
                    .truncate(),
            )
            .child(
                label(size, 12., 18.)
                    .w(px(76.))
                    .text_right()
                    .text_color(p.muted),
            )
    }

    fn submission_issues(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.submission;
        let issues = &state.report().issues;
        let list = uniform_list(
            "submission-issues",
            issues.len(),
            cx.processor(move |s, range: Range<usize>, _, cx| {
                range
                    .map(|i| {
                        let item = &s.submission.report().issues[i];
                        let (symbol, color) = match item.severity {
                            "error" => ("circle-alert", p.danger),
                            "warning" => ("triangle-alert", p.warning),
                            _ => ("info", p.muted),
                        };
                        let line = item.line.unwrap_or(1);
                        let can_jump = s.submission_location(i).is_some();
                        let location = item.file.as_ref().map(|name| format!("{name}:{line}"));
                        let message = item.message.clone();
                        row()
                            .id(("submission-issue", i))
                            .w_full()
                            .h(px(36.))
                            .px(px(8.))
                            .gap(px(8.))
                            .rounded(px(CONTROL_RADIUS))
                            .tooltip(tip(message.clone()))
                            .child(icon(symbol, 15.).text_color(color))
                            .child(label(message, 13., 19.).flex_1().min_w_0().truncate())
                            .when_some(location, |r, text| {
                                r.child(
                                    label(text, 12., 18.)
                                        .text_color(p.secondary)
                                        .max_w(relative(0.36))
                                        .truncate(),
                                )
                            })
                            .when(s.submission.cursor == Some(i), |r| r.bg(p.selected))
                            .when(can_jump, |r| {
                                r.cursor_pointer()
                                    .hover(|r| r.bg(p.hover))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.jump_to_submission_issue(i, w, cx);
                                    }))
                            })
                    })
                    .collect()
            }),
        )
        .track_scroll(&state.scroll)
        .size_full();
        col()
            .flex_1()
            .relative()
            .child(list)
            .child(Scrollbar::vertical(&state.scroll))
    }

    fn review_submission(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.submission;
        let m = state.manifest.as_ref().unwrap();
        let report = &m.report;
        let selected = state.selection.len();
        let (symbol, color) =
            if !report.compiled || report.issues.iter().any(|i| i.severity == "error") {
                ("circle-alert", p.danger)
            } else if report.issues.is_empty() {
                ("circle-check", p.success)
            } else {
                ("triangle-alert", p.warning)
            };
        let mut body = col().flex_1().gap(px(10.)).child(
            row()
                .gap(px(6.))
                .child(
                    result_row("submission-files-tab", !state.diagnostics, p)
                        .px(px(10.))
                        .h(px(30.))
                        .gap(px(6.))
                        .child(icon("folder-open", 15.))
                        .child(label(
                            format!("{}  {selected}/{}", tr!("command.files"), m.files.len()),
                            13.,
                            19.,
                        ))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.submission.show_issues(false);
                            cx.notify();
                        })),
                )
                .child(
                    result_row("submission-diagnostics-tab", state.diagnostics, p)
                        .px(px(10.))
                        .h(px(30.))
                        .gap(px(6.))
                        .child(icon(symbol, 15.).text_color(color))
                        .child(label(
                            format!("{}  {}", tr!("tools.problems"), report.issues.len()),
                            13.,
                            19.,
                        ))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.submission.show_issues(true);
                            cx.notify();
                        })),
                )
                .child(spacer())
                .child(label(size_label(state.selected_size()), 12., 18.).text_color(p.secondary)),
        );
        if state.diagnostics {
            let status = if report.compiled {
                tr!("activity.success")
            } else {
                tr!("activity.failure")
            };
            body = body.child(label(status, 13., 19.).text_color(if report.compiled {
                p.success
            } else {
                p.danger
            }));
            if !report.issues.is_empty() {
                body = body.child(self.submission_issues(p, cx));
            }
            return body;
        }
        let list = uniform_list(
            "submission-files",
            state.rows.len(),
            cx.processor(move |s, range: Range<usize>, _, cx| {
                range.map(|i| s.submission_file_row(i, p, cx)).collect()
            }),
        )
        .track_scroll(&state.scroll)
        .size_full();
        let bib = state
            .selection
            .iter()
            .any(|&i| Kind::from_name(&m.files[i].path) == Some(Kind::Bib));
        body.child(
            col()
                .flex_1()
                .relative()
                .border_y_1()
                .border_color(p.border)
                .py(px(4.))
                .child(list)
                .child(Scrollbar::vertical(&state.scroll)),
        )
        .child(
            row()
                .gap(px(8.))
                .child(
                    label(
                        format!(
                            "{} · {}",
                            tr!("submit.included"),
                            count("noun.files", selected)
                        ),
                        12.,
                        18.,
                    )
                    .text_color(p.secondary),
                )
                .child(spacer())
                .child(
                    label(
                        format!(
                            "{} · {}",
                            tr!("submit.excluded"),
                            count("noun.files", m.files.len() - selected)
                        ),
                        12.,
                        18.,
                    )
                    .text_color(p.secondary),
                )
                .when(m.skipped > 0, |r| {
                    r.child(label("·", 12., 18.).text_color(p.muted)).child(
                        label(tr!("common.skipped", count = m.skipped), 12., 18.)
                            .text_color(p.muted),
                    )
                }),
        )
        .child(note("info", tr!("submit.privacy"), p.secondary))
        .when(bib, |r| {
            r.child(note("triangle-alert", tr!("submit.bib"), p.warning))
        })
    }

    fn submission_summary(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.submission;
        let package = state.package.as_ref().unwrap();
        let verified = package.report.compiled;
        let color = if verified { p.success } else { p.warning };
        let mut body = col().flex_1().gap(px(12.)).child(
            col()
                .gap(px(8.))
                .p(px(14.))
                .rounded(px(10.))
                .bg(if verified { p.success_bg } else { p.warning_bg })
                .child(
                    row()
                        .gap(px(8.))
                        .child(
                            icon(
                                if verified {
                                    "file-check"
                                } else {
                                    "triangle-alert"
                                },
                                18.,
                            )
                            .text_color(color),
                        )
                        .child(
                            title(state.profile.name(&self.root))
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(
                            label(
                                format!(
                                    "{} · {}",
                                    count("noun.files", state.selection.len()),
                                    size_label(package.size)
                                ),
                                13.,
                                19.,
                            )
                            .text_color(p.secondary),
                        ),
                )
                .child(
                    label(
                        if verified {
                            tr!("submit.checked")
                        } else {
                            tr!("submit.failed")
                        },
                        13.,
                        19.,
                    )
                    .whitespace_normal()
                    .text_color(p.text),
                ),
        );
        if package.pages > 0 {
            body = body.child(
                row()
                    .gap(px(10.))
                    .child(icon("file-text", 16.).text_color(p.muted))
                    .child(label(
                        format!("PDF  ·  {}  {}", tr!("words.pages"), package.pages),
                        13.,
                        19.,
                    ))
                    .child(spacer())
                    .child(
                        secondary_button("submission-preview", p)
                            .label(tr!("common.preview"))
                            .on_click(cx.listener(|s, _, _, cx| s.preview_submission(0, cx))),
                    ),
            );
        }
        if !package.report.issues.is_empty() {
            body = body
                .child(title(format!(
                    "{}  {}",
                    tr!("tools.problems"),
                    package.report.issues.len()
                )))
                .child(self.submission_issues(p, cx));
        }
        body
    }

    fn submission_preview(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.submission;
        let page = state.page;
        let preview = state.preview.as_ref().unwrap();
        let pages = preview.pages;
        let image = img(preview.image.clone())
            .size_full()
            .object_fit(ObjectFit::Contain);
        let sheet = if state.fit_width {
            col()
                .id(("submission-sheet", page))
                .overflow_y_scroll()
                .size_full()
                .child(
                    div()
                        .w_full()
                        .aspect_ratio(preview.ratio)
                        .flex_shrink_0()
                        .child(image),
                )
                .into_any_element()
        } else {
            image.into_any_element()
        };
        col()
            .flex_1()
            .gap(px(6.))
            .child(
                center()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(px(8.))
                    .bg(p.active)
                    .p(px(8.))
                    .child(sheet),
            )
            .child(
                center()
                    .gap(px(10.))
                    .child(
                        icon_btn("submission-previous", "chevron-left", p)
                            .disabled(page == 0)
                            .tooltip(tr!("common.previous_page"))
                            .accessibility_label(tr!("common.previous_page"))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.preview_submission(page.saturating_sub(1), cx)
                            })),
                    )
                    .child(label(format!("{} / {pages}", page + 1), 13., 19.))
                    .child(
                        icon_btn("submission-next", "chevron-right", p)
                            .disabled(page + 1 >= pages)
                            .tooltip(tr!("common.next_page"))
                            .accessibility_label(tr!("common.next_page"))
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.preview_submission(page + 1, cx)),
                            ),
                    ),
            )
    }

    pub(in crate::workspace) fn submission_card(
        &self,
        card: Div,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.submission;
        let busy = state.job.is_some();
        let num = match state.step {
            Step::Choose => 1,
            Step::Review => 2,
            _ => 3,
        };
        let mut body = card
            .id("submission-dialog")
            .role(Role::Dialog)
            .aria_label(state.heading())
            .w(px(if state.step == Step::Preview {
                800.
            } else {
                630.
            }))
            .when(state.step == Step::Review, |c| c.h(px(576.)))
            .when(state.step == Step::Summary, |c| {
                c.h(px(if state.report().issues.is_empty() {
                    300.
                } else {
                    466.
                }))
            })
            .when(state.step == Step::Preview, |c| c.h(px(900.)))
            .max_h(relative(0.93))
            .gap(px(14.))
            .p(px(20.))
            .child(
                row()
                    .gap(px(9.))
                    .flex_shrink_0()
                    .child(icon("file-archive", 19.).text_color(p.accent))
                    .child(
                        label(state.heading(), 17., 23.)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(spacer())
                    .when(
                        !matches!(state.step, Step::Saved | Step::Confirm | Step::Preview),
                        |r| r.child(label(format!("{num} / 3"), 13., 19.).text_color(p.muted)),
                    )
                    .child(
                        icon_btn("close-submission", "x", p)
                            .tooltip(tr!("common.close"))
                            .accessibility_label(tr!("common.close"))
                            .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                    ),
            );
        if matches!(state.step, Step::Choose | Step::Review | Step::Summary) {
            let main = state
                .main
                .clone()
                .unwrap_or_else(|| tr!("submit.no_main").into());
            body = body.child(
                row()
                    .gap(px(8.))
                    .text_color(p.secondary)
                    .when(state.step != Step::Choose, |r| {
                        r.child(label(state.profile.title(), 13., 19.).text_color(p.accent))
                            .child(label("·", 13., 19.))
                    })
                    .child(
                        label(main.clone(), 13., 19.)
                            .min_w_0()
                            .truncate()
                            .id("submission-main")
                            .tooltip(tip(format!("{} · {main}", tr!("compiler.main")))),
                    )
                    .child(label("·", 13., 19.))
                    .child(label(self.compiler_options.engine.label(), 13., 19.).flex_shrink_0()),
            );
        }
        body = body.child(match state.step {
            Step::Choose => state.choose(p, cx),
            Step::Review => self.review_submission(p, cx),
            Step::Summary => self.submission_summary(p, cx),
            Step::Preview => self.submission_preview(p, cx),
            Step::Confirm => note("triangle-alert", tr!("submit.warning"), p.warning)
                .p(px(14.))
                .bg(p.warning_bg)
                .rounded(px(8.)),
            Step::Saved => {
                let path = state.destination.as_ref().unwrap().display().to_string();
                row()
                    .gap(px(8.))
                    .text_color(p.success)
                    .child(icon("circle-check", 16.))
                    .child(
                        label(path.clone(), 13., 19.)
                            .min_w_0()
                            .truncate()
                            .id("submission-path")
                            .tooltip(tip(path)),
                    )
            }
        });
        if let Some(error) = &state.error {
            body = body.child(
                col()
                    .id("submission-error")
                    .overflow_y_scroll()
                    .max_h(px(72.))
                    .child(note("circle-alert", error.clone(), p.danger)),
            );
        }
        if busy {
            let message = match state.step {
                Step::Choose => tr!("pdf.compiling"),
                Step::Review => tr!("submit.verifying"),
                _ => tr!("rename.checking"),
            };
            body = body.child(note("info", message, p.accent));
        }
        let next = if state.step == Step::Confirm {
            danger_button("submission-continue")
        } else {
            primary_button("submission-continue")
        };
        overlay().child(
            body.child(
                row()
                    .gap(px(8.))
                    .flex_shrink_0()
                    .when(
                        matches!(state.step, Step::Review | Step::Summary | Step::Confirm),
                        |r| {
                            r.child(
                                secondary_button("submission-back", p)
                                    .label(tr!("common.back"))
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| s.submission_back(cx))),
                            )
                        },
                    )
                    .when(state.step == Step::Preview, |r| {
                        r.child(
                            secondary_button("submission-fit", p)
                                .label(if state.fit_width {
                                    tr!("pdf.fit_height")
                                } else {
                                    tr!("pdf.fit_width")
                                })
                                .disabled(busy)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.submission.fit_width = !s.submission.fit_width;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(spacer())
                    .child(
                        secondary_button("submission-cancel", p)
                            .label(if state.step == Step::Saved {
                                tr!("common.close")
                            } else {
                                tr!("common.cancel")
                            })
                            .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                    )
                    .child(
                        next.label(state.action())
                            .disabled(busy || (state.step == Step::Choose && state.main.is_none()))
                            .on_click(cx.listener(|s, _, w, cx| s.submission_next(w, cx))),
                    ),
            ),
        )
    }
}
