//! A regular GPUI window with an AppKit title bar and its own focus tree.
use super::*;
use gpui_component::Root;

#[derive(Clone)]
pub(super) struct ProjectTarget {
    pub root: PathBuf,
    pub window: AnyWindowHandle,
    pub view: WeakEntity<Workspace>,
}

#[derive(Default)]
struct Request {
    project: Option<ProjectTarget>,
    destination: Option<Destination>,
    message: Option<String>,
}

#[derive(Default)]
struct Registry {
    open: Option<(AnyWindowHandle, WeakEntity<SettingsWindow>)>,
    pending: Option<Request>,
    nav: Navigation,
}
impl Global for Registry {}

pub(crate) fn current(cx: &App) -> Option<(AnyWindowHandle, WeakEntity<SettingsWindow>)> {
    let (handle, view) = cx.try_global::<Registry>()?.open.as_ref()?;
    view.upgrade().map(|_| (*handle, view.clone()))
}

pub(crate) fn is_open_for(window: AnyWindowHandle, cx: &App) -> bool {
    current(cx).is_some_and(|(_, view)| {
        view.read_with(cx, |settings, _| {
            settings
                .project
                .as_ref()
                .is_some_and(|project| project.window == window)
        })
        .unwrap_or(false)
    })
}

pub(crate) fn open_from_picker(store: Store, w: &mut Window, cx: &mut App) {
    show(store, Request::default(), w, cx)
}

pub(crate) fn open_github(store: Store, w: &mut Window, cx: &mut App) {
    show(
        store,
        Request {
            destination: Some(Destination::Service(Service::GitHub)),
            ..Default::default()
        },
        w,
        cx,
    );
}

impl Workspace {
    pub(in crate::workspace) fn open_provider_settings(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let destination = match self.settings.provider {
            Provider::ChatGPT => Destination::Service(Service::ChatGpt),
            // A fresh profile has no provider choice yet.
            Provider::Compatible if self.settings.model.is_empty() => {
                Destination::Group(Group::Providers)
            }
            Provider::Compatible => Destination::Service(Service::Api),
        };
        self.open_settings(Some(destination), w, cx);
    }

    pub(in crate::workspace) fn open_github_settings(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(Some(Destination::Service(Service::GitHub)), w, cx);
    }

    pub(in crate::workspace) fn open_compiler_settings(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(Some(Destination::Group(Group::Compilation)), w, cx);
    }

    pub(in crate::workspace) fn open_history_settings(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(Some(Destination::Group(Group::History)), w, cx);
    }

    pub(crate) fn open_settings(
        &mut self,
        destination: Option<Destination>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let request = Request {
            project: Some(ProjectTarget {
                root: self.root.clone(),
                window: w.window_handle(),
                view: cx.weak_entity(),
            }),
            destination,
            message: self.settings_error.take(),
        };
        show(self.store.clone(), request, w, cx);
        cx.notify();
    }
}

fn show(store: Store, request: Request, parent: &mut Window, cx: &mut App) {
    let testing = cfg!(feature = "visual-tests") && std::env::var_os("PRISM_SCREENSHOT").is_some();
    if let Some((handle, view)) = current(cx)
        && handle
            .update(cx, |_, w, cx| {
                let _ = view.update(cx, |s, cx| s.receive(&request, w, cx));
                if !testing {
                    w.activate_window();
                }
            })
            .is_ok()
    {
        return;
    }

    // AppKit window creation is asynchronous. Merge repeated requests while
    // the first window is opening so a double click cannot open a second one.
    let registry = cx.default_global::<Registry>();
    if let Some(pending) = &mut registry.pending {
        pending.project = request.project;
        pending.destination = request.destination.or(pending.destination);
        if request.message.is_some() {
            pending.message = request.message;
        }
        return;
    }
    registry.pending = Some(request);
    let display = parent.display(cx);
    let display_id = display.as_ref().map(|d| d.id());
    let mut dimensions = size(px(1000.), px(696. + crate::menus::height()));
    if !testing && let Some(display) = display {
        let available = display.visible_bounds().size;
        dimensions.width = dimensions
            .width
            .min((available.width - px(48.)).max(px(792.)));
        dimensions.height = dimensions
            .height
            .min((available.height - px(76.)).max(px(520.)));
    }
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(tr!("settings.title").into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        window_bounds: Some(WindowBounds::centered(display_id, dimensions, cx)),
        window_min_size: Some(size(px(792.), px(520.))),
        display_id,
        app_id: Some("com.logitropic.prism".into()),
        use_display_p3: false,
        focus: !testing,
        show: !testing,
        ..Default::default()
    };

    let task = cx.open_window(options, move |w, cx| {
        let request = cx
            .default_global::<Registry>()
            .pending
            .take()
            .unwrap_or_default();
        let view = cx.new(|cx| SettingsWindow::new(store, request, w, cx));
        cx.default_global::<Registry>().open = Some((w.window_handle(), view.downgrade()));
        let root = cx.new(|cx| Root::new(view, w, cx));
        #[cfg(feature = "visual-tests")]
        if settings_scene().is_some() {
            capture(w, cx);
        }
        root
    });
    cx.spawn(async move |cx| {
        if let Err(error) = task.await {
            cx.update(|cx| {
                let pending = cx.default_global::<Registry>().pending.take();
                let message = tr!("settings.window_error", error = format!("{error:#}"));
                if let Some(target) = pending.and_then(|r| r.project) {
                    let _ = target.view.update(cx, |s, cx| s.error(message, cx));
                } else {
                    eprintln!("{message}");
                }
            });
        }
    })
    .detach();
}

#[cfg(feature = "visual-tests")]
pub(crate) fn settings_scene() -> Option<Destination> {
    match scene().as_str() {
        "settings" => Some(Destination::Page(Page::General)),
        "editor-settings" => Some(Destination::Page(Page::Editor)),
        "pdf-settings" => Some(Destination::Page(Page::Compilation)),
        "files-settings" => Some(Destination::Page(Page::Files)),
        "integrations" | "agent-settings" => Some(Destination::Page(Page::Integrations)),
        _ => None,
    }
}

pub(crate) struct SettingsWindow {
    pub(in crate::workspace) settings: Settings,
    pub(super) store: Store,
    pub(in crate::workspace) prefs: Preferences,
    pub(super) project: Option<ProjectTarget>,
    pub(super) nav: Navigation,
    #[cfg(feature = "visual-tests")]
    pub(super) targets: super::exercise::Targets,
    pub(super) search: Entity<InputState>,
    pub(super) results_scroll: ScrollHandle,
    pub(super) detail_scroll: ScrollHandle,
    pub(super) menu: Option<(&'static str, Point<Pixels>)>,
    pub(super) focus: FocusHandle,
    _shortcuts: Subscription,
}

impl SettingsWindow {
    fn new(store: Store, request: Request, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut settings: Settings = store.get("preferences");
        zotero::expire_session(&mut settings);
        // A project has already upgraded (or detached) its legacy profile.
        // Opening preferences must not independently re-read that credential.
        let standalone = request.project.is_none()
            && cx
                .try_global::<crate::OpenProjects>()
                .is_none_or(|projects| {
                    projects
                        .ready
                        .values()
                        .all(|(_, view)| view.upgrade().is_none())
                });
        let mut prefs = Preferences::new(&settings, w, cx);
        let nav = std::mem::take(&mut cx.default_global::<Registry>().nav);
        cx.on_release(|view, cx| {
            cx.default_global::<Registry>().nav = std::mem::take(&mut view.nav);
        })
        .detach();
        let search = input("settings.search", w, cx);
        cx.subscribe(&search, |s, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                s.results_scroll.set_offset(Point::default());
                s.menu = None;
                cx.notify();
            }
        })
        .detach();
        if standalone && let Err(e) = auth::upgrade_account(&store, &mut settings) {
            prefs.begin_status(Service::ChatGpt);
            prefs.fail(tr!("settings.plan_error", error = format!("{e:#}")));
        }
        prefs.confirm_login = settings.provider == Provider::ChatGPT
            && settings.chatgpt_account.is_some()
            && !settings.chatgpt_seen;
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        Palette::for_theme(&settings.theme, w).apply(w, cx);
        cx.observe_global_in::<SettingsUpdate>(w, Self::sync_settings)
            .detach();
        cx.observe_global_in::<Language>(w, |s, w, cx| {
            w.set_window_title(tr!("settings.title"));
            s.prefs.theme_select.update(cx, |_, cx| cx.notify());
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(w, |s, w, cx| {
            s.p(w).apply(w, cx);
            cx.notify();
        })
        .detach();
        let handle = w.window_handle();
        let view = cx.weak_entity();
        let shortcuts = cx.intercept_keystrokes(move |event, w, cx| {
            if w.window_handle() != handle
                || w.has_active_prompt()
                || crate::menus::is_focused(event)
                || event.input_preference == InputPreference::CharacterInput
            {
                return;
            }
            let key = event.keystroke.key.as_str();
            let _ = view.update(cx, |s, cx| {
                if s.prefs.confirm_login && matches!(key, "escape" | "enter") {
                    s.finish_welcome(cx);
                } else if key == "escape" {
                    let select = s.prefs.theme_select.read(cx).focus_handle(cx);
                    let language = s.prefs.language_select.read(cx).focus_handle(cx);
                    if (select.is_focused(w) && !s.prefs.theme_focus.is_focused(w))
                        || (language.is_focused(w) && !s.prefs.language_focus.is_focused(w))
                    {
                        return;
                    }
                    if s.menu.take().is_some() || s.clear_search(w, cx) {
                        cx.notify();
                    } else if s.nav.detail.is_some() {
                        s.navigate(Destination::Page(Page::Integrations), w, cx);
                    } else {
                        w.remove_window();
                    }
                } else {
                    return;
                }
                cx.stop_propagation();
            });
        });
        let mut view = Self {
            settings,
            store,
            prefs,
            project: None,
            nav,
            #[cfg(feature = "visual-tests")]
            targets: Default::default(),
            search,
            results_scroll: ScrollHandle::new(),
            detail_scroll: ScrollHandle::new(),
            menu: None,
            focus,
            _shortcuts: shortcuts,
        };
        view.receive(&request, w, cx);
        view
    }

    fn receive(&mut self, request: &Request, w: &mut Window, cx: &mut Context<Self>) {
        if self.project.as_ref().map(|v| v.window) != request.project.as_ref().map(|v| v.window) {
            // Discard pending results before switching projects.
            if self.prefs.zotero_request && self.prefs.busy {
                self.prefs.cancel.store(true, Ordering::Relaxed);
                self.prefs.cancel = Default::default();
                self.prefs.busy = false;
                self.prefs.status = tr!("settings.cancelled_sync").into();
            }
            self.project = request.project.clone();
        }
        if let Some(message) = &request.message
            && !self.prefs.busy
        {
            self.prefs.begin_status(Service::ChatGpt);
            self.prefs.fail(message.clone());
        }
        if let Some(destination) = request.destination {
            self.navigate(destination, w, cx);
        }
        cx.notify();
    }

    pub(super) fn p(&self, w: &Window) -> Palette {
        Palette::for_theme(&self.settings.theme, w)
    }

    pub(super) fn menu(&mut self, key: &'static str, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu = (!self.menu.is_some_and(|(name, _)| name == key)).then_some((key, at));
        cx.notify();
    }

    fn dropdown(
        &self,
        key: &'static str,
        at: Point<Pixels>,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let menu = col()
            .occlude()
            .rounded(px(6.))
            .bg(p.card)
            .text_color(p.text)
            .border_1()
            .border_color(p.border)
            .p(px(5.))
            .shadow(panel_shadows().to_vec())
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                s.menu = None;
                cx.notify();
            }));
        let (menu, count, width) = self.setting_options(menu, key, p, cx);
        dialog::position_menu(menu, count, width, at, w)
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p(w);
        let mut root = col()
            .relative()
            .size_full()
            .bg(p.app)
            .font_family(FONT)
            .text_color(p.text)
            .text_size(px(14.))
            .line_height(px(20.))
            .track_focus(&self.focus)
            .on_action(|_: &crate::CloseWindow, w, _| w.remove_window())
            .on_action(|_: &crate::ShowSettings, _, _| {})
            .on_action(cx.listener(Self::find_settings))
            .map(|root| crate::menus::window(root, p, w, cx))
            .child(self.render_settings(p, w, cx))
            .children(crate::updates::notice(p, cx));
        if let Some((key, at)) = self.menu {
            root = root.child(self.dropdown(key, at, p, w, cx));
        }
        if self.prefs.confirm_login {
            root = root.child(self.plan_welcome(p, cx));
        }
        root
    }
}
