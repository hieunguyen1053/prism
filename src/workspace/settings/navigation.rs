use super::*;
use gpui_component::scroll::Scrollbar;
use std::collections::HashMap;

#[derive(Default)]
struct Position {
    scroll: ScrollHandle,
    last_y: Pixels,
    selected: Option<Group>,
}

/// Only navigation survives closing the window. Search text, form inputs and
/// in-flight operations belong to the window that created them.
pub(super) struct Navigation {
    pub(super) page: Page,
    pub(super) detail: Option<Service>,
    expanded: HashSet<Page>,
    positions: HashMap<Page, Position>,
    tree: ScrollHandle,
}

impl Default for Navigation {
    fn default() -> Self {
        Self {
            page: Page::default(),
            detail: None,
            expanded: HashSet::from([Page::default()]),
            positions: Page::ALL
                .into_iter()
                .map(|p| (p, Position::default()))
                .collect(),
            tree: ScrollHandle::new(),
        }
    }
}

impl Navigation {
    fn select(&mut self, destination: Destination) {
        self.detail = None;
        self.page = match destination {
            Destination::Page(page) => page,
            Destination::Group(group) => {
                let page = group.page();
                let position = self.positions.entry(page).or_default();
                position.selected = Some(group);
                let index = page.groups().iter().position(|g| *g == group).unwrap();
                position.scroll.scroll_to_top_of_item(index);
                page
            }
            Destination::Service(service) => {
                self.detail = Some(service);
                Page::Integrations
            }
        };
        self.expanded.insert(self.page);
        self.reveal();
    }

    pub(super) fn selected(&self) -> Option<Group> {
        self.detail
            .map(Service::group)
            .or(self.positions[&self.page].selected)
    }

    // The tree has one scroll child for each visible row.
    fn reveal(&self) {
        let mut index = 0;
        for page in Page::ALL {
            if self.page == page {
                if self.expanded.contains(&page)
                    && let Some(i) = page
                        .groups()
                        .iter()
                        .position(|g| Some(*g) == self.selected())
                {
                    index += i + 1;
                }
                self.tree.scroll_to_item(index);
                return;
            }
            index += 1;
            if self.expanded.contains(&page) {
                index += page.groups().len();
            }
        }
    }

    // Both wheel scrolling and dragging the scrollbar update the handle.
    // Keep a clicked heading selected when several headings fit at the end.
    fn follow_scroll(&mut self) {
        let position = self.positions.entry(self.page).or_default();
        let scroll = &position.scroll;
        let y = -scroll.offset().y;
        let max = scroll.max_offset().y;
        if std::mem::replace(&mut position.last_y, y) == y || max <= px(0.) {
            return;
        }
        let groups = self.page.groups();
        if let Some(i) = groups.iter().position(|g| Some(*g) == position.selected)
            && let Some(bounds) = scroll.bounds_for_item(i)
            && ((bounds.top() - scroll.bounds().top()).min(max) - y).abs() <= px(1.)
        {
            return;
        }
        let index = if y >= max - px(1.) {
            groups.len() - 1
        } else {
            scroll.top_item()
        };
        let selected = groups.get(index).copied();
        if position.selected != selected {
            position.selected = selected;
            self.reveal();
        }
    }
}

impl SettingsWindow {
    pub(super) fn navigate(
        &mut self,
        destination: Destination,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.focus.focus(w, cx);
        self.clear_search(w, cx);
        self.nav.select(destination);
        self.detail_scroll.set_offset(Point::default());
        cx.notify();
    }

    pub(super) fn clear_search(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.search.read(cx).value().is_empty() {
            return false;
        }
        set_input(&self.search, "", w, cx);
        cx.notify();
        true
    }

    pub(super) fn find_settings(
        &mut self,
        _: &crate::menus::Find,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.prefs.confirm_login {
            return;
        }
        self.menu = None;
        self.search.update(cx, |field, cx| {
            field.focus(w, cx);
            field.set_selected_range(0..field.value().len(), cx);
        });
        cx.notify();
    }

    fn settings_tree(
        &self,
        width: f32,
        searching: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut tree = col()
            .id("settings-tree")
            .role(Role::Tree)
            .aria_label(tr!("settings.title"))
            .track_scroll(&self.nav.tree)
            .overflow_y_scroll()
            .flex_1()
            .gap(px(2.))
            .pb(px(10.));

        for page in Page::ALL {
            let expanded = self.nav.expanded.contains(&page);
            let current = !searching && page == self.nav.page;
            let name = tr!(page.key());
            let item = row()
                .w_full()
                .flex_shrink_0()
                .rounded(px(5.))
                .when(current, |b| {
                    b.bg(p.text.opacity(if p.dark { 0.10 } else { 0.065 }))
                })
                .child(
                    button(("settings-expand", page as usize))
                        .compact()
                        .rounded(px(4.))
                        .w(px(25.))
                        .h(px(30.))
                        .aria_expanded(expanded)
                        .accessibility_label(name)
                        .child(
                            icon(
                                if expanded {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                14.,
                            )
                            .text_color(p.secondary),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if !s.nav.expanded.remove(&page) {
                                s.nav.expanded.insert(page);
                            }
                            cx.notify();
                        })),
                )
                .child(
                    button(("settings-page", page as usize))
                        .role(Role::TreeItem)
                        .aria_selected(current)
                        .aria_expanded(expanded)
                        .accessibility_label(name)
                        .compact()
                        .rounded(px(4.))
                        .flex_1()
                        .min_w_0()
                        .px(px(2.))
                        .py(px(5.))
                        .h_auto()
                        .child(
                            row().w_full().child(
                                label(name, 14., 20.)
                                    .flex_1()
                                    .whitespace_normal()
                                    .font_weight(if current {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(p.text),
                            ),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.navigate(Destination::Page(page), w, cx)
                        })),
                );
            #[cfg(feature = "visual-tests")]
            let item = self.track_control(crate::i18n::text_in("en", page.key()), item);
            tree = tree.child(item);
            if expanded {
                for &group in page.groups() {
                    let name = tr!(group.key());
                    let selected = current && self.nav.selected() == Some(group);
                    let item = row()
                        .flex_shrink_0()
                        .ml(px(16.))
                        .border_l_1()
                        .border_color(if selected { p.focus } else { p.border_heavy })
                        .pl(px(14.))
                        .child(
                            button(("settings-group", group as usize))
                                .role(Role::TreeItem)
                                .aria_selected(selected)
                                .accessibility_label(name)
                                .compact()
                                .w_full()
                                .h_auto()
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(4.))
                                .child(
                                    row().w_full().child(
                                        label(name, 13., 18.)
                                            .flex_1()
                                            .whitespace_normal()
                                            .font_weight(if selected {
                                                FontWeight::MEDIUM
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(if selected {
                                                p.text
                                            } else {
                                                p.secondary
                                            }),
                                    ),
                                )
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.navigate(Destination::Group(group), w, cx)
                                })),
                        );
                    #[cfg(feature = "visual-tests")]
                    let item = self.track_control(crate::i18n::text_in("en", group.key()), item);
                    tree = tree.child(item);
                }
            }
        }

        col()
            .w(px(width))
            .flex_shrink_0()
            .gap(px(12.))
            .px(px(10.))
            .pt(px(14.))
            .bg(if p.dark { p.code } else { p.side })
            .border_r_1()
            .border_color(p.border)
            .child(
                Input::new(&self.search)
                    .aria_label(tr!("settings.search"))
                    .prefix(icon("search", 14.).text_color(p.secondary))
                    .cleanable(true)
                    .min_h(px(30.))
                    .rounded(px(5.))
                    .text_size(px(13.)),
            )
            .child(
                col()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(tree)
                    .child(Scrollbar::vertical(&self.nav.tree).id("settings-tree-scrollbar")),
            )
    }

    pub(super) fn render_settings(
        &mut self,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        #[cfg(feature = "visual-tests")]
        self.targets.borrow_mut().clear();
        let width = f32::from(w.viewport_size().width);
        let sidebar = if width < 900. { 190. } else { 220. };
        let pad = if width < 900. { 20. } else { 24. };
        let content_width = (width - sidebar - 2. * pad).clamp(0., 920.);
        let query = crate::i18n::search_key(self.search.read(cx).value().trim());
        let searching = !query.is_empty();
        let detail = self.nav.detail.filter(|_| !searching);
        let page = self.nav.page;
        if !searching && detail.is_none() {
            self.nav.follow_scroll();
        }
        let scroll = if searching {
            &self.results_scroll
        } else if detail.is_some() {
            &self.detail_scroll
        } else {
            &self.nav.positions[&page].scroll
        };
        let mut header = row().w_full().flex_shrink_0().gap(px(8.)).min_h(px(28.));
        let name = if searching {
            tr!("settings.results")
        } else if let Some(service) = detail {
            header = header
                .child(
                    button("integration-back")
                        .compact()
                        .h(px(28.))
                        .px(px(2.))
                        .rounded(px(4.))
                        .text_color(p.secondary)
                        .label(tr!("settings.integrations"))
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.navigate(Destination::Page(Page::Integrations), w, cx)
                        })),
                )
                .child(icon("chevron-right", 14.).text_color(p.muted));
            service.name(self.settings.language.code)
        } else {
            tr!(page.key())
        };
        header = header.child(
            label(name, 18., 26.)
                .font_weight(FontWeight::MEDIUM)
                .flex_1()
                .whitespace_normal(),
        );
        let mut content = col()
            .id("settings-content")
            .track_scroll(scroll)
            .flex_1()
            .w_full()
            .px(px(pad))
            .pb(px(22.))
            .overflow_y_scroll();
        if let Some(service) = detail {
            content = content.child(self.integration_detail(service, p, cx).w(px(content_width)));
        } else {
            let project = self
                .project
                .as_ref()
                .is_some_and(|target| target.view.upgrade().is_some());
            let mut found = false;
            for category in Page::ALL {
                if !searching && page != category {
                    continue;
                }
                for &group in category.groups() {
                    let mut rows = group
                        .fields()
                        .iter()
                        .copied()
                        .filter(|field| {
                            field.visible(project)
                                && field.matches(group, &query, self.settings.language.code)
                        })
                        .peekable();
                    if rows.peek().is_none() {
                        continue;
                    }
                    found = true;
                    let heading = if searching {
                        format!("{}  /  {}", tr!(category.key()), tr!(group.key()))
                    } else {
                        tr!(group.key()).into()
                    };
                    let mut section = col()
                        .w(px(content_width))
                        .flex_shrink_0()
                        .pt(px(if width < 900. { 10. } else { 14. }))
                        .pb(px(2.))
                        .child(section_label(&heading, p));
                    for field in rows {
                        let item = self.preference(field, content_width, p, cx);
                        #[cfg(feature = "visual-tests")]
                        let item = self.track_control(field.labels("en").0, item);
                        section = section.child(item);
                    }
                    content = content.child(section);
                }
            }
            if !found {
                content = content.child(
                    label(tr!("search.empty"), 14., 20.)
                        .mt(px(16.))
                        .text_color(p.secondary),
                );
            }
        }
        row()
            .size_full()
            .items_stretch()
            .overflow_hidden()
            .bg(p.app)
            .child(self.settings_tree(sidebar, searching, p, cx))
            .child(
                col()
                    .flex_1()
                    .child(header.px(px(pad)).pt(px(18.)).pb(px(6.)))
                    .when_some(self.prefs.save_error.as_ref(), |body, message| {
                        body.child(
                            label(message.clone(), 13., 19.)
                                .px(px(pad))
                                .py(px(6.))
                                .text_color(controls::error_color(p))
                                .whitespace_normal(),
                        )
                    })
                    .child(
                        col()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(content)
                            .child(Scrollbar::vertical(scroll).id("settings-content-scrollbar")),
                    ),
            )
    }
}
