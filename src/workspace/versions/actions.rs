use super::*;
use gpui_component::button::ButtonVariants as _;

fn action_name(action: &'static str) -> &'static str {
    match action {
        "Update" => tr!("insert.update"),
        "Restore" => tr!("dialog.restore"),
        "Remove" => tr!("common.remove"),
        other => other,
    }
}

impl Workspace {
    pub(in crate::workspace) fn version_actions(
        &self,
        mut menu: Div,
        i: usize,
        at: Point<Pixels>,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        use dialog::menu_item;
        let Some(v) = self.versions.as_ref().and_then(|v| v.items.get(i)) else {
            return div();
        };
        menu = menu
            .child(
                menu_item("label-snapshot", "tag", tr!("version.label"), p)
                    .on_click(cx.listener(move |s, _, w, cx| s.edit_version_label(i, None, w, cx))),
            )
            .child(
                menu_item("download-snapshot", "download", tr!("version.download"), p)
                    .on_click(cx.listener(move |s, _, _, cx| s.download_version(i, cx))),
            )
            .child(
                menu_item(
                    "compare-snapshot",
                    "arrow-left-right",
                    tr!("version.compare"),
                    p,
                )
                .on_click(cx.listener(move |s, _, _, cx| s.begin_compare(i, cx))),
            )
            .child(
                menu_item(
                    "restore-snapshot",
                    "rotate-ccw-clock",
                    tr!("version.restore"),
                    p,
                )
                .on_click(cx.listener(move |s, _, _, cx| s.preview_snapshot_restore(i, None, cx))),
            );
        let mut labels = col()
            .id("snapshot-labels")
            .max_h(px(160.))
            .overflow_y_scroll();
        for (n, name) in v.labels.iter().enumerate() {
            let old = name.clone();
            let remove = name.clone();
            labels = labels.child(
                row()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(p.border)
                    .gap(px(2.))
                    .child(
                        spacer().child(
                            menu_item(("edit-label", n), "pencil", name.clone(), p)
                                .tooltip(tr!("version.rename"))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.edit_version_label(i, Some(old.clone()), w, cx)
                                })),
                        ),
                    )
                    .child(
                        icon_btn(("remove-label", n), "x", p)
                            .size(px(26.))
                            .tooltip(tr!("version.remove"))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.change_version_label(i, Some(remove.clone()), None, w, cx)
                            })),
                    ),
            );
        }
        dialog::position_menu(menu.child(labels), 4 + v.labels.len().min(5), 268., at, w)
    }

    pub(super) fn begin_compare(&mut self, i: usize, cx: &mut Context<Self>) {
        self.select_version(i, cx);
        if let Some(v) = &mut self.versions {
            v.choosing = true;
        }
        cx.notify();
    }

    pub(super) fn edit_version_label(
        &mut self,
        i: usize,
        old: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let Some(state) = &mut self.versions else {
            return;
        };
        let initial = old.clone().unwrap_or_default();
        state.sheet = Some(Sheet::Label(i, old));
        set_input(&self.entry, initial.clone(), w, cx);
        focus_input(&self.entry, w, cx);
        self.entry.update(cx, |field, cx| {
            field.set_selected_range(0..initial.len(), cx)
        });
        cx.notify();
    }

    pub(in crate::workspace) fn submit_version_label(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Sheet::Label(i, old)) = self.versions.as_ref().and_then(|v| v.sheet.as_ref())
        else {
            return;
        };
        self.change_version_label(*i, old.clone(), Some(value(&self.entry, cx)), w, cx);
    }

    fn change_version_label(
        &mut self,
        i: usize,
        old: Option<String>,
        new: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let Some(v) = self.versions.as_mut() else {
            return;
        };
        let Some(item) = v.items.get(i) else {
            return;
        };
        let id = item.id;
        let archive = Archive::new(&self.root);
        let previous = v.sheet.replace(Sheet::Working(tr!("comments.saving")));
        let request = self.version_request;
        self.focus.focus(w, cx);
        let task = worker::submit(move || archive.change_label(id, old.as_deref(), new.as_deref()));
        cx.spawn_in(w, async move |this, cx| {
            let result = task.result().await;
            let _ = this.update_in(cx, |s, w, cx| {
                let Some(v) = s.versions.as_mut().filter(|_| s.version_request == request) else {
                    return;
                };
                match result {
                    Ok(()) => {
                        v.sheet = None;
                        s.load_project_history(Some(id), cx);
                    }
                    Err(error) => {
                        // Keep the user's text intact on validation failure.
                        v.sheet = previous;
                        if v.sheet.is_some() {
                            focus_input(&s.entry, w, cx);
                        }
                        s.error(error, cx);
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn download_version(&mut self, i: usize, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(version) = self.versions.as_ref().and_then(|v| v.items.get(i)).cloned() else {
            return;
        };
        let name = format!(
            "{}-{}.zip",
            self.root.file_name().unwrap_or_default().to_string_lossy(),
            version.id
        );
        let rx = cx.prompt_for_new_path(&self.root, Some(&name));
        let archive = Archive::new(&self.root);
        cx.spawn(async move |this, cx| {
            let outcome = match rx.await {
                Ok(Ok(Some(path))) => {
                    cx.background_spawn(async move { archive.export_version(&version, &path) })
                        .await
                }
                Ok(Err(e)) => Err(e),
                _ => return,
            };
            let _ = this.update(cx, |s, cx| match outcome {
                Ok(()) => s.msg(tr!("version.saved"), false, cx),
                Err(e) => s.error(e, cx),
            });
        })
        .detach();
        cx.notify();
    }

    fn check_restore(&self) -> Result<()> {
        self.ready_for_checkout()?;
        ensure!(!self.collaboration.busy, "{}", tr!("version.wait"));
        Ok(())
    }

    pub(super) fn preview_snapshot_restore(
        &mut self,
        i: usize,
        only: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        if let Err(e) = self.check_restore() {
            self.error(e, cx);
            return;
        }
        let Some(v) = self.versions.as_mut() else {
            return;
        };
        let Some(item) = v.items.get(i).cloned() else {
            return;
        };
        let name = only
            .clone()
            .unwrap_or_else(|| tr!("history.project").into());
        let description = tr!(
            "version.confirm",
            name = name,
            time = v.title(i, self.settings.local_history.enabled)
        );
        v.sheet = Some(Sheet::Working(tr!("version.checking")));
        let request = self.version_request;
        let archive = Archive::new(&self.root);
        let options = self.settings.local_history.clone();
        let task = worker::submit(move || {
            archive.prepare_project_restore(&options, &item, only.as_deref())
        });
        cx.spawn(async move |this, cx| {
            let result = task.result().await;
            let _ = this.update(cx, |s, cx| {
                let Some(v) = s.versions.as_mut().filter(|_| request == s.version_request) else {
                    return;
                };
                if !matches!(v.sheet, Some(Sheet::Working(_))) {
                    return;
                }
                match result {
                    Ok(plan) => v.sheet = Some(Sheet::Confirm(plan, description)),
                    Err(e) => {
                        v.sheet = None;
                        s.error(e, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::workspace) fn undo_project_restore(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.versions.is_some() || self.dialog.is_some() || self.hub.is_some() {
            return;
        }
        if let Err(e) = self.check_restore() {
            self.error(e, cx);
            return;
        }
        let Some((_, plan)) = self.undo_restore.take() else {
            return;
        };
        self.notice = None;
        self.versions = Some(State::new(w.focused(cx), String::new()));
        self.apply_project_restore(plan, true, w, cx);
    }

    pub(super) fn apply_project_restore(
        &mut self,
        plan: Plan,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let check = self.check_restore().and_then(|_| {
            for change in &plan.changes {
                let path = change.path.replace('/', std::path::MAIN_SEPARATOR_STR);
                self.links.writable(&self.root, &path)?;
                let draft = self
                    .store
                    .get::<Option<(String, String)>>(&self.recovery_key(&path));
                ensure!(draft.is_none(), "{}", tr!("version.draft", file = path));
            }
            Ok(())
        });
        if let Err(e) = check {
            if undo {
                self.back_to_editor(w, cx);
            }
            self.error(e, cx);
            return;
        }
        let Some(v) = self.versions.as_mut() else {
            return;
        };
        // A scheduled auto-compile must not observe a partly restored project.
        self.build.scheduled = None;
        v.restoring = true;
        v.sheet = Some(Sheet::Working(if undo {
            tr!("version.undoing")
        } else {
            tr!("version.restoring")
        }));
        let archive = Archive::new(&self.root);
        let options = self.settings.local_history.clone();
        let removed = plan.removed();
        let reverse = plan.reverse();
        let task = worker::submit(move || archive.restore_project(&options, &plan));
        cx.spawn_in(w, async move |this, cx| {
            let result = task.result().await;
            let _ = this.update_in(cx, |s, w, cx| {
                if let Some(v) = &mut s.versions {
                    v.restoring = false;
                    v.sheet = None;
                }
                match result {
                    Ok(()) => {
                        s.back_to_editor(w, cx);
                        s.after_checkout(&removed, w, cx);
                        // Closed chapters, bibliographies and figures also affect the PDF.
                        if s.settings.realtime && s.build.job.is_none() && !s.build.root.is_empty()
                        {
                            s.compile(false, w, cx);
                        }
                        s.refresh_timeline(cx);
                        s.refresh_git_view(w, cx);
                        if undo {
                            s.msg(tr!("version.undone"), false, cx);
                        } else {
                            s.show_notice(tr!("version.restored"), false, 10, cx);
                            s.undo_restore = Some((s.next_notice, reverse));
                        }
                    }
                    Err(e) => {
                        if undo {
                            s.back_to_editor(w, cx);
                        } else {
                            s.load_project_history(None, cx);
                        }
                        s.error(e, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::workspace) fn version_sheet(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let v = self.versions.as_ref()?;
        let sheet = v.sheet.as_ref()?;
        let mut card = col()
            .w(px(480.))
            .max_w(relative(0.95))
            .rounded(px(16.))
            .bg(p.card)
            .shadow(panel_shadows().to_vec())
            .p(px(22.))
            .gap(px(14.));
        let mut footer = row().gap(px(8.)).justify_end().child(
            button("version-cancel")
                .h(px(32.))
                .px(px(14.))
                .child(tr!("common.cancel"))
                .on_click(cx.listener(|s, _, w, cx| {
                    if let Some(v) = &mut s.versions {
                        v.sheet = None;
                    }
                    s.focus.focus(w, cx);
                    cx.notify()
                })),
        );
        let primary = button("version-confirm")
            .primary()
            .px(px(16.))
            .h(px(34.))
            .bg(p.btn)
            .text_color(p.btn_text);
        match sheet {
            Sheet::Working(text) => return Some(overlay().child(card.child(title(*text)))),
            Sheet::Label(i, old) => {
                card = card
                    .child(
                        title(if old.is_some() {
                            tr!("version.rename")
                        } else {
                            tr!("version.label")
                        })
                        .text_size(px(16.)),
                    )
                    .child(label(stamp(v.items.get(*i)?), 13., 18.).text_color(p.secondary))
                    .child(field(&self.entry, p));
                footer = footer.child(
                    primary
                        .child(if old.is_some() {
                            tr!("version.save_label")
                        } else {
                            tr!("version.add_label")
                        })
                        .on_click(cx.listener(|s, _, w, cx| s.submit_version_label(w, cx))),
                );
            }
            Sheet::Confirm(plan, description) => {
                let mut list = col()
                    .id("restore-files")
                    .max_h(px(220.))
                    .overflow_y_scroll();
                for change in &plan.changes {
                    list = list.child(
                        row()
                            .h(px(28.))
                            .flex_shrink_0()
                            .child(
                                label(change.path.clone(), 13., 18.)
                                    .flex_1()
                                    .truncate()
                                    .text_ellipsis_middle(),
                            )
                            .child(label(action_name(change.action()), 12., 18.).text_color(
                                if change.action() == "Remove" {
                                    rgb(if p.dark { 0xfca5a5 } else { 0xb4232b }).into()
                                } else {
                                    p.secondary
                                },
                            )),
                    );
                }
                let count = crate::i18n::count("noun.files", plan.changes.len());
                card = card
                    .child(
                        title(description.clone())
                            .text_size(px(16.))
                            .whitespace_normal(),
                    )
                    .child(label(count, 13., 18.).text_color(p.secondary))
                    .child(list)
                    .child(
                        label(tr!("version.note"), 13., 19.)
                            .text_color(p.secondary)
                            .whitespace_normal(),
                    );
                footer = footer.child(primary.child(tr!("dialog.restore")).on_click(cx.listener(
                    |s, _, w, cx| {
                        if let Some(Sheet::Confirm(plan, _)) =
                            s.versions.as_mut().and_then(|v| v.sheet.take())
                        {
                            s.apply_project_restore(plan, false, w, cx)
                        }
                    },
                )));
            }
        }
        Some(overlay().child(card.child(footer)))
    }
}
