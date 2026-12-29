use super::*;
use crate::latex::words::{self, Options, Report, Section};
use gpui_component::{Disableable as _, checkbox::Checkbox};

const ROWS: usize = 40;

struct Form {
    manuscript: Entity<InputState>,
    abstract_limit: Entity<InputState>,
    options: Options,
}

fn limit(text: &str) -> Result<Option<u32>, ()> {
    match text.trim() {
        "" => Ok(None),
        n => n.parse::<u32>().ok().filter(|&v| v > 0).map(Some).ok_or(()),
    }
}

impl Form {
    fn values(&self, cx: &App) -> Result<Options, ()> {
        Ok(Options {
            limit: limit(&value(&self.manuscript, cx))?,
            abstract_limit: limit(&value(&self.abstract_limit, cx))?,
            ..self.options
        })
    }
}

#[derive(Default)]
pub(super) struct Counts {
    report: Option<Report>,
    cache: words::Cache,
    options: Options,
    pending: Option<Task<()>>,
    form: Option<Form>,
    folded: HashSet<(String, usize)>,
    page: usize,
}

fn heading(text: &'static str) -> Div {
    label(text, 14., 20.).font_weight(FontWeight::SEMIBOLD)
}

fn rule(p: Palette) -> Div {
    div().h(px(1.)).flex_shrink_0().bg(p.border)
}

fn color(n: usize, limit: u32, p: Palette) -> Hsla {
    if n > limit as usize {
        p.danger
    } else if n as u64 * 10 >= limit as u64 * 9 {
        p.warning
    } else {
        p.accent
    }
}

fn number(n: usize) -> String {
    let mut s = n.to_string();
    for i in (1..s.len()).rev().skip(2).step_by(3) {
        s.insert(i, '\u{202f}');
    }
    s
}

impl Workspace {
    pub(in crate::workspace) fn update_metrics(&mut self, cx: &mut Context<Self>) {
        // Replacing the task cancels delivery of an earlier result.
        self.tools.counts.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let Ok(Some((project, mut cache))) = this.update(cx, |s, _| {
                (s.panel == Panel::Info).then(|| {
                    (
                        s.reference_project(),
                        std::mem::take(&mut s.tools.counts.cache),
                    )
                })
            }) else {
                return;
            };
            let (next, cache) = cx
                .background_spawn(async move { (words::analyze(&project, &mut cache), cache) })
                .await;
            let _ = this.update(cx, |s, cx| {
                let state = &mut s.tools.counts;
                if state.report.as_ref().map(|r| &r.main) != next.as_ref().map(|r| &r.main) {
                    state.folded.clear();
                    state.page = 0;
                }
                state.report = next;
                state.cache = cache;
                state.pending = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn enter_info(&mut self) {
        self.tools.counts.options = self.store.get(&format!("words:{}", self.root.display()));
    }

    pub(super) fn leave_info(&mut self) {
        self.tools.counts.pending = None;
        self.tools.counts.form = None;
    }

    fn toggle_count_options(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.tools.counts.form.take().is_none() {
            let options = self.tools.counts.options;
            let mut field = |limit: Option<u32>| {
                let input = input("words.unlimited", w, cx);
                if let Some(n) = limit {
                    set_input(&input, n.to_string(), w, cx);
                }
                cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                })
                .detach();
                input
            };
            let form = Form {
                manuscript: field(options.limit),
                abstract_limit: field(options.abstract_limit),
                options,
            };
            focus_input(&form.manuscript, w, cx);
            self.tools.counts.form = Some(form);
        } else {
            self.focus.focus(w, cx);
        }
        cx.notify()
    }

    fn save_count_options(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.tools.counts.form else {
            return;
        };
        let Ok(options) = form.values(cx) else { return };
        if let Err(error) = self
            .store
            .set(&format!("words:{}", self.root.display()), &options)
        {
            self.error(error, cx);
            return;
        }
        self.tools.counts.options = options;
        self.toggle_count_options(w, cx);
    }

    pub(in crate::workspace) fn count_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(form) = &self.tools.counts.form else {
            return false;
        };
        if ![&form.manuscript, &form.abstract_limit]
            .iter()
            .any(|i| i.focus_handle(cx).is_focused(w))
        {
            return false;
        }
        match key {
            "escape" => self.toggle_count_options(w, cx),
            "enter" => self.save_count_options(w, cx),
            _ => return false,
        }
        true
    }

    fn count_options(&self, form: &Form, p: Palette, cx: &mut Context<Self>) -> Div {
        let valid = form.values(cx).is_ok();
        let mut body = col()
            .p(px(12.))
            .gap(px(10.))
            .rounded(px(8.))
            .bg(p.code)
            .flex_shrink_0();
        for (name, field_state) in [
            (tr!("words.limit"), &form.manuscript),
            (tr!("words.abstract_limit"), &form.abstract_limit),
        ] {
            body = body.child(
                col()
                    .gap(px(4.))
                    .child(label(name, 14., 20.))
                    .child(field(field_state, p)),
            );
        }
        body = body.when(!valid, |v| {
            v.child(label(tr!("words.invalid"), 13., 18.).text_color(p.danger))
        });
        for (i, (name, on)) in [
            (tr!("words.headings"), form.options.headings),
            (tr!("words.captions"), form.options.captions),
            (tr!("words.notes"), form.options.notes),
        ]
        .into_iter()
        .enumerate()
        {
            body = body.child(
                Checkbox::new(("count-check", i))
                    .label(name)
                    .checked(on)
                    .on_change(cx.listener(move |s, on: &bool, _, cx| {
                        if let Some(form) = &mut s.tools.counts.form {
                            match i {
                                0 => form.options.headings = *on,
                                1 => form.options.captions = *on,
                                _ => form.options.notes = *on,
                            }
                            cx.notify()
                        }
                    })),
            );
        }
        body.child(
            row()
                .gap(px(8.))
                .flex_wrap()
                .justify_end()
                .child(
                    secondary_button("words-cancel", p)
                        .child(tr!("common.cancel"))
                        .on_click(cx.listener(|s, _, w, cx| s.toggle_count_options(w, cx))),
                )
                .child(
                    primary_button("words-save")
                        .child(tr!("common.confirm"))
                        .disabled(!valid)
                        .on_click(cx.listener(|s, _, w, cx| s.save_count_options(w, cx))),
                ),
        )
    }

    fn total_view(&self, report: &Report, p: Palette) -> Div {
        let options = self.tools.counts.options;
        let total = report.words.total(options);
        // The value and its pluralized unit have different type styles.
        let count = crate::i18n::count("noun.words", total);
        let unit = count.trim_start_matches(char::is_numeric).trim_start();
        let mut summary = col().gap(px(6.)).flex_shrink_0();
        let mut line = row()
            .gap(px(7.))
            .flex_wrap()
            .child(label(number(total), 28., 36.).font_weight(FontWeight::SEMIBOLD))
            .child(label(unit.to_owned(), 14., 20.).text_color(p.secondary));
        if let Some(limit) = options.limit.filter(|n| *n > 0) {
            let ratio = total as f32 / limit as f32;
            let tint = color(total, limit, p);
            let status = if total > limit as usize {
                tr!("words.over", count = number(total - limit as usize))
            } else {
                tr!("words.left", count = number(limit as usize - total))
            };
            line = line
                .child(spacer())
                .child(title(format!("{}%", total as u64 * 100 / limit as u64)).text_color(tint));
            summary = summary
                .child(line)
                .child(
                    div().w_full().h(px(5.)).bg(p.border).rounded_full().child(
                        div()
                            .w(relative(ratio.min(1.)))
                            .h_full()
                            .rounded_full()
                            .bg(tint),
                    ),
                )
                .child(
                    row()
                        .gap(px(6.))
                        .flex_wrap()
                        .justify_between()
                        .child(label(status, 13., 18.).text_color(if ratio >= 0.9 {
                            tint
                        } else {
                            p.secondary
                        }))
                        .child(label(number(limit as usize), 13., 18.).text_color(p.secondary)),
                );
        } else {
            summary = summary.child(line);
        }
        summary
    }

    fn word_row(
        &self,
        i: usize,
        item: &Section,
        branch: bool,
        abstract_row: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.tools.counts;
        let key = (item.path.clone(), item.line);
        let expanded = !state.folded.contains(&key);
        let name = if abstract_row {
            tr!("words.abstract").to_owned()
        } else {
            item.title.clone()
        };
        let count = item.words.total(state.options);
        let limit = state.options.abstract_limit.filter(|_| abstract_row);
        let value = limit.map_or_else(
            || number(count),
            |n| format!("{} / {}", number(count), number(n as usize)),
        );
        let hint = format!("{name} · {}:{}", item.path, item.line);
        let mut line = row().h(px(30.)).pl(px(item.depth.min(4) as f32 * 12.));
        if branch {
            let k = key.clone();
            line = line.child(
                icon_btn(
                    ("words-fold", i),
                    if expanded {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    p,
                )
                .size(px(22.))
                .tooltip(name.clone())
                .accessibility_label(name.clone())
                .on_click(cx.listener(move |s, _, _, cx| {
                    let folded = &mut s.tools.counts.folded;
                    if !folded.remove(&k) {
                        folded.insert(k.clone());
                    }
                    cx.notify();
                })),
            );
        } else {
            line = line.child(div().w(px(22.)).flex_shrink_0());
        }
        line.child(
            row()
                .id(("word-row", i))
                .role(Role::Button)
                .aria_label(format!("{hint} · {value}"))
                .focusable()
                .tab_stop(true)
                .focus_visible(|s| s.bg(p.selected))
                .flex_1()
                .h_full()
                .gap(px(6.))
                .pr(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .child(label(name, 14., 20.).flex_1().min_w_0().truncate())
                .when(limit.is_some_and(|n| count > n as usize), |r| {
                    r.child(icon("triangle-alert", 13.).text_color(p.danger))
                })
                .child(
                    label(value, 13., 18.)
                        .font_family(MONO)
                        .flex_shrink_0()
                        .text_color(limit.map_or(p.secondary, |n| color(count, n, p))),
                )
                .tooltip(tip(hint))
                .on_click(cx.listener(move |s, _, w, cx| s.jump(&key.0, key.1, w, cx))),
        )
    }

    fn section_list(&self, report: &Report, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.tools.counts;
        let mut view = col()
            .flex_shrink_0()
            .child(heading(tr!("words.sections")).mb(px(6.)));
        if let Some(item) = &report.abstract_section {
            view = view.child(self.word_row(0, item, false, true, p, cx));
        }
        let mut skip = usize::MAX;
        let mut items = vec![];
        for (i, item) in report.sections.iter().enumerate() {
            if item.depth > skip {
                continue;
            }
            skip = if state.folded.contains(&(item.path.clone(), item.line)) {
                item.depth
            } else {
                usize::MAX
            };
            items.push((i, item));
        }
        let pages = items.len().div_ceil(ROWS);
        let page = state.page.min(pages.saturating_sub(1));
        for &(i, item) in items.iter().skip(page * ROWS).take(ROWS) {
            let branch = report
                .sections
                .get(i + 1)
                .is_some_and(|s| s.depth > item.depth);
            view = view.child(self.word_row(i + 1, item, branch, false, p, cx));
        }
        if pages > 1 {
            view = view.child(
                row()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        icon_btn("counts-prev", "chevron-left", p)
                            .tooltip(tr!("common.previous"))
                            .disabled(page == 0)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.tools.counts.page = page.saturating_sub(1);
                                s.tools.metrics_scroll.set_offset(Point::default());
                                cx.notify()
                            })),
                    )
                    .child(label(format!("{} / {pages}", page + 1), 13., 18.))
                    .child(
                        icon_btn("counts-next", "chevron-right", p)
                            .tooltip(tr!("common.next"))
                            .disabled(page + 1 >= pages)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.tools.counts.page = page + 1;
                                s.tools.metrics_scroll.set_offset(Point::default());
                                cx.notify()
                            })),
                    ),
            );
        }
        view
    }

    fn statistics(&self, report: &Report, width: f32, p: Palette) -> Div {
        let stats = [
            (
                tr!("words.pages"),
                self.preview.page_count().filter(|_| {
                    self.can_export_final()
                        && report.main == self.build.root
                        && self.build.error.is_none()
                }),
            ),
            (tr!("outline.figures"), Some(report.figures)),
            (tr!("outline.tables"), Some(report.tables)),
            (tr!("words.heads"), Some(report.sections.len())),
            (tr!("words.inline"), Some(report.inline)),
            (tr!("outline.equations"), Some(report.displayed)),
            (tr!("words.heading_total"), Some(report.words.headings)),
            (tr!("words.caption_total"), Some(report.words.captions)),
            (tr!("words.note_total"), Some(report.words.notes)),
            (tr!("words.body_total"), Some(report.words.body)),
        ];
        let mut view = col()
            .gap(px(8.))
            .flex_shrink_0()
            .child(heading(tr!("words.stats")));
        for group in stats.chunks(if width < 392. { 1 } else { 2 }) {
            let mut line = row().gap(px(20.));
            for &(name, val) in group {
                line = line.child(
                    row()
                        .flex_1()
                        .gap(px(6.))
                        .justify_between()
                        .child(
                            label(name, 13., 18.)
                                .flex_1()
                                .text_color(p.secondary)
                                .whitespace_normal(),
                        )
                        .child(
                            label(val.map(number).unwrap_or_else(|| "—".into()), 13., 18.)
                                .font_family(MONO)
                                .flex_shrink_0(),
                        ),
                );
            }
            view = view.child(line);
        }
        view
    }

    pub(super) fn metrics_view(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.tools.counts;
        let mut panel = col()
            .id("metrics")
            .track_scroll(&self.tools.metrics_scroll)
            .w_full()
            .flex_1()
            .overflow_y_scroll()
            .p(px(16.))
            .gap(px(16.))
            .child(
                row()
                    .justify_between()
                    .flex_shrink_0()
                    .child(heading(tr!("words.title")))
                    .child(
                        icon_btn("word-count-options", "settings", p)
                            .tooltip(tr!("words.settings"))
                            .accessibility_label(tr!("words.settings"))
                            .when(state.form.is_some(), |s| s.bg(p.selected))
                            .on_click(cx.listener(|s, _, w, cx| s.toggle_count_options(w, cx))),
                    ),
            );
        if let Some(form) = &state.form {
            panel = panel.child(self.count_options(form, p, cx));
        }
        if let Some(report) = &state.report {
            panel = panel.child(
                col()
                    .gap(px(6.))
                    .flex_shrink_0()
                    .child(
                        row()
                            .text_color(p.secondary)
                            .gap(px(6.))
                            .child(
                                label(report.main.clone(), 13., 18.)
                                    .font_family(MONO)
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .id("word-main")
                                    .aria_label(report.main.clone())
                                    .tooltip(tip(report.main.clone())),
                            )
                            .child(label("·", 13., 18.).flex_shrink_0())
                            .child(
                                label(crate::i18n::count("noun.files", report.files), 13., 18.)
                                    .flex_shrink_0(),
                            ),
                    )
                    .child(self.total_view(report, p))
                    .child(
                        label(tr!("words.estimate"), 12., 17.)
                            .text_color(p.muted)
                            .whitespace_normal(),
                    ),
            );
            if !report.incomplete.is_empty() {
                panel = panel.child(
                    label(
                        tr!("words.partial", files = report.incomplete.join(", ")),
                        13.,
                        18.,
                    )
                    .p(px(8.))
                    .rounded(px(8.))
                    .text_color(p.warning)
                    .bg(p.warning_bg)
                    .whitespace_normal()
                    .flex_shrink_0(),
                );
            }
            if !report.sections.is_empty() || report.abstract_section.is_some() {
                panel = panel.child(rule(p)).child(self.section_list(report, p, cx));
            }
            panel = panel
                .child(rule(p))
                .child(self.statistics(report, width, p));
        } else {
            panel = panel.child(
                label(
                    if state.pending.is_some() {
                        tr!("citations.checking")
                    } else {
                        tr!("document.no_tex")
                    },
                    14.,
                    20.,
                )
                .text_color(p.secondary),
            );
        }
        col()
            .flex_1()
            .child(panel.child(rule(p)).child(self.access_panel(width, p, cx)))
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) fn metrics_ready(&self) -> bool {
        self.tools.counts.pending.is_none()
    }
    pub(in crate::workspace) async fn exercise_summary(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        d.until("project summary", |s, _| s.metrics_ready()).await?;
        let initial = d.read(|s, _| s.tools.counts.report.clone().unwrap())?;
        let path = crate::exercise::sandbox()?.join("projects/sample/unlinked.tex");
        fs::write(&path, r"\section{Chương mới} $x$")?;
        d.change(|s, _, cx| {
            s.load_files(cx);
            s.update_metrics(cx);
        })?;
        d.until("ignore unlinked draft", |s, _| {
            s.metrics_ready() && s.tools.counts.report.as_ref() == Some(&initial)
        })
        .await?;
        let (old, realtime, ratio) = d.change(|s, w, cx| {
            let old = s.active_tab().unwrap().syntax.text.clone();
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            let ratio = std::mem::replace(&mut s.settings.editor, 0.80);
            let at = old.find(r"\end{document}").unwrap_or(old.len());
            s.replace(at..at, "\n\\section{New}\nTiếng Việt\n".into(), None, w, cx);
            (old, realtime, ratio)
        })?;
        d.until("unsaved words", |s, _| {
            s.metrics_ready()
                && s.tools.counts.report.as_ref().is_some_and(|r| {
                    r.sections.len() == initial.sections.len() + 1
                        && r.words.body == initial.words.body + 2
                })
        })
        .await?;
        d.shot("project-info-narrow")?;
        fs::remove_file(path)?;
        d.change(|s, w, cx| {
            let len = s.active_tab().unwrap().syntax.text.len();
            s.replace(0..len, old, Some(0..0), w, cx);
            s.settings.editor = ratio;
            s.settings.realtime = realtime;
            s.load_files(cx);
            s.update_metrics(cx);
        })?;
        d.until("restored summary", |s, _| {
            s.metrics_ready() && s.tools.counts.report.as_ref() == Some(&initial)
        })
        .await?;
        eprintln!("✓ Project Info tracks only included sources and unsaved edits");
        Ok(())
    }

    pub(in crate::workspace) fn counts_report_body(&self) -> Option<usize> {
        self.tools.counts.report.as_ref().map(|r| r.words.body)
    }

    pub(in crate::workspace) async fn exercise_word_limits(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        use crate::i18n::Language;
        let bar = crate::menus::height();
        let r = d.read(|s, _| s.tools.counts.report.clone().unwrap())?;
        ensure!(
            r.files == 2
                && r.words.body == 93
                && r.words.headings == 6
                && r.words.captions == 3
                && r.words.notes == 4
                && r.tables == 1
                && r.inline == 1,
            "Manuscript categories {r:?}"
        );
        d.click(1352., bar + 96.).await?;
        ensure!(
            d.read(|s, _| s.tools.counts.form.is_some())?,
            "Open word count settings"
        );
        d.type_text("0").await?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, cx| s
                .tools
                .counts
                .form
                .as_ref()
                .is_some_and(|f| f.values(cx).is_err()))?,
            "Reject a zero limit"
        );
        d.shot("word-count-invalid")?;
        d.key("cmd-a").await?;
        d.type_text("120").await?;
        d.change(|s, w, cx| {
            let form = s.tools.counts.form.as_ref().unwrap();
            focus_input(&form.abstract_limit, w, cx);
        })?;
        d.type_text("25").await?;
        for y in [289., 316., 342.] {
            d.click(976., bar + y).await?;
        }
        ensure!(
            d.read(|s, cx| s
                .tools
                .counts
                .form
                .as_ref()
                .and_then(|f| f.values(cx).ok())
                .is_some_and(|v| r.words.total(v) == 106))?,
            "Include headings, captions and notes"
        );
        d.shot("word-count-options")?;
        d.click(1318., bar + 379.).await?;
        let expected = Options {
            limit: Some(120),
            abstract_limit: Some(25),
            headings: true,
            captions: true,
            notes: true,
        };
        ensure!(
            d.read(|s, _| s.tools.counts.form.is_none()
                && s.tools.counts.options == expected
                && s.store
                    .get::<Options>(&format!("words:{}", s.root.display()))
                    == expected)?,
            "Save both limits"
        );
        d.motion(150., 400., None).await?;
        d.shot("word-count-limits")?;
        d.click(967., bar + 380.).await?;
        ensure!(
            d.read(|s, _| s.tools.counts.folded.len() == 1)?,
            "Fold Methods"
        );
        d.click(1012., bar + 410.).await?;
        ensure!(
            d.read(
                |s, cx| s.active_tab().is_some_and(|t| t.rel == "results.tex")
                    && s.active_editor().unwrap().read(cx).cursor_position().line == 0
            )?,
            "Jump to Results in included chapter"
        );
        d.click(967., bar + 380.).await?;
        d.click(1090., bar + 410.).await?;
        ensure!(
            d.read(|s, cx| s.active_tab().is_some_and(|t| t.rel == "main.tex")
                && s.active_editor().unwrap().read(cx).cursor_position().line == 27)?,
            "Jump to nested heading after unfolding"
        );
        d.click(1352., bar + 96.).await?;
        d.key("cmd-a").await?;
        d.type_text("80").await?;
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| s.tools.counts.form.is_none() && s.tools.counts.options == expected)?,
            "Cancel limit edit"
        );
        d.change(|s, w, cx| {
            s.settings.theme = "Dark".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
            s.settings.language = *Language::ALL.iter().find(|l| l.code == "vi").unwrap();
            s.save_settings(cx);
            s.tools.counts.options = Options {
                limit: Some(80),
                abstract_limit: Some(20),
                headings: true,
                ..Default::default()
            };
            cx.notify();
        })?;
        d.frame().await?;
        d.shot("word-count-vi")?;
        d.key("cmd-shift-p").await?;
        d.type_text("dem tu").await?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, _| s.dialog.is_none() && s.panel == Panel::Info)?,
            "Find Project Info by the localized word count command"
        );
        let ratio = d.change(|s, _, cx| {
            cx.notify();
            std::mem::replace(&mut s.settings.editor, 1.)
        })?;
        d.frame().await?;
        d.shot("word-count-narrow")?;
        d.change(|s, w, cx| s.toggle_count_options(w, cx))?;
        d.frame().await?;
        d.shot("word-count-narrow-form")?;
        d.key("escape").await?;
        d.change(|s, w, cx| {
            s.settings.editor = ratio;
            s.settings.theme = "Light".into();
            s.p(w).apply(w, cx);
            s.restyle(w, cx);
            s.settings.language = Language::default();
            s.save_settings(cx);
            s.show_panel(Panel::Pdf, cx);
            s.show_panel(Panel::Info, cx);
        })?;
        d.until("Reopen Project Info with project limits", |s, _| {
            s.metrics_ready() && s.tools.counts.options == expected
        })
        .await?;
        eprintln!(
            "✓ Word limits, validation, persistent project settings and compact Vietnamese layout"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{limit, number};

    #[test]
    fn limits_allow_blanks_and_positive_integers() {
        assert_eq!(limit("  "), Ok(None));
        assert_eq!(limit(" 1500 "), Ok(Some(1500)));
        assert_eq!(limit("1"), Ok(Some(1)));
        for bad in ["0", "-1", "12.5", "10k", "4294967296"] {
            assert!(limit(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn group_digits_without_breaking_across_lines() {
        for (value, expected) in [
            (0, "0"),
            (999, "999"),
            (1000, "1\u{202f}000"),
            (1234567, "1\u{202f}234\u{202f}567"),
        ] {
            assert_eq!(number(value), expected);
        }
    }
}
