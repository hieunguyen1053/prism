use super::*;
use crate::workspace::dialog::menu_item;
use gpui_component::Disableable;

impl Workspace {
    pub(in crate::workspace) fn show_timeline(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.side = Side::Files;
        self.timeline.open = true;
        self.timeline.hide_local = false;
        self.refresh_timeline(cx);
        cx.notify();
    }

    pub(in crate::workspace) fn timeline_shortcut(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> gpui_component::button::Button {
        button("open-local-history")
            .icon(icon("rotate-ccw-clock", 14.))
            .label("Open Local History")
            .tooltip("Show saved versions in Files → Timeline")
            .text_size(px(13.))
            .text_color(p.secondary)
            .h(px(32.))
            .px(px(10.))
            .on_click(cx.listener(|s, _, _, cx| s.show_timeline(cx)))
    }

    pub(in crate::workspace) fn can_create_history(&self) -> bool {
        let options = &self.settings.local_history;
        self.active_tab().is_some_and(|tab| {
            tab.editor.is_some()
                && tab.merge.is_none()
                && tab.syntax.text.len() <= options.max_bytes()
                && options.allows(&tab.rel).unwrap_or(false)
        })
    }

    pub(in crate::workspace) fn create_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab() {
            self.modal(Dialog::HistoryCreate(tab.rel.clone()), w, cx);
        }
    }

    pub(in crate::workspace) fn history_action(
        &mut self,
        action: Dialog,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let archive = Archive::new(&self.root);
        let name = if matches!(action, Dialog::HistoryCreate(_) | Dialog::HistoryRename(_)) {
            local_history::valid_name(name)?
        } else {
            String::new()
        };
        let (pending, message) = match action {
            Dialog::HistoryCreate(path) => {
                let tab = self
                    .active_tab()
                    .filter(|t| t.rel == path && t.editor.is_some())
                    .context("Select a text file.")?;
                let text = tab.disk_text();
                let options = self.settings.local_history.clone();
                ensure!(
                    options.allows(&path)? && text.len() <= options.max_bytes(),
                    "This file is too large or excluded by Local History settings."
                );
                self.show_timeline(cx);
                (
                    worker::submit(move || archive.create(&options, &path, &text, &name)),
                    "Local history entry created",
                )
            }
            Dialog::HistoryRename(item) => (
                worker::submit(move || archive.rename(&item.rel, &item.id, &name)),
                "Local history entry renamed",
            ),
            Dialog::HistoryDelete(item) => {
                if self.timeline.selected.as_ref() == Some(&item) {
                    self.timeline.selected = None;
                }
                if matches!(&self.tools.compare,Some(Comparison::Timeline(view)) if view.uses(&item))
                {
                    self.tools.compare = None;
                }
                (
                    worker::submit(move || archive.delete(&item.rel, &item.id)),
                    "Local history entry deleted",
                )
            }
            Dialog::HistoryClear => {
                self.timeline.selected = None;
                if matches!(&self.tools.compare, Some(Comparison::Timeline(_))) {
                    self.tools.compare = None;
                }
                (
                    worker::submit(move || archive.clear_project()),
                    "Local history deleted for this project",
                )
            }
            Dialog::HistoryRestore(path) => return self.restore_history(&path, w, cx),
            _ => unreachable!(),
        };
        self.dismiss(w, cx);
        self.history_result(pending, None, Some(message), cx);
        Ok(())
    }

    pub(in crate::workspace) fn timeline_menu(
        &self,
        mut menu: Div,
        filter: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = &self.timeline;
        if filter {
            for (git, name, checked) in [
                (false, "Local History", !t.hide_local),
                (true, "Git History", !t.hide_git),
            ] {
                if git && !t.has_git {
                    continue;
                }
                menu = menu.child(
                    menu_item(name, "", name, p)
                        .icon(icon("check", 14.).when(!checked, |i| i.opacity(0.)))
                        .role(Role::MenuItemCheckBox)
                        .accessibility_label(name)
                        .toggled(checked)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if git {
                                s.timeline.hide_git ^= true;
                                s.refresh_git_rows(cx);
                            } else {
                                s.timeline.hide_local ^= true;
                                s.refresh_local_rows(cx);
                            }
                            cx.notify();
                        })),
                );
            }
        } else {
            menu = menu
                .child(
                    menu_item("create-history", "plus", "Create Local History Entry…", p)
                        .disabled(!self.can_create_history())
                        .on_click(cx.listener(|s, _, w, cx| s.create_history(w, cx))),
                )
                .child(
                    menu_item("find-history", "search", "Find Entry to Restore…", p)
                        .on_click(cx.listener(|s, _, w, cx| s.modal(Dialog::HistorySearch, w, cx))),
                )
                .child(
                    menu_item("refresh-history", "refresh-cw", "Refresh Timeline", p).on_click(
                        cx.listener(|s, _, _, cx| {
                            s.menu = None;
                            s.refresh_timeline(cx);
                            cx.notify();
                        }),
                    ),
                )
                .child(div().h(px(1.)).my(px(4.)).bg(p.border))
                .child(
                    menu_item("history-settings", "settings", "Local History Settings", p)
                        .on_click(cx.listener(|s, _, w, cx| s.open_history_settings(w, cx))),
                )
                .child(
                    menu_item("clear-history", "trash", "Delete All Local History…", p)
                        .on_click(cx.listener(|s, _, w, cx| s.modal(Dialog::HistoryClear, w, cx))),
                );
        }
        div().absolute().inset_0().child(
            anchored()
                .anchor(Anchor::TopLeft)
                .attach(t.buttons.get()[usize::from(!filter)], Anchor::BottomLeft)
                .offset(point(px(0.), px(4.)))
                .snap_to_window_with_margin(px(6.))
                .child(menu.w(px(if filter { 164. } else { 246. }))),
        )
    }

    pub(in crate::workspace) fn version_menu(
        &self,
        mut menu: Div,
        item: &Version,
        at: Point<Pixels>,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let previous = self
            .timeline
            .rows
            .iter()
            .skip_while(|v| *v != item)
            .skip(1)
            .find(|v| v.author.is_some() == item.author.is_some())
            .cloned();
        let selected = self
            .timeline
            .selected
            .as_ref()
            .filter(|v| *v != item && v.rel == item.rel)
            .cloned();
        for (name, icon, mode) in [
            ("Open Contents", "file-text", Some(Mode::Contents)),
            ("Compare with File", "git-compare", Some(Mode::File)),
            (
                "Compare with Previous",
                "arrow-left",
                previous.map(Mode::With),
            ),
        ] {
            let version = item.clone();
            menu = menu.child(
                menu_item(name, icon, name, p)
                    .disabled(mode.is_none())
                    .when_some(mode, |b, mode| {
                        b.on_click(cx.listener(move |s, _, w, cx| {
                            s.open_version(version.clone(), mode.clone(), w, cx)
                        }))
                    }),
            );
        }
        let mut count = 6;
        if let Some(other) = selected {
            count += 1;
            let version = item.clone();
            menu = menu.child(
                menu_item(
                    "compare-selected",
                    "arrow-left-right",
                    "Compare with Selected",
                    p,
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.timeline.selected = None;
                    s.open_version(version.clone(), Mode::With(other.clone()), w, cx)
                })),
            );
        }
        let (choose, restore) = (item.clone(), item.clone());
        let marked = self.timeline.selected.as_ref() == Some(item);
        menu = menu
            .child(
                menu_item("choose-history", "", "Select for Compare", p)
                    .icon(icon("check", 14.).when(!marked, |i| i.opacity(0.)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.menu = None;
                        s.timeline.selected = (!marked).then(|| choose.clone());
                        cx.notify();
                    })),
            )
            .child(div().h(px(1.)).my(px(4.)).bg(p.border))
            .child(
                menu_item("timeline-restore", "rotate-ccw", "Restore Contents…", p).on_click(
                    cx.listener(move |s, _, w, cx| {
                        s.open_version(restore.clone(), Mode::Restore, w, cx)
                    }),
                ),
            );
        if item.author.is_none() {
            count += 2;
            let (rename, delete) = (item.clone(), item.clone());
            menu = menu
                .child(
                    menu_item("rename-history", "pencil", "Rename…", p).on_click(cx.listener(
                        move |s, _, w, cx| s.modal(Dialog::HistoryRename(rename.clone()), w, cx),
                    )),
                )
                .child(
                    menu_item("delete-history", "trash", "Delete…", p).on_click(cx.listener(
                        move |s, _, w, cx| s.modal(Dialog::HistoryDelete(delete.clone()), w, cx),
                    )),
                );
        }
        dialog::position_menu(menu, count, 232., at, w)
    }
}
