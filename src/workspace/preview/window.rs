//! A second native host for the workspace's live preview. Only the inputs and
//! the window's focus tree belong to the host. The document, SyncTeX map,
//! scroll position, selection and in-flight renders stay in Workspace.
use super::*;
use crate::menus::Command;
use gpui_component::Root;
use serde::{Deserialize, Serialize};

pub(in crate::workspace) struct PdfWindow {
    pub(in crate::workspace) handle: AnyWindowHandle,
    docked_prompt: Entity<InputState>,
    parent: AnyWindowHandle,
    docked_input: Entity<InputState>,
}

struct Viewer {
    owner: WeakEntity<Workspace>,
    content: Option<Content>,
    focus: FocusHandle,
    language: crate::i18n::Language,
    #[cfg(prism_native_gpui)]
    zoom: f32,
    placement: Placement,
    store: Store,
    key: String,
    _keys: Subscription,
}

#[derive(Serialize, Deserialize)]
struct Placement {
    display: Option<String>,
    rect: [f32; 4],
    title_bar: f32,
}

fn testing() -> bool {
    cfg!(feature = "visual-tests") && std::env::var_os("PRISM_SCREENSHOT").is_some()
}

fn minimum() -> Size<Pixels> {
    size(px(380.), px(360. + crate::menus::height()))
}

impl Placement {
    fn read(w: &Window, cx: &App, title_bar: f32) -> Self {
        let b = w.inner_window_bounds().get_bounds();
        Self {
            title_bar,
            display: w
                .display(cx)
                .or_else(|| cx.primary_display())
                .and_then(|d| d.uuid().ok())
                .map(|id| id.to_string()),
            rect: [
                b.origin.x.into(),
                b.origin.y.into(),
                b.size.width.into(),
                b.size.height.into(),
            ],
        }
    }

    fn restore(&self, area: Bounds<Pixels>, same_display: bool) -> Bounds<Pixels> {
        let mut b = fit(Some(self.rect), area);
        if !same_display && self.display.is_some() {
            // The previous monitor is gone. Its coordinates no longer apply,
            // but the user's preferred size is still useful.
            b = Bounds::centered_at(area.center(), b.size);
        }
        // AppKit accepts a content rectangle but reports the outer frame.
        b.size.height = (b.size.height - px(self.title_bar)).max(minimum().height);
        b
    }

    fn options(saved: Option<Self>, parent: &Window, title: String, cx: &App) -> WindowOptions {
        let previous = saved
            .as_ref()
            .and_then(|p| p.display.as_ref())
            .and_then(|id| {
                // macOS can report a primary display but no active displays
                // while the screen is asleep.
                cx.displays()
                    .into_iter()
                    .chain(cx.primary_display())
                    .find(|d| d.uuid().is_ok_and(|uuid| uuid.to_string() == *id))
            });
        let same_display = previous.is_some();
        let display = previous
            .or_else(|| parent.display(cx))
            .or_else(|| cx.primary_display());
        let display_id = display.as_ref().map(|d| d.id());
        let bounds = display.map(|d| {
            let area = d.visible_bounds();
            WindowBounds::Windowed(match saved {
                Some(placement) => placement.restore(area, same_display),
                None => fit(None, area),
            })
        });
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                ..Default::default()
            }),
            window_bounds: bounds,
            window_min_size: Some(minimum()),
            display_id,
            app_id: Some("com.logitropic.prism".into()),
            use_display_p3: false,
            focus: !testing(),
            show: !testing(),
            ..Default::default()
        }
    }
}

fn fit(saved: Option<[f32; 4]>, area: Bounds<Pixels>) -> Bounds<Pixels> {
    let min = minimum();
    let rect = saved.filter(|r| r.iter().all(|v| v.is_finite()) && r[2] > 0. && r[3] > 0.);
    let axis = |i: usize, start: Pixels, length: Pixels, min: Pixels, default: f32| {
        let length = length.max(px(1.));
        let n = rect
            .map_or(px(default).min(length - px(64.)), |r| px(r[i + 2]))
            .max(min)
            .min(length);
        let end = start + (length - n);
        let at = rect.map_or(start + (length - n) / 2., |r| px(r[i]).clamp(start, end));
        (at, n)
    };
    let (x, width) = axis(0, area.origin.x, area.size.width, min.width, 800.);
    let (y, height) = axis(1, area.origin.y, area.size.height, min.height, 950.);
    Bounds::new(point(x, y), size(width, height))
}

impl Workspace {
    fn pdf_title(&self) -> String {
        let project = self.root.file_name().unwrap_or_default().to_string_lossy();
        format!("{} — {project}", tr!("command.pdf"))
    }

    pub(in crate::workspace) fn is_pdf_window(&self, w: &Window) -> bool {
        self.pdf_window
            .as_ref()
            .is_some_and(|pdf| pdf.handle == w.window_handle())
    }

    pub(in crate::workspace) fn pdf_window_menu(&self) -> bool {
        self.pdf_window.is_some()
            && matches!(self.menu, Some((Popup::Compile | Popup::Zoom(false), _)))
    }

    pub(in crate::workspace) fn show_pdf(&mut self, cx: &mut Context<Self>) {
        if let Some(pdf) = &self.pdf_window {
            let _ = pdf.handle.update(cx, |_, w, _| {
                if !testing() {
                    w.activate_window();
                }
            });
            cx.notify();
        } else {
            self.show_panel(Panel::Pdf, cx);
        }
    }

    pub(in crate::workspace) fn detach_pdf(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pdf_opening || self.pdf_window.is_some() {
            return;
        }
        self.pdf_opening = true;
        let parent = w.window_handle();
        let owner = cx.weak_entity();
        let key = format!("pdf-window:{}", self.root.display());
        let options = Placement::options(self.store.get(&key), w, self.pdf_title(), cx);
        if self.preview.focus.is_focused(w)
            || self.preview.page_input.focus_handle(cx).is_focused(w)
            || self.preview_prompt.focus_handle(cx).is_focused(w)
        {
            self.focus.focus(w, cx);
        }
        let store = self.store.clone();
        let task = cx.open_window(options, move |w, cx| {
            let view = cx.new(|cx| Viewer::new(owner, parent, key, store, w, cx));
            cx.new(|cx| Root::new(view, w, cx))
        });
        cx.spawn(async move |this, cx| {
            if let Err(error) = task.await {
                let _ = this.update(cx, |s, cx| {
                    s.pdf_opening = false;
                    s.error(error, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(in crate::workspace) fn dock_pdf(&mut self, cx: &mut Context<Self>) {
        if let Some(pdf) = &self.pdf_window {
            let _ = pdf.handle.update(cx, |_, w, _| w.remove_window());
        }
    }

    fn reattach(&mut self, handle: AnyWindowHandle, cx: &mut Context<Self>) {
        if self.pdf_window.as_ref().is_none_or(|v| v.handle != handle) {
            return;
        }
        if self.pdf_window_menu() {
            self.menu = None;
        }
        let view = self.pdf_window.take().unwrap();
        self.preview.page_input = view.docked_input;
        let prompt = std::mem::replace(&mut self.preview_prompt, view.docked_prompt);
        self.preview.editing_page = false;
        self.preview.drag = None;
        if !self.quitting {
            // GPUI inputs belong to their original window. Carry the text of
            // a pending PDF question across without touching an editor prompt.
            let draft = if self.preview.selected.is_some() {
                value(&prompt, cx)
            } else {
                String::new()
            };
            if value(&self.preview_prompt, cx) != draft {
                let _ = view.parent.update(cx, |_, w, cx| {
                    set_input(&self.preview_prompt, draft, w, cx);
                });
            }
            self.show_panel(Panel::Pdf, cx);
        }
    }

    // Compiling, opening a file and preparing a Chat prompt must use the
    // editor's window, including for async work that outlives the viewer.
    pub(in crate::workspace) fn in_project(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        activate: bool,
        action: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(host) = self
            .pdf_window
            .as_ref()
            .filter(|host| host.handle == w.window_handle())
        else {
            action(self, w, cx);
            return;
        };
        let parent = host.parent;
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = parent.update(cx, |_, w, cx| {
                let _ = owner.update(cx, |s, cx| {
                    if !s.quitting {
                        action(s, w, cx);
                        if activate && !testing() {
                            w.activate_window();
                        }
                    }
                });
            });
        });
    }

    pub(in crate::workspace) fn pdf_command(
        &mut self,
        cmd: Command,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pdf_window_menu() {
            self.menu = None;
        }
        use Command::*;
        match cmd {
            DockPdf => w.remove_window(),
            Capture => self.toggle_capture(w, cx),
            ZoomIn | ZoomOut | ResetZoom if self.settings.pdf_zoom_shortcuts => match cmd {
                ZoomIn => self.pdf_zoom(false, 0.25, cx),
                ZoomOut => self.pdf_zoom(false, -0.25, cx),
                _ => self.set_zoom(false, Zoom::Percent(1.), cx),
            },
            _ => {
                let activate = !matches!(
                    cmd,
                    Compile | CancelBuild | Draft | ZoomIn | ZoomOut | ResetZoom
                );
                self.in_project(w, cx, activate, move |s, w, cx| s.run_command(cmd, w, cx));
            }
        }
        cx.notify();
    }

    fn preview_key(&mut self, event: &KeystrokeEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let m = event.keystroke.modifiers;
        if key == "escape" {
            if self.pdf_window_menu() {
                self.menu = None;
            } else if self.preview.editing_page {
                self.preview.editing_page = false;
                self.preview.focus.focus(w, cx);
            } else if self.preview.capture {
                self.toggle_capture(w, cx);
            } else if !self.dismiss_selection(w, cx) {
                return;
            }
        } else if matches!(self.menu, Some((Popup::Compile, _)))
            && !m.modified()
            && matches!(key, "enter" | "space")
        {
            self.pdf_command(Command::Draft, w, cx);
        } else if (m.platform ^ m.control) && !m.alt {
            match key {
                "m" if m.shift => self.pdf_command(Command::Compile, w, cx),
                "x" if !m.shift && self.preview.focus.is_focused(w) => self.toggle_capture(w, cx),
                "c" if !m.shift && self.preview.focus.is_focused(w) && self.pdf_copy(false, cx) => {
                }
                "+" | "=" if m.shift || key == "+" => self.pdf_command(Command::ZoomIn, w, cx),
                "_" | "-" if m.shift || key == "_" => self.pdf_command(Command::ZoomOut, w, cx),
                _ => return,
            }
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}

// Read the workspace only when it changes or the viewport resizes. Reading
// it in Viewer::render would make GPUI route the editor's subscriptions,
// keyboard focus and asynchronous updates through the PDF window.
struct Content {
    palette: Palette,
    font_scale: f32,
    frame: frame::Frame,
    commands: Vec<Command>,
    menu: Option<dialog::PdfMenu>,
    selection: Option<selection::SelectionBar>,
}

impl Workspace {
    fn viewer_content(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Content {
        use Command::*;
        let commands = [
            DockPdf,
            Compile,
            CancelBuild,
            Draft,
            ExportPdf,
            Submit,
            ShowSettings,
            FocusEditor,
            FocusChat,
            Capture,
            Log,
            History,
            Metrics,
            ErrorReference,
            PaletteSearch,
            ZoomIn,
            ZoomOut,
            ResetZoom,
        ]
        .into_iter()
        .filter(|cmd| *cmd == DockPdf || self.dialog.is_none() && cmd.target(self, cx).is_some())
        .collect();
        Content {
            palette: self.p(w),
            font_scale: self.font_scale(),
            frame: self.pdf_frame(false, w, cx),
            commands,
            menu: self.pdf_window_menu().then(|| self.pdf_menu()).flatten(),
            selection: self.selection_bar(w, cx),
        }
    }
}

impl Viewer {
    fn remember(&self) {
        if let Err(error) = self.store.set(&self.key, &self.placement) {
            eprintln!("Could not save PDF window placement: {error}");
        }
    }

    fn moved(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.placement = Placement::read(w, cx, self.placement.title_bar);
        self.refresh(w, cx);
    }

    fn refresh(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.content = self.owner.update(cx, |s, cx| s.viewer_content(w, cx)).ok();
        cx.notify();
    }

    fn new(
        owner: WeakEntity<Workspace>,
        parent: AnyWindowHandle,
        key: String,
        store: Store,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let handle = w.window_handle();
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        // Measure once, before applying Prism's content zoom.
        let title_bar = if cfg!(target_os = "macos") {
            f32::from(w.bounds().size.height - w.viewport_size().height).max(0.)
        } else {
            0.
        };
        if let Some(workspace) = owner.upgrade() {
            workspace.update(cx, |s, cx| {
                s.pdf_opening = false;
                if s.quitting {
                    w.remove_window();
                    return;
                }
                #[cfg(prism_native_gpui)]
                w.set_content_zoom(s.settings.app_zoom, cx);
                s.preview.editing_page = false;
                s.preview.drag = None;
                let page = Preview::page_input(w, cx);
                let prompt = Workspace::new_selection_input(w, cx);
                if s.preview.selected.is_some() {
                    set_input(&prompt, value(&s.preview_prompt, cx), w, cx);
                }
                s.pdf_window = Some(PdfWindow {
                    handle,
                    parent,
                    docked_prompt: std::mem::replace(&mut s.preview_prompt, prompt),
                    docked_input: std::mem::replace(&mut s.preview.page_input, page),
                });
                if s.preview.can_capture() {
                    s.preview.focus.focus(w, cx);
                }
                cx.notify();
            });
            cx.observe_in(&workspace, w, |view, project, w, cx| {
                let settings = &project.read(cx).settings;
                if view.language != settings.language {
                    view.language = settings.language;
                    w.set_window_title(&project.read(cx).pdf_title());
                }
                #[cfg(prism_native_gpui)]
                if view.zoom != settings.app_zoom {
                    view.zoom = settings.app_zoom;
                    let zoom = view.zoom;
                    w.defer(cx, move |w, cx| w.set_content_zoom(zoom, cx));
                }
                view.refresh(w, cx);
            })
            .detach();
            cx.observe_release_in(&workspace, w, |_, _, w, _| w.remove_window())
                .detach();
        } else {
            w.remove_window();
        }
        cx.observe_window_appearance(w, Self::refresh).detach();
        cx.observe_window_bounds(w, Self::moved).detach();
        cx.observe_window_display(w, Self::moved).detach();
        cx.observe_window_activation(w, |view, w, cx| {
            if !w.is_window_active() {
                let _ = view.owner.update(cx, |s, cx| {
                    if s.pdf_window_menu() {
                        s.menu = None;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
        cx.on_app_quit(|view, _| {
            view.remember();
            async {}
        })
        .detach();
        cx.on_release(move |view, cx| {
            view.remember();
            let owner = view.owner.clone();
            cx.defer(move |cx| {
                let _ = owner.update(cx, |s, cx| s.reattach(handle, cx));
            });
        })
        .detach();
        let project = owner.clone();
        let keys = cx.intercept_keystrokes(move |event, w, cx| {
            if w.window_handle() == handle
                && !w.has_active_prompt()
                && !crate::menus::is_focused(event)
                && event.input_preference != InputPreference::CharacterInput
            {
                let _ = project.update(cx, |s, cx| s.preview_key(event, w, cx));
            }
        });
        Self {
            language: *cx.global::<crate::i18n::Language>(),
            #[cfg(prism_native_gpui)]
            zoom: owner
                .read_with(cx, |s, _| s.settings.app_zoom)
                .unwrap_or(1.),
            content: owner.update(cx, |s, cx| s.viewer_content(w, cx)).ok(),
            owner,
            focus,
            key,
            store,
            placement: Placement::read(w, cx, title_bar),
            _keys: keys,
        }
    }
}

impl Render for Viewer {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (Some(content), Some(owner)) = (&self.content, self.owner.upgrade()) else {
            return div();
        };
        let p = content.palette;
        let mut root = col()
            .relative()
            .size_full()
            .bg(p.right_panel)
            .font_family(FONT)
            .text_color(p.text)
            .text_size(px(UI_FONT_SIZE * content.font_scale))
            .line_height(px(UI_LINE_HEIGHT * content.font_scale))
            .track_focus(&self.focus)
            .key_context("PrismWorkspace")
            .on_action(|_: &crate::CloseWindow, w, _| w.remove_window())
            .map(|root| crate::menus::window(root, p, w, cx));
        for &cmd in &content.commands {
            let project = self.owner.clone();
            root = root.on_boxed_action(cmd.action(), move |_, w, cx| {
                let _ = project.update(cx, |s, cx| s.pdf_command(cmd, w, cx));
            });
        }
        root = root.child(content.frame.draw(p, w, &owner, cx));
        if let Some(menu) = content.menu {
            root = root.child(menu.draw(p, w, &owner));
        } else if let Some(bar) = &content.selection {
            root = root.child(bar.draw(p, w, &owner, cx));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::{Placement, fit, minimum};
    use gpui::{Bounds, point, px, size};

    #[test]
    fn restore_size_even_if_the_saved_display_is_missing() {
        let area = Bounds::new(point(px(48.), px(32.)), size(px(1200.), px(720.)));
        let saved = Placement {
            display: Some("external".into()),
            rect: [100., 72., 420., 608.],
            title_bar: 32.,
        };
        let size = size(px(420.), px(576.));
        assert_eq!(
            saved.restore(area, true),
            Bounds::new(point(px(100.), px(72.)), size)
        );
        assert_eq!(
            saved.restore(area, false),
            Bounds::new(point(px(438.), px(88.)), size)
        );
    }

    #[test]
    fn restore_within_the_display_work_area() {
        let area = Bounds::new(point(px(48.), px(32.)), size(px(1200.), px(720.)));
        let restored = fit(Some([100., 72., 540., 480.]), area);
        assert_eq!(
            restored,
            Bounds::new(point(px(100.), px(72.)), size(px(540.), px(480.)))
        );
        assert_eq!(fit(Some([-500., 1500., 1500., 900.]), area), area);
        let small = fit(Some([2400., -100., 10., 20.]), area);
        assert_eq!(small.size, minimum());
        assert_eq!(small.top(), area.top());
        assert_eq!(small.right(), area.right());
        assert_eq!(fit(Some([0., 4., f32::NAN, 0.]), area), fit(None, area));
        assert_eq!(fit(None, area).center(), area.center());
    }
}
