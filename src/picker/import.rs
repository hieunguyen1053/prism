use super::*;
use crate::github;
use gpui_component::{Disableable as _, scroll::Scrollbar};

pub(super) struct Import {
    pub(super) query: Entity<InputState>,
    repositories: Vec<github::Repository>,
    selected: Option<usize>,
    loading: bool,
    pub(super) cloning: bool,
    request: u64,
    message: String,
    scroll: UniformListScrollHandle,
}

impl Import {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Picker>) -> Self {
        let query = cx.new(|cx| localized_input("input.search_owner", w, cx));
        cx.subscribe(&query, |s, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && !s.github.cloning {
                s.github.selected = None;
                s.github.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
        })
        .detach();
        Self {
            query,
            repositories: vec![],
            selected: None,
            loading: false,
            cloning: false,
            request: 0,
            message: String::new(),
            scroll: UniformListScrollHandle::new(),
        }
    }
}

impl Picker {
    pub(super) fn refresh_repositories(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.github;
        state.request += 1;
        state.loading = false;
        state.selected = None;
        state.repositories.clear();
        state.message.clear();
        cx.notify();
        let Some(account) = self.settings.github_user.clone() else {
            return;
        };
        if self.step != Step::GitHub || state.cloning {
            return;
        }
        let request = state.request;
        state.loading = true;
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_spawn(async move { account.repositories() })
                .await;
            let _ = this.update_in(cx, |s, _, cx| {
                let state = &mut s.github;
                if state.request != request {
                    return;
                }
                state.loading = false;
                match result {
                    Ok(repositories) => state.repositories = repositories,
                    Err(error) => state.message = error.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn import_repository(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.github;
        let Some(account) = self.settings.github_user.clone() else {
            return;
        };
        let Some(repo) = state
            .selected
            .and_then(|index| state.repositories.get(index))
            .cloned()
        else {
            return;
        };
        if state.cloning || state.loading {
            return;
        }
        let parent = self.folder.clone();
        state.cloning = true;
        state.message.clear();
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let owner = account.clone();
            let result = cx
                .background_spawn(async move { account.import(&repo, &parent) })
                .await;
            let _ = this.update_in(cx, |s, w, cx| {
                s.github.cloning = false;
                if s.settings.github_user.as_ref() != Some(&owner) {
                    s.refresh_repositories(w, cx);
                    s.github.message = match result {
                        Ok(root) => tr!("import.cloned", path = root.display()),
                        Err(error) => error.to_string(),
                    };
                } else {
                    match result {
                        Ok(root) => {
                            let _ = s.store.set("last_folder", &s.folder);
                            s.launch(root, None, w, cx);
                        }
                        Err(error) => s.github.message = error.to_string(),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn import_panel(
        &self,
        layout: &gallery::Layout,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let panel = layout
            .content()
            .child(gallery::heading(tr!("import.title")));
        let state = &self.github;
        let Some(user) = self.settings.github_user.as_ref() else {
            return panel.child(
                col()
                    .gap(px(16.))
                    .p(px(28.))
                    .items_center()
                    .child(icon("github", 28.).text_color(p.secondary))
                    .child(title(tr!("import.connect")))
                    .child(
                        label(tr!("import.intro"), 14., 20.)
                            .whitespace_normal()
                            .text_center()
                            .text_color(p.secondary),
                    )
                    .child(
                        button("github-connect")
                            .h(px(36.))
                            .px(px(16.))
                            .bg(p.btn)
                            .text_color(p.btn_text)
                            .child(tr!("import.github"))
                            .on_click(cx.listener(|s, _, w, cx| {
                                crate::workspace::settings::open_github(s.store.clone(), w, cx)
                            })),
                    )
                    .child(
                        label(state.message.clone(), 12., 18.)
                            .whitespace_normal()
                            .text_color(p.secondary),
                    ),
            );
        };
        let query = state.query.read(cx).value().trim().to_ascii_lowercase();
        let indices: Vec<_> = state
            .repositories
            .iter()
            .enumerate()
            .filter_map(|(i, repo)| {
                repo.full_name
                    .to_ascii_lowercase()
                    .contains(&query)
                    .then_some(i)
            })
            .collect();
        let busy = state.loading || state.cloning;
        let mut results = div()
            .id("github-results")
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(p.card)
            .rounded(px(10.))
            .border_1()
            .border_color(p.border)
            .overflow_hidden();
        if indices.is_empty() {
            let message = if state.loading {
                tr!("import.loading")
            } else if !state.message.is_empty() {
                tr!("import.error")
            } else if state.repositories.is_empty() {
                tr!("import.empty")
            } else {
                tr!("import.no_matches")
            };
            results = results.child(
                center()
                    .size_full()
                    .child(label(message, 13., 18.).text_color(p.secondary)),
            );
        } else {
            let items = uniform_list(
                "github-repos",
                indices.len(),
                cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|i| {
                            let index = *indices.get(i)?;
                            let repo = s.github.repositories.get(index)?;
                            Some(
                                row()
                                    .id(("github-repo", index))
                                    .w_full()
                                    .h(px(38.))
                                    .px(px(10.))
                                    .gap(px(8.))
                                    .cursor_pointer()
                                    .hover(move |r| r.bg(p.hover))
                                    .when(s.github.selected == Some(index), |r| r.bg(p.active))
                                    .child(icon("git-branch", 14.).text_color(p.muted))
                                    .child(
                                        label(repo.full_name.clone(), 13., 19.).flex_1().truncate(),
                                    )
                                    .child(
                                        label(
                                            if repo.private {
                                                tr!("common.private")
                                            } else {
                                                tr!("common.public")
                                            },
                                            12.,
                                            17.,
                                        )
                                        .text_color(p.secondary),
                                    )
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        if !v.github.cloning {
                                            v.github.selected = Some(index);
                                            v.github.message.clear();
                                            cx.notify();
                                        }
                                    })),
                            )
                        })
                        .collect()
                }),
            )
            .track_scroll(&state.scroll)
            .size_full();
            results = results
                .child(items)
                .child(Scrollbar::vertical(&state.scroll));
        }
        let selected = state.selected.and_then(|i| state.repositories.get(i));
        let dest = selected
            .and_then(|r| r.full_name.split_once('/'))
            .map(|(_, name)| self.folder.join(name));
        let destination = dest.as_ref().unwrap_or(&self.folder);
        let target = destination.display().to_string();
        let caption = if target.chars().count() > 38 {
            let last = destination
                .parent()
                .and_then(|path| path.parent())
                .and_then(|base| destination.strip_prefix(base).ok())
                .unwrap_or(destination);
            format!("…/{}", last.display())
        } else {
            target.clone()
        };
        panel.child(
            col()
                .flex_1()
                .min_h_0()
                .pt(px(20.))
                .gap(px(12.))
                .child(
                    row()
                        .gap(px(8.))
                        .child(title(format!("@{}", user.login)).flex_1().truncate())
                        .child(
                            icon_btn("github-reload", "refresh-cw", p)
                                .tooltip(tr!("import.refresh"))
                                .disabled(busy)
                                .on_click(cx.listener(|s, _, w, cx| s.refresh_repositories(w, cx))),
                        ),
                )
                .child(field(&state.query, p))
                .child(results)
                .child(
                    row()
                        .gap(px(8.))
                        .child(
                            col()
                                .id("github-destination")
                                .tooltip(tip(target))
                                .min_w_0()
                                .flex_1()
                                .child(
                                    label(tr!("import.folder"), 12., 17.).text_color(p.secondary),
                                )
                                .child(label(caption, 13., 18.).truncate()),
                        )
                        .child(
                            button("github-folder")
                                .h(px(32.))
                                .px(px(12.))
                                .bg(p.hover)
                                .child(tr!("import.choose"))
                                .disabled(busy)
                                .on_click(cx.listener(|_, _, w, cx| {
                                    paths(true, false, w, cx, |s, mut paths, _, cx| {
                                        if let Some(path) = paths.pop() {
                                            s.folder = path;
                                            s.github.message.clear();
                                            cx.notify();
                                        }
                                    })
                                })),
                        ),
                )
                .when(!state.message.is_empty(), |c| {
                    c.child(
                        label(state.message.clone(), 12., 18.)
                            .whitespace_normal()
                            .text_color(p.secondary),
                    )
                })
                .child(
                    button("github-clone")
                        .h(px(38.))
                        .w_full()
                        .bg(p.btn)
                        .text_color(p.btn_text)
                        .child(if state.cloning {
                            tr!("import.cloning")
                        } else {
                            tr!("import.clone")
                        })
                        .disabled(busy || selected.is_none())
                        .on_click(cx.listener(|s, _, w, cx| s.import_repository(w, cx))),
                ),
        )
    }
}

#[cfg(feature = "visual-tests")]
impl Picker {
    pub(super) async fn exercise_import(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> anyhow::Result<()> {
        use crate::workspace::settings;
        use anyhow::ensure;
        let top = crate::menus::height();
        d.shot("new-project")?;
        d.click(92., 273. + top).await?;
        ensure!(d.read(|s, _| s.step == Step::GitHub)?, "Import from GitHub");
        Self::expect_size(d, DEFAULT_SIZE).await?;
        d.shot("github-import-connect")?;
        d.click(708., 250. + top).await?;
        d.until("GitHub integration in Settings", |_, cx| {
            settings::current(cx).is_some()
        })
        .await?;
        let (handle, view) = d.read(|_, cx| settings::current(cx))?.unwrap();
        let mut settings_cx = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut prefs = crate::exercise::Driver::new(view, &mut settings_cx);
        prefs.frame().await?;
        ensure!(prefs.read(|s, _| s.on_settings_page("GitHub"))?);
        prefs.shot("github-settings")?;
        prefs.key("escape").await?;
        ensure!(
            prefs.read(|s, _| s.on_settings_page("settings.integrations")
                && s.has_control("GitHub")
                && !s.has_control("Advanced Git")
                && !s.has_control("GitHub Sync"))?,
            "The picker offers account settings without project actions"
        );
        prefs.setting("settings.general").await?;
        prefs.dispatch_key(crate::runtime::shortcut_static("cmd-w", "ctrl-w"))?;
        d.until("Return to import", |_, cx| settings::current(cx).is_none())
            .await?;

        // Keep the GUI run offline. Exercise the real filter and selection
        // against two in-memory rows without authorizing or cloning a remote.
        d.change(|s, w, cx| {
            s.settings.github_user =
                Some(serde_json::from_str(r#"{"id":125,"login":"writer"}"#).unwrap());
            s.github.repositories = vec![
                github::Repository {
                    full_name: "team/research".into(),
                    private: true,
                },
                github::Repository {
                    full_name: "writer/article".into(),
                    private: false,
                },
            ];
            s.github.query.update(cx, |input, cx| input.focus(w, cx));
            cx.notify();
        })?;
        d.frame().await?;
        d.click(490., 166. + top).await?;
        d.type_text("ARTICLE").await?;
        d.click(485., 222. + top).await?;
        ensure!(
            d.read(|s, _| s.github.selected == Some(1))?,
            "Filter repositories by name"
        );
        d.shot("github-repositories")?;
        d.change(|s, w, cx| {
            s.settings.github_user = None;
            s.refresh_repositories(w, cx);
        })?;
        d.key("escape").await?;
        ensure!(d.read(|s, _| s.step == Step::Home)?, "Return to Home");
        Self::expect_size(d, DEFAULT_SIZE).await?;
        eprintln!("✓ New Project → GitHub → Integrations, filter and select a repository");
        Ok(())
    }
}
