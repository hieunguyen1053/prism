mod import;

use super::{
    project::{self, CATEGORIES, REGISTRY},
    storage::{Settings, Store},
    ui::*,
};
use gpui::{prelude::*, *};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::scroll::ScrollableElement;
use std::{path::PathBuf, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Picker,
    Mode,
    GitHub,
    Gallery,
    Blank,
    Preview,
    Details,
}

const PICKER_WIDTH: f32 = 432.;
const PICKER_HEIGHT: f32 = 282.;
const RECENT_ROW: f32 = 52.;
const RECENT_VISIBLE: usize = 4;
const WIZARD: (f32, f32) = (480., 640.);
pub(super) const MODE: (f32, f32) = (PICKER_WIDTH, 402.);

fn recent_height(count: usize) -> f32 {
    RECENT_ROW * count.min(RECENT_VISIBLE) as f32
}

fn picker_size(recents: usize) -> (f32, f32) {
    let history = if recents == 0 {
        0.
    } else {
        32. + 20. + 12. + recent_height(recents)
    };
    (PICKER_WIDTH, PICKER_HEIGHT + history)
}

fn wordmark(dark: bool) -> Arc<Image> {
    let logo = include_str!("../assets/logitropic.svg");
    // The source wordmark uses dark slate for LOGI. Keep both gradients and
    // TROPIC intact, and use a lighter slate on the dark picker background.
    let bytes = if dark {
        logo.replacen("fill=\"#2D3748\"", "fill=\"#E2E8F0\"", 1)
            .into_bytes()
    } else {
        logo.as_bytes().to_vec()
    };
    Arc::new(Image::from_bytes(ImageFormat::Svg, bytes))
}

pub(super) fn minimum_size() -> Size<Pixels> {
    size(px(PICKER_WIDTH), px(PICKER_HEIGHT + crate::menus::height()))
}

pub(super) fn initial_size(store: &Store) -> (f32, f32) {
    #[cfg(feature = "visual-tests")]
    match scene().as_str() {
        "new" => return MODE,
        "gallery" | "blank" | "preview" | "details" => return WIZARD,
        "recent" => return picker_size(5),
        _ => {}
    }
    picker_size(store.get::<Vec<PathBuf>>("recent").len())
}

pub struct Picker {
    store: Store,
    settings: Settings,
    focus: FocusHandle,
    step: Step,
    recent: Vec<PathBuf>,
    folder: PathBuf,
    attachments: Vec<PathBuf>,
    show_refs: bool,
    show_location: bool,
    query: Entity<InputState>,
    github: import::Import,
    name: Entity<InputState>,
    description: Entity<TextareaState>,
    category: Option<usize>,
    selected: usize,
    page: usize,
    preview: Option<(Arc<Image>, usize)>,
    thumbnails: Vec<Option<Arc<Image>>>,
    logo: Arc<Image>,
    logo_dark: Arc<Image>,
    error: Option<String>,
    checking: bool,
    version_error: Option<String>,
    blurred: Option<Arc<RenderImage>>,
}
impl Picker {
    pub fn new(
        store: Store,
        settings: Settings,
        new_project: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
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
        let name = cx.new(|cx| {
            localized_input("input.project_name", w, cx).default_value(project::random_name())
        });
        let description = cx.new(|cx| TextareaState::new(w, cx).rows(4).soft_wrap(true));
        cx.subscribe(&query, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        cx.subscribe(&description, |_, _, _: &InputEvent, cx| cx.notify())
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
            let theme_changed = v.settings.theme != settings.theme;
            let language_changed = v.settings.language != settings.language;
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
        #[cfg_attr(not(feature = "visual-tests"), allow(unused_mut))]
        let mut this = Self {
            recent: store.get("recent"),
            settings,
            store,
            step: if new_project {
                Step::Mode
            } else {
                Step::Picker
            },
            focus,
            folder,
            attachments: vec![],
            show_refs: false,
            show_location: false,
            description,
            query,
            github: import::Import::new(w, cx),
            name,
            category: None,
            selected: 0,
            page: 0,
            preview: None,
            thumbnails: vec![],
            error: None,
            checking: false,
            version_error: None,
            blurred: None,
            logo: wordmark(false),
            logo_dark: wordmark(true),
        };
        #[cfg(feature = "visual-tests")]
        {
            if scene() == "recent" {
                this.recent = [
                    "Paper",
                    "Literature review",
                    "Thesis",
                    "Technical report",
                    "CV",
                ]
                .map(|name| PathBuf::from("~/Documents/Prism").join(name))
                .to_vec();
            }
            if scene() == "picker-dark" {
                this.settings.theme = "Dark".into();
                Palette::for_theme("Dark", w).apply(w, cx);
            }
            this.step = match scene().as_str() {
                "new" => Step::Mode,
                "gallery" => Step::Gallery,
                "preview" => Step::Preview,
                "details" => Step::Details,
                "blank" => Step::Blank,
                _ => this.step,
            };
            if matches!(this.step, Step::Preview | Step::Details) {
                let next = this.step;
                this.step = Step::Gallery;
                this.set_page(0);
                cx.spawn_in(w, async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(220))
                        .await;
                    let _ = this.update_in(cx, |v, w, cx| v.go(next, w, cx));
                })
                .detach();
            }
            if this.step == Step::Blank {
                this.selected = REGISTRY.blank_index();
                this.settings.theme = "Dark".into();
                Palette::for_theme("Dark", w).apply(w, cx);
            }
        }
        // Start GPUI's asynchronous SVG decoders together so both wordmarks
        // are ready when the user changes the appearance in Settings.
        let _ = this.logo.clone().get_render_image(w, cx);
        let _ = this.logo_dark.clone().get_render_image(w, cx);
        this.check_installation(false, cx);
        cx.spawn(async move |this, cx| {
            let thumbs = cx
                .background_spawn(async {
                    REGISTRY
                        .templates
                        .iter()
                        .map(|t| {
                            crate::pdf::thumbnail(t.preview(), 0, 385.)
                                .ok()
                                .map(|p| p.0)
                        })
                        .collect::<Vec<_>>()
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

    #[cfg(feature = "visual-tests")]
    async fn expect_size(
        d: &mut crate::exercise::Driver<'_, Self>,
        (width, height): (f32, f32),
    ) -> anyhow::Result<()> {
        // macOS schedules content size changes on the foreground executor.
        let expected = size(px(width), px(height + crate::menus::height()));
        for _ in 0..40 {
            d.frame().await?;
            if d.cx.update(|w, _| w.viewport_size())? == expected {
                return Ok(());
            }
        }
        anyhow::bail!(
            "Picker size {:?}, expected {expected:?}",
            d.cx.update(|w, _| w.viewport_size())?
        )
    }

    #[cfg(feature = "visual-tests")]
    async fn check_brand(
        d: &mut crate::exercise::Driver<'_, Self>,
        dark: bool,
    ) -> anyhow::Result<()> {
        let expected = d.cx.update(|w, _| {
            let color = Palette::for_theme(if dark { "Dark" } else { "Light" }, w)
                .code
                .to_rgb();
            [color.r, color.g, color.b].map(|channel| (channel * 255.).round() as u8)
        })?;
        // The SVG decoder loads on GPUI's asset executor after a theme switch.
        for _ in 0..80 {
            d.frame().await?;
            let (scale, image) =
                d.cx.update(|w, _| (w.scale_factor(), w.render_to_image()))?;
            let image = image?;
            let top = crate::menus::height();
            let at = |x: f32, y: f32| {
                image
                    .get_pixel(
                        (x * scale).round() as u32,
                        ((y + top) * scale).round() as u32,
                    )
                    .0
            };
            let background = at(12., 144.);
            anyhow::ensure!(
                background == at(52., 144.) && background == at(380., 185.),
                "Picker content should extend to the edges of the window"
            );
            anyhow::ensure!(
                background[..3] == expected,
                "Picker surface did not follow the theme"
            );
            let mut mark = false;
            let mut text = false;
            for y in 52..92 {
                for x in 111..223 {
                    let [r, g, b, _] = at(x as f32, y as f32);
                    if x < 165 {
                        mark |= r > 222 && g < 145 && b < 146;
                    } else {
                        text |= if dark {
                            r > 144 && g > 144 && b > 144
                        } else {
                            r < 153 && g < 153 && b < 153
                        };
                    }
                }
            }
            if mark && text {
                return Ok(());
            }
        }
        anyhow::bail!("Logitropic symbol or wordmark did not load in time")
    }

    #[cfg(feature = "visual-tests")]
    async fn exercise(d: &mut crate::exercise::Driver<'_, Self>) -> anyhow::Result<()> {
        use crate::workspace::settings;
        use anyhow::{Context as _, ensure};
        Self::expect_size(d, (432., 282.)).await?;
        let top = crate::menus::height();
        d.change(|s, w, cx| {
            s.recent = (0..5)
                .map(|i| s.folder.join(format!("Project {i}")))
                .collect();
            s.fit_window(w);
            cx.notify();
        })?;
        Self::expect_size(d, (432., 554.)).await?;
        d.shot("picker-recent")?;
        for (count, height) in [(4, 554.), (3, 502.), (2, 450.), (1, 398.), (0, 282.)] {
            d.click(376., 332. + top).await?;
            ensure!(
                d.read(|v, _| v.recent.len() == count && v.error.is_none())?,
                "Remove recent project without opening it"
            );
            Self::expect_size(d, (432., height)).await?;
        }
        eprintln!("✓ Compact project picker → scrollable recent list → shrink on removal");
        if top > 0. {
            d.key("f10").await?;
            d.shot("picker-menu")?;
            d.key("up").await?;
            d.key("up").await?;
            d.shot("picker-settings")?;
            d.key("enter").await?;
        } else {
            d.key(crate::runtime::shortcut_static("cmd-,", "ctrl-,"))
                .await?;
        }
        d.until("Settings from the project chooser", |_, cx| {
            settings::current(cx).is_some() && cx.windows().len() == 2
        })
        .await?;
        let (handle, view) = d.read(|_, cx| settings::current(cx))?.unwrap();
        let mut settings_cx = handle
            .update(&mut *d.cx, |_, w, cx| w.to_async(cx))
            .context("create settings GUI test context")?;
        let mut prefs = crate::exercise::Driver::new(view, &mut settings_cx);
        prefs.frame().await?;
        ensure!(
            prefs
                .cx
                .update(|w, _| w.is_minimizable() && w.is_resizable())?,
            "Settings should be a resizable and minimizable window"
        );
        if top > 0. {
            prefs.key("f10").await?;
            prefs.key("right").await?;
            prefs.shot("settings-menu")?;
            prefs.key("escape").await?;
            ensure!(
                d.read(|_, cx| settings::current(cx).is_some())?,
                "Escape keeps Settings open"
            );
            ensure!(
                !prefs
                    .cx
                    .update(|w, cx| w.is_action_available(&crate::menus::Compile, cx))?,
                "No build commands in Settings"
            );
        }
        prefs.click(925., 124. + top).await?;
        prefs.key("escape").await?;
        ensure!(
            d.read(|_, cx| settings::current(cx).is_some())?,
            "Escape should close the theme menu before closing the window"
        );
        prefs.click(925., 124. + top).await?;
        prefs.click(875., 188. + top).await?;
        d.until("Apply Dark theme to the project chooser", |s, _| {
            s.settings.theme == "Dark"
        })
        .await?;
        d.frame().await?;
        Self::check_brand(d, true).await?;
        d.shot("picker-dark")?;
        prefs.shot("settings-dark")?;
        prefs.click(925., 124. + top).await?;
        prefs.click(875., 156. + top).await?;
        d.until("Apply Light theme to the project chooser", |s, _| {
            s.settings.theme == "Light"
        })
        .await?;
        d.frame().await?;
        Self::check_brand(d, false).await?;
        d.shot("picker")?;
        prefs.dispatch_key(crate::runtime::shortcut_static("cmd-w", "ctrl-w"))?;
        d.until("Return to the project chooser", |s, cx| {
            s.step == Step::Picker && settings::current(cx).is_none() && cx.windows().len() == 1
        })
        .await?;
        ensure!(
            !d.cx
                .update(|w, cx| w.is_action_available(&crate::menus::Compile, cx))?,
            "Compile in project picker"
        );
        eprintln!("✓ Settings from picker → theme menu → dark and light → close");
        if top > 0. {
            d.key("f10").await?;
            d.key("down").await?;
            d.key("down").await?;
            d.key("enter").await?;
        } else {
            d.menu("File", "New Project…").await?;
        }
        ensure!(d.read(|s, _| s.step == Step::Mode)?, "New project chooser");
        Self::expect_size(d, MODE).await?;
        Self::exercise_import(d).await?;
        d.click(326., 190. + top).await?;
        ensure!(
            d.read(|s, _| s.step == Step::Blank
                && REGISTRY.templates[s.selected].id == "blank-starter")?,
            "Blank document flow"
        );
        Self::expect_size(d, WIZARD).await?;
        d.key("escape").await?;
        Self::expect_size(d, (432., 282.)).await?;
        d.click(125., 222. + top).await?;
        d.click(110., 190. + top).await?;
        ensure!(d.read(|s, _| s.step == Step::Gallery)?, "Template gallery");
        d.key(crate::runtime::shortcut_static("cmd-k", "ctrl-k"))
            .await?;
        d.type_text("paper").await?;
        ensure!(
            d.read(|s, cx| s.query.read(cx).value() == "paper")?,
            "Template search"
        );
        d.key("escape").await?;
        d.click(277., 268. + top).await?;
        ensure!(
            d.read(|s, _| s.step == Step::Preview && s.preview.is_some() && s.selected == 0)?,
            "First page of research paper"
        );
        d.click(350., 129. + top).await?;
        ensure!(d.read(|s, _| s.step == Step::Details)?, "Use Template");
        d.change(|s, w, cx| s.name.update(cx, |n, cx| n.set_value("sample", w, cx)))?;
        d.frame().await?;
        d.down(230., 506. + top, MouseButton::Left, 1).await?;
        d.up(230., 506. + top, MouseButton::Left, 1)?;
        ensure!(
            crate::exercise::sandbox()?
                .join("projects/sample/main.tex")
                .is_file(),
            "New template was not created"
        );
        eprintln!("✓ picker → blank → gallery → template preview → creation");
        Ok(())
    }
    fn go(&mut self, step: Step, w: &mut Window, cx: &mut Context<Self>) {
        if self.github.cloning {
            return;
        }
        if matches!(step, Step::Preview | Step::Details) {
            if self.step == Step::Gallery {
                self.blurred = backdrop(w);
            }
        } else if let Some(img) = self.blurred.take() {
            let _ = w.drop_image(img);
        }
        let from = self.dimensions();
        self.step = step;
        if step == Step::GitHub {
            self.refresh_repositories(w, cx);
        }
        if self.dimensions() != from {
            self.fit_window(w);
        }
        self.error = None;
        self.focus.focus(w, cx);
        if matches!(step, Step::Details | Step::Blank) {
            self.description.update(cx, |d, cx| d.focus(w, cx))
        }
        cx.notify()
    }
    fn dimensions(&self) -> (f32, f32) {
        match self.step {
            Step::Picker => picker_size(self.recent.len()),
            Step::Mode => MODE,
            _ => WIZARD,
        }
    }
    fn fit_window(&self, w: &mut Window) {
        if !w.is_fullscreen() {
            let (width, height) = self.dimensions();
            w.resize(size(px(width), px(height + crate::menus::height())));
        }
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
    fn attach(&mut self, files: Vec<PathBuf>) {
        self.show_refs = true;
        for path in files {
            if path.is_file() && !self.attachments.contains(&path) {
                self.attachments.push(path)
            }
        }
    }
    fn set_page(&mut self, page: usize) {
        self.page = page;
        self.preview =
            crate::pdf::thumbnail(REGISTRY.templates[self.selected].preview(), page, 636.).ok();
    }
    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let prev = match self.step {
            Step::Preview => Step::Gallery,
            Step::Details => Step::Preview,
            Step::GitHub => Step::Mode,
            _ => Step::Picker,
        };
        self.go(prev, w, cx)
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
            ("circle-check", tr!("picker.current"))
        };
        let help = self
            .version_error
            .clone()
            .unwrap_or_else(|| tr!("picker.install_note").into());
        row()
            .gap(px(8.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(p.muted)
            .child(concat!("v", env!("CARGO_PKG_VERSION")))
            .child("·")
            .child(
                row()
                    .id("version")
                    .gap(px(4.))
                    .cursor_pointer()
                    .child(
                        icon(symbol, 12.)
                            .when(symbol == "circle-check", |i| i.text_color(rgb(0x22c55e))),
                    )
                    .child(message)
                    .tooltip(tip(help))
                    .on_click(cx.listener(|v, _, _, cx| v.check_installation(true, cx))),
            )
    }

    fn home(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let logo = if p.dark { &self.logo_dark } else { &self.logo };
        let identity = col()
            .items_center()
            .gap(px(8.))
            .w_full()
            .flex_shrink_0()
            // Balance the extra whitespace to the right of the SVG artwork.
            .child(
                img(logo.clone())
                    .w(px(56. * 500. / 120.))
                    .h(px(56.))
                    .ml(px(14.)),
            )
            .child(label("Prism", 28., 42.).font_weight(FontWeight::SEMIBOLD))
            .child(self.version_badge(p, cx));
        let buttons = row()
            .w_full()
            .flex_shrink_0()
            .gap(px(12.))
            .child(
                button("new")
                    .flex_1()
                    .h(px(40.))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .text_color(p.text)
                    .child(icon("folder-plus", 20.))
                    .child(tr!("picker.new"))
                    .on_click(cx.listener(|s, _, w, cx| s.go(Step::Mode, w, cx))),
            )
            .child(
                button("open")
                    .flex_1()
                    .h(px(40.))
                    .bg(rgb(BLUE))
                    .text_color(white())
                    .child(icon("folder-open", 20.))
                    .child(tr!("picker.open"))
                    .on_click(cx.listener(|s, _, w, cx| s.choose_path(true, w, cx))),
            );
        // The window itself is the surface. There is no outer sheet or shadow.
        let mut content = col()
            .w_full()
            .max_w(px(760.))
            .mx_auto()
            .flex_shrink_0()
            .gap(px(32.))
            .px(px(32.))
            .py(px(40.))
            .child(identity)
            .child(buttons);
        if !self.recent.is_empty() {
            let mut list = col()
                .id("recents")
                .h(px(recent_height(self.recent.len())))
                .w_full();
            for (i, path) in self.recent.iter().enumerate() {
                let path = path.clone();
                list = list.child(
                    row()
                        .id(("recent", i))
                        .group("recent")
                        .flex_shrink_0()
                        .h(px(RECENT_ROW))
                        .gap(px(8.))
                        .w_full()
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(12.))
                        .hover(move |s| s.bg(p.hover))
                        .cursor_pointer()
                        .child(
                            col()
                                .flex_1()
                                .child(
                                    title(
                                        path.file_name()
                                            .unwrap_or_default()
                                            .to_string_lossy()
                                            .into_owned(),
                                    )
                                    .truncate(),
                                )
                                .child(
                                    label(path.display().to_string(), 12., 16.)
                                        .text_color(p.nav)
                                        .truncate(),
                                ),
                        )
                        .child(
                            icon_btn(("remove", i), "x", p)
                                .size(px(24.))
                                .opacity(0.)
                                .group_hover("recent", |s| s.opacity(1.))
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    cx.stop_propagation();
                                    v.recent.remove(i);
                                    let _ = v.store.set("recent", &v.recent);
                                    v.fit_window(w);
                                    cx.notify()
                                })),
                        )
                        .on_click(
                            cx.listener(move |v, _, w, cx| v.launch(path.clone(), None, w, cx)),
                        ),
                );
            }
            content = content.child(
                col()
                    .w_full()
                    .gap(px(12.))
                    .child(
                        row()
                            .gap(px(8.))
                            .text_color(p.nav)
                            .child(icon("clock", 16.))
                            .child(tr!("picker.recent")),
                    )
                    .child(list.overflow_y_scrollbar()),
            );
        }
        col().size_full().bg(p.code).child(
            col()
                .id("project-picker")
                .size_full()
                .overflow_y_scroll()
                .child(content),
        )
    }
    fn modes(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut choices = row()
            .gap(px(12.))
            .w_full()
            .items_stretch()
            .mt(px(12.))
            .flex_shrink_0();
        for (id, name, desc, symbol, step) in [
            (
                "guided",
                tr!("picker.guided"),
                tr!("picker.guided_note"),
                "sparkles",
                Step::Gallery,
            ),
            (
                "blank",
                tr!("picker.blank"),
                tr!("picker.blank_note"),
                "file-text",
                Step::Blank,
            ),
        ] {
            let guided = step == Step::Gallery;
            choices = choices.child(
                col()
                    .id(id)
                    .items_center()
                    .flex_1()
                    .cursor_pointer()
                    .border_1()
                    .border_color(p.border)
                    .rounded(px(20.))
                    .p(px(20.))
                    .hover(move |s| {
                        s.bg(if guided { rgb(0xeff6ff) } else { rgb(0xf8fafc) })
                            .text_color(rgb(0x111111))
                            .border_color(rgb(0xcfe0fb))
                    })
                    .child(
                        center()
                            .size(px(48.))
                            .bg(rgb(if guided { 0xdbeafe } else { 0xf1f5f9 }))
                            .text_color(rgb(if guided { 0x1d4ed8 } else { 0x3d3d3d }))
                            .rounded(px(8.))
                            .child(icon(symbol, 24.)),
                    )
                    .child(title(name).mt(px(12.)))
                    .child(
                        label(desc, 12., 19.5)
                            .w_full()
                            .text_center()
                            .mt(px(4.))
                            .text_color(p.nav),
                    )
                    .when(guided, |d| {
                        d.child(
                            label(tr!("picker.recommended"), 10., 15.)
                                .mt(px(12.))
                                .px(px(8.))
                                .py(px(2.))
                                .rounded_full()
                                .bg(rgb(0xdbeafe))
                                .text_color(rgb(0x1d4ed8))
                                .font_weight(FontWeight::MEDIUM),
                        )
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.category = None;
                        s.selected = if guided { 0 } else { REGISTRY.blank_index() };
                        s.query.update(cx, |q, cx| q.set_value("", w, cx));
                        s.go(step, w, cx)
                    })),
            );
        }
        col()
            .size_full()
            .bg(p.code)
            .child(self.top(p, tr!("picker.new"), cx))
            .child(
                col()
                    .id("project-mode")
                    .flex_1()
                    .overflow_y_scroll()
                    .px(px(20.))
                    .pt(px(14.))
                    .pb(px(20.))
                    .child(label(tr!("picker.start"), 14., 20.).text_color(p.muted))
                    .child(choices)
                    .child(
                        button("import-github")
                            .w_full()
                            .h(px(40.))
                            .mt(px(12.))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.border)
                            .child(icon("github", 16.))
                            .child(tr!("import.title"))
                            .on_click(cx.listener(|s, _, w, cx| s.go(Step::GitHub, w, cx))),
                    ),
            )
    }
}
impl Picker {
    fn top(&self, p: Palette, text: &'static str, cx: &mut Context<Self>) -> Div {
        row()
            .mt(px(38.))
            .h(px(48.))
            .flex_shrink_0()
            .px(px(16.))
            .gap(px(12.))
            .border_b_1()
            .border_color(p.border)
            .child(
                icon_btn("back", "arrow-left", p)
                    .size(px(28.))
                    .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
            )
            .child(title(text).font_weight(FontWeight::SEMIBOLD))
    }
    fn gallery(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let query = self.query.read(cx).value().to_string();
        let filtered = !query.is_empty() || self.category.is_some();
        let templates = &REGISTRY.templates;
        let width = f32::from(w.viewport_size().width);
        let cols = if width >= 1024. {
            4
        } else if width >= 640. {
            3
        } else {
            2
        };
        let card_width = ((width - 253. - (cols - 1) as f32 * 20.) / (cols as f32)).floor();
        let mut side = col()
            .w(px(205.))
            .flex_shrink_0()
            .bg(p.side)
            .border_r_1()
            .border_color(p.border)
            .pt(px(16.))
            .px(px(12.))
            .gap(px(4.));
        for i in 0usize..=CATEGORIES.len() {
            let cat = i.checked_sub(1);
            let text = cat
                .map(|idx| project::category_name(CATEGORIES[idx]))
                .unwrap_or(tr!("picker.all"));
            let icon_name = [
                "sparkles",
                "graduation-cap",
                "briefcase",
                "palette",
                "sparkles",
                "book-open",
            ][i];
            let count = templates
                .iter()
                .filter(|t| {
                    cat.is_none_or(|index| t.category.eq_ignore_ascii_case(CATEGORIES[index]))
                })
                .count();
            let active = self.category == cat;
            side = side.child(
                row()
                    .id(("category", i))
                    .h(px(36.))
                    .w_full()
                    .rounded(px(8.))
                    .px(px(12.))
                    .gap(px(10.))
                    .cursor_pointer()
                    .text_color(p.nav)
                    .when(active, |s| {
                        s.bg(p.code)
                            .shadow_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text)
                    })
                    .when(!active, |s| s.hover(move |s| s.bg(p.hover)))
                    .child(icon(icon_name, 16.))
                    .child(label(text, 13., 18.).flex_1().truncate())
                    .tooltip(tip(text))
                    .child(label(count.to_string(), 12., 16.).text_color(p.secondary))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.category = cat;
                        cx.notify()
                    })),
            );
            if i == 0 {
                side = side.child(div().h(px(1.)).my(px(6.)).bg(p.border));
            }
        }
        let mut grid = col()
            .id("grid")
            .flex_1()
            .overflow_y_scroll()
            .px(px(24.))
            .py(px(16.))
            .gap(px(32.));
        let mut any = false;
        for cat in CATEGORIES {
            let heading = if let Some(i) = self.category {
                project::category_name(CATEGORIES[i]).to_owned()
            } else if filtered {
                tr!("picker.results", query = query)
            } else {
                project::category_name(cat).to_owned()
            };
            let indexes = templates
                .iter()
                .enumerate()
                .filter(|(_, t)| {
                    if filtered {
                        self.category
                            .is_none_or(|i| t.category.eq_ignore_ascii_case(CATEGORIES[i]))
                            && t.matches(&query)
                    } else {
                        t.category.eq_ignore_ascii_case(cat)
                    }
                })
                .map(|(i, _)| i)
                .collect::<Vec<_>>();
            if indexes.is_empty() {
                continue;
            }
            any = true;
            let mut section = col()
                .flex_shrink_0()
                .gap(px(12.))
                .child(title(heading).font_weight(FontWeight::SEMIBOLD));
            for group in indexes.chunks(cols) {
                let mut line = row().items_start().gap(px(20.));
                for &i in group {
                    let t = &templates[i];
                    let mut thumb = center()
                        .w_full()
                        .h(px((card_width * 4. / 3.).round()))
                        .bg(white())
                        .border_1()
                        .border_color(p.border)
                        .rounded(px(12.))
                        .overflow_hidden()
                        .group_hover("template", move |s| s.border_color(rgb(BLUE)).shadow_md());
                    if let Some(Some(image)) = self.thumbnails.get(i) {
                        thumb = thumb
                            .child(img(image.clone()).size_full().object_fit(ObjectFit::Cover));
                    }
                    line = line.child(
                        col()
                            .id(("template", i))
                            .group("template")
                            .w(px(card_width))
                            .flex_shrink_0()
                            .cursor_pointer()
                            .child(thumb)
                            .child(
                                label(t.labels().0.to_owned(), 14., 18.)
                                    .w_full()
                                    .font_weight(FontWeight::MEDIUM)
                                    .px(px(2.))
                                    .mt(px(8.)),
                            )
                            .child(
                                label(t.labels().1.to_owned(), 12., 16.5)
                                    .w_full()
                                    .px(px(2.))
                                    .mt(px(2.))
                                    .text_color(p.muted)
                                    .line_clamp(2)
                                    .text_ellipsis(),
                            )
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.selected = i;
                                v.set_page(0);
                                v.go(Step::Preview, w, cx)
                            })),
                    );
                }
                section = section.child(line);
            }
            grid = grid.child(section);
            if filtered {
                break;
            }
        }
        if !any {
            grid = grid.child(
                col()
                    .pt(px(64.))
                    .items_center()
                    .gap(px(6.))
                    .text_color(p.muted)
                    .child(icon("search", 32.))
                    .child(title(tr!("picker.no_templates")))
                    .child(label(tr!("picker.try_again"), 12., 16.).text_center()),
            )
        }
        col()
            .size_full()
            .child(self.top(p, tr!("picker.choose_template"), cx))
            .child(
                center()
                    .h(px(61.))
                    .flex_shrink_0()
                    .px(px(16.))
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        row()
                            .w_full()
                            .max_w(px(576.))
                            .h(px(36.))
                            .bg(p.code)
                            .border_1()
                            .border_color(p.border)
                            .rounded_full()
                            .px(px(10.))
                            .gap(px(8.))
                            .child(icon("search", 16.).text_color(p.secondary))
                            .child(
                                spacer().child(
                                    Input::new(&self.query)
                                        .p_0()
                                        .appearance(false)
                                        .bordered(false)
                                        .text_size(px(16.)),
                                ),
                            )
                            .when(!query.is_empty(), |d| {
                                d.child(icon_btn("clear", "x", p).size(px(20.)).on_click(
                                    cx.listener(|s, _, w, cx| {
                                        s.query.update(cx, |q, cx| q.set_value("", w, cx))
                                    }),
                                ))
                            }),
                    ),
            )
            .child(
                row()
                    .items_stretch()
                    .min_h_0()
                    .flex_1()
                    .child(side)
                    .child(grid),
            )
    }
    fn template_heading(&self, p: Palette) -> Div {
        let t = &REGISTRY.templates[self.selected];
        col()
            .flex_1()
            .gap(px(2.))
            .child(title(t.labels().0.to_owned()).truncate())
            .child(
                label(t.labels().1.to_owned(), 12., 16.)
                    .text_color(p.muted)
                    .truncate(),
            )
    }
    fn preview_modal(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut page = center()
            .flex_1()
            .min_h_0()
            .bg(p.hover.opacity(0.35))
            .p(px(24.));
        let mut footer = center()
            .h(px(49.))
            .gap(px(12.))
            .text_color(p.muted)
            .border_t_1()
            .border_color(p.border);
        if let Some((image, count)) = &self.preview {
            let n = self.page;
            page = page.child(
                img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
            footer = footer
                .child(
                    icon_btn("prev", "chevron-left", p)
                        .size(px(28.))
                        .when(n == 0, |s| s.opacity(0.5))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.set_page(v.page.saturating_sub(1));
                            cx.notify()
                        })),
                )
                .child(
                    label(
                        if *count <= 1 {
                            "1 page".into()
                        } else {
                            format!("{} / {count}", n + 1)
                        },
                        12.,
                        16.,
                    )
                    .w(px(64.))
                    .text_center(),
                )
                .child(
                    icon_btn("next", "chevron-right", p)
                        .size(px(28.))
                        .when(n + 1 >= *count, |s| s.opacity(0.5))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.next_page();
                            cx.notify()
                        })),
                );
        } else {
            page = page.child(tr!("picker.preview"));
        }
        shade(&self.blurred).child(
            col()
                .w(relative(0.8))
                .h(relative(0.7))
                .max_w(px(900.))
                .rounded(px(24.))
                .bg(p.card)
                .shadow(panel_shadows().to_vec())
                .overflow_hidden()
                .on_mouse_down_out(cx.listener(|s, _, w, cx| s.back(w, cx)))
                .child(
                    row()
                        .px(px(24.))
                        .gap(px(16.))
                        .h(px(63.))
                        .border_b_1()
                        .border_color(p.border)
                        .child(self.template_heading(p))
                        .child(
                            button("use")
                                .h(px(30.))
                                .px(px(12.))
                                .gap(px(6.))
                                .bg(p.btn)
                                .text_color(p.btn_text)
                                .child(icon("sparkles", 14.))
                                .child(tr!("picker.use_template"))
                                .on_click(cx.listener(|s, _, w, cx| s.go(Step::Details, w, cx))),
                        ),
                )
                .child(page)
                .child(footer),
        )
    }
    fn next_page(&mut self) {
        if self
            .preview
            .as_ref()
            .is_some_and(|(_, n)| self.page + 1 < *n)
        {
            self.set_page(self.page + 1)
        }
    }
    fn create(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let purpose = self.description.read(cx).value().to_string();
        let name = self.name.read(cx).value().to_string();
        match project::create(
            &self.folder,
            &name,
            &REGISTRY.templates[self.selected],
            &self.attachments,
            &purpose,
        ) {
            Ok((root, prompt)) => {
                let _ = self.store.set("last_folder", &self.folder);
                self.launch(root, prompt, w, cx)
            }
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                cx.notify();
            }
        }
    }
    fn detail(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let blank = self.step == Step::Blank;
        let name = self.name.read(cx).value().to_string();
        let folder_name = self
            .folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let mut extras = col()
            .rounded(px(12.))
            .bg(p.code)
            .border_1()
            .border_color(p.border)
            .overflow_hidden()
            .flex_shrink_0();
        for (i, (symbol, text, opened)) in [
            ("file-text", tr!("picker.references"), self.show_refs),
            ("map-pin", tr!("picker.location"), self.show_location),
        ]
        .into_iter()
        .enumerate()
        {
            extras = extras.child(
                row()
                    .id(("extra", i))
                    .w_full()
                    .h(px(if blank { 52. } else { 44. }))
                    .px(px(16.))
                    .gap(px(12.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .child(
                        center()
                            .size(px(if blank { 28. } else { 24. }))
                            .rounded(px(7.))
                            .bg(p.app.opacity(0.5))
                            .child(
                                icon(symbol, if blank { 14. } else { 12. }).text_color(p.secondary),
                            ),
                    )
                    .child(title(text))
                    .child(spacer())
                    .when(i == 0 && !self.attachments.is_empty(), |s| {
                        s.child(
                            label(self.attachments.len().to_string(), 12., 16.)
                                .px(px(8.))
                                .bg(p.hover)
                                .rounded_full(),
                        )
                    })
                    .when(i == 1 && !opened, |s| {
                        s.child(
                            label(format!(".../{folder_name}/{name}"), 11., 20.)
                                .font_family(MONO)
                                .max_w(px(if blank { 174. } else { 140. }))
                                .truncate()
                                .px(px(8.))
                                .rounded(px(6.))
                                .text_color(p.muted.opacity(0.6))
                                .bg(p.hover),
                        )
                    })
                    .child(
                        icon(if opened { "chevron-up" } else { "chevron-down" }, 16.)
                            .text_color(p.secondary.opacity(0.65)),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if i == 0 {
                            s.show_refs = !s.show_refs
                        } else {
                            s.show_location = !s.show_location
                        }
                        cx.notify()
                    })),
            );
            if i == 0 {
                if opened {
                    for (j, path) in self.attachments.iter().enumerate() {
                        extras = extras.child(
                            row()
                                .mx(px(16.))
                                .gap(px(8.))
                                .child(icon("paperclip", 12.))
                                .child(
                                    label(
                                        path.file_name()
                                            .unwrap_or_default()
                                            .to_string_lossy()
                                            .into_owned(),
                                        12.,
                                        16.,
                                    )
                                    .flex_1()
                                    .truncate(),
                                )
                                .child(icon_btn(("remove-ref", j), "x", p).on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        s.attachments.remove(j);
                                        cx.notify()
                                    },
                                ))),
                        );
                    }
                    extras = extras.child(
                        button("browse-ref")
                            .h(px(48.))
                            .mx(px(16.))
                            .mb(px(12.))
                            .bg(p.hover)
                            .rounded(px(8.))
                            .text_color(p.muted)
                            .child(icon("upload", 16.))
                            .child(label(tr!("picker.drop"), 12., 16.))
                            .on_click(cx.listener(|_, _, w, cx| {
                                paths(false, true, w, cx, |s, files, _, _| s.attach(files))
                            })),
                    );
                }
                extras = extras.child(div().h(px(1.)).bg(p.border));
            } else if opened {
                extras = extras.child(
                    col()
                        .px(px(16.))
                        .pb(px(16.))
                        .gap(px(6.))
                        .child(label("Project name", 12., 16.).text_color(p.muted))
                        .child(field(&self.name, p))
                        .child(
                            row()
                                .id("choose-folder")
                                .cursor_pointer()
                                .gap(px(6.))
                                .h(px(32.))
                                .child(icon("folder", 14.))
                                .child(
                                    label(self.folder.display().to_string(), 12., 16.)
                                        .flex_1()
                                        .truncate(),
                                )
                                .child(label(tr!("common.change"), 12., 16.).text_color(rgb(BLUE)))
                                .on_click(cx.listener(|_, _, w, cx| {
                                    paths(true, false, w, cx, |s, paths, _, _| {
                                        s.folder = paths[0].clone()
                                    })
                                })),
                        ),
                );
            }
        }
        let create = button("create")
            .h(px(40.))
            .w_full()
            .bg(p.btn)
            .text_color(p.btn_text)
            .rounded(px(if blank { 20. } else { 12. }))
            .child(tr!("picker.create_project"))
            .shadow_sm()
            .when(name.trim().is_empty(), |s| s.opacity(0.5))
            .when(!name.trim().is_empty(), |s| {
                s.on_click(cx.listener(|v, _, w, cx| v.create(w, cx)))
            });
        let height = if blank { 71. } else { 94. };
        let form = col()
            .id("form")
            .overflow_y_scroll()
            .w_full()
            .max_h(px((crate::menus::content_height(w) - 168.).max(150.)))
            .p(px(if blank { 0. } else { 20. }))
            .child(title(tr!("picker.ai_prompt")).font_weight(FontWeight::SEMIBOLD))
            .child(
                label(tr!("picker.description_hint"), 12., 20.)
                    .text_color(p.muted)
                    .mt(px(2.))
                    .w_full()
                    .when(!blank, |d| d.max_w(px(358.))),
            )
            .child(
                col()
                    .flex_shrink_0()
                    .h(px(height))
                    .w_full()
                    .bg(p.code)
                    .rounded(px(12.))
                    .border_1()
                    .border_color(p.border)
                    .relative()
                    .px(px(2.))
                    .py(px(5.))
                    .mt(px(if blank { 11. } else { 8. }))
                    .mb(px(16.))
                    .child(
                        Textarea::new(&self.description)
                            .appearance(false)
                            .bordered(false)
                            .h(px(height - 12.))
                            .text_size(px(14.))
                            .line_height(px(22.4)),
                    )
                    .when(self.description.read(cx).value().is_empty(), |d| {
                        d.child(
                            label(tr!("picker.example"), 14., 22.4)
                                .text_color(p.muted.opacity(0.54))
                                .absolute()
                                .inset(px(12.))
                                .when(!blank, |s| s.max_w(px(338.)))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|v, _, w, cx| {
                                        v.description.update(cx, |s, cx| s.focus(w, cx))
                                    }),
                                ),
                        )
                    }),
            )
            .child(extras);
        if blank {
            col()
                .size_full()
                .child(self.top(p, tr!("picker.new_document"), cx))
                .child(
                    col()
                        .w_full()
                        .max_w(px(624.))
                        .mx_auto()
                        .px(px(24.))
                        .pt(px(42.))
                        .gap(px(20.))
                        .child(form)
                        .child(create),
                )
        } else {
            shade(&self.blurred).child(
                col()
                    .w_full()
                    .max_w(px((f32::from(w.viewport_size().width) - 64.).min(560.)))
                    .rounded(px(24.))
                    .bg(p.card)
                    .shadow(panel_shadows().to_vec())
                    .overflow_hidden()
                    .on_mouse_down_out(cx.listener(|s, _, w, cx| s.go(Step::Gallery, w, cx)))
                    .child(
                        row()
                            .px(px(20.))
                            .h(px(63.))
                            .gap(px(12.))
                            .border_b_1()
                            .border_color(p.border)
                            .child(
                                icon_btn("back-to-template", "arrow-left", p)
                                    .size(px(28.))
                                    .on_click(cx.listener(|v, _, w, cx| v.back(w, cx))),
                            )
                            .child(self.template_heading(p)),
                    )
                    .child(form)
                    .child(
                        center()
                            .h(px(73.))
                            .px(px(20.))
                            .border_t_1()
                            .border_color(p.border)
                            .child(create),
                    ),
            )
        }
    }
    fn on_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        match k.key.as_str() {
            "escape"
                if self.step == Step::Gallery
                    && self.query.read(cx).focus_handle(cx).is_focused(w) =>
            {
                self.query.update(cx, |q, cx| q.set_value("", w, cx));
                self.focus.focus(w, cx);
            }
            "escape" => self.back(w, cx),
            "left" if self.step == Step::Preview => self.set_page(self.page.saturating_sub(1)),
            "right" if self.step == Step::Preview => self.next_page(),
            "enter" if self.step == Step::Preview => self.go(Step::Details, w, cx),
            "enter" if k.modifiers.platform && matches!(self.step, Step::Blank | Step::Details) => {
                self.create(w, cx)
            }
            "k" if (k.modifiers.platform || k.modifiers.control) && self.step == Step::Gallery => {
                self.query.update(cx, |q, cx| q.focus(w, cx))
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify()
    }
}
impl Render for Picker {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_theme(&self.settings.theme, w);
        let base = match self.step {
            Step::Picker => self.home(p, cx),
            Step::Mode => self.modes(p, cx),
            Step::GitHub => self.import_panel(p, cx),
            Step::Blank => self.detail(p, w, cx),
            Step::Gallery | Step::Preview | Step::Details => self.gallery(p, w, cx),
        };
        col()
            .relative()
            .size_full()
            .bg(p.app)
            .font_family(FONT)
            .text_color(p.text)
            .text_size(px(14.))
            .line_height(px(20.))
            .track_focus(&self.focus)
            .on_action(|_: &super::CloseWindow, w, _| w.remove_window())
            .on_action(cx.listener(|v, _: &super::ShowSettings, w, cx| {
                crate::workspace::settings::open_from_picker(v.store.clone(), w, cx)
            }))
            .when(self.step == Step::Picker, |root| {
                root.on_action(
                    cx.listener(|s, _: &crate::menus::NewProject, w, cx| s.go(Step::Mode, w, cx)),
                )
                .on_action(
                    cx.listener(|s, _: &crate::menus::OpenFolder, w, cx| {
                        s.choose_path(true, w, cx)
                    }),
                )
                .on_action(cx.listener(
                    |s, _: &crate::menus::OpenDocument, w, cx| s.choose_path(false, w, cx),
                ))
            })
            .map(|root| crate::menus::window(root, p, w, cx))
            .on_key_down(cx.listener(Self::on_key))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, w, cx| {
                if matches!(s.step, Step::Details | Step::Blank) {
                    s.attach(paths.0.to_vec());
                    cx.notify()
                } else if let Some(path) = paths.0.first().filter(|p| p.is_dir()) {
                    s.launch(path.clone(), None, w, cx)
                }
            }))
            .child(base)
            .when(self.step == Step::Preview, |d| {
                d.child(self.preview_modal(p, cx))
            })
            .when(self.step == Step::Details, |d| {
                d.child(self.detail(p, w, cx))
            })
            .child(
                drag_area()
                    .absolute()
                    .top(px(crate::menus::height()))
                    .w_full()
                    .h(px(38.)),
            )
            .when_some(self.error.clone(), |s, err| {
                s.child(
                    label(err, 13., 18.)
                        .absolute()
                        .bottom(px(12.))
                        .mx(px(20.))
                        .text_color(rgb(0xdc2626)),
                )
            })
    }
}
