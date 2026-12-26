pub(super) mod citations;
mod editor_menu;
pub(super) mod linked;
pub(super) mod rename;
use super::*;
use gpui_component::{
    Disableable as _, Sizable as _,
    button::{Button, ButtonRounded, ButtonVariants as _},
};

fn joined(parent: &str, name: &str) -> Result<String> {
    ensure!(
        !name.is_empty() && !name.contains(['/', ':', '\\', '\0']) && !name.starts_with('.'),
        "{}",
        tr!("dialog.valid_name")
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
        ensure!(!self.chat.busy(), "{}", tr!("dialog.stop"));
        ensure!(
            !self.links.0.keys().any(|p| Path::new(p).starts_with(rel)),
            "{}",
            tr!("zotero.protected")
        );
        ensure!(
            !self.chat.review.files.iter().any(|p| inside(&p.path, rel)),
            "{}",
            tr!("dialog.review")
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
        let folder = self.root.join(old).is_dir();
        project::relocate(&self.root, old, new)?;
        self.move_history(old, new, folder, cx);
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
        self.timeline_file_changed(cx);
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
            Dialog::New(dir, false) if self.linking.choices.is_some() => {
                return self.create_link(&dir, name, w, cx);
            }
            Dialog::New(dir, folder) => {
                let name = if !folder && Path::new(name).extension().is_none() {
                    format!("{name}.tex")
                } else {
                    name.to_owned()
                };
                let rel = joined(&dir, &name)?;
                self.links.writable(&self.root, &rel)?;
                let path = project::project_path(&self.root, &rel)?;
                ensure!(!path.try_exists()?, "{}", tr!("dialog.exists"));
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
                self.trash_with_history(&old, cx)?;
                self.load_files(cx);
                for i in (0..self.tabs.len()).rev() {
                    if inside(&self.tabs[i].rel, &old) {
                        self.remove_tab(i, w, cx);
                    }
                }
                self.dismiss(w, cx);
            }
            Dialog::Conflict(rel) => {
                if let Some(i) = self.tabs.iter().position(|t| t.rel == rel) {
                    self.write_tab(i, true, cx)?;
                }
                self.dismiss(w, cx)
            }
            Dialog::HistoryCreate(_)
            | Dialog::HistoryRename(_)
            | Dialog::HistoryDelete(_)
            | Dialog::HistoryClear
            | Dialog::HistoryRestore(_) => {
                self.history_action(d, name, w, cx)?;
            }
            Dialog::GitTag(id) => {
                crate::vcs::branches::create_tag(&self.root, &id, name)?;
                self.refresh_tags(w, cx);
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
                ensure!(!name.is_empty(), "{}", tr!("dialog.choose"));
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
        if self.linking.creating() {
            return;
        }
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        if dialog == Dialog::HistorySearch {
            self.choose_history_search(w, cx);
        } else if dialog == Dialog::Search {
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
        if dialog == &Dialog::McpSetup {
            return self.mcp_setup_card(card, p, cx);
        }
        if dialog == &Dialog::Commands {
            return self.command_card(card, p, cx);
        }
        if dialog == &Dialog::ProjectSearch {
            return self.search_card(card, p, cx);
        }
        if dialog == &Dialog::HistorySearch {
            return self.history_search_dialog(card, p, cx);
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
                        .child(tr!("dialog.empty")),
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
                            .label(tr!(
                                "dialog.project_search",
                                shortcut = crate::runtime::shortcut_static("⇧⌘F", "Ctrl+Shift+F")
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
                "Prism v{}   ·   {}\n{}\n{}   ·   {}\n\n{}",
                env!("CARGO_PKG_VERSION"),
                crate::runtime::platform_label(),
                self.root.display(),
                crate::i18n::count("noun.files", self.files.len()),
                crate::i18n::count("noun.tabs", self.tabs.len()),
                self.build.logs.join("\n")
            );
            return overlay().child(
                card.w(px(760.))
                    .p(px(20.))
                    .gap(px(12.))
                    .child(title(tr!("dialog.debug")))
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
                            .child(tr!("dialog.copy"))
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
                                        label(tr!("dialog.full"), 16., 22.)
                                            .font_weight(FontWeight::MEDIUM),
                                    )
                                    .child(
                                        label(tr!("dialog.warning"), 13., 19.).text_color(p.muted),
                                    ),
                            ),
                    )
                    .child(
                        col()
                            .gap(px(12.))
                            .child(permission(
                                "file-text",
                                tr!("dialog.files"),
                                tr!("dialog.files_note"),
                            ))
                            .child(permission(
                                "globe",
                                tr!("dialog.internet"),
                                tr!("dialog.internet_note"),
                            ))
                            .child(permission(
                                "terminal",
                                tr!("dialog.terminal"),
                                tr!("dialog.terminal_note"),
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
                                    .child(tr!("common.cancel"))
                                    .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                            )
                            .child(
                                button("confirm-full-access")
                                    .bg(rgb(0xdc2626))
                                    .text_color(rgb(0xffffff))
                                    .h(px(36.))
                                    .px(px(16.))
                                    .child(tr!("dialog.enable"))
                                    .on_click(
                                        cx.listener(|s, _, w, cx| s.confirm_full_access(w, cx)),
                                    ),
                            ),
                    ),
            );
        }
        let (heading, desc, submit, editable) = match dialog {
            Dialog::Insert => return self.insert_card(p, cx),
            Dialog::New(parent, folder) => (
                match (*folder, parent.is_empty()) {
                    (true, true) => tr!("dialog.new_folder").into(),
                    (false, true) => tr!("dialog.new_file").into(),
                    (true, false) => tr!("dialog.folder_in", parent = parent),
                    (false, false) => tr!("dialog.file_in", parent = parent),
                },
                if *folder {
                    tr!("dialog.folder_name")
                } else {
                    tr!("dialog.file_name")
                },
                tr!("common.create"),
                true,
            ),
            Dialog::Rename(_) => (
                tr!("common.rename").into(),
                tr!("dialog.new_name"),
                tr!("common.rename"),
                true,
            ),
            Dialog::HistoryCreate(path) => (
                tr!("dialog.new_entry", file = basename(path)),
                tr!("dialog.name_entry"),
                tr!("common.create"),
                true,
            ),
            Dialog::HistoryRename(_) => (
                tr!("dialog.rename_entry").into(),
                tr!("dialog.rename_entry_note"),
                tr!("common.rename"),
                true,
            ),
            Dialog::HistoryDelete(item) => (
                tr!("dialog.delete_entry", entry = item.title),
                tr!("dialog.delete_entry_note"),
                tr!("common.remove"),
                false,
            ),
            Dialog::HistoryClear => (
                tr!("dialog.clear_history").into(),
                tr!("dialog.clear_history_note"),
                tr!("dialog.delete_all"),
                false,
            ),
            Dialog::HistoryRestore(path) => (
                tr!("dialog.restore_file", file = path),
                tr!("dialog.restore_file_note"),
                tr!("dialog.restore"),
                false,
            ),
            Dialog::DeleteChat(_) => (
                tr!("dialog.delete_session").into(),
                tr!("dialog.delete_session_note"),
                tr!("common.remove"),
                false,
            ),
            Dialog::RenameChat(_) => (
                tr!("dialog.rename_session").into(),
                tr!("dialog.new_name"),
                tr!("common.rename"),
                true,
            ),
            Dialog::Delete(name) => (
                tr!("dialog.delete", item = basename(name)),
                tr!("dialog.delete_note"),
                tr!("common.remove"),
                false,
            ),
            Dialog::GitTag(_) => (
                tr!("dialog.tag").into(),
                tr!("dialog.tag_note"),
                tr!("common.add"),
                true,
            ),
            Dialog::Restore(id) => (
                tr!("dialog.restore_revision", commit = &id[..8]),
                tr!("dialog.restore_revision_note"),
                tr!("dialog.restore"),
                false,
            ),
            Dialog::Conflict(rel) => (
                tr!("dialog.conflict", file = basename(rel)),
                tr!("dialog.conflict_note"),
                tr!("dialog.overwrite"),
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
                .child(tr!("common.cancel"))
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
                    .child(tr!("dialog.reload"))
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
                .when(
                    matches!(dialog, Dialog::New(_, false)) && self.settings.zotero_user.is_some(),
                    |s| s.child(self.file_sources(p, cx)),
                )
                .when(editable && !self.linking.creating(), |s| {
                    s.child(field(&self.entry, p))
                })
                .when(self.linking.creating(), |s| {
                    s.child(
                        label(value(&self.entry, cx), 14., 20.)
                            .truncate()
                            .text_color(p.secondary),
                    )
                })
                .child(
                    actions.child(
                        button("submit-dialog")
                            .disabled(self.linking.creating())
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
            .on_mouse_down_out(cx.listener(|v, e: &MouseDownEvent, _, cx| {
                // The trigger's click toggles this menu on release.
                let trigger = match v.menu {
                    Some((Popup::Compile, _)) => Some(v.preview.compile_buttons.get()[1]),
                    Some((Popup::OutlineFilter, _)) => Some(v.document_outline.filter_button.get()),
                    Some((Popup::TimelineFilter, _)) => Some(v.timeline.buttons.get()[0]),
                    Some((Popup::TimelineActions, _)) => Some(v.timeline.buttons.get()[1]),
                    Some((Popup::ProblemActions, _)) => Some(v.problem_menu_bounds()),
                    _ => None,
                };
                if trigger.is_some_and(|bounds| bounds.contains(&e.position)) {
                    return;
                }
                v.menu = None;
                cx.notify()
            }));
        let (mut count, mut width) = (3, 178.);
        match popup {
            Popup::TimelineFilter => return self.timeline_menu(menu, true, p, cx),
            Popup::TimelineActions => return self.timeline_menu(menu, false, p, cx),
            Popup::TimelineEntry(item) => return self.version_menu(menu, item, *at, p, w, cx),
            Popup::OutlineFilter => return self.outline_menu(menu, p, cx),
            Popup::ProblemActions => return self.problem_menu(menu, p, cx),
            Popup::NewChat => {
                count = 1;
                menu = menu.child(
                    menu_item(
                        "new-chat-item",
                        "message-square-plus",
                        tr!("command.new_chat"),
                        p,
                    )
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.menu = None;
                        s.new_chat(w, cx);
                    })),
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
                        ("file-plus", tr!("dialog.new_file")),
                        ("folder-plus", tr!("dialog.new_folder")),
                        ("upload", tr!("dialog.import")),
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
                    if !add && local_history::supported(folder) {
                        count += 1;
                        width = 190.;
                        let path = folder.clone();
                        menu = menu.child(
                            menu_item(
                                "open-timeline",
                                "rotate-ccw-clock",
                                tr!("dialog.timeline"),
                                p,
                            )
                            .on_click(cx.listener(
                                move |s, _, w, cx| {
                                    s.menu = None;
                                    s.open_tab(path.clone(), w, cx);
                                    s.show_timeline(cx);
                                },
                            )),
                        );
                    }
                    for (i, (sym, name)) in [
                        ("pencil", tr!("common.rename")),
                        ("folder-open", tr!("dialog.reveal")),
                        ("trash", tr!("common.remove")),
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
            Popup::Snapshot(i) => return self.version_actions(menu, *i, *at, p, w, cx),
            Popup::Version(id) => {
                count = 3;
                width = 199.;
                let (restore, tag, copy) = (id.clone(), id.clone(), id.clone());
                menu = menu
                    .child(
                        menu_item(
                            "restore-commit",
                            "rotate-ccw",
                            tr!("dialog.preview_restore"),
                            p,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| s.preview_restore(&restore, cx))),
                    )
                    .child(
                        menu_item("tag-commit", "plus", tr!("dialog.create_tag"), p).on_click(
                            cx.listener(move |s, _, w, cx| {
                                s.modal(Dialog::GitTag(tag.clone()), w, cx)
                            }),
                        ),
                    )
                    .child(div().my(px(4.)).h(px(1.)).bg(p.border))
                    .child(
                        menu_item("copy-commit", "copy", tr!("dialog.copy_sha"), p).on_click(
                            cx.listener(move |s, _, _, cx| {
                                s.menu = None;
                                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                cx.notify();
                            }),
                        ),
                    );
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
            Popup::McpAccess => {
                count = 2;
                width = 216.;
                menu = self.mcp_access_menu(menu, p, cx);
            }
            Popup::Compile => {
                let draft = self.build.draft;
                let name = tr!("dialog.draft");
                let item = menu_item("draft-mode", "", name, p)
                    .icon(icon("check", 14.).when(!draft, |i| i.opacity(0.)))
                    .role(Role::MenuItemCheckBox)
                    .accessibility_label(name)
                    .toggled(draft)
                    .tooltip(tr!("dialog.draft_note"))
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.run_command(crate::menus::Command::Draft, w, cx);
                    }));
                return div().absolute().inset_0().child(
                    anchored()
                        .attach(Bounds::new(*at, Size::default()), Anchor::BottomLeft)
                        .offset(point(px(0.), px(4.)))
                        .snap_to_window_with_margin(px(6.))
                        .child(menu.w(px(226.)).child(item)),
                );
            }
            Popup::Zoom(inline) => {
                let inline = *inline;
                let zooms = preview::zooms();
                count = zooms.len();
                width = 154.;
                for (i, (zoom, name)) in zooms.iter().copied().enumerate() {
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
                        label(tr!("dialog.suggestions"), 13., 32.)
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
                    menu_item("editor-actions", "", tr!("dialog.actions"), p)
                        .on_click(cx.listener(move |s, _, _, cx| s.menu(Popup::Editor, at, cx))),
                );
            }
            Popup::Editor => return self.editor_menu(menu, *at, p, w, cx),
            Popup::Model | Popup::Effort | Popup::Permission | Popup::Chat(_) => {
                (menu, count, width) = self.chat_menu(menu, popup, p, cx);
            }
        }
        position_menu(menu, count, width, *at, w)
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
