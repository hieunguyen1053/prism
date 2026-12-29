use super::*;
use crate::workspace::dialog::menu_item;
use gpui_component::{Disableable, Sizable as _, Size, scroll::Scrollbar};

fn filters() -> [(Filter, &'static str); 4] {
    [
        (Filter::All, tr!("problems.all")),
        (Filter::Errors, tr!("problems.errors")),
        (Filter::Warnings, tr!("problems.warnings")),
        (Filter::Info, tr!("problems.info")),
    ]
}

impl Item {
    fn kind(&self) -> String {
        let source = if self.source == "Editor" {
            tr!("settings.editor")
        } else {
            tr!("problems.build")
        };
        let severity = match self.key.severity {
            "error" => tr!("problems.error"),
            "warning" => tr!("problems.warning"),
            "box" => tr!("problems.box_type"),
            _ => tr!("problems.info"),
        };
        format!("{source} · {severity}")
    }

    fn caption(&self) -> String {
        let path = &self.key.path;
        if path.is_empty() {
            return tr!("problems.project").into();
        }
        let mut result = if Path::new(path).is_absolute() || path.starts_with("./") {
            path.clone()
        } else {
            format!("./{path}")
        };
        if let Some(line) = self.key.line {
            result.push_str(&format!(", {line}"));
            if let Some(col) = self.column {
                result.push_str(&format!(":{col}"));
            }
        }
        result
    }

    fn color(&self, p: Palette) -> Hsla {
        match self.key.severity {
            "error" => p.danger,
            "warning" => p.warning,
            "box" => p.accent,
            _ => p.secondary,
        }
    }

    fn explanation(&self, i: usize, p: Palette, cx: &mut Context<Workspace>) -> Div {
        let mut body = col().gap(px(8.)).px(px(16.)).pb(px(12.)).flex_shrink_0();
        let guidance = self.guidance();
        if let Some(text) = guidance {
            body = body.child(label(text.to_owned(), 13., 19.).whitespace_normal());
        }
        let topic = self.topic;
        if let Some(article) = topic.map(Topic::article) {
            body = body
                .child(guide::example(true, article.before, p))
                .child(guide::example(false, article.after, p));
        }
        body = body.child(
            button(("problem-help", i))
                .self_start()
                .h(px(28.))
                .text_color(p.accent)
                .icon(icon("book-open", 14.))
                .accessibility_label(tr!("guide.title"))
                .child(if topic.is_some() {
                    tr!("problems.learn")
                } else {
                    tr!("guide.title")
                })
                .on_click(cx.listener(move |s, _, w, cx| {
                    cx.stop_propagation();
                    s.open_guide(topic, w, cx)
                })),
        );
        if !self.context.is_empty() {
            body = body.child(
                label(self.context.clone(), 12., 17.)
                    .font_family(MONO)
                    .whitespace_normal()
                    .p(px(8.))
                    .rounded(px(4.))
                    .bg(p.panel_control),
            );
        } else if guidance.is_none() {
            body = body.child(label(self.kind(), 12., 17.).text_color(p.secondary));
        }
        body
    }
}

impl Workspace {
    pub(in crate::workspace) fn problem_menu_bounds(&self) -> Bounds<Pixels> {
        self.tools.problems.menu_button.get()
    }

    pub(in crate::workspace) fn problem_menu(
        &self,
        mut menu: Div,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let items = self.problem_items();
        let empty = !items
            .iter()
            .any(|item| self.tools.problems.filter.matches(item));
        for (prev, name, symbol, key) in [
            (true, tr!("problems.previous"), "chevron-up", "Shift+F8"),
            (false, tr!("problems.next"), "chevron-down", "F8"),
        ] {
            menu = menu.child(
                menu_item(name, symbol, name, p)
                    .child(label(key, 12., 16.).text_color(p.secondary))
                    .disabled(empty)
                    .on_click(cx.listener(move |s, _, w, cx| s.step_problem(prev, w, cx))),
            );
        }
        menu = menu.child(
            menu_item("fix-all", "sparkles", tr!("problems.fix_all"), p)
                .disabled(items.is_empty())
                .on_click(cx.listener(|s, _, w, cx| {
                    s.menu = None;
                    s.fix_build(w, cx);
                })),
        );
        div().absolute().inset_0().child(
            anchored()
                .anchor(Anchor::TopRight)
                .attach(self.problem_menu_bounds(), Anchor::BottomRight)
                .offset(point(px(0.), px(4.)))
                .snap_to_window_with_margin(px(6.))
                .child(menu.w(px(232.))),
        )
    }

    fn problem_filters(
        &self,
        items: &[Item],
        width: f32,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.tools.problems;
        let tabs = filters().map(|(filter, name)| {
            let count = items.iter().filter(|item| filter.matches(item)).count();
            (filter, name, SharedString::from(format!("{name} {count}")))
        });
        // Reserve 54px for the menu and margins and 12px for the three gaps.
        let cell = (width - 66.) / 4. - 8.;
        let columns = if width >= 400.
            && tabs
                .iter()
                .all(|(_, _, text)| label_width(text.clone(), 13., w) <= cell)
        {
            4
        } else {
            2
        };
        let bounds = state.menu_button.clone();
        let open = matches!(self.menu, Some((Popup::ProblemActions, _)));
        let actions = icon_btn("problem-actions", "ellipsis", p)
            .with_size(Size::Medium)
            .tooltip(tr!("problems.actions"))
            .accessibility_label(tr!("problems.actions"))
            .aria_expanded(open)
            .when(open, |b| b.bg(p.active))
            .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                s.menu(Popup::ProblemActions, e.position(), cx);
            }));
        subtab_bar(&tabs, columns, actions, |&(filter, name, ref text)| {
            subtab(name, text.clone(), state.filter == filter, width, p)
                .on_click(cx.listener(move |s, _, _, cx| s.choose_filter(filter, cx)))
        })
        .pb(px(6.))
        .on_children_prepainted(move |children, _, _| bounds.set(children[1]))
    }

    fn problem_row(
        &self,
        i: usize,
        item: &Item,
        narrow: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.tools.problems;
        let selected = Some(&item.key) == state.selected.as_ref();
        let expanded = state.expanded.contains(&item.key);
        let jump = self.can_jump_to_problem(&item.key);
        let key = item.key.clone();
        let action = if expanded {
            tr!("problems.collapse")
        } else {
            tr!("problems.expand")
        };
        let toggle = icon_btn(("expand-problem", i), chevron(expanded), p)
            .small()
            .size(px(26.))
            .tooltip(action)
            .accessibility_label(action)
            .aria_expanded(expanded)
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                let state = &mut s.tools.problems;
                if !state.expanded.remove(&key) {
                    state.expanded.insert(key.clone());
                    state.scroll.scroll_to_item(i);
                }
                cx.notify();
            }));
        let caption = item.caption();
        let headline = &item.title;
        let mut tooltip = format!("{} · {caption}\n{headline}", item.kind());
        if let Some(note) = &item.note {
            tooltip.push(' ');
            tooltip.push_str(note);
        }
        let symbol = match item.key.severity {
            "error" => "circle-alert",
            "warning" => "triangle-alert",
            _ => "info",
        };
        let message = col()
            .id(("problem", i))
            .flex_1()
            .gap(px(2.))
            .py(px(12.))
            .child(
                title(headline.to_owned())
                    .text_color(item.color(p))
                    .whitespace_normal()
                    .when(!expanded, |s| s.line_clamp(2).text_ellipsis()),
            )
            .child(
                row()
                    .gap(px(5.))
                    .child(icon(symbol, 13.).text_color(item.color(p)))
                    .child(
                        label(caption.clone(), 12., 17.)
                            .text_color(p.secondary)
                            .flex_1()
                            .truncate()
                            .text_ellipsis_start(),
                    ),
            )
            .tooltip(tip(tooltip))
            .when(jump, |s| {
                s.role(Role::Link)
                    .aria_label(format!(
                        "{} · {}",
                        item.kind(),
                        tr!("problems.at", message = headline, caption = caption)
                    ))
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(|s| s.underline())
                    .cursor_pointer()
                    .on_click(self.problem_link(&item.key, false, cx))
            });
        let mut header = row()
            .px(px(if narrow { 4. } else { 10. }))
            .gap(px(2.))
            .when(selected, |s| s.bg(p.selected))
            .when(!selected, |s| s.hover(|s| s.bg(p.hover)))
            .child(toggle)
            .child(message);
        if jump {
            header = header.child(
                icon_btn(("go-to-problem", i), "crosshair", p)
                    .with_size(Size::Medium)
                    .size(px(28.))
                    .tooltip(tr!("problems.source"))
                    .accessibility_label(tr!("problems.source"))
                    .on_click(self.problem_link(&item.key, true, cx)),
            );
        }
        col()
            .w_full()
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.border)
            .child(header)
            .when(expanded, |s| {
                let prompt = item.details();
                let fix = button(("fix-problem", i))
                    .h(px(26.))
                    .px(px(8.))
                    .text_size(px(12.))
                    .bg(p.card)
                    .child(tr!("problems.fix"))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        cx.stop_propagation();
                        s.prompt(
                            &format!("{prompt}\n\nReview and fix this LaTeX problem."),
                            w,
                            cx,
                        );
                    }));
                s.child(item.explanation(i, p, cx).child(row().child(fix)))
            })
    }

    fn problem_link(
        &self,
        key: &Key,
        highlight: bool,
        cx: &Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let key = key.clone();
        cx.listener(move |s, _, w, cx| {
            if let Some(item) = s.listed_problems().iter().find(|item| item.key == key) {
                s.select_problem(item, highlight, w, cx);
            }
        })
    }

    fn raw_logs(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let open = self.tools.problems.raw_open;
        let header = row()
            .id("raw-logs")
            .role(Role::Button)
            .aria_label(tr!("problems.raw"))
            .aria_expanded(open)
            .focusable()
            .tab_stop(true)
            .focus_visible(|s| s.bg(p.hover))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .flex_1()
            .h(px(44.))
            .px(px(16.))
            .gap(px(8.))
            .child(icon(chevron(open), 14.))
            .child(title(tr!("problems.raw")))
            .on_click(cx.listener(|s, _, _, cx| {
                s.tools.problems.raw_open ^= true;
                if s.tools.problems.raw_open {
                    s.tools.problems.scroll.scroll_to_bottom();
                }
                cx.notify();
            }));
        let mut block = col()
            .w_full()
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.border);
        if !open {
            return block.child(row().child(header));
        }
        let n = self.build.logs.len();
        block = block.child(
            row().pr(px(10.)).child(header).child(
                icon_btn("copy-raw-log", "copy", p)
                    .tooltip(tr!("problems.copy"))
                    .accessibility_label(tr!("problems.copy"))
                    .disabled(n == 0)
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(s.build.logs.join("\n")));
                        s.msg(tr!("problems.copied"), false, cx);
                    })),
            ),
        );
        if n == 0 {
            return block.child(
                label(tr!("problems.empty"), 13., 18.)
                    .px(px(16.))
                    .pb(px(12.))
                    .text_color(p.secondary),
            );
        }
        // Render only visible lines even when the compiler produces several MB.
        let scroll = &self.tools.problems.raw_scroll;
        let longest = self
            .build
            .logs
            .iter()
            .enumerate()
            .max_by_key(|(_, line)| line.len())
            .map(|(i, _)| i);
        let lines = uniform_list(
            "compiler-output",
            n,
            cx.processor(|s, range: Range<usize>, _, _| {
                range
                    .map(|i| {
                        label(s.build.logs[i].clone(), 12., 17.)
                            .font_family(MONO)
                            .h(px(17.))
                            .whitespace_nowrap()
                    })
                    .collect()
            }),
        )
        .with_width_from_item(longest)
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(scroll)
        .size_full();
        block.child(
            div()
                .mx(px(12.))
                .mb(px(12.))
                .p(px(8.))
                .rounded(px(4.))
                .bg(p.panel_control)
                .h(px(16. + n.min(16) as f32 * 17.))
                .child(lines)
                .child(Scrollbar::new(scroll)),
        )
    }

    pub(in crate::workspace::tools) fn log_view(
        &mut self,
        width: f32,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let items = self.problem_items();
        let state = &mut self.tools.problems;
        // A rebuild or a live check temporarily clears one source of findings.
        if self.build.job.is_none() && self.tools.live.pending.is_none() {
            state
                .expanded
                .retain(|key| items.iter().any(|item| item.key == *key));
            if state
                .selected
                .as_ref()
                .is_some_and(|key| !items.iter().any(|item| item.key == *key))
            {
                state.selected = None;
            }
        }
        let filter = state.filter;
        let scroll = state.scroll.clone();
        let mut list = col()
            .id("problem-list")
            .track_scroll(&scroll)
            .size_full()
            .overflow_y_scroll();
        if !items.iter().any(|item| filter.matches(item)) {
            let message = if self.build.job.is_some() {
                tr!("pdf.compiling")
            } else if self.tools.live.pending.is_some() {
                tr!("problems.checking")
            } else if filter == Filter::All {
                tr!("problems.clear")
            } else {
                tr!("problems.no_results")
            };
            list = list.child(
                center()
                    .py(px(24.))
                    .child(label(message, 13., 18.).text_color(p.secondary)),
            );
        }
        for (i, item) in items.iter().filter(|item| filter.matches(item)).enumerate() {
            list = list.child(self.problem_row(i, item, width < 320., p, cx));
        }
        col()
            .flex_1()
            .child(self.problem_filters(&items, width, p, w, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list.child(self.raw_logs(p, cx)))
                    .child(Scrollbar::vertical(&scroll)),
            )
    }
}

fn chevron(open: bool) -> &'static str {
    if open {
        "chevron-down"
    } else {
        "chevron-right"
    }
}
