//! Project history is a read-only workspace mode. Never swap historical
//! contents into live editors or change the user's selected tab to preview.
mod actions;
#[cfg(feature = "visual-tests")]
mod exercise;
mod view;

use super::*;
use chrono::{DateTime, Local};
use gpui_component::Disableable as _;
use local_history::{
    Archive,
    snapshots::{self, Plan, Version},
    worker,
};

pub(super) struct State {
    previous: Option<FocusHandle>,
    pub(super) items: Vec<Version>,
    summaries: Vec<Summary>,
    selected: usize,
    compare: Option<usize>,
    choosing: bool,
    labels: bool,
    file: String,
    drawer: bool,
    folded: HashSet<String>,
    page: Option<Page>,
    sheet: Option<Sheet>,
    loading: bool,
    error: Option<String>,
    pub(super) restoring: bool,
    scroll: ScrollHandle,
}

// A history row should not have to diff the project again on every repaint.
enum Summary {
    Initial(usize),
    Count(usize),
    Path(String, &'static str),
}

impl Summary {
    fn between(item: &Version, older: Option<&Version>) -> Self {
        let Some(older) = older else {
            return Self::Initial(item.files.len());
        };
        let mut changed = item.differences(older);
        if changed.len() != 1 {
            return Self::Count(changed.len());
        }
        let path = changed.pop().unwrap();
        let action = if !older.files.contains_key(&path) {
            "version.created"
        } else if !item.files.contains_key(&path) {
            "version.removed_file"
        } else {
            "activity.edited"
        };
        Self::Path(path, action)
    }

    fn caption(&self) -> String {
        match self {
            Self::Initial(n) => crate::i18n::count("noun.files", *n),
            Self::Count(0) => tr!("version.saved_version").into(),
            Self::Count(n) => crate::i18n::count("noun.files_changed", *n),
            Self::Path(path, key) => format!("{}  {path}", crate::i18n::text(key)),
        }
    }
}

enum Sheet {
    Label(usize, Option<String>),
    Confirm(Plan, String),
    Working(&'static str),
}

enum Page<T = ListState> {
    Source(Arc<Vec<crate::review::PreviewLine>>, T, usize),
    Pictures(Vec<(&'static str, Option<Arc<Image>>)>),
    Message(String),
}

impl State {
    fn new(previous: Option<FocusHandle>, file: String) -> Self {
        Self {
            previous,
            file,
            items: vec![],
            summaries: vec![],
            selected: 0,
            compare: None,
            choosing: false,
            labels: false,
            drawer: false,
            folded: Default::default(),
            page: None,
            sheet: None,
            loading: true,
            error: None,
            restoring: false,
            scroll: ScrollHandle::new(),
        }
    }

    fn selection(&self) -> Option<(&Version, Option<&Version>)> {
        let selected = self.items.get(self.selected)?;
        Some((
            selected,
            self.compare.and_then(|other| self.items.get(other)),
        ))
    }

    fn title(&self, i: usize, recording: bool) -> String {
        let version = &self.items[i];
        if let Some(label) = version.labels.first() {
            return label.clone();
        }
        if i == 0 && recording && self.error.is_none() {
            return tr!("version.current").into();
        }
        stamp(version)
    }

    fn visible(&self, i: usize) -> bool {
        !self.labels || self.items.get(i).is_some_and(|v| !v.labels.is_empty())
    }

    fn first_label_if_hidden(&self) -> Option<usize> {
        if self.choosing || self.compare.is_some() || self.visible(self.selected) {
            return None;
        }
        self.items.iter().position(|item| !item.labels.is_empty())
    }
}

fn stamp(v: &Version) -> String {
    DateTime::from_timestamp_millis(v.when)
        .map(|t| crate::i18n::timestamp(t.with_timezone(&Local), true))
        .unwrap_or_default()
}

fn preview(
    archive: &Archive,
    path: &str,
    from: Option<String>,
    to: Option<String>,
    compare: bool,
) -> Result<Page<Option<usize>>> {
    let kind = Kind::from_name(path);
    if matches!(kind, Some(Kind::Image | Kind::Pdf)) {
        let mut images = vec![];
        for (name, hash) in [
            (tr!("version.before"), from),
            (
                if compare {
                    tr!("version.after")
                } else {
                    tr!("tools.version")
                },
                to,
            ),
        ]
        .into_iter()
        .skip(usize::from(!compare))
        {
            let image = hash
                .map(|hash| -> Result<_> {
                    let bytes = archive.snapshot_bytes(&hash)?;
                    if kind == Some(Kind::Pdf) {
                        Ok(pdf::thumbnail(&bytes, 0, 1100.)?.0)
                    } else {
                        documents::image_from_file(Path::new(path), bytes)
                    }
                })
                .transpose()?;
            images.push((name, image));
        }
        return Ok(Page::Pictures(images));
    }
    let read = |hash: Option<String>| -> Result<_> {
        let Some(hash) = hash else {
            return Ok(String::new());
        };
        let bytes = archive.snapshot_bytes(&hash)?;
        ensure!(
            bytes.len() <= 2 * 1024 * 1024 && !bytes.contains(&0),
            "{}",
            tr!("version.unavailable")
        );
        Ok(String::from_utf8(bytes)?)
    };
    let to = read(to)?;
    let from = if compare { read(from)? } else { to.clone() };
    let (lines, first, added, removed) = timeline::full_diff(&from, &to);
    Ok(Page::Source(Arc::new(lines), first, added + removed))
}

impl Workspace {
    pub(super) fn capture_project(&self, source: &'static str, cx: &mut Context<Self>) {
        if !self.settings.local_history.enabled
            || self.versions.as_ref().is_some_and(|v| v.restoring)
        {
            return;
        }
        let archive = Archive::new(&self.root);
        let options = self.settings.local_history.clone();
        let when = local_history::now();
        let job = worker::submit(move || archive.capture(&options, source, when));
        cx.spawn(async move |this, cx| {
            if let Err(error) = job.result().await {
                let _ = this.update(cx, |s, cx| {
                    s.error(tr!("version.error", error = format!("{error:#}")), cx)
                });
            }
        })
        .detach();
    }

    pub(super) fn open_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.versions.is_some() {
            return;
        }
        if let Err(error) = self.save_all(cx) {
            self.error(error, cx);
            return;
        }
        self.dismiss_selection(w, cx);
        self.menu = None;
        if self.notice.as_ref().is_some_and(|message| !message.error) {
            self.notice = None;
            self.undo_restore = None;
        }
        let file = self
            .active_tab()
            .map(|t| crate::vcs::relative(&t.rel))
            .unwrap_or_default();
        self.versions = Some(State::new(w.focused(cx), file));
        self.focus.focus(w, cx);
        self.load_project_history(None, cx);
    }

    pub(super) fn history_settings_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = self.versions.as_ref().filter(|v| v.sheet.is_none()) {
            self.load_project_history(v.items.get(v.selected).map(|e| e.id), cx);
        }
    }

    fn load_project_history(&mut self, selected: Option<i64>, cx: &mut Context<Self>) {
        let Some(state) = self.versions.as_mut() else {
            return;
        };
        state.loading = true;
        state.error = None;
        self.version_request += 1;
        let request = self.version_request;
        let archive = Archive::new(&self.root);
        let options = self.settings.local_history.clone();
        let task = worker::submit(move || {
            // A capture failure should not make previous milestones inaccessible.
            let warning = archive
                .capture(&options, "You", local_history::now())
                .err()
                .map(|e| format!("{e:#}"));
            let items = archive.project_versions()?;
            let summaries = items
                .iter()
                .enumerate()
                .map(|(i, item)| Summary::between(item, items.get(i + 1)))
                .collect();
            Ok((items, summaries, warning))
        });
        cx.spawn(async move |this, cx| {
            let result = task.result().await;
            let _ = this.update(cx, |s, cx| {
                if request != s.version_request {
                    return;
                }
                let Some(v) = s.versions.as_mut() else {
                    return;
                };
                v.loading = false;
                match result {
                    Ok((items, summaries, warning)) => {
                        v.error = warning;
                        v.summaries = summaries;
                        v.selected = selected
                            .and_then(|id| items.iter().position(|e| e.id == id))
                            .unwrap_or(0);
                        v.items = items;
                        v.compare = None;
                        v.choosing = false;
                        if let Some(index) = v.first_label_if_hidden() {
                            v.selected = index;
                        }
                        s.load_history_file(cx);
                    }
                    Err(e) => {
                        v.items.clear();
                        v.error = Some(format!("{e:#}"));
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }

    fn select_version(&mut self, i: usize, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(v) = self.versions.as_mut() else {
            return;
        };
        if i >= v.items.len() {
            return;
        }
        if v.choosing && v.selected != i {
            v.compare = Some(v.selected.max(i));
            v.selected = v.selected.min(i);
        } else {
            v.selected = i;
            v.compare = None;
        }
        v.choosing = false;
        self.load_history_file(cx);
    }

    fn load_history_file(&mut self, cx: &mut Context<Self>) {
        self.version_request += 1;
        let request = self.version_request;
        let Some(v) = self.versions.as_mut() else {
            return;
        };
        v.page = None;
        cx.notify();
        let Some((current, other)) = v.selection() else {
            return;
        };
        let files = &current.files;
        let choose = if files.contains_key(&v.file)
            || other.is_some_and(|old| old.files.contains_key(&v.file))
        {
            Some(v.file.clone())
        } else {
            files
                .keys()
                .find(|p| basename(p) == "main.tex")
                .or_else(|| files.keys().next())
                .or_else(|| other.and_then(|old| old.files.keys().next()))
                .cloned()
        };
        let Some(path) = choose else {
            v.page = Some(Page::Message(tr!("version.empty").into()));
            return;
        };
        let to = files.get(&path).cloned();
        let from = other.and_then(|old| old.files.get(&path)).cloned();
        let compare = other.is_some();
        v.file = path.clone();
        let archive = Archive::new(&self.root);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { preview(&archive, &path, from, to, compare) })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Some(v) = s.versions.as_mut().filter(|_| s.version_request == request) {
                    v.page = Some(match result {
                        Ok(Page::Source(lines, first, count)) => {
                            let scroll = ListState::new(lines.len(), ListAlignment::Top, px(128.));
                            if let Some(i) = first.filter(|i| *i > 4) {
                                scroll.scroll_to(ListOffset {
                                    item_ix: i - 4,
                                    offset_in_item: px(0.),
                                });
                            }
                            Page::Source(lines, scroll, count)
                        }
                        Ok(Page::Pictures(images)) => Page::Pictures(images),
                        Ok(Page::Message(e)) => Page::Message(e),
                        Err(e) => Page::Message(format!("{e:#}")),
                    });
                    cx.notify()
                }
            });
        })
        .detach();
    }

    fn back_to_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.versions.as_ref().is_some_and(|v| v.restoring) {
            return;
        }
        self.menu = None;
        self.version_request += 1;
        if let Some(v) = self.versions.take() {
            v.previous.as_ref().unwrap_or(&self.focus).focus(w, cx);
        }
        cx.notify();
    }

    pub(super) fn version_key(
        &mut self,
        e: &KeystrokeEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(v) = self.versions.as_mut() else {
            return false;
        };
        match e.keystroke.key.as_str() {
            "escape" => {
                if self.menu.take().is_some() || matches!(v.sheet, Some(Sheet::Working(_))) {
                    return true;
                }
                if v.sheet.take().is_some() {
                    self.focus.focus(w, cx);
                } else if v.drawer {
                    v.drawer = false;
                } else if v.choosing || v.compare.is_some() {
                    let index = v.selected;
                    self.select_version(index, cx);
                } else {
                    self.back_to_editor(w, cx);
                }
            }
            key @ ("up" | "down") if v.sheet.is_none() && self.menu.is_none() && !v.choosing => {
                let choice = if key == "up" {
                    (0..v.selected).rev().find(|&i| v.visible(i))
                } else {
                    (v.selected + 1..v.items.len()).find(|&i| v.visible(i))
                };
                if let Some(i) = choice {
                    let offset = (0..i).filter(|&x| v.visible(x)).count();
                    v.scroll.scroll_to_item(offset);
                    self.select_version(i, cx);
                }
            }
            _ => return false,
        }
        true
    }
}
