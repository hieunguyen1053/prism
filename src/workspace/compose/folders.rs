//! Manage persistent project links separately from temporary /add-dir grants.
use super::*;
use conversation::{SharedFolders, folders};

#[derive(Default)]
pub(super) struct Matches {
    query: String,
    results: Vec<(String, String)>,
    pub(super) task: Option<Task<()>>,
}

pub(super) struct FolderChange(pub(super) PathBuf);
impl Global for FolderChange {}

impl Workspace {
    pub(in crate::workspace) fn sync_folders(&mut self, cx: &mut Context<Self>) {
        let updated = self.chat.extra_dirs.refresh(&self.store, &self.root);
        if updated != self.chat.extra_dirs {
            // A change from another window invalidates in-flight permissions.
            if self.chat.busy()
                && ((!self.chat.extra_dirs.any() && updated.any())
                    || self
                        .chat
                        .extra_dirs
                        .iter()
                        .any(|(i, p)| updated.get(i) != Some(p)))
            {
                self.stop_agent(cx);
            }
            self.install_folders(updated, cx);
        }
    }

    pub(in crate::workspace) fn change_folders(
        &mut self,
        remove: Option<usize>,
        paths: Vec<PathBuf>,
        temporary: bool,
        cx: &mut Context<Self>,
    ) {
        if self.chat.busy() {
            self.msg(tr!("chat.stop_first"), false, cx);
            return;
        }
        let mut next = self.chat.extra_dirs.refresh(&self.store, &self.root);
        if let Some(i) = remove {
            next.remove(i)
        }
        for path in paths {
            if let Err(e) = next.link(&self.root, &path, temporary) {
                self.error(e, cx);
                return;
            }
        }
        if let Err(e) = next.save(&self.store, &self.root) {
            self.error(e, cx);
            return;
        }
        self.install_folders(next, cx);
        cx.set_global(FolderChange(self.root.clone()));
        if temporary {
            self.msg(tr!("chat.folder"), false, cx)
        }
    }

    fn install_folders(&mut self, next: SharedFolders, cx: &mut Context<Self>) {
        if self.chat.extra_dirs.any()
            && !next.any()
            && self.chat.permission_mode == conversation::PermissionMode::FullAccess
        {
            // Removing the last link must not silently unlock unrestricted Bash.
            self.apply_permission_mode(conversation::PermissionMode::AskForApproval, cx);
        }
        for index in (0..self.chat.pins.len()).rev() {
            if let Some(file) = &self.chat.pins[index].external_file
                && !next.iter().any(|(i, _)| {
                    file.starts_with(&format!("external_{}/", i + 1))
                        && self.chat.extra_dirs.get(i) == next.get(i)
                })
            {
                self.chat.pins.remove(index);
                self.chat.removed_image(index);
            }
        }
        self.chat.extra_dirs = next;
        self.chat.matches = Matches::default();
        cx.notify()
    }

    fn choose_folders(&mut self, relink: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let generation = self.chat.pin_generation;
        paths(true, relink.is_none(), w, cx, move |s, dirs, w, cx| {
            if generation == s.chat.pin_generation {
                s.change_folders(relink, dirs, false, cx);
                s.focus_chat(w, cx);
            }
        });
        cx.notify();
    }

    pub(super) fn attachment_menu(
        &self,
        mut menu: Div,
        manage: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> (Div, usize, f32) {
        let busy = self.chat.busy();
        if !manage {
            menu = menu.child(
                menu_item("choose-files", "paperclip", tr!("folder.files"), p)
                    .disabled(busy)
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.menu = None;
                        let generation = s.chat.pin_generation;
                        paths(false, true, w, cx, move |s, files, w, cx| {
                            if generation == s.chat.pin_generation && !s.chat.busy() {
                                s.attach_chat(files, w, cx)
                            }
                        });
                        cx.notify();
                    })),
            );
        } else {
            menu = menu.child(
                label(tr!("folder.title"), 13., 20.)
                    .px(px(10.))
                    .font_weight(FontWeight::MEDIUM),
            );
            let mut list = col()
                .id("linked-folders")
                .max_h(px(232.))
                .overflow_y_scroll();
            for (i, dir) in self.chat.extra_dirs.iter() {
                let temp = self.chat.extra_dirs.temporary(i);
                let available = folders::available(dir);
                let title = dir
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let path = dir.display().to_string();
                let status = if !available {
                    tr!("folder.missing")
                } else if temp {
                    tr!("folder.temporary")
                } else {
                    tr!("chat.readonly")
                };
                list = list.child(
                    col()
                        .id(("folder-info", i))
                        .flex_shrink_0()
                        .p(px(8.))
                        .gap(px(2.))
                        .tooltip(tip(path.clone()))
                        .child(
                            row()
                                .gap(px(6.))
                                .child(icon("lock", 13.))
                                .child(label(title, 13., 18.).truncate().flex_1())
                                .when(!available && !temp, |d| {
                                    d.child(
                                        button(("relink", i))
                                            .h(px(24.))
                                            .disabled(busy)
                                            .child(tr!("folder.relink"))
                                            .on_click(cx.listener(move |s, _, w, cx| {
                                                s.choose_folders(Some(i), w, cx)
                                            })),
                                    )
                                })
                                .child(
                                    icon_btn(("forget", i), "x", p)
                                        .size(px(24.))
                                        .disabled(busy)
                                        .tooltip(tr!("common.remove_item"))
                                        .accessibility_label(tr!("common.remove_item"))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.change_folders(Some(i), vec![], false, cx)
                                        })),
                                ),
                        )
                        .child(label(path, 11., 16.).text_color(p.muted).truncate())
                        .child(
                            label(format!("external_{}/ · {status}", i + 1), 11., 16.)
                                .text_color(if available { p.secondary } else { p.danger }),
                        ),
                );
            }
            menu = menu.child(list);
        }
        menu = menu.child(
            menu_item("choose-folders", "folder-open", tr!("folder.add"), p)
                .disabled(busy)
                .on_click(cx.listener(|s, _, w, cx| s.choose_folders(None, w, cx))),
        );
        if !manage {
            menu = menu.child(
                menu_item("manage-folders", "settings", tr!("folder.manage"), p).on_click(
                    cx.listener(|s, e: &ClickEvent, _, cx| {
                        s.menu(Popup::LinkedFolders, e.position(), cx)
                    }),
                ),
            );
        }
        menu = menu.child(
            label(tr!("folder.notice"), 11., 16.)
                .text_color(p.muted)
                .whitespace_normal()
                .px(px(10.))
                .py(px(6.)),
        );
        let rows = if manage {
            5 + self.chat.extra_dirs.iter().count().min(3) * 3
        } else {
            6
        };
        (menu, rows, if manage { 348. } else { 288. })
    }

    pub(super) fn search_folders(&mut self, query: Option<String>, cx: &mut Context<Self>) {
        self.chat.matches = Matches::default();
        let Some(query) = query else { return };
        if !self.chat.extra_dirs.any() {
            return;
        }
        let dirs = self.chat.extra_dirs.clone();
        self.chat.matches.query = query.clone();
        self.chat.matches.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(95))
                .await;
            let matches = cx
                .background_spawn(async move {
                    let mut matches = Vec::new();
                    for (i, dir) in dirs.iter() {
                        if !folders::available(dir) {
                            continue;
                        }
                        let name = dir.file_name().unwrap_or_default().to_string_lossy();
                        for rel in folders::files(dir, None) {
                            let label = format!("{name}/{rel}");
                            let alias = format!("external_{}/{rel}", i + 1);
                            if (label.to_lowercase().contains(&query)
                                || alias.to_lowercase().contains(&query))
                                && folders::contents(dir, &rel).is_ok()
                            {
                                matches.push((label, alias));
                                if matches.len() == 12 {
                                    return matches;
                                }
                            }
                        }
                    }
                    matches
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.chat.matches.task = None;
                s.chat.matches.results = matches;
                cx.notify();
            });
        }));
    }

    pub(super) fn folder_completions(&self, query: &str, replace: Range<usize>) -> Vec<Completion> {
        let matches = &self.chat.matches;
        if matches.query != query {
            return vec![];
        }
        matches
            .results
            .iter()
            .map(|(name, alias)| Completion {
                label: name.clone(),
                desc: alias.clone(),
                replace: replace.clone(),
                kind: CompletionKind::Linked,
            })
            .collect()
    }
}
