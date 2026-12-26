use super::*;
use gpui_component::Disableable as _;

/// The blank action has no template. The page behind the dialog keeps its
/// filter, search text and scroll position when the dialog closes.
pub(super) struct Setup {
    pub(super) template: Option<&'static Template>,
    pub(super) name: Entity<InputState>,
    description: Entity<TextareaState>,
    attachments: Vec<PathBuf>,
    pub(super) page: usize,
    pub(super) preview: Option<crate::pdf::PreviewPage>,
    background: Option<Arc<RenderImage>>,
    window_size: Size<Pixels>,
    rendering: Option<Task<()>>,
    _name_events: Subscription,
}

impl Setup {
    pub(super) fn attach(&mut self, files: Vec<PathBuf>) {
        for path in files {
            if path.is_file() && !self.attachments.contains(&path) {
                self.attachments.push(path)
            }
        }
    }

    fn render_page(&mut self, page: usize, cx: &mut Context<Picker>) {
        let Some(template) = self.template else {
            return;
        };
        self.page = page;
        // Replacing the task also cancels delivery of an older page after
        // fast key presses or closing the dialog.
        self.rendering = Some(cx.spawn(async move |picker, cx| {
            let rendered = cx
                .background_spawn(async move {
                    crate::pdf::preview_page(template.preview, page, 1152).ok()
                })
                .await;
            let _ = picker.update(cx, |s, cx| {
                if let Some(setup) = &mut s.setup {
                    if let Some(previous) = setup.preview.take() {
                        cx.drop_image(previous.image, None);
                    }
                    setup.preview = rendered;
                    setup.rendering = None;
                    cx.notify();
                }
            });
        }));
    }

    fn turn(&mut self, delta: isize, cx: &mut Context<Picker>) {
        let target = self.page.saturating_add_signed(delta);
        if target != self.page && self.preview.as_ref().is_some_and(|v| target < v.pages) {
            self.render_page(target, cx);
            cx.notify();
        }
    }
}

impl Picker {
    pub(super) fn begin_setup(
        &mut self,
        template: Option<&'static Template>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("Project name")
                .default_value(project::random_name())
        });
        let description = cx.new(|cx| {
            TextareaState::new(w, cx)
                .placeholder("Describe what you want to write")
                .rows(3)
                .soft_wrap(true)
        });
        let events = cx.subscribe(&name, |s, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                s.error = None;
                cx.notify()
            }
        });
        self.error = None;
        let mut setup = Setup {
            template,
            name,
            description,
            attachments: vec![],
            page: 0,
            preview: None,
            background: backdrop(w),
            window_size: w.viewport_size(),
            rendering: None,
            _name_events: events,
        };
        if template.is_some() {
            self.focus.focus(w, cx);
            setup.render_page(0, cx);
        } else {
            setup.name.update(cx, |name, cx| name.focus(w, cx));
        }
        self.setup = Some(setup);
        cx.notify();
    }

    pub(super) fn close_setup(&mut self, w: &mut Window) {
        if let Some(setup) = self.setup.take() {
            if let Some(page) = setup.preview {
                let _ = w.drop_image(page.image);
            }
            if let Some(image) = setup.background {
                let _ = w.drop_image(image);
            }
        }
    }

    fn dismiss(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.close_setup(w);
        self.error = None;
        self.focus.focus(w, cx);
        cx.notify();
    }

    fn create(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(setup) = self.setup.as_ref() else {
            return;
        };
        let name = setup.name.read(cx).value();
        let purpose = setup.description.read(cx).value();
        if name.trim().is_empty() {
            return;
        }
        match project::create(
            &self.folder,
            &name,
            setup.template,
            &setup.attachments,
            &purpose,
        ) {
            Ok((root, prompt)) => {
                let _ = self.store.set("last_folder", &self.folder);
                self.launch(root, prompt, w, cx)
            }
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                cx.notify();
            }
        }
    }

    pub(super) fn setup_key(&mut self, key: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.setup else { return };
        let editing = setup.name.read(cx).focus_handle(cx).is_focused(w)
            || setup.description.read(cx).focus_handle(cx).is_focused(w);
        match key.key.as_str() {
            "escape" => self.dismiss(w, cx),
            "left" if !editing => setup.turn(-1, cx),
            "right" if !editing => setup.turn(1, cx),
            "enter" if key.modifiers.platform || key.modifiers.control => self.create(w, cx),
            "enter" if self.focus.is_focused(w) => {
                setup.name.update(cx, |name, cx| name.focus(w, cx))
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn preview_panel(&self, setup: &Setup, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut page = center()
            .id("preview-page")
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(20.))
            .cursor_pointer()
            .on_click(cx.listener(|s, _, w, cx| s.focus.focus(w, cx)));
        let mut footer = center()
            .h(px(48.))
            .flex_shrink_0()
            .gap(px(12.))
            .text_color(p.secondary);
        if let Some(thumb) = &setup.preview {
            page = page.child(
                img(thumb.image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
            let count = thumb.pages;
            footer = footer
                .when(count > 1, |d| {
                    d.child(
                        icon_btn("prev", "chevron-left", p)
                            .disabled(setup.page == 0)
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(setup) = &mut s.setup {
                                    setup.turn(-1, cx)
                                }
                            })),
                    )
                })
                .child(
                    label(format!("{} / {}", setup.page + 1, count), 13., 18.)
                        .w(px(60.))
                        .text_center(),
                )
                .when(count > 1, |d| {
                    d.child(
                        icon_btn("next", "chevron-right", p)
                            .disabled(setup.page + 1 >= count)
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(setup) = &mut s.setup {
                                    setup.turn(1, cx)
                                }
                            })),
                    )
                });
        } else if setup.rendering.is_some() {
            page = page.child(icon("loader", 24.).text_color(p.muted));
        } else {
            page = page.child("Preview not available");
        }
        col()
            .flex_1()
            .h_full()
            .rounded_l(px(18.))
            .bg(p.panel)
            .child(page)
            .child(footer)
    }

    pub(super) fn creation_dialog(
        &self,
        setup: &Setup,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let template = setup.template;
        let width = f32::from(w.viewport_size().width);
        let panel_width = if template.is_some() {
            (width * 0.36).clamp(340., 414.)
        } else {
            470.
        };
        let available = crate::menus::content_height(w);
        let compact = available < 660.;
        let height = (available - if compact { 32. } else { 64. }).min(if template.is_some() {
            780.
        } else {
            548.
        });
        let mut form = col()
            .id("project-details")
            .flex_1()
            .w_full()
            .px(px(24.))
            .gap(px(if compact { 6. } else { 9. }))
            .py(px(if compact { 6. } else { 10. }))
            .overflow_y_scroll()
            .child(title("Project name"))
            .child(field(&setup.name, p).flex_shrink_0())
            .child(title("Project location").mt(px(6.)))
            .child(
                row()
                    .id("choose-folder")
                    .tab_index(0)
                    .cursor_pointer()
                    .focus_visible(move |s| s.bg(p.hover))
                    .flex_shrink_0()
                    .gap(px(8.))
                    .h(px(36.))
                    .tooltip(tip(self.folder.display().to_string()))
                    .text_color(p.secondary)
                    .child(icon("folder", 16.))
                    .child(
                        label(self.folder.display().to_string(), 13., 18.)
                            .flex_1()
                            .truncate(),
                    )
                    .child(label("Change", 13., 18.).text_color(rgb(BLUE)))
                    .on_click(cx.listener(|_, _, w, cx| {
                        paths(true, false, w, cx, |s, paths, _, cx| {
                            if let Some(folder) = paths.into_iter().next() {
                                s.folder = folder;
                                s.error = None;
                                cx.notify();
                            }
                        });
                    })),
            )
            .child(title("Instructions for AI (optional)").mt(px(6.)))
            .child(
                col()
                    .w_full()
                    .flex_shrink_0()
                    .h(px(84.))
                    .bg(p.code)
                    .border_1()
                    .border_color(p.border)
                    .rounded(px(10.))
                    .p(px(4.))
                    .child(
                        Textarea::new(&setup.description)
                            .appearance(false)
                            .bordered(false)
                            .h(px(74.))
                            .text_size(px(14.))
                            .line_height(px(20.)),
                    ),
            )
            .child(
                button("browse-ref")
                    .w_full()
                    .h(px(36.))
                    .flex_shrink_0()
                    .bg(p.hover)
                    .child(icon("paperclip", 15.))
                    .child("Attach reference files")
                    .on_click(cx.listener(|_, _, w, cx| {
                        paths(false, true, w, cx, |s, files, _, cx| {
                            if let Some(setup) = &mut s.setup {
                                setup.attach(files);
                                s.error = None;
                                cx.notify();
                            }
                        });
                    })),
            );
        for (i, path) in setup.attachments.iter().enumerate() {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            form = form.child(
                row()
                    .gap(px(8.))
                    .flex_shrink_0()
                    .child(icon("file-text", 14.).text_color(p.muted))
                    .child(label(name, 13., 18.).flex_1().truncate())
                    .child(icon_btn(("remove-ref", i), "x", p).on_click(cx.listener(
                        move |s, _, _, cx| {
                            if let Some(setup) = &mut s.setup {
                                setup.attachments.remove(i);
                                s.error = None;
                                cx.notify();
                            }
                        },
                    ))),
            );
        }
        let body = col()
            .w(px(panel_width))
            .h_full()
            .flex_shrink_0()
            .child(
                col()
                    .flex_shrink_0()
                    .px(px(24.))
                    .pt(px(20.))
                    .pb(px(10.))
                    .gap(px(6.))
                    .child(
                        row()
                            .gap(px(6.))
                            .child(
                                label(
                                    template.map(|t| t.name).unwrap_or("Blank Document"),
                                    21.,
                                    28.,
                                )
                                .font_weight(FontWeight::SEMIBOLD)
                                .flex_1()
                                .truncate(),
                            )
                            .child(
                                icon_btn("close-setup", "x", p)
                                    .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                            ),
                    )
                    .child(
                        label(
                            template
                                .map(|t| t.description)
                                .unwrap_or("Start with an empty LaTeX file"),
                            13.,
                            19.,
                        )
                        .whitespace_normal()
                        .text_color(p.secondary),
                    ),
            )
            .child(form.overflow_y_scrollbar())
            .when_some(self.error.clone(), |panel, message| {
                panel.child(
                    row()
                        .id("project-error")
                        .px(px(22.))
                        .gap(px(8.))
                        .flex_shrink_0()
                        .tooltip(tip(message.clone()))
                        .child(icon("circle-alert", 16.).text_color(rgb(0xe05050)))
                        .child(
                            label(message, 13., 18.)
                                .flex_1()
                                .whitespace_normal()
                                .line_clamp(3),
                        ),
                )
            })
            .child(
                row()
                    .px(px(20.))
                    .py(px(if compact { 14. } else { 20. }))
                    .flex_shrink_0()
                    .child(
                        button("create")
                            .w_full()
                            .h(px(40.))
                            .bg(p.btn)
                            .text_color(p.btn_text)
                            .child("Create Project")
                            .disabled(setup.name.read(cx).value().trim().is_empty())
                            .on_click(cx.listener(|s, _, w, cx| s.create(w, cx))),
                    ),
            );
        let backdrop = if setup.window_size == w.viewport_size() {
            shade(&setup.background)
        } else {
            overlay()
        };
        backdrop.child(
            row()
                .tab_group()
                .w(px(if template.is_some() {
                    (width - 72.).min(1100.)
                } else {
                    panel_width
                }))
                .h(px(height))
                .bg(p.card)
                .rounded(px(18.))
                .shadow(panel_shadows().to_vec())
                .overflow_hidden()
                .on_mouse_down_out(cx.listener(|s, _, w, cx| s.dismiss(w, cx)))
                .when(template.is_some(), |r| {
                    r.child(self.preview_panel(setup, p, cx))
                })
                .child(body),
        )
    }
}
