#[cfg(feature = "visual-tests")]
mod exercise;
mod gallery;
mod import;
mod setup;

use super::{
    project::{self, CATEGORIES, TEMPLATES, Template},
    storage::{Settings, Store},
    ui::*,
};
use gpui::{prelude::*, *};
use gpui_component::input::{InputEvent, InputState, Textarea, TextareaState};
use gpui_component::scroll::ScrollableElement;
use std::{path::PathBuf, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Home,
    Gallery,
    Open,
    GitHub,
}

const DEFAULT_SIZE: (f32, f32) = (1200., 800.);
const MIN_SIZE: (f32, f32) = (800., 560.);

pub(super) fn minimum_size() -> Size<Pixels> {
    size(px(MIN_SIZE.0), px(MIN_SIZE.1 + crate::menus::height()))
}

pub(super) fn initial_size(cx: &App) -> (f32, f32) {
    #[cfg(feature = "visual-tests")]
    if std::env::var_os("PRISM_SCREENSHOT").is_some() {
        return match scene().as_str() {
            "picker-small" | "gallery-small" | "preview-small" => MIN_SIZE,
            "picker-wide" | "gallery-wide" => (1440., 900.),
            _ => DEFAULT_SIZE,
        };
    }
    let Some(display) = cx.primary_display() else {
        return DEFAULT_SIZE;
    };
    let bounds = display.visible_bounds().size;
    (
        (f32::from(bounds.width) - 48.).clamp(MIN_SIZE.0, DEFAULT_SIZE.0),
        (f32::from(bounds.height) - crate::menus::height() - 76.).clamp(MIN_SIZE.1, DEFAULT_SIZE.1),
    )
}

pub struct Picker {
    store: Store,
    settings: Settings,
    focus: FocusHandle,
    step: Step,
    recent: Vec<PathBuf>,
    recent_query: Entity<InputState>,
    folder: PathBuf,
    query: Entity<InputState>,
    github: import::Import,
    category: Option<&'static str>,
    gallery_scroll: ScrollHandle,
    recent_scroll: ScrollHandle,
    setup: Option<setup::Setup>,
    thumbnails: Vec<Option<crate::pdf::PreviewPage>>,
    logo: Arc<Image>,
    error: Option<String>,
    checking: bool,
    version_error: Option<String>,
}

impl Picker {
    pub(crate) fn can_restart(&self) -> bool {
        !self.github.cloning && self.setup.is_none()
    }

    pub fn new(
        store: Store,
        settings: Settings,
        new_project: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        crate::updates::track_picker(cx.weak_entity(), cx);
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        let folder = store
            .get::<Option<PathBuf>>("last_folder")
            .unwrap_or_else(|| {
                dirs::document_dir()
                    .unwrap_or_else(|| store.home.clone())
                    .join("Prism")
            });
        let query = cx.new(|cx: &mut Context<InputState>| {
            let hint = || {
                tr!(
                    "input.templates",
                    shortcut = crate::runtime::shortcut_label("K")
                )
            };
            cx.observe_global_in::<crate::i18n::Language>(w, move |state, w, cx| {
                state.set_placeholder(hint(), w, cx);
            })
            .detach();
            InputState::new(w, cx).placeholder(hint())
        });
        let recent_query = cx.new(|cx| localized_input("picker.search_projects", w, cx));
        cx.subscribe_in(&query, w, |v, _, event: &InputEvent, w, cx| match event {
            InputEvent::Change => {
                v.gallery_scroll.set_offset(point(px(0.), px(0.)));
                cx.notify()
            }
            InputEvent::PressEnter { .. } if v.step == Step::Gallery && v.setup.is_none() => {
                if let Some(first) = v.gallery_results(cx).first() {
                    v.begin_setup(first.map(|i| &TEMPLATES[i]), w, cx);
                }
            }
            _ => {}
        })
        .detach();
        cx.subscribe_in(
            &recent_query,
            w,
            |v, _, event: &InputEvent, w, cx| match event {
                InputEvent::Change => {
                    v.recent_scroll.set_offset(point(px(0.), px(0.)));
                    v.error = None;
                    cx.notify()
                }
                InputEvent::PressEnter { .. }
                    if matches!(v.step, Step::Home | Step::Open) && v.setup.is_none() =>
                {
                    let first = v.recent_results(cx).next().map(|(_, path)| path.clone());
                    if let Some(path) = first {
                        v.launch(path, None, w, cx);
                    }
                }
                _ => {}
            },
        )
        .detach();
        cx.observe_window_appearance(w, |v, w, cx| {
            Palette::for_theme(&v.settings.theme, w).apply(w, cx);
            cx.notify()
        })
        .detach();
        cx.observe_global_in::<crate::workspace::settings::SettingsUpdate>(w, |v, w, cx| {
            let settings = &cx
                .global::<crate::workspace::settings::SettingsUpdate>()
                .values;
            let language_changed = v.settings.language != settings.language;
            let theme_changed = v.settings.theme != settings.theme;
            let account_changed = v.settings.github_user != settings.github_user;
            v.settings.clone_from(settings);
            if account_changed {
                v.refresh_repositories(w, cx);
            }
            if theme_changed {
                Palette::for_theme(&v.settings.theme, w).apply(w, cx);
            }
            if theme_changed || language_changed {
                cx.notify()
            }
        })
        .detach();
        // Use the same Logitropic symbol and square background as the Prism app icon.
        let logo = include_str!("../assets/logitropic.svg").replace("0 0 500 120", "12 25 116 116");
        let mut this = Self {
            recent: store.get("recent"),
            settings,
            store,
            step: if new_project {
                Step::Gallery
            } else {
                Step::Home
            },
            focus,
            folder,
            recent_query,
            query,
            github: import::Import::new(w, cx),
            category: None,
            gallery_scroll: ScrollHandle::new(),
            recent_scroll: ScrollHandle::new(),
            setup: None,
            thumbnails: vec![],
            error: None,
            checking: false,
            version_error: None,
            logo: Arc::new(Image::from_bytes(ImageFormat::Svg, logo.into_bytes())),
        };
        #[cfg(feature = "visual-tests")]
        this.prepare_scene(w, cx);
        let _ = this.logo.clone().get_render_image(w, cx);
        this.check_installation(false, cx);
        cx.spawn(async move |this, cx| {
            let thumbs = cx
                .background_spawn(async {
                    TEMPLATES
                        .iter()
                        .map(|t| crate::pdf::preview_page(t.preview, 0, 400).ok())
                        .collect()
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.thumbnails = thumbs;
                cx.notify()
            });
        })
        .detach();
        #[cfg(feature = "visual-tests")]
        if scene() == "exercise" && !new_project {
            let sandbox = crate::exercise::sandbox().expect("No GUI sandbox");
            this.folder = sandbox.join("projects");
            cx.spawn_in(w, async move |this, cx| {
                let mut driver = crate::exercise::Driver::new(this, cx);
                if let Err(e) = Self::exercise(&mut driver).await {
                    driver.finish(Err(e))
                }
            })
            .detach();
        }
        this
    }

    fn go(&mut self, step: Step, w: &mut Window, cx: &mut Context<Self>) {
        if self.github.cloning {
            return;
        }
        self.close_setup(w);
        self.error = None;
        self.step = step;
        if step == Step::GitHub {
            self.refresh_repositories(w, cx);
        }
        self.focus.focus(w, cx);
        cx.notify();
    }

    fn launch(
        &mut self,
        root: PathBuf,
        prompt: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !root.is_dir() {
            self.error = Some(tr!("picker.unavailable").into());
            cx.notify();
            return;
        }
        super::open(self.store.clone(), super::Start::Project(root, prompt), cx);
        w.remove_window()
    }
    fn choose_path(&self, folder: bool, w: &Window, cx: &Context<Self>) {
        paths(folder, false, w, cx, move |v, paths, w, cx| {
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            if folder {
                v.launch(path, None, w, cx)
            } else if path.is_file() {
                super::open(v.store.clone(), super::Start::Project(path, None), cx);
                w.remove_window();
            }
        })
    }
    fn check_installation(&mut self, full: bool, cx: &mut Context<Self>) {
        if self.checking {
            return;
        }
        self.checking = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    if full {
                        crate::runtime::self_check()
                    } else {
                        crate::runtime::check_versions()
                    }
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.checking = false;
                v.version_error = result.err().map(|e| format!("{e:#}"));
                cx.notify()
            });
        })
        .detach();
    }

    fn version_badge(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let (symbol, message) = if self.checking {
            ("loader", tr!("picker.checking"))
        } else if self.version_error.is_some() {
            ("refresh-cw", tr!("common.retry"))
        } else {
            ("circle-check", tr!("picker.tools_ready"))
        };
        let help = self
            .version_error
            .clone()
            .unwrap_or_else(|| tr!("picker.install_note").into());
        let version = concat!("v", env!("CARGO_PKG_VERSION"));
        let color = match symbol {
            "circle-check" => p.success,
            "refresh-cw" => p.danger,
            _ => p.muted,
        };
        col()
            .gap(px(2.))
            .text_color(p.muted)
            .child(label(version, 12., 16.))
            .child(
                row()
                    .id("version")
                    .role(Role::Button)
                    .aria_label(format!("{version} · {message}"))
                    .tab_index(0)
                    .min_h(px(24.))
                    .gap(px(5.))
                    .cursor_pointer()
                    .text_color(color)
                    .hover(|s| s.underline())
                    .focus_visible(|s| s.underline())
                    .child(icon(symbol, 14.))
                    .child(label(message, 12., 16.).flex_1().whitespace_normal())
                    .tooltip(tip(help))
                    .on_click(cx.listener(|v, _, _, cx| v.check_installation(true, cx))),
            )
    }

    fn on_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &e.keystroke;
        if self.setup.is_some() {
            self.setup_key(key, w, cx);
            return;
        }
        if self.github.cloning {
            return;
        }
        let search = match self.step {
            Step::Home | Step::Open if !self.recent.is_empty() => Some(&self.recent_query),
            Step::Gallery => Some(&self.query),
            Step::GitHub => {
                Some(&self.github.query).filter(|_| self.settings.github_user.is_some())
            }
            _ => None,
        };
        match key.key.as_str() {
            "escape" => {
                if let Some(field) = search.filter(|f| f.read(cx).focus_handle(cx).is_focused(w)) {
                    field.update(cx, |q, cx| q.set_value("", w, cx));
                    self.focus.focus(w, cx);
                } else {
                    self.go(Step::Home, w, cx)
                }
            }
            "k" if key.modifiers.platform || key.modifiers.control => {
                self.go(Step::Gallery, w, cx);
                self.query.update(cx, |q, cx| q.focus(w, cx));
            }
            "f" if key.modifiers.platform || key.modifiers.control => {
                if let Some(field) = search {
                    field.update(cx, |q, cx| q.focus(w, cx));
                } else {
                    return;
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for Picker {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_theme(&self.settings.theme, w);
        let layout = gallery::Layout::new(w);
        let body = match self.step {
            Step::Home => self.home(&layout, p, cx),
            Step::Open => self.open_panel(&layout, p, cx),
            Step::Gallery => self.gallery(&layout, p, cx),
            Step::GitHub => self.import_panel(&layout, p, cx),
        };
        col()
            .relative()
            .size_full()
            .bg(p.code)
            .font_family(FONT)
            .text_color(p.text)
            .text_size(px(14.))
            .line_height(px(20.))
            .track_focus(&self.focus)
            .on_action(|_: &super::CloseWindow, w, _| w.remove_window())
            .on_action(cx.listener(|v, _: &super::ShowSettings, w, cx| {
                crate::workspace::settings::open_from_picker(v.store.clone(), w, cx)
            }))
            .on_action(
                cx.listener(|s, _: &crate::menus::NewProject, w, cx| s.go(Step::Gallery, w, cx)),
            )
            .on_action(cx.listener(|s, _: &crate::menus::OpenFolder, w, cx| {
                if !s.github.cloning {
                    s.choose_path(true, w, cx);
                }
            }))
            .on_action(cx.listener(|s, _: &crate::menus::OpenDocument, w, cx| {
                if !s.github.cloning {
                    s.choose_path(false, w, cx);
                }
            }))
            .map(|root| crate::menus::window(root, p, w, cx))
            .on_key_down(cx.listener(Self::on_key))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, w, cx| {
                if let Some(setup) = &mut s.setup {
                    setup.attach(paths.0.to_vec());
                    s.error = None;
                    cx.notify()
                } else if !s.github.cloning
                    && let Some(path) = paths.0.first().filter(|p| p.is_dir())
                {
                    s.launch(path.clone(), None, w, cx)
                }
            }))
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.sidebar(&layout, p, cx))
                    .child(col().flex_1().h_full().child(body)),
            )
            .child(
                drag_area()
                    .absolute()
                    .top(px(crate::menus::height()))
                    .w_full()
                    .h(px(36.)),
            )
            .children(crate::updates::notice(p, cx))
            .when_some(self.setup.as_ref(), |d, setup| {
                d.child(self.creation_dialog(setup, p, w, cx))
            })
            .when_some(
                self.error.clone().filter(|_| self.setup.is_none()),
                |s, err| {
                    s.child(
                        row()
                            .id("picker-error")
                            .absolute()
                            .bottom(px(14.))
                            .left(px(20.))
                            .right(px(20.))
                            .rounded(px(10.))
                            .px(px(12.))
                            .py(px(4.))
                            .bg(p.card)
                            .shadow_md()
                            .gap(px(10.))
                            .child(icon("circle-alert", 16.).text_color(p.danger))
                            .child(label(err, 13., 18.).flex_1().whitespace_normal())
                            .child(
                                icon_btn("clear-error", "x", p)
                                    .tooltip(tr!("common.close"))
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.error = None;
                                        cx.notify()
                                    })),
                            ),
                    )
                },
            )
    }
}
