mod access;
mod citations;
mod live;
mod problems;
mod words;

use super::*;
use similar::ChangeTag;
#[derive(Default)]
pub(super) struct Tools {
    live: live::Live,
    problems: problems::Problems,
    citations: citations::Status,
    access: access::Access,
    versions: Vec<history::Revision>,
    history_request: u64,
    pub(super) compare_request: u64,
    more_commits: bool,
    limit: usize,
    pub compare: Option<Comparison>,
    counts: words::Counts,
    metrics_scroll: ScrollHandle,
}
pub(super) enum Comparison {
    Git {
        id: String,
        page: Option<history::Page>,
    },
    Timeline(timeline::Preview),
}
impl Comparison {
    pub(super) fn git_page(&self) -> Option<&history::Page> {
        match self {
            Self::Git { page, .. } => page.as_ref(),
            Self::Timeline(_) => None,
        }
    }
}
impl Workspace {
    pub(super) fn show_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if self.panel == Panel::CitationHealth && panel != self.panel {
            self.tools.citations.close();
        }
        self.panel = panel;
        self.menu = None;
        if panel != Panel::Version {
            self.tools.compare = None;
        }
        self.refresh_project_tools(cx);
        cx.notify()
    }
    pub(super) fn refresh_project_tools(&mut self, cx: &mut Context<Self>) {
        match self.panel {
            Panel::Info => self.update_metrics(cx),
            Panel::CitationHealth => self.refresh_citations(cx),
            _ => {}
        }
    }
    pub(super) fn reload_history(&mut self, cx: &mut Context<Self>) {
        self.tools.history_request += 1;
        let request = self.tools.history_request;
        self.tools.limit = self.tools.limit.max(50);
        let limit = self.tools.limit;
        let root = self.root.clone();
        if !root.join(".git").exists() {
            self.tools.versions.clear();
            self.tools.more_commits = false;
            cx.notify();
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { history::list(&root, limit + 1) })
                .await;
            let _ = this.update(cx, |s, cx| {
                if s.tools.history_request != request {
                    return;
                }
                match result {
                    Ok(mut versions) => {
                        s.tools.more_commits = versions.len() > limit;
                        versions.truncate(limit);
                        s.tools.versions = versions;
                    }
                    Err(e) => {
                        s.tools.versions.clear();
                        s.tools.more_commits = false;
                        s.error(e, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn preview_restore(&mut self, id: &str, cx: &mut Context<Self>) {
        self.menu = None;
        if let Err(error) = self.ready_for_checkout() {
            self.error(error, cx);
            return;
        }
        let commit = id.to_owned();
        self.load_comparison(id, cx, move |root| {
            history::Diff::restore(root, commit).map(Some)
        });
    }
    pub(super) fn restore_version(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.ready_for_checkout()?;
        let plan = self
            .tools
            .compare
            .as_ref()
            .and_then(Comparison::git_page)
            .filter(|page| page.diff.id == id)
            .and_then(|page| page.diff.restore.as_ref())
            .context(tr!("history.preview_restore"))?;
        for path in plan.files.iter() {
            self.links.writable(&self.root, path)?;
        }
        let removed = plan.apply(&self.root)?;
        self.tools.compare = None;
        self.after_checkout(&removed, w, cx);
        self.reload_history(cx);
        self.msg(tr!("tools.restored"), false, cx);
        Ok(())
    }
    fn load_comparison(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
        load: impl FnOnce(&Path) -> Result<Option<history::Page>> + Send + 'static,
    ) {
        self.tools.compare_request += 1;
        let request = self.tools.compare_request;
        self.tools.compare = Some(Comparison::Git {
            id: id.into(),
            page: None,
        });
        self.chat.mode = ChatMode::Minimal;
        cx.notify();
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { load(&root) }).await;
            let _ = this.update(cx, |s, cx| {
                if s.tools.compare_request != request {
                    return;
                }
                let Some(Comparison::Git { page, .. }) = s.tools.compare.as_mut() else {
                    return;
                };
                match result {
                    Ok(Some(loaded)) => *page = Some(loaded),
                    Ok(None) => {
                        s.tools.compare = None;
                        s.msg(tr!("tools.empty"), false, cx);
                    }
                    Err(error) => {
                        s.tools.compare = None;
                        s.error(error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn comparison(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let view = self.tools.compare.as_ref().unwrap();
        if let Comparison::Timeline(view) = view {
            return self.timeline_preview(view, p, cx);
        }
        let Some(page) = view.git_page() else {
            return center()
                .size_full()
                .gap(px(12.))
                .child(label(tr!("tools.loading"), 13., 18.).text_color(p.secondary))
                .child(
                    button("cancel-git-diff")
                        .child(tr!("common.cancel"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.tools.compare = None;
                            cx.notify();
                        })),
                );
        };
        let info = &page.diff;
        let id = info.id.clone();
        let restoring = info.restore.is_some();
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
        let (tag_id, copy) = (id.clone(), id.clone());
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
                control(
                    "restore-version",
                    "rotate-ccw",
                    if restoring {
                        tr!("tools.apply")
                    } else {
                        tr!("history.restore_button")
                    },
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    if restoring {
                        s.modal(Dialog::Restore(id.clone()), w, cx)
                    } else {
                        s.preview_restore(&id, cx)
                    }
                })),
            )
            .child(control("tag-version", "tag", tr!("tools.tag")).on_click(
                cx.listener(move |s, _, w, cx| s.modal(Dialog::GitTag(tag_id.clone()), w, cx)),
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
            label(info.names[page.index].clone(), 13., 18.)
                .truncate()
                .flex_1(),
        );
        for (key, sym, shift) in [
            ("compare-prev", "chevron-left", -1),
            ("compare-next", "chevron-right", 1),
        ] {
            let next = (page.index as isize + shift).rem_euclid(info.names.len() as isize) as usize;
            let id = info.id.clone();
            let diff = info.clone();
            files = files.child(icon_btn(key, sym, p).size(px(24.)).on_click(cx.listener(
                move |s, _, _, cx| {
                    let diff = diff.clone();
                    s.load_comparison(&id, cx, move |root| diff.page(root, next).map(Some));
                },
            )));
        }
        files = files.child(label(
            format!("{} / {}", page.index + 1, info.names.len()),
            12.,
            16.,
        ));
        let mut lines = col()
            .id("changes")
            .flex_1()
            .overflow_scroll()
            .font_family(MONO);
        for (i, (tag, s)) in page.lines.iter().enumerate() {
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
    #[cfg(feature = "visual-tests")]
    pub(super) fn has_commit_history(&self) -> bool {
        !self.tools.versions.is_empty()
    }
    pub(super) fn history_popover(&self) -> bool {
        self.panel == Panel::Pdf
            && matches!(self.menu, Some((Popup::History | Popup::Version(_), _)))
    }

    pub(super) fn render_history(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let top = crate::menus::height() + 2. * FRAME_GAP + 46.;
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

    pub(super) fn version_list(
        &self,
        p: Palette,
        popover: Option<f32>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut list = col()
            .id("versions")
            .when_some(popover, |list, height| list.max_h(px(height - 78.)))
            .when(popover.is_none(), |list| list.flex_1().min_h_0())
            .overflow_y_scroll()
            .flex_shrink_0();
        if self.tools.versions.is_empty() {
            list = list.child(
                center()
                    .flex_col()
                    .h(px(84.))
                    .text_color(p.muted)
                    .child(self.timeline_shortcut(p, cx))
                    .child(
                        button("go-to-git")
                            .child(if self.root.join(".git").exists() {
                                tr!("tools.no_commits")
                            } else {
                                tr!("tools.setup")
                            })
                            .on_click(cx.listener(|s, _, w, cx| s.open_git_changes(w, cx))),
                    ),
            );
        }
        for (i, v) in self.tools.versions.iter().enumerate() {
            let date = crate::i18n::ago(v.when);
            let (id, context) = (v.id.clone(), v.id.clone());
            let revision = v.clone();
            let selected = matches!(&self.tools.compare, Some(Comparison::Git {id: active, ..}) if *active == id);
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
                            label(v.message.clone(), 13., 18.)
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .flex_1(),
                        )
                        .child(label(date, 12., 16.).text_color(p.muted).flex_shrink_0()),
                )
                .child(
                    label(format!("{} · {}", &v.id[..8], v.author), 12., 16.)
                        .truncate()
                        .text_color(p.muted),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                        s.menu(Popup::Version(context.clone()), e.position, cx)
                    }),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.menu = None;
                    if selected {
                        s.tools.compare = None;
                        cx.notify()
                    } else {
                        let revision = revision.clone();
                        s.load_comparison(&id, cx, move |root| {
                            history::Diff::commit(root, revision)
                        });
                    }
                }));
            if !v.tags.is_empty() {
                line = line.child(
                    row()
                        .gap(px(4.))
                        .child(icon("tag", 12.).text_color(p.secondary))
                        .child(
                            label(v.tags.join(", "), 12., 17.)
                                .text_color(p.secondary)
                                .truncate(),
                        ),
                );
            }
            list = list.child(line);
        }
        let more = self.tools.more_commits;
        let len = self.tools.versions.len();
        let count = label(
            format!("{len} {}", if len == 1 { "commit" } else { "commits" }),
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
                        .child(tr!("tools.more"))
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
                .when(!self.tools.versions.is_empty(), |el| el.child(footer));
        }
        col()
            .flex_1()
            .min_h_0()
            .p(px(12.))
            .gap(px(8.))
            .child(list)
            .when(!self.tools.versions.is_empty(), |v| v.child(footer))
    }

    fn metrics_view(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        col().flex_1().child(
            col()
                .id("metrics")
                .track_scroll(&self.tools.metrics_scroll)
                .w_full()
                .p(px(16.))
                .pt(px(24.))
                .overflow_y_scroll()
                .gap(px(16.))
                .child(label(tr!("tools.summary"), 20., 28.).flex_shrink_0())
                .child(self.summary_cards(width, p))
                .child(self.access_panel(width, p, cx)),
        )
    }
    pub(super) fn render_right(
        &mut self,
        p: Palette,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if self.panel == Panel::Pdf {
            return self.render_pdf(false, p, w, cx);
        }
        let width = self.right_width(w);
        let narrow = width < 320.;
        let mut bar = row()
            .w_full()
            .flex_shrink_0()
            .h(px(48.))
            .gap(px(6.))
            .when(narrow, |s| s.px(px(6.)).gap(px(2.)))
            .border_b_1()
            .border_color(p.border);
        let panels = [
            (Panel::Info, tr!("command.metrics")),
            (Panel::CitationHealth, tr!("command.citation_health")),
            (Panel::Version, tr!("tools.version")),
            (Panel::Log, tr!("tools.problems")),
        ];
        let compact = narrow
            || panels
                .iter()
                .map(|(_, label)| label_width(*label, UI_FONT_SIZE, w))
                .sum::<f32>()
                + 48.
                > width;
        for (i, (which, name)) in panels.into_iter().enumerate() {
            let selected = which == self.panel;
            let caption = match which {
                Panel::Info if compact => tr!("problems.info"),
                Panel::CitationHealth if compact => tr!("tools.citations"),
                _ => name,
            };
            bar = bar.child(
                center()
                    .id(("panel", i))
                    .role(Role::Tab)
                    .aria_label(name)
                    .aria_selected(selected)
                    .min_w_0()
                    .flex_auto()
                    .h(px(50.))
                    .border_b_2()
                    .border_color(transparent_black())
                    .text_color(p.secondary)
                    .cursor_pointer()
                    .when(selected, |s| s.text_color(p.text).border_color(p.text))
                    .child(
                        title(caption)
                            .text_center()
                            .truncate()
                            .when(compact, |s| s.text_size(px(12.))),
                    )
                    .when(compact || caption != name, |v| v.tooltip(tip(name)))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if which == Panel::Version {
                            v.open_collaboration(false, w, cx)
                        } else {
                            v.show_panel(which, cx)
                        }
                    })),
            );
        }
        let content = match self.panel {
            Panel::Info => self.metrics_view(width, p, cx),
            Panel::CitationHealth => self.health_panel(narrow, p, cx),
            Panel::Version => self.collaboration_panel(width, p, cx),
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
