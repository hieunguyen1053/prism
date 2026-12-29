//! Application menus share their actions with the focused window and the command palette.
mod bar;

use crate::{Start, storage::Store, ui::Palette};
use gpui::{prelude::*, *};
use gpui_component::input;

actions!(
    prism,
    [
        Quit,
        NewWindow,
        NewProject,
        OpenDocument,
        OpenFolder,
        CloseWindow,
        HidePrism,
        HideOthers,
        ShowAll,
        Minimize,
        ZoomWindow,
        FullScreen,
        About,
        CheckForUpdates,
    ]
);

// GPUI validates each menu item by its action's type along the focus path.
// Give each command its own type so a running build can enable Cancel independently
// of Recompile, and the picker never handles a command meant for an editor.
macro_rules! commands {
    ($($id:ident => $label:literal $(, $key:literal)?;)*) => {
        actions!(prism, [$($id),*]);

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Command { $($id),* }

        impl Command {
            pub const ALL: &[Self] = &[$(Self::$id),*];

            pub fn label(self) -> &'static str {
                tr!(self.label_key())
            }

            pub fn label_key(self) -> &'static str {
                match self { $(Self::$id => $label),* }
            }

            pub fn action(self) -> &'static dyn Action {
                match self { $(Self::$id => &$id),* }
            }

            fn item(self) -> MenuItem {
                match self { $(Self::$id => MenuItem::action(self.label(), $id)),* }
            }

            pub fn shortcut(self) -> Option<&'static str> {
                match self {
                    $($(Self::$id => Some($key),)?)*
                    _ => None,
                }
            }
        }
    };
}

commands! {
    Compile => "command.compile", "secondary-enter";
    CancelBuild => "command.cancel_build";
    Draft => "command.draft";
    ExportPdf => "command.export_pdf";
    Submit => "submit.command";
    ProjectSearch => "command.project_search", "secondary-shift-f";
    ShowSettings => "command.show_settings", "secondary-,";
    OpenFile => "command.open_file", "secondary-p";
    Find => "command.find", "secondary-f";
    Replace => "command.replace", "secondary-alt-f";
    Save => "command.save", "secondary-s";
    Format => "command.format", "secondary-shift-i";
    Comment => "command.comment", "secondary-/";
    Log => "command.log";
    NextProblem => "command.next_problem", "f8";
    PreviousProblem => "command.previous_problem", "shift-f8";
    Metrics => "command.metrics";
    Mcp => "command.mcp";
    CitationHealth => "command.citation_health";
    History => "command.history";
    Pdf => "command.pdf";
    DetachPdf => "pdf.detach";
    DockPdf => "pdf.dock";
    ErrorReference => "guide.title";
    DebugInfo => "command.debug_info", "secondary-shift-d";
    PaletteSearch => "command.palette_search", "secondary-shift-p";
    NewFile => "command.new_file";
    NewFolder => "command.new_folder";
    ImportFiles => "command.import_files";
    CloseTab => "command.close_tab";
    Files => "command.files";
    Chats => "command.chats";
    Outline => "command.outline";
    Timeline => "command.timeline";
    CreateEntry => "command.create_entry";
    FindEntry => "command.find_entry";
    NewChat => "command.new_chat";
    FullChat => "command.full_chat";
    FocusEditor => "command.focus_editor";
    FocusChat => "command.focus_chat";
    NotePreview => "command.note_preview";
    ConvertNote => "command.convert_note";
    Git => "command.git";
    Discussion => "command.discussion";
    ZoomIn => "command.zoom_in", "secondary-=";
    ZoomOut => "command.zoom_out", "secondary--";
    ResetZoom => "command.reset_zoom", "secondary-0";
    Fold => "command.fold", "secondary-alt-[";
    Unfold => "command.unfold", "secondary-alt-]";
    Definition => "command.definition", "f12";
    Rename => "command.rename", "f2";
    RevertRename => "command.revert_rename";
    Bold => "command.bold", "secondary-b";
    Italic => "command.italic", "secondary-i";
    Code => "command.code";
    Section => "command.section";
    Subsection => "command.subsection";
    ListItem => "command.list_item";
    InlineMath => "command.inline_math";
    DisplayMath => "command.display_math";
    Symbols => "command.symbols", "secondary-shift-l";
    Table => "command.table";
    EditTable => "command.edit_table";
    PasteSheet => "command.paste_sheet";
    Figure => "command.figure";
    Equation => "command.equation";
    DisplayEquation => "command.display_equation";
    InsertCitation => "command.insert_citation";
    Citation => "command.citation", "secondary-shift-c";
    Doi => "command.doi";
    ShowInPdf => "command.show_in_pdf";
    Capture => "command.capture";
}

fn menus(mac: bool) -> Vec<Menu> {
    use Command as C;
    let mut menus = Vec::new();
    if mac {
        menus.push(Menu::new("Prism").items([
            MenuItem::action(tr!("menu.about_prism"), About),
            C::ShowSettings.item(),
            MenuItem::Separator,
            MenuItem::action(tr!("menu.hide_prism"), HidePrism),
            MenuItem::action(tr!("menu.hide_others"), HideOthers),
            MenuItem::action(tr!("menu.show_all"), ShowAll),
            MenuItem::Separator,
            MenuItem::action(tr!("menu.quit_prism"), Quit),
        ]));
    }
    let mut file = vec![
        MenuItem::action(tr!("menu.new_window"), NewWindow),
        MenuItem::action(tr!("menu.new_project"), NewProject),
        MenuItem::action(tr!("menu.open_file"), OpenDocument),
        MenuItem::action(tr!("menu.open_folder"), OpenFolder),
        MenuItem::Separator,
        C::NewFile.item(),
        C::NewFolder.item(),
        C::ImportFiles.item(),
        C::OpenFile.item(),
        MenuItem::Separator,
        C::Save.item(),
        C::ExportPdf.item(),
        C::Submit.item(),
        C::CloseTab.item(),
        MenuItem::action(tr!("menu.close_window"), CloseWindow),
    ];
    if !mac {
        file.extend([
            MenuItem::Separator,
            C::ShowSettings.item(),
            MenuItem::action(tr!("menu.exit_prism"), Quit),
        ]);
    }
    menus.extend([
        Menu::new(tr!("menu.file")).items(file),
        Menu::new(tr!("menu.edit")).items([
            MenuItem::os_action(tr!("menu.undo"), input::Undo, OsAction::Undo),
            MenuItem::os_action(tr!("menu.redo"), input::Redo, OsAction::Redo),
            MenuItem::Separator,
            MenuItem::os_action(tr!("menu.cut"), input::Cut, OsAction::Cut),
            MenuItem::os_action(tr!("menu.copy"), input::Copy, OsAction::Copy),
            MenuItem::os_action(tr!("menu.paste"), input::Paste, OsAction::Paste),
            MenuItem::os_action(
                tr!("menu.select_all"),
                input::SelectAll,
                OsAction::SelectAll,
            ),
            MenuItem::Separator,
            C::Find.item(),
            C::Replace.item(),
            C::ProjectSearch.item(),
            MenuItem::Separator,
            C::Comment.item(),
            C::Format.item(),
            C::Definition.item(),
            C::Rename.item(),
            C::RevertRename.item(),
        ]),
        Menu::new(tr!("menu.view")).items([
            C::PaletteSearch.item(),
            MenuItem::Separator,
            C::Files.item(),
            C::Chats.item(),
            C::Outline.item(),
            C::Timeline.item(),
            C::FocusEditor.item(),
            C::FocusChat.item(),
            C::NotePreview.item(),
            C::Pdf.item(),
            C::DetachPdf.item(),
            C::DockPdf.item(),
            C::ShowInPdf.item(),
            MenuItem::Separator,
            C::Fold.item(),
            C::Unfold.item(),
            MenuItem::Separator,
            C::ZoomIn.item(),
            C::ZoomOut.item(),
            C::ResetZoom.item(),
            MenuItem::action(tr!("menu.toggle_full_screen"), FullScreen),
        ]),
        Menu::new(tr!("menu.insert")).items([
            C::Bold.item(),
            C::Italic.item(),
            C::Code.item(),
            MenuItem::Separator,
            C::Section.item(),
            C::Subsection.item(),
            C::ListItem.item(),
            C::Table.item(),
            C::EditTable.item(),
            C::PasteSheet.item(),
            C::Figure.item(),
            MenuItem::Separator,
            C::InlineMath.item(),
            C::DisplayMath.item(),
            C::Symbols.item(),
            C::Equation.item(),
            C::DisplayEquation.item(),
            MenuItem::Separator,
            C::InsertCitation.item(),
            C::Citation.item(),
            C::Doi.item(),
        ]),
        Menu::new(tr!("menu.tools")).items([
            C::Compile.item(),
            C::CancelBuild.item(),
            C::Log.item(),
            C::NextProblem.item(),
            C::PreviousProblem.item(),
            C::Draft.item(),
            MenuItem::Separator,
            C::Metrics.item(),
            C::CitationHealth.item(),
            C::Mcp.item(),
            C::CreateEntry.item(),
            C::FindEntry.item(),
            C::History.item(),
            C::Git.item(),
            C::Discussion.item(),
            C::ConvertNote.item(),
            MenuItem::Separator,
            C::NewChat.item(),
            C::FullChat.item(),
            C::Capture.item(),
        ]),
        Menu::new(tr!("menu.window")).items([
            MenuItem::action(tr!("menu.minimize"), Minimize),
            MenuItem::action(tr!("menu.zoom_window"), ZoomWindow),
        ]),
    ]);
    let mut help = vec![
        C::ErrorReference.item(),
        MenuItem::action(tr!("updates.check"), CheckForUpdates),
        C::DebugInfo.item(),
    ];
    if !mac {
        help.extend([
            MenuItem::Separator,
            MenuItem::action(tr!("menu.about_prism"), About),
        ]);
    }
    menus.push(Menu::new(tr!("menu.help")).items(help));
    menus
}

pub fn init(store: Store, cx: &mut App) {
    let picker = store.clone();
    let project = store.clone();
    let folder = store.clone();
    cx.on_action(|_: &Quit, cx| cx.quit())
        .on_action(move |_: &NewWindow, cx| crate::open(picker.clone(), Start::Picker, cx))
        .on_action(move |_: &NewProject, cx| crate::open(project.clone(), Start::NewProject, cx))
        .on_action(move |_: &OpenFolder, cx| choose_path(folder.clone(), true, cx))
        .on_action(move |_: &OpenDocument, cx| choose_path(store.clone(), false, cx));

    let binding = |key: &str, action: &dyn Action| {
        KeyBinding::load(key, action.boxed_clone(), None, false, None, cx).unwrap()
    };
    let mut keys = vec![
        binding("secondary-q", &Quit),
        binding("secondary-shift-n", &NewWindow),
        binding("secondary-o", &OpenDocument),
        binding("secondary-shift-o", &OpenFolder),
        binding("secondary-w", &CloseWindow),
    ];
    // Scope commands by attaching their handlers to the editor or workspace.
    // This lets the standard shortcuts take precedence over input defaults
    // (e.g. Find and Return), and fall through if no handler is available.
    let workspace = KeyBindingContextPredicate::parse("PrismWorkspace").unwrap();
    for &cmd in Command::ALL {
        let Some(key) = cmd.shortcut() else { continue };
        // Keep the workspace's existing alternate modifier without advertising
        // it in place of the primary shortcut in menus.
        if let Some(suffix) = key.strip_prefix("secondary-") {
            let alt = if cfg!(target_os = "macos") {
                "ctrl"
            } else {
                "win"
            };
            keys.push(
                KeyBinding::load(
                    &format!("{alt}-{suffix}"),
                    cmd.action().boxed_clone(),
                    Some(workspace.clone().into()),
                    false,
                    None,
                    cx,
                )
                .unwrap(),
            );
        }
        keys.push(binding(key, cmd.action()));
    }
    if cfg!(target_os = "macos") {
        keys.extend([
            KeyBinding::new("cmd-h", HidePrism, None),
            KeyBinding::new("cmd-alt-h", HideOthers, None),
            KeyBinding::new("cmd-m", Minimize, None),
            KeyBinding::new("ctrl-cmd-f", FullScreen, None),
        ]);
        cx.on_action(|_: &HidePrism, cx| cx.hide())
            .on_action(|_: &HideOthers, cx| cx.hide_other_apps())
            .on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    } else {
        keys.push(KeyBinding::new("f11", FullScreen, None));
    }
    cx.bind_keys(keys);
    if bar::visible() {
        bar::init(cx);
    }
    refresh(cx);
}

// Rebuild only the labels. Register key bindings and action handlers once.
pub(crate) fn refresh(cx: &mut App) {
    cx.set_menus(menus(!bar::visible()));
    #[cfg(target_os = "macos")]
    if !bar::visible() {
        configure_appkit();
    }
}

// GPUI 0.3 passes the literal string "enter" through to AppKit. NSMenuItem
// needs a carriage return for the Return key. Keep GPUI's modifier mask.
#[cfg(target_os = "macos")]
fn configure_appkit() {
    use objc2_foundation::NSString;
    if let Some(mtm) = objc2::MainThreadMarker::new()
        && let Some(menu) = objc2_app_kit::NSApp(mtm).mainMenu()
    {
        // GPUI recognizes the Window menu by its English title. Register
        // the localized menus explicitly for AppKit's window list and help.
        let app = objc2_app_kit::NSApp(mtm);
        let submenu = |name: &str| {
            menu.itemWithTitle(&NSString::from_str(name))
                .and_then(|m| m.submenu())
        };
        app.setWindowsMenu(submenu(tr!("menu.window")).as_deref());
        app.setHelpMenu(submenu(tr!("menu.help")).as_deref());
        if let Some(tools) = submenu(tr!("menu.tools"))
            && let Some(item) = tools.itemWithTitle(&NSString::from_str(Command::Compile.label()))
            && item.keyEquivalent().to_string() == "enter"
        {
            item.setKeyEquivalent(&NSString::from_str("\r"));
        }
    }
}

fn choose_path(store: Store, folder: bool, cx: &mut App) {
    let result = cx.prompt_for_paths(PathPromptOptions {
        files: !folder,
        directories: folder,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = result.await
            && let Some(path) = paths.into_iter().next()
        {
            cx.update(|cx| crate::open(store, Start::Project(path, None), cx));
        }
    })
    .detach();
}

pub fn window(root: Div, p: Palette, w: &mut Window, cx: &mut App) -> Div {
    let root = root
        .on_action(|_: &Minimize, w, _| w.minimize_window())
        .on_action(|_: &ZoomWindow, w, _| w.zoom_window())
        .on_action(|_: &FullScreen, w, _| w.toggle_fullscreen())
        .on_action(|_: &CheckForUpdates, _, cx| crate::updates::check(cx))
        .on_action(|_: &About, w, cx| {
            let _response = w.prompt(
                PromptLevel::Info,
                concat!("Prism ", env!("CARGO_PKG_VERSION")),
                Some(tr!("menu.about_description")),
                &[tr!("common.ok")],
                cx,
            );
        });
    if bar::visible() {
        bar::attach(root, p, w, cx)
    } else {
        root
    }
}

pub use bar::{height, is_focused};

pub fn content_height(w: &Window) -> f32 {
    f32::from(w.viewport_size().height) - height()
}

#[cfg(all(feature = "visual-tests", target_os = "macos"))]
pub fn check_appkit() -> anyhow::Result<()> {
    use anyhow::{Context as _, ensure};
    use objc2_app_kit::NSEventModifierFlags;
    use objc2_foundation::NSString;
    let mtm = objc2::MainThreadMarker::new().context("AppKit thread")?;
    let native = objc2_app_kit::NSApp(mtm)
        .mainMenu()
        .context("AppKit menu bar")?;
    for (index, menu) in menus(true).into_iter().enumerate() {
        // macOS supplies the application menu's title from the bundle.
        let group = native
            .itemAtIndex(index as isize)
            .and_then(|item| item.submenu())
            .with_context(|| format!("Missing native {}", menu.name))?;
        for item in menu.items {
            if let MenuItem::Action {
                name,
                action: command,
                ..
            } = item
            {
                let action = group
                    .itemWithTitle(&NSString::from_str(&name))
                    .with_context(|| format!("Missing native {} → {name}", menu.name))?;
                let key = action.keyEquivalent().to_string();
                if let Some(shortcut) = Command::ALL
                    .iter()
                    .find(|c| c.action().as_any().type_id() == command.as_any().type_id())
                    .and_then(|c| c.shortcut())
                {
                    let expected =
                        Keystroke::parse_with_os(shortcut, OperatingSystem::Mac)?.modifiers;
                    let actual = action.keyEquivalentModifierMask();
                    ensure!(
                        !key.is_empty()
                            && actual.contains(NSEventModifierFlags::Command) == expected.platform
                            && actual.contains(NSEventModifierFlags::Control) == expected.control
                            && actual.contains(NSEventModifierFlags::Shift) == expected.shift
                            && actual.contains(NSEventModifierFlags::Option) == expected.alt,
                        "Unexpected native shortcut for {name}, expected {shortcut}"
                    );
                }
                if name == Command::Compile.label() {
                    ensure!(key == "\r", "Recompile should show the Return key");
                }
                ensure!(
                    key.chars().count() <= 1,
                    "AppKit requires a single key for {name}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Command, menus};
    use gpui::{Keystroke, MenuItem, OperatingSystem};
    use std::collections::HashSet;

    #[test]
    fn every_command_has_one_menu_entry_on_each_desktop() {
        for mac in [true, false] {
            let menus = menus(mac);
            let names: Vec<_> = menus.iter().map(|menu| menu.name.as_ref()).collect();
            let common = ["File", "Edit", "View", "Insert", "Tools", "Window", "Help"];
            assert_eq!(&names[usize::from(mac)..], common);
            if mac {
                assert_eq!(names[0], "Prism");
            }

            let mut actions = HashSet::new();
            for menu in menus {
                let mut separator = true;
                for item in menu.items {
                    match item {
                        MenuItem::Action { action, name, .. } => {
                            assert!(actions.insert(action.as_any().type_id()), "Repeated {name}");
                            separator = false;
                        }
                        MenuItem::Separator => {
                            assert!(!separator, "Empty section in {}", menu.name);
                            separator = true;
                        }
                        _ => panic!("The window menu bar only supports actions and separators"),
                    }
                }
                assert!(!separator, "Trailing separator in {}", menu.name);
            }
            for cmd in Command::ALL {
                assert!(
                    actions.contains(&cmd.action().as_any().type_id()),
                    "{cmd:?}"
                );
            }
        }
    }

    #[test]
    fn command_shortcuts_are_distinct_and_use_the_platform_modifier() {
        for os in [
            OperatingSystem::Mac,
            OperatingSystem::Windows,
            OperatingSystem::Linux,
        ] {
            let mut keys = HashSet::new();
            for cmd in Command::ALL {
                let Some(shortcut) = cmd.shortcut() else {
                    continue;
                };
                let key = Keystroke::parse_with_os(shortcut, os).unwrap();
                if shortcut.starts_with("secondary-") {
                    assert_eq!(key.modifiers.platform, os == OperatingSystem::Mac);
                    assert_eq!(key.modifiers.control, os != OperatingSystem::Mac);
                }
                assert!(keys.insert(key), "Repeated shortcut {shortcut}");
            }
        }
    }
}
