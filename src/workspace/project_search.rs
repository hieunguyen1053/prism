//! Literal project search over the sidebar inventory, with live editor buffers first.
use super::*;
use gpui_component::input::Rope;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_RESULTS: usize = 500;

#[derive(Clone, Debug)]
struct Hit {
    path: String,
    line: usize,
    range: Range<usize>,
    excerpt: String,
    matched: String,
}

#[derive(Default)]
struct Results {
    hits: Vec<Hit>,
    skipped: Vec<String>,
    truncated: bool,
}

fn search(
    root: &Path,
    files: &[Entry],
    open: &HashMap<String, Rope>,
    query: &str,
    cancel: &AtomicBool,
) -> Result<Results> {
    let mut out = Results::default();
    if query.is_empty() {
        return Ok(out);
    }
    let pattern = regex::RegexBuilder::new(&regex::escape(query))
        .case_insensitive(true)
        .build()?;
    for file in files.iter().filter(|f| f.kind.is_text()) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let path = &file.rel;
        let source = if let Some(text) = open.get(path) {
            text.to_string()
        } else if file.large() || file.size > 8 * 1024 * 1024 {
            out.skipped.push(format!("{path} (large file)"));
            continue;
        } else if let Ok(text) = project::read(root, path) {
            text.replace("\r\n", "\n")
        } else {
            out.skipped.push(format!("{path} (unreadable or binary)"));
            continue;
        };
        let mut start = 0;
        for (row, line) in source.split_inclusive('\n').enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Ok(out);
            }
            for m in pattern.find_iter(line) {
                if out.hits.len() == MAX_RESULTS {
                    out.truncated = true;
                    return Ok(out);
                }
                let left = line.ceil_char_boundary(m.start().saturating_sub(55));
                let right = line.floor_char_boundary((m.end() + 90).min(line.len()));
                out.hits.push(Hit {
                    path: path.clone(),
                    line: row + 1,
                    range: start + m.start()..start + m.end(),
                    matched: m.as_str().to_owned(),
                    excerpt: format!(
                        "{}{}{}",
                        if left > 0 { "…" } else { "" },
                        line[left..right].trim(),
                        if right < line.len() { "…" } else { "" }
                    ),
                });
            }
            start += line.len();
        }
    }
    Ok(out)
}

pub(super) struct Search {
    pub input: Entity<InputState>,
    results: Results,
    selected: usize,
    scroll: ScrollHandle,
    cancel: Arc<AtomicBool>,
    status: String,
}

impl Search {
    pub fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let input = input("Search project text…", w, cx);
        cx.subscribe_in(&input, w, |s, _, event: &InputEvent, w, cx| {
            if s.dialog != Some(Dialog::ProjectSearch) {
                return;
            }
            match event {
                InputEvent::Change => s.query_project(cx),
                InputEvent::PressEnter { .. } => s.open_hit(s.project_search.selected, w, cx),
                _ => {}
            }
        })
        .detach();
        Self {
            input,
            results: Default::default(),
            selected: 0,
            scroll: ScrollHandle::new(),
            cancel: Default::default(),
            status: String::new(),
        }
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn move_by(&mut self, step: isize) {
        let count = self.results.hits.len();
        if count > 0 {
            self.selected = (self.selected as isize + step).rem_euclid(count as isize) as usize;
            self.scroll.scroll_to_item(self.selected);
        }
    }
}

impl Workspace {
    pub(super) fn query_project(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.project_search;
        state.stop();
        state.selected = 0;
        state.scroll.set_offset(point(px(0.), px(0.)));
        state.results = Results::default();
        let query = value(&state.input, cx);
        if query.is_empty() {
            state.status = "Search visible text files, including unsaved changes".into();
            cx.notify();
            return;
        }
        state.status = "Searching…".into();
        state.cancel = Arc::new(AtomicBool::new(false));
        let token = state.cancel.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(110))
                .await;
            if token.load(Ordering::Relaxed) {
                return;
            }
            let Ok((root, files, open)) = this.read_with(cx, |s, cx| {
                let open = s
                    .tabs
                    .iter()
                    .filter_map(|t| {
                        Some((t.rel.clone(), t.editor.as_ref()?.read(cx).text().clone()))
                    })
                    .collect::<HashMap<_, _>>();
                (s.root.clone(), s.files.clone(), open)
            }) else {
                return;
            };
            let cancel = token.clone();
            let found = cx
                .background_spawn(async move { search(&root, &files, &open, &query, &cancel) })
                .await;
            let _ = this.update(cx, |s, cx| {
                if token.load(Ordering::Relaxed) || s.dialog != Some(Dialog::ProjectSearch) {
                    return;
                }
                let state = &mut s.project_search;
                match found {
                    Ok(results) => {
                        let count = results.hits.len();
                        state.status = if results.truncated {
                            format!(
                                "Showing the first {count} matches. Refine your search for more."
                            )
                        } else {
                            match count {
                                0 => "No matches".into(),
                                1 => "1 match".into(),
                                _ => format!("{count} matches"),
                            }
                        };
                        state.results = results;
                    }
                    Err(err) => state.status = format!("Search failed. {err}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_hit(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(hit) = self.project_search.results.hits.get(i).cloned() else {
            return;
        };
        self.dismiss(w, cx);
        self.open_tab(hit.path.clone(), w, cx);
        if let Some(tab) = self.active_tab().filter(|t| t.rel == hit.path)
            && let Some(ed) = tab.editor.as_ref()
            && tab.syntax.text.get(hit.range.clone()) == Some(hit.matched.as_str())
            && latex::line_col(&tab.syntax.text, hit.range.start).0 == hit.line
        {
            ed.update(cx, |ed, cx| ed.set_selected_range(hit.range, cx));
        } else {
            self.modal(Dialog::ProjectSearch, w, cx);
            self.msg(
                "The file changed. Search results have been refreshed.",
                false,
                cx,
            );
        }
    }

    pub(super) fn search_card(&self, card: Div, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.project_search;
        let mut list = col()
            .id("project-matches")
            .overflow_y_scroll()
            .max_h(px(352.))
            .track_scroll(&state.scroll)
            .gap(px(2.));
        let mut last = None;
        for (i, hit) in state.results.hits.iter().enumerate() {
            let heading = last != Some(&hit.path);
            last = Some(&hit.path);
            list = list.child(
                col()
                    .flex_shrink_0()
                    .when(heading, |item| {
                        item.child(
                            row()
                                .px(px(8.))
                                .py(px(6.))
                                .gap(px(6.))
                                .child(icon("file-text", 14.).text_color(p.muted))
                                .child(
                                    label(hit.path.clone(), 13., 18.)
                                        .font_weight(FontWeight::MEDIUM)
                                        .truncate(),
                                ),
                        )
                    })
                    .child(
                        row()
                            .id(("text-hit", i))
                            .h(px(30.))
                            .rounded(px(7.))
                            .px(px(10.))
                            .gap(px(10.))
                            .when(i == state.selected, |s| s.bg(p.active))
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.hover))
                            .child(
                                label(hit.line.to_string(), 12., 18.)
                                    .w(px(40.))
                                    .text_right()
                                    .text_color(p.muted),
                            )
                            .child(
                                label(hit.excerpt.clone(), 13., 18.)
                                    .truncate()
                                    .font_family(MONO),
                            )
                            .on_click(cx.listener(move |s, _, w, cx| s.open_hit(i, w, cx))),
                    ),
            );
        }
        let skipped = &state.results.skipped;
        overlay().child(
            card.w(px(630.))
                .p(px(16.))
                .gap(px(10.))
                .child(
                    row()
                        .gap(px(10.))
                        .child(title("Search project"))
                        .child(spacer())
                        .child(
                            button("search-by-file").label("File names").on_click(
                                cx.listener(|s, _, w, cx| s.modal(Dialog::Search, w, cx)),
                            ),
                        )
                        .child(
                            icon_btn("close-text-search", "x", p)
                                .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                        ),
                )
                .child(field(&state.input, p))
                .child(
                    row()
                        .px(px(6.))
                        .gap(px(8.))
                        .text_color(p.muted)
                        .child(label(state.status.clone(), 12., 18.).truncate())
                        .child(spacer())
                        .when(!skipped.is_empty(), |r| {
                            r.child(
                                label(format!("{} skipped", skipped.len()), 12., 18.)
                                    .id("skipped-files")
                                    .tooltip(tip(skipped
                                        .iter()
                                        .take(12)
                                        .cloned()
                                        .collect::<Vec<_>>()
                                        .join("\n"))),
                            )
                        }),
                )
                .child(list),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{AtomicBool, HashMap, Rope, project, search};
    use std::fs;

    #[test]
    fn live_text_closed_chapters_and_private_files() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::create_dir(root.join(".prism"))?;
        fs::write(root.join(".prism/private.tex"), "needle")?;
        fs::write(root.join("main.tex"), "outdated needle")?;
        fs::write(root.join("chapter.tex"), "Một\r\nHà Nội 📖 Needle needle")?;
        fs::write(root.join("binary.txt"), [0, 255])?;
        let files = project::scan(root)?;
        let open = HashMap::from([("main.tex".into(), Rope::from("new needle"))]);
        let out = search(root, &files, &open, "needle", &AtomicBool::new(false))?;
        assert_eq!(out.hits.len(), 3);
        assert_eq!(out.hits[0].line, 2);
        assert_eq!(
            &"Một\nHà Nội 📖 Needle needle"[out.hits[0].range.clone()],
            "Needle"
        );
        assert_eq!(out.hits[2].range, 4..10);
        assert_eq!(out.skipped.len(), 1);
        assert!(
            search(root, &files, &open, "needle", &AtomicBool::new(true))?
                .hits
                .is_empty()
        );
        Ok(())
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(super) async fn exercise_project_search(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let path = crate::exercise::sandbox()?.join("projects/sample/chapter.tex");
        fs::write(&path, "First\r\nViệt Nam 📚 uniquehit")?;
        let draft = "% uniquehit\n";
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.replace(0..0, draft.into(), None, w, cx);
        })?;
        d.key("cmd-shift-f").await?;
        d.type_text("uniquehi").await?;
        d.type_text("t").await?;
        d.until("project matches", |s, _| {
            s.project_search.results.hits.len() == 2
        })
        .await?;
        d.shot("project-search")?;
        d.key("down").await?;
        d.key("enter").await?;
        let highlighted = |s: &Workspace, cx: &App| {
            let t = s.active_tab().unwrap();
            t.syntax
                .text
                .get(t.editor.as_ref().unwrap().read(cx).selected_range())
                == Some("uniquehit")
        };
        ensure!(
            d.read(highlighted)? && d.read(|s, _| s.active_tab().unwrap().rel == "main.tex")?,
            "Unsaved match"
        );
        d.key("cmd-shift-f").await?;
        d.until("repeat search", |s, _| {
            s.project_search.results.hits.len() == 2
        })
        .await?;
        d.key("enter").await?;
        ensure!(
            d.read(highlighted)? && d.read(|s, _| s.active_tab().unwrap().rel == "chapter.tex")?,
            "Closed chapter"
        );
        d.change(|s, w, cx| {
            s.close_tab(s.active.unwrap(), w, cx);
            s.open_tab("main.tex".into(), w, cx);
            s.replace(0..draft.len(), String::new(), Some(0..0), w, cx);
        })?;
        fs::remove_file(path)?;
        d.change(|s, _, cx| s.load_files(cx))?;
        Ok(())
    }
}
