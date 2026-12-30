mod actions;
mod assistant;
mod collaboration;
mod completion;
mod compose;
mod dialog;
mod documents;
mod editing;
mod editor;
#[cfg(feature = "visual-tests")]
mod exercise;
mod folding;
mod guide;
mod merge;
mod outline;
mod pictures;
mod preview;
mod project_search;
mod selection;
pub(crate) mod settings;
mod sidebar;
mod snippets;
mod submission;
mod timeline;
mod tools;
mod versions;

mod insert;
mod integrations;

use crate::{
    compiler, history, latex, local_history, pdf,
    project::{self, Entry, Kind, basename},
    storage::{Settings, Store},
    synctex::SyncMap,
    ui::*,
};
use anyhow::{Context as _, Result, ensure};
use compose::{Chat, ChatMode};
use documents::Tab;
use editor::{Find, symbols};
use gpui::{prelude::*, *};
use gpui_component::input::{
    Editor, EditorState, GutterStyle, Input, InputEvent, InputState, Textarea, TextareaState,
};
use preview::Preview;
use std::{
    collections::HashSet,
    fs,
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tools::Tools;

fn file_description(path: &str, dirty: bool) -> String {
    if dirty {
        format!("{path} · {}", tr!("history.unsaved"))
    } else {
        path.to_owned()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Files,
    Chats,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Panel {
    Pdf,
    Info,
    CitationHealth,
    Version,
    Log,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Resize {
    Side,
    Editor,
    Outline,
    Timeline,
}
#[derive(Clone, Debug, PartialEq)]
enum Popup {
    Add(String),
    NewChat,
    ImageZoom,
    OpenEditor,
    OutlineFilter,
    TimelineFilter,
    TimelineActions,
    TimelineEntry(timeline::Version),
    ProblemActions,
    File(String),
    Compile,
    Zoom(bool),
    Model,
    Effort,
    Permission,
    Attachments,
    LinkedFolders,
    McpAccess,
    Spelling(gpui_component::input::Misspelling),
    Editor,
    Chat(usize),
    Snapshot(usize),
    Version(String),
}
#[derive(Clone, Debug, PartialEq)]
enum Dialog {
    McpSetup,
    Insert,
    New(String, bool),
    Rename(String),
    Delete(String),
    Commands,
    ProjectSearch,
    Search,
    Debug,
    Submission,
    ErrorReference,
    GitTag(String),
    HistoryCreate(String),
    HistoryRename(timeline::Version),
    HistoryDelete(timeline::Version),
    HistoryClear,
    HistoryRestore(String),
    HistorySearch,
    Restore(String),
    Citations,
    Doi,
    RenameChat(usize),
    RenameSymbol,
    DeleteChat(usize),
    Conflict(String),
    Symbols,
    FullAccess,
}
#[derive(Default)]
struct BuildState {
    // The workspace's selected mode. The last successful preview can be
    // different while a new build is running, cancelled or unsuccessful.
    draft: bool,
    job: Option<compiler::Job>,
    report: Option<compiler::Report>,
    agent_reply: Option<crate::agent::LatexReply>,
    seq: u64,
    logs: Vec<String>,
    recovery: compiler::Recovery,
    fetching: bool,
    error: Option<String>,
    root: String,
    elapsed: Option<Duration>,
    scheduled: Option<Task<()>>,
}
struct Notice {
    message: String,
    error: bool,
    id: u64,
}
pub struct Workspace {
    root: PathBuf,
    store: Store,
    settings: Settings,
    focus: FocusHandle,
    image_focus: FocusHandle,
    insert: Option<insert::Insert>,
    note_preview: Option<EntityId>,
    _shortcuts: Subscription,
    files: Vec<Entry>,
    macros: completion::Catalog,
    _watcher: Option<notify::RecommendedWatcher>,
    tabs: Vec<Tab>,
    tab_scroll: ScrollHandle,
    active: Option<usize>,
    build: BuildState,
    preview: Preview,
    pdf_window: Option<preview::PdfWindow>,
    pdf_opening: bool,
    panel: Panel,
    rename: dialog::rename::Rename,
    tools: Tools,
    side: Side,
    hub: Option<integrations::Hub>,
    open_dirs: HashSet<String>,
    document_outline: outline::Outline,
    outline: bool,
    outline_height: f32,
    timeline: timeline::Timeline,
    versions: Option<versions::State>,
    version_request: u64,
    undo_restore: Option<(u64, local_history::snapshots::Plan)>,
    collaboration: collaboration::State,
    resize: Option<Resize>,
    commands: actions::Commands,
    submission: submission::State,
    project_search: project_search::Search,
    menu: Option<(Popup, Point<Pixels>)>,
    dialog: Option<Dialog>,
    entry: Entity<InputState>,
    search: Entity<InputState>,
    guide: guide::Guide,
    file_search: dialog::files::FileSearch,
    stops: Option<snippets::Stops>,
    find: Find,
    selection_input: Entity<InputState>,
    preview_prompt: Entity<InputState>,
    chat: Chat,
    symbols: symbols::Symbols,
    settings_error: Option<String>,
    notice: Option<Notice>,
    compiler_options: compiler::Options,
    reference_options: crate::zotero::Options,
    links: crate::zotero::Links,
    linking: dialog::linked::Linking,
    citations: dialog::citations::Picker,
    next_notice: u64,
    sidebar_width: f32,
    editing: editing::Editing,
    editor_width: f32,
    quitting: bool,
    spell: documents::spelling::State,
    save_seq: u64,
}
fn input(placeholder: &'static str, w: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| localized_input(placeholder, w, cx))
}
fn value(field: &Entity<InputState>, cx: &App) -> String {
    field.read(cx).value().to_string()
}
fn set_input(field: &Entity<InputState>, s: impl Into<SharedString>, w: &mut Window, cx: &mut App) {
    field.update(cx, |f, cx| f.set_value(s.into(), w, cx));
}
fn focus_input(field: &Entity<InputState>, w: &mut Window, cx: &mut App) {
    field.update(cx, |f, cx| f.focus(w, cx));
}

impl Workspace {
    pub(super) fn directory(&self) -> &Path {
        &self.root
    }
    pub(super) fn open_request(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        if path.is_file()
            && let Ok(rel) = path.strip_prefix(&self.root)
        {
            self.load_files(cx);
            self.open_tab(rel.to_string_lossy().into_owned(), w, cx);
        }
    }
    pub fn new(
        path: PathBuf,
        prompt: Option<String>,
        store: Store,
        mut settings: Settings,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(prism_native_gpui)]
        w.set_content_zoom(settings.app_zoom, cx);
        let path = path.canonicalize().unwrap_or(path);
        let (root, requested) = if path.is_file() {
            (
                path.parent().unwrap().to_path_buf(),
                path.file_name().map(|s| s.to_string_lossy().into_owned()),
            )
        } else {
            (path, None)
        };
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        w.set_window_title(&format!(
            "{} - Prism",
            root.file_name().unwrap_or_default().to_string_lossy()
        ));
        let _ = store.remember(root.clone());
        let entry = input("input.name", w, cx);
        let search = input("input.files", w, cx);
        cx.subscribe_in(&entry, w, |s, _, ev: &InputEvent, w, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                if s.versions.is_some() {
                    s.submit_version_label(w, cx);
                } else {
                    s.submit_dialog(w, cx)
                }
            }
            cx.notify()
        })
        .detach();
        cx.subscribe_in(&search, w, |s, _, ev: &InputEvent, w, cx| {
            if matches!(ev, InputEvent::Change) {
                match s.dialog {
                    Some(Dialog::HistorySearch) => s.filter_history_search(cx),
                    Some(Dialog::Search) => s.filter_files(cx),
                    _ => {}
                }
            }
            if matches!(ev, InputEvent::PressEnter { .. }) {
                s.submit_dialog(w, cx)
            }
            cx.notify()
        })
        .detach();
        let selection_input = Self::new_selection_input(w, cx);
        crate::zotero::expire_session(&mut settings);
        let settings_error = crate::auth::upgrade_account(&store, &mut settings)
            .err()
            .map(|e| tr!("settings.plan_error", error = format!("{e:#}")));
        // GPUI dispatches bound actions before ordinary key listeners. Intercept only
        // this window's shortcuts, while leaving normal editing and IME input intact.
        let handle = w.window_handle();
        let view = cx.weak_entity();
        let shortcuts = cx.intercept_keystrokes(move |e, w, cx| {
            if w.window_handle() == handle && !w.has_active_prompt() && !crate::menus::is_focused(e)
            {
                let _ = view.update(cx, |s, cx| {
                    if s.versions.is_some() {
                        if s.version_key(e, w, cx) {
                            w.prevent_default();
                            cx.stop_propagation();
                            cx.notify();
                        }
                    } else if s.hub.is_some() {
                        if e.keystroke.key == "escape" {
                            s.close_hub(w, cx);
                            w.prevent_default();
                            cx.stop_propagation();
                        }
                    } else if s.inline_key(e, w, cx) || s.editor_binding(e, w, cx) {
                        w.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                    } else if e.input_preference != InputPreference::CharacterInput {
                        s.key(e, w, cx);
                    }
                });
            }
        });
        cx.observe_global_in::<settings::SettingsUpdate>(w, Self::sync_settings)
            .detach();
        let mut this = Self {
            _shortcuts: shortcuts,
            image_focus: cx.focus_handle(),
            insert: None,
            note_preview: None,
            compiler_options: compiler::Options::load(&store, &root),
            reference_options: crate::zotero::Options::load(&store, &root),
            linking: Default::default(),
            links: crate::zotero::Links::load(&store, &root),
            chat: Chat::new(&root, &store, prompt, w, cx),
            preview: Preview::new(w, cx),
            pdf_window: None,
            pdf_opening: false,
            root,
            store,
            settings,
            focus,
            files: vec![],
            macros: Default::default(),
            _watcher: None,
            tabs: vec![],
            tab_scroll: ScrollHandle::new(),
            active: None,
            build: BuildState::default(),
            panel: Panel::Pdf,
            rename: dialog::rename::Rename::new(w, cx),
            tools: Tools::default(),
            side: Side::Files,
            hub: None,
            open_dirs: HashSet::new(),
            document_outline: Default::default(),
            outline: true,
            outline_height: 0.,
            timeline: Default::default(),
            versions: None,
            version_request: 0,
            undo_restore: None,
            collaboration: collaboration::State::new(w, cx),
            resize: None,
            commands: actions::Commands::new(w, cx),
            submission: Default::default(),
            project_search: project_search::Search::new(w, cx),
            menu: None,
            dialog: None,
            entry,
            search,
            guide: guide::Guide::new(w, cx),
            file_search: Default::default(),
            stops: None,
            find: Find::new(w, cx),
            selection_input,
            preview_prompt: Self::new_selection_input(w, cx),
            symbols: symbols::Symbols::new(w, cx),
            settings_error,
            notice: None,
            citations: dialog::citations::Picker::new(w, cx),
            next_notice: 0,
            sidebar_width: 280.,
            editing: Default::default(),
            editor_width: split_width(pane_space(1400., 280.), 0.595),
            quitting: false,
            spell: Default::default(),
            save_seq: 0,
        };
        #[cfg(feature = "visual-tests")]
        if matches!(
            scene().as_str(),
            "dark"
                | "dark-tools"
                | "dark-citation-health"
                | "dark-drawer"
                | "dark-chat"
                | "history"
                | "log"
                | "search"
        ) {
            this.settings.theme = "Dark".into();
            Palette::for_theme("Dark", w).apply(w, cx);
        }
        this._watcher = this.watch_project(w, cx).ok();
        this.load_files(cx);
        this.capture_project("You", cx);
        let first = requested
            .or_else(|| {
                this.compiler_options.main.clone().filter(|path| {
                    this.files
                        .iter()
                        .any(|f| f.kind == Kind::Tex && f.rel == *path)
                })
            })
            .or_else(|| project::initial(&this.files));
        if let Some(file) = first {
            this.open_tab(file, w, cx);
        }
        this.start_preview(w, cx);
        this.refresh_plan(w, cx);
        if this.settings.provider == crate::storage::Provider::ChatGPT
            && this.settings.chatgpt_account.is_some()
            && !this.settings.chatgpt_seen
        {
            this.open_provider_settings(w, cx);
        }
        let entity = cx.weak_entity();
        w.on_window_should_close(cx, move |w, cx| {
            entity.update(cx, |v, cx| v.close(w, cx)).unwrap_or(true)
        });
        cx.on_app_quit(|v, cx| {
            v.quitting = true;
            v.persist_on_quit(cx);
            async {}
        })
        .detach();
        cx.observe_window_activation(w, |v, w, cx| {
            if w.is_window_active() && !v.versions.as_ref().is_some_and(|s| s.restoring) {
                v.refresh_project(w, cx);
                v.refresh_git_view(w, cx);
                v.refresh_timeline(cx);
            }
        })
        .detach();
        cx.observe_window_appearance(w, |v, w, cx| {
            Palette::for_theme(&v.settings.theme, w).apply(w, cx);
            v.restyle(w, cx)
        })
        .detach();
        #[cfg(feature = "visual-tests")]
        match scene().as_str() {
            "exercise" if this.root.ends_with("projects/sample") => this.start_exercise(w, cx),
            "chat" | "dark-chat" => {
                this.chat.mode = ChatMode::Maximum;
                this.focus_chat(w, cx);
            }
            "drawer" | "dark-drawer" => {
                this.chat.mode = ChatMode::Regular;
                this.focus_chat(w, cx);
            }
            "sessions" => this.side = Side::Chats,
            "tools" | "dark-tools" => this.show_panel(Panel::Info, cx),
            "error-reference" | "dark-error-reference" => this.open_guide(None, w, cx),
            "citation-health" | "dark-citation-health" => {
                this.show_panel(Panel::CitationHealth, cx)
            }
            "version" => this.open_collaboration(false, w, cx),
            "history" => this.open_history(w, cx),
            "warnings" | "log" => this.show_panel(Panel::Log, cx),
            "search" | "search-light" => this.modal(Dialog::Search, w, cx),
            _ if settings::settings_scene().is_some() => {
                this.open_settings(settings::settings_scene(), w, cx)
            }
            _ => {}
        }
        if let Some(text) = this.chat.initial.take() {
            cx.spawn_in(w, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(125))
                    .await;
                let _ = this.update_in(cx, |s, w, cx| s.prompt(&text, w, cx));
            })
            .detach();
        }
        this
    }
    fn font_scale(&self) -> f32 {
        if cfg!(prism_native_gpui) {
            1.0
        } else {
            self.settings.app_zoom
        }
    }
    fn p(&self, w: &Window) -> Palette {
        Palette::for_theme(&self.settings.theme, w)
    }
    fn right_width(&self, w: &Window) -> f32 {
        pane_space(f32::from(w.viewport_size().width), self.sidebar_width) - self.editor_width
    }
    fn msg(&mut self, msg: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        self.show_notice(msg, error, if error { 8 } else { 3 }, cx);
    }
    fn show_notice(
        &mut self,
        msg: impl Into<String>,
        error: bool,
        seconds: u64,
        cx: &mut Context<Self>,
    ) {
        self.undo_restore = None;
        self.next_notice += 1;
        let id = self.next_notice;
        self.notice = Some(Notice {
            message: msg.into(),
            error,
            id,
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(seconds))
                .await;
            let _ = this.update(cx, |v, cx| {
                if v.notice.as_ref().is_some_and(|m| m.id == id) {
                    v.notice = None;
                    v.undo_restore = None;
                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn error(&mut self, e: impl std::fmt::Display, cx: &mut Context<Self>) {
        self.msg(format!("{e:#}"), true, cx);
    }
    pub(crate) fn prepare_update(&mut self, cx: &mut Context<Self>) -> Result<PathBuf> {
        ensure!(
            !self.chat.busy()
                && self.chat.pending_pins == 0
                && self.chat.pins.is_empty()
                && self.chat.draft(cx).trim().is_empty()
                && self.build.job.is_none()
                && self.build.scheduled.is_none()
                && self.collaboration.can_restart(cx)
                && !self.hub.as_ref().is_some_and(|h| h.busy.is_some())
                && !self.versions.as_ref().is_some_and(|v| v.restoring)
                && self.dialog.is_none()
                && self.tabs.iter().all(|tab| tab.merge.is_none()),
            "Project has unfinished work"
        );
        self.save_all(cx)?;
        // Opening a nested source by path would change the project root.
        Ok(self
            .active_tab()
            .map(|tab| self.root.join(&tab.rel))
            .filter(|path| path.parent() == Some(&self.root) && path.is_file())
            .unwrap_or_else(|| self.root.clone()))
    }

    fn close(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.versions.as_ref().is_some_and(|v| v.restoring)
            || self.hub.as_ref().is_some_and(|h| h.busy.is_some())
        {
            return false;
        }
        if self.quitting {
            return true;
        }
        if let Err(e) = self.save_all(cx) {
            self.error(e, cx);
            return false;
        }
        self.quitting = true;
        self.build.job = None;
        if let Err(error) = local_history::worker::flush() {
            self.error(error, cx);
        }
        let pdf = self.pdf_window.as_ref().map(|view| view.handle);
        if let Some(handle) = pdf {
            let _ = handle.update(cx, |_, child, _| child.remove_window());
        }
        let settings = settings::current(cx).map(|(handle, _)| handle);
        if cx
            .windows()
            .iter()
            .filter(|w| Some(**w) != settings && Some(**w) != pdf)
            .count()
            <= 1
        {
            crate::open(self.store.clone(), crate::Start::Picker, cx);
        }
        true
    }
    fn menu(&mut self, menu: Popup, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.citations.close_inline();
        self.menu = if self.menu.as_ref().is_some_and(|(item, _)| *item == menu) {
            None
        } else {
            Some((menu, at))
        };
        cx.notify()
    }
    fn dismiss(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.dialog == Some(Dialog::Submission) {
            self.submission.clear(cx);
        }
        if self.dialog == Some(Dialog::HistorySearch) {
            self.close_history_search();
        }
        if self.dialog == Some(Dialog::Search) {
            self.file_search = Default::default();
        }
        self.linking.dismiss();
        if self.dialog == Some(Dialog::McpSetup) {
            self.cancel_pending_access(cx);
        }
        if matches!(self.dialog, Some(Dialog::Citations | Dialog::Doi)) {
            self.citations.clear();
        }
        if self.dialog == Some(Dialog::RenameSymbol) {
            self.rename.reset();
            if let Some(editor) = self.active_editor() {
                cx.defer_in(w, move |_, w, cx| editor.update(cx, |s, cx| s.focus(w, cx)));
            }
        }
        self.menu = None;
        self.project_search.stop();
        let previous = self.commands.previous.take();
        self.dialog = None;
        previous.as_ref().unwrap_or(&self.focus).focus(w, cx);
        cx.notify()
    }
    fn modal(&mut self, d: Dialog, w: &mut Window, cx: &mut Context<Self>) {
        if self.dialog == Some(Dialog::Submission) && d != Dialog::Submission {
            self.submission.clear(cx);
        }
        self.citations.close_inline();
        self.menu = None;
        self.project_search.stop();
        if matches!(
            d,
            Dialog::Commands
                | Dialog::Search
                | Dialog::ProjectSearch
                | Dialog::ErrorReference
                | Dialog::Submission
        ) && self.dialog.is_none()
        {
            self.commands.previous = w.focused(cx);
        }
        match &d {
            Dialog::Commands => {
                self.commands.reset();
                set_input(&self.commands.field, "", w, cx);
                focus_input(&self.commands.field, w, cx);
            }
            Dialog::ProjectSearch => {
                self.query_project(cx);
                let input = &self.project_search.input;
                input.update(cx, |field, cx| {
                    field.focus(w, cx);
                    field.set_selected_range(0..field.value().len(), cx);
                });
            }
            Dialog::Search => {
                set_input(&self.search, "", w, cx);
                self.filter_files(cx);
                focus_input(&self.search, w, cx);
            }
            Dialog::HistorySearch => self.start_history_search(w, cx),
            Dialog::ErrorReference => self.start_guide(w, cx),
            Dialog::Symbols => {
                if !self.start_symbols(w, cx) {
                    return;
                }
            }
            Dialog::McpSetup
            | Dialog::DeleteChat(_)
            | Dialog::Debug
            | Dialog::Submission
            | Dialog::Restore(_)
            | Dialog::HistoryDelete(_)
            | Dialog::HistoryClear
            | Dialog::HistoryRestore(_)
            | Dialog::Delete(_)
            | Dialog::Conflict(_)
            | Dialog::FullAccess => self.focus.focus(w, cx),
            _ => {
                let text = match &d {
                    Dialog::Rename(path) => basename(path).to_owned(),
                    Dialog::RenameChat(i) => self.chat.title(*i),
                    Dialog::HistoryRename(item) => item.title.clone(),
                    _ => String::new(),
                };
                set_input(&self.entry, text.clone(), w, cx);
                focus_input(&self.entry, w, cx);
                self.entry
                    .update(cx, |f, cx| f.set_selected_range(0..text.len(), cx));
            }
        }
        if self.dialog == Some(Dialog::Search) && d != Dialog::Search {
            self.file_search = Default::default();
        }
        self.dialog = Some(d);
        cx.notify()
    }
}

impl Workspace {
    fn key(&mut self, e: &KeystrokeEvent, w: &mut Window, cx: &mut Context<Self>) {
        // Leave candidate navigation, Enter, and Escape to the input method.
        if self.active_editor().is_some_and(|editor| {
            editor.focus_handle(cx).is_focused(w) && editor.read(cx).is_composing()
        }) {
            return;
        }
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        let cmd = m.platform ^ m.control;
        if matches!(self.menu, Some((Popup::Compile, _)))
            && self.pdf_window.is_none()
            && !m.modified()
            && matches!(key, "enter" | "space")
        {
            self.run_command(crate::menus::Command::Draft, w, cx);
        } else if self.dialog.is_none() && self.count_key(key, w, cx) {
        } else if self.dialog == Some(Dialog::Submission) && !m.modified() {
            self.submission_key(key, w, cx);
        } else if self.snippet_key(e, w, cx) {
        } else if key == "escape" {
            if !self.pdf_window_menu() && self.menu.take().is_some() {
            } else if self.dialog == Some(Dialog::Symbols) {
                self.cancel_symbols(w, cx)
            } else if self.dialog.is_some() {
                self.cancel_dialog(w, cx)
            } else if self.active_tab().is_some_and(|t| t.crop.is_some()) {
                self.toggle_crop(cx)
            } else if self.close_reference(cx) {
            } else if self.preview.capture && self.pdf_window.is_none() {
                self.toggle_capture(w, cx)
            } else if self.find.visible {
                self.hide_search(w, cx)
            } else if !self.dismiss_selection(w, cx)
                && self.tools.compare.take().is_none()
                && !self.chat_key(e, w, cx)
            {
                return;
            }
        } else if self.rename_key(key, cx) {
        } else if self.dialog.is_some() {
            if self.dialog == Some(Dialog::Commands) && matches!(key, "up" | "down") {
                self.move_command(if key == "up" { -1 } else { 1 }, cx)
            } else if self.dialog == Some(Dialog::ProjectSearch) && matches!(key, "up" | "down") {
                self.project_search
                    .move_by(if key == "up" { -1 } else { 1 });
            } else if self.dialog == Some(Dialog::Search) && matches!(key, "up" | "down") {
                self.move_search(if key == "up" { -1 } else { 1 }, cx)
            } else if self.dialog == Some(Dialog::HistorySearch) && matches!(key, "up" | "down") {
                self.move_history_search(if key == "up" { -1 } else { 1 }, cx)
            } else if self.dialog == Some(Dialog::Symbols) && matches!(key, "up" | "down") {
                self.symbols.step(if key == "up" { -1 } else { 1 }, cx)
            } else if self.dialog == Some(Dialog::Debug) && cmd && m.shift && key == "d" {
                self.dismiss(w, cx)
            } else {
                let handled = match self.dialog {
                    Some(Dialog::ErrorReference) => self.guide_key(key, cx),
                    Some(Dialog::Doi) => self.doi_key(key, w, cx),
                    Some(Dialog::Citations) => self.citation_key(key, w, cx),
                    _ => false,
                };
                if !handled {
                    return;
                }
            }
        } else if self.definition_key(key, w, cx) || self.chat_key(e, w, cx) {
        } else if cmd && !m.alt {
            // Only the extra aliases and context-sensitive clipboard operations
            // need interception. The main shortcuts dispatch the menu actions.
            use crate::menus::Command;
            let in_editor = self
                .active_editor()
                .is_some_and(|ed| ed.focus_handle(cx).is_focused(w));
            match key {
                "m" if m.shift => self.run_command(Command::Compile, w, cx),
                "k" if !m.shift => self.run_command(Command::OpenFile, w, cx),
                "x" if !m.shift
                    && ((self.preview.capture && self.focus.is_focused(w))
                        || self.focused_pdf(w).is_some()) =>
                {
                    self.toggle_capture(w, cx)
                }
                "c" if !m.shift
                    && self
                        .focused_pdf(w)
                        .is_some_and(|inline| self.pdf_copy(inline, cx)) => {}
                "v" if !in_editor => {
                    let files = cx
                        .read_from_clipboard()
                        .map(|c| {
                            c.entries()
                                .iter()
                                .filter_map(|e| match e {
                                    ClipboardEntry::ExternalPaths(f) => Some(f.0.to_vec()),
                                    _ => None,
                                })
                                .flatten()
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    if files.is_empty() {
                        return;
                    }
                    self.import_files(files, "", cx);
                }
                "+" | "=" if m.shift || key == "+" => self.run_command(Command::ZoomIn, w, cx),
                "_" | "-" if m.shift || key == "_" => self.run_command(Command::ZoomOut, w, cx),
                _ => return,
            }
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify()
    }
    fn divider(&self, kind: Resize, left: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let horizontal = matches!(kind, Resize::Outline | Resize::Timeline);
        let hover = gpui_component::Theme::global(cx).ring.opacity(0.22);
        div()
            .id(match kind {
                Resize::Side => "split-side",
                Resize::Editor => "split-right",
                Resize::Outline => "split-outline",
                Resize::Timeline => "split-timeline",
            })
            .absolute()
            .occlude()
            .when(horizontal, |d| {
                d.w_full()
                    .h(px(6.))
                    .top(px(-3.))
                    .cursor(CursorStyle::ResizeRow)
            })
            .when(!horizontal, |d| {
                d.top(px(FRAME_GAP))
                    .bottom(px(FRAME_GAP))
                    .w(px(6.))
                    .left(px(left - 3.))
                    .cursor(CursorStyle::ResizeColumn)
            })
            .hover(move |d| d.bg(hover))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    if e.click_count == 2 {
                        match kind {
                            Resize::Side => s.settings.sidebar = 0.,
                            Resize::Editor => s.settings.editor = 0.,
                            Resize::Outline => s.outline_height = 0.,
                            Resize::Timeline => s.timeline.height = 0.,
                        };
                        s.save_settings(cx);
                    } else {
                        s.resize = Some(kind)
                    }
                    cx.stop_propagation();
                    cx.notify()
                }),
            )
    }
    fn drag_divider(&mut self, e: &MouseMoveEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.resize else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.resize = None;
            return;
        }
        let size = w.viewport_size();
        let x = f32::from(e.position.x);
        let width = f32::from(size.width);
        match kind {
            Resize::Side => self.settings.sidebar = (x / width).clamp(0.01, 0.7),
            Resize::Editor => {
                self.settings.editor = ((x - self.sidebar_width)
                    / pane_space(width, self.sidebar_width))
                .clamp(0.05, 0.95)
            }
            Resize::Outline | Resize::Timeline => {
                let available = crate::menus::content_height(w);
                let height = f32::from(size.height) - 65. - f32::from(e.position.y);
                if kind == Resize::Timeline {
                    self.timeline.height = height.clamp(80., self.timeline_max(available));
                } else {
                    let below = self.timeline_height(available);
                    self.outline_height =
                        (height - below).clamp(80., (available - below - 224.).max(80.));
                }
            }
        }
        cx.notify()
    }
    fn end_resize(&mut self, cx: &mut Context<Self>) {
        if self.resize.take().is_some() {
            self.save_settings(cx);
            cx.notify();
        }
    }
}
// Keep an 8 px gutter after the editor and around the outer frame and right panel.
const MIN_PANE: f32 = 246.;
fn pane_space(width: f32, sidebar: f32) -> f32 {
    (width - sidebar - 3. * FRAME_GAP).max(300.)
}

fn split_width(space: f32, ratio: f32) -> f32 {
    // A fixed maximum on both panes can invert the clamp on large displays.
    let min = MIN_PANE.min(space / 2.);
    let max = 986_f32.max(space * 0.75);
    (space * ratio)
        .round()
        .clamp(min.max(space - max), max.min(space - min))
}

impl Render for Workspace {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p(w);
        let width = f32::from(w.viewport_size().width);
        let sidebar_ratio = if self.settings.sidebar > 0. {
            self.settings.sidebar
        } else {
            0.2
        };
        self.sidebar_width = (width * sidebar_ratio).round().clamp(
            200.,
            432f32.min(width - 2. * MIN_PANE - 3. * FRAME_GAP).max(200.),
        );
        let inner = pane_space(width, self.sidebar_width);
        let editor_ratio = if self.settings.editor > 0. {
            self.settings.editor
        } else {
            0.595
        };
        let expanded =
            self.pdf_window.is_some() && self.panel == Panel::Pdf && self.versions.is_none();
        let editor_width = if expanded {
            width - self.sidebar_width - FRAME_GAP
        } else {
            split_width(inner, editor_ratio)
        };
        if self.editor_width != editor_width
            && let Some(i) = self.active
        {
            self.tab_scroll.scroll_to_item(i);
        }
        self.editor_width = editor_width;
        let panes = if self.versions.is_some() {
            self.history_layout(width, p, cx)
        } else {
            let sidebar = self.sidebar(p, w, cx);
            let editor = self.render_editor(p, w, cx);
            let right = (!expanded).then(|| self.render_right(p, w, cx));
            row()
                .relative()
                .w_full()
                .min_h_0()
                .flex_1()
                .bg(p.side)
                .items_stretch()
                .overflow_hidden()
                .child(sidebar)
                .child(
                    row()
                        .relative()
                        .my(px(FRAME_GAP))
                        .mr(px(FRAME_GAP))
                        .flex_1()
                        .items_stretch()
                        .bg(p.code)
                        .rounded(px(WORKSPACE_RADIUS))
                        .overflow_hidden()
                        .child(editor)
                        .when_some(right, |r, right| {
                            r.child(
                                col()
                                    .relative()
                                    .my(px(FRAME_GAP))
                                    .ml(px(FRAME_GAP))
                                    .mr(px(FRAME_GAP))
                                    .flex_1()
                                    .overflow_hidden()
                                    .child(right)
                                    .child(frame_edge(PANEL_RADIUS, p.code, p.border_heavy)),
                            )
                        })
                        .child(frame_edge(WORKSPACE_RADIUS, p.side, p.border_heavy)),
                )
                .child(self.divider(Resize::Side, self.sidebar_width, cx))
                .when(!expanded, |r| {
                    r.child(self.divider(
                        Resize::Editor,
                        self.sidebar_width + self.editor_width,
                        cx,
                    ))
                })
        };
        let mut workspace = col()
            .relative()
            .size_full()
            .bg(p.app)
            .font_family(FONT)
            .font_weight(FontWeight::NORMAL)
            .text_size(px(UI_FONT_SIZE * self.font_scale()))
            .line_height(px(UI_LINE_HEIGHT * self.font_scale()))
            .text_color(p.text)
            .track_focus(&self.focus)
            .key_context("PrismWorkspace")
            .map(|root| self.command_actions(root, actions::Target::Workspace, cx))
            .map(|root| crate::menus::window(root, p, w, cx))
            .on_action(cx.listener(|v, _: &crate::CloseWindow, w, cx| {
                if v.close(w, cx) {
                    w.remove_window()
                }
            }))
            .on_mouse_move(cx.listener(Self::reference_at))
            .on_mouse_move(cx.listener(Self::drag_divider))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|v, _, _, cx| v.end_resize(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|v, _, _, cx| v.end_resize(cx)),
            )
            .on_drop(cx.listener(|s, paths: &ExternalPaths, w, cx| {
                if s.versions.is_some() || s.hub.is_some() {
                    return;
                }
                if f32::from(w.mouse_position().x) < s.sidebar_width {
                    s.import_files(paths.0.to_vec(), "", cx)
                } else {
                    s.attach_chat(paths.0.to_vec(), w, cx)
                }
            }))
            .child(panes)
            .children(crate::updates::notice(p, cx));
        if self.versions.is_none()
            && self.hub.is_none()
            && self.dialog.is_none()
            && self.menu.is_none()
            && let Some(toolbar) = self.selection_toolbar(p, w, cx)
        {
            workspace = workspace.child(toolbar);
        }
        if self.versions.is_none()
            && self.hub.is_none()
            && self.dialog.is_none()
            && self.menu.is_none()
            && let Some(card) = self
                .inline_card(p, w, cx)
                .or_else(|| self.reference_card(p, w, cx))
        {
            workspace = workspace.child(card);
        }
        if let Some(hub) = &self.hub {
            workspace = workspace.child(self.github_modal(hub, p, w, cx));
        }
        if let Some(sheet) = self.version_sheet(p, cx) {
            workspace = workspace.child(sheet);
        }
        if self.dialog.is_some() {
            workspace = workspace.child(self.render_dialog(p, cx))
        }
        if self.menu.is_some() && !self.pdf_window_menu() {
            workspace = workspace.child(self.render_menu(p, w, cx));
        }
        if let Some(m) = &self.notice {
            workspace = workspace.child(
                center()
                    .absolute()
                    .top(px(18. + crate::menus::height()))
                    .w_full()
                    .child(
                        row()
                            .occlude()
                            .max_w(px(660.))
                            .bg(p.card)
                            .px(px(16.))
                            .py(px(10.))
                            .rounded(px(14.))
                            .shadow(panel_shadows().to_vec())
                            .gap(px(10.))
                            .child(
                                icon(
                                    if m.error {
                                        "circle-alert"
                                    } else {
                                        "circle-check"
                                    },
                                    16.,
                                )
                                .text_color(if m.error {
                                    p.danger
                                } else {
                                    p.success
                                }),
                            )
                            .child(label(m.message.clone(), 13., 18.).line_clamp(4))
                            .when(
                                self.undo_restore
                                    .as_ref()
                                    .is_some_and(|(id, _)| *id == m.id),
                                |r| {
                                    r.child(
                                        button("undo-restore")
                                            .child(tr!("menu.undo"))
                                            .text_color(p.accent)
                                            .on_click(cx.listener(|s, _, w, cx| {
                                                s.undo_project_restore(w, cx)
                                            })),
                                    )
                                },
                            )
                            .child(
                                icon_btn("dismiss-notice", "x", p)
                                    .size(px(20.))
                                    .tooltip(tr!("common.close"))
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.notice = None;
                                        s.undo_restore = None;
                                        cx.notify()
                                    })),
                            ),
                    ),
            );
        }
        workspace
    }
}

#[cfg(test)]
mod layout_tests {
    use super::{FRAME_GAP, MIN_PANE, PANEL_RADIUS, WORKSPACE_RADIUS, pane_space, split_width};

    #[test]
    fn split_fits_narrow_and_wide_windows() {
        assert_eq!(PANEL_RADIUS + FRAME_GAP, WORKSPACE_RADIUS);
        for width in [800., 1400., 2560., 3840.] {
            let space = pane_space(width, 200.);
            for ratio in [0.05, 0.595, 0.95] {
                let editor = split_width(space, ratio);
                let right = space - editor;
                assert!(editor >= MIN_PANE && right >= MIN_PANE);
                assert_eq!(editor + right + 200. + 3. * FRAME_GAP, width);
                assert_eq!(editor, split_width(space, editor / space));
            }
        }
    }
}
