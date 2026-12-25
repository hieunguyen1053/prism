use super::*;
use crate::runtime::shortcut_static;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Command {
    Compile,
    CancelBuild,
    Draft,
    ExportPdf,
    ProjectSearch,
    Settings,
    OpenFile,
    Find,
    Replace,
    Save,
    Format,
    Comment,
    Log,
    Mcp,
    Metrics,
    History,
    Pdf,
    Debug,
}

impl Command {
    const ANY: &[Self] = &[
        Self::Compile,
        Self::CancelBuild,
        Self::Draft,
        Self::ExportPdf,
        Self::ProjectSearch,
        Self::Settings,
        Self::OpenFile,
        Self::Find,
        Self::Replace,
        Self::Save,
        Self::Format,
        Self::Comment,
        Self::Log,
        Self::Mcp,
        Self::Metrics,
        Self::History,
        Self::Pdf,
        Self::Debug,
    ];

    fn info(self) -> (&'static str, &'static str) {
        match self {
            Self::Compile => ("Recompile", shortcut_static("⌘ Enter", "Ctrl+Enter")),
            Self::CancelBuild => ("Cancel compilation", ""),
            Self::Draft => ("Toggle draft preview", ""),
            Self::ExportPdf => ("Export final PDF…", ""),
            Self::ProjectSearch => ("Project Search", shortcut_static("⇧⌘F", "Ctrl+Shift+F")),
            Self::Settings => ("Settings", shortcut_static("⌘,", "Ctrl+,")),
            Self::OpenFile => ("Open file by name", shortcut_static("⌘P", "Ctrl+P")),
            Self::Find => ("Find in file", shortcut_static("⌘F", "Ctrl+F")),
            Self::Replace => ("Find and replace", shortcut_static("⌥⌘F", "Ctrl+Alt+F")),
            Self::Save => ("Save all", shortcut_static("⌘S", "Ctrl+S")),
            Self::Format => ("Format LaTeX", shortcut_static("⇧⌘I", "Ctrl+Shift+I")),
            Self::Comment => ("Toggle comment", shortcut_static("⌘/", "Ctrl+/")),
            Self::Log => ("Show problems and compilation log", "F8"),
            Self::Metrics => ("Show word count and document information", ""),
            Self::History => ("Show version history", ""),
            Self::Pdf => ("Show PDF preview", ""),
            Self::Mcp => ("Manage MCP access for this project", ""),
            Self::Debug => (
                "Show debug information",
                shortcut_static("⇧⌘D", "Ctrl+Shift+D"),
            ),
        }
    }

    fn enabled(self, s: &Workspace) -> bool {
        let editor = s.chat.mode != ChatMode::Maximum && s.active_editor().is_some();
        match self {
            Self::Compile => s.files.iter().any(|f| f.kind == Kind::Tex),
            Self::CancelBuild => s.build.job.is_some(),
            Self::Draft => s.build.job.is_none() && s.files.iter().any(|f| f.kind == Kind::Tex),
            Self::ExportPdf => s.can_export_final(),
            Self::Format => {
                editor
                    && s.settings.auto_format
                    && s.active_tab().is_some_and(|t| t.kind == Kind::Tex)
            }
            Self::Find | Self::Replace | Self::Comment => editor,
            Self::Save => s.tabs.iter().any(|t| t.editor.is_some()),
            Self::Log | Self::Pdf | Self::History | Self::Mcp | Self::Metrics => {
                s.chat.mode != ChatMode::Maximum
            }
            Self::OpenFile => s.files.iter().any(|f| f.kind != Kind::Folder),
            _ => true,
        }
    }

    fn matches(self, query: &str) -> bool {
        let name = self.info().0.to_lowercase();
        query.split_whitespace().all(|term| name.contains(term))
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
        let field = input("Search commands…", w, cx);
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
        let query = value(&self.commands.field, cx).to_lowercase();
        Command::ANY
            .iter()
            .copied()
            .filter(|c| c.matches(&query) && c.enabled(self))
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

    fn run_command(&mut self, cmd: Command, w: &mut Window, cx: &mut Context<Self>) {
        if !cmd.enabled(self) {
            return;
        }
        self.dismiss(w, cx);
        match cmd {
            Command::Compile => self.compile(true, w, cx),
            Command::CancelBuild => self.interrupt_build(cx),
            Command::Draft => self.toggle_draft(w, cx),
            Command::ExportPdf => self.export_final(cx),
            Command::ProjectSearch => self.modal(Dialog::ProjectSearch, w, cx),
            Command::Settings => self.open_settings(None, w, cx),
            Command::OpenFile => self.modal(Dialog::Search, w, cx),
            Command::Find => self.search_editor(w, cx),
            Command::Replace => self.advanced_search(w, cx),
            Command::Save => self.manual_save(w, cx),
            Command::Format => self.format(w, cx),
            Command::Comment => self.comment(w, cx),
            Command::Log => self.show_panel(Panel::Log, cx),
            Command::Metrics | Command::Mcp => self.show_panel(Panel::Info, cx),
            Command::History => self.show_panel(Panel::Version, cx),
            Command::Pdf => self.show_panel(Panel::Pdf, cx),
            Command::Debug => self.modal(Dialog::Debug, w, cx),
        }
    }

    pub(super) fn command_card(&self, card: Div, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut list = col()
            .id("command-list")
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
                    .child("No matching commands"),
            );
        }
        for (i, cmd) in visible.into_iter().enumerate() {
            let (name, keys) = cmd.info();
            list = list.child(
                row()
                    .id(("command", i))
                    .h(px(36.))
                    .flex_shrink_0()
                    .px(px(12.))
                    .gap(px(12.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .when(i == self.commands.selected, |s| s.bg(p.active))
                    .child(label(name, 14., 20.).truncate())
                    .child(spacer())
                    .child(label(keys, 12., 18.).text_color(p.muted))
                    .on_click(cx.listener(move |s, _, w, cx| s.run_command(cmd, w, cx))),
            );
        }
        overlay().child(
            card.w(px(510.))
                .p(px(12.))
                .gap(px(10.))
                .child(
                    row()
                        .px(px(6.))
                        .gap(px(10.))
                        .child(title("Command palette"))
                        .child(spacer())
                        .child(
                            icon_btn("close-commands", "x", p)
                                .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                        ),
                )
                .child(field(&self.commands.field, p))
                .child(list)
                .child(
                    label("↑ ↓  Navigate     Enter  Run     Esc  Close", 12., 18.)
                        .px(px(8.))
                        .text_color(p.muted),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Command;
    #[test]
    fn terms_are_order_independent_and_names_unique() {
        let matches: Vec<_> = Command::ANY
            .iter()
            .copied()
            .filter(|cmd| cmd.matches("sea  proj"))
            .collect();
        assert_eq!(matches, [Command::ProjectSearch]);
        let names: std::collections::HashSet<_> =
            Command::ANY.iter().map(|cmd| cmd.info().0).collect();
        assert_eq!(names.len(), Command::ANY.len());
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
