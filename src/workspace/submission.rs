//! A single, cancellable publishing session belongs to the editor window,
//! even when the command was invoked from the detached PDF.
use super::*;
use crate::publishing::{
    Origin, Package, PreflightReport, Selection, SubmissionManifest, SubmissionProfile,
};
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(feature = "visual-tests")]
mod exercise;
mod view;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Step {
    #[default]
    Choose,
    Review,
    Summary,
    Preview,
    Confirm,
    Saved,
}

struct Operation(Arc<AtomicBool>);
impl Drop for Operation {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[derive(Clone, Copy)]
enum Row {
    // Byte boundary of this folder in its first file's normalized path.
    Folder { first: usize, end: usize },
    File(usize),
}

#[derive(Default)]
pub(super) struct State {
    step: Step,
    profile: SubmissionProfile,
    main: Option<String>,
    job: Option<Operation>,
    error: Option<String>,
    manifest: Option<Arc<SubmissionManifest>>,
    selection: Selection,
    package: Option<Arc<Package>>,
    destination: Option<PathBuf>,
    page: usize,
    preview: Option<pdf::PreviewPage>,
    fit_width: bool,
    diagnostics: bool,
    rows: Vec<Row>,
    folded: HashSet<String>,
    cursor: Option<usize>,
    scroll: UniformListScrollHandle,
}

impl State {
    fn report(&self) -> &PreflightReport {
        if let Some(package) = &self.package {
            &package.report
        } else {
            &self.manifest.as_ref().unwrap().report
        }
    }

    fn clear_image(&mut self, cx: &mut Context<Workspace>) {
        if let Some(page) = self.preview.take() {
            cx.defer(move |cx| cx.drop_image(page.image, None));
        }
    }

    pub(super) fn clear(&mut self, cx: &mut Context<Workspace>) {
        self.clear_image(cx);
        *self = Self::default();
    }

    fn go(&mut self, step: Step, cx: &mut Context<Workspace>) {
        self.clear_image(cx);
        self.step = step;
        self.error = None;
        self.show_issues(false);
        if step == Step::Review {
            self.rebuild_tree();
        }
    }

    fn show_issues(&mut self, show: bool) {
        self.diagnostics = show;
        self.cursor = None;
        self.scroll = Default::default();
    }

    // Manifest paths are sorted and use / even on Windows. Folder rows
    // never enter the selection, which always uses stable file indices.
    fn rebuild_tree(&mut self) {
        self.rows.clear();
        let Some(m) = &self.manifest else { return };
        let mut previous = "";
        for (first, file) in m.files.iter().enumerate() {
            let mut visible = true;
            for (end, _) in file.path.match_indices('/') {
                if !previous.starts_with(&file.path[..=end]) {
                    self.rows.push(Row::Folder { first, end });
                }
                if self.folded.contains(&file.path[..end]) {
                    visible = false;
                    break;
                }
            }
            if visible {
                self.rows.push(Row::File(first));
            }
            previous = &file.path;
        }
    }

    fn toggle(&mut self, row: usize) {
        let Some(manifest) = &self.manifest else {
            return;
        };
        if self.step != Step::Review || self.diagnostics || self.job.is_some() {
            return;
        }
        let Some(&item) = self.rows.get(row) else {
            return;
        };
        self.cursor = Some(row);
        let i = match item {
            Row::Folder { first, end } => {
                let path = &manifest.files[first].path[..end];
                if !self.folded.remove(path) {
                    self.folded.insert(path.to_owned());
                }
                self.rebuild_tree();
                return;
            }
            Row::File(i) if manifest.files[i].origin != Origin::Main => i,
            _ => return,
        };
        if !self.selection.remove(&i) {
            self.selection.insert(i);
        }
        self.package = None;
        self.error = None;
    }
}

impl Workspace {
    pub(super) fn open_submission(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.submission.clear_image(cx);
        self.submission = State {
            main: self.reference_project().main_file(),
            ..State::default()
        };
        self.modal(Dialog::Submission, w, cx);
    }

    pub(super) fn invalidate_submission(&mut self, cx: &mut Context<Self>) {
        if self.dialog != Some(Dialog::Submission) || self.submission.step == Step::Saved {
            return;
        }
        self.submission.clear_image(cx);
        self.submission = State {
            main: self.reference_project().main_file(),
            profile: self.submission.profile,
            error: Some(tr!("submit.changed").into()),
            ..State::default()
        };
    }

    pub(super) fn check_submission_revision(&mut self, cx: &mut Context<Self>) {
        let Some(manifest) = self.submission.manifest.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let check = manifest.clone();
            if cx
                .background_spawn(async move { check.check_current() })
                .await
                .is_err()
            {
                let _ = this.update(cx, |s, cx| {
                    if s.submission
                        .manifest
                        .as_ref()
                        .is_some_and(|m| Arc::ptr_eq(m, &manifest))
                    {
                        s.invalidate_submission(cx);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn submission_task<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        run: impl FnOnce(&AtomicBool) -> Result<T> + Send + 'static,
        apply: impl FnOnce(&mut State, T, &mut Context<Self>) -> Result<()> + 'static,
    ) {
        if self.submission.job.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.submission.job = Some(Operation(cancel.clone()));
        self.submission.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let flag = cancel.clone();
            let result = cx.background_spawn(async move { run(&flag) }).await;
            let _ = this.update(cx, |s, cx| {
                if s.dialog != Some(Dialog::Submission) || cancel.load(Ordering::Acquire) {
                    return;
                }
                let state = &mut s.submission;
                state.job = None;
                if let Err(e) = result.and_then(|value| apply(state, value, cx)) {
                    state.error = Some(format!("{e:#}"));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn submission_edits_pending(&self) -> bool {
        self.tabs.iter().any(|tab| tab.dirty || tab.merge.is_some()) || !self.chat.review.is_empty()
    }

    fn prepare_submission(&mut self, cx: &mut Context<Self>) {
        let Some(main) = self.reference_project().main_file() else {
            self.submission.error = Some(tr!("submit.no_main").into());
            cx.notify();
            return;
        };
        if self.submission_edits_pending() {
            self.submission.error = Some(tr!("research.save").into());
            cx.notify();
            return;
        }
        let (root, engine, profile) = (
            self.root.clone(),
            self.compiler_options.engine,
            self.submission.profile,
        );
        self.submission.main = Some(main.clone());
        self.submission_task(
            cx,
            move |cancel| SubmissionManifest::prepare(root, main, engine, profile, cancel),
            |state, manifest, cx| {
                state.selection = manifest.selection();
                state.folded.clear();
                state.manifest = Some(Arc::new(manifest));
                state.go(Step::Review, cx);
                Ok(())
            },
        );
    }

    fn verify_submission(&mut self, cx: &mut Context<Self>) {
        let Some(manifest) = self.submission.manifest.clone() else {
            return;
        };
        let selection = self.submission.selection.clone();
        self.submission_task(
            cx,
            move |cancel| manifest.verify(&selection, cancel),
            |state, package, cx| {
                state.package = Some(Arc::new(package));
                state.go(Step::Summary, cx);
                Ok(())
            },
        );
    }

    fn preview_submission(&mut self, page: usize, cx: &mut Context<Self>) {
        let Some(package) = self.submission.package.clone() else {
            return;
        };
        if page >= package.pages || self.submission.job.is_some() {
            return;
        }
        let Some(pdf) = package.preview.clone() else {
            return;
        };
        self.submission_task(
            cx,
            move |_| pdf::preview_page(&pdf, page, 1360),
            move |state, preview, cx| {
                state.go(Step::Preview, cx);
                state.preview = Some(preview);
                state.page = page;
                Ok(())
            },
        );
    }

    fn pick_submission_path(&mut self, cx: &mut Context<Self>) {
        let Some(package) = self.submission.package.clone() else {
            return;
        };
        let name = self.submission.profile.name(&self.root);
        let rx = cx.prompt_for_new_path(&self.root, Some(&name));
        cx.spawn(async move |this, cx| {
            let result = rx.await;
            let _ = this.update(cx, |s, cx| {
                if s.dialog != Some(Dialog::Submission)
                    || !s
                        .submission
                        .package
                        .as_ref()
                        .is_some_and(|p| Arc::ptr_eq(p, &package))
                {
                    return;
                }
                match result {
                    Ok(Ok(Some(path))) => s.save_submission(path, cx),
                    Ok(Err(e)) => {
                        s.submission.error = Some(e.to_string());
                        cx.notify();
                    }
                    _ => {}
                }
            });
        })
        .detach();
    }

    fn save_submission(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(package) = self.submission.package.clone() else {
            return;
        };
        let Some(manifest) = self.submission.manifest.clone() else {
            return;
        };
        let confirmed = self.submission.step == Step::Confirm;
        if self.compiler_options.engine != manifest.engine
            || self.reference_project().main_file().as_ref() != Some(&manifest.main)
            || self.submission_edits_pending()
        {
            self.invalidate_submission(cx);
            cx.notify();
            return;
        }
        self.submission_task(
            cx,
            move |cancel| {
                let file = package.stage(&path, confirmed, cancel)?;
                manifest.check_current()?;
                Ok((file, path))
            },
            |state, (file, path), cx| {
                file.persist_noclobber(&path).map_err(|e| e.error)?;
                state.destination = Some(path);
                state.manifest = None;
                state.package = None;
                state.go(Step::Saved, cx);
                Ok(())
            },
        );
    }

    fn submission_next(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.submission;
        if state.job.is_some() {
            return;
        }
        match state.step {
            Step::Choose => self.prepare_submission(cx),
            Step::Review => self.verify_submission(cx),
            Step::Summary if !state.package.as_ref().unwrap().report.compiled => {
                state.go(Step::Confirm, cx);
                cx.notify();
            }
            Step::Summary | Step::Confirm => self.pick_submission_path(cx),
            Step::Preview => self.submission_back(cx),
            Step::Saved => {
                if let Some(path) = &state.destination {
                    cx.reveal_path(path);
                }
                self.dismiss(w, cx);
            }
        }
    }

    fn submission_back(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.submission;
        if state.job.is_some() {
            return;
        }
        match state.step {
            Step::Preview | Step::Confirm => state.go(Step::Summary, cx),
            Step::Summary => {
                state.package = None;
                state.go(Step::Review, cx);
            }
            Step::Review => {
                state.manifest = None;
                state.go(Step::Choose, cx);
            }
            _ => return,
        }
        cx.notify();
    }

    fn submission_location(&self, i: usize) -> Option<(String, usize)> {
        let issue = self.submission.report().issues.get(i)?;
        let path = issue.file.as_ref()?;
        let file = self
            .files
            .iter()
            .find(|f| f.kind.is_text() && f.rel == *path)?;
        Some((file.rel.clone(), issue.line.unwrap_or(1)))
    }

    fn jump_to_submission_issue(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((path, line)) = self.submission_location(i) {
            self.dismiss(w, cx);
            self.jump(&path, line, w, cx);
        }
    }

    pub(super) fn submission_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.submission;
        match key {
            "escape"
                if state.job.is_none() && matches!(state.step, Step::Preview | Step::Confirm) =>
            {
                self.submission_back(cx)
            }
            "escape" => self.dismiss(w, cx),
            _ if state.job.is_some() => return,
            "tab" if state.step == Step::Review => state.show_issues(!state.diagnostics),
            "enter" | "space"
                if (state.diagnostics || state.step == Step::Summary) && state.cursor.is_some() =>
            {
                let i = state.cursor.unwrap();
                self.jump_to_submission_issue(i, w, cx);
            }
            "enter" => self.submission_next(w, cx),
            "up" | "down" | "left" | "right" if state.step == Step::Choose => {
                state.profile = if matches!(key, "up" | "left") {
                    SubmissionProfile::Arxiv
                } else {
                    SubmissionProfile::Journal
                };
            }
            "w" if state.step == Step::Preview => state.fit_width = !state.fit_width,
            "left" | "right" if state.step == Step::Preview => {
                let next = if key == "left" {
                    state.page.saturating_sub(1)
                } else {
                    state.page + 1
                };
                self.preview_submission(next, cx);
            }
            "left" => self.submission_back(cx),
            "up" | "down" if matches!(state.step, Step::Review | Step::Summary) => {
                let len = if state.diagnostics || state.step == Step::Summary {
                    state.report().issues.len()
                } else {
                    state.rows.len()
                };
                let Some(last) = len.checked_sub(1) else {
                    return;
                };
                let i = state.cursor.map_or(0, |i| {
                    if key == "down" {
                        (i + 1).min(last)
                    } else {
                        i.saturating_sub(1)
                    }
                });
                state.cursor = Some(i);
                state.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
            }
            "space" if state.step == Step::Review && !state.diagnostics => {
                if let Some(i) = state.cursor {
                    state.toggle(i);
                }
            }
            "p" if state.step == Step::Summary => self.preview_submission(0, cx),
            _ => return,
        }
        cx.notify();
    }
}
