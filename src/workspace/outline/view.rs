use super::*;
use gpui_component::{
    Disableable,
    scroll::{Scrollbar, ScrollbarHandle},
};

pub(super) const HEADER: f32 = 38.;
pub(super) const ROW: f32 = 30.;

impl OutlineObject {
    fn icon(self) -> &'static str {
        match self {
            Self::Figure => "image",
            Self::Table => "table",
            Self::Equation => "sigma",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Figure => tr!("outline.figure"),
            Self::Table => tr!("outline.table"),
            Self::Equation => tr!("outline.equation"),
        }
    }
}

impl Workspace {
    fn outline_changed(&mut self, cx: &mut Context<Self>) {
        let doc = &mut self.document_outline;
        let follow = doc.selected.is_some_and(|i| {
            let top = px(i as f32 * ROW) + doc.scroll.offset().y;
            top >= px(0.) && top + px(ROW) <= doc.scroll.viewport_bounds().size.height
        });
        doc.rebuild_rows();
        if follow {
            self.sync_outline_cursor(cx);
        } else {
            // Browsing branches shouldn't pull the list back to a distant caret.
            self.document_outline.selected = self.outline_selection(cx);
        }
        cx.notify();
    }

    pub(in crate::workspace) fn outline_menu(
        &self,
        mut menu: Div,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        use crate::workspace::dialog::menu_item;
        use OutlineObject::*;
        let doc = &self.document_outline;
        for (i, kind) in [None, Some(Figure), Some(Table), Some(Equation)]
            .into_iter()
            .enumerate()
        {
            let name = match kind {
                None => tr!("outline.headings"),
                Some(Figure) => tr!("outline.figures"),
                Some(Table) => tr!("outline.tables"),
                Some(Equation) => tr!("outline.equations"),
            };
            let checked = kind.is_none_or(|k| !doc.hidden.contains(&k));
            menu = menu.child(
                menu_item(("outline-kind", i), "", name, p)
                    .icon(icon("check", 14.).when(!checked, |icon| icon.opacity(0.)))
                    .role(Role::MenuItemCheckBox)
                    .accessibility_label(name)
                    .toggled(checked)
                    .disabled(kind.is_none())
                    .when_some(kind, |b, kind| {
                        b.on_click(cx.listener(move |s, _, _, cx| {
                            let hidden = &mut s.document_outline.hidden;
                            if !hidden.remove(&kind) {
                                hidden.insert(kind);
                            }
                            s.outline_changed(cx);
                        }))
                    }),
            );
        }
        div().absolute().inset_0().child(
            anchored()
                .anchor(Anchor::TopRight)
                .attach(doc.filter_button.get(), Anchor::BottomRight)
                .offset(point(px(0.), px(4.)))
                .snap_to_window_with_margin(px(6.))
                .child(menu.w(px(164.))),
        )
    }

    fn outline_actions(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let doc = &self.document_outline;
        let filter = doc.filter_button.clone();
        let open = matches!(self.menu, Some((Popup::OutlineFilter, _)));
        let collapse = doc.can_collapse || !doc.has_branches;
        let action = if collapse {
            tr!("outline.collapse_all")
        } else {
            tr!("outline.expand_all")
        };
        let symbol = if collapse {
            "chevrons-down-up"
        } else {
            "chevrons-up-down"
        };
        row()
            .flex_shrink_0()
            .gap(px(2.))
            .child(
                icon_btn("outline-filter", "list-filter", p)
                    .size(px(28.))
                    .tooltip(tr!("outline.filter"))
                    .accessibility_label(tr!("outline.filter"))
                    .aria_expanded(open)
                    .when(open || !doc.hidden.is_empty(), |b| {
                        b.bg(p.active).text_color(p.text)
                    })
                    .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                        s.menu(Popup::OutlineFilter, e.position(), cx);
                    })),
            )
            .child(
                icon_btn("outline-fold-all", symbol, p)
                    .size(px(28.))
                    .tooltip(action)
                    .accessibility_label(action)
                    .disabled(!doc.has_branches)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let doc = &mut s.document_outline;
                        doc.collapsed.clear();
                        if collapse {
                            doc.collapsed.extend(
                                doc.targets
                                    .iter()
                                    .enumerate()
                                    .filter_map(|(i, t)| t.has_children.then_some(i)),
                            );
                        }
                        s.outline_changed(cx);
                    })),
            )
            .on_children_prepainted(move |children, _, _| filter.set(children[0]))
    }

    fn outline_row(&self, row_index: usize, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let doc = &self.document_outline;
        let i = doc.rows[row_index];
        let t = &doc.targets[i];
        let selected = doc.selected == Some(row_index);
        let collapsed = doc.collapsed.contains(&i);
        let path = t.path.clone();
        let line = t.line;
        let start = t.range.start;
        let text = if t.line_title {
            tr!("common.line", line = line)
        } else {
            t.title.clone()
        };
        let name = match t.object {
            Some(kind) => format!("{} · {text}", kind.name()),
            None => text.clone(),
        };
        let mut row = row()
            .id(("heading", i))
            .role(Role::TreeItem)
            .aria_level(t.level + 1)
            .aria_selected(selected)
            .tooltip(tip(format!("{name}\n{path}:{line}")))
            .aria_label(name)
            .w_full()
            .h(px(ROW))
            .rounded(px(8.))
            .pl(px(4. + 14. * t.level as f32))
            .pr(px(12.))
            .cursor_pointer()
            .text_color(p.nav)
            .when(selected, |r| r.bg(p.selected).text_color(p.accent))
            .when(!selected, |r| {
                r.hover(move |r| r.bg(p.hover).text_color(p.text))
            })
            .on_click(cx.listener(move |s, _, w, cx| {
                s.jump(&path, line, w, cx);
                // Multiple commands may share a line. Keep the line-level jump
                // if a live edit made the indexed byte offset stale.
                if let Some(tab) = s.active_tab().filter(|t| t.rel == path)
                    && let Some(ed) = &tab.editor
                    && let at = ed.read(cx).cursor()
                    && start > at
                    && tab
                        .syntax
                        .text
                        .get(at..start)
                        .is_some_and(|s| !s.contains('\n'))
                {
                    ed.update(cx, |ed, cx| folding::reveal(ed, start..start, cx));
                }
            }));
        let lead = center()
            .size(px(24.))
            .flex_shrink_0()
            .text_color(p.secondary);
        if t.has_children {
            let action = if collapsed {
                tr!("outline.expand")
            } else {
                tr!("outline.collapse")
            };
            row = row.aria_expanded(!collapsed).child(
                lead.id(("outline-branch", i))
                    .role(Role::Button)
                    .aria_label(format!("{action} {text}"))
                    .rounded(px(6.))
                    .hover(move |b| b.bg(p.hover).text_color(p.text))
                    .child(icon(
                        if collapsed {
                            "chevron-right"
                        } else {
                            "chevron-down"
                        },
                        14.,
                    ))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        let folded = &mut s.document_outline.collapsed;
                        if !folded.remove(&i) {
                            folded.insert(i);
                        }
                        s.outline_changed(cx);
                    })),
            );
        } else {
            row = row.child(lead.when_some(t.object, |b, kind| b.child(icon(kind.icon(), 14.))));
        }
        row.child(
            label(text, 13., 18.)
                .flex_1()
                .min_w_0()
                .truncate()
                .when(selected || t.level == 0 && t.object.is_none(), |l| {
                    l.font_weight(FontWeight::MEDIUM)
                }),
        )
    }

    pub(in crate::workspace) fn outline_panel(
        &self,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let height = crate::menus::content_height(w);
        let panel_height = if !self.outline {
            HEADER
        } else if self.outline_height == 0. {
            (height * 0.32).round()
        } else {
            self.outline_height
        }
        .min((height - 224. - self.timeline_height(height)).max(80.));
        let doc = &self.document_outline;
        let toggle = row()
            .id("toggle-outline")
            .role(Role::Button)
            .aria_label(tr!("outline.title"))
            .aria_expanded(self.outline)
            .h(px(30.))
            .flex_1()
            .min_w_0()
            .rounded(px(8.))
            .pl(px(4.))
            .cursor_pointer()
            .hover(move |r| r.bg(p.hover))
            .child(
                center().size(px(24.)).child(
                    icon(
                        if self.outline {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        14.,
                    )
                    .text_color(p.secondary),
                ),
            )
            .child(label(tr!("outline.title"), 13., 18.).font_weight(FontWeight::MEDIUM))
            .when(!doc.warnings.is_empty(), |r| {
                let skipped = tr!("common.skipped", count = doc.warnings.len());
                let details = doc
                    .warnings
                    .iter()
                    .take(10)
                    .map(|warning| warning.text())
                    .collect::<Vec<_>>()
                    .join("\n");
                r.child(
                    row()
                        .id("outline-skipped")
                        .ml(px(6.))
                        .text_color(p.secondary)
                        .tooltip(tip(format!("{skipped}\n{details}")))
                        .child(icon("triangle-alert", 13.))
                        .when(self.sidebar_width >= 260., |r| {
                            r.child(label(skipped, 11., 16.).ml(px(4.)))
                        }),
                )
            })
            .on_click(cx.listener(|s, _, _, cx| {
                s.outline = !s.outline;
                cx.notify();
            }));
        let panel = col()
            .relative()
            .w_full()
            .h(px(panel_height))
            .flex_shrink_0()
            .px(px(16.))
            .child(
                row()
                    .h(px(HEADER))
                    .w_full()
                    .flex_shrink_0()
                    .border_t(hairline(w))
                    .border_color(p.border)
                    .child(toggle)
                    .when(self.outline, |r| r.child(self.outline_actions(p, cx))),
            );
        if !self.outline {
            return panel;
        }
        panel
            .pb(px(8.))
            .when(doc.rows.is_empty(), |panel| {
                let message = if doc.targets.is_empty() {
                    tr!("outline.empty")
                } else {
                    tr!("outline.hidden")
                };
                panel.child(label(message, 12., ROW).pl(px(12.)).text_color(p.secondary))
            })
            .when(!doc.rows.is_empty(), |panel| {
                let items = uniform_list(
                    "outline",
                    doc.rows.len(),
                    cx.processor(move |s, range: Range<usize>, _, cx| {
                        range.map(|row| s.outline_row(row, p, cx)).collect()
                    }),
                )
                .track_scroll(&doc.scroll)
                .size_full();
                panel.child(
                    div()
                        .id("outline-tree")
                        .role(Role::Tree)
                        .aria_label(tr!("outline.aria"))
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .child(items)
                        .child(Scrollbar::vertical(&doc.scroll)),
                )
            })
            .child(self.divider(Resize::Outline, 0., cx))
    }
}
