use super::*;

impl Workspace {
    pub(in crate::workspace) fn render_pdf(
        &mut self,
        inline: bool,
        p: Palette,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.pdf_frame(inline, w, cx).draw(p, w, &cx.entity(), cx)
    }

    // Prepare outside the second window's draw pass. GPUI attaches each
    // accessed entity to the last window that rendered it.
    pub(super) fn pdf_frame(
        &mut self,
        inline: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Frame {
        let separate = !inline && self.is_pdf_window(w);
        let width = if inline {
            self.editor_width
        } else if separate {
            f32::from(w.viewport_size().width)
        } else {
            self.right_width(w).max(110.)
        };
        let badge = !inline && (self.preview.draft || self.build.draft);
        let missing_glyphs = !inline
            && !self.preview.draft
            && self.build.report.as_ref().is_some_and(|report| {
                report.pdf.as_ref() == Some(&self.preview.file)
                    && report
                        .issues
                        .iter()
                        .any(|d| compiler::missing_character(&d.message))
            });
        let height = crate::menus::content_height(w)
            - if missing_glyphs { 32. } else { 0. }
            - if badge { 28. } else { 0. }
            - if inline {
                2. * FRAME_GAP + 64. + 48.
            } else if separate {
                48.
            } else {
                4. * FRAME_GAP + 48.
            };
        let visible = self.schedule_pages(inline, width, height, w, cx);
        let view = self.pdf_ref(inline).unwrap();
        let scale = view.scale;
        let doc_width = view
            .pages
            .iter()
            .map(|page| page.width * scale + 48.)
            .fold(width, f32::max);
        let total = view
            .pages
            .last()
            .map_or(0., |p| p.top + p.height * scale + 32.);
        Frame {
            inline,
            separate,
            width,
            doc_width,
            total,
            scale,
            inverted: self.settings.invert_pdf,
            busy: self.build.job.is_some(),
            draft_mode: self.build.draft,
            build_error: self.build.error.clone(),
            recovery: match &self.build.recovery {
                _ if inline => None,
                compiler::Recovery::None => None,
                compiler::Recovery::UnicodeEngine => Some(tr!("compiler.engine")),
                compiler::Recovery::Packages { .. } => Some(tr!("compiler.packages")),
            },
            missing_glyphs,
            can_toggle: !inline && self.can_toggle_draft(),
            compile_open: matches!(self.menu, Some((Popup::Compile, _))),
            compile_buttons: view.compile_buttons.clone(),
            draft: view.draft,
            count: view.pages.len(),
            visible: visible.map(|i| (i, view.pages[i].clone())).collect(),
            error: view.error.clone(),
            page: view.page,
            zoom: view.zoom,
            page_input: view.page_input.clone(),
            editing_page: view.editing_page,
            focus: view.focus.clone(),
            scroll: view.scroll.clone(),
            capture: view.capture,
            selected: view.selected.clone(),
            highlight: view.highlight,
            drag: view.drag,
        }
    }
}

/// Only visible pages are retained. Raster pixels and geometry handles are shared.
pub(super) struct Frame {
    inline: bool,
    separate: bool,
    width: f32,
    doc_width: f32,
    total: f32,
    scale: f32,
    inverted: bool,
    busy: bool,
    draft_mode: bool,
    build_error: Option<String>,
    recovery: Option<&'static str>,
    missing_glyphs: bool,
    can_toggle: bool,
    compile_open: bool,
    compile_buttons: Rc<Cell<[Bounds<Pixels>; 2]>>,
    draft: bool,
    count: usize,
    visible: Vec<(usize, Page)>,
    error: Option<String>,
    page: usize,
    zoom: Zoom,
    page_input: Entity<InputState>,
    editing_page: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    capture: bool,
    selected: Option<(usize, pdf::Selection)>,
    highlight: Option<(usize, f32)>,
    drag: Option<Drag>,
}

impl Frame {
    fn compile_control(
        &self,
        show_label: bool,
        p: Palette,
        w: &Window,
        owner: &Entity<Workspace>,
        cx: &App,
    ) -> Div {
        use crate::menus::Command;

        let busy = self.busy;
        let open = self.compile_open;
        let command = if busy {
            Command::CancelBuild
        } else {
            Command::Compile
        };
        let help = if busy {
            tr!("pdf.cancel").to_owned()
        } else {
            let action = if self.draft_mode {
                tr!("pdf.draft")
            } else {
                tr!("pdf.build")
            };
            format!("{action}  {}", Command::Compile.shortcut_label(cx))
        };
        let bounds = self.compile_buttons.clone();
        row()
            .flex_shrink_0()
            .h(px(32.))
            .rounded_full()
            .bg(p.panel_control)
            .border_1()
            .border_color(p.border_heavy)
            .shadow_sm()
            .child(
                button("compile")
                    .rounded(px(0.))
                    .rounded_l(px(15.))
                    .h_full()
                    .px(px(if show_label { 10. } else { 9. }))
                    .child(icon(if busy { "loader" } else { "refresh-cw" }, 14.))
                    .when(show_label, |b| {
                        b.child(if busy {
                            tr!("pdf.compiling")
                        } else {
                            tr!("command.compile")
                        })
                    })
                    .accessibility_label(command.label())
                    .tooltip(help)
                    .on_click(
                        w.listener_for(owner, move |s, _, w, cx| s.run_command(command, w, cx)),
                    ),
            )
            .child(div().w(px(1.)).h(px(18.)).bg(p.border_heavy))
            .child(
                button("compile-options")
                    .rounded(px(0.))
                    .rounded_r(px(15.))
                    .w(px(30.))
                    .h_full()
                    .px_0()
                    .disabled(!self.can_toggle)
                    .aria_expanded(open)
                    .when(open, |b| b.bg(p.active))
                    .child(icon("chevron-down", 14.))
                    .tooltip(tr!("pdf.options"))
                    .on_click(w.listener_for(owner, |s, _, _, cx| {
                        if s.can_toggle_draft() {
                            let [main, _] = s.preview.compile_buttons.get();
                            s.menu(Popup::Compile, main.dilate(px(1.)).bottom_left(), cx);
                        }
                    })),
            )
            .on_children_prepainted(move |children, _, _| {
                if let [main, _, arrow] = children.as_slice() {
                    bounds.set([*main, *arrow]);
                }
            })
    }

    fn pdf_toolbar(
        &self,
        inline: bool,
        width: f32,
        p: Palette,
        w: &Window,
        owner: &Entity<Workspace>,
        cx: &App,
    ) -> Div {
        let view = self;
        let compact = width < if inline { 330. } else { 510. };
        let gap = if compact { 2. } else { 4. };
        let arrow_size = if compact { 24. } else { 28. };
        let arrows = width > if inline { 305. } else { 380. };
        let history = !inline && (width >= 300. || view.count == 0);
        let busy = self.busy;
        let compile = if busy {
            tr!("pdf.compiling")
        } else {
            tr!("command.compile")
        };
        let zoom = match view.zoom {
            Zoom::Width => tr!("pdf.fit_width").to_string(),
            Zoom::Height => tr!("pdf.fit_height").to_string(),
            Zoom::Percent(n) => format!("{:.0}%", n * 100.),
        };
        // Keep the window control reachable even with long translations.
        let mut available = width - 16.;
        if !inline {
            available -= 65. + 36. + 2. * gap;
            if history {
                available -= 36. + gap;
            }
        }
        if view.count > 0 {
            let pages = label_width(format!("/ {}", view.count), 12., w);
            let zoom_icons = if compact { 48. } else { 62. };
            available -= 34. + pages + 5. + zoom_icons + 4. * gap;
            if arrows {
                available -= 2. * (arrow_size + gap);
            }
        }
        let mut fits = |space: f32| {
            if available < space {
                return false;
            }
            available -= space;
            true
        };
        let show_compile = !inline && fits(label_width(compile, 14., w) + 10.);
        let show_zoom = view.count > 0 && fits(label_width(zoom.clone(), 12., w) - 14.);
        let mut bar = row()
            .w_full()
            .flex_shrink_0()
            .px(px(8.))
            .h(px(48.))
            .gap(px(gap))
            .text_size(px(12.))
            .text_color(p.text);
        if !inline {
            bar = bar.child(self.compile_control(show_compile, p, w, owner, cx));
        }
        bar = bar.child(drag_area().flex_1().h_full());
        if view.count > 0 {
            let page = view.page;
            let count = view.count;
            let muted = p.secondary;
            let item = |key, symbol| {
                icon_btn(key, symbol, p)
                    .size(px(arrow_size))
                    .text_color(muted)
            };
            if arrows {
                bar = bar.child(
                    item(if inline { "up-i" } else { "up" }, "chevron-up")
                        .when(page == 0, |s| s.opacity(0.5))
                        .tooltip(tr!("pdf.up"))
                        .on_click(w.listener_for(owner, move |v, _, _, cx| {
                            if let Some(pdf) = v.pdf_mut(inline) {
                                pdf.go(page.saturating_sub(1));
                                cx.notify()
                            }
                        })),
                );
            }
            if view.editing_page {
                bar = bar.child(
                    center()
                        .w(px(34.))
                        .h(px(24.))
                        .rounded(px(6.))
                        .bg(p.panel_control)
                        .child(
                            Input::new(&view.page_input)
                                .appearance(false)
                                .p_0()
                                .text_color(p.text)
                                .text_size(px(12.))
                                .text_center(),
                        ),
                );
            } else {
                bar = bar.child(
                    button(if inline { "num-i" } else { "num" })
                        .text_color(muted)
                        .text_size(px(12.))
                        .min_w(px(32.))
                        .h(px(24.))
                        .child((page + 1).to_string())
                        .tooltip(tr!("pdf.jump"))
                        .on_click(w.listener_for(owner, move |v, _, w, cx| {
                            if let Some(pdf) = v.pdf_mut(inline) {
                                pdf.editing_page = true;
                                let n = (pdf.page + 1).to_string();
                                set_input(&pdf.page_input, n.clone(), w, cx);
                                pdf.page_input.update(cx, |s, cx| {
                                    s.focus(w, cx);
                                    s.set_selected_range(0..n.len(), cx)
                                });
                                cx.notify()
                            }
                        })),
                );
            }
            bar = bar.child(label(format!("/ {count}"), 12., 16.).text_color(muted));
            if arrows {
                bar = bar.child(
                    item(if inline { "down-i" } else { "down" }, "chevron-down")
                        .when(page + 1 >= count, |s| s.opacity(0.5))
                        .tooltip(tr!("pdf.down"))
                        .on_click(w.listener_for(owner, move |v, _, _, cx| {
                            if let Some(pdf) = v.pdf_mut(inline) {
                                pdf.go(page + 1);
                                cx.notify()
                            }
                        })),
                );
            }
            bar = bar
                .child(div().h(px(36.)).w(px(1.)).ml(px(4.)).bg(p.border_light))
                .child(
                    button(if inline { "zoom-i" } else { "zoom" })
                        .h(px(28.))
                        .px(px(if compact { 6. } else { 13. }))
                        .bg(p.hover)
                        .text_size(px(12.))
                        .font_weight(FontWeight::NORMAL)
                        .accessibility_label(tr!("pdf.zoom", zoom = zoom.as_str()))
                        .map(|b| {
                            if !show_zoom {
                                b.child(icon("search", 14.))
                                    .tooltip(tr!("pdf.zoom", zoom = zoom))
                            } else {
                                b.child(zoom)
                            }
                        })
                        .child(icon("chevron-down", 14.).text_color(muted))
                        .on_click(w.listener_for(owner, move |s, e: &ClickEvent, _, cx| {
                            s.menu(Popup::Zoom(inline), e.position(), cx)
                        })),
                );
        }
        if !inline {
            use crate::menus::Command;
            let (command, symbol) = if self.separate {
                (Command::DockPdf, "panel-right-open")
            } else {
                (Command::DetachPdf, "external-link")
            };
            bar = bar.child(
                icon_btn("pdf-window", symbol, p)
                    .size(px(36.))
                    .tooltip(command.label())
                    .accessibility_label(command.label())
                    .on_click(
                        w.listener_for(owner, move |s, _, w, cx| s.run_command(command, w, cx)),
                    ),
            );
        }
        if history {
            bar = bar.child(
                icon_btn("version", "rotate-ccw-clock", p)
                    .size(px(36.))
                    .tooltip(tr!("git.history"))
                    .accessibility_label(tr!("git.history"))
                    .on_click(w.listener_for(owner, |s, _, w, cx| {
                        s.in_project(w, cx, true, Workspace::open_history)
                    })),
            );
        }
        bar
    }

    pub(super) fn draw(&self, p: Palette, w: &Window, owner: &Entity<Workspace>, cx: &App) -> Div {
        let view = self;
        let inline = self.inline;
        let badge = !inline && (self.draft || self.draft_mode);
        let missing_glyphs = self.missing_glyphs;
        let recovery = self.recovery.map(|action| {
            button("compiler-recovery")
                .label(action)
                .bg(p.panel_control)
                .on_click(w.listener_for(owner, |s, _, w, cx| {
                    s.in_project(w, cx, false, Workspace::open_compiler_settings);
                }))
        });
        let mut root = col()
            .size_full()
            .relative()
            .when(inline, |s| s.rounded(px(PANEL_RADIUS)))
            .bg(if inline { p.panel } else { p.right_panel })
            .text_color(p.text)
            .child(self.pdf_toolbar(inline, self.width, p, w, owner, cx));
        if badge {
            let status = match (self.draft_mode, view.draft, self.busy) {
                (true, true, _) => tr!("pdf.watermark"),
                (true, false, true) => tr!("pdf.preparing"),
                (true, false, false) => tr!("pdf.unavailable"),
                (false, _, true) => tr!("pdf.building"),
                (false, _, false) => tr!("pdf.shown"),
            };
            root = root.child(
                center()
                    .id("draft-status")
                    .when(self.draft_mode, |banner| {
                        banner.tooltip(tip(tr!("pdf.note")))
                    })
                    .h(px(28.))
                    .flex_shrink_0()
                    .bg(p.warning_bg)
                    .text_color(p.warning)
                    .child(
                        label(status, 11., 16.)
                            .font_weight(FontWeight::MEDIUM)
                            .truncate(),
                    ),
            );
        }
        if missing_glyphs {
            root = root.child(
                button("missing-glyphs")
                    .w_full()
                    .h(px(32.))
                    .px(px(10.))
                    .rounded(px(0.))
                    .flex_shrink_0()
                    .bg(p.warning_bg)
                    .text_color(p.warning)
                    .child(icon("triangle-alert", 15.))
                    .child(label(tr!("pdf.missing_glyphs"), 12., 18.).truncate())
                    .child(icon("chevron-right", 14.))
                    .accessibility_label(tr!("pdf.missing_glyphs"))
                    .tooltip(tr!("problems.glyph"))
                    .on_click(w.listener_for(owner, |s, _, w, cx| {
                        s.in_project(w, cx, true, |s, _, cx| s.show_missing_character(cx))
                    })),
            );
        }
        if let Some(error) = &view.error {
            return root.child(
                center()
                    .flex_col()
                    .flex_1()
                    .gap(px(12.))
                    .p(px(18.))
                    .child(title(tr!("pdf.render_error")))
                    .child(label(error.clone(), 12., 18.).line_clamp(6))
                    .child(
                        button(if inline { "retry-inline" } else { "retry-pdf" })
                            .bg(p.panel_control)
                            .px(px(14.))
                            .h(px(34.))
                            .child(tr!("common.retry"))
                            .on_click(w.listener_for(owner, move |s, _, _, cx| {
                                if let Some(v) = s.pdf_mut(inline) {
                                    v.error = None;
                                    cx.notify()
                                }
                            })),
                    ),
            );
        }
        if view.count == 0 {
            if let Some(e) = view.error.as_ref().or(self.build_error.as_ref()) {
                return root.child(
                    center()
                        .flex_col()
                        .flex_1()
                        .gap(px(12.))
                        .px(px(20.))
                        .child(icon("circle-alert", 42.).text_color(p.danger))
                        .child(title(tr!("pdf.error")))
                        .children(recovery)
                        .when(!inline, |el| {
                            el.child(
                                button("build-problems")
                                    .text_color(p.accent)
                                    .child(tr!("command.log"))
                                    .on_click(w.listener_for(owner, |s, _, w, cx| {
                                        s.in_project(w, cx, true, |s, _, cx| {
                                            s.show_panel(Panel::Log, cx)
                                        });
                                    })),
                            )
                        })
                        .child(label(e.clone(), 12., 18.).text_center().line_clamp(6))
                        .child(
                            row()
                                .gap(px(8.))
                                .child(
                                    button("fix")
                                        .h(px(32.))
                                        .px(px(12.))
                                        .bg(p.panel_control)
                                        .child(tr!("pdf.fix"))
                                        .on_click(w.listener_for(owner, |s, _, w, cx| {
                                            s.in_project(w, cx, true, Workspace::fix_build)
                                        })),
                                )
                                .child(
                                    button("retry")
                                        .h(px(32.))
                                        .px(px(12.))
                                        .bg(p.panel_control)
                                        .child(tr!("common.retry"))
                                        .on_click(w.listener_for(owner, |s, _, w, cx| {
                                            s.in_project(w, cx, false, |s, w, cx| {
                                                s.compile(true, w, cx)
                                            })
                                        })),
                                ),
                        ),
                );
            }
            return root.child(
                center()
                    .flex_1()
                    .flex_col()
                    .gap(px(12.))
                    .text_color(p.secondary)
                    .child(icon("file-text", 64.))
                    .child(label(tr!("command.pdf"), 18., 26.))
                    .child(
                        label(
                            tr!(
                                "pdf.hint",
                                shortcut = crate::runtime::shortcut_label("Enter")
                            ),
                            14.,
                            20.,
                        )
                        .text_center(),
                    ),
            );
        }
        let scale = self.scale;
        let doc_width = self.doc_width;
        let total = self.total;
        let mut pages = col()
            .relative()
            .w(px(doc_width))
            .h(px(total))
            .flex_shrink_0();
        let paper_accent = Palette::paper_accent(self.inverted);
        let draw_region = |r: pdf::Region| {
            div()
                .absolute()
                .left(px(r.x * scale))
                .top(px(r.y * scale))
                .w(px(r.w * scale))
                .h(px(r.h * scale))
                .bg(paper_accent.opacity(0.24))
        };
        for &(i, ref pg) in &self.visible {
            let bounds = pg.bounds.clone();
            let page_w = (pg.width * scale).round();
            let page_h = (pg.height * scale).floor();
            let mut paper = div()
                .id((if inline { "inline-page" } else { "pdf-page" }, i))
                .absolute()
                .top(px(pg.top))
                .left(px(((doc_width - page_w) / 2.).floor()))
                .w(px(page_w))
                .h(px(page_h))
                .bg(if self.inverted { black() } else { white() })
                .shadow_lg()
                .when(!view.capture, |s| s.cursor_text())
                .when(view.capture, |s| s.cursor_crosshair())
                .child(
                    canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                        .absolute()
                        .inset_0()
                        .size_full(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    w.listener_for(owner, move |s, event: &MouseDownEvent, w, cx| {
                        s.pdf_down(inline, i, event, w, cx)
                    }),
                );
            if let Some(r) = &pg.raster {
                paper = paper.child(img(r.image.clone()).size_full().object_fit(ObjectFit::Fill));
                if !view.capture {
                    for (n, link) in r.links.iter().enumerate() {
                        let target = link.destination.clone();
                        let description = match &target {
                            pdf::Destination::Page(i) => tr!("pdf.goto", page = i + 1),
                            pdf::Destination::External(url) => url.clone(),
                        };
                        paper = paper.child(
                            draw_region(link.area)
                                .id(("pdf-link", n))
                                .cursor_pointer()
                                .bg(transparent_black())
                                .hover(|s| s.bg(rgba(0xfacc1524)))
                                .tooltip(tip(description))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(w.listener_for(owner, move |s, _, w, cx| {
                                    s.follow_link(inline, &target, w, cx)
                                })),
                        );
                    }
                }
            }
            if let Some((page, sel)) = &view.selected
                && i == *page
            {
                for r in &sel.areas {
                    paper = paper.child(draw_region(*r));
                }
            }
            if let Some((page, y)) = view.highlight
                && page == i
            {
                paper = paper.child(draw_region(pdf::Region {
                    x: 12.,
                    y: (y - 16.).max(0.),
                    w: pg.width - 24.,
                    h: 20.,
                }));
            }
            if view.capture
                && let Some(drag) = view.drag.filter(|d| d.page == i)
            {
                paper = paper.child(
                    draw_region(pdf::Region::between(drag.from, drag.to))
                        .border_1()
                        .border_color(paper_accent),
                );
            }
            pages = pages.child(paper);
        }
        let scroll = col()
            .id(if inline {
                "inline-scroll"
            } else {
                "pdf-scroll"
            })
            .w_full()
            .flex_1()
            .overflow_scroll()
            .track_scroll(&view.scroll)
            .child(pages)
            .track_focus(&view.focus)
            .when(view.selected.is_some(), |scroll| {
                scroll.on_action(w.listener_for(
                    owner,
                    move |s, _: &gpui_component::input::Copy, _, cx| {
                        s.pdf_copy(inline, cx);
                    },
                ))
            })
            .capture_any_mouse_down(w.listener_for(owner, move |s, _, w, cx| {
                if let Some(v) = s.pdf_ref(inline) {
                    v.focus.focus(w, cx)
                }
            }))
            .on_scroll(w.listener_for(owner, move |s, e: &ScrollEvent, w, cx| {
                if s.settings.pdf_zoom_shortcuts && (e.modifiers.platform || e.modifiers.control) {
                    let delta = f32::from(e.delta.pixel_delta(px(16.)).y) * 0.005;
                    s.pdf_zoom(inline, delta, cx);
                    w.prevent_default();
                    cx.stop_propagation();
                } else {
                    cx.defer_in(w, |_, _, cx| cx.notify());
                }
            }))
            .on_pinch(w.listener_for(owner, move |s, e: &PinchEvent, w, cx| {
                if s.settings.pdf_zoom_shortcuts
                    && let Some(v) = s.pdf_ref(inline)
                {
                    s.pdf_zoom(inline, e.delta * v.scale, cx);
                    w.prevent_default();
                    cx.stop_propagation()
                }
            }))
            .on_mouse_move(w.listener_for(owner, move |s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    s.pdf_move(inline, e.position, cx)
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                w.listener_for(owner, move |s, _, w, cx| s.pdf_up(inline, w, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                w.listener_for(owner, move |s, _, w, cx| s.pdf_up(inline, w, cx)),
            );
        root = root.child(scroll);
        if !inline && view.capture {
            root = root.child(
                center().absolute().bottom(px(16.)).w_full().child(
                    button("stop-capture")
                        .bg(p.panel_control)
                        .text_color(p.text)
                        .px(px(14.))
                        .h(px(36.))
                        .shadow_md()
                        .text_size(px(12.))
                        .child(icon("scan", 14.))
                        .child(tr!("pdf.capture", key = crate::runtime::shortcut_label("")))
                        .on_click(w.listener_for(owner, |s, _, w, cx| s.toggle_capture(w, cx))),
                ),
            );
        } else if !inline && self.build_error.is_some() {
            root = root.child(
                center()
                    .absolute()
                    .bottom(px(12.))
                    .w_full()
                    .gap(px(6.))
                    .children(recovery)
                    .child(
                        button("show-log")
                            .rounded(px(10.))
                            .h(px(34.))
                            .px(px(12.))
                            .bg(p.danger_bg)
                            .text_color(p.danger)
                            .child(icon("circle-alert", 14.))
                            .child(tr!("pdf.failed"))
                            .on_click(w.listener_for(owner, |s, _, w, cx| {
                                s.in_project(w, cx, true, |s, _, cx| s.show_panel(Panel::Log, cx))
                            })),
                    ),
            );
        }
        root
    }
}
