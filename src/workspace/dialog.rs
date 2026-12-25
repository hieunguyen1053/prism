pub(super) mod citations;
pub(super) mod rename;
use super::*;
use gpui_component::{
    Sizable as _,
    button::{Button, ButtonRounded, ButtonVariants as _},
};

fn joined(parent: &str, name: &str) -> Result<String> {
    ensure!(
        !name.is_empty() && !name.contains(['/', ':', '\\', '\0']) && !name.starts_with('.'),
        "Choose a valid name."
    );
    Ok(if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    })
}
fn inside(file: &str, dir: &str) -> bool {
    file == dir || file.strip_prefix(dir).is_some_and(|s| s.starts_with('/'))
}

impl Workspace {
    fn check_file_action(&self, rel: &str) -> Result<()> {
        ensure!(
            !self.chat.busy(),
            "Stop the current reply before moving or deleting files."
        );
        ensure!(
            !self.chat.review.files.iter().any(|p| inside(&p.path, rel)),
            "Review the suggested changes to this item first."
        );
        Ok(())
    }
    pub(super) fn move_into(
        &mut self,
        old: &str,
        dir: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if inside(dir, old) || old.rsplit_once('/').map(|v| v.0).unwrap_or("") == dir {
            return Ok(());
        }
        let new = joined(dir, basename(old))?;
        self.relocate_item(old, &new, w, cx)?;
        self.open_dirs.insert(dir.to_owned());
        Ok(())
    }
    fn relocate_item(
        &mut self,
        old: &str,
        new: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if old == new {
            return Ok(());
        }
        self.check_file_action(old)?;
        self.save_all(cx)?;
        let changes_root = inside(&self.build.root, old);
        history::snapshot(&self.root, "[files] Before move")?;
        project::relocate(&self.root, old, new)?;
        let rename = |name: &str| {
            if inside(name, old) {
                name.replacen(old, new, 1)
            } else {
                name.to_owned()
            }
        };
        self.open_dirs = self.open_dirs.drain().map(|d| rename(&d)).collect();
        for i in (0..self.tabs.len()).rev() {
            if !inside(&self.tabs[i].rel, old) {
                continue;
            }
            let rel = rename(&self.tabs[i].rel);
            self.tabs[i].rel = rel.clone();
            if let Some(p) = &mut self.tabs[i].inline {
                p.file = rel.clone();
            }
            if Kind::from_name(&rel) != Some(self.tabs[i].kind) {
                if let Some(p) = &mut self.tabs[i].inline {
                    p.clear(w, cx)
                }
                if let Some(img) = self.tabs[i].image.take() {
                    img.remove_asset(cx);
                }
                match self.read_tab(rel, self.tabs[i].large, w, cx) {
                    Ok(t) => self.tabs[i] = t,
                    Err(_) => self.remove_tab(i, w, cx),
                }
            }
        }
        self.load_files(cx);
        if changes_root {
            self.interrupt_build(cx);
            self.build.root.clear();
            self.preview.clear(w, cx);
            self.start_preview(w, cx);
        }
        self.tools.compare = None;
        self.record(&format!("[files] Moved {old} to {new}"), cx);
        cx.notify();
        Ok(())
    }
    pub(super) fn import_files(&mut self, files: Vec<PathBuf>, dir: &str, cx: &mut Context<Self>) {
        let mut imported = 0;
        for path in files {
            match project::import(&self.root, &path, dir) {
                Ok(_) => imported += 1,
                Err(e) => self.error(e, cx),
            }
        }
        if imported > 0 {
            self.open_dirs.insert(dir.to_string());
            self.load_files(cx);
            self.record("[files] Imported files", cx);
            cx.notify();
        }
    }
    fn search_results(&self, cx: &App) -> Vec<String> {
        let query = value(&self.search, cx).to_lowercase();
        self.files
            .iter()
            .filter(|f| f.kind != Kind::Folder && f.name().to_lowercase().contains(query.trim()))
            .take(if query.trim().is_empty() {
                10
            } else {
                usize::MAX
            })
            .map(|f| f.rel.clone())
            .collect()
    }
    fn change_file(
        &mut self,
        d: Dialog,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        match d {
            Dialog::New(dir, folder) => {
                let name = if !folder && Path::new(name).extension().is_none() {
                    format!("{name}.tex")
                } else {
                    name.to_owned()
                };
                let rel = joined(&dir, &name)?;
                let path = project::project_path(&self.root, &rel)?;
                ensure!(
                    !path.try_exists()?,
                    "A file or folder with this name already exists"
                );
                if folder {
                    fs::create_dir(path)?;
                } else {
                    fs::File::create_new(path)?;
                }
                self.open_dirs.insert(dir);
                self.load_files(cx);
                self.dismiss(w, cx);
                if !folder {
                    self.open_tab(rel.clone(), w, cx);
                }
                self.record(&format!("[files] Created {rel}"), cx);
            }
            Dialog::Rename(old) => {
                let dir = old.rsplit_once('/').map(|v| v.0).unwrap_or("");
                let new = joined(dir, name)?;
                self.relocate_item(&old, &new, w, cx)?;
                self.dismiss(w, cx);
            }
            Dialog::Delete(old) => {
                self.check_file_action(&old)?;
                self.save_all(cx)?;
                let file = project::project_path(&self.root, &old)?;
                history::snapshot(&self.root, "[files] Before delete")?;
                trash::delete(&file)
                    .map_err(|e| anyhow::anyhow!("Could not move to the system Trash: {e}"))?;
                self.load_files(cx);
                for i in (0..self.tabs.len()).rev() {
                    if inside(&self.tabs[i].rel, &old) {
                        self.remove_tab(i, w, cx);
                    }
                }
                self.record(&format!("[files] Deleted {old}"), cx);
                self.dismiss(w, cx);
            }
            Dialog::Conflict(rel) => {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.rel == rel) {
                    history::snapshot(&self.root, "[save] Before overwrite")?;
                    t.write(&self.root, true)?;
                    self.store.set(&self.recovery_key(&rel), &())?;
                }
                self.dismiss(w, cx)
            }
            Dialog::Label(id) => {
                history::label(&self.root, &id, name, false)?;
                self.reload_history(cx);
                self.dismiss(w, cx)
            }
            Dialog::Restore(id) => {
                self.restore_version(&id, w, cx)?;
                self.dismiss(w, cx)
            }
            Dialog::DeleteChat(i) => {
                self.delete_chat(i, w, cx)?;
                self.dismiss(w, cx)
            }
            Dialog::RenameChat(i) => {
                ensure!(!name.is_empty(), "Choose a title");
                self.rename_chat(i, name, cx);
                self.dismiss(w, cx)
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn cancel_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss(w, cx);
        if self.finish_insert(cx)
            && let Some(editor) = self.active_editor()
        {
            editor.update(cx, |field, cx| field.focus(w, cx));
        }
    }
    pub(super) fn submit_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        if dialog == Dialog::Search {
            if let Some(rel) = self.search_results(cx).get(self.search_index) {
                self.dismiss(w, cx);
                self.open_tab(rel.clone(), w, cx);
            }
        } else if let Err(e) = self.change_file(dialog, value(&self.entry, cx).trim(), w, cx) {
            self.error(e, cx)
        }
    }
    pub(super) fn move_search(&mut self, delta: isize, cx: &mut Context<Self>) {
        let max = self.search_results(cx).len();
        if max > 0 {
            self.search_index =
                (self.search_index as isize + delta).rem_euclid(max as isize) as usize;
            cx.notify()
        }
    }
    pub(super) fn render_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let dialog = self.dialog.as_ref().unwrap();
        let card = col()
            .w(px(448.))
            .max_w(relative(0.95))
            .bg(if p.dark { p.code } else { p.card })
            .rounded(px(24.))
            .shadow(panel_shadows().to_vec())
            .on_mouse_down_out(cx.listener(|s, _, w, cx| s.dismiss(w, cx)));
        if dialog == &Dialog::Commands {
            return self.command_card(card, p, cx);
        }
        if dialog == &Dialog::ProjectSearch {
            return self.search_card(card, p, cx);
        }
        if dialog == &Dialog::Search {
            let files = self.search_results(cx);
            let mut list = col()
                .id("results")
                .max_h(px(320.))
                .p(px(8.))
                .overflow_y_scroll()
                .gap(px(4.));
            if files.is_empty() {
                list = list.child(
                    center()
                        .py(px(24.))
                        .text_color(p.muted)
                        .child("No files found"),
                );
            }
            for (i, rel) in files.into_iter().enumerate() {
                list = list.child(
                    row()
                        .id(("match", i))
                        .w_full()
                        .h(px(36.))
                        .flex_shrink_0()
                        .rounded(px(8.))
                        .px(px(12.))
                        .gap(px(8.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.hover))
                        .when(
                            self.search_index == i && !value(&self.search, cx).is_empty(),
                            |s| s.bg(p.active),
                        )
                        .child(icon("file-text", 16.).text_color(p.muted))
                        .child(label(basename(&rel).to_string(), 14., 20.).truncate())
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.dismiss(w, cx);
                            v.open_tab(rel.clone(), w, cx)
                        })),
                );
            }
            return overlay().child(
                card.child(
                    row()
                        .mx(px(16.))
                        .mt(px(16.))
                        .mb(px(8.))
                        .h(px(36.))
                        .gap(px(8.))
                        .px(px(12.))
                        .border_1()
                        .border_color(p.border)
                        .rounded(px(18.))
                        .bg(p.hover)
                        .child(icon("search", 16.).text_color(p.muted))
                        .child(
                            spacer().child(
                                Input::new(&self.search)
                                    .appearance(false)
                                    .p_0()
                                    .text_size(px(14.)),
                            ),
                        ),
                )
                .child(list)
                .child(
                    row().px(px(12.)).pb(px(10.)).child(
                        button("search-project-text")
                            .label(crate::runtime::shortcut_static(
                                "Search project text    ⇧⌘F",
                                "Search project text    Ctrl+Shift+F",
                            ))
                            .on_click(
                                cx.listener(|s, _, w, cx| s.modal(Dialog::ProjectSearch, w, cx)),
                            ),
                    ),
                )
                .child(
                    icon_btn("close-search", "x", p)
                        .absolute()
                        .top(px(17.))
                        .right(px(18.))
                        .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                ),
            );
        }
        if dialog == &Dialog::Doi {
            return self.doi_card(card, p, cx);
        }
        if dialog == &Dialog::Citations {
            return self.citation_card(card, p, cx);
        }
        if dialog == &Dialog::RenameSymbol {
            return self.rename_card(card, p, cx);
        }
        if dialog == &Dialog::Debug {
            let info = format!(
                "Prism v{}   ·   {}\n{}\n{} files   ·   {} open tabs\n\n{}",
                env!("CARGO_PKG_VERSION"),
                crate::runtime::platform_label(),
                self.root.display(),
                self.files.len(),
                self.tabs.len(),
                self.build.logs.join("\n")
            );
            return overlay().child(
                card.w(px(760.))
                    .p(px(20.))
                    .gap(px(12.))
                    .child(title("Debug Log"))
                    .child(
                        col()
                            .id("debug-log")
                            .h(px(410.))
                            .overflow_y_scroll()
                            .font_family(MONO)
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .child(info.clone()),
                    )
                    .child(
                        button("copy-logs")
                            .bg(p.btn)
                            .text_color(p.btn_text)
                            .h(px(34.))
                            .child("Copy Log")
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(info.clone()))
                            }),
                    ),
            );
        }
        if dialog == &Dialog::Symbols {
            return self.symbols_card(p, cx);
        }
        if dialog == &Dialog::FullAccess {
            let permission = |symbol: &str, name: &str, detail: &str| {
                row()
                    .gap(px(10.))
                    .items_start()
                    .child(icon(symbol, 16.).text_color(p.secondary))
                    .child(
                        col()
                            .flex_1()
                            .gap(px(2.))
                            .child(label(name, 13., 18.).font_weight(FontWeight::MEDIUM))
                            .child(label(detail, 12., 17.).text_color(p.muted)),
                    )
            };
            return overlay().child(
                card.p(px(24.))
                    .gap(px(18.))
                    .child(
                        row()
                            .gap(px(12.))
                            .items_start()
                            .child(
                                div()
                                    .size(px(36.))
                                    .rounded_full()
                                    .bg(rgb(0xdc2626).opacity(0.12))
                                    .child(icon("shield-alert", 18.).text_color(rgb(0xdc2626))),
                            )
                            .child(
                                col()
                                    .flex_1()
                                    .gap(px(5.))
                                    .child(
                                        label("Turn on Full Access?", 16., 22.)
                                            .font_weight(FontWeight::MEDIUM),
                                    )
                                    .child(
                                        label(
                                            "Prism can run commands and change files anywhere on this computer without asking.",
                                            13.,
                                            19.,
                                        )
                                        .text_color(p.muted),
                                    ),
                            ),
                    )
                    .child(
                        col()
                            .gap(px(12.))
                            .child(permission(
                                "file-text",
                                "Files and folders",
                                "Read, create, change, upload, or delete files anywhere on this computer.",
                            ))
                            .child(permission(
                                "globe",
                                "Internet access",
                                "Commands can reach websites and send data.",
                            ))
                            .child(permission(
                                "terminal",
                                "Terminal commands",
                                "Run commands, install software, and change system settings.",
                            )),
                    )
                    .child(
                        row()
                            .w_full()
                            .justify_end()
                            .gap(px(8.))
                            .child(
                                button("cancel-full-access")
                                    .border_1()
                                    .border_color(p.border)
                                    .h(px(36.))
                                    .px(px(16.))
                                    .child("Cancel")
                                    .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                            )
                            .child(
                                button("confirm-full-access")
                                    .bg(rgb(0xdc2626))
                                    .text_color(rgb(0xffffff))
                                    .h(px(36.))
                                    .px(px(16.))
                                    .child("Enable Full Access")
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        s.confirm_full_access(w, cx)
                                    })),
                            ),
                    ),
            );
        }
        let (heading, desc, submit, editable) = match dialog {
            Dialog::Insert => return self.insert_card(p, cx),
            Dialog::New(parent, folder) => (
                format!(
                    "New {}{}",
                    if *folder { "Folder" } else { "File" },
                    if parent.is_empty() {
                        String::new()
                    } else {
                        format!(" in {parent}")
                    }
                ),
                if *folder {
                    "Enter the folder name."
                } else {
                    "Enter a file name."
                },
                "Create",
                true,
            ),
            Dialog::Rename(_) => ("Rename".into(), "Enter the new name.", "Rename", true),
            Dialog::DeleteChat(_) => (
                "Delete Session?".into(),
                "This will permanently delete the session and its transcript.",
                "Delete",
                false,
            ),
            Dialog::RenameChat(_) => (
                "Rename Session".into(),
                "Enter the new name.",
                "Rename",
                true,
            ),
            Dialog::Delete(name) => (
                format!("Delete {}?", basename(name)),
                "This will move the item to the Trash.",
                "Delete",
                false,
            ),
            Dialog::Label(_) => (
                "Add label".into(),
                "Give this version a label.",
                "Add",
                true,
            ),
            Dialog::Restore(_) => (
                "Restore this version?".into(),
                "Current changes will be saved in version history first.",
                "Restore",
                false,
            ),
            Dialog::Conflict(rel) => (
                format!("{} changed on disk", basename(rel)),
                "Overwrite the external changes with your edits or reload from disk.",
                "Overwrite",
                false,
            ),
            Dialog::FullAccess => unreachable!(),
            _ => unreachable!(),
        };
        let mut actions = row().w_full().justify_end().gap(px(8.)).child(
            button("cancel-dialog")
                .border_1()
                .border_color(p.border)
                .h(px(36.))
                .px(px(16.))
                .child("Cancel")
                .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
        );
        if let Dialog::Conflict(rel) = dialog {
            let rel = rel.clone();
            actions = actions.child(
                button("reload")
                    .border_1()
                    .border_color(p.border)
                    .h(px(36.))
                    .px(px(16.))
                    .child("Reload")
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some(i) = s.tabs.iter().position(|t| t.rel == rel) {
                            let restore = (|| {
                                s.archive_draft(&s.tabs[i])?;
                                // Check the disk file before dropping the recovery record.
                                project::read(&s.root, &rel)?;
                                s.store.set(&s.recovery_key(&rel), &())?;
                                s.read_tab(rel.clone(), false, w, cx)
                            })();
                            match restore {
                                Ok(tab) => {
                                    s.tabs[i] = tab;
                                    s.dismiss(w, cx)
                                }
                                Err(e) => s.error(e, cx),
                            }
                        }
                    })),
            );
        }
        overlay().child(
            card.p(px(24.))
                .gap(px(18.))
                .child(
                    col()
                        .gap(px(6.))
                        .child(label(heading, 16., 20.).font_weight(FontWeight::MEDIUM))
                        .child(label(desc, 14., 20.).text_color(p.muted)),
                )
                .when(editable, |s| s.child(field(&self.entry, p)))
                .child(
                    actions.child(
                        button("submit-dialog")
                            .bg(p.btn)
                            .text_color(p.btn_text)
                            .h(px(36.))
                            .px(px(16.))
                            .child(submit)
                            .when(editable && value(&self.entry, cx).trim().is_empty(), |s| {
                                s.opacity(0.4)
                            })
                            .on_click(cx.listener(|s, _, w, cx| s.submit_dialog(w, cx))),
                    ),
                ),
        )
    }
}

pub(super) fn menu_item(
    id: impl Into<ElementId>,
    symbol: &str,
    name: impl Into<SharedString>,
    _p: Palette,
) -> Button {
    button(id)
        .ghost()
        .compact()
        .small()
        .w_full()
        .h(px(32.))
        .px(px(10.))
        .gap(px(9.))
        .rounded(ButtonRounded::Small)
        .text_size(px(13.))
        .when(!symbol.is_empty(), |s| s.icon(icon(symbol, 14.)))
        .child(label(name, 13., 18.).flex_1().truncate())
}
impl Workspace {
    pub(super) fn render_menu(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let (popup, at) = self.menu.as_ref().unwrap();
        let selector_menu = matches!(popup, Popup::Model | Popup::Effort | Popup::Permission);
        let shadow = if selector_menu {
            vec![BoxShadow::new(px(0.), px(4.), rgba(0x0000000d).into()).blur_radius(px(8.))]
        } else {
            panel_shadows().to_vec()
        };
        let mut menu = col()
            .occlude()
            .rounded(px(if selector_menu { 16. } else { 13. }))
            .bg(if selector_menu {
                p.panel_control
            } else {
                p.card
            })
            .text_color(p.text)
            .border_1()
            .border_color(p.border)
            .p(px(if selector_menu { 6. } else { 5. }))
            .shadow(shadow)
            .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                v.menu = None;
                cx.notify()
            }));
        let (mut count, mut width) = (3, 178.);
        match popup {
            Popup::Insert => (menu, count, width) = self.insert_menu(menu, p, cx),
            Popup::NewChat => {
                count = 1;
                menu = menu.child(
                    menu_item("new-chat-item", "message-square-plus", "New Chat", p).on_click(
                        cx.listener(|s, _, w, cx| {
                            s.menu = None;
                            s.new_chat(w, cx);
                        }),
                    ),
                );
            }
            Popup::Add(folder) | Popup::File(folder) => {
                let is_file = matches!(popup, Popup::File(_));
                let add = !is_file
                    || self
                        .files
                        .iter()
                        .any(|f| f.rel == *folder && f.kind == Kind::Folder);
                if add {
                    for (i, (sym, name)) in [
                        ("file-plus", "New File"),
                        ("folder-plus", "New Folder"),
                        ("upload", "Import File"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let parent = folder.clone();
                        menu = menu.child(menu_item(("add", i), sym, name, p).on_click(
                            cx.listener(move |v, _, w, cx| {
                                v.menu = None;
                                if i < 2 {
                                    v.modal(Dialog::New(parent.clone(), i == 1), w, cx)
                                } else {
                                    let target = parent.clone();
                                    paths(false, true, w, cx, move |v, files, _, cx| {
                                        v.import_files(files, &target, cx)
                                    });
                                }
                            }),
                        ));
                    }
                }
                if is_file {
                    count = if add { 6 } else { 3 };
                    for (i, (sym, name)) in [
                        ("pencil", "Rename"),
                        ("folder-open", "Reveal in Finder"),
                        ("trash", "Delete"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let rel = folder.clone();
                        menu = menu.child(menu_item(("file-menu", i), sym, name, p).on_click(
                            cx.listener(move |s, _, w, cx| {
                                s.menu = None;
                                match i {
                                    0 => s.modal(Dialog::Rename(rel.clone()), w, cx),
                                    1 => {
                                        cx.reveal_path(&s.root.join(&rel));
                                        cx.notify()
                                    }
                                    _ => s.modal(Dialog::Delete(rel.clone()), w, cx),
                                }
                            }),
                        ));
                    }
                }
            }
            Popup::History => return self.render_history(p, w, cx),
            Popup::Version(id) => {
                count = 3;
                width = 199.;
                let (restore, tag, copy) = (id.clone(), id.clone(), id.clone());
                menu = menu
                    .child(
                        menu_item("restore-snapshot", "rotate-ccw", "Restore this version", p)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.modal(Dialog::Restore(restore.clone()), w, cx)
                            })),
                    )
                    .child(
                        menu_item("label-snapshot", "plus", "Add label", p).on_click(cx.listener(
                            move |s, _, w, cx| s.modal(Dialog::Label(tag.clone()), w, cx),
                        )),
                    )
                    .child(div().my(px(4.)).h(px(1.)).bg(p.border))
                    .child(menu_item("copy-snapshot", "copy", "Copy SHA", p).on_click(
                        cx.listener(move |s, _, _, cx| {
                            s.menu = None;
                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                            cx.notify();
                        }),
                    ));
            }
            Popup::ImageZoom => {
                count = pictures::SCALES.len();
                width = 122.;
                for (i, level) in pictures::SCALES.iter().copied().enumerate() {
                    let active = self.active_tab().is_some_and(|t| t.image_zoom == level);
                    menu = menu.child(
                        menu_item(
                            ("picture-scale", i),
                            if active { "check" } else { "" },
                            format!("{:.0}%", level * 100.),
                            p,
                        )
                        .when(!active, |s| s.pl(px(33.)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.menu = None;
                            s.image_zoom(level, cx)
                        })),
                    );
                }
            }
            Popup::OpenEditor => {
                count = pictures::EDITORS.len();
                for (i, editor) in pictures::EDITORS.iter().enumerate() {
                    menu = menu.child(
                        menu_item(("external", i), "", editor.name, p)
                            .on_click(cx.listener(move |s, _, _, cx| s.external_editor(i, cx))),
                    );
                }
            }
            Popup::Zoom(inline) => {
                let inline = *inline;
                count = preview::ZOOMS.len();
                width = 154.;
                for (i, (zoom, name)) in preview::ZOOMS.iter().copied().enumerate() {
                    let active = self.pdf_ref(inline).is_some_and(|v| v.zoom == zoom);
                    menu = menu.child(
                        menu_item(("zoom", i), if active { "check" } else { "" }, name, p)
                            .when(!active, |s| s.pl(px(33.)))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.menu = None;
                                s.set_zoom(inline, zoom, cx)
                            })),
                    );
                }
            }
            Popup::Spelling(word) => {
                count = word.guesses.len().max(1) + 1;
                width = 224.;
                if word.guesses.is_empty() {
                    menu = menu.child(
                        label("No suggestions", 13., 32.)
                            .px(px(10.))
                            .text_color(p.muted),
                    );
                }
                for (i, guess) in word.guesses.iter().enumerate() {
                    let item = word.clone();
                    let guess = guess.clone();
                    menu = menu.child(menu_item(("spelling", i), "", guess.clone(), p).on_click(
                        cx.listener(move |s, _, w, cx| s.correct_word(&item, &guess, w, cx)),
                    ));
                }
                let at = *at;
                menu = menu.child(
                    menu_item("editor-actions", "", "Editing actions…", p)
                        .on_click(cx.listener(move |s, _, _, cx| s.menu(Popup::Editor, at, cx))),
                );
            }
            Popup::Editor => {
                let math = self
                    .active_tab()
                    .is_some_and(|t| matches!(t.kind, Kind::Tex | Kind::Style));
                count = 11 + usize::from(math);
                width = 256.;
                if self.selected_text(cx).is_some() {
                    count += 1;
                    menu = menu.child(
                        menu_item("discussion", "message-square", "Comment on selection", p)
                            .on_click(cx.listener(|s, _, w, cx| s.open_collaboration(true, w, cx))),
                    );
                }
                for (i, (name, sym, _, _)) in editor::WRAPS.iter().copied().enumerate() {
                    if matches!(i, 3 | 6) {
                        menu = menu.child(div().my(px(4.)).h(px(1.)).bg(p.border));
                    }
                    menu = menu.child(menu_item(("wrap", i), sym, name, p).on_click(cx.listener(
                        move |s, _, w, cx| {
                            s.menu = None;
                            s.wrap(i, w, cx)
                        },
                    )));
                }
                if math {
                    menu = menu.child(
                        menu_item(
                            "symbol-palette",
                            "sigma",
                            crate::runtime::shortcut_static(
                                "Math symbols    ⇧⌘L",
                                "Math symbols    Ctrl+Shift+L",
                            ),
                            p,
                        )
                        .on_click(cx.listener(|s, _, w, cx| s.modal(Dialog::Symbols, w, cx))),
                    );
                }
                menu = menu
                    .child(
                        menu_item("proof", "spell-check", "Proofread with AI", p).on_click(
                            cx.listener(|v, _, w, cx| {
                                v.menu = None;
                                v.selection_prompt(
                                    "Proofread and fix any errors in this text",
                                    w,
                                    cx,
                                )
                            }),
                        ),
                    )
                    .child(
                        menu_item("forward", "locate-fixed", "Show in PDF", p).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.menu = None;
                                if let Some(t) = v.active_tab()
                                    && let Some(e) = &t.editor
                                {
                                    let rel = t.rel.clone();
                                    let line = e.read(cx).cursor_position().line as usize + 1;
                                    v.panel = Panel::Pdf;
                                    if !v.preview.show_line(&rel, line) {
                                        v.msg("Recompile to enable SyncTeX", true, cx)
                                    }
                                }
                                cx.notify()
                            }),
                        ),
                    );
                if self
                    .active_tab()
                    .is_some_and(|t| matches!(t.kind, Kind::Tex | Kind::Bib | Kind::Style))
                {
                    count += 1;
                    menu = menu.child(
                        menu_item("rename-symbol", "pencil", "Rename symbol…   F2", p)
                            .on_click(cx.listener(|s, _, w, cx| s.open_rename(false, w, cx))),
                    );
                    if self.rename.can_undo() {
                        count += 1;
                        menu = menu.child(
                            menu_item("undo-rename", "undo-2", "Revert last rename…", p)
                                .on_click(cx.listener(|s, _, w, cx| s.open_rename(true, w, cx))),
                        );
                    }
                }
                if self.active_tab().is_some_and(|t| t.kind == Kind::Tex) {
                    count += 1;
                    menu = menu.child(
                        menu_item("citation", "search", "Find reference…", p)
                            .on_click(cx.listener(|s, _, w, cx| s.open_citations(w, cx))),
                    );
                }
                if self
                    .active_tab()
                    .is_some_and(|t| matches!(t.kind, Kind::Tex | Kind::Bib))
                {
                    count += 1;
                    menu = menu.child(
                        menu_item("doi", "book-open", "Import from DOI…", p)
                            .on_click(cx.listener(|s, _, w, cx| s.open_doi(w, cx))),
                    );
                }
            }
            Popup::Model | Popup::Effort | Popup::Permission | Popup::Research | Popup::Chat(_) => {
                (menu, count, width) = self.chat_menu(menu, popup, p, cx);
            }
        }
        let menu = position_menu(menu, count, width, *at, w);
        if self.history_popover() {
            div()
                .absolute()
                .inset_0()
                .child(self.render_history(p, w, cx))
                .child(menu)
        } else {
            menu
        }
    }
}

pub(super) fn position_menu(
    menu: Div,
    count: usize,
    width: f32,
    at: Point<Pixels>,
    w: &Window,
) -> Div {
    let screen = w.viewport_size();
    let x = (f32::from(at.x) - 15.).clamp(6., (f32::from(screen.width) - width - 6.).max(6.));
    let height = count as f32 * 32. + 16.;
    let y = f32::from(at.y) + 10.;
    let top = if y + height > f32::from(screen.height) {
        (y - height - 18.).max(6.)
    } else {
        y
    };
    menu.absolute().top(px(top)).left(px(x)).w(px(width))
}
