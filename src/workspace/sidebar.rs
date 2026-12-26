use super::*;
use gpui_component::{
    Selectable as _,
    tab::{Tab, TabBar},
};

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
        let file_tab = tr!("command.files");
        let chat_tab = tr!("command.chats");
        let width = |name| label_width(name, UI_FONT_SIZE, w);
        // Reserve the two 32px buttons. Tighten the margins before
        // switching to labeled icons in a very narrow sidebar.
        let labels = width(file_tab) + width(chat_tab) + 20.;
        let (pad, gap) = if labels + 136. <= self.sidebar_width {
            (24., 12.)
        } else {
            (12., 4.)
        };
        let available = self.sidebar_width - 64. - 2. * (pad + gap);
        let tab = |id: &'static str, name: &'static str, symbol| {
            if labels <= available {
                Tab::new().label(name)
            } else {
                Tab::new().aria_label(name).child(
                    center()
                        .id(id)
                        .size(px(32.))
                        .tooltip(tip(name))
                        .child(icon(symbol, 16.)),
                )
            }
        };
        let header = row()
            .flex_shrink_0()
            .w_full()
            .px(px(pad))
            .h(px(76.))
            .pb(px(7.))
            .gap(px(gap))
            .child(
                TabBar::new("sidebar-tabs")
                    .underline()
                    .selected_index(usize::from(!files))
                    .w(px(available))
                    .h(px(44.))
                    .child(tab("file-tab", file_tab, "folder"))
                    .child(tab("chat-tab", chat_tab, "message-square"))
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
                            .tooltip(tr!("activity.search"))
                            .on_click(cx.listener(|v, _, w, cx| v.modal(Dialog::Search, w, cx))),
                    )
                    .child(
                        icon_btn("add-menu", "plus", p)
                            .tooltip(if files {
                                tr!("sidebar.add")
                            } else {
                                tr!("sidebar.chat")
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
                .role(Role::Tree)
                .aria_label(file_tab)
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
                let description = file_description(&f.rel, dirty);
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
                        .role(Role::TreeItem)
                        .aria_label(description.clone())
                        .aria_selected(selected)
                        .when(folder, |r| r.aria_expanded(is_open))
                        .tooltip(tip(description))
                        .w_full()
                        .h(px(CONTROL_HEIGHT))
                        .flex_shrink_0()
                        .pl(px((if folder { 8. } else { 20. }) + depth as f32 * 14.))
                        .pr(px(8.))
                        .gap(px(6.))
                        .rounded(px(CONTROL_RADIUS))
                        .cursor_pointer()
                        .text_color(p.nav)
                        .when(selected, |s| {
                            s.bg(p.selected)
                                .text_color(p.accent)
                                .font_weight(FontWeight::MEDIUM)
                        })
                        .when(!selected, |s| {
                            s.hover(move |s| s.bg(p.hover).text_color(p.text))
                        })
                        .when(folder, |s| {
                            s.child(icon(if is_open { "folder-open" } else { "folder" }, 16.))
                        })
                        .when(self.links.contains(&f.rel), |s| {
                            s.child(icon("link", 14.).text_color(p.muted))
                        })
                        .child(label(f.name().to_string(), 14., 20.).flex_1().truncate())
                        .when(folder, |s| {
                            s.child(
                                icon_btn(("add-in", i), "plus", p)
                                    .tooltip(tr!("sidebar.add"))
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
                        .when(dirty, |s| s.child(unsaved_dot(p)))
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
        if files && self.has_outline() {
            main = main.child(self.outline_panel(p, w, cx));
        }
        if files && self.timeline.open {
            main = main.child(self.timeline_panel(p, w, cx));
        }
        let settings = tr!("sidebar.settings");
        main.child(
            row().flex_shrink_0().h(px(65.)).w_full().px(px(12.)).child(
                button("settings")
                    .w_full()
                    .h(px(40.))
                    .px(px(12.))
                    .rounded(px(9.))
                    .open(settings_open)
                    .when(settings_open, |b| b.bg(p.selected).text_color(p.accent))
                    .accessibility_label(settings)
                    .child(
                        row()
                            .w_full()
                            .gap(px(4.))
                            .child(icon("settings", 16.))
                            .child(settings),
                    )
                    .tooltip(tr!(
                        "sidebar.settings_shortcut",
                        shortcut = crate::runtime::shortcut_label(",")
                    ))
                    .on_click(cx.listener(|s, _, w, cx| s.open_settings(None, w, cx))),
            ),
        )
    }
}
