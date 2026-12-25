mod agent;
mod auth;
mod bibliography;
mod compiler;
mod conversation;
#[cfg(feature = "visual-tests")]
mod exercise;
mod history;
mod latex;
mod mcp;
mod net;
mod pdf;
mod picker;
mod project;
mod reader;
mod references;
mod review;
mod runtime;
mod spelling;
mod storage;
mod synctex;
mod table;
mod ui;
mod vcs;
mod workspace;
mod zotero;
use gpui::{prelude::*, *};
use gpui_component::Root;
use std::{borrow::Cow, path::PathBuf};
use storage::{Settings, Store};
use ui::*;

actions!(prism, [Quit, NewWindow, CloseWindow, ShowSettings]);
fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--mcp")) {
        if mcp::bridge().is_err() {
            eprintln!(
                "Prism MCP session unavailable. Enable access in the project window and copy the new client configuration."
            );
            std::process::exit(1);
        }
        return;
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--self-check")) {
        if let Err(error) = runtime::self_check() {
            eprintln!("Prism self-check: {error:#}");
            std::process::exit(1)
        }
        return;
    }
    let app = gpui_platform::application().with_assets(gpui_kit_assets::AllAssets);
    let store = Store::open().expect("Prism storage unavailable");
    let (sender, urls) = async_channel::unbounded();
    app.on_open_urls(move |batch| {
        let _ = sender.try_send(batch);
    });
    let reopen = store.clone();
    app.on_reopen(move |cx| {
        if cx.windows().is_empty() {
            open(reopen.clone(), None, cx)
        }
    });
    app.run(move |cx| {
        cx.text_system()
            .add_fonts(vec![
                Cow::Borrowed(include_bytes!("../assets/fonts/geist-300.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/geist-400.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/geist-500.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/geist-600.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/geist-700.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/inter.ttf").as_slice()),
            ])
            .expect("Unable to load embedded fonts");
        gpui_component::init(cx);
        let new_store = store.clone();
        cx.on_action(|_: &Quit, cx| cx.quit())
            .on_action(move |_: &NewWindow, cx| open(new_store.clone(), None, cx));
        cx.bind_keys([
            KeyBinding::new(runtime::shortcut_static("cmd-q", "ctrl-q"), Quit, None),
            KeyBinding::new(
                runtime::shortcut_static("cmd-shift-n", "ctrl-shift-n"),
                NewWindow,
                None,
            ),
            KeyBinding::new(
                runtime::shortcut_static("cmd-w", "ctrl-w"),
                CloseWindow,
                None,
            ),
            KeyBinding::new(
                runtime::shortcut_static("cmd-,", "ctrl-,"),
                ShowSettings,
                None,
            ),
        ]);
        cx.set_menus([
            Menu {
                disabled: false,
                name: "Prism".into(),
                items: vec![
                    MenuItem::action("Settings…", ShowSettings),
                    MenuItem::separator(),
                    MenuItem::action("Quit Prism", Quit),
                ],
            },
            Menu {
                disabled: false,
                name: "File".into(),
                items: vec![
                    MenuItem::action("New Window", NewWindow),
                    MenuItem::action("Close", CloseWindow),
                ],
            },
            Menu {
                disabled: false,
                name: "Edit".into(),
                items: vec![
                    MenuItem::action("Undo", gpui_component::input::Undo),
                    MenuItem::action("Redo", gpui_component::input::Redo),
                    MenuItem::separator(),
                    MenuItem::action("Cut", gpui_component::input::Cut),
                    MenuItem::action("Copy", gpui_component::input::Copy),
                    MenuItem::action("Paste", gpui_component::input::Paste),
                    MenuItem::action("Select All", gpui_component::input::SelectAll),
                ],
            },
        ]);
        let mut paths = std::env::args_os()
            .skip(1)
            .map(PathBuf::from)
            .filter(|p| p.is_dir() || p.is_file())
            .collect::<Vec<_>>();
        while let Ok(batch) = urls.try_recv() {
            paths.extend(batch.iter().filter_map(|url| finder_path(url)));
        }
        if paths.is_empty() {
            open(store.clone(), None, cx);
        }
        for path in paths {
            open(store.clone(), Some((path, None)), cx);
        }
        cx.spawn(async move |cx| {
            while let Ok(batch) = urls.recv().await {
                cx.update(|cx| {
                    for path in batch.iter().filter_map(|url| finder_path(url)) {
                        open(store.clone(), Some((path, None)), cx);
                    }
                });
            }
        })
        .detach();
        if !(cfg!(feature = "visual-tests") && std::env::var_os("PRISM_SCREENSHOT").is_some()) {
            cx.activate(true);
        }
    })
}
fn finder_path(value: &str) -> Option<PathBuf> {
    let url = url::Url::parse(value).ok()?;
    if url.scheme() != "file" || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    let path = url.to_file_path().ok()?.canonicalize().ok()?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    (path.is_dir() || path.is_file() && matches!(ext.as_str(), "tex" | "ltx" | "bib"))
        .then_some(path)
}

#[derive(Default)]
struct OpenProjects {
    ready: std::collections::HashMap<PathBuf, (AnyWindowHandle, WeakEntity<workspace::Workspace>)>,
    opening: std::collections::HashMap<PathBuf, Vec<PathBuf>>,
}
impl Global for OpenProjects {}

fn open(store: Store, project: Option<(PathBuf, Option<String>)>, cx: &mut App) {
    let mut pending = None;
    if let Some((path, _)) = &project
        && let Ok(path) = path.canonicalize()
    {
        let root = if path.is_dir() {
            path.as_path()
        } else {
            path.parent().unwrap_or(&path)
        };
        let registry = cx.default_global::<OpenProjects>();
        if let Some(queue) = registry.opening.get_mut(root) {
            queue.push(path);
            return;
        }
        let windows = &mut registry.ready;
        windows.retain(|_, (_, view)| view.upgrade().is_some());
        // Preserve unsaved text, selection and the in-progress chat for this project.
        if let Some((handle, view)) = windows.get(root).cloned()
            && let Some(view) = view.upgrade()
            && handle
                .update(cx, |_, w, cx| {
                    view.update(cx, |s, cx| s.open_request(&path, w, cx));
                    if !(cfg!(feature = "visual-tests")
                        && std::env::var_os("PRISM_SCREENSHOT").is_some())
                    {
                        w.activate_window();
                    }
                })
                .is_ok()
        {
            return;
        }
        cx.default_global::<OpenProjects>()
            .opening
            .insert(root.to_owned(), vec![]);
        pending = Some(root.to_owned());
    }
    let (width, height) = if project.is_some() {
        (1400., 900.)
    } else {
        picker::initial_size(&store)
    };
    let mut options = open_options(width, height);
    if project.is_none() {
        options.window_min_size = Some(picker::minimum_size());
    }
    #[cfg(feature = "visual-tests")]
    if std::env::var_os("PRISM_SCREENSHOT").is_some() {
        options.focus = false;
        options.show = false;
    }
    options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
        None,
        size(px(width), px(height)),
        cx,
    )));
    let task = cx.open_window(options, move |w, cx| {
        let settings: Settings = store.get("preferences");
        Palette::for_theme(&settings.theme, w).apply(w, cx);
        let view: AnyView = match project {
            Some((path, prompt)) => {
                let view =
                    cx.new(|cx| workspace::Workspace::new(path, prompt, store, settings, w, cx));
                let key = view.read(cx).directory().to_owned();
                let registry = cx.default_global::<OpenProjects>();
                let queue = registry.opening.remove(&key).unwrap_or_default();
                registry
                    .ready
                    .insert(key, (w.window_handle(), view.downgrade()));
                for path in queue {
                    view.update(cx, |s, cx| s.open_request(&path, w, cx));
                }
                view.into()
            }
            None => cx
                .new(|cx| picker::Picker::new(store, settings, w, cx))
                .into(),
        };
        let root = cx.new(|cx| Root::new(view, w, cx));
        #[cfg(feature = "visual-tests")]
        if workspace::settings::settings_scene().is_none() {
            capture(w, cx);
        }
        root
    });
    cx.spawn(async move |cx| {
        if let Err(e) = task.await {
            if let Some(key) = pending {
                cx.update(|cx| {
                    cx.default_global::<OpenProjects>().opening.remove(&key);
                });
            }
            eprintln!("Could not open a Prism window: {e:#}");
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::finder_path;
    #[test]
    fn finder_urls_are_local_latex_files_or_folders() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let as_url = |p: &std::path::Path| url::Url::from_file_path(p).unwrap().to_string();
        assert_eq!(finder_path(&as_url(&root)), Some(root.clone()));
        for name in [
            "Tóm tắt #1.tex",
            "100% ready.BIB",
            "space file.ltx",
            "aux.log",
        ] {
            let file = root.join(name);
            std::fs::write(&file, "")?;
            assert_eq!(
                finder_path(&as_url(&file)),
                (name != "aux.log").then(|| file.canonicalize().unwrap())
            );
        }
        for invalid in [
            "file://remote/share/x.tex",
            "https://example.org/a.tex",
            "foo.bib",
        ] {
            assert!(finder_path(invalid).is_none());
        }
        Ok(())
    }
}
