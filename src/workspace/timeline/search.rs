use super::*;
use gpui_component::scroll::Scrollbar;

#[derive(Default)]
pub(super) struct Search {
    versions: Vec<Version>,
    pub(super) filtered: Vec<usize>,
    selected: usize,
    scroll: UniformListScrollHandle,
    loading: bool,
    request: u64,
}

impl Workspace {
    pub(in crate::workspace) fn start_history_search(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        set_input(&self.search, "", w, cx);
        focus_input(&self.search, w, cx);
        let request = self.timeline.search.request + 1;
        self.timeline.search = Search {
            request,
            loading: true,
            ..Default::default()
        };
        let archive = Archive::new(&self.root);
        let pending = worker::submit(move || {
            let mut entries = Vec::new();
            for (path, versions) in archive.files()? {
                entries.extend(versions.into_iter().map(|v| Version::local(&path, v)));
            }
            entries.sort_by_key(|v| std::cmp::Reverse(v.when));
            Ok(entries)
        });
        cx.spawn(async move |this, cx| {
            let result = pending.result().await;
            let _ = this.update(cx, |s, cx| {
                if s.dialog != Some(Dialog::HistorySearch) || request != s.timeline.search.request {
                    return;
                }
                s.timeline.search.loading = false;
                match result {
                    Ok(rows) => {
                        s.timeline.search.versions = rows;
                        s.filter_history_search(cx);
                    }
                    Err(e) => s.error(e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::workspace) fn filter_history_search(&mut self, cx: &mut Context<Self>) {
        let query = value(&self.search, cx).trim().to_lowercase();
        let search = &mut self.timeline.search;
        search.filtered = search
            .versions
            .iter()
            .enumerate()
            .filter(|(_, v)| {
                query.is_empty()
                    || v.rel.to_lowercase().contains(&query)
                    || v.title.to_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect();
        search.selected = 0;
        search.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    pub(in crate::workspace) fn move_history_search(
        &mut self,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
        let search = &mut self.timeline.search;
        if search.filtered.is_empty() {
            return;
        }
        search.selected =
            (search.selected as isize + delta).rem_euclid(search.filtered.len() as isize) as usize;
        search
            .scroll
            .scroll_to_item(search.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(in crate::workspace) fn choose_history_search(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let search = &self.timeline.search;
        if let Some(index) = search.filtered.get(search.selected) {
            let mut version = search.versions[*index].clone();
            // Keep the tab's native path spelling for draft keys on Windows.
            if let Some(path) = self
                .tabs
                .iter()
                .map(|t| &t.rel)
                .chain(self.files.iter().map(|f| &f.rel))
                .find(|rel| Path::new(rel) == Path::new(&version.rel))
            {
                version.rel.clone_from(path);
            }
            self.dismiss(w, cx);
            self.open_version(version, Mode::Restore, w, cx);
        }
    }

    pub(in crate::workspace) fn close_history_search(&mut self) {
        let request = self.timeline.search.request;
        self.timeline.search = Search {
            request,
            ..Default::default()
        };
    }

    pub(in crate::workspace) fn history_search_dialog(
        &self,
        card: Div,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let search = &self.timeline.search;
        let mut body = result_list("history-matches", tr!("history.find"))
            .w_full()
            .h(px(320.))
            .min_h_0()
            .relative();
        if search.filtered.is_empty() {
            body = body.child(center().size_full().text_color(p.secondary).child(
                if search.loading {
                    tr!("history.searching")
                } else {
                    tr!("history.empty")
                },
            ));
        } else {
            let list = uniform_list(
                "history-search-results",
                search.filtered.len(),
                cx.processor(move |s, range: Range<usize>, _, cx| {
                    let search = &s.timeline.search;
                    range
                        .map(|i| {
                            let item = &search.versions[search.filtered[i]];
                            let missing = !s
                                .files
                                .iter()
                                .any(|f| Path::new(&f.rel) == Path::new(&item.rel));
                            result_row(("history-match", i), search.selected == i, p)
                                .aria_label(format!(
                                    "{} · {} · {}",
                                    item.rel,
                                    item.title,
                                    item.date()
                                ))
                                .h(px(52.))
                                .w_full()
                                .gap(px(10.))
                                .px(px(12.))
                                .child(
                                    icon(if missing { "trash" } else { "file-text" }, 15.)
                                        .text_color(p.secondary),
                                )
                                .child(
                                    col()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            label(item.rel.clone(), 13., 19.)
                                                .truncate()
                                                .text_ellipsis_start(),
                                        )
                                        .child(
                                            label(
                                                format!("{} · {}", item.title, item.date()),
                                                12.,
                                                17.,
                                            )
                                            .truncate()
                                            .text_color(p.secondary),
                                        ),
                                )
                                .when(missing, |r| {
                                    r.child(
                                        label(tr!("history.removed"), 12., 18.)
                                            .text_color(p.secondary),
                                    )
                                })
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.timeline.search.selected = i;
                                    s.choose_history_search(w, cx);
                                }))
                        })
                        .collect()
                }),
            )
            .track_scroll(&search.scroll)
            .size_full();
            body = body.child(list).child(Scrollbar::vertical(&search.scroll));
        }
        overlay().child(
            card.id("history-search-dialog")
                .role(Role::Dialog)
                .aria_label(tr!("history.find"))
                .w(px(580.))
                .p(px(18.))
                .gap(px(12.))
                .child(
                    row()
                        .justify_between()
                        .child(title(tr!("history.find")))
                        .child(
                            icon_btn("close-history-search", "x", p)
                                .tooltip(tr!("common.close"))
                                .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                        ),
                )
                .child(search_field(&self.search, p))
                .child(body)
                .child(label(tr!("history.preview_note"), 12., 18.).text_color(p.secondary)),
        )
    }
}
