#[cfg(feature = "visual-tests")]
mod exercise;
mod frame;
mod window;
pub(super) use window::PdfWindow;

use super::*;
use gpui_component::Disableable;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Zoom {
    Width,
    Height,
    Percent(f32),
}
pub(super) fn zooms() -> [(Zoom, &'static str); 10] {
    [
        (Zoom::Width, tr!("pdf.width")),
        (Zoom::Height, tr!("pdf.height")),
        (Zoom::Percent(0.50), "50%"),
        (Zoom::Percent(0.75), "75%"),
        (Zoom::Percent(1.), "100%"),
        (Zoom::Percent(1.25), "125%"),
        (Zoom::Percent(1.50), "150%"),
        (Zoom::Percent(2.), "200%"),
        (Zoom::Percent(3.), "300%"),
        (Zoom::Percent(4.), "400%"),
    ]
}
#[derive(Clone)]
struct Page {
    width: f32,
    height: f32,
    top: f32,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    raster: Option<Rc<pdf::Raster>>,
    pending: Option<(u32, bool)>,
}
#[derive(Clone, Copy)]
struct Drag {
    page: usize,
    from: (f32, f32),
    to: (f32, f32),
}
pub(super) struct Preview {
    pub data: Arc<Vec<u8>>,
    pub draft: bool,
    pub(super) compile_buttons: Rc<Cell<[Bounds<Pixels>; 2]>>,
    pub focus: FocusHandle,
    pub file: String,
    pub map: SyncMap,
    pub capture: bool,
    pub zoom: Zoom,
    pub scale: f32,
    pub scroll: ScrollHandle,
    pages: Vec<Page>,
    page: usize,
    page_input: Entity<InputState>,
    editing_page: bool,
    drag: Option<Drag>,
    selected: Option<(usize, pdf::Selection)>,
    highlight: Option<(usize, f32)>,
    error: Option<String>,
}
impl Preview {
    #[cfg(feature = "visual-tests")]
    pub(super) fn has_raster(&self) -> bool {
        self.pages
            .get(self.page)
            .is_some_and(|page| page.raster.is_some())
    }
    pub(super) fn page_count(&self) -> Option<usize> {
        (!self.pages.is_empty()).then_some(self.pages.len())
    }
    pub(super) fn can_capture(&self) -> bool {
        !self.pages.is_empty()
    }

    fn page_input(w: &mut Window, cx: &mut Context<Workspace>) -> Entity<InputState> {
        let page_input = cx.new(|cx| InputState::new(w, cx).placeholder("1"));
        let workspace = cx.weak_entity();
        w.subscribe(&page_input, cx, move |ent, event: &InputEvent, w, cx| {
            let _ = workspace.update(cx, |v, cx| {
                let inline = v.preview.page_input != ent;
                let Some(pdf) = v.pdf_mut(inline) else { return };
                if !pdf.editing_page || pdf.page_input != ent {
                    return;
                }
                match event {
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        pdf.editing_page = false;
                        if let Ok(n) = value(&ent, cx).parse::<usize>() {
                            pdf.go(n.saturating_sub(1));
                        }
                        if matches!(event, InputEvent::PressEnter { .. }) {
                            pdf.focus.focus(w, cx)
                        }
                        cx.notify();
                    }
                    _ => {}
                }
            });
        })
        .detach();
        page_input
    }
    pub fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let page_input = Self::page_input(w, cx);
        Self {
            focus: cx.focus_handle(),
            data: Default::default(),
            draft: false,
            compile_buttons: Default::default(),
            file: String::new(),
            map: SyncMap::default(),
            capture: false,
            zoom: Zoom::Width,
            scale: 1.,
            pages: vec![],
            scroll: ScrollHandle::new(),
            page: 0,
            page_input,
            editing_page: false,
            drag: None,
            selected: None,
            highlight: None,
            error: None,
        }
    }
    pub fn clear(&mut self, w: &mut Window, cx: &mut App) {
        for page in self.pages.drain(..) {
            if let Some(r) = page.raster {
                cx.drop_image(r.image.clone(), Some(w));
            }
        }
        self.data = Arc::new(vec![]);
        self.error = None;
        self.editing_page = false;
        self.capture = false;
        self.draft = false;
        self.selected = None;
        self.drag = None;
        self.highlight = None;
    }
    pub fn load(
        &mut self,
        data: Vec<u8>,
        file: String,
        map: SyncMap,
        w: &mut Window,
        cx: &mut App,
    ) -> Result<()> {
        let dimensions = pdf::dimensions(&data)?;
        self.clear(w, cx);
        if self.file != file {
            self.scroll.set_offset(Point::default());
            self.page = 0;
            self.zoom = Zoom::Width;
        }
        self.file = file;
        self.data = Arc::new(data);
        self.map = map;
        self.pages = dimensions
            .into_iter()
            .map(|(width, height)| Page {
                width,
                height,
                top: 0.,
                bounds: Default::default(),
                raster: None,
                pending: None,
            })
            .collect();
        self.page = self.page.min(self.pages.len().saturating_sub(1));
        Ok(())
    }
    pub(super) fn clear_selection(&mut self) -> bool {
        self.selected.take().is_some()
    }
    pub(super) fn toolbar_anchor(&self) -> Option<selection::PdfAnchor> {
        if self.drag.is_some() {
            return None;
        }
        let (page, sel) = self.selected.as_ref()?;
        let pg = self.pages.get(*page)?;
        let first = sel.areas.first()?;
        let last = sel.areas.last()?;
        let source = self
            .map
            .inverse(*page + 1, first.x, first.y + first.h * 0.5)
            .map(|(path, line)| (path.to_string(), line));
        let label = source
            .as_ref()
            .map(|(path, line)| format!("~@{path}:{line}"))
            .unwrap_or_else(|| format!("~@PDF page {}", page + 1));
        let origin = pg.bounds.get().origin;
        Some((
            point(
                origin.x + px(first.x * self.scale),
                origin.y + px((last.y + last.h) * self.scale),
            ),
            label,
            source,
        ))
    }
    fn go(&mut self, index: usize) {
        if self.pages.is_empty() {
            return;
        }
        self.page = index.min(self.pages.len() - 1);
        self.scroll.set_offset(point(
            self.scroll.offset().x,
            px(32. - self.pages[self.page].top),
        ));
    }
    fn locate(&self, page: usize, position: Point<Pixels>) -> (f32, f32) {
        let page = &self.pages[page];
        let b = page.bounds.get();
        (
            (f32::from(position.x - b.origin.x) / self.scale).clamp(0., page.width),
            (f32::from(position.y - b.origin.y) / self.scale).clamp(0., page.height),
        )
    }
    fn layout(&mut self, width: f32, height: f32) {
        if self.pages.is_empty() {
            return;
        }
        let scale = match self.zoom {
            Zoom::Width => (width - 48.) / self.pages[0].width,
            Zoom::Height => (height - 64.) / self.pages[0].height,
            Zoom::Percent(s) => s,
        }
        .clamp(0.25, 4.);
        // Scale the position within the current page. The gaps between pages
        // are fixed pixels, which matters when moving a long PDF across displays.
        let old = self.scale;
        let pos = self.scroll.offset();
        let anchor = self
            .pages
            .partition_point(|p| p.top <= 32. - f32::from(pos.y))
            .saturating_sub(1);
        let origin = self.pages[anchor].top;
        self.scale = scale;
        let mut y = 32.;
        for page in &mut self.pages {
            page.top = y;
            y += (page.height * self.scale).round() + 16.;
        }
        if (scale - old).abs() > 0.0001 {
            let ratio = scale / old;
            let y = if origin > 0. {
                32. - self.pages[anchor].top + (f32::from(pos.y) + origin - 32.) * ratio
            } else {
                f32::from(pos.y) * ratio
            };
            self.scroll.set_offset(point(pos.x * ratio, px(y)));
        }
        let top = -f32::from(self.scroll.offset().y);
        let marker = top + (height * 0.4).clamp(30., 400.);
        self.page = self
            .pages
            .partition_point(|p| p.top <= marker)
            .saturating_sub(1);
    }
    pub fn show_line(&mut self, file: &str, line: usize) -> bool {
        let Some(n) = self.map.forward(file, line) else {
            return false;
        };
        if n.page == 0 || n.page > self.pages.len() {
            return false;
        }
        self.go(n.page - 1);
        self.scroll.set_offset(point(
            self.scroll.offset().x,
            px((140. - self.pages[self.page].top - n.y * self.scale).min(0.)),
        ));
        self.highlight = Some((self.page, n.y));
        true
    }
}
impl Workspace {
    pub(super) fn pdf_mut(&mut self, inline: bool) -> Option<&mut Preview> {
        if inline {
            self.tabs.get_mut(self.active?)?.inline.as_mut()
        } else {
            Some(&mut self.preview)
        }
    }
    pub(super) fn pdf_ref(&self, inline: bool) -> Option<&Preview> {
        if inline {
            self.active_tab()?.inline.as_ref()
        } else {
            Some(&self.preview)
        }
    }
    pub(super) fn set_zoom(&mut self, inline: bool, zoom: Zoom, cx: &mut Context<Self>) {
        if let Some(pdf) = self.pdf_mut(inline) {
            pdf.zoom = zoom;
            cx.notify()
        }
    }
    pub(super) fn focused_pdf(&self, w: &Window) -> Option<bool> {
        [true, false].into_iter().find(|inline| {
            let visible = if *inline {
                self.chat.mode != ChatMode::Maximum && self.tools.compare.is_none()
            } else {
                self.is_pdf_window(w) || (self.pdf_window.is_none() && self.panel == Panel::Pdf)
            };
            visible
                && self
                    .pdf_ref(*inline)
                    .is_some_and(|pdf| pdf.focus.is_focused(w))
        })
    }
    pub(super) fn pdf_zoom(&mut self, inline: bool, delta: f32, cx: &mut Context<Self>) {
        if let Some(v) = self.pdf_ref(inline) {
            self.set_zoom(inline, Zoom::Percent((v.scale + delta).clamp(0.25, 4.)), cx)
        }
    }
    fn follow_link(
        &mut self,
        inline: bool,
        destination: &pdf::Destination,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match destination {
            pdf::Destination::Page(i) => {
                if let Some(v) = self.pdf_mut(inline) {
                    v.go(*i);
                    v.drag = None;
                    v.selected = None;
                    cx.notify();
                }
            }
            pdf::Destination::External(url) => {
                let answer = w.prompt(
                    PromptLevel::Info,
                    tr!("pdf.browser"),
                    Some(url),
                    &[tr!("comments.open"), tr!("common.cancel")],
                    cx,
                );
                let url = url.clone();
                cx.spawn(async move |_, cx| {
                    if answer.await == Ok(0) {
                        cx.update(|cx| cx.open_url(&url))
                    }
                })
                .detach();
            }
        }
    }
    pub(super) fn show_in_pdf(&mut self, cx: &mut Context<Self>) {
        if let Some(t) = self.active_tab()
            && let Some(e) = &t.editor
        {
            let rel = t.rel.clone();
            let line = e.read(cx).cursor_position().line as usize + 1;
            self.show_pdf(cx);
            if !self.preview.show_line(&rel, line) {
                self.msg(tr!("pdf.sync"), true, cx)
            }
        }
    }

    pub(super) fn toggle_capture(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.preview.can_capture() {
            return;
        }
        if !self.is_pdf_window(w) {
            self.show_pdf(cx);
        }
        self.preview.capture = !self.preview.capture;
        self.preview.selected = None;
        self.preview.drag = None;
        if self.is_pdf_window(w) {
            self.preview.focus.focus(w, cx);
        } else if self.pdf_window.is_none() {
            self.focus.focus(w, cx);
        }
        cx.notify()
    }
    fn pdf_down(
        &mut self,
        inline: bool,
        i: usize,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.pdf_mut(inline) else {
            return;
        };
        // A recompile can replace the document between drawing and clicking.
        if i >= view.pages.len() {
            return;
        }
        view.focus.focus(w, cx);
        let at = view.locate(i, e.position);
        view.selected = None;
        view.highlight = None;
        if !inline && e.click_count == 2 && !view.capture {
            if let Some((name, line)) = view.map.inverse(i + 1, at.0, at.1) {
                let rel = name.to_string();
                self.in_project(w, cx, true, move |s, w, cx| s.jump(&rel, line, w, cx))
            } else {
                self.msg(tr!("pdf.sync"), true, cx)
            }
        } else {
            view.drag = Some(Drag {
                page: i,
                from: at,
                to: at,
            })
        }
        cx.notify()
    }
    fn pdf_move(&mut self, inline: bool, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(v) = self.pdf_mut(inline) else {
            return;
        };
        let Some(mut drag) = v.drag else { return };
        drag.to = v.locate(drag.page, pos);
        v.drag = Some(drag);
        if !v.capture && ((drag.from.0 - drag.to.0).abs() + (drag.from.1 - drag.to.1).abs()) > 1. {
            v.selected = v.pages[drag.page]
                .raster
                .as_ref()
                .and_then(|r| r.select(drag.from, drag.to))
                .map(|s| (drag.page, s));
        }
        cx.notify()
    }
    fn pdf_up(&mut self, inline: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.pdf_mut(inline) else {
            return;
        };
        let Some(drag) = v.drag.take() else { return };
        if v.capture {
            let r = pdf::Region::between(drag.from, drag.to);
            if r.w >= 3. && r.h >= 3. {
                v.capture = false;
                match pdf::capture_page(&v.data, drag.page, r) {
                    Ok(png) => {
                        self.pin_image(tr!("pdf.page", page = drag.page + 1), png, cx);
                        self.in_project(w, cx, true, Self::focus_chat)
                    }
                    Err(e) => self.error(e, cx),
                }
            }
        }
        cx.notify()
    }
    pub(super) fn pdf_copy(&mut self, inline: bool, cx: &mut Context<Self>) -> bool {
        let selection = self.pdf_ref(inline).and_then(|p| p.selected.as_ref());
        if let Some((_, s)) = selection {
            cx.write_to_clipboard(ClipboardItem::new_string(s.text.clone()));
            true
        } else {
            false
        }
    }
    pub(super) fn pdf_ask(
        &mut self,
        inline: bool,
        prompt: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(v) = self.pdf_mut(inline) {
            let Some((_, name, location)) = v.toolbar_anchor() else {
                return;
            };
            if let Some((_, s)) = v.selected.take() {
                let source = location
                    .map(|(file, line)| format!("near {file}:{line}"))
                    .unwrap_or_else(|| name.trim_start_matches("~@").to_owned());
                self.pin_text(
                    name,
                    format!(
                        "[Selected from PDF output, approximate source location: {source}]\n{}",
                        s.text
                    ),
                    cx,
                );
                let prompt = prompt.to_owned();
                self.in_project(w, cx, true, move |s, w, cx| s.prompt(&prompt, w, cx));
            }
        }
    }
    fn schedule_pages(
        &mut self,
        inline: bool,
        width: f32,
        height: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Range<usize> {
        let inverted = self.settings.invert_pdf;
        let Some(view) = self.pdf_mut(inline) else {
            return 0..0;
        };
        if view.error.is_some() {
            return 0..0;
        }
        view.layout(width, height);
        let top = -f32::from(view.scroll.offset().y);
        let first = view
            .pages
            .partition_point(|p| p.top + p.height * view.scale < top - 160.)
            .saturating_sub(1);
        let end =
            (view.pages.partition_point(|p| p.top < top + height + 160.) + 1).min(view.pages.len());
        let mut loading = view.pages.iter().filter(|p| p.pending.is_some()).count();
        let mut candidates = Vec::new();
        for (i, page) in view.pages.iter_mut().enumerate() {
            if i + 2 < first || i >= end + 2 {
                if let Some(r) = page.raster.take() {
                    cx.drop_image(r.image.clone(), Some(w));
                }
                continue;
            }
            let pixels = (page.width * view.scale * w.scale_factor().max(1.5))
                .round()
                .clamp(72., 4096.) as u32;
            if (first..end).contains(&i)
                && page.pending.is_none()
                && page
                    .raster
                    .as_ref()
                    .is_none_or(|r| r.pixels != pixels || r.inverted != inverted)
            {
                candidates.push((i, pixels));
            }
        }
        candidates.sort_by_key(|(i, _)| i.abs_diff(view.page));
        for (i, pixels) in candidates {
            if loading >= 3 {
                break;
            }
            view.pages[i].pending = Some((pixels, inverted));
            loading += 1;
            let src = view.data.clone();
            // The window may change while rasterization is in flight.
            cx.spawn(async move |this, cx| {
                let bytes = src.clone();
                let result = cx
                    .background_spawn(async move { pdf::render_page(&bytes, i, pixels, inverted) })
                    .await;
                let _ = this.update(cx, |s, cx| {
                    let pdf = if inline {
                        s.tabs
                            .iter_mut()
                            .filter_map(|t| t.inline.as_mut())
                            .find(|v| Arc::ptr_eq(&v.data, &src))
                    } else {
                        Some(&mut s.preview)
                    };
                    if let Some(pdf) = pdf
                        && Arc::ptr_eq(&pdf.data, &src)
                        && let Some(page) = pdf.pages.get_mut(i)
                    {
                        page.pending = None;
                        match result {
                            Ok(r) => {
                                if let Some(old) = page.raster.replace(Rc::new(r)) {
                                    cx.drop_image(old.image.clone(), None);
                                }
                            }
                            Err(e) => {
                                pdf.error = Some(format!("{e:#}"));
                            }
                        }
                        cx.notify()
                    }
                });
            })
            .detach();
        }
        first..end
    }
}
