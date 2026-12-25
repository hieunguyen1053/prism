mod citations;
mod live;

use super::*;
use chrono::{DateTime, Local};
use similar::{ChangeTag, TextDiff};
#[derive(Default)]
pub(super) struct Tools {
    live: live::Live,
    citations: citations::Status,
    versions: Vec<history::Snapshot>,
    loaded: usize,
    limit: usize,
    pub compare: Option<Comparison>,
    counts: [usize; 8],
}
pub(super) struct Comparison {
    id: String,
    title: String,
    names: Vec<String>,
    index: usize,
    lines: Vec<(ChangeTag, String)>,
}
fn summary(message: &str) -> String {
    match message.split_whitespace().next().unwrap_or_default() {
        "[auto]" => "Auto-save",
        "[manual]" | "[save]" => "Save",
        "[compile]" => "Compile",
        "[init]" => "Initial",
        "[agent]" if message.contains("Before") => "Before OpenAI",
        "[agent]" => "After OpenAI",
        "[restore]" => "Restore",
        _ => message,
    }
    .into()
}
impl Workspace {
    pub(super) fn show_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.panel = panel;
        self.menu = None;
        if panel != Panel::Version {
            self.tools.compare = None;
        }
        if panel == Panel::Version {
            self.reload_history(cx)
        }
        if panel == Panel::Info {
            self.refresh_citations(cx);
            self.update_metrics();
        }
        cx.notify()
    }
    pub(super) fn update_metrics(&mut self) {
        let mut parts = Vec::new();
        for f in self.files.iter().filter(|f| f.kind.is_text() && !f.large()) {
            if let Some(t) = self.tabs.iter().find(|t| t.rel == f.rel) {
                parts.push(t.syntax.text.clone());
            } else if let Ok(s) = project::read(&self.root, &f.rel) {
                parts.push(s);
            }
        }
        self.tools.counts = latex::metrics(&parts.join("\n\n"));
    }
    pub(super) fn reload_history(&mut self, cx: &mut Context<Self>) {
        self.tools.limit = self.tools.limit.max(50);
        match history::list(&self.root, self.tools.limit) {
            Ok(versions) => {
                self.tools.loaded = versions.len();
                self.tools.versions = history::linear(versions);
            }
            Err(e) => self.error(e, cx),
        }
        cx.notify()
    }
    pub(super) fn restore_version(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            !self.chat.busy(),
            "Finish the active chat before restoring a version."
        );
        self.save_all(cx)?;
        self.interrupt_build(cx);
        history::restore(&self.root, id)?;
        self.tools.compare = None;
        let active = self.active_tab().map(|t| t.rel.clone());
        let old = self.tabs.iter().map(|t| t.rel.clone()).collect::<Vec<_>>();
        self.tabs.clear();
        self.active = None;
        self.load_files(cx);
        for rel in old.into_iter().chain(active) {
            if self.root.join(&rel).is_file() {
                self.open_tab(rel, w, cx)
            }
        }
        if self.active.is_none()
            && let Some(rel) = project::initial(&self.files)
        {
            self.open_tab(rel, w, cx)
        }
        self.reload_history(cx);
        self.compile(false, w, cx);
        self.msg("Version restored", false, cx);
        Ok(())
    }
    fn compare(&mut self, id: &str, index: usize, cx: &mut Context<Self>) -> Result<()> {
        let Some(i) = self.tools.versions.iter().position(|v| v.id == id) else {
            return Ok(());
        };
        let Some(parent) = self.tools.versions.get(i + 1) else {
            return Ok(());
        };
        let title = self.tools.versions[i]
            .message
            .split_once("] ")
            .map(|p| p.1)
            .unwrap_or("Version")
            .to_owned();
        let names = history::differences(&self.root, &parent.id, Some(id))?;
        if names.is_empty() {
            self.msg("No differences", false, cx);
            return Ok(());
        }
        let index = index.min(names.len() - 1);
        let file = &names[index];
        let before = history::content(&self.root, &parent.id, file)?.unwrap_or_default();
        let current = history::content(&self.root, id, file)?.unwrap_or_default();
        let mut lines = Vec::new();
        if let (Ok(a), Ok(b)) = (std::str::from_utf8(&before), std::str::from_utf8(&current)) {
            for c in TextDiff::from_lines(a, b).iter_all_changes() {
                lines.push((c.tag(), c.value().trim_end_matches('\n').to_string()));
            }
        } else {
            lines.push((
                ChangeTag::Equal,
                format!("Binary file · {} → {} bytes", before.len(), current.len()),
            ));
        }
        self.tools.compare = Some(Comparison {
            id: id.into(),
            title,
            names,
            index,
            lines,
        });
        self.chat.mode = ChatMode::Minimal;
        cx.notify();
        Ok(())
    }
    pub(super) fn comparison(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let info = self.tools.compare.as_ref().unwrap();
        let id = info.id.clone();
        let mut bar = row()
            .flex_shrink_0()
            .h(px(38.))
            .px(px(12.))
            .gap(px(4.))
            .border_b_1()
            .border_color(p.border)
            .child(icon("rotate-ccw-clock", 14.).text_color(p.muted))
            .child(
                label(format!("{} · {}", info.title, &info.id[..7]), 12., 16.)
                    .truncate()
                    .text_color(p.secondary)
                    .flex_1(),
            );
        let (label_id, copy) = (id.clone(), id.clone());
        let control = move |key, icon_name: &str, name: &'static str| {
            button(key)
                .h(px(24.))
                .px(px(8.))
                .gap(px(4.))
                .text_size(px(12.))
                .child(icon(icon_name, 12.))
                .when(self.editor_width > 488., |s| s.child(name))
                .tooltip(name)
        };
        bar = bar
            .child(
                control("restore-version", "rotate-ccw", "Restore").on_click(
                    cx.listener(move |s, _, w, cx| s.modal(Dialog::Restore(id.clone()), w, cx)),
                ),
            )
            .child(control("label-version", "tag", "Label").on_click(
                cx.listener(move |s, _, w, cx| s.modal(Dialog::Label(label_id.clone()), w, cx)),
            ))
            .child(
                control("copy-version", "copy", "SHA").on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))
                }),
            )
            .child(div().h(px(16.)).w(px(1.)).bg(p.border))
            .child(
                icon_btn("back-compare", "x", p)
                    .size(px(24.))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.tools.compare = None;
                        cx.notify()
                    })),
            );
        let mut files = row().w_full().px(px(12.)).h(px(33.)).gap(px(4.)).child(
            label(info.names[info.index].clone(), 13., 18.)
                .truncate()
                .flex_1(),
        );
        for (key, sym, shift) in [
            ("compare-prev", "chevron-left", -1),
            ("compare-next", "chevron-right", 1),
        ] {
            let next = (info.index as isize + shift).rem_euclid(info.names.len() as isize) as usize;
            let id = info.id.clone();
            files = files.child(icon_btn(key, sym, p).size(px(24.)).on_click(cx.listener(
                move |s, _, _, cx| {
                    if let Err(e) = s.compare(&id, next, cx) {
                        s.error(e, cx)
                    }
                },
            )));
        }
        files = files.child(label(
            format!("{} / {}", info.index + 1, info.names.len()),
            12.,
            16.,
        ));
        let mut lines = col()
            .id("changes")
            .flex_1()
            .overflow_scroll()
            .font_family(MONO);
        for (i, (tag, s)) in info.lines.iter().enumerate() {
            let (prefix, bg) = match tag {
                ChangeTag::Insert => ("+", rgba(0x22c55e28)),
                ChangeTag::Delete => ("-", rgba(0xef444428)),
                _ => (" ", rgba(0x00000000)),
            };
            lines = lines.child(
                row()
                    .px(px(8.))
                    .gap(px(12.))
                    .bg(bg)
                    .flex_shrink_0()
                    .items_start()
                    .child(label(format!("{:>3} {prefix}", i + 1), 12., 20.).text_color(p.muted))
                    .child(label(s.clone(), 13., 20.).flex_1()),
            );
        }
        col().size_full().child(bar).child(files).child(lines)
    }
    pub(super) fn history_popover(&self) -> bool {
        self.panel == Panel::Pdf
            && matches!(self.menu, Some((Popup::History | Popup::Version(_), _)))
    }

    pub(super) fn render_history(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let top = 2. * FRAME_GAP + 46.;
        let right = 2. * FRAME_GAP + 8.;
        let height = (f32::from(w.viewport_size().height) - top - 18.).clamp(120., 512.);
        col()
            .absolute()
            .occlude()
            .top(px(top))
            .right(px(right))
            .w(px(
                (f32::from(w.viewport_size().width) - right - 8.).min(384.)
            ))
            .bg(p.card)
            .text_color(p.text)
            .rounded(px(14.))
            .border_1()
            .border_color(p.border)
            .shadow(panel_shadows().to_vec())
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                if matches!(s.menu, Some((Popup::History, _))) {
                    s.menu = None;
                    cx.notify();
                }
            }))
            .child(self.version_list(p, Some(height), cx))
    }

    fn version_list(&self, p: Palette, popover: Option<f32>, cx: &mut Context<Self>) -> Div {
        let mut list = col()
            .id("versions")
            .max_h(px(popover.map_or(320., |h| h - 78.)))
            .overflow_y_scroll()
            .flex_shrink_0();
        if self.tools.versions.is_empty() {
            list = list.child(
                center()
                    .h(px(72.))
                    .text_color(p.muted)
                    .child("No versions yet"),
            );
        }
        for (i, v) in self.tools.versions.iter().enumerate() {
            let delta = chrono::Utc::now().timestamp() - v.when;
            let date = match delta {
                ..60 => "Just now".into(),
                60..3600 => format!("{}m ago", delta / 60),
                3600..86400 => format!("{}h ago", delta / 3600),
                86400..604800 => format!("{}d ago", delta / 86400),
                _ => DateTime::from_timestamp(v.when, 0)
                    .map(|d| d.with_timezone(&Local).format("%b %-d").to_string())
                    .unwrap_or_default(),
            };
            let (id, context) = (v.id.clone(), v.id.clone());
            let selected = self.tools.compare.as_ref().is_some_and(|d| d.id == id);
            let badge = match v.message.split_whitespace().next() {
                Some("[manual]") | Some("[save]") => Some(0x2563eb),
                Some("[compile]") => Some(0x16a34a),
                Some("[restore]") => Some(0xd97706),
                Some("[agent]") => Some(0x7c3aed),
                _ => None,
            };
            let mut line = col()
                .id(("version", i))
                .group("version")
                .cursor_pointer()
                .px(px(10.))
                .py(px(8.))
                .gap(px(2.))
                .min_h(px(39.))
                .justify_center()
                .flex_shrink_0()
                .hover(move |s| s.bg(p.hover))
                .when(selected, |s| s.bg(p.active))
                .child(
                    row()
                        .gap(px(4.))
                        .child(
                            label(summary(&v.message), 12., 15.)
                                .px(px(6.))
                                .py(px(2.))
                                .font_weight(FontWeight::MEDIUM)
                                .rounded(px(4.))
                                .truncate()
                                .text_color(badge.map(|v| Hsla::from(rgb(v))).unwrap_or(p.muted))
                                .bg(badge
                                    .map(|v| Hsla::from(rgb(v)).opacity(0.15))
                                    .unwrap_or(p.hover)),
                        )
                        .child(label(date, 12., 16.).text_color(p.muted).flex_shrink_0()),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                        s.menu(Popup::Version(context.clone()), e.position, cx)
                    }),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    if selected {
                        s.tools.compare = None;
                        cx.notify()
                    } else if let Err(e) = s.compare(&id, 0, cx) {
                        s.error(e, cx)
                    }
                }));
            if !v.labels.is_empty() {
                let mut labels = row().flex_wrap().gap(px(2.));
                for (j, name) in v.labels.iter().enumerate() {
                    let tag = name.clone();
                    let id = v.id.clone();
                    labels = labels.child(
                        button(("label", i * 1000 + j))
                            .rounded(px(5.))
                            .gap(px(2.))
                            .px(px(6.))
                            .text_size(px(12.))
                            .h(px(20.))
                            .bg(rgba(0xf59e0b26))
                            .text_color(rgb(0xd97706))
                            .child(icon("tag", 9.))
                            .child(name.clone())
                            .child(
                                center()
                                    .child(icon("x", 9.))
                                    .opacity(0.)
                                    .group_hover("version", |s| s.opacity(1.)),
                            )
                            .tooltip(format!("Remove label {name}"))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                if let Err(e) = history::label(&s.root, &id, &tag, true) {
                                    s.error(e, cx)
                                }
                                s.reload_history(cx)
                            })),
                    );
                }
                line = line.child(labels);
            }
            if !v.changed.is_empty() {
                line = line.child(
                    label(
                        v.changed
                            .iter()
                            .map(|f| basename(f))
                            .collect::<Vec<_>>()
                            .join(", "),
                        12.,
                        16.,
                    )
                    .truncate()
                    .text_color(p.muted),
                );
            }
            list = list.child(line);
        }
        let more = self.tools.loaded > 0 && self.tools.loaded == self.tools.limit;
        let count = label(
            format!(
                "Showing {} of {} versions",
                self.tools.versions.len(),
                self.tools.loaded
            ),
            12.,
            16.,
        )
        .text_color(p.nav);
        let footer = row()
            .border_t_1()
            .border_color(p.border)
            .px(px(16.))
            .h(px(41.))
            .flex_shrink_0()
            .child(count)
            .when(more, |s| {
                s.child(spacer()).child(
                    button("load-more")
                        .text_size(px(12.))
                        .child("Load more")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.tools.limit += 50;
                            s.reload_history(cx)
                        })),
                )
            });
        if popover.is_some() {
            return col()
                .child(
                    row()
                        .gap(px(8.))
                        .h(px(37.))
                        .px(px(12.))
                        .border_b_1()
                        .border_color(p.border)
                        .child(icon("rotate-ccw-clock", 16.))
                        .child(title("History")),
                )
                .child(list)
                .when(self.tools.loaded > 0, |el| el.child(footer));
        }
        col()
            .px(px(16.))
            .pt(px(24.))
            .gap(px(16.))
            .child(
                row().gap(px(6.)).child(label("Versions", 20., 28.)).child(
                    icon_btn("ver-info", "info", p)
                        .size(px(20.))
                        .tooltip("Versions are created when you save or restore the project."),
                ),
            )
            .child(
                col()
                    .overflow_hidden()
                    .bg(p.code)
                    .rounded(px(16.))
                    .border_1()
                    .border_color(p.border)
                    .child(list)
                    .child(footer),
            )
    }

    fn issues(&self) -> Vec<compiler::Diagnostic> {
        let mut list = self
            .build
            .report
            .as_ref()
            .map(|r| r.issues.clone())
            .unwrap_or_else(|| {
                compiler::diagnostics(&self.build.logs, &self.build.root, &self.files)
            });
        for t in &self.tabs {
            for item in &t.syntax.problems {
                list.push(compiler::Diagnostic {
                    file: Some(t.rel.clone()),
                    line: Some(item.line),
                    severity: "error",
                    message: format!("{}:{}: {}", t.rel, item.line, item.message),
                    context: String::new(),
                });
            }
        }
        for f in &self.tools.live.items {
            let item = &f.problem;
            list.push(compiler::Diagnostic {
                file: Some(f.path.clone()),
                line: Some(item.line),
                severity: f.severity,
                message: format!("{}:{}: {}", f.path, item.line, item.message),
                context: "Code Check".into(),
            });
        }
        list
    }
    pub(super) fn fix_build(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let issues = self
            .issues()
            .into_iter()
            .map(|d| d.message)
            .collect::<Vec<_>>()
            .join("\n");
        self.prompt(&format!("Review the project logs and fix the warnings and errors. Keep changes minimal and explain what changed.\n\nRelevant logs\n{issues}"),w,cx)
    }
    fn log_view(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let issues = self.issues();
        let mut list = col()
            .id("warning-list")
            .m(px(12.))
            .rounded(px(16.))
            .bg(p.code)
            .border_1()
            .border_color(p.border)
            .overflow_y_scroll()
            .child(
                row()
                    .px(px(12.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        label(format!("{} findings", issues.len()), 12., 16.)
                            .text_color(p.nav)
                            .flex_1(),
                    )
                    .child(
                        button("fix-all")
                            .bg(p.btn)
                            .text_color(p.btn_text)
                            .h(px(28.))
                            .px(px(12.))
                            .text_size(px(12.))
                            .child("Fix all with AI")
                            .on_click(cx.listener(|s, _, w, cx| s.fix_build(w, cx))),
                    ),
            );
        if issues.is_empty() {
            list = list.child(
                center()
                    .py(px(24.))
                    .child(label("No warnings or errors", 12., 16.).text_color(p.nav)),
            );
        }
        for (i, issue) in issues.into_iter().enumerate() {
            let msg = issue.message;
            let text = msg.clone();
            let severity = match issue.severity {
                "info" => 0x0284c7,
                "warning" => 0xd97706,
                _ => 0xdc2626,
            };
            let loc = issue
                .file
                .or_else(|| (!self.build.root.is_empty()).then(|| self.build.root.clone()))
                .zip(issue.line);
            list = list.child(
                row()
                    .id(("log", i))
                    .px(px(12.))
                    .py(px(8.))
                    .gap(px(8.))
                    .flex_shrink_0()
                    .child(icon("triangle-alert", 14.).text_color(rgb(severity)))
                    .child(
                        col()
                            .flex_1()
                            .gap(px(2.))
                            .child(label(text.clone(), 12., 16.).truncate())
                            .child(label(issue.severity, 11., 16.).text_color(p.muted)),
                    )
                    .tooltip(tip(text))
                    .child(
                        button(("fix", i))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.hover)
                            .h(px(28.))
                            .px(px(12.))
                            .text_size(px(12.))
                            .child("Fix with AI")
                            .on_click(cx.listener(move |v, _, w, cx| {
                                cx.stop_propagation();
                                v.prompt(&format!("{msg}\n\nFix this LaTeX problem."), w, cx)
                            })),
                    )
                    .when_some(loc, |s, (file, n)| {
                        s.cursor_pointer()
                            .on_click(cx.listener(move |v, _, w, cx| v.jump(&file, n, w, cx)))
                    }),
            );
        }
        col().size_full().child(list)
    }
    fn metrics_view(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut cards = col().gap(px(8.)).w_full().flex_shrink_0();
        for (titles, values) in latex::METRICS.chunks(3).zip(self.tools.counts.chunks(3)) {
            let mut line = row().items_stretch().gap(px(8.)).w_full().flex_shrink_0();
            for (name, value) in titles.iter().zip(values) {
                line = line.child(
                    col()
                        .flex_1()
                        .bg(p.code)
                        .min_h(px(114.))
                        .rounded(px(8.))
                        .p(px(20.))
                        .border_1()
                        .border_color(p.border)
                        .gap(px(12.))
                        .font_weight(FontWeight::LIGHT)
                        .child(label(*name, 12., 16.).text_color(p.nav).w_full())
                        .child(label(value.to_string(), 20., 28.)),
                );
            }
            for _ in titles.len()..3 {
                line = line.child(
                    col()
                        .flex_1()
                        .p(px(20.))
                        .border_1()
                        .border_color(transparent_black()),
                );
            }
            cards = cards.child(line);
        }
        col().flex_1().child(
            col()
                .id("metrics")
                .p(px(16.))
                .pt(px(24.))
                .overflow_y_scroll()
                .gap(px(16.))
                .child(self.health_panel(p, cx))
                .child(label("Summary", 20., 28.))
                .child(cards),
        )
    }
    pub(super) fn render_right(
        &mut self,
        p: Palette,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if self.panel == Panel::Git {
            return self.collaboration_panel(p, cx);
        }
        if self.panel == Panel::Pdf {
            return self.render_pdf(false, p, w, cx);
        }
        let mut bar = row()
            .w_full()
            .flex_shrink_0()
            .h(px(48.))
            .gap(px(6.))
            .border_b_1()
            .border_color(p.border);
        for (i, (which, name)) in [
            (Panel::Info, "Project Info"),
            (Panel::Version, "Version"),
            (Panel::Log, "Log"),
        ]
        .into_iter()
        .enumerate()
        {
            let selected = which == self.panel;
            bar = bar.child(
                center()
                    .id(("panel", i))
                    .flex_1()
                    .h(px(50.))
                    .border_b_2()
                    .border_color(transparent_black())
                    .text_color(p.secondary)
                    .cursor_pointer()
                    .when(selected, |s| s.text_color(p.text).border_color(p.text))
                    .child(title(name))
                    .on_click(cx.listener(move |v, _, _, cx| v.show_panel(which, cx))),
            );
        }
        let content = match self.panel {
            Panel::Info => self.metrics_view(p, cx),
            Panel::Version => self.version_list(p, None, cx),
            Panel::Log => self.log_view(p, cx),
            _ => unreachable!(),
        };
        col()
            .size_full()
            .bg(p.right_panel)
            .text_color(p.text)
            .child(bar)
            .child(content)
    }
}
