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
                match self { $(Self::$id => $label),* }
            }

            pub fn action(self) -> &'static dyn Action {
                match self { $(Self::$id => &$id),* }
            }

            fn item(self) -> MenuItem {
                match self { $(Self::$id => MenuItem::action($label, $id)),* }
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
    Compile => "Recompile", "secondary-enter";
    CancelBuild => "Cancel Compilation";
    Draft => "Toggle Draft Preview";
    ExportPdf => "Export Final PDF…";
    ProjectSearch => "Project Search…", "secondary-shift-f";
    ShowSettings => "Settings…", "secondary-,";
    OpenFile => "Open File by Name…", "secondary-p";
    Find => "Find in File…", "secondary-f";
    Replace => "Find and Replace…", "secondary-alt-f";
    Save => "Save All", "secondary-s";
    Format => "Format LaTeX", "secondary-shift-i";
    Comment => "Toggle Comment", "secondary-/";
    Log => "Problems and Compilation Log";
    NextProblem => "Next Problem", "f8";
    PreviousProblem => "Previous Problem", "shift-f8";
    Metrics => "Project Info";
    Mcp => "Manage MCP Access…";
    CitationHealth => "Citation Health";
    History => "Version History";
    Pdf => "PDF Preview";
    DebugInfo => "Debug Information…", "secondary-shift-d";
    PaletteSearch => "Command Palette…", "secondary-shift-p";
    NewFile => "New File…";
    NewFolder => "New Folder…";
    ImportFiles => "Import Files…";
    CloseTab => "Close Tab";
    Files => "Files";
    Chats => "Chats";
    Outline => "Toggle Outline";
    Timeline => "Toggle Timeline";
    CreateEntry => "Create Local History Entry…";
    FindEntry => "Find Entry to Restore…";
    NewChat => "New Chat";
    FullChat => "Open Full Chat";
    FocusEditor => "Focus Editor";
    FocusChat => "Focus Chat";
    NotePreview => "Toggle Markdown Preview";
    ConvertNote => "Convert Markdown to LaTeX…";
    Git => "Git";
    Discussion => "Comment on Selection…";
    ZoomIn => "Zoom In", "secondary-=";
    ZoomOut => "Zoom Out", "secondary--";
    ResetZoom => "Reset Zoom", "secondary-0";
    Fold => "Fold", "secondary-alt-[";
    Unfold => "Unfold", "secondary-alt-]";
    Definition => "Go to Definition", "f12";
    Rename => "Rename Symbol…", "f2";
    RevertRename => "Revert Last Rename…";
    Bold => "Bold", "secondary-b";
    Italic => "Italic", "secondary-i";
    Code => "Code";
    Section => "Section";
    Subsection => "Subsection";
    ListItem => "List Item";
    InlineMath => "Inline Math";
    DisplayMath => "Display Math";
    Symbols => "Math Symbols…", "secondary-shift-l";
    Table => "Table…";
    EditTable => "Edit Table…";
    PasteSheet => "Paste Spreadsheet…";
    Figure => "Figure…";
    Equation => "Inline Equation…";
    DisplayEquation => "Display Equation…";
    InsertCitation => "Citation";
    Citation => "Find Reference…", "secondary-shift-c";
    Doi => "Import from DOI…";
    ShowInPdf => "Show in PDF";
    Capture => "Capture PDF Region";
}

fn menus(mac: bool) -> Vec<Menu> {
    use Command as C;
    let mut menus = Vec::new();
    if mac {
        menus.push(Menu::new("Prism").items([
            MenuItem::action("About Prism", About),
            C::ShowSettings.item(),
            MenuItem::Separator,
            MenuItem::action("Hide Prism", HidePrism),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::Separator,
            MenuItem::action("Quit Prism", Quit),
        ]));
    }
    let mut file = vec![
        MenuItem::action("New Window", NewWindow),
        MenuItem::action("New Project…", NewProject),
        MenuItem::action("Open File…", OpenDocument),
        MenuItem::action("Open Folder…", OpenFolder),
        MenuItem::Separator,
        C::NewFile.item(),
        C::NewFolder.item(),
        C::ImportFiles.item(),
        C::OpenFile.item(),
        MenuItem::Separator,
        C::Save.item(),
        C::ExportPdf.item(),
        C::CloseTab.item(),
        MenuItem::action("Close Window", CloseWindow),
    ];
    if !mac {
        file.extend([
            MenuItem::Separator,
            C::ShowSettings.item(),
            MenuItem::action("Exit Prism", Quit),
        ]);
    }
    menus.extend([
        Menu::new("File").items(file),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", input::Undo, OsAction::Undo),
            MenuItem::os_action("Redo", input::Redo, OsAction::Redo),
            MenuItem::Separator,
            MenuItem::os_action("Cut", input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", input::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", input::Paste, OsAction::Paste),
            MenuItem::os_action("Select All", input::SelectAll, OsAction::SelectAll),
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
        Menu::new("View").items([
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
            C::ShowInPdf.item(),
            MenuItem::Separator,
            C::Fold.item(),
            C::Unfold.item(),
            MenuItem::Separator,
            C::ZoomIn.item(),
            C::ZoomOut.item(),
            C::ResetZoom.item(),
            MenuItem::action("Toggle Full Screen", FullScreen),
        ]),
        Menu::new("Insert").items([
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
        Menu::new("Tools").items([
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
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom Window", ZoomWindow),
        ]),
    ]);
    let mut help = vec![C::DebugInfo.item()];
    if !mac {
        help.extend([MenuItem::Separator, MenuItem::action("About Prism", About)]);
    }
    menus.push(Menu::new("Help").items(help));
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
    cx.set_menus(menus(!bar::visible()));
    if bar::visible() {
        bar::init(cx);
    }
    #[cfg(target_os = "macos")]
    set_return_equivalent();
}

// GPUI 0.3 passes the literal string "enter" through to AppKit. NSMenuItem
// needs a carriage return for the Return key. Keep GPUI's modifier mask.
#[cfg(target_os = "macos")]
fn set_return_equivalent() {
    use objc2_foundation::NSString;
    if let Some(mtm) = objc2::MainThreadMarker::new()
        && let Some(menu) = objc2_app_kit::NSApp(mtm).mainMenu()
        && let Some(tools) = menu
            .itemWithTitle(&NSString::from_str("Tools"))
            .and_then(|m| m.submenu())
        && let Some(item) = tools.itemWithTitle(&NSString::from_str(Command::Compile.label()))
        && item.keyEquivalent().to_string() == "enter"
    {
        item.setKeyEquivalent(&NSString::from_str("\r"));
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
        .on_action(|_: &About, w, cx| {
            let _response = w.prompt(
                PromptLevel::Info,
                concat!("Prism ", env!("CARGO_PKG_VERSION")),
                Some("A native LaTeX writing workspace by Logitropic."),
                &["OK"],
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
