//! Local reference search works even before a user connects an account.
use super::controls::line;
use super::*;
use gpui_component::Disableable as _;

impl SettingsWindow {
    pub(super) fn update_references(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut zotero::Options),
    ) {
        let Some(project) = self.project.as_ref().and_then(|p| p.view.upgrade()) else {
            return;
        };
        let result = project.update(cx, |s, cx| {
            let mut options = s.reference_options.clone();
            edit(&mut options);
            if options == s.reference_options {
                return Ok(());
            }
            options.save(&s.store, &s.root)?;
            let revoke = s.reference_options.scope(&s.settings, true).is_some()
                && (s.reference_options.scope(&s.settings, true)
                    != options.scope(&s.settings, true)
                    || s.reference_options.main != options.main);
            s.reference_options = options;
            if revoke {
                s.invalidate_reference_access(cx);
            } else if s.dialog != Some(Dialog::Doi) {
                s.citations.clear();
                if s.dialog == Some(Dialog::Citations) {
                    s.dialog = None;
                }
            }
            cx.notify();
            Ok::<_, anyhow::Error>(())
        });
        if let Err(e) = result {
            self.prefs.begin_status(Service::Zotero);
            self.prefs.fail(e.to_string());
        }
        cx.notify();
    }

    pub(super) fn bibliography_choices(&self, cx: &App) -> Vec<(String, String)> {
        let mut options = vec![(String::new(), tr!("zotero.auto").to_owned())];
        if let Some(view) = self.project.as_ref().and_then(|p| p.view.upgrade()) {
            let s = view.read(cx);
            options.extend(
                s.files
                    .iter()
                    .filter(|f| f.kind == Kind::Bib && !s.links.contains(&f.rel))
                    .map(|f| (f.rel.clone(), f.rel.clone())),
            );
        }
        options
    }

    pub(super) fn reference_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut body = col()
            .w_full()
            .pt(px(14.))
            .flex_shrink_0()
            .child(section_label(tr!("zotero.search"), p));
        let Some((target, project)) = self
            .project
            .as_ref()
            .and_then(|p| p.view.upgrade().map(|v| (p, v)))
        else {
            return body
                .child(label(tr!("settings.open_project"), 13., 20.).text_color(p.secondary));
        };
        let s = project.read(cx);
        let options = s.reference_options.clone();
        let path = target.root.display().to_string();
        let mut modes = row()
            .gap(px(2.))
            .p(px(2.))
            .bg(p.hover)
            .rounded(px(5.))
            .flex_shrink_0();
        for (name, simple) in [
            (tr!("zotero.simple"), true),
            (tr!("zotero.advanced"), false),
        ] {
            let active = options.simple == simple;
            modes = modes.child(
                button(("reference-mode", simple as usize))
                    .label(name)
                    .aria_selected(active)
                    .small()
                    .h(px(26.))
                    .px(px(9.))
                    .rounded(px(4.))
                    .when(active, |b| b.bg(p.card).border_1().border_color(p.border))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.update_references(cx, |o| {
                            o.simple = simple;
                            if simple {
                                for a in o.accounts.values_mut() {
                                    a.agent = false;
                                }
                            }
                        })
                    })),
            );
        }
        let main = options
            .main
            .as_ref()
            .filter(|path| {
                self.bibliography_choices(cx)
                    .iter()
                    .any(|(id, _)| id == *path)
            })
            .cloned()
            .unwrap_or_else(|| tr!("zotero.auto").to_string());
        body = body
            .child(
                line(p)
                    .child(
                        label(path, 13., 18.)
                            .text_color(p.secondary)
                            .flex_1()
                            .truncate()
                            .text_ellipsis_start(),
                    )
                    .child(modes),
            )
            .child(
                line(p)
                    .child(title(tr!("zotero.main")).flex_1())
                    .child(menu_choice("main-bib", main, p, cx)),
            );
        let Some((id, _)) = self
            .settings
            .zotero_user
            .clone()
            .filter(|_| !options.simple)
        else {
            return body;
        };
        let selection = options.accounts.get(&id).cloned().unwrap_or_default();
        let owner = id.clone();
        let include = option_row(tr!("zotero.include"), tr!("zotero.include_note"), p).child(
            Switch::new("zotero-include")
                .accessibility_label(tr!("zotero.include"))
                .checked(selection.enabled)
                .on_change(cx.listener(move |s, enabled, w, cx| {
                    s.update_references(cx, |o| {
                        let a = o.accounts.entry(owner.clone()).or_default();
                        a.enabled = *enabled;
                        if !a.enabled {
                            a.agent = false;
                        }
                        if a.enabled && a.libraries.is_empty() {
                            a.libraries.push(zotero::Library::personal(&owner));
                        }
                    });
                    if *enabled {
                        s.connection(Network::Libraries(owner.clone()), w, cx);
                    }
                })),
        );
        #[cfg(feature = "visual-tests")]
        let include = self.track_control("include-zotero", include);
        body = body.child(include);
        if !selection.enabled {
            return body;
        }
        let owner = id.clone();
        body = body.child(
            line(p)
                .child(title(tr!("zotero.libraries")).flex_1())
                .child(
                    action("load-libraries", tr!("zotero.refresh"), p)
                        .disabled(self.prefs.busy)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.connection(Network::Libraries(owner.clone()), w, cx)
                        })),
                ),
        );
        let mut libraries = self.prefs.libraries.clone();
        if libraries.is_empty() {
            libraries.push(zotero::Library::personal(&id));
            libraries.extend(
                selection
                    .libraries
                    .iter()
                    .filter(|l| l.id.starts_with("group:"))
                    .cloned(),
            );
        }
        for (i, lib) in libraries.into_iter().enumerate() {
            let owner = id.clone();
            let checked = selection.libraries.iter().any(|l| l.id == lib.id);
            let choice = row()
                .py(px(6.))
                .pl(px(12.))
                .gap(px(8.))
                .child(icon(if i == 0 { "user" } else { "users" }, 15.).text_color(p.muted))
                .child(label(lib.label().to_owned(), 13., 19.).flex_1().truncate())
                .child(
                    Switch::new(("library", i))
                        .accessibility_label(lib.label().to_owned())
                        .checked(checked)
                        .on_change(cx.listener(move |s, checked, _, cx| {
                            s.update_references(cx, |o| {
                                let a = o.accounts.entry(owner.clone()).or_default();
                                a.libraries.retain(|l| l.id != lib.id);
                                if *checked {
                                    a.libraries.push(lib.clone());
                                }
                                if a.libraries.is_empty() {
                                    a.agent = false;
                                }
                            })
                        })),
                );
            #[cfg(feature = "visual-tests")]
            let choice = self.track_control(
                if i == 0 {
                    "personal-library"
                } else {
                    "group-library"
                },
                choice,
            );
            body = body.child(choice);
        }
        let grant = option_row(tr!("zotero.agent"), tr!("zotero.agent_note"), p)
            .mt(px(10.))
            .child(
                Switch::new("zotero-agent")
                    .accessibility_label(tr!("zotero.agent"))
                    .disabled(selection.libraries.is_empty())
                    .checked(selection.agent)
                    .on_change(cx.listener(move |s, enabled, _, cx| {
                        s.update_references(cx, |o| {
                            o.accounts.entry(id.clone()).or_default().agent = *enabled;
                        })
                    })),
            );
        #[cfg(feature = "visual-tests")]
        let grant = self.track_control("assistant-zotero", grant);
        body.child(grant)
    }
}
