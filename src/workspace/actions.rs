use super::*;
use crate::menus::Command;
use gpui_component::kbd::Kbd;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Target {
    Workspace,
    Editor,
}

impl Command {
    pub(super) fn shortcut_label(self, cx: &App) -> String {
        self.shortcut()
            .and_then(|key| Keystroke::parse_with_os(key, cx.platform_info().os).ok())
            .map(|key| Kbd::format(&key))
            .unwrap_or_default()
    }

    // Returning the focus path together with availability keeps menu clicks,
    // keyboard shortcuts and the command palette on the same preconditions.
    pub(super) fn target(self, s: &Workspace, cx: &App) -> Option<Target> {
        if s.versions.is_some() || s.hub.is_some() {
            return None;
        }
        let tab = s.active_tab();
        let editor = s.chat.mode != ChatMode::Maximum
            && s.tools.compare.is_none()
            && tab.is_some_and(|t| t.editor.is_some() && t.merge.is_none());
        let kind = tab.map(|t| t.kind);
        let at_caret = |available| (editor && available).then_some(Target::Editor);
        let enabled = match self {
            Self::Compile | Self::Submit => s.files.iter().any(|f| f.kind == Kind::Tex),
            Self::CancelBuild => s.build.job.is_some(),
            Self::Draft => s.can_toggle_draft(),
            Self::ExportPdf => s.can_export_final(),
            Self::NotePreview => editor && s.is_note(),
            Self::ConvertNote => return at_caret(s.is_note()),
            Self::NextProblem | Self::PreviousProblem => {
                s.chat.mode != ChatMode::Maximum && s.menu.is_none()
            }
            Self::Format
            | Self::Table
            | Self::Citation
            | Self::EditTable
            | Self::PasteSheet
            | Self::Figure
            | Self::Equation
            | Self::DisplayEquation => {
                return at_caret(kind == Some(Kind::Tex));
            }
            Self::Doi => return at_caret(matches!(kind, Some(Kind::Tex | Kind::Bib))),
            Self::Rename => {
                return at_caret(matches!(kind, Some(Kind::Tex | Kind::Style | Kind::Bib)));
            }
            Self::RevertRename => s.rename.can_undo(),
            Self::Bold
            | Self::Italic
            | Self::Code
            | Self::Section
            | Self::Subsection
            | Self::ListItem
            | Self::InlineMath
            | Self::DisplayMath
            | Self::Symbols
            | Self::InsertCitation
            | Self::Fold
            | Self::Unfold
            | Self::Definition
            | Self::ShowInPdf => return at_caret(matches!(kind, Some(Kind::Tex | Kind::Style))),
            Self::Comment => return at_caret(true),
            Self::Discussion => {
                return at_caret(
                    tab.and_then(|t| t.editor.as_ref())
                        .is_some_and(|e| !e.read(cx).selected_range().is_empty()),
                );
            }
            Self::Find | Self::Replace => editor,
            Self::Save => s.tabs.iter().any(|t| t.editor.is_some()),
            Self::DetachPdf => s.pdf_window.is_none() && !s.pdf_opening,
            Self::DockPdf => s.pdf_window.is_some(),
            Self::Log
            | Self::CitationHealth
            | Self::Pdf
            | Self::History
            | Self::Mcp
            | Self::Metrics => s.chat.mode != ChatMode::Maximum,
            Self::CloseTab => s.chat.mode != ChatMode::Maximum && tab.is_some(),
            Self::FocusEditor => tab.is_some_and(|t| t.editor.is_some() && t.merge.is_none()),
            Self::Outline => s.has_outline(),
            Self::CreateEntry => s.can_create_history(),
            Self::NewChat => !s.chat.busy(),
            Self::Capture => s.preview.can_capture(),
            Self::OpenFile => s.files.iter().any(|f| f.kind != Kind::Folder),
            _ => true,
        };
        enabled.then_some(Target::Workspace)
    }

    pub(super) fn matches(self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let mut name = crate::i18n::search_key(self.label());
        if self == Self::Metrics {
            name.push(' ');
            name.push_str(&crate::i18n::search_key(tr!("words.settings")));
        }
        let english = crate::i18n::text_in("en", self.label_key()).to_lowercase();
        // Keep searches for the longer command palette names working.
        let alias = match self {
            Self::Submit => "academic publishing arxiv journal submission export zip",
            Self::ErrorReference => "latex error documentation troubleshooting help",
            Self::Metrics => "show word count wordcount and document information",
            Self::DetachPdf => "detach pop out preview",
            Self::DockPdf => "dock reattach separate window preview",
            Self::Mcp => "for this project",
            Self::FindEntry | Self::Timeline => "local history",
            Self::Log | Self::History | Self::Pdf | Self::DebugInfo => "show",
            _ => "",
        };
        query
            .split_whitespace()
            .all(|term| name.contains(term) || english.contains(term) || alias.contains(term))
    }
}

pub(super) struct Commands {
    pub field: Entity<InputState>,
    pub previous: Option<FocusHandle>,
    selected: usize,
    scroll: ScrollHandle,
}
impl Commands {
    pub fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let field = input("input.commands", w, cx);
        cx.subscribe_in(&field, w, |s, _, e: &InputEvent, w, cx| {
            if s.dialog != Some(Dialog::Commands) {
                return;
            }
            match e {
                InputEvent::Change => s.commands.reset(),
                InputEvent::PressEnter { .. } => {
                    if let Some(&cmd) = s.filtered_commands(cx).get(s.commands.selected) {
                        s.run_command(cmd, w, cx);
                    }
                }
                _ => return,
            }
            cx.notify();
        })
        .detach();
        Self {
            field,
            previous: None,
            selected: 0,
            scroll: ScrollHandle::new(),
        }
    }
    pub fn reset(&mut self) {
        self.selected = 0;
        self.scroll.set_offset(point(px(0.), px(0.)));
    }
}

impl Workspace {
    fn filtered_commands(&self, cx: &App) -> Vec<Command> {
        let query = crate::i18n::search_key(&value(&self.commands.field, cx));
        Command::ALL
            .iter()
            .copied()
            .filter(|c| {
                *c != Command::PaletteSearch && c.matches(&query) && c.target(self, cx).is_some()
            })
            .collect()
    }

    pub(super) fn move_command(&mut self, step: isize, cx: &App) {
        let n = self.filtered_commands(cx).len();
        if n != 0 {
            self.commands.selected =
                (self.commands.selected as isize + step).rem_euclid(n as isize) as usize;
            self.commands.scroll.scroll_to_item(self.commands.selected);
        }
    }

    fn allows_command(&self, cmd: Command) -> bool {
        self.dialog.is_none()
            || cmd == Command::ShowSettings
            || (self.dialog == Some(Dialog::Search) && cmd == Command::ProjectSearch)
    }

    pub(super) fn command_actions(&self, mut root: Div, target: Target, cx: &Context<Self>) -> Div {
        for &cmd in Command::ALL {
            if self.allows_command(cmd) && cmd.target(self, cx) == Some(target) {
                root = root.on_boxed_action(
                    cmd.action(),
                    cx.listener(move |s, _, w, cx| {
                        if s.allows_command(cmd) {
                            s.run_command(cmd, w, cx);
                        }
                    }),
                );
            }
        }
        root
    }

    pub(super) fn run_command(&mut self, cmd: Command, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_pdf_window(w) {
            self.pdf_command(cmd, w, cx);
            return;
        }
        if cmd.target(self, cx).is_none() {
            return;
        }
        if self.dialog == Some(Dialog::Commands) {
            self.dismiss(w, cx);
        }
        self.menu = None;
        match cmd {
            Command::PaletteSearch => self.modal(Dialog::Commands, w, cx),
            Command::Compile => self.compile(true, w, cx),
            Command::CancelBuild => self.interrupt_build(cx),
            Command::Draft => self.toggle_draft(w, cx),
            Command::ExportPdf => self.export_final(cx),
            Command::Submit => self.open_submission(w, cx),
            Command::ProjectSearch => self.modal(Dialog::ProjectSearch, w, cx),
            Command::ShowSettings => self.open_settings(None, w, cx),
            Command::OpenFile => self.modal(Dialog::Search, w, cx),
            Command::NewFile | Command::NewFolder => {
                self.modal(Dialog::New(String::new(), cmd == Command::NewFolder), w, cx)
            }
            Command::ImportFiles => paths(false, true, w, cx, |s, files, _, cx| {
                s.import_files(files, "", cx)
            }),
            Command::CloseTab => {
                if let Some(i) = self.active {
                    self.close_tab(i, w, cx);
                }
            }
            Command::Find => self.search_editor(w, cx),
            Command::Replace => self.advanced_search(w, cx),
            Command::Save => self.manual_save(w, cx),
            Command::Format => self.format(w, cx),
            Command::Comment => self.comment(w, cx),
            Command::Log => self.show_panel(Panel::Log, cx),
            Command::NextProblem | Command::PreviousProblem => {
                self.step_problem(cmd == Command::PreviousProblem, w, cx)
            }
            Command::Metrics => self.show_panel(Panel::Info, cx),
            Command::Mcp => self.show_mcp_access(cx),
            Command::CitationHealth => self.show_panel(Panel::CitationHealth, cx),
            Command::History => self.open_history(w, cx),
            Command::Pdf => self.show_pdf(cx),
            Command::DetachPdf => self.detach_pdf(w, cx),
            Command::DockPdf => self.dock_pdf(cx),
            Command::Git => self.open_advanced(w, cx),
            Command::Discussion => self.open_collaboration(true, w, cx),
            Command::ErrorReference => self.open_guide(None, w, cx),
            Command::DebugInfo => self.modal(Dialog::Debug, w, cx),
            Command::Files => self.side = Side::Files,
            Command::Chats => self.side = Side::Chats,
            Command::Outline => self.outline = !self.outline,
            Command::Timeline => self.toggle_timeline(cx),
            Command::CreateEntry => self.create_history(w, cx),
            Command::FindEntry => self.modal(Dialog::HistorySearch, w, cx),
            Command::FocusEditor => {
                self.tools.compare = None;
                self.chat.mode = ChatMode::Minimal;
                if let Some(editor) = self.active_editor() {
                    editor.update(cx, |e, cx| e.focus(w, cx));
                }
            }
            Command::NewChat => self.new_chat(w, cx),
            Command::NotePreview => self.toggle_note_preview(cx),
            Command::ConvertNote => self.convert_note(w, cx),
            Command::FocusChat => self.focus_chat(w, cx),
            Command::FullChat => self.expand_chat(w, cx),
            Command::ZoomIn => self.zoom_by(0.1, w, cx),
            Command::ZoomOut => self.zoom_by(-0.1, w, cx),
            Command::ResetZoom => self.zoom_by(0., w, cx),
            Command::Fold | Command::Unfold => self.fold_here(cmd == Command::Fold, cx),
            Command::Definition => self.go_to_definition(w, cx),
            Command::Rename => self.open_rename(false, w, cx),
            Command::RevertRename => self.open_rename(true, w, cx),
            Command::Bold => self.wrap(0, w, cx),
            Command::Italic => self.wrap(1, w, cx),
            Command::Code => self.wrap(2, w, cx),
            Command::Section => self.wrap(3, w, cx),
            Command::Subsection => self.wrap(4, w, cx),
            Command::ListItem => self.wrap(5, w, cx),
            Command::InlineMath => self.wrap(6, w, cx),
            Command::DisplayMath => self.wrap(7, w, cx),
            Command::InsertCitation => self.wrap(8, w, cx),
            Command::Symbols => self.modal(Dialog::Symbols, w, cx),
            Command::Table => self.new_table(w, cx),
            Command::EditTable => self.edit_table(w, cx),
            Command::PasteSheet => {
                let text = cx.read_from_clipboard().and_then(|clip| clip.text());
                self.paste_spreadsheet(text.as_deref().unwrap_or_default(), w, cx);
            }
            Command::Figure => self.new_figure(w, cx),
            Command::Equation | Command::DisplayEquation => {
                self.open_equation(cmd == Command::DisplayEquation, w, cx)
            }
            Command::Citation => self.open_citations(w, cx),
            Command::Doi => self.open_doi(w, cx),
            Command::ShowInPdf => self.show_in_pdf(cx),
            Command::Capture => self.toggle_capture(w, cx),
        }
        cx.notify();
    }

    pub(super) fn zoom_by(&mut self, delta: f32, w: &mut Window, cx: &mut Context<Self>) {
        if self.image_focus.is_focused(w)
            && let Some(tab) = self
                .active_tab()
                .filter(|t| t.kind == Kind::Image && t.crop.is_none())
        {
            self.image_zoom(
                if delta == 0. {
                    1.
                } else {
                    tab.image_zoom + delta * 2.5
                },
                cx,
            );
        } else if self.settings.pdf_zoom_shortcuts
            && let Some(inline) = self.focused_pdf(w)
        {
            if delta == 0. {
                self.set_zoom(inline, preview::Zoom::Percent(1.), cx)
            } else {
                self.pdf_zoom(inline, delta * 2.5, cx)
            }
        } else {
            self.settings.app_zoom = if delta == 0. {
                1.
            } else {
                ((self.settings.app_zoom + delta) * 10.)
                    .round()
                    .clamp(5., 30.)
                    / 10.
            };
            self.save_settings(cx);
            #[cfg(prism_native_gpui)]
            w.set_content_zoom(self.settings.app_zoom, cx);
            self.restyle(w, cx);
        }
    }

    pub(super) fn command_card(&self, card: Div, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut list = result_list("command-list", tr!("palette.title"))
            .max_h(px(320.))
            .overflow_y_scroll()
            .track_scroll(&self.commands.scroll)
            .gap(px(2.));
        let visible = self.filtered_commands(cx);
        if visible.is_empty() {
            list = list.child(
                center()
                    .py(px(20.))
                    .text_color(p.muted)
                    .child(tr!("palette.empty")),
            );
        }
        for (i, cmd) in visible.into_iter().enumerate() {
            let name = cmd.label();
            let keys = cmd.shortcut_label(cx);
            list = list.child(
                result_row(("command", i), i == self.commands.selected, p)
                    .aria_label(name)
                    .h(px(CONTROL_HEIGHT))
                    .flex_shrink_0()
                    .px(px(12.))
                    .gap(px(12.))
                    .child(label(name, 14., 20.).truncate())
                    .child(spacer())
                    .child(label(keys, 12., 18.).text_color(p.muted))
                    .on_click(cx.listener(move |s, _, w, cx| s.run_command(cmd, w, cx))),
            );
        }
        overlay().child(
            card.id("commands-dialog")
                .role(Role::Dialog)
                .aria_label(tr!("palette.title"))
                .w(px(510.))
                .p(px(12.))
                .gap(px(10.))
                .child(
                    row()
                        .px(px(6.))
                        .gap(px(10.))
                        .child(title(tr!("palette.title")))
                        .child(spacer())
                        .child(
                            icon_btn("close-commands", "x", p)
                                .tooltip(tr!("common.close"))
                                .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                        ),
                )
                .child(search_field(&self.commands.field, p))
                .child(list)
                .child(
                    label(tr!("palette.shortcuts"), 12., 18.)
                        .px(px(8.))
                        .text_color(p.muted),
                ),
        )
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(super) async fn exercise_commands(d: &mut crate::exercise::Driver<'_, Self>) -> Result<()> {
        let previous = d.change(|_, w, cx| w.focused(cx))?;
        d.key("cmd-shift-p").await?;
        ensure!(
            d.read(|s, cx| s.dialog == Some(Dialog::Commands)
                && !s.filtered_commands(cx).contains(&Command::CancelBuild))?,
            "Commands and availability"
        );
        d.shot("command-palette")?;
        d.key("escape").await?;
        ensure!(
            d.change(|s, w, cx| s.dialog.is_none() && w.focused(cx) == previous)?,
            "Restore keyboard focus"
        );
        d.key("cmd-shift-p").await?;
        d.type_text("project search").await?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, _| s.dialog == Some(Dialog::ProjectSearch))?,
            "Run project search"
        );
        d.key("escape").await?;
        d.key("cmd-shift-p").await?;
        d.type_text("recomp").await?;
        let seq = d.read(|s, _| s.build.seq)?;
        d.key("enter").await?;
        ensure!(d.read(|s, _| s.build.seq > seq)?, "Start a new compilation");
        Ok(())
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(super) async fn exercise_menus(d: &mut crate::exercise::Driver<'_, Self>) -> Result<()> {
        use crate::menus;
        #[cfg(target_os = "macos")]
        if menus::height() == 0. {
            menus::check_appkit()?;
        }
        d.until("first compile", |s, _| s.build.job.is_none())
            .await?;
        d.frame().await?;
        let editor = d
            .read(|s, _| s.active_editor())?
            .context("Open TeX source")?;
        let focus = d.read(|_, cx| editor.focus_handle(cx))?;
        ensure!(
            d.cx.update(|w, cx| w.is_action_available(&menus::Compile, cx)
                && !w.is_action_available(&menus::CancelBuild, cx))?,
            "Compilation availability"
        );
        if menus::height() > 0. {
            d.key("f10").await?;
            d.shot("file-menu")?;
            d.key("right").await?;
            d.key("right").await?;
            d.shot("view-menu")?;
            d.key("down").await?;
            d.key("enter").await?;
            ensure!(
                d.read(|s, _| s.dialog == Some(Dialog::Commands))?,
                "Keyboard menu navigation"
            );
            d.key("escape").await?;
            d.click(199., 14.).await?;
            d.shot("tools-menu")?;
            d.key("down").await?;
            d.key("down").await?;
            d.key("enter").await?;
            ensure!(
                d.read(|s, _| s.panel == Panel::Log)?,
                "Skip disabled Cancel Compilation"
            );
            d.click(21., 14.).await?;
            d.motion(147., 14., None).await?;
            d.shot("insert-menu")?;
            d.key("escape").await?;
            ensure!(
                d.cx.update(|w, _| focus.is_focused(w))?,
                "Restore editor focus"
            );
            d.click(21., 14.).await?;
            d.motion(147., 14., None).await?;
            d.click(174., 220.).await?;
            ensure!(
                d.read(|s, _| s.dialog == Some(Dialog::Insert))?,
                "Click Insert → Table"
            );
            d.key("escape").await?;
            d.key("f10").await?;
            d.key("left").await?;
            d.key("f10").await?;
            ensure!(
                d.cx.update(|w, _| focus.is_focused(w))?,
                "F10 closes any open menu"
            );
        }
        d.menu("View", "PDF Preview").await?;
        ensure!(d.read(|s, _| s.panel == Panel::Pdf)?, "Preview from View");
        d.menu("File", "New Folder…").await?;
        ensure!(
            d.read(|s, _| s.dialog == Some(Dialog::New(String::new(), true)))?
                && !d
                    .cx
                    .update(|w, cx| w.is_action_available(&menus::Table, cx))?,
            "Preserve modal"
        );
        if menus::height() > 0. {
            d.key("f10").await?;
            d.key("escape").await?;
            ensure!(
                d.read(|s, _| s.dialog == Some(Dialog::New(String::new(), true)))?,
                "Escape closes the menu before the dialog"
            );
        }
        d.key("escape").await?;
        d.menu("View", "Focus Editor").await?;
        ensure!(
            d.cx.update(|w, cx| focus.is_focused(w) && w.is_action_available(&menus::Table, cx))?,
            "Focus Editor restores source editing and insertion"
        );
        d.key("cmd-a").await?;
        ensure!(
            d.cx.update(|w, cx| w.is_action_available(&menus::Discussion, cx))?,
            "Selection enables a discussion"
        );
        d.key("right").await?;
        ensure!(
            !d.cx
                .update(|w, cx| w.is_action_available(&menus::Discussion, cx))?,
            "A caret alone cannot start a selection discussion"
        );
        let initial = d.read(|_, cx| editor.read(cx).text().to_string())?;
        let title = initial
            .split_once(r"\title{")
            .and_then(|(_, rest)| rest.split_once('}'))
            .map(|(title, _)| title)
            .context("Fixture title")?;
        let start = initial.find(title).context("Title selection")?;
        let before = d.read(|s, _| s.build.seq)?;
        d.change(|_, _, cx| {
            editor.update(cx, |e, cx| {
                e.set_selected_range(start..start + title.len(), cx)
            })
        })?;
        d.frame().await?;
        if menus::height() > 0. {
            d.click(147., 14.).await?;
            d.click(170., 47.).await?;
        } else {
            d.menu("Insert", "Bold").await?;
        }
        let bold = initial.replacen(title, &format!(r"\textbf{{{title}}}"), 1);
        ensure!(
            d.read(|_, cx| editor.read(cx).text().to_string())? == bold,
            "Insert at the selection"
        );
        d.until("automatic PDF rebuild after source editing", |s, _| {
            s.build.seq > before && s.build.job.is_none()
        })
        .await?;
        ensure!(
            d.read(|s, _| s.build.error.is_none() && !s.preview.data.is_empty())?,
            "Source edits produce a PDF preview"
        );
        for (action, expected) in [("Undo", &initial), ("Redo", &bold), ("Undo", &initial)] {
            d.menu("Edit", action).await?;
            ensure!(
                d.read(|_, cx| editor.read(cx).text().to_string())? == *expected,
                "{action} from menu"
            );
        }
        for label in ["Table…", "Figure…", "Inline Equation…", "Display Equation…"] {
            d.menu("Insert", label).await?;
            ensure!(
                d.read(|s, _| s.dialog == Some(Dialog::Insert))?,
                "Open {label} from Insert"
            );
            d.key("escape").await?;
        }
        ensure!(
            d.read(|_, cx| editor.read(cx).text().to_string())? == initial,
            "Cancel insertion without changing the source"
        );
        d.menu("Edit", "Project Search…").await?;
        ensure!(
            d.read(|s, _| s.dialog == Some(Dialog::ProjectSearch))?,
            "Search from Edit"
        );
        d.key("escape").await?;
        d.menu("Tools", "Manage MCP Access…").await?;
        ensure!(
            d.read(|s, _| s.panel == Panel::Info)?,
            "Project access settings from Tools"
        );
        d.menu("Tools", "Citation Health").await?;
        ensure!(
            d.read(|s, _| s.panel == Panel::CitationHealth)?,
            "Citation health from Tools"
        );
        d.menu("View", "PDF Preview").await?;
        d.menu("View", "Focus Chat").await?;
        ensure!(
            !d.cx.update(|w, cx| w.is_action_available(&menus::Bold, cx)
                || w.is_action_available(&menus::Table, cx))?,
            "No source actions in the chat composer"
        );
        d.key("cmd-b").await?;
        ensure!(
            d.read(|_, cx| editor.read(cx).text().to_string())? == initial,
            "Chat cannot edit hidden source"
        );
        d.key("cmd-x").await?;
        ensure!(
            !d.read(|s, _| s.preview.capture)?,
            "Cut in chat must not start capture"
        );
        d.type_text("Unsent draft").await?;
        let before = d.read(|s, _| s.build.seq)?;
        d.key("cmd-enter").await?;
        ensure!(
            d.read(|s, cx| s.build.seq == before + 1
                && s.chat.draft(cx) == "Unsent draft"
                && !s.chat.busy())?,
            "Recompile leaves the chat draft unsent"
        );
        d.until("recompile from chat", |s, _| s.build.job.is_none())
            .await?;
        d.menu("Tools", "Capture PDF Region").await?;
        ensure!(d.read(|s, _| s.preview.capture)?, "PDF capture from Tools");
        d.key("escape").await?;
        d.menu("View", "Focus Editor").await?;
        if menus::height() > 0. {
            Self::open_compile_menu(d).await?;
            d.shot("compile-options-with-menu-bar")?;
            d.key("enter").await?;
        } else {
            d.menu("Tools", "Toggle Draft Preview").await?;
        }
        d.until("draft preview", |s, _| s.build.job.is_none())
            .await?;
        ensure!(
            d.read(|s, _| s.preview.draft)?
                && !d
                    .cx
                    .update(|w, cx| w.is_action_available(&menus::ExportPdf, cx))?,
            "A draft cannot be exported as the final PDF"
        );
        let seq = d.read(|s, _| s.build.seq)?;
        d.menu("Tools", "Recompile").await?;
        ensure!(
            d.read(|s, _| s.build.seq == seq + 1)?,
            "One compile per activation"
        );
        d.until("menu compile", |s, _| s.build.job.is_none())
            .await?;
        ensure!(
            d.read(|s, _| s.build.error.is_none() && s.build.draft && s.preview.draft)?,
            "Tools → Recompile must keep the selected draft mode"
        );
        d.key("cmd-enter").await?;
        ensure!(
            d.read(|s, _| s.build.seq == seq + 2)?,
            "Recompile shortcut from the editor"
        );
        d.until("keyboard compile", |s, _| s.build.job.is_none())
            .await?;
        ensure!(
            d.read(|s, _| s.preview.draft && !s.can_export_final())?,
            "Recompile shortcut must keep the draft isolated"
        );
        d.menu("Tools", "Toggle Draft Preview").await?;
        d.until("final build", |s, _| s.build.job.is_none()).await?;
        ensure!(
            d.read(|s, _| s.build.error.is_none() && !s.build.draft && !s.preview.draft)?
                && d.cx
                    .update(|w, cx| w.is_action_available(&menus::ExportPdf, cx))?,
            "Turning off draft enables final PDF export"
        );
        let original = d.cx.update(|w, _| w.window_handle())?;
        d.menu("File", "New Project…").await?;
        d.until("project wizard in a separate window", |_, cx| {
            cx.windows().len() == 2
        })
        .await?;
        let wizard = d
            .read(|_, cx| cx.windows().into_iter().find(|h| *h != original))?
            .context("Missing project wizard")?;
        let dimensions = wizard.update(&mut *d.cx, |_, w, _| {
            let dimensions = w.viewport_size();
            w.remove_window();
            dimensions
        })?;
        let (width, height) = d.read(|_, cx| crate::picker::initial_size(cx))?;
        ensure!(
            dimensions == size(px(width), px(height + menus::height())),
            "New Project opens directly to project creation"
        );
        ensure!(
            d.read(|s, cx| s.chat.draft(cx) == "Unsent draft")?,
            "Opening a wizard preserves the original project"
        );
        d.cx.update(|w, _| w.resize(size(px(800.), px(600.))))?;
        d.until("narrow editor", |s, _| s.editor_width <= 360.)
            .await?;
        d.shot("source-narrow")?;
        let tools_x = d.read(|s, _| s.sidebar_width + s.editor_width - 46.)?;
        d.click(tools_x, menus::height() + 40.).await?;
        ensure!(
            d.read(|s, _| s.panel == Panel::Info)?,
            "Tools remains accessible at minimum window width"
        );
        eprintln!("✓ menus, availability, focus, editing, PDF and compilation");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Command;
    #[test]
    fn terms_are_order_independent_and_names_unique() {
        let matches: Vec<_> = Command::ALL
            .iter()
            .copied()
            .filter(|cmd| cmd.matches("sea  proj"))
            .collect();
        assert_eq!(matches, [Command::ProjectSearch]);
        assert!(Command::Metrics.matches("document information"));
        assert!(Command::Log.matches("show log"));
        let names: std::collections::HashSet<_> =
            Command::ALL.iter().map(|cmd| cmd.label()).collect();
        assert_eq!(names.len(), Command::ALL.len());
    }
}
