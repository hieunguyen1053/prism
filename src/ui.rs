use gpui::{prelude::*, *};
use gpui_component::input::{Input, InputState};
#[cfg(feature = "visual-tests")]
use std::time::Duration;

pub const FONT: &str = "Geist";
pub const MONO: &str = "Menlo";
pub const BLUE: u32 = 0x2563eb;
pub const FRAME_GAP: f32 = 8.;
pub const WORKSPACE_RADIUS: f32 = 18.;
pub const PANEL_RADIUS: f32 = WORKSPACE_RADIUS - FRAME_GAP;

pub fn hairline(w: &Window) -> Pixels {
    px(1. / w.scale_factor())
}

fn paint_frame(radius: f32, parent: Hsla, stroke: Option<Hsla>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let bounds = w.pixel_snap_bounds(bounds);
            let r = w.pixel_snap(px(radius));
            // The inner edge of this wide stroke follows the panel's corners.
            w.with_content_mask(Some(ContentMask { bounds }), |w| {
                w.paint_quad(quad(
                    bounds.dilate(r),
                    r * 2.,
                    transparent_black(),
                    r,
                    parent,
                    BorderStyle::Solid,
                ));
            });
            if let Some(stroke) = stroke {
                w.paint_quad(quad(
                    bounds,
                    r,
                    transparent_black(),
                    hairline(w),
                    stroke,
                    BorderStyle::Solid,
                ));
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// Restore the parent's color in the exposed rounded corners that GPUI clips
/// as a rectangle. This keeps inset surfaces rounded without adding another box.
pub fn frame_mask(radius: f32, parent: Hsla) -> impl IntoElement {
    paint_frame(radius, parent, None)
}

/// Restore rounded corners and draw a one-pixel outline without moving children.
pub fn frame_edge(radius: f32, parent: Hsla, stroke: Hsla) -> impl IntoElement {
    paint_frame(radius, parent, Some(stroke))
}
#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub app: Hsla,
    pub side: Hsla,
    pub code: Hsla,
    pub conversation: Hsla,
    pub composer: Hsla,
    pub chat_border: Hsla,
    pub panel: Hsla,
    pub panel_control: Hsla,
    pub text: Hsla,
    pub secondary: Hsla,
    pub muted: Hsla,
    pub border: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
    pub nav: Hsla,
    pub btn: Hsla,
    pub btn_text: Hsla,
    pub card: Hsla,
}
impl Palette {
    pub fn for_theme(mode: &str, w: &Window) -> Self {
        let dark = mode == "Dark"
            || (mode == "System"
                && matches!(
                    w.appearance(),
                    WindowAppearance::Dark | WindowAppearance::VibrantDark
                ));
        let c = |light, d| -> Hsla { rgb(if dark { d } else { light }).into() };
        Self {
            dark,
            app: c(0xf3f2ee, 0x050505),
            side: c(0xe7e5df, 0x171717),
            code: c(0xffffff, 0x0b0b0d),
            conversation: c(0xf6f5f1, 0x1e2127),
            composer: c(0xeeede8, 0x17191d),
            chat_border: c(0xdedcd4, 0x353940),
            panel: c(0xd6d4ce, 0x171717),
            panel_control: c(0xffffff, 0x2c2c2e),
            text: c(0x111111, 0xffffff),
            secondary: c(0x6b6b6b, 0xa1a1aa),
            muted: c(0x737373, 0xa1a1aa),
            nav: c(0x3d3d3d, 0xa1a1aa),
            border: c(0, 0xffffff).opacity(0.08),
            hover: c(0, 0xffffff).opacity(if dark { 0.05 } else { 0.04 }),
            active: c(0, 0xffffff).opacity(if dark { 0.08 } else { 0.06 }),
            btn: c(0x171717, 0xe5e5e5),
            btn_text: c(0xffffff, 0x111111),
            card: c(0xffffff, 0x171717),
        }
    }
    pub fn apply(self, w: &mut Window, cx: &mut App) {
        use gpui_component::{Theme, ThemeMode};
        Theme::change(
            if self.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(w),
            cx,
        );
        Theme::update(cx, |t| {
            t.font_family = FONT.into();
            t.mono_font_family = MONO.into();
            t.foreground = self.text;
            t.background = self.code;
            t.muted_foreground = self.muted;
            let editor = &mut std::sync::Arc::make_mut(&mut t.highlight_theme).style;
            editor.editor_background =
                Some(rgb(if self.dark { 0x282c34 } else { 0xffffff }).into());
            editor.editor_active_line =
                Some(rgb(if self.dark { 0x2c313c } else { 0xf2fbff }).into());
            editor.editor_gutter_background = Some(transparent_black());
        });
    }
}

pub fn col() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}
pub fn row() -> Div {
    div().flex().flex_row().items_center().min_w_0()
}
pub fn center() -> Div {
    row().justify_center()
}
pub fn spacer() -> Div {
    div().flex_1().min_w_0().min_h_0()
}
pub fn label(s: impl Into<SharedString>, font: f32, height: f32) -> Div {
    div()
        .text_size(px(font))
        .line_height(px(height))
        .child(s.into())
}
pub fn title(s: impl Into<SharedString>) -> Div {
    label(s, 14., 20.).font_weight(FontWeight::MEDIUM)
}
pub fn icon(name: &str, size: f32) -> gpui_component::Icon {
    gpui_component::Icon::default()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .flex_shrink_0()
}
pub fn button(id: impl Into<ElementId>) -> Stateful<Div> {
    center()
        .id(id)
        .flex_shrink_0()
        .cursor_pointer()
        .text_size(px(14.))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .gap(px(8.))
        .rounded_full()
        .active(|s| s.opacity(0.74))
}
pub fn icon_btn(id: impl Into<ElementId>, name: &str, p: Palette) -> Stateful<Div> {
    button(id)
        .size(px(32.))
        .text_color(p.nav)
        .hover(move |s| s.bg(p.hover).text_color(p.text))
        .child(icon(name, 14.))
}
pub fn tip(s: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let s = s.into();
    move |window, cx| gpui_component::tooltip::Tooltip::new(s.clone()).build(window, cx)
}
pub fn panel_shadows() -> [BoxShadow; 2] {
    [
        BoxShadow::new(px(0.), px(14.), rgba(0x0f172a29).into()).blur_radius(px(16.)),
        BoxShadow::new(px(0.), px(6.), rgba(0x0f172a14).into()).blur_radius(px(6.)),
    ]
}
pub fn overlay() -> Div {
    center()
        .absolute()
        .inset_0()
        .size_full()
        .occlude()
        .bg(rgba(0x00000044))
}
pub fn field(s: &Entity<InputState>, p: Palette) -> Div {
    row()
        .w_full()
        .h(px(36.))
        .rounded(px(10.))
        .bg(p.code)
        .border_1()
        .border_color(p.border)
        .px(px(10.))
        .child(
            Input::new(s)
                .p_0()
                .appearance(false)
                .bordered(false)
                .text_size(px(14.)),
        )
}
pub fn paths<T: 'static>(
    dirs: bool,
    multi: bool,
    w: &Window,
    cx: &Context<T>,
    f: impl FnOnce(&mut T, Vec<std::path::PathBuf>, &mut Window, &mut Context<T>) + 'static,
) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: !dirs,
        directories: dirs,
        multiple: multi,
        prompt: None,
    });
    cx.spawn_in(w, async move |this, cx| {
        if let Ok(Ok(Some(paths))) = rx.await
            && !paths.is_empty()
        {
            let _ = this.update_in(cx, |v, w, cx| {
                f(v, paths, w, cx);
                cx.notify()
            });
        }
    })
    .detach();
}

pub fn open_options(width: f32, height: f32) -> WindowOptions {
    WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some("Prism".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(18.), px(18.))),
        }),
        window_min_size: Some(size(px(width.min(800.)), px(height.min(600.)))),
        app_id: Some("com.logitropic.prism".into()),
        use_display_p3: false,
        ..Default::default()
    }
}
pub fn drag_area() -> Stateful<Div> {
    div()
        .id("title-drag")
        .on_mouse_down(MouseButton::Left, |e, w, _| {
            if e.click_count == 2 {
                w.zoom_window()
            } else {
                w.start_window_move()
            }
        })
}

#[cfg(feature = "visual-tests")]
pub fn scene() -> String {
    std::env::var("PRISM_SCENE").unwrap_or_default()
}
#[cfg(feature = "visual-tests")]
pub fn capture(w: &Window, cx: &mut App) {
    if scene() == "exercise" {
        return;
    }
    if let Ok(path) = std::env::var("PRISM_SCREENSHOT") {
        w.spawn(cx, async move |cx| {
            let delay = std::env::var("PRISM_DELAY_MS")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(900);
            let start = std::time::Instant::now();
            while start.elapsed().as_millis() < (delay as u128) {
                cx.background_executor()
                    .timer(Duration::from_millis(55))
                    .await;
                if cx
                    .update(|w, cx| {
                        w.refresh();
                        w.draw(cx).clear(cx)
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = cx.update(|w, cx| {
                w.render_to_image()
                    .expect("capture native frame")
                    .save(path)
                    .expect("save native frame");
                cx.quit();
            });
        })
        .detach()
    }
}

/// A transient, downsampled copy of this window's own rendered frame for modal backdrops.
/// No screen capture permissions, external windows or filesystem are involved.
pub fn backdrop(window: &Window) -> Option<std::sync::Arc<RenderImage>> {
    let src = window.render_to_image().ok()?;
    let w = (f32::from(window.viewport_size().width) / 3.).ceil() as u32;
    let h = (f32::from(window.viewport_size().height) / 3.).ceil() as u32;
    if w < 1 || h < 1 {
        return None;
    }
    let pixels = image::imageops::thumbnail(&src, w, h);
    let mut buf = image::imageops::fast_blur(&pixels, 2.1);
    for p in buf.pixels_mut() {
        p.0.swap(0, 2);
    }
    Some(std::sync::Arc::new(RenderImage::new([image::Frame::new(
        buf,
    )])))
}
pub fn shade(blur: &Option<std::sync::Arc<RenderImage>>) -> Div {
    center()
        .absolute()
        .inset_0()
        .size_full()
        .occlude()
        .when_some(blur.clone(), |d, frame| {
            d.child(
                img(frame)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            )
        })
        .child(div().absolute().inset_0().size_full().bg(rgba(0x00000044)))
}
