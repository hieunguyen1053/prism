use super::*;
use chrono::Days;

impl Workspace {
    pub(in crate::workspace) fn history_layout(
        &self,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = self.versions.as_ref().unwrap();
        let narrow = width < 1000.;
        let project = self
            .root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        // The native macOS titlebar is transparent. Keep the window controls
        // clear even though they are absent in GPUI's offscreen renderer.
        let controls = if cfg!(target_os = "macos") { 76. } else { 0. };
        let head = row()
            .w_full()
            .h(px(48.))
            .flex_shrink_0()
            .px(px(12.))
            .bg(p.side)
            .border_b_1()
            .border_color(p.border)
            .child(
                row()
                    .w(px(180. + controls))
                    .pl(px(controls))
                    .flex_shrink_0()
                    .child(
                        button("back-editor")
                            .child(icon("arrow-left", 15.))
                            .child(tr!("version.back"))
                            .h(px(32.))
                            .px(px(13.))
                            .border_1()
                            .border_color(p.border_heavy)
                            .disabled(state.restoring)
                            .on_click(cx.listener(|s, _, w, cx| s.back_to_editor(w, cx))),
                    ),
            )
            .child(
                drag_area()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(title(project).truncate()),
            )
            .child(
                row()
                    .w(px(180. + controls))
                    .flex_shrink_0()
                    .justify_end()
                    .child(label(tr!("git.history"), 13., 18.).text_color(p.secondary))
                    .child(
                        icon_btn("version-settings", "settings", p)
                            .tooltip(tr!("history.settings"))
                            .disabled(state.restoring)
                            .on_click(cx.listener(|s, _, w, cx| s.open_history_settings(w, cx))),
                    )
                    .child(
                        icon_btn("history-refresh", "refresh-cw", p)
                            .tooltip(tr!("version.refresh"))
                            .disabled(state.restoring || state.loading)
                            .on_click(cx.listener(|s, _, _, cx| s.load_project_history(None, cx))),
                    ),
            );
        let base = col().flex_1().size_full().bg(p.code).child(head);
        if state.loading || state.items.is_empty() {
            let message = state.error.clone().unwrap_or_else(|| {
                if state.loading {
                    tr!("version.loading").into()
                } else {
                    tr!("version.disabled").into()
                }
            });
            return base.child(
                center().flex_1().child(
                    label(message, 14., 20.)
                        .text_color(p.secondary)
                        .max_w(px(416.))
                        .whitespace_normal(),
                ),
            );
        }
        let mut body = row()
            .relative()
            .flex_1()
            .w_full()
            .min_h_0()
            .items_stretch()
            .when(!narrow, |r| r.child(self.version_files(state, p, cx)))
            .child(self.version_preview(state, narrow, p, cx))
            .child(self.version_sidebar(state, p, cx));
        if narrow && state.drawer {
            body = body.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(rgba(0x00000030))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|s, _, _, cx| {
                            if let Some(v) = &mut s.versions {
                                v.drawer = false;
                            }
                            cx.notify();
                        }),
                    )
                    .child(
                        self.version_files(state, p, cx)
                            .h_full()
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                    ),
            );
        }
        base.child(body)
    }

    fn version_sidebar(&self, state: &State, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut tabs = row().w_full().rounded_full().bg(p.hover).p(px(3.));
        for (labels, name) in [(false, tr!("version.all")), (true, tr!("version.labels"))] {
            let active = state.labels == labels;
            tabs = tabs.child(
                center()
                    .id(("version-filter", labels as usize))
                    .h(px(30.))
                    .rounded_full()
                    .cursor_pointer()
                    .flex_1()
                    .when(active, |b| b.bg(p.btn).text_color(p.btn_text))
                    .when(!active, |b| {
                        b.text_color(p.secondary).hover(move |b| b.bg(p.hover))
                    })
                    .child(title(name))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let Some(v) = s.versions.as_mut() else {
                            return;
                        };
                        v.labels = labels;
                        v.scroll.set_offset(point(px(0.), px(0.)));
                        if let Some(index) = v.first_label_if_hidden() {
                            s.select_version(index, cx);
                        }
                        cx.notify()
                    })),
            );
        }
        let mut sidebar = col()
            .w(px(300.))
            .flex_shrink_0()
            .border_l_1()
            .border_color(p.border)
            .child(div().p(px(12.)).child(tabs));
        if let Some(error) = &state.error {
            sidebar = sidebar.child(
                label(error.clone(), 12., 18.)
                    .px(px(16.))
                    .pb(px(8.))
                    .whitespace_normal()
                    .text_color(rgb(if p.dark { 0xfca5a5 } else { 0xb4232b })),
            );
        }
        if !self.settings.local_history.enabled || state.error.is_some() {
            sidebar = sidebar.child(
                label(tr!("version.paused"), 12., 18.)
                    .px(px(16.))
                    .text_color(p.secondary),
            );
        }
        if state.choosing {
            sidebar = sidebar.child(
                row()
                    .px(px(16.))
                    .bg(p.active)
                    .h(px(38.))
                    .child(label(tr!("version.select"), 13., 18.).flex_1())
                    .child(
                        icon_btn("cancel-compare", "x", p)
                            .tooltip(tr!("version.cancel"))
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(v) = &mut s.versions {
                                    v.choosing = false;
                                }
                                cx.notify()
                            })),
                    ),
            );
        }
        let mut list = col()
            .id("history-versions")
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&state.scroll);
        let today = Local::now().date_naive();
        let mut previous = None;
        for (i, item) in state
            .items
            .iter()
            .enumerate()
            .filter(|(i, _)| state.visible(*i))
        {
            let date = DateTime::from_timestamp_millis(item.when)
                .unwrap_or_default()
                .with_timezone(&Local);
            let day = date.date_naive();
            let current = i == 0 && self.settings.local_history.enabled && state.error.is_none();
            let mut group = col().w_full().flex_shrink_0();
            if previous != Some(day) {
                let header = if today == day {
                    tr!("version.today").into()
                } else if today.checked_sub_days(Days::new(1)) == Some(day) {
                    tr!("version.yesterday").into()
                } else {
                    crate::i18n::date(date, true)
                };
                group = group.child(
                    label(header, 13., 18.)
                        .text_color(p.secondary)
                        .px(px(16.))
                        .pt(px(10.))
                        .pb(px(6.)),
                );
                previous = Some(day);
            }
            let active = i == state.selected || state.compare == Some(i);
            let caption = if current {
                tr!("version.current").into()
            } else {
                let same_minute =
                    |other: &Version| other.when.div_euclid(60_000) == item.when.div_euclid(60_000);
                let detailed = state.items.get(i + 1).is_some_and(same_minute)
                    || i > 0 && same_minute(&state.items[i - 1]);
                crate::i18n::time(date, detailed)
            };
            let info = state.summaries[i].caption();
            let mut line = col()
                .w_full()
                .px(px(13.))
                .py(px(10.))
                .gap(px(4.))
                .border_l(px(3.))
                .border_color(if active { p.focus } else { transparent_black() })
                .when(active, |l| {
                    l.bg(p.focus.opacity(if p.dark { 0.15 } else { 0.10 }))
                })
                .child(
                    row()
                        .w_full()
                        .gap(px(3.))
                        .child(
                            button(("snapshot", i))
                                .h(px(27.))
                                .flex_1()
                                .px_0()
                                .child(title(caption).flex_1().text_left())
                                .tooltip(stamp(item))
                                .on_click(cx.listener(move |s, _, _, cx| s.select_version(i, cx))),
                        )
                        .child(
                            icon_btn(("snapshot-compare", i), "arrow-left-right", p)
                                .size(px(26.))
                                .tooltip(tr!("version.compare"))
                                .on_click(cx.listener(move |s, _, _, cx| s.begin_compare(i, cx))),
                        )
                        .child(
                            icon_btn(("snapshot-menu", i), "ellipsis-vertical", p)
                                .size(px(26.))
                                .tooltip(tr!("version.actions"))
                                .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
                                    s.menu(Popup::Snapshot(i), e.position(), cx)
                                })),
                        ),
                );
            let mut details = col()
                .id(("snapshot-details", i))
                .w_full()
                .gap(px(4.))
                .cursor_pointer()
                .on_click(cx.listener(move |s, _, _, cx| s.select_version(i, cx)));
            for name in &item.labels {
                details = details.child(
                    row()
                        .gap(px(6.))
                        .child(icon("tag", 13.).text_color(p.focus))
                        .child(title(name.clone()).flex_1().truncate()),
                );
            }
            details = details
                .child(
                    label(info, 13., 19.)
                        .text_color(p.secondary)
                        .truncate()
                        .text_ellipsis_middle(),
                )
                .child(
                    row()
                        .gap(px(6.))
                        .child(div().size(px(7.)).rounded(px(2.)).bg(p.focus))
                        .child(
                            label(
                                match item.source.as_str() {
                                    "You" => tr!("history.you"),
                                    "Prism Assistant" => tr!("history.ai"),
                                    "Bibliography" => tr!("history.bib"),
                                    "Before restore" => tr!("history.source_before_restore"),
                                    "Restored" => tr!("version.restored"),
                                    source => source,
                                }
                                .to_owned(),
                                12.,
                                18.,
                            )
                            .text_color(p.secondary),
                        )
                        .when(item.omitted() > 0, |r| {
                            r.child(
                                label(tr!("version.skipped", count = item.omitted()), 12., 18.)
                                    .text_color(p.muted),
                            )
                        }),
                );
            line = line.child(details);
            list = list.child(
                group.child(
                    div()
                        .id(("version-row", i))
                        .hover(move |d| d.bg(p.hover))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                                s.menu(Popup::Snapshot(i), e.position, cx)
                            }),
                        )
                        .child(line),
                ),
            );
        }
        if previous.is_none() {
            list = list.child(
                label(tr!("version.no_labels"), 13., 20.)
                    .text_color(p.secondary)
                    .p(px(16.))
                    .whitespace_normal(),
            );
        }
        sidebar.child(list)
    }

    fn version_files(&self, state: &State, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut list = col()
            .id("snapshot-files")
            .overflow_y_scroll()
            .w_full()
            .flex_1()
            .py(px(8.))
            .px(px(6.));
        let (version, other) = state.selection().unwrap();
        let prev = other.or_else(|| state.items.get(state.selected + 1));
        let files = &version.files;
        let mut folders = HashSet::new();
        for (n, path) in snapshots::paths(files, prev.map_or(files, |v| &v.files))
            .into_iter()
            .enumerate()
        {
            let mut prefix = String::new();
            let mut visible = true;
            let mut depth = 0;
            for folder in path.split('/').take(path.matches('/').count()) {
                if !prefix.is_empty() {
                    prefix.push('/');
                }
                prefix.push_str(folder);
                let folded = state.folded.contains(&prefix);
                if folders.insert(prefix.clone()) {
                    let key = prefix.clone();
                    list = list.child(
                        row()
                            .id(("snapshot-folder", folders.len()))
                            .h(px(32.))
                            .flex_shrink_0()
                            .pl(px(6. + depth as f32 * 12.))
                            .gap(px(6.))
                            .cursor_pointer()
                            .rounded(px(6.))
                            .hover(move |r| r.bg(p.hover))
                            .child(icon(
                                if folded {
                                    "chevron-right"
                                } else {
                                    "chevron-down"
                                },
                                13.,
                            ))
                            .child(label(folder.to_string(), 13., 18.).truncate())
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(v) = &mut s.versions
                                    && !v.folded.remove(&key)
                                {
                                    v.folded.insert(key.clone());
                                }
                                cx.notify()
                            })),
                    );
                }
                if folded {
                    visible = false;
                    break;
                }
                depth += 1;
            }
            if !visible {
                continue;
            }
            let removed = !files.contains_key(&path);
            let mark = if removed {
                tr!("version.removed_file")
            } else if let Some(old) = prev {
                match old.files.get(&path) {
                    None => tr!("version.added"),
                    Some(hash) if Some(hash) != files.get(&path) => tr!("activity.edited"),
                    _ => "",
                }
            } else {
                ""
            };
            let symbol = match Kind::from_name(&path) {
                Some(Kind::Image) => "image",
                Some(Kind::Pdf) => "file",
                _ => "file-text",
            };
            list = list.child(
                row()
                    .id(("version-file", n))
                    .w_full()
                    .flex_shrink_0()
                    .h(px(33.))
                    .gap(px(6.))
                    .pl(px(8. + depth as f32 * 12.))
                    .pr(px(6.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .hover(move |r| r.bg(p.hover))
                    .when(path == state.file, |r| r.bg(p.focus.opacity(0.15)))
                    .child(icon(symbol, 15.).text_color(p.secondary))
                    .child(
                        label(basename(&path).to_string(), 13., 18.)
                            .flex_1()
                            .truncate()
                            .text_ellipsis_middle()
                            .when(removed, |l| l.line_through().text_color(p.secondary)),
                    )
                    .when(!mark.is_empty(), |r| {
                        r.child(
                            label(mark, 11., 17.)
                                .px(px(5.))
                                .rounded(px(4.))
                                .bg(p.hover)
                                .text_color(p.secondary),
                        )
                    })
                    .tooltip(tip(path.clone()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(v) = &mut s.versions {
                            if removed && v.compare.is_none() {
                                v.selected += 1;
                            }
                            v.file = path.clone();
                            v.drawer = false;
                            s.load_history_file(cx);
                        }
                    })),
            );
        }
        col()
            .w(px(220.))
            .flex_shrink_0()
            .border_r_1()
            .border_color(p.border)
            .bg(p.side)
            .child(list)
    }

    fn version_preview(
        &self,
        state: &State,
        narrow: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let (version, other) = state.selection().unwrap();
        let index = state.selected;
        let recording = self.settings.local_history.enabled && state.error.is_none();
        let selected = state.title(index, recording);
        let text = if let Some(old) = state.compare {
            let previous = state.title(old, recording);
            if previous == selected {
                format!("{} → {}", stamp(&state.items[old]), stamp(version))
            } else {
                format!("{previous} → {selected}")
            }
        } else {
            tr!("version.viewing", stamp = selected)
        };
        let file = state.file.clone();
        let bar = row()
            .h(px(44.))
            .px(px(12.))
            .gap(px(10.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.border)
            .when(narrow, |r| {
                r.child(
                    icon_btn("version-drawer", "folder", p)
                        .tooltip(tr!("command.files"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(v) = &mut s.versions {
                                v.drawer = true;
                            }
                            cx.notify()
                        })),
                )
            })
            .child(
                div()
                    .id("version-range")
                    .flex_1()
                    .min_w_0()
                    .tooltip(tip(if let Some(old) = other {
                        format!("{} → {}", stamp(old), stamp(version))
                    } else {
                        stamp(version)
                    }))
                    .child(label(text, 13., 18.).truncate().text_ellipsis_middle()),
            )
            .when(other.is_some(), |r| {
                r.child(
                    icon_btn("stop-comparing", "x", p)
                        .tooltip(tr!("version.end"))
                        .on_click(cx.listener(move |s, _, _, cx| s.select_version(index, cx))),
                )
            })
            .when_some(
                match &state.page {
                    Some(Page::Source(_, _, count)) if other.is_some() => Some(*count),
                    _ => None,
                },
                |r, count| {
                    r.child(
                        label(crate::i18n::count("noun.changes", count), 12., 18.)
                            .text_color(p.secondary),
                    )
                },
            )
            .when(
                other.is_none() && version.files.contains_key(&file) && (index != 0 || !recording),
                |r| {
                    r.child(
                        button("restore-one")
                            .disabled(state.page.is_none())
                            .child(tr!("version.restore_file"))
                            .h(px(30.))
                            .px(px(12.))
                            .border_1()
                            .border_color(p.border_heavy)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.preview_snapshot_restore(index, Some(file.clone()), cx)
                            })),
                    )
                },
            );
        let body = col().flex_1().min_w_0().overflow_hidden().child(bar).child(
            label(state.file.clone(), 12., 18.)
                .text_color(p.muted)
                .px(px(14.))
                .py(px(6.))
                .truncate()
                .text_ellipsis_middle(),
        );
        match &state.page {
            None => body.child(
                center()
                    .flex_1()
                    .child(tr!("version.loading_file"))
                    .text_color(p.secondary),
            ),
            Some(Page::Message(msg)) => body.child(
                label(msg.clone(), 13., 20.)
                    .p(px(16.))
                    .whitespace_normal()
                    .text_color(p.secondary),
            ),
            Some(Page::Source(lines, scroll, _)) => {
                if lines.is_empty() {
                    return body.child(
                        center()
                            .flex_1()
                            .child(tr!("chat.empty_file"))
                            .text_color(p.muted),
                    );
                }
                let lines = lines.clone();
                body.child(
                    spacer().child(
                        list(scroll.clone(), move |i, _, _| {
                            assistant::preview_line(&lines[i], p).into_any_element()
                        })
                        .size_full(),
                    ),
                )
            }
            Some(Page::Pictures(images)) => {
                let mut pictures = row()
                    .flex_1()
                    .min_h_0()
                    .p(px(12.))
                    .gap(px(12.))
                    .items_stretch();
                for (name, image) in images {
                    let mut pane = col().flex_1().gap(px(10.)).child(title(*name));
                    pane = if let Some(image) = image {
                        pane.child(
                            spacer().child(
                                img(image.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            ),
                        )
                    } else {
                        pane.child(
                            center()
                                .flex_1()
                                .child(tr!("version.missing"))
                                .text_color(p.muted),
                        )
                    };
                    pictures = pictures.child(pane);
                }
                body.child(pictures)
            }
        }
    }
}
