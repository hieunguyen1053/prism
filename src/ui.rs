#[cfg(test)]
mod tests;

use gpui::{prelude::*, *};
use gpui_component::Sizable as _;
use gpui_component::button::{Button, ButtonRounded, ButtonVariants as _};
use gpui_component::input::{Input, InputState, TextareaState};
#[cfg(feature = "visual-tests")]
use std::time::Duration;

pub const FONT: &str = "Geist";
pub const MONO: &str = "Geist Mono";
pub const UI_FONT_SIZE: f32 = 14.;
pub const UI_LINE_HEIGHT: f32 = 20.;
pub const CONTROL_HEIGHT: f32 = 36.;
pub const COMPACT_HEIGHT: f32 = 30.;
pub const CONTROL_RADIUS: f32 = 8.;
pub const DIALOG_RADIUS: f32 = 18.;
pub const ICON_BUTTON_SIZE: f32 = 32.;
pub const CHAT_COMPOSER_RADIUS: f32 = 22.;
pub const CHAT_BUBBLE_RADIUS: f32 = 20.;
pub const FRAME_GAP: f32 = 8.;
pub const WORKSPACE_RADIUS: f32 = 18.;
pub const PANEL_RADIUS: f32 = WORKSPACE_RADIUS - FRAME_GAP;

pub fn hairline(w: &Window) -> Pixels {
    px(1. / w.scale_factor())
}

/// Restore rounded corners and draw a one-pixel outline without moving children.
pub fn frame_edge(radius: f32, parent: Hsla, stroke: Hsla) -> impl IntoElement {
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
            w.paint_quad(quad(
                bounds,
                r,
                transparent_black(),
                hairline(w),
                stroke,
                BorderStyle::Solid,
            ));
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// Semantic colors shared with the static site. Both themes are embedded
/// in the executable and decoded once. Platform surfaces stay in Palette.
#[derive(serde::Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Colors {
    pub app: Hsla,
    pub text: Hsla,
    pub secondary: Hsla,
    pub muted: Hsla,
    pub input_border: Hsla,
    pub focus: Hsla,
    pub accent: Hsla,
    pub selected: Hsla,
    pub success: Hsla,
    pub success_bg: Hsla,
    pub warning: Hsla,
    pub warning_bg: Hsla,
    pub danger: Hsla,
    pub danger_bg: Hsla,
    pub btn: Hsla,
    pub btn_text: Hsla,
}

impl Colors {
    fn for_mode(dark: bool) -> &'static Self {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Themes {
            light: Colors,
            dark: Colors,
        }
        static THEMES: std::sync::LazyLock<Themes> = std::sync::LazyLock::new(|| {
            serde_json::from_str(include_str!("../assets/palette.json"))
                .expect("valid bundled Prism palette")
        });
        if dark { &THEMES.dark } else { &THEMES.light }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    colors: &'static Colors,
    pub dark: bool,
    pub side: Hsla,
    pub code: Hsla,
    pub conversation: Hsla,
    pub composer: Hsla,
    pub user_message: Hsla,
    pub user_message_text: Hsla,
    pub chat_border: Hsla,
    pub border_heavy: Hsla,
    pub border_light: Hsla,
    pub panel: Hsla,
    pub right_panel: Hsla,
    pub panel_control: Hsla,
    pub border: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
    pub nav: Hsla,
    pub card: Hsla,
}

impl std::ops::Deref for Palette {
    type Target = Colors;

    fn deref(&self) -> &Self::Target {
        self.colors
    }
}

impl Palette {
    /// The paper can stay white in dark mode or be inverted in light mode.
    pub fn paper_accent(inverted: bool) -> Hsla {
        Colors::for_mode(inverted).accent
    }

    pub fn for_theme(mode: &str, w: &Window) -> Self {
        let dark = mode == "Dark"
            || (mode == "System"
                && matches!(
                    w.appearance(),
                    WindowAppearance::Dark | WindowAppearance::VibrantDark
                ));
        Self::new(dark)
    }

    // Opaque foregrounds keep small text readable on nested surfaces. Use
    // neutral overlays for transient interaction and blue for selection.
    fn new(dark: bool) -> Self {
        let c = |light, dark_color| -> Hsla { rgb(if dark { dark_color } else { light }).into() };
        let colors = Colors::for_mode(dark);
        let text = colors.text;
        let black: Hsla = rgb(0x000000).into();
        let white: Hsla = rgb(0xffffff).into();
        let border = if dark {
            white.opacity(0.08)
        } else {
            text.opacity(0.08)
        };
        let border_heavy = if dark {
            white.opacity(0.16)
        } else {
            text.opacity(0.12)
        };
        let border_light = if dark {
            white.opacity(0.04)
        } else {
            text.opacity(0.05)
        };
        let hover = if dark {
            white.opacity(0.08)
        } else {
            text.opacity(0.05)
        };
        let active = if dark {
            white.opacity(0.12)
        } else {
            text.opacity(0.09)
        };
        Self {
            dark,
            colors,
            side: c(0xf7f8fa, 0x181818),
            code: c(0xffffff, 0x212121),
            conversation: colors.app,
            composer: c(0xffffff, 0x282828),
            user_message: if dark {
                white.opacity(0.08)
            } else {
                black.opacity(0.05)
            },
            user_message_text: c(0x0d0d0d, 0xf2f2f2),
            chat_border: border,
            border_heavy,
            border_light,
            panel: c(0xededed, 0x212121),
            right_panel: c(0xededed, 0x1c1c1c),
            panel_control: c(0xffffff, 0x282828),
            nav: colors.secondary,
            border,
            hover,
            active,
            card: c(0xffffff, 0x282828),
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
            t.radius = px(CONTROL_RADIUS);
            t.radius_lg = px(DIALOG_RADIUS);

            t.background = self.card;
            t.foreground = self.text;
            t.border = self.border;
            t.input = self.input_border;
            t.popover = self.card;
            t.popover_foreground = self.text;
            t.secondary = self.panel_control;
            t.secondary_foreground = self.secondary;
            t.muted = self.panel;
            t.muted_foreground = self.muted;
            t.accent = self.hover;
            t.accent_foreground = self.text;
            t.sidebar = self.side;
            t.sidebar_foreground = self.nav;
            t.sidebar_border = self.border_light;
            t.sidebar_accent = self.selected;
            t.sidebar_accent_foreground = self.accent;
            t.colors.list = self.code;
            t.list_hover = self.hover;
            t.list_active = self.selected;
            t.list_active_border = self.accent;
            t.tab_bar = self.side;
            t.tab_bar_segmented = transparent_black();
            t.tab = self.side;
            t.tab_active = self.panel_control;
            t.tab_foreground = self.nav;
            t.tab_active_foreground = self.text;

            t.button = transparent_black();
            t.button_foreground = self.text;
            t.button_hover = self.hover;
            t.button_active = self.active;

            let primary = self.btn;
            let primary_foreground = self.btn_text;
            let primary_hover = rgb(if self.dark { 0xededed } else { 0x303030 }).into();
            let primary_active = rgb(if self.dark { 0xcdcdcd } else { 0x414141 }).into();
            t.primary = primary;
            t.primary_hover = primary_hover;
            t.primary_active = primary_active;
            t.primary_foreground = primary_foreground;
            t.button_primary = primary;
            t.button_primary_hover = primary_hover;
            t.button_primary_active = primary_active;
            t.button_primary_foreground = primary_foreground;
            t.button_secondary = self.panel_control;
            t.button_secondary_hover = self.hover;
            t.button_secondary_active = self.active;
            t.button_secondary_foreground = self.text;
            t.info = self.accent;
            t.info_foreground = self.btn_text;
            t.success = self.success;
            t.success_foreground = self.btn_text;
            t.warning = self.warning;
            t.warning_foreground = self.btn_text;
            t.danger = self.danger;
            t.danger_foreground = self.btn_text;
            t.button_danger = self.danger;
            t.button_danger_foreground = self.btn_text;
            t.button_danger_hover = rgb(if self.dark { 0xffb3b7 } else { 0x961b28 }).into();
            t.button_danger_active = rgb(if self.dark { 0xffc5c8 } else { 0x811521 }).into();
            t.danger_hover = t.button_danger_hover;
            t.danger_active = t.button_danger_active;
            t.ring = self.focus;
            t.link = self.accent;
            t.link_hover = self.accent;

            // Keep client-side frame color in sync with the active GPUI theme.
            t.window_border = self.border;
            let editor = &mut std::sync::Arc::make_mut(&mut t.highlight_theme).style;
            editor.editor_background = Some(self.code);
            editor.editor_active_line = Some(self.hover);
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

pub fn result_list(id: &'static str, name: &'static str) -> Stateful<Div> {
    col().id(id).role(Role::ListBox).aria_label(name)
}

/// A pointer moving over the current keyboard selection must not hide it.
pub fn result_row(id: impl Into<ElementId>, selected: bool, p: Palette) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::ListBoxOption)
        .aria_selected(selected)
        .rounded(px(CONTROL_RADIUS))
        .cursor_pointer()
        .when(selected, |r| r.bg(p.selected).text_color(p.accent))
        .when(!selected, |r| r.hover(move |r| r.bg(p.hover)))
}

// Update hints in place so an open form retains selection, undo and IME state.
pub fn localized_input(
    key: &'static str,
    w: &mut Window,
    cx: &mut Context<InputState>,
) -> InputState {
    cx.observe_global_in::<crate::i18n::Language>(w, move |state, w, cx| {
        state.set_placeholder(tr!(key), w, cx);
    })
    .detach();
    InputState::new(w, cx).placeholder(tr!(key))
}

pub fn localized_textarea(
    key: &'static str,
    w: &mut Window,
    cx: &mut Context<TextareaState>,
) -> TextareaState {
    cx.observe_global_in::<crate::i18n::Language>(w, move |state, w, cx| {
        state.set_placeholder(tr!(key), w, cx);
    })
    .detach();
    TextareaState::new(w, cx).placeholder(tr!(key))
}

// The same set of tabs can need very different amounts of space after a
// language change. Measure with GPUI's font fallback and cached line layout.
pub fn label_width(text: impl Into<SharedString>, size: f32, w: &Window) -> f32 {
    let text = text.into();
    let mut run = w.text_style().to_run(text.len());
    run.font.family = FONT.into();
    run.font.weight = FontWeight::MEDIUM;
    w.text_system()
        .shape_line(text, px(size), &[run], None)
        .width
        .into()
}

pub fn label(s: impl Into<SharedString>, font: f32, height: f32) -> Div {
    div()
        .text_size(px(font))
        .line_height(px(height))
        .child(s.into())
}
pub fn title(s: impl Into<SharedString>) -> Div {
    label(s, UI_FONT_SIZE, UI_LINE_HEIGHT).font_weight(FontWeight::MEDIUM)
}
pub fn icon(name: &str, size: f32) -> gpui_component::Icon {
    gpui_component::Icon::default()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .flex_shrink_0()
}
pub fn button(id: impl Into<ElementId>) -> Button {
    Button::new(id)
        .ghost()
        .rounded(ButtonRounded::Size(px(999.)))
        .text_size(px(UI_FONT_SIZE))
        .line_height(px(UI_LINE_HEIGHT))
        .font_weight(FontWeight::MEDIUM)
        .gap(px(8.))
        .cursor_pointer()
}
pub fn primary_button(id: impl Into<ElementId>) -> Button {
    button(id).primary().h(px(CONTROL_HEIGHT)).px(px(16.))
}
pub fn secondary_button(id: impl Into<ElementId>, p: Palette) -> Button {
    button(id)
        .h(px(CONTROL_HEIGHT))
        .px(px(16.))
        .border_1()
        .border_color(p.border_heavy)
}
pub fn danger_button(id: impl Into<ElementId>) -> Button {
    button(id).danger().h(px(CONTROL_HEIGHT)).px(px(16.))
}

pub fn unsaved_dot(p: Palette) -> Div {
    div()
        .size(px(7.))
        .flex_shrink_0()
        .rounded_full()
        .bg(p.accent)
}

pub fn icon_btn(id: impl Into<ElementId>, name: &str, _p: Palette) -> Button {
    Button::new(id)
        .ghost()
        .compact()
        .xsmall()
        .size(px(ICON_BUTTON_SIZE))
        .rounded(ButtonRounded::Size(px(ICON_BUTTON_SIZE / 2.)))
        .icon(icon(name, 14.))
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
pub fn composer_shadows(p: Palette) -> Vec<BoxShadow> {
    if p.dark {
        vec![
            BoxShadow::new(px(0.), px(0.), rgba(0xffffff33).into())
                .blur_radius(px(1.))
                .inset(),
        ]
    } else {
        vec![
            BoxShadow::new(px(0.), px(0.), rgba(0x0000000a).into()).spread_radius(px(1.)),
            BoxShadow::new(px(0.), px(2.), rgba(0x0000000a).into()).blur_radius(px(8.)),
            BoxShadow::new(px(0.), px(4.), rgba(0x00000006).into())
                .blur_radius(px(80.))
                .spread_radius(px(8.)),
        ]
    }
}
fn content_overlay() -> Div {
    center()
        .absolute()
        .inset_0()
        .top(px(crate::menus::height()))
        .occlude()
}
pub fn overlay() -> Div {
    content_overlay().bg(rgba(0x00000044))
}
// Let the native input own its border, focus ring and hit area, including
// the space around a prefix icon. The outer row only reserves layout space.
pub fn field_input(s: &Entity<InputState>, p: Palette) -> Input {
    Input::new(s)
        .min_h(px(CONTROL_HEIGHT))
        .bg(p.code)
        .rounded(px(CONTROL_RADIUS))
        .text_size(px(UI_FONT_SIZE))
}
pub fn field(s: &Entity<InputState>, p: Palette) -> Div {
    row()
        .w_full()
        .h(px(CONTROL_HEIGHT))
        .child(field_input(s, p))
}
pub fn search_field(s: &Entity<InputState>, p: Palette) -> Div {
    row().w_full().h(px(CONTROL_HEIGHT)).child(
        field_input(s, p)
            .prefix(icon("search", 16.).text_color(p.muted))
            .cleanable(true),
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
            appears_transparent: cfg!(target_os = "macos"),
            traffic_light_position: cfg!(target_os = "macos").then_some(point(px(18.), px(18.))),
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
    let h = (crate::menus::content_height(window) / 3.).ceil() as u32;
    if w < 1 || h < 1 {
        return None;
    }
    let offset = (crate::menus::height() * window.scale_factor()).round() as u32;
    let content = image::imageops::crop_imm(
        &src,
        0,
        offset,
        src.width(),
        src.height().saturating_sub(offset),
    );
    let pixels = image::imageops::thumbnail(&*content, w, h);
    let mut buf = image::imageops::fast_blur(&pixels, 2.1);
    for p in buf.pixels_mut() {
        p.0.swap(0, 2);
    }
    Some(std::sync::Arc::new(RenderImage::new([image::Frame::new(
        buf,
    )])))
}
pub fn shade(blur: &Option<std::sync::Arc<RenderImage>>) -> Div {
    content_overlay()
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
