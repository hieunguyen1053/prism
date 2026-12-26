use super::*;
use gpui_component::scroll::Scrollbar;

const HEADER: f32 = 38.;
pub(super) const ROW: f32 = 30.;

fn relative_time(when: i64) -> String {
    let seconds = local_history::now().saturating_sub(when) / 1000;
    match seconds {
        ..60 => "now".into(),
        60..3600 => format!("{} min", seconds / 60),
        3600..86400 => format!("{} hr", seconds / 3600),
        86400..604800 => format!("{} d", seconds / 86400),
        _ => DateTime::from_timestamp_millis(when)
            .map(|d| d.with_timezone(&Local).format("%b %-d").to_string())
            .unwrap_or_default(),
    }
}

impl Workspace {
    pub(in crate::workspace) fn timeline_max(&self, height: f32) -> f32 {
        let reserve = if !self.has_outline() {
            0.
        } else if self.outline {
            80.
        } else {
            HEADER
        };
        (height - reserve - 224.).max(80.)
    }

    pub(in crate::workspace) fn timeline_height(&self, height: f32) -> f32 {
        if self.side != Side::Files {
            return 0.;
        }
        if !self.timeline.open {
            return HEADER;
        }
        let preferred = if self.timeline.height > 0. {
            self.timeline.height
        } else {
            (height * 0.25).round()
        };
        preferred.clamp(80., self.timeline_max(height))
    }

    fn timeline_header(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let state = &self.timeline;
        let filter = matches!(self.menu, Some((Popup::TimelineFilter, _)));
        let more = matches!(self.menu, Some((Popup::TimelineActions, _)));
        let toggle = row()
            .id("toggle-timeline")
            .role(Role::Button)
            .aria_label("Timeline")
            .aria_expanded(state.open)
            .h(px(30.))
            .flex_1()
            .min_w_0()
            .rounded(px(8.))
            .pl(px(4.))
            .cursor_pointer()
            .hover(move |r| r.bg(p.hover))
            .child(
                center().size(px(24.)).flex_shrink_0().child(
                    icon(
                        if state.open {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        14.,
                    )
                    .text_color(p.secondary),
                ),
            )
            .child(
                label("Timeline", 13., 18.)
                    .font_weight(FontWeight::MEDIUM)
                    .flex_shrink_0(),
            )
            .when_some(
                state
                    .path
                    .as_ref()
                    .filter(|_| state.open && self.sidebar_width >= 232.),
                |r, path| {
                    r.tooltip(tip(path.clone())).child(
                        label(basename(path).to_owned(), 12., 18.)
                            .ml(px(7.))
                            .mr(px(5.))
                            .text_color(p.secondary)
                            .truncate()
                            .text_ellipsis_middle(),
                    )
                },
            )
            .on_click(cx.listener(|s, _, _, cx| s.toggle_timeline(cx)));
        let bounds = state.buttons.clone();
        row()
            .h(px(HEADER))
            .w_full()
            .flex_shrink_0()
            .border_t(hairline(w))
            .border_color(p.border)
            .child(toggle)
            .when(state.open, |r| {
                r.child(
                    row()
                        .flex_shrink_0()
                        .gap(px(2.))
                        .child(
                            icon_btn("timeline-filter", "list-filter", p)
                                .size(px(28.))
                                .tooltip("Filter Timeline")
                                .accessibility_label("Filter Timeline")
                                .aria_expanded(filter)
                                .when(
                                    filter || state.hide_local || (state.has_git && state.hide_git),
                                    |b| b.bg(p.active).text_color(p.text),
                                )
                                .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                                    s.menu(Popup::TimelineFilter, e.position(), cx)
                                })),
                        )
                        .child(
                            icon_btn("timeline-actions", "ellipsis", p)
                                .size(px(28.))
                                .tooltip("Timeline actions")
                                .accessibility_label("Timeline actions")
                                .aria_expanded(more)
                                .when(more, |b| b.bg(p.active).text_color(p.text))
                                .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                                    s.menu(Popup::TimelineActions, e.position(), cx)
                                })),
                        )
                        .on_children_prepainted(move |children, _, _| {
                            bounds.set([children[0], children[1]])
                        }),
                )
            })
    }

    fn timeline_row(&self, index: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.timeline;
        let Some(item) = state.rows.get(index) else {
            return button("timeline-more-git")
                .w_full()
                .h(px(ROW))
                .label("Load older commits")
                .on_click(cx.listener(|s, _, _, cx| {
                    s.timeline.limit = s.timeline.limit.max(50) + 50;
                    s.refresh_git_rows(cx);
                    cx.notify();
                }))
                .into_any_element();
        };
        let selected = matches!(&self.tools.compare,Some(Comparison::Timeline(view)) if view.version == *item)
            || matches!(&self.menu, Some((Popup::TimelineEntry(v), _)) if v == item);
        let marked = state.selected.as_ref() == Some(item);
        let (click, context) = (item.clone(), item.clone());
        row()
            .id(("timeline-row", index))
            .role(Role::ListItem)
            .aria_label(item.detail())
            .aria_selected(selected)
            .tooltip(tip(item.detail()))
            .w_full()
            .h(px(ROW))
            .rounded(px(8.))
            .pl(px(9.))
            .pr(px(10.))
            .gap(px(8.))
            .cursor_pointer()
            .text_color(p.nav)
            .when(selected, |r| r.bg(p.active).text_color(p.text))
            .when(!selected, |r| {
                r.hover(move |r| r.bg(p.hover).text_color(p.text))
            })
            .child(
                icon(if marked { "check" } else { item.symbol() }, 14.)
                    .text_color(p.secondary)
                    .flex_shrink_0(),
            )
            .child(
                label(item.title.clone(), 13., 18.)
                    .min_w_0()
                    .flex_1()
                    .truncate(),
            )
            .child(
                label(relative_time(item.when), 11., 16.)
                    .text_color(p.secondary)
                    .flex_shrink_0(),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    s.menu(Popup::TimelineEntry(context.clone()), e.position, cx);
                    cx.stop_propagation();
                }),
            )
            .on_click(
                cx.listener(move |s, _, w, cx| s.open_version(click.clone(), Mode::File, w, cx)),
            )
            .into_any_element()
    }

    fn timeline_message(&self) -> String {
        let t = &self.timeline;
        let Some(path) = &t.path else {
            return "Select a text file to see its history.".into();
        };
        if !local_history::supported(path) {
            return "Timeline is available for editable text files.".into();
        }
        if let Some(error) = t.error.as_ref().or(t.git_error.as_ref()) {
            return error.clone();
        }
        if t.local_loading || t.git_loading {
            return "Loading history…".into();
        }
        if t.hide_local {
            return if t.has_git && !t.hide_git {
                "No commits for this file."
            } else {
                "All sources hidden. Check the filter."
            }
            .into();
        }
        let options = &self.settings.local_history;
        if !options.enabled {
            return "Local History is turned off in Settings.".into();
        }
        if self
            .active_tab()
            .is_some_and(|tab| tab.saved.len() > options.max_bytes())
        {
            return format!(
                "File exceeds the {} KB Local History limit.",
                options.max_file_size_kb
            );
        }
        if !options.allows(path).unwrap_or(false) {
            return "This file is excluded from Local History.".into();
        }
        "Saved changes will appear here.".into()
    }

    pub(in crate::workspace) fn timeline_panel(
        &self,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let height = self.timeline_height(crate::menus::content_height(w));
        let mut panel = col()
            .relative()
            .w_full()
            .h(px(height))
            .flex_shrink_0()
            .px(px(16.))
            .child(self.timeline_header(p, w, cx));
        if !self.timeline.open {
            return panel;
        }
        let state = &self.timeline;
        panel = panel
            .pb(px(6.))
            .child(self.divider(Resize::Timeline, 0., cx));
        if state.rows.is_empty() {
            return panel.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .px(px(10.))
                    .pt(px(4.))
                    .child(label(self.timeline_message(), 12., 17.).text_color(p.secondary)),
            );
        }
        let items = uniform_list(
            "timeline-list",
            state.rows.len() + usize::from(state.more_git),
            cx.processor(move |s, range: Range<usize>, _, cx| {
                range.map(|i| s.timeline_row(i, p, cx)).collect()
            }),
        )
        .track_scroll(&state.scroll)
        .size_full();
        panel.child(
            div()
                .id("timeline")
                .role(Role::List)
                .aria_label("File history")
                .flex_1()
                .min_h_0()
                .w_full()
                .child(items)
                .child(Scrollbar::vertical(&state.scroll)),
        )
    }
}
