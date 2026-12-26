use super::*;
use crate::{local_history::Restore, review::PreviewLine};
use similar::{ChangeTag, TextDiff};

#[derive(Clone)]
pub(super) enum Mode {
    File,
    Contents,
    With(Version),
    Restore,
}

impl Mode {
    fn compares_file(&self) -> bool {
        matches!(self, Self::File | Self::Restore)
    }
}

pub(in crate::workspace) struct Preview {
    pub(super) version: Version,
    pub(super) mode: Mode,
    pub(super) page: Option<Page>,
}

impl Preview {
    pub(super) fn uses(&self, version: &Version) -> bool {
        &self.version == version || matches!(&self.mode, Mode::With(other) if other == version)
    }

    pub(in crate::workspace) fn saved(&mut self, tab: &Tab, before: Option<&str>) {
        if self.version.rel == tab.rel
            && let Some(page) = &mut self.page
            && page.plan.draft.is_some()
        {
            Arc::make_mut(&mut page.plan).saved(before, &tab.saved);
        }
    }
}

pub(super) struct Page {
    pub(super) plan: Arc<Restore>,
    lines: Arc<Vec<PreviewLine>>,
    scroll: ListState,
    additions: usize,
    deletions: usize,
}

struct Data {
    plan: Restore,
    lines: Vec<PreviewLine>,
    first: usize,
    added: usize,
    removed: usize,
}

pub(in crate::workspace) fn full_diff(
    a: &str,
    b: &str,
) -> (Vec<PreviewLine>, Option<usize>, usize, usize) {
    let (mut added, mut removed) = (0, 0);
    let mut first = None;
    let mut lines = Vec::new();
    if a == b {
        for (i, line) in b.lines().enumerate() {
            lines.push(PreviewLine {
                number: i + 1,
                tag: ChangeTag::Equal,
                separated: false,
                text: line.into(),
            });
        }
    } else {
        let diff = TextDiff::configure()
            .timeout(Duration::from_millis(200))
            .diff_lines(a, b);
        for change in diff.iter_all_changes() {
            if change.tag() != ChangeTag::Equal {
                first.get_or_insert(lines.len());
                if change.tag() == ChangeTag::Insert {
                    added += 1;
                } else {
                    removed += 1;
                }
            }
            lines.push(PreviewLine {
                number: change.new_index().or(change.old_index()).unwrap_or(0) + 1,
                tag: change.tag(),
                separated: false,
                text: change.value().into(),
            });
        }
    }
    (lines, first, added, removed)
}

impl Data {
    fn load(root: &Path, version: &Version, mode: &Mode, draft: Option<String>) -> Result<Self> {
        let contents = version.read(root)?;
        let rel = version.rel.clone();
        let plan = Restore {
            disk: if mode.compares_file() {
                Archive::new(root).disk(&rel)?
            } else {
                None
            },
            draft,
            rel,
            contents,
            local_id: version.author.is_none().then(|| version.id.clone()),
        };
        let current = plan.current().unwrap_or_default();
        let selected;
        let (a, b): (&str, &str) = match mode {
            Mode::File => (&plan.contents, current),
            Mode::With(other) => {
                selected = other.read(root)?;
                (&selected, &plan.contents)
            }
            Mode::Contents => (&plan.contents, &plan.contents),
            Mode::Restore => (current, &plan.contents),
        };
        let (lines, first, added, removed) = full_diff(a, b);
        Ok(Self {
            plan,
            lines,
            first: first.unwrap_or_default(),
            added,
            removed,
        })
    }
}

impl Workspace {
    fn history_draft(&self, rel: &str) -> Option<String> {
        if let Some(tab) = self
            .tabs
            .iter()
            .find(|tab| Path::new(&tab.rel) == Path::new(rel))
        {
            return tab.dirty.then(|| tab.disk_text());
        }
        self.store
            .get::<Option<(String, String)>>(&self.recovery_key(rel))
            .map(|(saved, draft)| {
                if saved.contains("\r\n") {
                    draft.replace('\n', "\r\n")
                } else {
                    draft
                }
            })
    }

    pub(super) fn open_version(
        &mut self,
        version: Version,
        mode: Mode,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.reset_find(cx);
        self.chat.mode = ChatMode::Minimal;
        self.focus.focus(w, cx);
        self.tools.compare_request += 1;
        let request = self.tools.compare_request;
        let draft = if mode.compares_file() {
            self.history_draft(&version.rel)
        } else {
            None
        };
        self.tools.compare = Some(Comparison::Timeline(Preview {
            version: version.clone(),
            mode: mode.clone(),
            page: None,
        }));
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { Data::load(&root, &version, &mode, draft) })
                .await;
            let _ = this.update(cx, |s, cx| {
                if request != s.tools.compare_request {
                    return;
                }
                let Some(Comparison::Timeline(view)) = &mut s.tools.compare else {
                    return;
                };
                match result {
                    Ok(data) => {
                        let scroll = ListState::new(data.lines.len(), ListAlignment::Top, px(128.));
                        if data.first > 5 {
                            scroll.scroll_to(ListOffset {
                                item_ix: data.first - 5,
                                offset_in_item: px(0.),
                            });
                        }
                        view.page = Some(Page {
                            plan: Arc::new(data.plan),
                            scroll,
                            lines: Arc::new(data.lines),
                            additions: data.added,
                            deletions: data.removed,
                        });
                    }
                    Err(e) => {
                        s.tools.compare = None;
                        s.error(e, cx);
                        s.refresh_local_rows(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn restore_history(
        &mut self,
        rel: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.links.writable(&self.root, rel)?;
        let Some(Comparison::Timeline(view)) = &self.tools.compare else {
            anyhow::bail!("{}", tr!("history.preview_again"));
        };
        let plan = view
            .page
            .as_ref()
            .context(tr!("history.wait_preview"))?
            .plan
            .clone();
        ensure!(
            view.mode.compares_file() && plan.rel == rel,
            "{}",
            tr!("history.preview_restore")
        );
        ensure!(
            !self.chat.busy()
                && self.chat.review.for_file(rel).is_none()
                && !self.collaboration.busy
                && !self.tabs.iter().any(|t| t.rel == rel && t.merge.is_some()),
            "{}",
            tr!("history.review")
        );
        ensure!(
            self.history_draft(rel) == plan.draft,
            "{}",
            tr!("history.changed")
        );
        let options = self.settings.local_history.clone();
        let archive = Archive::new(&self.root);
        // A failed restore must keep the recovery record. Stage its removal
        // first so a database error cannot leave a dirty editor over new bytes.
        let db = self.store.db.clone();
        let transaction = db.unchecked_transaction()?;
        self.store.set(&self.recovery_key(rel), &())?;
        // Keep the editor pinned across the final validation and atomic replace.
        // Earlier saves on the serial worker must finish first.
        let warning = worker::submit(move || archive.restore(&plan, &options)).wait()?;
        self.dismiss(w, cx);
        self.tools.compare = None;
        if let Some(i) = self.tabs.iter().position(|t| t.rel == rel) {
            match self.read_tab(rel.into(), false, w, cx) {
                Ok(tab) => self.tabs[i] = tab,
                Err(error) => {
                    self.remove_tab(i, w, cx);
                    transaction.commit()?;
                    return Err(error.context(tr!("history.reopen")));
                }
            }
        }
        self.load_files(cx);
        self.open_tab(rel.into(), w, cx);
        transaction.commit().context(tr!("history.recovery"))?;
        self.show_timeline(cx);
        self.refresh_git_view(w, cx);
        if self.settings.realtime
            && matches!(
                Kind::from_name(rel),
                Some(Kind::Tex | Kind::Style | Kind::Bib)
            )
        {
            self.compile(false, w, cx);
        }
        if let Some(error) = warning {
            self.error(tr!("history.record_error", error = error), cx);
        } else {
            self.msg(tr!("history.restored", file = basename(rel)), false, cx);
        }
        Ok(())
    }

    pub(in crate::workspace) fn timeline_preview(
        &self,
        view: &Preview,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let item = &view.version;
        let rel = item.rel.clone();
        let mut bar = row()
            .h(px(40.))
            .w_full()
            .flex_shrink_0()
            .px(px(12.))
            .gap(px(8.))
            .border_b_1()
            .border_color(p.border)
            .child(icon(item.symbol(), 15.).text_color(p.secondary))
            .child(
                div()
                    .id("timeline-path")
                    .tooltip(tip(item.detail()))
                    .flex_1()
                    .min_w_0()
                    .child(
                        label(rel.clone(), 13., 18.)
                            .truncate()
                            .text_ellipsis_start()
                            .font_weight(FontWeight::MEDIUM),
                    ),
            );
        if let Some(page) = &view.page {
            let contents = page.plan.clone();
            let compared = view.mode.compares_file();
            if matches!(view.mode, Mode::Contents) {
                bar = bar.child(
                    icon_btn("copy-history", "copy", p)
                        .size(px(26.))
                        .tooltip(tr!("history.copy"))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                contents.contents.clone(),
                            ))
                        }),
                );
            }
            if !compared {
                let version = item.clone();
                bar = bar.child(
                    button("compare-history")
                        .label(tr!("history.compare"))
                        .h(px(26.))
                        .px(px(8.))
                        .text_size(px(12.))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.open_version(version.clone(), Mode::File, w, cx)
                        })),
                );
            } else if page.plan.changed() {
                bar = bar.child(
                    button("restore-history")
                        .h(px(26.))
                        .px(px(10.))
                        .text_size(px(12.))
                        .bg(p.btn)
                        .text_color(p.btn_text)
                        .label(tr!("history.restore_button"))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.modal(Dialog::HistoryRestore(rel.clone()), w, cx)
                        })),
                );
            }
        }
        bar = bar.child(
            icon_btn("close-history", "x", p)
                .size(px(26.))
                .tooltip(tr!("history.close"))
                .on_click(cx.listener(|s, _, w, cx| {
                    s.tools.compare = None;
                    if let Some(editor) = s.active_editor() {
                        editor.update(cx, |e, cx| e.focus(w, cx));
                    }
                    cx.notify();
                })),
        );
        let panel = col().size_full().child(bar);
        let Some(page) = &view.page else {
            return panel.child(
                center()
                    .size_full()
                    .text_color(p.secondary)
                    .child(tr!("history.loading")),
            );
        };
        let current = if page.plan.draft.is_some() {
            tr!("history.unsaved")
        } else if page.plan.disk.is_some() {
            tr!("history.current")
        } else {
            tr!("changes.deleted")
        };
        let origin = format!("{} · {}", item.title, item.date());
        let text = match &view.mode {
            Mode::Contents => tr!("history.readonly", origin = origin),
            Mode::File => format!("{origin} → {current}"),
            Mode::Restore => format!("{current} → {origin}"),
            Mode::With(other) => format!("{} · {} → {origin}", other.title, other.date()),
        };
        let stats = row()
            .h(px(34.))
            .w_full()
            .flex_shrink_0()
            .px(px(12.))
            .gap(px(7.))
            .child(
                div()
                    .id("history-endpoints")
                    .tooltip(tip(text.clone()))
                    .min_w_0()
                    .flex_1()
                    .child(
                        label(text, 12., 18.)
                            .text_color(p.secondary)
                            .truncate()
                            .text_ellipsis_middle(),
                    ),
            )
            .when(!matches!(view.mode, Mode::Contents), |r| {
                if page.additions + page.deletions == 0 {
                    r.child(label(tr!("history.no_changes"), 12., 18.).text_color(p.secondary))
                } else {
                    r.child(
                        label(format!("+{}", page.additions), 12., 18.)
                            .text_color(rgb(if p.dark { 0x79dfa3 } else { 0x167044 })),
                    )
                    .child(
                        label(format!("−{}", page.deletions), 12., 18.)
                            .text_color(rgb(if p.dark { 0xfca5a5 } else { 0xb4232b })),
                    )
                }
            });
        let lines = page.lines.clone();
        panel.child(stats).child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .when(lines.is_empty(), |d| {
                    d.child(
                        center()
                            .size_full()
                            .text_color(p.muted)
                            .child(tr!("chat.empty_file")),
                    )
                })
                .when(!lines.is_empty(), |d| {
                    d.child(
                        list(page.scroll.clone(), move |i, _, _| {
                            assistant::preview_line(&lines[i], p).into_any_element()
                        })
                        .size_full(),
                    )
                }),
        )
    }
}
