//! Quick Open keeps native paths for opening tabs and normalizes only for matching.
use super::*;
use gpui_component::scroll::Scrollbar;

const ROW_HEIGHT: f32 = 42.;
const VISIBLE_ROWS: usize = 7;

#[derive(Default)]
pub(in crate::workspace) struct FileSearch {
    query: Option<String>,
    results: Vec<String>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
}

impl FileSearch {
    pub(in crate::workspace) fn selected_path(&self) -> Option<&str> {
        self.results.get(self.selected?).map(String::as_str)
    }

    fn update(&mut self, files: &[Entry], query: &str) {
        let query = query.trim();
        let results = matches(files, query);
        // A single-line input can emit Change again on Enter. Keep the
        // selection (including a missing one) until the query actually changes.
        self.selected = if self.query.as_deref() == Some(query) {
            self.selected_path()
                .and_then(|path| results.iter().position(|r| r == path))
        } else {
            self.query = Some(query.to_owned());
            (!results.is_empty()).then_some(0)
        };
        self.results = results;
        if let Some(index) = self.selected {
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
    }

    #[cfg(feature = "visual-tests")]
    pub(in crate::workspace) fn scrolled(&self) -> bool {
        self.scroll.0.borrow().base_handle.offset().y < px(0.)
    }
}

fn key(path: &str) -> String {
    crate::i18n::search_key(path).replace('\\', "/")
}

fn matches(files: &[Entry], query: &str) -> Vec<String> {
    let query = key(query.trim());
    let visible = files.iter().filter(|f| f.kind != Kind::Folder);
    if query.is_empty() {
        return visible.map(|f| f.rel.clone()).collect();
    }
    // Keep the stable project order within each rank. A directory named
    // "main.tex" should never jump ahead of the actual main.tex file.
    let mut groups = [vec![], vec![], vec![], vec![]];
    for file in visible {
        let path = key(&file.rel);
        let name = basename(&path);
        let rank = if path == query {
            0
        } else if name == query {
            1
        } else if name.contains(&query) {
            2
        } else if path.contains(&query) {
            3
        } else {
            continue;
        };
        groups[rank].push(file.rel.clone());
    }
    groups.into_iter().flatten().collect()
}

impl Workspace {
    // Recompute only on input and inventory changes. A compiler output appearing
    // during a search must not change which path the next Enter will open.
    pub(in crate::workspace) fn filter_files(&mut self, cx: &App) {
        self.file_search
            .update(&self.files, &self.search.read(cx).value());
    }

    pub(in crate::workspace) fn move_search(&mut self, delta: isize, cx: &mut Context<Self>) {
        let search = &mut self.file_search;
        let count = search.results.len();
        if count > 0 {
            let next = match search.selected {
                Some(index) => (index as isize + delta).rem_euclid(count as isize) as usize,
                None if delta < 0 => count - 1,
                None => 0,
            };
            search.selected = Some(next);
            search.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    pub(super) fn choose_file(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.file_search.selected_path().map(str::to_owned) {
            self.dismiss(w, cx);
            self.open_tab(path, w, cx);
        }
    }

    pub(super) fn file_card(&self, card: Div, p: Palette, cx: &mut Context<Self>) -> Div {
        let count = self.file_search.results.len();
        let mut body = result_list("open-file-results", tr!("search.filenames"))
            .relative()
            .w_full();
        if count == 0 {
            body = body.child(
                center()
                    .gap(px(8.))
                    .py(px(24.))
                    .text_color(p.secondary)
                    .child(icon("search", 16.))
                    .child(tr!("dialog.empty")),
            );
        } else {
            let list = uniform_list(
                "file-results",
                count,
                cx.processor(move |s, range: Range<usize>, _, cx| {
                    range
                        .map(|i| {
                            let rel = &s.file_search.results[i];
                            let selected = s.file_search.selected == Some(i);
                            let path = Path::new(rel);
                            let name = path.file_name().and_then(|f| f.to_str()).unwrap_or(rel);
                            let directory = path
                                .parent()
                                .and_then(|f| f.to_str())
                                .filter(|s| !s.is_empty());
                            let path = rel.clone();
                            result_row(("file-match", i), selected, p)
                                .aria_label(rel.clone())
                                .w_full()
                                .h(px(ROW_HEIGHT))
                                .px(px(12.))
                                .gap(px(9.))
                                .tooltip(tip(rel.clone()))
                                .child(
                                    icon("file-text", 16.)
                                        .when(!selected, |i| i.text_color(p.muted)),
                                )
                                .child(
                                    title(name.to_owned())
                                        .max_w(relative(if directory.is_some() {
                                            0.55
                                        } else {
                                            0.82
                                        }))
                                        .truncate(),
                                )
                                .when_some(directory, |r, dir| {
                                    r.child(
                                        label(dir.to_owned(), 12., 18.)
                                            .text_color(p.muted)
                                            .truncate()
                                            .text_ellipsis_start(),
                                    )
                                })
                                .child(spacer())
                                .when(selected, |r| r.child(icon("corner-down-left", 14.)))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.dismiss(w, cx);
                                    s.open_tab(path.clone(), w, cx);
                                }))
                        })
                        .collect()
                }),
            )
            .track_scroll(&self.file_search.scroll)
            .size_full();
            body = body
                .h(px(count.min(VISIBLE_ROWS) as f32 * ROW_HEIGHT))
                .child(list)
                .child(Scrollbar::vertical(&self.file_search.scroll));
        }
        let name = tr!("command.open_file").trim_end_matches(['.', '…']);
        overlay().child(
            card.id("open-file-dialog")
                .role(Role::Dialog)
                .aria_label(name)
                .w(px(540.))
                .p(px(14.))
                .gap(px(10.))
                .child(
                    row()
                        .gap(px(8.))
                        .pl(px(6.))
                        .child(title(name).truncate())
                        .child(spacer())
                        .child(
                            button("search-project-text")
                                .text_size(px(13.))
                                .text_color(p.accent)
                                .label(tr!(
                                    "dialog.project_search",
                                    shortcut =
                                        crate::runtime::shortcut_static("⇧⌘F", "Ctrl+Shift+F")
                                ))
                                .on_click(
                                    cx.listener(|s, _, w, cx| {
                                        s.modal(Dialog::ProjectSearch, w, cx)
                                    }),
                                ),
                        )
                        .child(
                            icon_btn("close-search", "x", p)
                                .tooltip(tr!("common.close"))
                                .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                        ),
                )
                .child(search_field(&self.search, p))
                .when(count > 0 && self.file_search.selected.is_none(), |card| {
                    card.child(
                        label(tr!("search.changed"), 12., 18.)
                            .text_color(p.warning)
                            .whitespace_normal(),
                    )
                })
                .child(body)
                .child(
                    row()
                        .px(px(6.))
                        .gap(px(8.))
                        .border_t_1()
                        .border_color(p.border)
                        .pt(px(10.))
                        .text_color(p.muted)
                        .child(
                            label(tr!("search.shortcuts"), 12., 18.)
                                .flex_1()
                                .whitespace_normal(),
                        )
                        .child(label(crate::i18n::count("noun.files", count), 12., 18.)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, FileSearch, Kind, matches};

    fn file(path: &str) -> Entry {
        Entry {
            rel: path.to_string(),
            kind: Kind::Tex,
            size: 0,
            modified: None,
        }
    }

    #[test]
    fn matches_paths_without_rewriting_names_or_opening_folders() {
        let files = [
            Entry {
                kind: Kind::Folder,
                ..file("notes")
            },
            file("intro.tex/notes.tex"),
            file("chapter-1/intro.tex"),
            file("Đề cương/intro.tex"),
            file(r"appendix\intro.tex"),
            file("intro.tex"),
        ];
        assert_eq!(
            matches(&files, " INTRO.TeX "),
            [
                "intro.tex",
                "chapter-1/intro.tex",
                "Đề cương/intro.tex",
                r"appendix\intro.tex",
                "intro.tex/notes.tex",
            ]
        );
        assert_eq!(matches(&files, r"de cuong\int"), ["Đề cương/intro.tex"]);
        assert_eq!(matches(&files, "appendix/in"), [r"appendix\intro.tex"]);
        assert_eq!(matches(&files, "notes"), ["intro.tex/notes.tex"]);
        assert!(matches(&files, "missing").is_empty());
    }

    #[test]
    fn inventory_changes_keep_the_path_or_require_a_new_selection() {
        let mut search = FileSearch::default();
        search.update(&[file("chapter/a.tex")], "a");
        search.update(&[file("annex/a.tex"), file("chapter/a.tex")], "a");
        assert_eq!(search.selected_path(), Some("chapter/a.tex"));
        search.update(&[file("annex/a.tex")], "a");
        assert_eq!(search.selected_path(), None);
        search.update(&[file("annex/a.tex")], "a\n");
        assert_eq!(search.selected_path(), None);
        search.update(&[], "a");
        search.update(&[file("annex/a.tex")], "a");
        assert_eq!(search.selected_path(), None);
        search.update(&[file("annex/a.tex")], "a.tex");
        assert_eq!(search.selected_path(), Some("annex/a.tex"));
    }

    #[test]
    fn empty_and_filtered_queries_include_the_entire_list() {
        let files: Vec<_> = (0..100)
            .map(|i| file(&format!("part-{i}/intro.tex")))
            .collect();
        assert_eq!(matches(&files, "  ").len(), 100);
        assert_eq!(matches(&files, "intro").len(), 100);
    }
}
