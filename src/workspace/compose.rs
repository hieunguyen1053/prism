mod activity;
#[cfg(feature = "visual-tests")]
mod exercise;
mod folders;
mod form;
mod research;
mod transcribe;

use super::*;
use crate::{
    conversation::{self, Attachment, Conversation, Role, Slash, Summary},
    storage::Provider,
};
use dialog::menu_item;
use gpui_component::text::TextView;
use gpui_component::{
    Disableable as _,
    bubble::{Bubble, BubbleContent, BubbleVariant},
    button::ButtonVariants as _,
    message::{Message as UiMessage, MessageAlignment, MessageContent, MessageFooter},
};
use std::{cell::Cell, collections::HashMap, rc::Rc, time::Instant};

fn display_skill(name: &str) -> &str {
    crate::conversation::research::ACTIONS
        .iter()
        .find(|action| action.title() == name)
        .map_or(name, |action| action.display_name())
}

fn attachment_label(label: &str) -> String {
    match label.strip_prefix("Skill · ") {
        Some(name) => tr!("chat.skill", name = display_skill(name)),
        None => label.to_owned(),
    }
}

// The agent returns a stable diagnostic. A translated button label must
// never decide whether to show the action for a plan limit.
pub(super) fn chat_error(provider: &Provider, error: &str) -> (String, bool) {
    let limit = *provider == Provider::ChatGPT && error.contains(crate::agent::PLAN_LIMIT);
    if limit {
        let notice = tr!("chat.usage_limit", action = tr!("chat.usage"));
        (error.replace(crate::agent::PLAN_LIMIT, &notice), true)
    } else {
        (error.to_owned(), false)
    }
}

const MAX_CHAT_WIDTH: f32 = 960.;
const CHAT_THREAD_MAX_WIDTH: f32 = 800.;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChatMode {
    #[default]
    Minimal,
    Regular,
    Maximum,
}

impl ChatMode {
    fn conversation_height(self, available: Pixels, input: Pixels) -> Pixels {
        let room = (available - input).max(px(0.));
        match self {
            Self::Minimal => px(0.),
            Self::Regular => (available * 0.45 - input).max(px(96.)).min(room),
            Self::Maximum => room,
        }
    }
}

#[derive(Default)]
struct Transition {
    mode: ChatMode,
    started: Option<Instant>,
    from: Pixels,
    height: Pixels,
    reading_offset: Option<Pixels>,
}

impl Transition {
    // A taller viewport can clamp an older message's offset to the end. Keep
    // the original position until the reader scrolls or sends a new message.
    fn preserve_scroll(&mut self, scroll: &ScrollHandle) {
        let at = scroll.offset();
        let end = -scroll.max_offset().y;
        if let Some(saved) = self.reading_offset
            && (saved.max(end) - at.y).abs() <= px(1.)
        {
            scroll.set_offset(point(at.x, saved));
        } else if at.y - end <= px(1.) {
            self.reading_offset = None;
            scroll.scroll_to_bottom();
        } else {
            self.reading_offset = Some(at.y);
        }
    }

    fn update(&mut self, mode: ChatMode, target: Pixels, w: &Window, cx: &App) -> Pixels {
        if mode != self.mode {
            self.mode = mode;
            self.from = self.height;
            self.started = if cx.reduce_motion() || platform_reduce_motion() {
                None
            } else {
                Some(Instant::now())
            };
        }
        if let Some(start) = self.started {
            let t = start.elapsed().as_secs_f32() / 0.2;
            if t < 1. && !cx.reduce_motion() {
                self.height = target + (self.from - target) * (1. - t).powi(3);
                w.request_animation_frame();
                return self.height;
            }
            self.started = None;
        }
        self.height = target;
        target
    }
}

#[cfg(target_os = "macos")]
fn platform_reduce_motion() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

#[cfg(not(target_os = "macos"))]
fn platform_reduce_motion() -> bool {
    false
}

// Keep layout measurements from GPUI, including soft wrapping and attachments.
#[derive(Default)]
pub(super) struct ChatLayout {
    pub available: Cell<Bounds<Pixels>>,
    pub input: Cell<Bounds<Pixels>>,
    #[cfg(feature = "visual-tests")]
    pub controls: Cell<[Bounds<Pixels>; 3]>,
    #[cfg(feature = "visual-tests")]
    pub remove_folder: Cell<Point<Pixels>>,
    #[cfg(feature = "visual-tests")]
    pub add_button: Cell<Point<Pixels>>,
    #[cfg(feature = "visual-tests")]
    pub frame: Cell<Bounds<Pixels>>,
    #[cfg(feature = "visual-tests")]
    pub prose_controls: Cell<[Point<Pixels>; 3]>,
    #[cfg(feature = "visual-tests")]
    pub equation: Cell<Point<Pixels>>,
    #[cfg(feature = "visual-tests")]
    pub table: Cell<Point<Pixels>>,
    #[cfg(feature = "visual-tests")]
    pub answer: Cell<Point<Pixels>>,
    #[cfg(feature = "visual-tests")]
    pub decline: Cell<Point<Pixels>>,
    #[cfg(feature = "visual-tests")]
    pub activity: std::cell::RefCell<HashMap<(&'static str, usize), Point<Pixels>>>,
}

pub(super) struct Chat {
    pub mode: ChatMode,
    pub layout: Rc<ChatLayout>,
    transition: Transition,
    pub input: Entity<TextareaState>,
    pub sessions: Vec<Summary>,
    pub current: Conversation,
    pub pins: Vec<Attachment>,
    image: Option<transcribe::PreviewImage>,
    pub pending_pins: usize,
    pub(super) pin_generation: u64,
    resolution_id: u64,
    pub commands: Vec<Slash>,
    pub skills: Vec<conversation::Skill>,
    pub extra_dirs: conversation::SharedFolders,
    matches: folders::Matches,
    pub scroll: ScrollHandle,
    pub open_tool: HashSet<usize>,
    pub open_groups: HashSet<usize>,
    pub pending_tools: Vec<String>,
    // Shell arguments are available for the live chat only.
    pub commands_by_step: HashMap<usize, String>,
    pub applied_edit: Option<Arc<crate::review::EditPreview>>,
    edit_results: std::collections::BTreeMap<usize, activity::EditResult>,
    pub error: String,
    pub running: Option<crate::agent::Running>,
    pub approval: Option<crate::agent::Approval>,
    pub form: Option<form::AnswerForm>,
    pub preview_lines: ListState,
    pub revision: u64,
    pub review: crate::review::Review,
    pub permission_mode: conversation::PermissionMode,
    pub initial: Option<String>,
    focused: bool,
    suggest: bool,
    suggest_index: usize,
    suggest_scroll: ScrollHandle,
}
impl Chat {
    pub fn new(
        root: &Path,
        store: &Store,
        prompt: Option<String>,
        w: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let input = cx.new(|cx| {
            localized_textarea("input.chat", w, cx)
                .soft_wrap(true)
                .auto_grow(1, 7)
        });
        cx.subscribe(&input, |s, input, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                s.chat.suggest = true;
                s.chat.suggest_index = 0;
                s.chat.suggest_scroll.set_offset(Default::default());
                // An exact skill name wins over a match in a command description.
                let draft = input.read(cx).value();
                let query = draft
                    .get(..input.read(cx).cursor())
                    .and_then(|before| before.rsplit(char::is_whitespace).next())
                    .and_then(|t| t.strip_prefix('@'))
                    .map(str::to_lowercase);
                s.search_folders(query, cx);
                if draft.starts_with('/') && draft.len() > 1 && !draft.contains(char::is_whitespace)
                {
                    let choices = s.completions(cx);
                    if let Some(i) = choices.iter().position(|item| item.label == draft.as_ref()) {
                        s.chat.highlight_completion(&choices, i);
                    }
                }
            }
            cx.notify();
        })
        .detach();
        cx.observe_global::<folders::FolderChange>(|s, cx| {
            if cx.global::<folders::FolderChange>().0 == s.root {
                s.sync_folders(cx)
            }
        })
        .detach();
        let commands = conversation::commands(root, dirs::home_dir());
        let skills = conversation::skills(root, dirs::home_dir(), &commands);
        Self {
            mode: ChatMode::Minimal,
            layout: Default::default(),
            transition: Default::default(),
            input,
            current: Default::default(),
            sessions: Conversation::list(root, store).unwrap_or_default(),
            pins: vec![],
            image: None,
            pending_pins: 0,
            pin_generation: 0,
            resolution_id: 0,
            commands,
            skills,
            extra_dirs: conversation::SharedFolders::load(store, root),
            matches: Default::default(),
            scroll: Default::default(),
            open_tool: Default::default(),
            open_groups: Default::default(),
            pending_tools: Vec::new(),
            commands_by_step: Default::default(),
            applied_edit: None,
            edit_results: Default::default(),
            error: String::new(),
            running: None,
            approval: None,
            form: None,
            preview_lines: ListState::new(0, ListAlignment::Top, px(128.)),
            revision: 0,
            review: store.get(&format!("review:{}", root.display())),
            permission_mode: conversation::PermissionMode::AskForApproval,
            initial: prompt,
            focused: false,
            suggest: false,
            suggest_index: 0,
            suggest_scroll: ScrollHandle::new(),
        }
    }
    fn highlight_completion(&mut self, choices: &[Completion], index: usize) {
        self.suggest_index = index;
        // Group headings are scroll children but aren't keyboard choices.
        let headers = 1 + usize::from(choices[index].kind != choices[0].kind);
        self.suggest_scroll
            .scroll_to_item(if index == 0 { 0 } else { index + headers });
    }

    pub fn follow_latest(&mut self) {
        self.transition.reading_offset = None;
        self.scroll.scroll_to_bottom();
    }

    pub fn show_conversation(&mut self) {
        if self.mode == ChatMode::Minimal {
            self.mode = ChatMode::Regular;
        }
    }
    pub(super) fn dock_height(&self) -> Pixels {
        let available = self.layout.available.get().size.height;
        let input = self.layout.input.get().size.height;
        let history = self.mode.conversation_height(available, input);
        (input + history + px(2. * FRAME_GAP))
            .min(available)
            .max(px(0.))
    }

    #[cfg(feature = "visual-tests")]
    pub fn animating(&self) -> bool {
        self.transition.mode != self.mode || self.transition.started.is_some()
    }

    pub fn busy(&self) -> bool {
        self.running.is_some()
    }
    pub fn title(&self, i: usize) -> String {
        self.sessions
            .get(i)
            .map(|c| c.title.clone())
            .unwrap_or_default()
    }
    pub(super) fn take_pins(&mut self) -> Vec<Attachment> {
        self.image = None;
        std::mem::take(&mut self.pins)
    }
    pub(super) fn request_permission(&self) -> conversation::PermissionMode {
        if let Some(task) = self.builtin() {
            return task.permission(self.permission_mode);
        }
        if self.transcribing() {
            return conversation::PermissionMode::ReadOnly;
        }
        self.pins
            .iter()
            .find_map(|pin| pin.passage.as_ref())
            .map_or(self.permission_mode, |p| p.permission(self.permission_mode))
    }
    pub fn draft(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }
    pub fn set(&mut self, s: String, w: &mut Window, cx: &mut App) {
        let len = s.len();
        self.input.update(cx, |f, cx| {
            f.set_value(s, w, cx);
            f.set_selected_range(len..len, cx);
        });
        self.suggest = false;
    }
    pub fn clear(&mut self, w: &mut Window, cx: &mut App) {
        self.current = Conversation::default();
        self.permission_mode = conversation::PermissionMode::AskForApproval;
        self.extra_dirs.clear_temporary();
        self.matches = Default::default();
        self.open_tool.clear();
        self.open_groups.clear();
        self.pending_tools.clear();
        self.commands_by_step.clear();
        self.applied_edit = None;
        self.edit_results.clear();
        self.pins.clear();
        self.image = None;
        self.pending_pins = 0;
        self.pin_generation += 1;
        self.error.clear();
        self.set(String::new(), w, cx);
        self.scroll = ScrollHandle::new();
        self.transition.reading_offset = None;
    }
    pub fn models(&self, settings: &Settings) -> Vec<(String, String)> {
        let mut options: Vec<_> = if settings.provider == Provider::ChatGPT {
            settings.plan_models.clone()
        } else {
            settings
                .models
                .iter()
                .map(|m| (m.clone(), m.clone()))
                .collect()
        };
        let id = settings.current_model();
        if !id.is_empty() && !options.iter().any(|(m, _)| m == id) {
            options.push((id.into(), id.into()));
        }
        options.sort_by_key(|(m, _)| !settings.favorites.contains(m));
        options
    }
}
struct Completion {
    label: String,
    desc: String,
    replace: Range<usize>,
    kind: CompletionKind,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum CompletionKind {
    Command,
    File,
    Linked,
    Skill,
}
impl Workspace {
    pub(super) fn save_chat(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.chat.current.save(&self.root, &self.store) {
            self.error(e, cx);
        }
        self.list_sessions(cx);
    }
    fn list_sessions(&mut self, cx: &mut Context<Self>) {
        match Conversation::list(&self.root, &self.store) {
            Ok(sessions) => self.chat.sessions = sessions,
            Err(e) => self.error(e, cx),
        }
        cx.notify()
    }
    pub(super) fn focus_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &self.chat.form {
            focus_input(form.field(), w, cx);
            cx.notify();
            return;
        }
        self.chat.input.update(cx, |f, cx| f.focus(w, cx));
        cx.notify()
    }
    pub(super) fn expand_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.find.selection = None;
        self.chat.mode = ChatMode::Maximum;
        self.tools.compare = None;
        self.reset_find(cx);
        self.focus_chat(w, cx);
    }
    fn collapse_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.chat.mode == ChatMode::Maximum {
            self.chat.mode = ChatMode::Regular;
            cx.notify();
            return;
        }
        self.chat.mode = ChatMode::Minimal;
        if let Some(editor) = self.active_editor() {
            editor.update(cx, |e, cx| e.focus(w, cx))
        } else {
            self.focus.focus(w, cx)
        }
        cx.notify()
    }
    pub(super) fn new_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.chat.busy() {
            self.msg(tr!("chat.stop_first"), false, cx);
            return;
        }
        self.chat.clear(w, cx);
        self.expand_chat(w, cx);
    }
    fn resume_chat(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.chat.sessions.get(i) else {
            return;
        };
        if session.id == self.chat.current.id {
            self.expand_chat(w, cx);
            return;
        }
        if self.chat.busy() {
            self.msg(tr!("chat.stop_first"), false, cx);
            return;
        }
        match Conversation::load(&session.id, &self.root, &self.store) {
            Ok(transcript) => {
                self.chat.clear(w, cx);
                self.chat.permission_mode = transcript.permission_mode;
                self.chat.current = transcript;
                self.expand_chat(w, cx);
                self.chat.follow_latest();
            }
            Err(e) => self.error(e, cx),
        }
    }
    pub(super) fn rename_chat(&mut self, i: usize, name: &str, cx: &mut Context<Self>) {
        let Some(session) = self.chat.sessions.get(i) else {
            return;
        };
        if let Err(e) = Conversation::rename(&session.id, &self.root, &self.store, name) {
            self.error(e, cx);
            return;
        }
        if session.id == self.chat.current.id {
            self.chat.current.title = name.into();
        }
        self.list_sessions(cx)
    }
    pub(super) fn delete_chat(
        &mut self,
        i: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(!self.chat.busy(), "{}", tr!("chat.stop_first"));
        let session = self
            .chat
            .sessions
            .get(i)
            .context(tr!("chat.missing_session"))?;
        Conversation::delete(&session.id, &self.root, &self.store)?;
        if self.chat.current.id == session.id {
            self.chat.clear(w, cx);
        }
        self.list_sessions(cx);
        Ok(())
    }
    pub(super) fn chat_list(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        if self.chat.sessions.is_empty() {
            return center()
                .flex_1()
                .text_color(p.muted)
                .child(tr!("chat.empty"));
        }
        let mut list = col()
            .id("chats-list")
            .flex_1()
            .overflow_y_scroll()
            .gap(px(2.))
            .px(px(24.));
        for (i, session) in self.chat.sessions.iter().enumerate() {
            let active = self.chat.current.id == session.id;
            list = list.child(
                row()
                    .id(("session", i))
                    .h(px(52.))
                    .px(px(8.))
                    .flex_shrink_0()
                    .gap(px(8.))
                    .cursor_pointer()
                    .rounded(px(8.))
                    .text_color(p.muted)
                    .role(gpui::Role::ListItem)
                    .aria_label(session.title.clone())
                    .aria_selected(active)
                    .when(active, |s| s.bg(p.selected).text_color(p.accent))
                    .when(!active, |s| s.hover(move |s| s.bg(p.hover)))
                    .child(icon("message-circle", 14.))
                    .child(
                        col()
                            .flex_1()
                            .p(px(4.))
                            .child(label(session.title.clone(), 14., 20.).truncate())
                            .child(label(session.ago(), 12., 16.)),
                    )
                    .when(active, |s| s.child(icon("check", 16.).text_color(p.text)))
                    .on_click(cx.listener(move |s, _, w, cx| s.resume_chat(i, w, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                            if !s.chat.busy() {
                                s.menu(Popup::Chat(i), e.position, cx)
                            }
                        }),
                    ),
            );
        }
        col().flex_1().child(list)
    }
    pub(super) fn prepare_chat(
        &mut self,
        pin: Attachment,
        prompt: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.can_prepare(w, cx) {
            let i = self.chat.pins.len();
            self.chat.pins.push(pin);
            self.prepare_pin(i, prompt, w, cx);
        }
    }

    fn can_prepare(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.chat.busy() {
            self.msg(tr!("chat.finish_first"), false, cx);
            return false;
        }
        if self.chat.pins.iter().any(|p| p.instruction.is_some()) {
            self.expand_chat(w, cx);
            self.msg(tr!("chat.remove_first"), false, cx);
            return false;
        }
        true
    }

    fn prepare_pin(&mut self, i: usize, prompt: &str, w: &mut Window, cx: &mut Context<Self>) {
        let draft = self.chat.draft(cx);
        let prefix = if draft.is_empty() {
            prompt.to_owned()
        } else {
            format!("{prompt}\n\n")
        };
        let next = format!("{prefix}{draft}");
        self.chat.pins[i].instruction = Some(prefix);
        self.chat.set(next, w, cx);
        self.chat.error.clear();
        self.expand_chat(w, cx);
    }

    pub(super) fn remove_pin(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if i >= self.chat.pins.len() {
            return;
        }
        let removed = self.chat.pins.remove(i);
        self.chat.removed_image(i);
        if removed.builtin.is_some() {
            self.clear_evidence(w, cx);
        }
        if let Some(prefix) = removed.instruction
            && let Some(rest) = self.chat.draft(cx).strip_prefix(&prefix)
        {
            self.chat.set(rest.into(), w, cx);
        }
        cx.notify();
    }

    pub(super) fn pin_text(&mut self, name: String, content: String, cx: &mut Context<Self>) {
        self.chat.pins.push(Attachment::text(name, content));
        cx.notify()
    }
    fn add_pin(&mut self, mut pin: Attachment, cx: &mut Context<Self>) {
        let used = self
            .chat
            .pins
            .iter()
            .map(Attachment::image_bytes)
            .sum::<usize>();
        if used + pin.image_bytes() > crate::reader::MAX_IMAGES {
            if pin.inline.is_empty() {
                self.error(anyhow::anyhow!("{}", tr!("chat.images")), cx);
                return;
            }
            // A PDF can always be opened by its project path or file reference.
            pin.inline = Default::default();
            pin.text.push_str(" Request a page range.");
        }
        let is_image = pin.image.is_some();
        self.chat.pins.push(pin);
        if is_image {
            self.chat.preview_image(self.chat.pins.len() - 1);
            self.chat.show_conversation();
        }
    }
    pub(super) fn pin_image(&mut self, name: String, bytes: Vec<u8>, cx: &mut Context<Self>) {
        match Attachment::image(name, &bytes) {
            Ok(image) => self.add_pin(image, cx),
            Err(e) => self.error(e, cx),
        }
        self.chat.show_conversation();
        cx.notify()
    }
    pub(super) fn attach_chat(
        &mut self,
        paths: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_chat(w, cx);
        for path in paths {
            let label = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            self.queue_attachment(label, path, None, cx);
        }
    }
    fn queue_attachment(
        &mut self,
        label: String,
        path: PathBuf,
        rel: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let source_label = label.clone();
        if self.chat.builtin().is_some() {
            self.chat.error.clear();
        }
        self.chat.pending_pins += 1;
        let generation = self.chat.pin_generation;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { Attachment::file(label, &path, rel.as_deref()) })
                .await;
            let _ = this.update(cx, |s, cx| {
                if generation != s.chat.pin_generation {
                    return;
                }
                s.chat.pending_pins -= 1;
                match result {
                    Ok(pin) => s.add_pin(pin, cx),
                    Err(e) => {
                        if s.chat.builtin().is_some() {
                            s.add_pin(Attachment::unreadable(source_label), cx);
                        }
                        s.error(e, cx)
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }
    pub(super) fn prompt(&mut self, suggest: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.expand_chat(w, cx);
        if self.chat.pins.iter().any(|pin| pin.instruction.is_some()) {
            self.msg(tr!("chat.prepared"), false, cx);
            return;
        }
        if !suggest.is_empty() {
            self.chat.set(suggest.into(), w, cx);
            self.submit_chat(w, cx);
        }
    }
    #[cfg(feature = "visual-tests")]
    pub(in crate::workspace) fn linked_suggestions(&self, cx: &App) -> usize {
        self.completions(cx)
            .iter()
            .filter(|c| c.kind == CompletionKind::Linked)
            .count()
    }
    fn completions(&self, cx: &App) -> Vec<Completion> {
        if !self.chat.suggest {
            return vec![];
        }
        let draft = self.chat.draft(cx);
        let cursor = self.chat.input.read(cx).cursor();
        let Some(before) = draft.get(..cursor) else {
            return vec![];
        };
        if let Some(filter) = draft.strip_prefix('/')
            && cursor > 0
            && !before.contains(char::is_whitespace)
        {
            // A slash can also be inserted before an existing question.
            let key = filter.split(char::is_whitespace).next().unwrap_or("");
            let q = key.to_lowercase();
            let replace = 0..1 + key.len();
            let commands = self
                .chat
                .commands
                .iter()
                .filter(|cmd| {
                    cmd.name.to_lowercase().contains(&q) || cmd.desc.to_lowercase().contains(&q)
                })
                .map(|cmd| Completion {
                    label: format!("/{}", cmd.name),
                    desc: cmd.desc.clone(),
                    replace: replace.clone(),
                    kind: CompletionKind::Command,
                });
            let skills = self
                .chat
                .skills
                .iter()
                .filter(|skill| {
                    skill.slash.contains(&q)
                        || display_skill(&skill.name).to_lowercase().contains(&q)
                        || skill.description.to_lowercase().contains(&q)
                })
                .map(|skill| Completion {
                    label: format!("/{}", skill.slash),
                    desc: skill.builtin.map_or_else(
                        || skill.description.clone(),
                        |task| task.display_name().to_owned(),
                    ),
                    replace: replace.clone(),
                    kind: CompletionKind::Skill,
                });
            return commands.chain(skills).collect();
        }
        let token = before.rsplit(char::is_whitespace).next().unwrap_or("");
        let Some(query) = token.strip_prefix('@') else {
            return vec![];
        };
        let query = query.to_lowercase();
        let replace = cursor - token.len()..cursor;
        self.files
            .iter()
            .filter(|e| e.kind != Kind::Folder && e.rel.to_lowercase().contains(&query))
            .take(6)
            .map(|e| Completion {
                label: e.rel.clone(),
                desc: String::new(),
                replace: replace.clone(),
                kind: CompletionKind::File,
            })
            .chain(self.folder_completions(&query, replace.clone()))
            .collect()
    }

    pub(super) fn prepare_skill(
        &mut self,
        key: &str,
        draft: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(skill) = self.chat.skills.iter().find(|skill| skill.slash == key) else {
            return false;
        };
        if let Some(task) = skill.builtin {
            if self.can_prepare(w, cx) {
                let original = self.chat.draft(cx);
                self.chat.set(draft.to_owned(), w, cx);
                self.prepare_research(task, w, cx);
                if self.chat.builtin().is_none() {
                    self.chat.set(original, w, cx);
                }
            }
        } else {
            let mut instructions = format!("Skill: {}\n", skill.name);
            if !skill.description.is_empty() {
                instructions.push_str(&format!("{}\n", skill.description));
            }
            instructions.push_str(&skill.instructions);
            self.chat.pins.push(Attachment::text(
                format!("Skill · {}", skill.name),
                instructions,
            ));
            self.chat.set(draft.to_owned(), w, cx);
            self.focus_chat(w, cx);
        }
        true
    }

    fn select_completion(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = self.completions(cx).into_iter().nth(i) {
            let mut draft = self.chat.draft(cx);
            match item.kind {
                CompletionKind::Command => {
                    draft = format!("{} {}", item.label, draft[item.replace.end..].trim_start());
                }
                CompletionKind::Linked => {
                    let mut pin = Attachment::text(
                        format!("${}", item.label),
                        format!("Read this linked file using file_path={:?}.", item.desc),
                    );
                    pin.external_file = Some(item.desc);
                    self.chat.pins.push(pin);
                    draft.replace_range(item.replace, "");
                }
                CompletionKind::File => {
                    let name = format!("${}", item.label);
                    if let Some(t) = self
                        .tabs
                        .iter()
                        .find(|t| t.rel == item.label && t.editor.is_some())
                    {
                        let mut pin = Attachment::text(name, t.syntax.text.clone());
                        pin.project_file = Some(t.rel.clone());
                        self.chat.pins.push(pin);
                    } else {
                        match project::project_path(&self.root, &item.label) {
                            Ok(path) => self.queue_attachment(name, path, Some(item.label), cx),
                            Err(e) => {
                                self.error(e, cx);
                                return;
                            }
                        }
                    }
                    draft.replace_range(item.replace, "");
                }
                CompletionKind::Skill => {
                    self.prepare_skill(
                        &item.label[1..],
                        draft[item.replace.end..].trim_start(),
                        w,
                        cx,
                    );
                    return;
                }
            }
            self.chat.set(draft, w, cx);
            self.focus_chat(w, cx);
        }
    }
    pub(super) fn chat_key(
        &mut self,
        e: &KeystrokeEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        if self.form_key(e, w, cx) {
            return true;
        }
        let focused = self.chat.input.focus_handle(cx).is_focused(w);
        if focused {
            // Let the Recompile shortcut reach the workspace with a draft open.
            if key == "enter" && (m.platform || m.control) {
                return false;
            }
            if key == "v"
                && (m.platform || m.control)
                && let Some(c) = cx.read_from_clipboard()
            {
                let mut handled = false;
                for entry in c.entries() {
                    match entry {
                        ClipboardEntry::ExternalPaths(paths) => {
                            self.attach_chat(paths.0.to_vec(), w, cx);
                            handled = true;
                        }
                        ClipboardEntry::Image(img) => {
                            self.pin_image(tr!("chat.pasted").into(), img.bytes.clone(), cx);
                            handled = true;
                        }
                        _ => {}
                    }
                }
                return handled;
            }
            let choices = self.completions(cx);
            let n = choices.len();
            if n > 0 {
                let i = self.chat.suggest_index.min(n - 1);
                match key {
                    "down" | "up" => {
                        let next = if key == "down" {
                            (i + 1) % n
                        } else {
                            (i + n - 1) % n
                        };
                        self.chat.highlight_completion(&choices, next);
                    }
                    "tab" | "enter" => self.select_completion(i, w, cx),
                    "escape" => self.chat.suggest = false,
                    _ => return false,
                }
                return true;
            }
            // Enter must not send an unfinished mention during a background search.
            if self.chat.suggest
                && self.chat.matches.task.is_some()
                && matches!(key, "enter" | "tab")
                && !m.shift
                && !m.alt
            {
                return true;
            }
            if key == "enter" && !m.shift && !m.alt {
                self.submit_chat(w, cx);
                return true;
            }
            if key == "backspace" && self.chat.draft(cx).is_empty() && !self.chat.pins.is_empty() {
                self.remove_pin(self.chat.pins.len() - 1, w, cx);
                return true;
            }
        }
        if key == "escape" {
            if self.chat.busy() {
                self.stop_agent(cx);
                return true;
            }
            if self.chat.mode != ChatMode::Minimal {
                self.collapse_chat(w, cx);
                return true;
            }
        }
        if (m.platform || m.control) && matches!(key, "y" | "n") && !self.chat.review.is_empty() {
            self.decide_review(None, key == "y", w, cx);
            return true;
        }
        false
    }
}

fn efforts() -> [(&'static str, &'static str); 5] {
    [
        ("low", tr!("chat.low")),
        ("medium", tr!("chat.medium")),
        ("high", tr!("chat.high")),
        ("xhigh", tr!("chat.extra")),
        ("default", tr!("chat.default")),
    ]
}
fn permission_label(mode: conversation::PermissionMode) -> &'static str {
    match mode {
        conversation::PermissionMode::ReadOnly => tr!("chat.readonly"),
        conversation::PermissionMode::AskForApproval => tr!("chat.ask"),
        conversation::PermissionMode::FullAccess => tr!("chat.full"),
    }
}
fn permission_description(mode: conversation::PermissionMode) -> &'static str {
    match mode {
        conversation::PermissionMode::ReadOnly => tr!("chat.readonly_note"),
        conversation::PermissionMode::AskForApproval if !crate::agent::SHELL_SUPPORTED => {
            tr!("chat.ask_edits")
        }
        conversation::PermissionMode::FullAccess if !crate::agent::SHELL_SUPPORTED => {
            tr!("chat.allow_edits")
        }
        conversation::PermissionMode::AskForApproval => tr!("chat.ask_note"),
        conversation::PermissionMode::FullAccess => tr!("chat.full_note"),
    }
}
fn permission_icon(mode: conversation::PermissionMode) -> &'static str {
    match mode {
        conversation::PermissionMode::ReadOnly => "eye",
        conversation::PermissionMode::AskForApproval => "shield-check",
        conversation::PermissionMode::FullAccess => "shield-alert",
    }
}
impl Workspace {
    pub(super) fn choose_permission_mode(
        &mut self,
        mode: conversation::PermissionMode,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.chat.busy() {
            self.msg(tr!("chat.permission_busy"), false, cx);
            return;
        }
        if mode == conversation::PermissionMode::FullAccess
            && self.chat.permission_mode != conversation::PermissionMode::FullAccess
        {
            self.modal(Dialog::FullAccess, w, cx);
            return;
        }
        self.apply_permission_mode(mode, cx);
    }

    pub(super) fn confirm_full_access(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.apply_permission_mode(conversation::PermissionMode::FullAccess, cx);
        self.dismiss(w, cx);
    }

    fn apply_permission_mode(
        &mut self,
        mode: conversation::PermissionMode,
        cx: &mut Context<Self>,
    ) {
        self.chat.permission_mode = mode;
        self.chat.current.permission_mode = mode;
        self.menu = None;
        if !self.chat.current.id.is_empty() {
            self.save_chat(cx);
        }
        cx.notify();
    }

    pub(super) fn chat_menu(
        &self,
        mut menu: Div,
        kind: &Popup,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> (Div, usize, f32) {
        if let Popup::Chat(i) = kind {
            let i = *i;
            menu = menu
                .child(
                    menu_item("rename-chat", "pencil", tr!("common.rename"), p).on_click(
                        cx.listener(move |s, _, w, cx| s.modal(Dialog::RenameChat(i), w, cx)),
                    ),
                )
                .child(
                    menu_item("delete-chat", "trash", tr!("common.remove"), p)
                        .text_color(p.danger)
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.modal(Dialog::DeleteChat(i), w, cx)),
                        ),
                );
            return (menu, 2, 154.);
        }
        match kind {
            Popup::Attachments | Popup::LinkedFolders => {
                self.attachment_menu(menu, matches!(kind, Popup::LinkedFolders), p, cx)
            }
            Popup::Model => {
                let models = self.chat.models(&self.settings);
                menu = menu.child(
                    label(tr!("chat.model"), 12., 20.)
                        .font_weight(FontWeight::MEDIUM)
                        .px(px(10.))
                        .pt(px(4.)),
                );
                let mut list = col()
                    .id("model-choices")
                    .max_h(px(224.))
                    .overflow_y_scroll();
                if models.is_empty() {
                    list = list.child(
                        label(tr!("chat.no_models"), 12., 18.)
                            .text_color(p.muted)
                            .px(px(10.))
                            .py(px(8.)),
                    );
                }
                for (i, (id, name)) in models.iter().enumerate() {
                    let selected = self.settings.current_model() == id;
                    let starred = self.settings.favorites.contains(id);
                    let id = id.clone();
                    let star = id.clone();
                    list = list.child(
                        menu_item(("choose-model", i), "", name.clone(), p)
                            .role(gpui::Role::MenuItemRadio)
                            .toggled(selected)
                            .flex_shrink_0()
                            .child(
                                icon_btn(("favorite", i), "star", p)
                                    .size(px(22.))
                                    .when(starred, |s| s.text_color(p.warning))
                                    .tooltip(if starred {
                                        tr!("chat.remove_favorite")
                                    } else {
                                        tr!("chat.favorite")
                                    })
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        cx.stop_propagation();
                                        if starred {
                                            s.settings.favorites.retain(|m| m != &star);
                                        } else {
                                            s.settings.favorites.push(star.clone());
                                        }
                                        s.save_settings(cx);
                                        cx.notify()
                                    })),
                            )
                            .when(selected, |s| s.child(icon("check", 14.).text_color(p.text)))
                            .when(!selected, |s| s.child(div().size(px(14.))))
                            .when(selected, |s| s.bg(p.selected).text_color(p.accent))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                match s.settings.provider {
                                    Provider::ChatGPT => s.settings.chatgpt_model = id.clone(),
                                    Provider::Compatible => s.settings.model = id.clone(),
                                }
                                s.save_settings(cx);
                                s.menu = None;
                                cx.notify()
                            })),
                    );
                }
                menu = menu
                    .child(
                        label(
                            if self.settings.provider == Provider::ChatGPT {
                                tr!("chat.plans")
                            } else {
                                tr!("chat.models")
                            },
                            11.,
                            18.,
                        )
                        .text_color(p.muted)
                        .px(px(10.))
                        .pt(px(6.)),
                    )
                    .child(list)
                    .child(div().my(px(4.)).h(px(1.)).bg(p.border))
                    .child(
                        menu_item("chat-settings", "settings", tr!("chat.connections"), p)
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.open_provider_settings(w, cx);
                            })),
                    );
                (menu, 4 + models.len().min(7), 260.)
            }
            Popup::Effort => {
                menu = menu.child(
                    label(tr!("chat.effort"), 12., 20.)
                        .font_weight(FontWeight::MEDIUM)
                        .px(px(10.))
                        .pt(px(4.)),
                );
                for (id, name) in efforts() {
                    let active = self.settings.effort == id;
                    menu = menu.child(
                        menu_item(id, "", name, p)
                            .role(gpui::Role::MenuItemRadio)
                            .toggled(active)
                            .when(active, |s| {
                                s.bg(p.selected)
                                    .text_color(p.accent)
                                    .child(icon("check", 14.))
                            })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.settings.effort = id.into();
                                s.save_settings(cx);
                                s.menu = None;
                                cx.notify()
                            })),
                    );
                }
                (menu, 6, 260.)
            }
            Popup::Permission => {
                menu = menu.child(
                    label(tr!("chat.permissions"), 12., 20.)
                        .font_weight(FontWeight::MEDIUM)
                        .px(px(10.))
                        .pt(px(4.)),
                );
                for (index, mode) in [
                    conversation::PermissionMode::ReadOnly,
                    conversation::PermissionMode::AskForApproval,
                    conversation::PermissionMode::FullAccess,
                ]
                .into_iter()
                .enumerate()
                {
                    let selected = self.chat.permission_mode == mode;
                    let title = permission_label(mode);
                    let description = if mode == conversation::PermissionMode::FullAccess
                        && crate::agent::SHELL_SUPPORTED
                        && self.chat.extra_dirs.any()
                    {
                        tr!("folder.shell")
                    } else {
                        permission_description(mode)
                    };
                    let color = if mode == conversation::PermissionMode::FullAccess {
                        p.danger
                    } else if selected {
                        p.accent
                    } else {
                        p.secondary
                    };
                    menu = menu.child(
                        row()
                            .id(("permission-mode", index))
                            .role(gpui::Role::MenuItemRadio)
                            .aria_label(format!("{title} · {description}"))
                            .aria_toggled(gpui::Toggled::from(selected))
                            .tab_index(0)
                            .focus_visible(move |r| r.border_1().border_color(p.focus))
                            .w_full()
                            .min_h(px(56.))
                            .px(px(10.))
                            .py(px(7.))
                            .gap(px(9.))
                            .rounded(px(8.))
                            .cursor_pointer()
                            .when(selected, |s| s.bg(p.selected))
                            .when(!selected, |s| s.hover(|s| s.bg(p.hover)))
                            .child(icon(permission_icon(mode), 16.).text_color(color))
                            .child(
                                col()
                                    .flex_1()
                                    .gap(px(2.))
                                    .child(label(title, 12., 16.).font_weight(FontWeight::MEDIUM))
                                    .child(
                                        label(description, 11., 15.)
                                            .text_color(p.muted)
                                            .whitespace_normal(),
                                    ),
                            )
                            .when(selected, |s| s.child(icon("check", 14.).text_color(p.text)))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.choose_permission_mode(mode, w, cx)
                            })),
                    );
                }
                (menu, 7, 304.)
            }
            _ => (menu, 3, 240.),
        }
    }
    fn input_card(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let busy = self.chat.busy();
        let empty = self.chat.pending_pins > 0 || self.chat.draft(cx).trim().is_empty();
        let mut card = col().relative().w_full().flex_shrink_0();
        let show_attachments = self.chat.pending_pins > 0
            || !self.chat.pins.is_empty()
            || self.chat.extra_dirs.iter().next().is_some();
        if show_attachments {
            let mut chips = row()
                .id("chat-pins")
                .overflow_x_scroll()
                .pt(px(10.))
                .px(px(12.))
                .gap(px(5.))
                .w_full()
                .flex_shrink_0();
            for (i, dir) in self.chat.extra_dirs.iter() {
                let name = dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy();
                let temporary = self.chat.extra_dirs.temporary(i);
                let scope = if temporary {
                    tr!("folder.temporary")
                } else {
                    tr!("folder.title")
                };
                let details = format!("{scope} · {} · {}", tr!("chat.readonly"), dir.display());
                let remove = format!("{} · {name}", tr!("common.remove_item"));
                let folder = row()
                    .gap(px(5.))
                    .rounded(px(CONTROL_RADIUS))
                    .bg(p.selected)
                    .text_color(p.accent)
                    .pl(px(8.))
                    .pr(px(2.))
                    .h(px(26.))
                    .max_w(px(226.))
                    .flex_shrink_0()
                    .child(icon(if temporary { "folder-open" } else { "lock" }, 14.))
                    .child(label(name.into_owned(), 12., 16.).truncate())
                    .child(
                        icon_btn(("remove-folder", i), "x", p)
                            .size(px(24.))
                            .disabled(busy)
                            .accessibility_label(remove.clone())
                            .tooltip(if busy {
                                tr!("chat.stop_first").to_owned()
                            } else {
                                remove
                            })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if !s.chat.busy() {
                                    s.change_folders(Some(i), vec![], false, cx);
                                }
                            })),
                    );
                #[cfg(feature = "visual-tests")]
                let folder = folder.on_children_prepainted({
                    let layout = self.chat.layout.clone();
                    move |bounds, _, _| {
                        if let Some(remove) = bounds.last() {
                            layout.remove_folder.set(remove.center());
                        }
                    }
                });
                chips = chips.child(folder.id(("shared-folder", i)).tooltip(tip(details)));
            }
            for (i, pin) in self.chat.pins.iter().enumerate() {
                chips = chips.child(
                    row()
                        .gap(px(5.))
                        .rounded(px(7.))
                        .bg(p.hover)
                        .px(px(6.))
                        .h(px(26.))
                        .max_w(px(226.))
                        .flex_shrink_0()
                        .when(!pin.label.starts_with("Skill · "), |chip| {
                            let symbol = if pin.image.is_some() {
                                "image"
                            } else {
                                "paperclip"
                            };
                            chip.child(icon(symbol, 12.).text_color(p.muted))
                        })
                        .child(
                            label(attachment_label(&pin.label), 12., 16.)
                                .truncate()
                                .id(("pin-label", i))
                                .when(pin.image.is_some(), |label| {
                                    label
                                        .cursor_pointer()
                                        .tooltip(tip(tr!("chat.preview")))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.chat.preview_image(i);
                                            cx.notify();
                                        }))
                                }),
                        )
                        .child(
                            icon_btn(("unpin", i), "x", p)
                                .tooltip(format!(
                                    "{} · {}",
                                    tr!("common.remove_item"),
                                    attachment_label(&pin.label)
                                ))
                                .size(px(20.))
                                .on_click(cx.listener(move |s, _, w, cx| s.remove_pin(i, w, cx))),
                        ),
                );
            }
            if self.chat.pending_pins > 0 {
                chips = chips.child(label(tr!("chat.attachments"), 12., 26.).text_color(p.muted));
            }
            card = card.child(
                col()
                    .w_full()
                    .flex_shrink_0()
                    .child(chips)
                    .children(self.image_card(p, cx))
                    .children(self.sources_bar(p, cx)),
            );
        }
        let effort = efforts()
            .iter()
            .find(|(id, _)| *id == self.settings.effort)
            .map(|(_, label)| *label)
            .unwrap_or(tr!("chat.high"));
        let used = self.chat.current.tokens;
        let limit = self.chat.current.limit;
        let usage = if limit > 0 {
            tr!("chat.tokens", used = used, limit = limit)
        } else {
            crate::i18n::count("noun.tokens", used as usize)
        };
        let percent = if limit > 0 {
            format!("{}%", (used as f64 * 100. / limit as f64).round() as u64)
        } else if used > 0 {
            format!("{used}")
        } else {
            "0%".to_string()
        };
        let model = self.settings.current_model();
        let plan = self.settings.provider == Provider::ChatGPT;
        let visible_model = if plan {
            self.settings
                .plan_models
                .iter()
                .find(|(id, _)| id == model)
                .map(|(_, name)| name.as_str())
                .unwrap_or(model)
        } else {
            model
        };
        let model_name = if visible_model.is_empty() {
            tr!("chat.choose")
        } else {
            visible_model
        };
        let model_menu_open = self
            .menu
            .as_ref()
            .is_some_and(|(popup, _)| matches!(popup, Popup::Model));
        let effort_menu_open = self
            .menu
            .as_ref()
            .is_some_and(|(popup, _)| matches!(popup, Popup::Effort));
        let permission_menu_open = self
            .menu
            .as_ref()
            .is_some_and(|(popup, _)| matches!(popup, Popup::Permission));
        let mode = self.chat.request_permission();
        let permission_hint = format!(
            "{} · {}",
            permission_label(mode),
            if mode == self.chat.permission_mode {
                tr!("chat.change_permissions")
            } else {
                tr!("chat.limited")
            }
        );
        let model_width = (self.editor_width - if plan { 459. } else { 365. }).clamp(72., 205.);
        let mut footer = row()
            .px(px(12.))
            .w_full()
            .h(px(44.))
            .flex_shrink_0()
            .gap(px(2.))
            .child(
                icon_btn("chat-attachments", "plus", p)
                    .size(px(28.))
                    .accessibility_label(tr!("folder.menu"))
                    .tooltip(tr!("folder.menu"))
                    .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                        s.menu(Popup::Attachments, e.position(), cx)
                    })),
            )
            .child(
                button("model-picker")
                    .h(px(28.))
                    .flex_shrink_1()
                    .min_w_0()
                    .px(px(7.))
                    .gap(px(6.))
                    .text_color(p.secondary)
                    .when(model_menu_open, |s| s.bg(p.active))
                    .tooltip(tr!("chat.select"))
                    .child(
                        label(model_name, 12., 16.)
                            .truncate()
                            .max_w(px(model_width)),
                    )
                    .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                        s.menu(Popup::Model, e.position(), cx)
                    })),
            )
            .child(
                button("effort-picker")
                    .h(px(28.))
                    .px(px(7.))
                    .gap(px(4.))
                    .text_color(p.secondary)
                    .when(effort_menu_open, |s| s.bg(p.active))
                    .tooltip(tr!("chat.effort_label", effort = effort))
                    .child(label(effort, 12., 16.))
                    .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                        s.menu(Popup::Effort, e.position(), cx)
                    })),
            )
            .child(
                button("permission-picker")
                    .h(px(28.))
                    .px(px(if self.editor_width >= 560. { 7. } else { 6. }))
                    .gap(px(5.))
                    .text_color(p.secondary)
                    .when(permission_menu_open, |s| s.bg(p.selected))
                    .when(mode == conversation::PermissionMode::FullAccess, |s| {
                        s.bg(p.danger_bg).text_color(p.danger)
                    })
                    .aria_expanded(permission_menu_open)
                    .accessibility_label(permission_hint.clone())
                    .tooltip(permission_hint)
                    .child(icon(permission_icon(mode), 14.))
                    .when(self.editor_width >= 560., |d| {
                        d.child(label(permission_label(mode), 12., 16.))
                    })
                    .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                        s.menu(Popup::Permission, e.position(), cx)
                    })),
            );
        if plan && self.settings.chatgpt_account.is_some() {
            footer = footer.child(
                button("chat-usage")
                    .h(px(28.))
                    .px(px(6.))
                    .text_size(px(11.))
                    .text_color(p.secondary)
                    .when(self.editor_width < 350., |s| s.child(icon("gauge", 14.)))
                    .when(self.editor_width >= 350., |s| {
                        s.child(if self.editor_width > 500. {
                            tr!("chat.plan")
                        } else {
                            "ChatGPT"
                        })
                    })
                    .tooltip(tr!("chat.usage"))
                    .when(self.editor_width > 574., |d| {
                        d.child(label(tr!("chat.usage"), 11., 15.).text_color(p.accent))
                    })
                    .on_click(|_, _, cx| cx.open_url(crate::auth::USAGE)),
            );
        }
        footer = footer
            .child(spacer())
            .child(
                row()
                    .id("context-window")
                    .h(px(28.))
                    .px(px(if self.editor_width < 350. { 4. } else { 10. }))
                    .gap(px(6.))
                    .text_color(p.muted)
                    .when(self.editor_width >= 300., |s| {
                        s.child(label(percent, 13., 20.))
                    })
                    .child(
                        div()
                            .size(px(14.))
                            .rounded_full()
                            .border_1()
                            .border_color(p.muted.opacity(0.30)),
                    )
                    .tooltip(tip(usage)),
            )
            .child(
                button(if busy { "stop" } else { "send" })
                    .primary()
                    .ml(px(4.))
                    .size(px(28.))
                    .p_0()
                    .flex_shrink_0()
                    .bg(if empty && !busy {
                        p.btn.opacity(0.45)
                    } else {
                        p.btn
                    })
                    .text_color(if empty && !busy {
                        p.btn_text.opacity(0.65)
                    } else {
                        p.btn_text
                    })
                    .tooltip(if busy {
                        tr!("chat.stop")
                    } else {
                        tr!("chat.send")
                    })
                    .disabled(empty && !busy)
                    .when(busy, |s| {
                        s.child(
                            div()
                                .size(px(10.))
                                .flex_shrink_0()
                                .rounded(px(2.))
                                .bg(p.btn_text),
                        )
                    })
                    .when(!busy, |s| s.child(icon("arrow-up", 16.)))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if busy {
                            s.stop_agent(cx)
                        } else if !empty {
                            s.submit_chat(w, cx)
                        }
                    })),
            );
        #[cfg(feature = "visual-tests")]
        let footer = footer.on_children_prepainted({
            let layout = self.chat.layout.clone();
            move |bounds, _, _| {
                let mut controls = layout.controls.get();
                layout.add_button.set(bounds[0].center());
                controls[1] = bounds[1];
                controls[2] = *bounds.last().unwrap();
                layout.controls.set(controls);
            }
        });
        let waiting = self.chat.form.is_some() || self.chat.approval.is_some();
        let resume = waiting && self.chat.mode == ChatMode::Minimal;
        card = card
            .when(resume, |card| {
                let (glyph, caption) = if self.chat.form.is_some() {
                    ("message-circle", tr!("chat.answer"))
                } else {
                    ("shield-check", tr!("chat.review_request"))
                };
                card.child(
                    row().w_full().p(px(6.)).child(
                        button("resume-request")
                            .w_full()
                            .h(px(32.))
                            .bg(p.hover)
                            .child(icon(glyph, 15.))
                            .child(label(caption, 13., 18.))
                            .child(icon("chevron-up", 13.))
                            .on_click(cx.listener(|s, _, w, cx| s.expand_chat(w, cx))),
                    ),
                )
            })
            .when(!resume && self.chat.form.is_none(), |card| {
                card.child(
                    col()
                        .relative()
                        .w_full()
                        .min_h(px(44.))
                        .px(px(12.))
                        .pt(px(8.))
                        .pb(px(4.))
                        .flex_shrink_0()
                        .child(
                            Textarea::new(&self.chat.input)
                                .w_full()
                                .appearance(false)
                                .bordered(false)
                                .text_size(px(UI_FONT_SIZE))
                                .line_height(px(UI_LINE_HEIGHT)),
                        ),
                )
            })
            .child(footer);
        #[cfg(feature = "visual-tests")]
        let card = card.on_children_prepainted({
            let layout = self.chat.layout.clone();
            let text_index = usize::from(show_attachments);
            move |bounds, _, _| {
                let mut controls = layout.controls.get();
                controls[0] = bounds[text_index];
                layout.controls.set(controls);
            }
        });
        card
    }
    pub(super) fn dock(&mut self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let layout = self.chat.layout.clone();
        let focused = self.chat.input.focus_handle(cx).is_focused(w);
        if focused && !self.chat.focused && !self.chat.current.messages.is_empty() {
            self.chat.show_conversation();
        }
        self.chat.focused = focused;
        let mode = self.chat.mode;
        let available = layout.available.get().size.height;
        let input = layout.input.get().size.height;
        let target = mode.conversation_height(available, input);
        let old_height = self.chat.transition.height;
        let height = self.chat.transition.update(mode, target, w, cx);
        if old_height != height {
            self.chat.transition.preserve_scroll(&self.chat.scroll);
        }

        let regular = ChatMode::Regular.conversation_height(available, input);
        let maximum = ChatMode::Maximum.conversation_height(available, input);
        let cover = if maximum > regular {
            (f32::from(height - regular) / f32::from(maximum - regular)).clamp(0., 1.)
        } else if mode == ChatMode::Maximum {
            1.
        } else {
            0.
        };
        // The two fills meet flush. Below one corner radius use the
        // composer's rounded shape for the whole surface during collapse.
        let split = height >= px(CHAT_COMPOSER_RADIUS);
        let mut frame = col()
            .relative()
            .w_full()
            .when(mode != ChatMode::Maximum, |s| s.max_w(px(MAX_CHAT_WIDTH)))
            .flex_shrink_0()
            .max_h_full()
            .occlude()
            .rounded(px(CHAT_COMPOSER_RADIUS))
            .shadow(composer_shadows(p))
            .when(!split, |s| s.bg(p.composer));
        if height > px(0.) {
            let mut conversation = col()
                .w_full()
                .h(height)
                .when(split, |s| {
                    s.bg(p.conversation).rounded_t(px(CHAT_COMPOSER_RADIUS))
                })
                .overflow_hidden()
                .child(self.chat_header(mode == ChatMode::Maximum, p, cx))
                .child(self.messages(p, cx));
            let request = if let Some(form) = &self.chat.form {
                Some(self.input_request_card(form, height, p, cx))
            } else {
                self.chat
                    .approval
                    .as_ref()
                    .map(|a| self.approval_card(&a.action, height, p, cx))
            };
            if let Some(request) = request {
                conversation = conversation.child(
                    col()
                        .id("chat-question")
                        .w_full()
                        .max_w(px(CHAT_THREAD_MAX_WIDTH))
                        .mx_auto()
                        .max_h((height - px(41.)).max(px(0.)))
                        .overflow_y_scroll()
                        .flex_shrink_0()
                        .child(request),
                );
            }
            frame = frame.child(conversation);
        }
        let mut input_card = self.input_card(p, cx).when(split, |s| {
            s.bg(p.composer).rounded_b(px(CHAT_COMPOSER_RADIUS))
        });
        let options = self.completions(cx);
        if !options.is_empty() {
            let mut list = col()
                .id("chat-completions")
                .w_full()
                .max_h(px(280.))
                .overflow_y_scroll()
                .track_scroll(&self.chat.suggest_scroll)
                .occlude()
                .p(px(4.))
                .bg(p.side)
                .absolute()
                .bottom(relative(1.))
                .mb(px(4.))
                .rounded(px(PANEL_RADIUS));
            let mut last_kind = None;
            for (i, choice) in options.iter().enumerate() {
                if last_kind != Some(choice.kind) {
                    let heading = match choice.kind {
                        CompletionKind::File => tr!("command.files"),
                        CompletionKind::Linked => tr!("folder.title"),
                        CompletionKind::Skill => tr!("chat.skills"),
                        CompletionKind::Command => tr!("chat.commands"),
                    };
                    list = list.child(
                        label(heading, 11., 16.)
                            .flex_shrink_0()
                            .text_color(p.muted)
                            .px(px(8.))
                            .pt(px(5.)),
                    );
                    last_kind = Some(choice.kind);
                }
                let symbol = match choice.kind {
                    CompletionKind::Command | CompletionKind::Skill => "terminal",
                    CompletionKind::File => "file-text",
                    CompletionKind::Linked => "lock",
                };
                list = list.child(
                    menu_item(("complete", i), symbol, choice.label.clone(), p)
                        .flex_shrink_0()
                        .when(i == self.chat.suggest_index, |d| {
                            d.bg(p.selected).text_color(p.accent)
                        })
                        .when(!choice.desc.is_empty(), |d| {
                            d.child(
                                label(choice.desc.clone(), 12., 17.)
                                    .text_color(p.muted)
                                    .truncate()
                                    .max_w(relative(0.6)),
                            )
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, _, w, cx| {
                                s.select_completion(i, w, cx);
                                w.prevent_default();
                                cx.stop_propagation()
                            }),
                        ),
                );
            }
            input_card = input_card.child(list);
        }
        let measured = layout.clone();
        frame = frame
            .child(input_card)
            // Draw one outline over both fills without changing the input's bounds.
            .child(frame_edge(
                CHAT_COMPOSER_RADIUS,
                p.code,
                if focused { p.focus } else { p.chat_border },
            ))
            .on_children_prepainted(move |children, w, _| {
                let input = children[children.len() - 2];
                if measured.input.replace(input).size != input.size {
                    w.request_animation_frame();
                }
            });
        // Only this wrapper positions the composer. The conversation grows upward.
        #[cfg(feature = "visual-tests")]
        let bounds = layout.clone();
        let dock = col()
            .absolute()
            .inset(px(FRAME_GAP))
            .justify_end()
            .items_center()
            .when(cover > 0., |s| {
                s.child(
                    div()
                        .absolute()
                        .inset(px(-FRAME_GAP))
                        .rounded(px(WORKSPACE_RADIUS))
                        .occlude()
                        .bg(p.code.opacity(cover)),
                )
            })
            .child(
                canvas(
                    move |bounds, w, _| {
                        if layout.available.replace(bounds).size != bounds.size {
                            w.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .child(frame);
        #[cfg(feature = "visual-tests")]
        let dock = dock.on_children_prepainted(move |children, _, _| {
            bounds.frame.set(*children.last().unwrap());
        });
        dock
    }
    fn chat_header(&self, full: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        row()
            .w_full()
            .h(px(41.))
            .px(px(8.))
            .flex_shrink_0()
            .justify_between()
            .child(
                icon_btn(
                    if full {
                        "back-to-editor"
                    } else {
                        "collapse-chat"
                    },
                    "minimize-2",
                    p,
                )
                .size(px(28.))
                .cursor_pointer()
                .text_color(p.muted)
                .accessibility_label(if full {
                    tr!("chat.reduce")
                } else {
                    tr!("chat.collapse")
                })
                .tooltip(if full {
                    tr!("chat.reduce")
                } else {
                    tr!("chat.collapse")
                })
                .on_click(cx.listener(|s, _, w, cx| {
                    s.collapse_chat(w, cx);
                    cx.stop_propagation();
                })),
            )
            .when(full, |d| {
                d.child(label(tr!("chat.title"), 12., 16.).text_color(p.muted))
                    .child(div().size(px(28.)))
            })
            .when(!full, |d| {
                d.child(
                    icon_btn("maximize-chat", "maximize-2", p)
                        .size(px(28.))
                        .tooltip(tr!("chat.expand"))
                        .on_click(cx.listener(|s, _, w, cx| s.expand_chat(w, cx))),
                )
            })
    }
    fn messages(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let chat = &self.chat;
        let mut panel = col().flex_1().w_full();
        if !chat.error.is_empty() {
            let (description, show_usage) = chat_error(&self.settings.provider, &chat.error);
            panel = panel.child(
                row()
                    .gap(px(4.))
                    .rounded(px(8.))
                    .mx(px(12.))
                    .px(px(12.))
                    .py(px(6.))
                    .bg(p.danger_bg)
                    .text_color(p.danger)
                    .child(label(description, 12., 17.).flex_1().line_clamp(6))
                    .when(show_usage, |d| {
                        d.child(
                            button("plan-limit")
                                .h(px(28.))
                                .px(px(10.))
                                .text_size(px(12.))
                                .bg(p.btn)
                                .text_color(p.btn_text)
                                .child(tr!("chat.usage"))
                                .on_click(|_, _, cx| cx.open_url(crate::auth::USAGE)),
                        )
                    })
                    .child(icon_btn("clear-chat-error", "x", p).size(px(20.)).on_click(
                        cx.listener(|s, _, _, cx| {
                            s.chat.error.clear();
                            cx.notify()
                        }),
                    )),
            );
        }
        if chat.current.messages.is_empty() && !chat.busy() {
            return panel;
        }
        let messages = col()
            .id("messages")
            .track_scroll(&chat.scroll)
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .flex_1()
            .w_full();
        // GPUI measures direct children for scroll bounds. Keep the centered
        // column at its full content height even when the drawer is short.
        let mut message_list = col()
            .flex_none()
            .w_full()
            .max_w(px(CHAT_THREAD_MAX_WIDTH))
            .mx_auto()
            .py(px(16.))
            .gap(px(14.))
            .px(px(16.));
        let mut skip_until = 0;
        for (i, m) in chat.current.messages.iter().enumerate() {
            if i < skip_until {
                continue;
            }
            let mut message = UiMessage::new().id(("chat-message", i)).flex_shrink_0();
            match m.role {
                Role::User | Role::Answer => {
                    let mut body = MessageContent::new();
                    for context in &m.context {
                        body = body.child(
                            row()
                                .gap(px(6.))
                                .text_color(p.muted)
                                .when(!context.label.starts_with("Skill · "), |row| {
                                    row.child(icon("paperclip", 12.))
                                })
                                .child(
                                    label(attachment_label(&context.label), 12., 18.).truncate(),
                                ),
                        );
                    }
                    body = body.bubble(
                        Bubble::new()
                            .with_variant(BubbleVariant::Secondary)
                            .content(
                                BubbleContent::new()
                                    .rounded(px(CHAT_BUBBLE_RADIUS))
                                    .bg(p.user_message)
                                    .text_color(p.user_message_text)
                                    .px(px(16.))
                                    .py(px(8.))
                                    .child(label(m.text.clone(), UI_FONT_SIZE, UI_LINE_HEIGHT)),
                            ),
                    );
                    message = message.alignment(MessageAlignment::End).content(body);
                }
                Role::Question
                    if chat
                        .current
                        .messages
                        .get(i + 1)
                        .is_some_and(|m| m.role == Role::Answer) =>
                {
                    skip_until = activity::answers_end(&chat.current.messages, i);
                    message_list =
                        message_list.child(self.answered_questions(i..skip_until, p, cx));
                    continue;
                }
                Role::Assistant | Role::Question => {
                    let reply = m.text.clone();
                    let content = MessageContent::new().bubble(
                        Bubble::new().with_variant(BubbleVariant::Ghost).child(
                            TextView::markdown(("reply", i), reply.clone())
                                .w_full()
                                .selectable(true)
                                .on_link_click(|url, _, _, cx| {
                                    if url.starts_with("https://") || url.starts_with("http://") {
                                        cx.open_url(url)
                                    }
                                }),
                        ),
                    );
                    message = message.content(content).footer(
                        MessageFooter::new().content_inset(false).child(
                            icon_btn(("copy-reply", i), "copy", p)
                                .size(px(24.))
                                .tooltip(tr!("menu.copy"))
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(reply.clone()))
                                }),
                        ),
                    );
                }
                Role::Tool => {
                    skip_until = activity::group_end(&chat.current.messages, i);
                    message_list = message_list.child(self.tool_activity(i..skip_until, p, cx));
                    continue;
                }
                Role::Status => {
                    message = message.content(
                        MessageContent::new().child(
                            label(
                                if m.text == "Stopped" {
                                    tr!("chat.stopped").to_owned()
                                } else {
                                    m.text.clone()
                                },
                                13.,
                                18.,
                            )
                            .text_color(p.muted),
                        ),
                    );
                }
            }
            message_list = message_list.child(message);
        }
        if chat.busy() && chat.approval.is_none() && chat.form.is_none() {
            message_list = message_list.child(self.live_activity(p, cx));
        }
        panel.child(messages.child(message_list))
    }
}

#[cfg(test)]
mod tests {
    use super::{ChatMode, px};

    #[test]
    fn only_history_consumes_the_remaining_height() {
        let available = px(800.);
        for input in [px(94.), px(156.), px(246.)] {
            assert_eq!(
                ChatMode::Minimal.conversation_height(available, input),
                px(0.)
            );
            assert_eq!(
                ChatMode::Regular.conversation_height(available, input) + input,
                px(360.)
            );
            assert_eq!(
                ChatMode::Maximum.conversation_height(available, input) + input,
                available
            );
        }
        assert_eq!(
            ChatMode::Regular.conversation_height(px(290.), px(246.)),
            px(44.)
        );
        assert_eq!(
            ChatMode::Maximum.conversation_height(px(160.), px(246.)),
            px(0.)
        );
    }
}
