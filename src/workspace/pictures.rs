use super::*;
impl Workspace {
    fn apply_crop(&mut self, index: usize, cx: &mut Context<Self>) -> Result<()> {
        let t = &mut self.tabs[index];
        let region = t.crop.context("No crop selection")?;
        let src = t.image.as_ref().context("No image")?;
        let image = image::load_from_memory(src.bytes())?.into_rgba8();
        let png = pdf::crop_png(&image, region)?;
        let file = project::project_path(&self.root, &t.rel)?;
        let output = image::load_from_memory(&png)?;
        let mut dest = std::io::Cursor::new(Vec::new());
        let fmt = image::ImageFormat::from_path(&file)?;
        if fmt == image::ImageFormat::Jpeg {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut dest, 92)
                .encode_image(&output.to_rgb8())?;
        } else {
            output.write_to(&mut dest, fmt)?;
        }
        ensure!(
            fs::read(&file)? == src.bytes(),
            "Image changed on disk. Reopen it before cropping."
        );
        history::snapshot(&self.root, "[edit] Before image crop")?;
        project::atomic_write(&file, dest.get_ref())?;
        t.image_size = Some((output.width() as f32, output.height() as f32));
        t.crop = None;
        t.crop_from = None;
        src.clone().remove_asset(cx);
        t.image = Some(Arc::new(Image::from_bytes(src.format(), dest.into_inner())));
        self.record("[edit] Cropped image", cx);
        self.msg("Image cropped and saved", false, cx);
        cx.notify();
        Ok(())
    }
}

use pdf::Region;
use std::sync::LazyLock;

pub(super) static EDITORS: LazyLock<Vec<ExternalEditor>> = LazyLock::new(|| {
    [
        ("Cursor", "Cursor.app", "cursor"),
        ("VS Code", "Visual Studio Code.app", "code"),
        ("Zed", "Zed.app", "zed"),
        ("Sublime Text", "Sublime Text.app", "subl"),
    ]
    .into_iter()
    .filter_map(|(name, app, cli)| {
        let path = locate_editor(app, cli)?;
        Some(ExternalEditor { name, path })
    })
    .collect()
});

#[cfg(target_os = "macos")]
fn locate_editor(app: &str, cli: &str) -> Option<PathBuf> {
    let bundle = [
        Some(PathBuf::from("/Applications")),
        dirs::home_dir().map(|p| p.join("Applications")),
    ]
    .into_iter()
    .flatten()
    .map(|dir| dir.join(app))
    .find(|path| path.is_dir());
    bundle.or_else(|| locate_on_path(cli))
}

#[cfg(target_os = "linux")]
fn locate_editor(_app: &str, cli: &str) -> Option<PathBuf> {
    locate_on_path(cli)
}

#[cfg(target_os = "windows")]
fn locate_editor(app: &str, cli: &str) -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from);
    let known = match cli {
        "code" => local.map(|p| p.join("Programs/Microsoft VS Code/Code.exe")),
        "cursor" => local.map(|p| p.join("Programs/Cursor/Cursor.exe")),
        "zed" => local.map(|p| p.join("Programs/Zed/Zed.exe")),
        "subl" => program_files.map(|p| p.join("Sublime Text/subl.exe")),
        _ => None,
    };
    known
        .filter(|path| path.is_file())
        .or_else(|| locate_on_path(&format!("{cli}.exe")))
}

fn locate_on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|path| path.is_absolute())
        .map(|path| path.join(name))
        .find(|path| path.is_file())
}
pub(super) struct ExternalEditor {
    pub name: &'static str,
    path: PathBuf,
}

pub(super) const SCALES: [f32; 8] = [0.5, 0.75, 1., 1.25, 1.5, 2., 3., 4.];

type Pair = (f32, f32);
const HANDLES: [(i8, i8); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
];

#[derive(Clone, Copy)]
enum Gesture {
    Start,
    Move,
    Resize(i8, i8),
}
#[derive(Clone, Copy)]
pub(super) struct CropDrag {
    area: Region,
    from: Pair,
    action: Gesture,
}

fn handle_point(area: Region, h: i8, v: i8) -> Pair {
    (
        area.x + area.w * (h + 1) as f32 / 2.,
        area.y + area.h * (v + 1) as f32 / 2.,
    )
}
fn dims(area: Region, scale: f32) -> Region {
    Region {
        x: area.x * scale,
        y: area.y * scale,
        w: area.w * scale,
        h: area.h * scale,
    }
}

impl CropDrag {
    fn new(area: Region, from: Pair, scale: f32) -> Self {
        let mut action = Gesture::Start;
        if area.w > 0. && area.h > 0. {
            if (area.x..=area.x + area.w).contains(&from.0)
                && (area.y..=area.y + area.h).contains(&from.1)
            {
                action = Gesture::Move;
            }
            for (h, v) in HANDLES {
                let (x, y) = handle_point(area, h, v);
                if (x - from.0).abs() * scale <= 5. && (y - from.1).abs() * scale <= 5. {
                    action = Gesture::Resize(h, v);
                    break;
                }
            }
        }
        Self { area, from, action }
    }
    fn updated(self, at: Pair, (width, height): Pair, scale: f32) -> Region {
        let r = self.area;
        let (dx, dy) = (at.0 - self.from.0, at.1 - self.from.1);
        let minimum = 10. / scale;
        let resize = |origin: f32, len: f32, extent: f32, dir: i8, delta: f32| {
            let min = minimum.min(len);
            match dir {
                -1 => {
                    let p = (origin + delta).clamp(0., (origin + len - min).max(0.));
                    (p, origin + len - p)
                }
                1 => (origin, (len + delta).clamp(min, (extent - origin).max(min))),
                _ => (origin, len),
            }
        };
        match self.action {
            Gesture::Start => {
                Region::between(self.from, (at.0.clamp(0., width), at.1.clamp(0., height)))
            }
            Gesture::Move => Region {
                x: (r.x + dx).clamp(0., (width - r.w).max(0.)),
                y: (r.y + dy).clamp(0., (height - r.h).max(0.)),
                ..r
            },
            Gesture::Resize(h, v) => {
                let (x, w) = resize(r.x, r.w, width, h, dx);
                let (y, h) = resize(r.y, r.h, height, v, dy);
                Region { x, y, w, h }
            }
        }
    }
}
impl Workspace {
    pub(super) fn external_editor(&mut self, index: usize, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(editor) = EDITORS.get(index) else {
            return;
        };
        let Some(tab) = self.active_tab() else { return };
        let file = match project::project_path(&self.root, &tab.rel) {
            Ok(f) => f,
            Err(e) => {
                self.error(e, cx);
                return;
            }
        };
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_spawn(async move {
                    use std::process::{Command, Stdio};
                    #[cfg(target_os = "macos")]
                    let mut launcher = if editor.path.is_dir() {
                        let mut c = Command::new("/usr/bin/open");
                        c.arg("-a").arg(&editor.path);
                        c
                    } else {
                        Command::new(&editor.path)
                    };
                    #[cfg(not(target_os = "macos"))]
                    let mut launcher = Command::new(&editor.path);
                    launcher
                        .args([root, file])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                })
                .await;
            if !outcome.is_ok_and(|s| s.success()) {
                let _ = this.update(cx, |s, cx| {
                    s.msg(format!("Could not open {}.", editor.name), true, cx)
                });
            }
        })
        .detach();
        cx.notify()
    }
    pub(super) fn image_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        if let Some(i) = self.active
            && self.tabs[i].kind == Kind::Image
        {
            self.tabs[i].image_zoom = zoom.clamp(0.25, 4.);
            cx.notify();
        }
    }
    pub(super) fn toggle_crop(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = self.active {
            let t = &mut self.tabs[i];
            t.crop_from = None;
            t.crop = t.crop.is_none().then(Region::default);
            cx.notify()
        }
    }
    pub(super) fn image_toolbar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = self.active_tab().unwrap();
        let zoom = t.image_zoom;
        let can_crop = t.image_size.is_some()
            && t.image
                .as_ref()
                .is_some_and(|im| !matches!(im.format(), ImageFormat::Svg | ImageFormat::Gif));
        let mut strip = row()
            .w_full()
            .px(px(8.))
            .h(px(64.))
            .flex_shrink_0()
            .gap(px(2.))
            .border_b_1()
            .border_color(p.border)
            .text_color(p.secondary)
            .child(icon("image", 16.))
            .child(
                label(basename(&t.rel).to_owned(), 12., 16.)
                    .ml(px(2.))
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM),
            );
        for (id, sym, change, disabled) in [
            ("image-out", "minus", -0.25, zoom <= 0.25),
            ("image-in", "plus", 0.25, zoom >= 4.),
        ] {
            strip = strip.child(
                icon_btn(id, sym, p)
                    .when(change < 0., |s| s.size(px(24.)))
                    .when(disabled, |s| s.opacity(0.45))
                    .on_click(cx.listener(move |s, _, _, cx| s.image_zoom(zoom + change, cx))),
            );
        }
        strip = strip.child(
            button("image-level")
                .h(px(24.))
                .px(px(9.))
                .text_size(px(12.))
                .border_1()
                .border_color(p.border)
                .child(format!("{:.0}%", zoom * 100.))
                .child(icon("chevron-down", 14.))
                .on_click(cx.listener(|v, e: &ClickEvent, _, cx| {
                    v.menu(Popup::ImageZoom, e.position(), cx)
                })),
        );
        if can_crop {
            strip = strip
                .child(div().mx(px(4.)).h(px(19.)).w(px(1.)).bg(p.border))
                .child(
                    button("crop")
                        .gap(px(4.))
                        .h(px(24.))
                        .px(px(8.))
                        .text_size(px(12.))
                        .when(t.crop.is_some(), |s| s.bg(p.btn).text_color(p.btn_text))
                        .when(t.crop.is_none(), |s| s.hover(move |d| d.bg(p.hover)))
                        .child(icon("crop", 14.))
                        .child("Crop")
                        .on_click(cx.listener(|v, _, _, cx| v.toggle_crop(cx))),
                );
        }
        if !EDITORS.is_empty() {
            let tip_text = if EDITORS.len() == 1 {
                format!("Open in {}", EDITORS[0].name)
            } else {
                "Open in Editor".to_string()
            };
            strip = strip.child(
                icon_btn("open-editor", "external-link", p)
                    .tooltip(tip(tip_text))
                    .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                        if EDITORS.len() == 1 {
                            s.external_editor(0, cx)
                        } else {
                            s.menu(Popup::OpenEditor, e.position(), cx)
                        }
                    })),
            );
        }
        strip
    }
}

impl Workspace {
    fn crop_controls(
        &self,
        index: usize,
        region: Region,
        extent: Pair,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let (dw, dh) = extent;
        let Region { x, y, w, h } = region;
        let mut overlay = div().absolute().inset_0().size_full();
        for (left, top, width, height) in [
            (0., 0., dw, y),
            (0., y + h, dw, dh - y - h),
            (0., y, x, h),
            (x + w, y, dw - x - w, h),
        ] {
            overlay = overlay.child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(width.max(0.)))
                    .h(px(height.max(0.)))
                    .bg(rgba(0x00000080)),
            );
        }
        overlay = overlay.child(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .cursor(CursorStyle::OpenHand)
                .border_2()
                .border_color(rgba(0xffffffe6)),
        );
        for (a, b) in HANDLES {
            let (left, top) = handle_point(region, a, b);
            let cursor = match (a, b) {
                (0, _) => CursorStyle::ResizeUpDown,
                (_, 0) => CursorStyle::ResizeLeftRight,
                _ if a == b => CursorStyle::ResizeUpLeftDownRight,
                _ => CursorStyle::ResizeUpRightDownLeft,
            };
            overlay = overlay.child(
                div()
                    .absolute()
                    .left(px(left - 5.))
                    .top(px(top - 5.))
                    .size(px(10.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(rgb(0x9ca3af))
                    .bg(rgb(0xffffff))
                    .shadow_sm()
                    .cursor(cursor),
            );
        }
        if self.tabs[index].crop_from.is_none() {
            let left = (x + w / 2. - 86.).clamp(0., (dw - 172.).max(0.));
            let top = if y + h + 46. > dh && y > 46. {
                y - 46.
            } else {
                y + h + 8.
            };
            overlay = overlay.child(
                row()
                    .occlude()
                    .absolute()
                    .top(px(top))
                    .left(px(left))
                    .gap(px(4.))
                    .p(px(4.))
                    .rounded(px(8.))
                    .bg(p.card)
                    .shadow_lg()
                    .text_color(p.text)
                    .border_1()
                    .border_color(p.border)
                    .cursor_default()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        button("apply-crop")
                            .px(px(10.))
                            .gap(px(4.))
                            .h(px(28.))
                            .text_size(px(12.))
                            .bg(p.btn)
                            .text_color(p.btn_text)
                            .child(icon("check", 14.))
                            .child("Apply")
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Err(e) = v.apply_crop(index, cx) {
                                    v.error(e, cx)
                                }
                            })),
                    )
                    .child(
                        button("cancel-crop")
                            .px(px(10.))
                            .gap(px(4.))
                            .h(px(28.))
                            .text_size(px(12.))
                            .child(icon("x", 14.))
                            .child("Cancel")
                            .on_click(cx.listener(move |v, _, _, cx| v.toggle_crop(cx))),
                    ),
            );
        }
        overlay
    }
    fn finish_crop_drag(&mut self, scale: f32, cx: &mut Context<Self>) {
        if let Some(i) = self.active {
            let t = &mut self.tabs[i];
            if t.crop_from.take().is_some() {
                if let Some(area) = t.crop
                    && (area.w * scale < 10. || area.h * scale < 10.)
                {
                    t.crop = Some(Region::default());
                }
                cx.notify();
            }
        }
    }
    pub(super) fn image_view(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let index = self.active.unwrap();
        let tab = &self.tabs[index];
        let source = tab.image.as_ref().unwrap();
        let width = (self.editor_width - 32.).max(1.);
        let (iw, ih) = tab.image_size.unwrap_or((
            width,
            (f32::from(w.viewport_size().height) - 270.).max(100.),
        ));
        let scale = width / iw * tab.image_zoom;
        let (dw, dh) = (iw * scale, ih * scale);
        let bounds = tab.image_bounds.clone();
        let mut content = div()
            .relative()
            .flex_shrink_0()
            .w(px(dw))
            .h(px(dh))
            .child(
                img(source.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
            .child(
                canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0()
                    .size_full(),
            );
        if let Some(area) = tab.crop {
            content = content
                .cursor_crosshair()
                .when(area.w > 0. && area.h > 0., |s| {
                    s.child(self.crop_controls(index, dims(area, scale), (dw, dh), p, cx))
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                        let t = &mut v.tabs[index];
                        let o = t.image_bounds.get().origin;
                        let from = (
                            (f32::from(e.position.x - o.x) / scale).clamp(0., iw),
                            (f32::from(e.position.y - o.y) / scale).clamp(0., ih),
                        );
                        let drag = CropDrag::new(area, from, scale);
                        t.crop_from = Some(drag);
                        if matches!(drag.action, Gesture::Start) {
                            t.crop = Some(Region::default())
                        }
                        cx.notify();
                    }),
                );
        }
        let zoom = tab.image_zoom;
        let scroll = col()
            .id("image-scroll")
            .track_focus(&self.image_focus)
            .size_full()
            .p(px(16.))
            .overflow_scroll()
            .capture_any_mouse_down(cx.listener(|v, _, w, cx| v.image_focus.focus(w, cx)))
            .when(tab.crop.is_some(), |scroll| {
                scroll
                    .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, _, cx| {
                        let t = &mut v.tabs[index];
                        let o = t.image_bounds.get().origin;
                        if e.pressed_button == Some(MouseButton::Left)
                            && let Some(d) = t.crop_from
                        {
                            let at = (
                                f32::from(e.position.x - o.x) / scale,
                                f32::from(e.position.y - o.y) / scale,
                            );
                            t.crop = Some(d.updated(at, (iw, ih), scale));
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |v, _, _, cx| v.finish_crop_drag(scale, cx)),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(move |v, _, _, cx| v.finish_crop_drag(scale, cx)),
                    )
            })
            .when(tab.crop.is_none(), |scroll| {
                scroll
                    .on_scroll(cx.listener(move |s, e: &ScrollEvent, w, cx| {
                        if e.modifiers.platform || e.modifiers.control {
                            s.image_zoom(
                                zoom + f32::from(e.delta.pixel_delta(px(16.)).y) * 0.001,
                                cx,
                            );
                            w.prevent_default();
                            cx.stop_propagation();
                        }
                    }))
                    .on_pinch(cx.listener(move |s, e: &PinchEvent, w, cx| {
                        s.image_zoom(zoom * (1. + e.delta), cx);
                        w.prevent_default();
                        cx.stop_propagation();
                    }))
            })
            .child(
                row()
                    .w_full()
                    .min_w(px(dw))
                    .flex_shrink_0()
                    .justify_center()
                    .child(content),
            );
        col()
            .relative()
            .size_full()
            .bg(p.hover.opacity(0.5))
            .child(scroll)
            .when(
                tab.crop == Some(Region::default()) && tab.crop_from.is_none(),
                |s| {
                    s.child(
                        center().absolute().w_full().top(px(8.)).child(
                            label("Drag to select crop area. Press ESC to cancel.", 12., 16.)
                                .px(px(12.))
                                .py(px(6.))
                                .rounded(px(7.))
                                .bg(p.btn)
                                .text_color(p.btn_text)
                                .shadow_lg(),
                        ),
                    )
                },
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{CropDrag, HANDLES, Region, handle_point};
    #[test]
    fn crop_handles_and_bounds() {
        let r = Region {
            x: 20.,
            y: 20.,
            w: 50.,
            h: 50.,
        };
        let size = (100., 90.);
        let moved = CropDrag::new(r, (40., 40.), 1.).updated((140., 144.), size, 1.);
        assert_eq!((moved.x, moved.y), (50., 40.));
        let new = CropDrag::new(r, (10., 10.), 1.).updated((110., 110.), size, 1.);
        assert_eq!(
            new,
            Region {
                x: 10.,
                y: 10.,
                w: 90.,
                h: 80.
            }
        );
        for (h, v) in HANDLES {
            let p = handle_point(r, h, v);
            let drag = CropDrag::new(r, p, 1.);
            let rect = drag.updated(
                (p.0 + f32::from(h) * 40., p.1 + f32::from(v) * 40.),
                size,
                1.,
            );
            assert!(
                rect.x >= 0. && rect.y >= 0. && rect.x + rect.w <= 100. && rect.y + rect.h <= 90.
            );
            assert!(rect.w > r.w || rect.h > r.h);
            let min = drag.updated(
                (p.0 - f32::from(h) * 90., p.1 - f32::from(v) * 90.),
                size,
                1.,
            );
            assert!(min.w >= 10. && min.h >= 10.);
        }
    }
}
