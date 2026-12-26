//! The Files sidebar combines local saves with read-only, per-file Git results.
//! Timeline never initializes a repository or writes to Git.
mod actions;
mod events;
#[cfg(feature = "visual-tests")]
mod exercise;
mod preview;
mod search;
mod view;

use super::*;
use chrono::{DateTime, Local};
use local_history::{Archive, Source, worker};
use preview::Mode;
pub(super) use preview::Preview;
use tools::Comparison;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Version {
    rel: String,
    id: String,
    when: i64,
    pub(super) title: String,
    author: Option<String>,
}

impl Version {
    fn local(rel: &str, entry: local_history::Entry) -> Self {
        Self {
            rel: rel.into(),
            title: entry.title().into(),
            when: entry.when,
            id: entry.id,
            author: None,
        }
    }

    fn git(rel: &str, commit: history::Revision) -> Self {
        Self {
            rel: rel.into(),
            id: commit.id,
            when: commit.when.saturating_mul(1000),
            title: commit.message,
            author: Some(commit.author),
        }
    }

    fn symbol(&self) -> &'static str {
        if self.author.is_some() {
            "git-commit-horizontal"
        } else {
            "rotate-ccw-clock"
        }
    }

    fn date(&self) -> String {
        DateTime::from_timestamp_millis(self.when)
            .map(|date| {
                date.with_timezone(&Local)
                    .format("%b %-d, %Y · %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_default()
    }

    fn detail(&self) -> String {
        let origin = match &self.author {
            Some(author) => format!("{author} · {}", &self.id[..7]),
            None => "Local History".into(),
        };
        format!("{}\n{} · {}\n{}", self.title, origin, self.date(), self.rel)
    }

    fn read(&self, root: &Path) -> Result<String> {
        if self.author.is_some() {
            let bytes = history::content(root, &self.id, &crate::vcs::relative(&self.rel))?;
            ensure!(!bytes.contains(&0), "Cannot compare a binary file.");
            Ok(String::from_utf8(bytes).context("Cannot compare non-UTF-8 text.")?)
        } else {
            Archive::new(root).content(&self.rel, &self.id)
        }
    }

    fn refresh_title(&mut self, versions: &[Version]) {
        if let Some(item) = versions
            .iter()
            .find(|v| v.rel == self.rel && v.id == self.id)
        {
            self.title.clone_from(&item.title);
        }
    }
}

#[derive(Default)]
pub(super) struct Timeline {
    pub(super) open: bool,
    pub(super) height: f32,
    clock: Option<Task<()>>,
    path: Option<String>,
    rows: Vec<Version>,
    selected: Option<Version>,
    hide_local: bool,
    hide_git: bool,
    has_git: bool,
    more_git: bool,
    limit: usize,
    git_loading: bool,
    local_loading: bool,
    local_request: u64,
    git_request: u64,
    error: Option<String>,
    git_error: Option<String>,
    scroll: UniformListScrollHandle,
    pub(super) buttons: std::rc::Rc<std::cell::Cell<[Bounds<Pixels>; 2]>>,
    search: search::Search,
}

impl Timeline {
    fn replace_rows(&mut self, git: bool, rows: Vec<Version>) {
        self.rows.retain(|v| v.author.is_some() != git);
        self.rows.extend(rows);
        self.rows.sort_by_key(|v| std::cmp::Reverse(v.when));
    }
}

impl Workspace {
    pub(super) fn toggle_timeline(&mut self, cx: &mut Context<Self>) {
        let open = !self.timeline.open || self.side != Side::Files;
        self.side = Side::Files;
        self.timeline.open = open;
        if open {
            self.refresh_timeline(cx);
        } else {
            self.timeline.clock = None;
        }
        cx.notify();
    }

    pub(super) fn timeline_file_changed(&mut self, cx: &mut Context<Self>) {
        if matches!(self.tools.compare, Some(Comparison::Timeline(_))) {
            self.tools.compare = None;
        }
        let path = self.active_tab().map(|t| t.rel.as_str());
        if path != self.timeline.path.as_deref() {
            self.timeline.rows.clear();
            self.timeline.selected = None;
            self.timeline.limit = 50;
            self.timeline.scroll = Default::default();
            self.refresh_timeline(cx);
        }
    }

    pub(super) fn refresh_timeline(&mut self, cx: &mut Context<Self>) {
        self.timeline.path = self.active_tab().map(|t| t.rel.clone());
        if !self.timeline.open {
            return;
        }
        if self.timeline.clock.is_none() {
            self.timeline.clock = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_secs(60))
                        .await;
                    if this
                        .update(cx, |s, cx| {
                            if s.side == Side::Files && !s.timeline.rows.is_empty() {
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
        self.refresh_local_rows(cx);
        self.refresh_git_rows(cx);
    }

    fn refresh_local_rows(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.timeline;
        state.local_request += 1;
        let request = state.local_request;
        state.error = None;
        state.local_loading = false;
        let Some(path) = state
            .path
            .clone()
            .filter(|path| state.open && !state.hide_local && local_history::supported(path))
        else {
            state.replace_rows(false, vec![]);
            return;
        };
        let archive = Archive::new(&self.root);
        state.local_loading = true;
        let pending = worker::submit(move || {
            Ok(archive
                .list(&path)?
                .into_iter()
                .map(|e| Version::local(&path, e))
                .collect::<Vec<_>>())
        });
        cx.spawn(async move |this, cx| {
            let result = pending.result().await;
            let _ = this.update(cx, |s, cx| {
                let state = &mut s.timeline;
                if request != state.local_request {
                    return;
                }
                state.local_loading = false;
                match result {
                    Ok(rows) => {
                        if let Some(item) = &mut state.selected {
                            item.refresh_title(&rows);
                        }
                        if let Some(Comparison::Timeline(view)) = &mut s.tools.compare {
                            view.version.refresh_title(&rows);
                            if let Mode::With(other) = &mut view.mode {
                                other.refresh_title(&rows);
                            }
                        }
                        state.replace_rows(false, rows);
                    }
                    Err(e) => state.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn refresh_git_rows(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.timeline;
        if !state.open {
            return;
        }
        state.git_request += 1;
        let request = state.git_request;
        state.git_loading = false;
        state.git_error = None;
        state.has_git = self.root.join(".git").exists();
        state.more_git = false;
        let Some(path) = state
            .path
            .clone()
            .filter(|path| state.has_git && !state.hide_git && local_history::supported(path))
        else {
            state.replace_rows(true, vec![]);
            return;
        };
        state.git_loading = true;
        let root = self.root.clone();
        let limit = state.limit.max(50);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    history::for_file(&root, &crate::vcs::relative(&path), limit + 1).map(
                        |revisions| {
                            revisions
                                .into_iter()
                                .map(|r| Version::git(&path, r))
                                .collect::<Vec<_>>()
                        },
                    )
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                let state = &mut s.timeline;
                if request != state.git_request {
                    return;
                }
                state.git_loading = false;
                match result {
                    Ok(mut rows) => {
                        state.more_git = rows.len() > limit;
                        rows.truncate(limit);
                        state.replace_rows(true, rows);
                    }
                    Err(e) => {
                        state.replace_rows(true, vec![]);
                        state.git_error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
