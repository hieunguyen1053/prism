use super::*;
use gpui_component::tab::{Tab, TabBar};

#[derive(Clone)]
struct FileDrag {
    root: PathBuf,
    rel: String,
    folder: bool,
    p: Palette,
}
impl Render for FileDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(10.))
            .gap(px(6.))
            .bg(self.p.card)
            .text_color(self.p.text)
            .shadow_md()
            .child(icon(if self.folder { "folder" } else { "file" }, 14.))
            .child(label(basename(&self.rel).to_owned(), 13., 20.))
    }
}

impl Workspace {
    pub(super) fn sidebar(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let files = self.side == Side::Files;
        let settings_open = settings::is_open_for(w.window_handle(), cx);
        let header = row()
            .flex_shrink_0()
            .w_full()
            .px(px(24.))
            .h(px(76.))
            .pb(px(7.))
            .gap(px(12.))
            .child(
                TabBar::new("sidebar-tabs")
                    .underline()
                    .selected_index(usize::from(!files))
                    .w(px(144.))
                    .h(px(44.))
                    .child(Tab::new().label("Files"))
                    .child(Tab::new().label("Chats"))
                    .on_click(cx.listener(|v, index, _, cx| {
                        v.side = if *index == 0 {
                            Side::Files
                        } else {
                            Side::Chats
                        };
                        cx.notify();
                    })),
            )
            .child(spacer())
            .child(
                row()
                    .pb(px(5.))
                    .child(
                        icon_btn("global-search", "search", p)
                            .tooltip("Search")
                            .on_click(cx.listener(|v, _, w, cx| v.modal(Dialog::Search, w, cx))),
                    )
                    .child(
                        icon_btn("add-menu", "plus", p)
                            .tooltip(if files {
                                "Add file or folder"
                            } else {
                                "New chat"
                            })
                            .on_click(cx.listener(move |v, e: &ClickEvent, _, cx| {
                                v.menu(
                                    if files {
                                        Popup::Add(String::new())
                                    } else {
                                        Popup::NewChat
                                    },
                                    e.position(),
                                    cx,
                                )
                            })),
                    ),
            );
        let mut main = col()
            .w(px(self.sidebar_width))
            .h_full()
            .flex_shrink_0()
            .bg(p.side)
            .child(drag_area().h(px(38.)).flex_shrink_0().w_full())
            .child(header);
        if files {
            let mut list = col()
                .id("files-list")
                .flex_1()
                .w_full()
                .gap(px(2.))
                .px(px(24.))
                .overflow_y_scroll()
                .on_drop(cx.listener(|s, drag: &FileDrag, w, cx| {
                    if s.root == drag.root
                        && let Err(e) = s.move_into(&drag.rel, "", w, cx)
                    {
                        s.error(e, cx)
                    }
                    cx.stop_propagation();
                }));
            let rules = self
                .settings
                .hide_files
                .then(|| {
                    let mut b = globset::GlobSetBuilder::new();
                    for pat in self
                        .settings
                        .patterns
                        .lines()
                        .map(str::trim)
                        .filter(|p| !p.is_empty() && !p.starts_with('#'))
                    {
                        if let Ok(glob) = globset::GlobBuilder::new(pat)
                            .case_insensitive(true)
                            .build()
                        {
                            b.add(glob);
                        }
                    }
                    b.build().ok()
                })
                .flatten();
            for (i, f) in self.files.iter().enumerate() {
                let path = Path::new(&f.rel);
                let depth = path.components().count() - 1;
                if path.ancestors().skip(1).any(|parent| {
                    !parent.as_os_str().is_empty()
                        && !self.open_dirs.contains(parent.to_string_lossy().as_ref())
                }) {
                    continue;
                }
                if rules
                    .as_ref()
                    .is_some_and(|r| r.is_match(&f.rel) || r.is_match(f.name()))
                {
                    continue;
                }
                let folder = f.kind == Kind::Folder;
                let selected = self.active_tab().is_some_and(|t| t.rel == f.rel);
                let is_open = self.open_dirs.contains(&f.rel);
                let dirty = self.tabs.iter().any(|t| t.rel == f.rel && t.dirty);
                let (rel, right, add) = (f.rel.clone(), f.rel.clone(), f.rel.clone());
                let dest = f.rel.clone();
                let import_dir = dest.clone();
                let dragged = FileDrag {
                    root: self.root.clone(),
                    rel: f.rel.clone(),
                    folder,
                    p,
                };
                list = list.child(
                    row()
                        .id(("file", i))
                        .group("file")
                        .w_full()
                        .h(px(36.))
                        .flex_shrink_0()
                        .pl(px((if folder { 8. } else { 20. }) + depth as f32 * 14.))
                        .pr(px(8.))
                        .gap(px(6.))
                        .rounded(px(11.))
                        .cursor_pointer()
                        .font_weight(FontWeight::LIGHT)
                        .text_color(p.nav)
                        .when(selected, |s| s.bg(p.active).text_color(p.text))
                        .when(!selected, |s| {
                            s.hover(move |s| s.bg(p.hover).text_color(p.text))
                        })
                        .when(folder, |s| {
                            s.child(icon(if is_open { "folder-open" } else { "folder" }, 16.))
                        })
                        .child(label(f.name().to_string(), 14., 20.).flex_1().truncate())
                        .when(folder, |s| {
                            s.child(
                                icon_btn(("add-in", i), "plus", p)
                                    .size(px(24.))
                                    .opacity(0.)
                                    .group_hover("file", |s| s.opacity(1.))
                                    .on_click(cx.listener(move |v, e: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        v.menu(Popup::Add(add.clone()), e.position(), cx)
                                    })),
                            )
                            .child(icon(
                                if is_open {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                14.,
                            ))
                        })
                        .when(dirty, |s| {
                            s.child(div().size(px(8.)).rounded_full().bg(rgb(0x3b82f6)))
                        })
                        .on_drag(dragged, |info, _, _, cx| cx.new(|_| info.clone()))
                        .when(folder, |s| {
                            s.drag_over::<FileDrag>(move |s, _, _, _| s.bg(p.active))
                                .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(p.active))
                                .on_drop(cx.listener(move |v, d: &FileDrag, w, cx| {
                                    if v.root == d.root
                                        && let Err(e) = v.move_into(&d.rel, &dest, w, cx)
                                    {
                                        v.error(e, cx)
                                    }
                                    cx.stop_propagation();
                                }))
                                .on_drop(cx.listener(move |v, d: &ExternalPaths, _, cx| {
                                    v.import_files(d.0.to_vec(), &import_dir, cx);
                                    cx.stop_propagation();
                                }))
                        })
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                                s.menu(Popup::File(right.clone()), e.position, cx);
                                cx.stop_propagation()
                            }),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if folder {
                                if !s.open_dirs.remove(&rel) {
                                    s.open_dirs.insert(rel.clone());
                                }
                                cx.notify()
                            } else {
                                s.open_tab(rel.clone(), w, cx)
                            }
                        })),
                );
            }
            main = main.child(list);
        } else {
            main = main.child(self.chat_list(p, cx));
        }
        let height = if self.outline_height == 0. {
            (f32::from(w.viewport_size().height) * 0.24).round()
        } else {
            self.outline_height
        };
        let doc = &self.document_outline;
        if self.active_tab().is_some_and(|t| t.kind == Kind::Tex)
            && (!doc.targets.is_empty() || !doc.warnings.is_empty())
        {
            let mut outline = col()
                .relative()
                .w_full()
                .h(px(if self.outline { height } else { 32. }))
                .flex_shrink_0()
                .child(
                    row()
                        .id("toggle-outline")
                        .h(px(32.))
                        .flex_shrink_0()
                        .w_full()
                        .px(px(16.))
                        .gap(px(6.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.hover))
                        .child(
                            icon(
                                if self.outline {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                14.,
                            )
                            .text_color(p.secondary),
                        )
                        .child(label("Outline", 12., 16.).font_weight(FontWeight::MEDIUM))
                        .when(!doc.warnings.is_empty(), |r| {
                            r.child(
                                label(format!("{} skipped", doc.warnings.len()), 11., 16.)
                                    .id("outline-skipped")
                                    .text_color(p.muted)
                                    .tooltip(tip(doc
                                        .warnings
                                        .iter()
                                        .take(10)
                                        .cloned()
                                        .collect::<Vec<_>>()
                                        .join("\n"))),
                            )
                        })
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.outline = !s.outline;
                            cx.notify()
                        })),
                );
            if self.outline {
                let mut items = col()
                    .id("outline")
                    .pt(px(2.))
                    .flex_1()
                    .w_full()
                    .px(px(16.))
                    .pb(px(12.))
                    .overflow_y_scroll();
                for (i, h) in doc.targets.iter().enumerate() {
                    let rel = h.path.clone();
                    let line = h.line;
                    items = items.child(
                        row()
                            .id(("heading", i))
                            .tooltip(tip(format!("{rel}:{line}")))
                            .w_full()
                            .flex_shrink_0()
                            .h(px(24.))
                            .rounded(px(8.))
                            .pl(px(24. + 16. * h.level as f32))
                            .text_color(p.nav)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.hover).text_color(p.text))
                            .child(label(h.title.clone(), 11., 17.).truncate())
                            .on_click(cx.listener(move |s, _, w, cx| s.jump(&rel, line, w, cx))),
                    );
                }
                outline = outline
                    .child(items)
                    .child(self.divider(Resize::Outline, 0., cx));
            }
            main = main.child(outline);
        }
        main.child(
            row()
                .flex_shrink_0()
                .h(px(65.))
                .w_full()
                .px(px(12.))
                .child(
                    row()
                        .id("settings")
                        .h(px(44.))
                        .flex_1()
                        .px(px(10.))
                        .gap(px(10.))
                        .rounded(px(12.))
                        .cursor_pointer()
                        .when(settings_open, |s| s.bg(p.active).text_color(p.text))
                        .hover(move |s| s.bg(p.hover).text_color(p.text))
                        .child(icon("settings", 16.).text_color(if settings_open {
                            p.text
                        } else {
                            p.secondary
                        }))
                        .child(title("Settings"))
                        .tooltip(tip(format!(
                            "Settings  {}",
                            crate::runtime::shortcut_label(",")
                        )))
                        .on_click(cx.listener(|s, _, w, cx| s.open_settings(None, w, cx))),
                )
                .child(
                    button("project-git")
                        .gap(px(6.))
                        .px(px(10.))
                        .h(px(36.))
                        .when(self.panel == Panel::Git, |b| b.bg(p.active))
                        .child(icon("git-branch", 16.))
                        .child(label("Git", 13., 18.))
                        .tooltip("Open project Git and discussions")
                        .on_click(cx.listener(|s, _, w, cx| s.open_collaboration(false, w, cx))),
                ),
        )
    }
}
