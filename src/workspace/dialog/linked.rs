//! Linked libraries are ordinary files to TeX and read-only snapshots in Prism.
use super::*;
use crate::{
    bibliography,
    zotero::{Client, Library, Link},
};
use gpui_component::Disableable as _;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(in crate::workspace) struct Linking {
    pub(super) choices: Option<Vec<Library>>,
    selected: usize,
    loading: Option<(Task<()>, Arc<AtomicBool>)>,
    transfer: Option<(String, Arc<AtomicBool>)>,
}

impl Linking {
    pub(super) fn creating(&self) -> bool {
        self.choices.is_some() && self.transfer.is_some()
    }

    pub(in crate::workspace) fn choosing(&self) -> bool {
        self.choices.is_some()
    }

    pub fn reset(&mut self) {
        if let Some((_, cancel)) = self.transfer.take() {
            cancel.store(true, Ordering::Release);
        }
        self.choices = None;
        if let Some((_, cancel)) = self.loading.take() {
            cancel.store(true, Ordering::Release);
        }
        self.selected = 0;
    }
    pub fn dismiss(&mut self) {
        if self.choices.is_some() {
            self.reset();
        }
    }
}
impl Drop for Linking {
    fn drop(&mut self) {
        self.reset();
    }
}

impl Workspace {
    fn select_zotero_source(&mut self, linked: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some((owner, _)) = self.settings.zotero_user.clone() else {
            return;
        };
        if self.linking.transfer.is_some() || self.linking.choices.is_some() == linked {
            return;
        }
        self.linking.dismiss();
        set_input(&self.entry, if linked { "zotero.bib" } else { "" }, w, cx);
        focus_input(&self.entry, w, cx);
        if linked {
            self.linking.choices = Some(vec![Library::personal(&owner)]);
            let cancel = Arc::new(AtomicBool::new(false));
            let stopped = cancel.clone();
            let task = cx.spawn(async move |view, cx| {
                let result = cx
                    .background_spawn(async move { Client::new(&owner)?.libraries(&stopped) })
                    .await;
                let _ = view.update(cx, |s, cx| {
                    s.linking.loading = None;
                    match result {
                        Ok(libraries) => s.linking.choices = Some(libraries),
                        Err(e) => s.error(e, cx),
                    }
                    cx.notify();
                });
            });
            self.linking.loading = Some((task, cancel));
        }
        cx.notify();
    }

    pub(super) fn file_sources(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut row = row().gap(px(4.)).p(px(3.)).rounded(px(7.)).bg(p.hover);
        for (linked, name) in [(false, tr!("zotero.empty")), (true, tr!("zotero.from"))] {
            let selected = linked == self.linking.choices.is_some();
            row = row.child(
                button(("file-source", linked as usize))
                    .flex_1()
                    .h(px(30.))
                    .rounded(px(5.))
                    .aria_selected(selected)
                    .disabled(self.linking.transfer.is_some())
                    .when(selected, |b| b.bg(p.card).border_1().border_color(p.border))
                    .label(name)
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.select_zotero_source(linked, w, cx)),
                    ),
            );
        }
        let mut group = col().gap(px(8.)).child(row);
        if let Some(libraries) = &self.linking.choices {
            let mut list = col()
                .id("zotero-sources")
                .max_h(px(142.))
                .overflow_y_scroll();
            for (i, lib) in libraries.iter().enumerate() {
                let selected = i == self.linking.selected;
                list = list.child(
                    button(("choose-library", i))
                        .w_full()
                        .h(px(32.))
                        .flex_shrink_0()
                        .aria_selected(selected)
                        .disabled(self.linking.transfer.is_some())
                        .child(
                            super::row()
                                .w_full()
                                .gap(px(8.))
                                .child(
                                    icon(if i == 0 { "user" } else { "users" }, 15.)
                                        .text_color(p.secondary),
                                )
                                .child(label(lib.label().to_string(), 13., 18.).flex_1().truncate())
                                .when(selected, |r| {
                                    r.child(icon("check", 16.).text_color(p.accent))
                                }),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.linking.selected = i;
                            cx.notify();
                        })),
                );
            }
            group = group.child(list).child(
                label(
                    if self.linking.loading.is_some() {
                        tr!("settings.libraries_progress")
                    } else if self.linking.transfer.is_some() {
                        tr!("zotero.downloading")
                    } else {
                        tr!("zotero.link_note")
                    },
                    13.,
                    18.,
                )
                .text_color(p.secondary)
                .whitespace_normal(),
            );
        }
        group
    }

    pub(super) fn create_link(
        &mut self,
        dir: &str,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let library = self
            .linking
            .choices
            .as_ref()
            .and_then(|v| v.get(self.linking.selected))
            .context(tr!("settings.connect_zotero"))?
            .clone();
        let path = joined(dir, name)?;
        ensure!(
            Kind::from_name(&path) == Some(Kind::Bib),
            "{}",
            tr!("zotero.extension")
        );
        let path = path.replace('/', std::path::MAIN_SEPARATOR_STR);
        ensure!(
            !project::project_path(&self.root, &path)?.try_exists()? && !self.links.contains(&path),
            "{}",
            tr!("dialog.exists")
        );
        self.download_link(path, library, true, w, cx)
    }

    fn download_link(
        &mut self,
        path: String,
        library: Library,
        creating: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let (owner, _) = self
            .settings
            .zotero_user
            .clone()
            .context(tr!("settings.connect_zotero"))?;
        ensure!(
            self.linking.transfer.is_none(),
            "{}",
            tr!("zotero.downloading")
        );
        if !creating {
            self.links
                .0
                .get(&path)
                .context(tr!("citations.refresh"))?
                .check(&owner, &project::read(&self.root, &path)?)?;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.linking.transfer = Some((path.clone(), cancel.clone()));
        let stop = cancel.clone();
        let user = owner.clone();
        let source = library.clone();
        cx.spawn_in(w, async move |view, cx| {
            let result = cx
                .background_spawn(async move { Client::new(&user)?.download(&source, &stop) })
                .await;
            let _ = view.update_in(cx, |s, w, cx| {
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                s.linking.transfer = None;
                let result = result
                    .and_then(|text| s.write_link(&path, owner, library, creating, &text, cx));
                match result {
                    Err(e) => s.error(e, cx),
                    Ok(()) => {
                        if creating {
                            s.dismiss(w, cx);
                        }
                        s.refresh_project(w, cx);
                        if creating {
                            if let Some((parent, _)) = path.rsplit_once(std::path::MAIN_SEPARATOR) {
                                s.open_dirs.insert(parent.into());
                            }
                            s.open_tab(path.clone(), w, cx);
                            s.bibliography_notice(&path, cx);
                        } else {
                            s.msg(tr!("zotero.refreshed", path = path), false, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        Ok(())
    }

    fn write_link(
        &mut self,
        path: &str,
        owner: String,
        library: Library,
        creating: bool,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            self.settings
                .zotero_user
                .as_ref()
                .is_some_and(|(id, _)| *id == owner),
            "{}",
            tr!("settings.connect_zotero")
        );
        ensure!(
            !self
                .tabs
                .iter()
                .any(|t| t.rel == path && (creating || t.dirty || t.merge.is_some()))
                && self.chat.review.for_file(path).is_none()
                && self
                    .store
                    .get::<Option<(String, String)>>(&self.recovery_key(path))
                    .is_none(),
            "{}",
            tr!("citations.conflict")
        );
        let previous = if creating {
            ensure!(!self.links.contains(path), "{}", tr!("dialog.exists"));
            None
        } else {
            let old = self.links.0.get(path).context(tr!("citations.refresh"))?;
            ensure!(old.library.id == library.id, "{}", tr!("citations.refresh"));
            let before = project::read(&self.root, path)?;
            old.check(&owner, &before)?;
            Some(before)
        };
        let mut next = self.links.clone();
        next.0
            .insert(path.to_string(), Link::new(owner, library, text));
        // Reserve the DB write first. A failed download or file replacement
        // leaves the old link and the old bytes available for another refresh.
        let tx = self.store.db.unchecked_transaction()?;
        next.save(&self.store, &self.root)?;
        bibliography::write_import(&self.root, path, previous.as_ref(), text)?;
        tx.commit()?;
        self.links = next;
        self.record_history(
            path,
            previous.as_deref(),
            Some(text),
            local_history::Source::Bibliography,
            cx,
        );
        Ok(())
    }

    fn unlink_bibliography(&mut self, path: &str, cx: &mut Context<Self>) -> Result<()> {
        let mut links = self.links.clone();
        links.0.remove(path);
        links.save(&self.store, &self.root)?;
        self.links = links;
        if let Some(editor) = self
            .tabs
            .iter()
            .find(|t| t.rel == path)
            .and_then(|t| t.editor.clone())
        {
            editor.update(cx, |e, cx| e.set_readonly(false, cx));
        }
        cx.notify();
        Ok(())
    }

    pub(in crate::workspace) fn linked_bar(
        &self,
        path: &str,
        link: &Link,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let path = path.to_string();
        let target = path.clone();
        let library = link.library.clone();
        let connected = self
            .settings
            .zotero_user
            .as_ref()
            .is_some_and(|(id, _)| id == &link.owner);
        let busy = self.linking.transfer.is_some();
        let loading = self
            .linking
            .transfer
            .as_ref()
            .is_some_and(|(name, _)| name == &path);
        row()
            .w_full()
            .px(px(12.))
            .gap(px(6.))
            .h(px(38.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.border)
            .bg(p.side)
            .child(icon("link", 15.).text_color(p.muted))
            .child(
                label(
                    format!("Zotero · {} · {}", library.label(), tr!("editor.read_only")),
                    12.,
                    18.,
                )
                .flex_1()
                .truncate()
                .text_color(p.secondary),
            )
            .child(
                button("refresh-bib")
                    .disabled(!connected || busy && !loading)
                    .px(px(7.))
                    .h(px(27.))
                    .child(if loading {
                        tr!("common.cancel")
                    } else {
                        tr!("zotero.refresh")
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if loading {
                            s.linking.reset();
                            cx.notify();
                            return;
                        }
                        if let Err(e) =
                            s.download_link(target.clone(), library.clone(), false, w, cx)
                        {
                            s.error(e, cx)
                        }
                    })),
            )
            .child(
                button("unlink-bib")
                    .disabled(busy)
                    .px(px(7.))
                    .h(px(27.))
                    .child(tr!("zotero.unlink"))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Err(e) = s.unlink_bibliography(&path, cx) {
                            s.error(e, cx)
                        }
                    })),
            )
    }
}

#[cfg(feature = "visual-tests")]
mod exercise;
