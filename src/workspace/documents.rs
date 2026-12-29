use super::*;
mod draft;
#[cfg(feature = "visual-tests")]
mod exercise;
mod references;

pub(super) mod spelling;

pub(super) struct Tab {
    pub rel: String,
    pub kind: Kind,
    pub editor: Option<Entity<EditorState>>,
    pub syntax: latex::Syntax,
    colors: Option<gpui_component::input::TextDecorationCollection>,
    pub matches: Option<gpui_component::input::TextDecorationCollection>,
    pub large: bool,
    pub dirty: bool,
    pub image: Option<Arc<Image>>,
    pub inline: Option<Preview>,
    pub document: Option<std::rc::Rc<std::cell::OnceCell<SharedString>>>,
    pub image_zoom: f32,
    pub diagnostic_marks: Option<gpui_component::input::TextDecorationCollection>,
    pub crop: Option<pdf::Region>,
    pub image_bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    pub image_size: Option<(f32, f32)>,
    pub crop_from: Option<pictures::CropDrag>,
    spelling: Option<gpui_component::input::TextDecorationCollection>,
    pub saved: String,
    pub save_source: local_history::Source,
    pub merge: Option<merge::Merge>,
    crlf: bool,
}
impl Tab {
    pub(super) fn disk_text(&self) -> String {
        if !self.dirty {
            self.saved.clone()
        } else if self.crlf {
            self.syntax.text.replace('\n', "\r\n")
        } else {
            self.syntax.text.clone()
        }
    }

    fn write(&mut self, root: &Path, force: bool) -> Result<Option<String>> {
        let dest = project::project_path(root, &self.rel)?;
        let text = self.disk_text();
        let previous = if force {
            fs::read_to_string(&dest).ok()
        } else {
            let existing = fs::read_to_string(&dest)
                .with_context(|| tr!("document.moved", file = self.rel))?;
            ensure!(
                existing == self.saved || existing == text,
                "{}",
                tr!("document.changed", file = self.rel)
            );
            Some(existing)
        };
        project::atomic_write(&dest, text.as_bytes())?;
        self.saved = text;
        self.dirty = false;
        Ok(previous)
    }
}
impl Workspace {
    pub(super) fn load_files(&mut self, cx: &mut Context<Self>) {
        self.refresh_check(cx);
        match project::scan(&self.root) {
            Ok(files) => {
                self.files = files;
                if self.dialog == Some(Dialog::Search) {
                    self.filter_files(cx);
                }
                self.index_commands(cx);
                self.refresh_project_tools(cx);
            }
            Err(e) => self.error(e, cx),
        }
        self.update_outline(cx);
    }
    pub(super) fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|i| self.tabs.get(i))
    }
    pub(super) fn active_editor(&self) -> Option<Entity<EditorState>> {
        self.active_tab()?.editor.clone()
    }
    pub(super) fn open_tab(&mut self, rel: String, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.tabs.iter().position(|t| t.rel == rel) {
            self.switch_tab(i, w, cx);
            return;
        }
        let large = self.files.iter().any(|f| f.rel == rel && f.large());
        match self.read_tab(rel, large, w, cx) {
            Ok(tab) => {
                self.tabs.push(tab);
                self.switch_tab(self.tabs.len() - 1, w, cx)
            }
            Err(e) => self.error(e, cx),
        }
    }
    pub(super) fn confirm_large(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.active {
            match self.read_tab(self.tabs[i].rel.clone(), false, w, cx) {
                Ok(tab) => {
                    self.tabs[i] = tab;
                    self.switch_tab(i, w, cx)
                }
                Err(e) => self.error(e, cx),
            }
        }
    }
    pub(super) fn recovery_key(&self, rel: &str) -> String {
        format!("draft:{}:{}", self.root.display(), rel)
    }
    pub(super) fn read_tab(
        &self,
        rel: String,
        large: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Tab> {
        let path = project::project_path(&self.root, &rel)?;
        ensure!(path.is_file(), "{}", tr!("document.missing", rel = rel));
        let kind = Kind::from_name(&rel).context(tr!("document.unsupported"))?;
        let mut image = None;
        let mut editor = None;
        let mut colors = None;
        let mut inline = None;
        let mut document = None;
        let mut raw = String::new();
        let mut crlf = false;
        let mut syntax = latex::Syntax::new(kind, String::new());
        let mut dirty = false;
        if !large {
            match kind {
                Kind::Image => {
                    image = Some(image_from_file(&path, fs::read(&path)?)?);
                }
                Kind::Document => {
                    let content = std::rc::Rc::new(std::cell::OnceCell::new());
                    document = Some(content.clone());
                    cx.spawn(async move |this, cx| {
                        let result = cx
                            .background_spawn(async move {
                                use crate::reader::{self, Document};
                                let doc = Document::parse(&path, reader::bytes(&path)?)?;
                                let Document::Markdown(mut text) = doc else {
                                    anyhow::bail!("{}", tr!("document.format"));
                                };
                                if text.len() > reader::MAX_RESULT {
                                    text.truncate(text.floor_char_boundary(reader::MAX_RESULT));
                                    text.push_str(tr!("document.truncated"));
                                }
                                Ok::<_, anyhow::Error>(text)
                            })
                            .await;
                        let _ = content.set(
                            result
                                .unwrap_or_else(|e| tr!("document.preview", e = e))
                                .into(),
                        );
                        let _ = this.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                }
                Kind::Pdf => {
                    let mut preview = Preview::new(w, cx);
                    preview.load(fs::read(&path)?, rel.clone(), SyncMap::default(), w, cx)?;
                    inline = Some(preview);
                }
                _ => {
                    raw = project::read(&self.root, &rel)?;
                    crlf = raw.contains("\r\n");
                    let mut text = raw.replace("\r\n", "\n");
                    if !self.links.contains(&rel)
                        && let Some((prior, draft)) = self
                            .store
                            .get::<Option<(String, String)>>(&self.recovery_key(&rel))
                        && draft != text
                    {
                        // Keep the original disk base. When an external edit caused
                        // the failed save, restoring the draft must still conflict.
                        raw = prior;
                        crlf = raw.contains("\r\n");
                        text = draft;
                        dirty = true;
                    }
                    syntax.update(text.clone());
                    let decorations = syntax.decorations(self.p(w).dark);
                    let wrap = !self.settings.nowrap;
                    let view = cx.weak_entity();
                    let linked = self.links.contains(&rel);
                    let e = cx.new(|cx| {
                        let mut editor = EditorState::new(w, cx)
                            .line_number(true)
                            .soft_wrap(wrap)
                            .scroll_beyond_last_line(Some(10))
                            .searchable(false)
                            .default_value(text);
                        editor.set_readonly(linked, cx);
                        if matches!(kind, Kind::Tex | Kind::Style) {
                            editor.lsp_mut().completion_provider =
                                Some(std::rc::Rc::new(completion::Provider(view)));
                        }
                        editor
                    });
                    colors = Some(
                        e.update(cx, |s, cx| s.create_decorations_collection(decorations, cx)),
                    );
                    if matches!(kind, Kind::Tex | Kind::Style) {
                        e.update(cx, |ed, cx| {
                            ed.set_folding(true, w, cx);
                            folding::sync(&syntax, ed, cx);
                        });
                    }
                    cx.subscribe_in(&e, w, |s, editor, ev: &InputEvent, w, cx| match ev {
                        InputEvent::Change => {
                            // Programmatic replacements have already updated the
                            // syntax tree and must not reopen a citation popup.
                            if s.changed(editor, w, cx)
                                && s.active_tab().is_some_and(|t| {
                                    t.kind == Kind::Tex && t.editor.as_ref() == Some(editor)
                                })
                            {
                                s.inline_citations(w, cx);
                            }
                        }
                        InputEvent::Blur if s.dialog.is_none() => {
                            if s.active_editor().as_ref() == Some(editor) {
                                s.citations.close_inline();
                            }
                            s.delayed_save(cx);
                        }
                        _ => {}
                    })
                    .detach();
                    // Refresh selection-dependent menu actions for keyboard
                    // selections as well as mouse drags.
                    let mut had_selection = false;
                    cx.observe(&e, move |s, editor, cx| {
                        let selected = !editor.read(cx).selected_range().is_empty();
                        let changed = std::mem::replace(&mut had_selection, selected) != selected;
                        let Some(tab) = s
                            .active_tab()
                            .filter(|t| t.editor.as_ref() == Some(&editor))
                        else {
                            return;
                        };
                        let refresh = tab.merge.is_some() || changed;
                        let moved = tab.kind == Kind::Tex && s.sync_outline_cursor(cx);
                        let closed = s.dismiss_moved_citation(&editor, cx);
                        if refresh || moved || closed {
                            cx.notify();
                        }
                    })
                    .detach();
                    if kind == Kind::Tex {
                        self.label_completions(&e, cx);
                    }
                    editor = Some(e);
                }
            }
        }
        let image_size = image
            .as_ref()
            .and_then(|i| {
                image::ImageReader::new(std::io::Cursor::new(i.bytes()))
                    .with_guessed_format()
                    .ok()?
                    .into_dimensions()
                    .ok()
            })
            .map(|(w, h)| (w as f32, h as f32));
        Ok(Tab {
            merge: None,
            colors,
            matches: None,
            image_size,
            diagnostic_marks: None,
            image_bounds: Default::default(),
            crop_from: None,
            rel,
            kind,
            large,
            dirty,
            image,
            editor,
            inline,
            document,
            syntax,
            spelling: None,
            saved: raw,
            save_source: Default::default(),
            crlf,
            image_zoom: 1.,
            crop: None,
        })
    }
    pub(super) fn switch_tab(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        self.update_outline(cx);
        self.reset_find(cx);
        self.stops = None;
        self.citations.close_inline();
        self.active = Some(i);
        self.tab_scroll.scroll_to_item(i);
        self.timeline_file_changed(cx);
        self.sync_outline_cursor(cx);
        self.find.selection = None;
        self.refresh_check(cx);
        self.find.hover = None;
        if self.chat.mode == ChatMode::Maximum {
            self.chat.mode = ChatMode::Minimal;
        }
        self.citation_tab_changed(cx);
        if self.panel == Panel::Info {
            self.update_metrics(cx);
        }
        let rel = &self.tabs[i].rel;
        for dir in Path::new(rel).ancestors().skip(1) {
            self.open_dirs.insert(dir.to_string_lossy().into());
        }
        if let Some(editor) = self.active_editor() {
            editor.update(cx, |e, cx| e.focus(w, cx))
        } else {
            self.focus.focus(w, cx)
        }
        if self.tabs[i].kind == Kind::Tex && !self.build.root.is_empty() {
            let root = project::tex_root(
                &self.root,
                &self.files,
                rel,
                self.compiler_options.main.as_deref(),
            );
            if root.as_ref() != Some(&self.build.root) {
                self.start_preview(w, cx)
            }
        }
        self.schedule_spelling(cx);
        cx.notify()
    }
    pub(super) fn close_tab(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        if let Err(e) = self.save(i, cx) {
            self.error(e, cx);
            return;
        }
        self.remove_tab(i, w, cx)
    }
    pub(super) fn remove_tab(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let mut t = self.tabs.remove(i);
        if let Some(ref mut preview) = t.inline {
            preview.clear(w, cx)
        }
        if let Some(img) = t.image {
            img.remove_asset(cx);
        }
        self.active = match self.active {
            Some(_) if self.tabs.is_empty() => None,
            Some(a) if a > i => Some(a - 1),
            Some(a) => Some(a.min(self.tabs.len() - 1)),
            _ => None,
        };
        if let Some(next) = self.active {
            self.switch_tab(next, w, cx)
        } else {
            self.timeline_file_changed(cx);
            self.schedule_check(cx);
            self.focus.focus(w, cx);
            cx.notify()
        }
    }
    pub(super) fn restyle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let p = self.p(w);
        for t in &self.tabs {
            if let Some(editor) = &t.editor {
                editor.update(cx, |s, cx| {
                    s.set_soft_wrap(!self.settings.nowrap, w, cx);
                });
                if let Some(colors) = &t.colors {
                    colors.set(t.syntax.decorations(p.dark), cx)
                }
            }
        }
        if self.tabs.iter().any(|tab| tab.diagnostic_marks.is_some()) {
            self.mark_live(cx);
        }
        if self.settings.spelling {
            self.schedule_spelling(cx);
        }
        cx.notify()
    }
    pub(super) fn changed_by(
        &mut self,
        editor: &Entity<EditorState>,
        source: local_history::Source,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.changed(editor, w, cx);
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|t| t.editor.as_ref() == Some(editor) && t.dirty)
        {
            tab.save_source = source;
        }
    }

    pub(super) fn changed(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let dark = self.p(w).dark;
        let active = self.active_editor().as_ref() == Some(editor);
        let Some(t) = self
            .tabs
            .iter_mut()
            .find(|t| t.editor.as_ref() == Some(editor))
        else {
            return false;
        };
        let text = editor.read(cx).value().to_string();
        if t.syntax.text == text {
            return false;
        }
        t.dirty = if t.crlf {
            t.saved.replace("\r\n", "\n") != text
        } else {
            t.saved != text
        };
        if active
            && self
                .stops
                .as_mut()
                .is_some_and(|stops| !stops.track(&t.syntax.text, &text))
        {
            self.stops = None;
        }
        t.syntax.update(text);
        let dec = t.syntax.decorations(dark);
        if let Some(colors) = &t.colors {
            colors.set(dec, cx)
        }
        if matches!(t.kind, Kind::Tex | Kind::Style) {
            editor.update(cx, |ed, cx| folding::sync(&t.syntax, ed, cx));
        }
        let builds = matches!(t.kind, Kind::Tex | Kind::Style | Kind::Bib);
        if !t.dirty {
            t.save_source = Default::default();
            let rel = t.rel.clone();
            let _ = self.store.set(&self.recovery_key(&rel), &());
        }
        if builds {
            self.schedule_check(cx);
        }
        self.close_reference(cx);
        if self.find.visible {
            self.mark_matches(cx);
        }
        if self.active_editor().as_ref() == Some(editor) {
            self.schedule_spelling(cx);
        }
        self.delayed_save(cx);
        self.invalidate_submission(cx);
        self.refresh_project_tools(cx);
        if builds {
            self.update_outline(cx);
        }
        if builds && self.settings.realtime {
            self.build.scheduled = Some(cx.spawn_in(w, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1500))
                    .await;
                let _ = this.update_in(cx, |v, w, cx| {
                    v.build.scheduled = None;
                    if v.settings.realtime {
                        v.compile(false, w, cx)
                    }
                });
            }));
        }
        cx.notify();
        true
    }
    fn delayed_save(&mut self, cx: &mut Context<Self>) {
        self.save_seq += 1;
        let seq = self.save_seq;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |s, cx| {
                if s.save_seq == seq
                    && let Err(e) = s.save_all(cx)
                {
                    s.error(e, cx)
                }
            });
        })
        .detach();
    }
    pub(super) fn write_tab(
        &mut self,
        i: usize,
        force: bool,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if !self.tabs[i].dirty || !self.tabs[i].kind.is_text() {
            return Ok(());
        }
        self.links.writable(&self.root, &self.tabs[i].rel)?;
        let previous = self.tabs[i].write(&self.root, force)?;
        let source = std::mem::take(&mut self.tabs[i].save_source);
        let tab = &self.tabs[i];
        self.record_history(&tab.rel, previous.as_deref(), Some(&tab.saved), source, cx);
        if let Some(tools::Comparison::Timeline(view)) = &mut self.tools.compare {
            view.saved(tab, previous.as_deref());
        }
        self.store.set(&self.recovery_key(&tab.rel), &())?;
        cx.notify();
        Ok(())
    }
    fn save(&mut self, i: usize, cx: &mut Context<Self>) -> Result<()> {
        if let Err(e) = self.write_tab(i, false, cx) {
            let t = &self.tabs[i];
            if !t.dirty {
                return Err(e);
            }
            let rel = t.rel.clone();
            let _ = self
                .store
                .set(&self.recovery_key(&rel), &(&t.saved, &t.syntax.text));
            if self.dialog.is_none() {
                self.dialog = Some(Dialog::Conflict(rel));
            }
            cx.notify();
            return Err(e);
        }
        Ok(())
    }
    pub(super) fn save_all(&mut self, cx: &mut Context<Self>) -> Result<()> {
        for i in 0..self.tabs.len() {
            self.save(i, cx)?;
        }
        Ok(())
    }
    pub(super) fn archive_draft(&self, t: &Tab) -> Result<()> {
        let recovery = self.store.home.join("Recovery").join(format!(
            "{}-{}",
            uuid::Uuid::new_v4(),
            basename(&t.rel)
        ));
        project::atomic_write(&recovery, t.syntax.text.as_bytes())
    }
    pub(super) fn persist_on_quit(&mut self, cx: &mut Context<Self>) {
        self.build.job = None;
        for i in 0..self.tabs.len() {
            if self.save(i, cx).is_err() {
                let t = &self.tabs[i];
                let _ = self.archive_draft(t);
            }
        }
        if let Err(error) = local_history::worker::flush() {
            eprintln!("Local History: {error:#}");
        }
    }
    pub(super) fn manual_save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.settings.auto_format {
            self.format(w, cx);
        }
        if let Err(e) = self.save_all(cx) {
            self.error(e, cx);
        }
    }
    pub(super) fn watch_project(
        &self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Result<notify::RecommendedWatcher> {
        use notify::{RecursiveMode, Watcher};
        use std::sync::atomic::{AtomicBool, Ordering};
        let (sender, events) = async_channel::bounded(1);
        let needs_scan = Arc::new(AtomicBool::new(false));
        let changed_files = needs_scan.clone();
        let history_changed = Arc::new(AtomicBool::new(false));
        let history_events = history_changed.clone();
        let git_changed = Arc::new(AtomicBool::new(false));
        let git_events = git_changed.clone();
        let root = self.root.clone();
        let mut watcher =
            notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
                let Ok(event) = result else { return };
                if event.kind.is_access() {
                    return;
                }
                let mut git = false;
                let mut files = false;
                for rel in event
                    .paths
                    .iter()
                    .filter_map(|path| path.strip_prefix(&root).ok())
                {
                    if rel.starts_with(".git") {
                        git |= [
                            ".git",
                            ".git/HEAD",
                            ".git/index",
                            ".git/index.lock",
                            ".git/config",
                            ".git/packed-refs",
                            ".git/info/exclude",
                        ]
                        .into_iter()
                        .any(|name| rel == Path::new(name))
                            || rel.starts_with(".git/refs/heads")
                            || rel.starts_with(".git/refs/tags");
                    } else if rel == Path::new(".gitignore") {
                        git = true;
                    } else {
                        let visible = rel.iter().all(|part| {
                            !part.to_string_lossy().starts_with('.') && part != "node_modules"
                        });
                        files |= visible;
                        if visible
                            && rel.to_str().is_some_and(|name| {
                                local_history::snapshots::input_file(
                                    &root,
                                    &crate::vcs::relative(name),
                                )
                            })
                        {
                            history_events.store(true, Ordering::Release);
                        }
                    }
                }
                if files {
                    changed_files.store(true, Ordering::Release);
                }
                if git {
                    git_events.store(true, Ordering::Release);
                }
                if files || git {
                    let _ = sender.try_send(());
                }
            })?;
        watcher.watch(&self.root, RecursiveMode::Recursive)?;
        let root = self.root.clone();
        cx.spawn_in(w, async move |this, cx| {
            while events.recv().await.is_ok() {
                // Coalesce the temporary file, rename, PDF and SyncTeX events of a build.
                cx.background_executor()
                    .timer(Duration::from_millis(170))
                    .await;
                let _ = events.try_recv();
                let capture = history_changed.swap(false, Ordering::AcqRel);
                let entries = if needs_scan.swap(false, Ordering::AcqRel) {
                    let path = root.clone();
                    cx.background_spawn(async move { project::scan(&path) })
                        .await
                        .ok()
                } else {
                    None
                };
                if this
                    .update_in(cx, |s, w, cx| {
                        if !s.quitting && !s.versions.as_ref().is_some_and(|v| v.restoring) {
                            if let Some(entries) = entries
                                && entries != s.files
                            {
                                s.update_files(entries, w, cx);
                            }
                            if capture {
                                s.capture_project("You", cx);
                            }
                            s.refresh_git_view(w, cx);
                            if git_changed.swap(false, Ordering::AcqRel) {
                                s.refresh_git_rows(cx);
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Ok(watcher)
    }
    pub(super) fn refresh_project(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match project::scan(&self.root) {
            Ok(entries) => self.update_files(entries, w, cx),
            Err(e) => self.error(e, cx),
        }
    }
    fn update_files(&mut self, entries: Vec<Entry>, w: &mut Window, cx: &mut Context<Self>) {
        self.schedule_check(cx);
        let old = std::mem::replace(&mut self.files, entries);
        self.check_submission_revision(cx);
        if self.files != old {
            self.index_commands(cx);
        }
        let mut rebuild = false;
        for i in 0..self.tabs.len() {
            let t = &self.tabs[i];
            if t.dirty || t.large || t.crop.is_some() {
                continue;
            }
            let Some(entry) = self
                .files
                .iter()
                .find(|f| f.rel == t.rel && f.kind == t.kind)
            else {
                continue;
            };
            if t.kind.is_text() {
                // Our own autosave and the common disk case leave undo/selection intact.
                if !project::read(&self.root, &t.rel).is_ok_and(|text| text != t.saved) {
                    continue;
                }
            } else if old.iter().find(|f| f.rel == t.rel) == Some(entry) {
                continue;
            }
            let caret = t.editor.as_ref().map(|e| {
                (
                    e.read(cx).cursor_position(),
                    e.read(cx).scroll_offset(),
                    e.focus_handle(cx).is_focused(w),
                )
            });
            let Ok(mut tab) = self.read_tab(t.rel.clone(), entry.large(), w, cx) else {
                continue;
            };
            if let (Some((position, scroll, focused)), Some(editor)) = (caret, &tab.editor) {
                // A new review starts at its first edit, regardless of where
                // the author was reading before the agent changed this file.
                let review = self
                    .chat
                    .review
                    .for_file(&t.rel)
                    .filter(|_| t.merge.is_none());
                let first = review.and_then(|proposal| {
                    proposal.hunks().first().map(|h| h.line.saturating_sub(1))
                });
                editor.update(cx, |s, cx| {
                    if let Some(line) = first {
                        s.set_cursor_position(
                            gpui_component::input::Position::new(line as u32, 0),
                            w,
                            cx,
                        );
                    } else {
                        s.set_cursor_position(position, w, cx);
                        s.set_scroll_offset(scroll, cx);
                    }
                    if focused {
                        s.focus(w, cx)
                    }
                });
            }
            rebuild |= matches!(tab.kind, Kind::Tex | Kind::Style | Kind::Bib);
            tab.image_zoom = t.image_zoom;
            let mut previous = std::mem::replace(&mut self.tabs[i], tab);
            if let Some(img) = previous.image.take() {
                img.remove_asset(cx);
            }
            if let Some(pdf) = previous.inline.as_mut() {
                pdf.clear(w, cx);
            }
            if self.active == Some(i) {
                self.stops = None;
                self.find.selection = None;
                self.find.hover = None;
                if self.find.visible {
                    self.mark_matches(cx);
                }
            }
        }
        self.refresh_project_tools(cx);
        self.update_outline(cx);
        if rebuild
            && self.settings.realtime
            && !self.chat.busy()
            && self.chat.review.is_empty()
            && self.build.job.is_none()
            && !self.tabs.iter().any(|t| t.dirty)
        {
            self.compile(false, w, cx);
        }
        self.schedule_spelling(cx);
        cx.notify()
    }
    pub(super) fn start_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let name = self.active_tab().map(|t| t.rel.as_str()).unwrap_or("");
        if let Some(root) = project::tex_root(
            &self.root,
            &self.files,
            name,
            self.compiler_options.main.as_deref(),
        ) {
            self.build.root = root.clone();
            let pdf = Path::new(basename(&root))
                .with_extension("pdf")
                .to_string_lossy()
                .into_owned();
            if let Ok(path) = project::project_path(&self.root, &pdf)
                && let Ok(data) = fs::read(&path)
            {
                let _ = self.preview.load(
                    data,
                    pdf,
                    SyncMap::load(&self.root, &root).unwrap_or_default(),
                    w,
                    cx,
                );
            }
            self.compile(false, w, cx);
        } else if let Some(rel) = &self.compiler_options.main {
            self.build.recovery = Default::default();
            self.build.error = Some(tr!("document.missing", rel = rel).to_string());
            cx.notify();
        }
    }
    pub(super) fn compile(&mut self, manual: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.begin_build(manual, None, None, w, cx) {
            self.error(e, cx);
        }
    }

    /// A journal migration requests a normal check even when live preview is
    /// disabled. Never format again after the author approved exact bytes.
    pub(super) fn check_manuscript(
        &mut self,
        target: &str,
        reply: crate::agent::LatexReply,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let active = self
            .active_tab()
            .map(|t| t.rel.as_str())
            .unwrap_or_default();
        ensure!(
            project::tex_root(
                &self.root,
                &self.files,
                active,
                self.compiler_options.main.as_deref()
            )
            .as_deref()
                == Some(target),
            "{}",
            tr!("document.return", target = target)
        );
        ensure!(
            !self.tabs.iter().any(|t| t.dirty),
            "{}",
            tr!("document.unsaved", target = target)
        );
        self.begin_build(true, Some(reply), None, w, cx)
    }

    pub(super) fn after_agent_edits(
        &mut self,
        reply: crate::agent::LatexReply,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.build.draft {
            if self.settings.realtime {
                self.compile(false, w, cx);
            }
            let _ = reply.send(Err(anyhow::anyhow!("{}", tr!("document.draft"))));
        } else if !self.settings.realtime {
            let _ = reply.send(Err(anyhow::anyhow!("{}", tr!("document.auto_off"))));
        } else if let Err(err) = self.begin_build(false, Some(reply.clone()), None, w, cx) {
            let _ = reply.send(Err(err));
        }
    }

    // This is the only entry point that can authorize a download. A menu
    // click for an earlier document or build must never authorize a new one.
    pub(super) fn download_packages(&mut self, seq: u64, w: &mut Window, cx: &mut Context<Self>) {
        let compiler::Recovery::Packages { revision, .. } = self.build.recovery else {
            return;
        };
        if self.compiler_options.strict_offline || self.build.seq != seq || self.build.job.is_some()
        {
            return;
        }
        if self.reference_project().main_file().as_deref() != Some(self.build.root.as_str()) {
            self.compile(false, w, cx);
            return;
        }
        if let Err(e) = self.begin_build(true, None, Some(revision), w, cx) {
            self.error(e, cx);
        }
    }

    fn begin_build(
        &mut self,
        manual: bool,
        reply: Option<crate::agent::LatexReply>,
        approval: Option<[u8; 32]>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let draft = self.build.draft;
        // A draft never produces a validation report. Reject the request
        // before registering a reply that would otherwise never be sent.
        ensure!(!draft || reply.is_none(), "{}", tr!("document.draft"));
        self.build.scheduled = None;
        if matches!(self.menu, Some((Popup::Compile, _))) {
            self.menu = None;
        }
        if !draft && approval.is_none() && self.settings.auto_format && manual && reply.is_none() {
            self.format(w, cx)
        }
        let root = if draft {
            self.reference_project().main_file()
        } else {
            self.save_all(cx)?;
            let active = self.active_tab().map(|t| t.rel.as_str()).unwrap_or("");
            project::tex_root(
                &self.root,
                &self.files,
                active,
                self.compiler_options.main.as_deref(),
            )
        }
        .with_context(|| match &self.compiler_options.main {
            Some(rel) => tr!("document.missing", rel = rel).to_string(),
            None => tr!("document.no_tex").to_string(),
        })?;
        if let Some(old) = self.build.agent_reply.take() {
            let _ = old.send(Err(anyhow::anyhow!("{}", tr!("document.superseded"))));
        }
        self.build.agent_reply = reply;
        self.build.report = None;
        self.build.elapsed = None;
        let started = std::time::Instant::now();
        if !matches!(self.tools.compare, Some(tools::Comparison::Timeline(_))) {
            self.tools.compare = None;
        }
        self.build.seq += 1;
        let seq = self.build.seq;
        self.build.job = None;
        self.build.error = None;
        self.build.logs.clear();
        self.build.recovery = Default::default();
        self.build.root = root.clone();
        let run = self.compiler_options.run(approval);
        let (job, rx) = if draft {
            let buffers = self
                .tabs
                .iter()
                .filter(|t| t.dirty && t.editor.is_some() && t.kind.is_text())
                .map(|t| (t.rel.clone(), t.syntax.text.clone()))
                .collect();
            compiler::Job::draft(self.root.clone(), root, buffers, run)
        } else {
            compiler::Job::start(self.root.clone(), root, run)
        };
        self.build.fetching = approval.is_some();
        self.build.job = Some(job);
        let mut stamp = None;
        cx.spawn_in(w, async move |this, cx| {
            while let Ok(msg) = rx.recv().await {
                let messages = std::iter::once(msg)
                    .chain(std::iter::from_fn(|| rx.try_recv().ok()))
                    .collect::<Vec<_>>();
                if this
                    .update_in(cx, |v, w, cx| {
                        if seq != v.build.seq {
                            return false;
                        }
                        for msg in messages {
                            match msg {
                                compiler::Message::Sources(source) => stamp = Some(source),
                                compiler::Message::Line(line) => v.build.logs.push(line),
                                compiler::Message::Done(result) => {
                                    v.build.job = None;
                                    v.build.fetching = false;
                                    let mut pdf = None;
                                    let load = result.and_then(|output| {
                                        v.build.root = output.tex;
                                        v.build.elapsed = Some(output.elapsed);
                                        v.preview.load(
                                            output.data,
                                            output.pdf.clone(),
                                            output.map,
                                            w,
                                            cx,
                                        )?;
                                        v.preview.draft = draft;
                                        if !draft {
                                            pdf = Some(output.pdf);
                                        }
                                        Ok(())
                                    });
                                    if let Err(e) = load {
                                        v.build.recovery = compiler::Recovery::from_failure(
                                            v.compiler_options.engine,
                                            &v.build.logs,
                                            stamp,
                                        );
                                        let message = if v.build.recovery
                                            == compiler::Recovery::UnicodeEngine
                                        {
                                            tr!("compiler.unicode").to_string()
                                        } else {
                                            format!("{e:#}")
                                        };
                                        v.build.logs.push(format!("Error: {e:#}"));
                                        if manual {
                                            v.error(&message, cx);
                                        }
                                        v.build.error = Some(message);
                                    } else if !draft {
                                        v.load_files(cx);
                                    }
                                    if let Some((_, settings)) = settings::current(cx) {
                                        let _ = settings.update(cx, |_, cx| cx.notify());
                                    }
                                    // A draft cannot satisfy a build request, refresh the
                                    // published PDF or become the agent's validation report.
                                    if draft {
                                        continue;
                                    }
                                    let report = compiler::Report {
                                        id: seq,
                                        tex: v.build.root.clone(),
                                        elapsed: v
                                            .build
                                            .elapsed
                                            .unwrap_or_else(|| started.elapsed()),
                                        issues: compiler::diagnostics(
                                            &v.build.logs,
                                            &v.build.root,
                                            &v.files,
                                        ),
                                        pdf,
                                        stamp,
                                    };
                                    if let Some(tx) = v.build.agent_reply.take() {
                                        let _ = tx.send(Ok(report.clone()));
                                    }
                                    v.build.report = Some(report);
                                }
                            }
                        }
                        cx.notify();
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
        Ok(())
    }
    pub(super) fn interrupt_build(&mut self, cx: &mut Context<Self>) {
        self.build.job = None;
        self.build.fetching = false;
        self.build.seq += 1;
        self.build.report = None;
        if let Some(tx) = self.build.agent_reply.take() {
            let _ = tx.send(Err(anyhow::anyhow!("{}", tr!("document.cancelled"))));
        }
        self.build.recovery = Default::default();
        self.build.logs.push("Compilation cancelled".into());
        cx.notify()
    }
    pub(super) fn jump(&mut self, rel: &str, line: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.open_tab(rel.to_string(), w, cx);
        if self.active_tab().is_some_and(|t| t.rel == rel)
            && let Some(e) = self.active_editor()
        {
            e.update(cx, |s, cx| {
                let position =
                    gpui_component::input::Position::new(line.saturating_sub(1) as u32, 0);
                s.unfold_at(position, cx);
                s.set_cursor_position(position, w, cx)
            });
        }
    }
}

pub(super) fn image_from_file(path: &Path, mut bytes: Vec<u8>) -> Result<Arc<Image>> {
    let format = match path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
        .as_str()
    {
        "svg" => ImageFormat::Svg,
        "bmp" => ImageFormat::Bmp,
        "tif" | "tiff" => {
            bytes = crate::reader::png(&bytes)?;
            ImageFormat::Png
        }
        "webp" => ImageFormat::Webp,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        _ => ImageFormat::Png,
    };
    Ok(Arc::new(Image::from_bytes(format, bytes)))
}
