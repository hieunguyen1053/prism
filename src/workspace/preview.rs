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
struct Page {
    width: f32,
    height: f32,
    top: f32,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    raster: Option<pdf::Raster>,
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
    pub(super) fn can_capture(&self) -> bool {
        !self.pages.is_empty()
    }

    pub fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let page_input = cx.new(|cx| InputState::new(w, cx).placeholder("1"));
        cx.subscribe_in(&page_input, w, |v, ent, event: &InputEvent, w, cx| {
            let inline = v.preview.page_input != *ent;
            let Some(pdf) = v.pdf_mut(inline) else { return };
            if !pdf.editing_page {
                return;
            }
            match event {
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    pdf.editing_page = false;
                    if let Ok(n) = value(ent, cx).parse::<usize>() {
                        pdf.go(n.saturating_sub(1));
                    }
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        v.focus.focus(w, cx)
                    }
                    cx.notify();
                }
                _ => {}
            }
        })
        .detach();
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
                cx.drop_image(r.image, Some(w));
            }
        }
        self.data = Arc::new(vec![]);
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
        self.draft = false;
        self.file = file;
        self.data = Arc::new(data);
        self.map = map;
        self.error = None;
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
        let old = self.scale;
        self.scale = scale;
        let mut y = 32.;
        for page in &mut self.pages {
            page.top = y;
            y += (page.height * self.scale).round() + 16.;
        }
        if (scale - old).abs() > 0.0001 {
            let pos = self.scroll.offset();
            self.scroll
                .set_offset(point(pos.x * (scale / old), pos.y * (scale / old)));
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
                self.panel == Panel::Pdf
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
            self.show_panel(Panel::Pdf, cx);
            if !self.preview.show_line(&rel, line) {
                self.msg(tr!("pdf.sync"), true, cx)
            }
        }
    }

    pub(super) fn toggle_capture(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.preview.can_capture() {
            return;
        }
        self.show_panel(Panel::Pdf, cx);
        self.preview.capture = !self.preview.capture;
        self.preview.selected = None;
        self.preview.drag = None;
        self.focus.focus(w, cx);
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
        view.focus.focus(w, cx);
        let at = view.locate(i, e.position);
        view.selected = None;
        view.highlight = None;
        if !inline && e.click_count == 2 && !view.capture {
            if let Some((name, line)) = view.map.inverse(i + 1, at.0, at.1) {
                let rel = name.to_string();
                self.jump(&rel, line, w, cx)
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
                        self.focus_chat(w, cx)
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
                self.prompt(prompt, w, cx);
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
                    cx.drop_image(r.image, Some(w));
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
            cx.spawn_in(w, async move |this, cx| {
                let bytes = src.clone();
                let result = cx
                    .background_spawn(async move { pdf::render_page(&bytes, i, pixels, inverted) })
                    .await;
                let _ = this.update_in(cx, |s, w, cx| {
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
                                if let Some(old) = page.raster.replace(r) {
                                    cx.drop_image(old.image, Some(w));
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
    fn compile_control(&self, show_label: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        use crate::menus::Command;

        let busy = self.build.job.is_some();
        let open = matches!(self.menu, Some((Popup::Compile, _)));
        let command = if busy {
            Command::CancelBuild
        } else {
            Command::Compile
        };
        let help = if busy {
            tr!("pdf.cancel").to_owned()
        } else {
            let action = if self.build.draft {
                tr!("pdf.draft")
            } else {
                tr!("pdf.build")
            };
            format!("{action}  {}", Command::Compile.shortcut_label(cx))
        };
        let bounds = self.preview.compile_buttons.clone();
        row()
            .flex_shrink_0()
            .h(px(32.))
            .rounded_full()
            .bg(p.panel_control)
            .border_1()
            .border_color(p.border_heavy)
            .shadow_sm()
            .child(
                button("compile")
                    .rounded(px(0.))
                    .rounded_l(px(15.))
                    .h_full()
                    .px(px(if show_label { 10. } else { 9. }))
                    .child(icon(if busy { "loader" } else { "refresh-cw" }, 14.))
                    .when(show_label, |b| {
                        b.child(if busy {
                            tr!("pdf.compiling")
                        } else {
                            tr!("command.compile")
                        })
                    })
                    .accessibility_label(command.label())
                    .tooltip(help)
                    .on_click(cx.listener(move |s, _, w, cx| s.run_command(command, w, cx))),
            )
            .child(div().w(px(1.)).h(px(18.)).bg(p.border_heavy))
            .child(
                button("compile-options")
                    .rounded(px(0.))
                    .rounded_r(px(15.))
                    .w(px(30.))
                    .h_full()
                    .px_0()
                    .disabled(!self.can_toggle_draft())
                    .aria_expanded(open)
                    .when(open, |b| b.bg(p.active))
                    .child(icon("chevron-down", 14.))
                    .tooltip(tr!("pdf.options"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        if s.can_toggle_draft() {
                            let [main, _] = s.preview.compile_buttons.get();
                            s.menu(Popup::Compile, main.dilate(px(1.)).bottom_left(), cx);
                        }
                    })),
            )
            .on_children_prepainted(move |children, _, _| {
                if let [main, _, arrow] = children.as_slice() {
                    bounds.set([*main, *arrow]);
                }
            })
    }

    fn pdf_toolbar(
        &self,
        inline: bool,
        width: f32,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let view = self.pdf_ref(inline).unwrap();
        let compact = width < if inline { 330. } else { 510. };
        let gap = if compact { 2. } else { 4. };
        let arrow_size = if compact { 24. } else { 28. };
        let arrows = width > if inline { 305. } else { 375. };
        let busy = self.build.job.is_some();
        let compile = if busy {
            tr!("pdf.compiling")
        } else {
            tr!("command.compile")
        };
        let zoom = match view.zoom {
            Zoom::Width => tr!("pdf.fit_width").to_string(),
            Zoom::Height => tr!("pdf.fit_height").to_string(),
            Zoom::Percent(n) => format!("{:.0}%", n * 100.),
        };
        // Reserve the icon buttons and page counter first. Long translations
        // can otherwise push History out of the panel even at its normal width.
        let mut available = width - 16.;
        if !inline {
            // Recompile icon, menu arrow and History stay visible at all widths.
            available -= 65. + 36. + 2. * gap;
        }
        if !view.pages.is_empty() {
            let pages = label_width(format!("/ {}", view.pages.len()), 12., w);
            let zoom_icons = if compact { 48. } else { 62. };
            available -= 34. + pages + 5. + zoom_icons + 4. * gap;
            if arrows {
                available -= 2. * (arrow_size + gap);
            }
        }
        let mut fits = |space: f32| {
            if available < space {
                return false;
            }
            available -= space;
            true
        };
        let show_compile = !inline && fits(label_width(compile, 14., w) + 10.);
        let show_zoom = !view.pages.is_empty() && fits(label_width(zoom.clone(), 14., w) - 14.);
        let mut bar = row()
            .w_full()
            .flex_shrink_0()
            .px(px(8.))
            .h(px(48.))
            .gap(px(gap))
            .text_size(px(12.))
            .text_color(p.text);
        if !inline {
            bar = bar.child(self.compile_control(show_compile, p, cx));
        }
        bar = bar.child(drag_area().flex_1().h_full());
        if !view.pages.is_empty() {
            let page = view.page;
            let count = view.pages.len();
            let muted = p.secondary;
            let item = |key, symbol| {
                icon_btn(key, symbol, p)
                    .size(px(arrow_size))
                    .text_color(muted)
            };
            if arrows {
                bar = bar.child(
                    item(if inline { "up-i" } else { "up" }, "chevron-up")
                        .when(page == 0, |s| s.opacity(0.5))
                        .tooltip(tr!("pdf.up"))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(pdf) = v.pdf_mut(inline) {
                                pdf.go(page.saturating_sub(1));
                                cx.notify()
                            }
                        })),
                );
            }
            if view.editing_page {
                bar = bar.child(
                    center()
                        .w(px(34.))
                        .h(px(24.))
                        .rounded(px(6.))
                        .bg(p.panel_control)
                        .child(
                            Input::new(&view.page_input)
                                .appearance(false)
                                .p_0()
                                .text_color(p.text)
                                .text_size(px(12.))
                                .text_center(),
                        ),
                );
            } else {
                bar = bar.child(
                    button(if inline { "num-i" } else { "num" })
                        .text_color(muted)
                        .text_size(px(12.))
                        .min_w(px(32.))
                        .h(px(24.))
                        .child((page + 1).to_string())
                        .tooltip(tr!("pdf.jump"))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if let Some(pdf) = v.pdf_mut(inline) {
                                pdf.editing_page = true;
                                let n = (pdf.page + 1).to_string();
                                set_input(&pdf.page_input, n.clone(), w, cx);
                                pdf.page_input.update(cx, |s, cx| {
                                    s.focus(w, cx);
                                    s.set_selected_range(0..n.len(), cx)
                                });
                                cx.notify()
                            }
                        })),
                );
            }
            bar = bar.child(label(format!("/ {count}"), 12., 16.).text_color(muted));
            if arrows {
                bar = bar.child(
                    item(if inline { "down-i" } else { "down" }, "chevron-down")
                        .when(page + 1 >= count, |s| s.opacity(0.5))
                        .tooltip(tr!("pdf.down"))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(pdf) = v.pdf_mut(inline) {
                                pdf.go(page + 1);
                                cx.notify()
                            }
                        })),
                );
            }
            bar = bar
                .child(div().h(px(36.)).w(px(1.)).ml(px(4.)).bg(p.border_light))
                .child(
                    button(if inline { "zoom-i" } else { "zoom" })
                        .h(px(28.))
                        .px(px(if compact { 6. } else { 13. }))
                        .bg(p.hover)
                        .text_size(px(12.))
                        .font_weight(FontWeight::NORMAL)
                        .accessibility_label(tr!("pdf.zoom", zoom = zoom.as_str()))
                        .map(|b| {
                            if !show_zoom {
                                b.child(icon("search", 14.))
                                    .tooltip(tr!("pdf.zoom", zoom = zoom))
                            } else {
                                b.child(zoom)
                            }
                        })
                        .child(icon("chevron-down", 14.).text_color(muted))
                        .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
                            s.menu(Popup::Zoom(inline), e.position(), cx)
                        })),
                );
        }
        if !inline {
            bar = bar.child(
                icon_btn("version", "rotate-ccw-clock", p)
                    .size(px(36.))
                    .tooltip(tr!("git.history"))
                    .accessibility_label(tr!("git.history"))
                    .on_click(cx.listener(|s, _, w, cx| s.open_history(w, cx))),
            );
        }
        bar
    }

    pub(super) fn render_pdf(
        &mut self,
        inline: bool,
        p: Palette,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let width = if inline {
            self.editor_width
        } else {
            self.right_width(w).max(110.)
        };
        let badge = !inline && (self.preview.draft || self.build.draft);
        let recovery = match &self.build.recovery {
            _ if inline => None,
            compiler::Recovery::None => None,
            compiler::Recovery::UnicodeEngine => Some(tr!("compiler.engine")),
            compiler::Recovery::Packages { .. } => Some(tr!("compiler.packages")),
        };
        let missing_glyphs = !inline
            && !self.preview.draft
            && self.build.report.as_ref().is_some_and(|report| {
                report.pdf.as_ref() == Some(&self.preview.file)
                    && report
                        .issues
                        .iter()
                        .any(|d| compiler::missing_character(&d.message))
            });
        let height = crate::menus::content_height(w)
            - if missing_glyphs { 32. } else { 0. }
            - if badge { 28. } else { 0. }
            - if inline {
                2. * FRAME_GAP + 64. + 48.
            } else {
                4. * FRAME_GAP + 48.
            };
        let visible = self.schedule_pages(inline, width, height, w, cx);
        let view = self.pdf_ref(inline).unwrap();
        let mut root = col()
            .size_full()
            .relative()
            .when(inline, |s| s.rounded(px(PANEL_RADIUS)))
            .bg(if inline { p.panel } else { p.right_panel })
            .text_color(p.text)
            .child(self.pdf_toolbar(inline, width, p, w, cx));
        if badge {
            let status = match (self.build.draft, view.draft, self.build.job.is_some()) {
                (true, true, _) => tr!("pdf.watermark"),
                (true, false, true) => tr!("pdf.preparing"),
                (true, false, false) => tr!("pdf.unavailable"),
                (false, _, true) => tr!("pdf.building"),
                (false, _, false) => tr!("pdf.shown"),
            };
            root = root.child(
                center()
                    .id("draft-status")
                    .when(self.build.draft, |banner| {
                        banner.tooltip(tip(tr!("pdf.note")))
                    })
                    .h(px(28.))
                    .flex_shrink_0()
                    .bg(p.warning_bg)
                    .text_color(p.warning)
                    .child(
                        label(status, 11., 16.)
                            .font_weight(FontWeight::MEDIUM)
                            .truncate(),
                    ),
            );
        }
        if missing_glyphs {
            root = root.child(
                button("missing-glyphs")
                    .w_full()
                    .h(px(32.))
                    .px(px(10.))
                    .rounded(px(0.))
                    .flex_shrink_0()
                    .bg(p.warning_bg)
                    .text_color(p.warning)
                    .child(icon("triangle-alert", 15.))
                    .child(label(tr!("pdf.missing_glyphs"), 12., 18.).truncate())
                    .child(icon("chevron-right", 14.))
                    .accessibility_label(tr!("pdf.missing_glyphs"))
                    .tooltip(tr!("problems.glyph"))
                    .on_click(cx.listener(|s, _, _, cx| s.show_missing_character(cx))),
            );
        }
        if let Some(error) = &view.error {
            return root.child(
                center()
                    .flex_col()
                    .flex_1()
                    .gap(px(12.))
                    .p(px(18.))
                    .child(title(tr!("pdf.render_error")))
                    .child(label(error.clone(), 12., 18.).line_clamp(6))
                    .child(
                        button(if inline { "retry-inline" } else { "retry-pdf" })
                            .bg(p.panel_control)
                            .px(px(14.))
                            .h(px(34.))
                            .child(tr!("common.retry"))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(v) = s.pdf_mut(inline) {
                                    v.error = None;
                                    cx.notify()
                                }
                            })),
                    ),
            );
        }
        if view.pages.is_empty() {
            if let Some(e) = view.error.as_ref().or(self.build.error.as_ref()) {
                return root.child(
                    center()
                        .flex_col()
                        .flex_1()
                        .gap(px(12.))
                        .px(px(20.))
                        .child(icon("circle-alert", 42.).text_color(p.danger))
                        .child(title(tr!("pdf.error")))
                        .when_some(recovery, |el, action| {
                            el.child(button("compiler-recovery").label(action).on_click(
                                cx.listener(|s, _, w, cx| s.open_compiler_settings(w, cx)),
                            ))
                        })
                        .child(label(e.clone(), 12., 18.).text_center().line_clamp(6))
                        .child(
                            row()
                                .gap(px(8.))
                                .child(
                                    button("fix")
                                        .h(px(32.))
                                        .px(px(12.))
                                        .bg(p.panel_control)
                                        .child(tr!("pdf.fix"))
                                        .on_click(cx.listener(|v, _, w, cx| v.fix_build(w, cx))),
                                )
                                .child(
                                    button("retry")
                                        .h(px(32.))
                                        .px(px(12.))
                                        .bg(p.panel_control)
                                        .child(tr!("common.retry"))
                                        .on_click(
                                            cx.listener(|v, _, w, cx| v.compile(true, w, cx)),
                                        ),
                                ),
                        ),
                );
            }
            return root.child(
                center()
                    .flex_1()
                    .flex_col()
                    .gap(px(12.))
                    .text_color(p.secondary)
                    .child(icon("file-text", 64.))
                    .child(label(tr!("command.pdf"), 18., 26.))
                    .child(
                        label(
                            tr!(
                                "pdf.hint",
                                shortcut = crate::runtime::shortcut_label("Enter")
                            ),
                            14.,
                            20.,
                        )
                        .text_center(),
                    ),
            );
        }
        let scale = view.scale;
        let doc_width = view
            .pages
            .iter()
            .map(|page| page.width * scale + 48.)
            .fold(width, f32::max);
        let total = view
            .pages
            .last()
            .map_or(0., |p| p.top + p.height * scale + 32.);
        let mut pages = col()
            .relative()
            .w(px(doc_width))
            .h(px(total))
            .flex_shrink_0();
        let paper_accent = Palette::paper_accent(self.settings.invert_pdf);
        let draw_region = |r: pdf::Region| {
            div()
                .absolute()
                .left(px(r.x * scale))
                .top(px(r.y * scale))
                .w(px(r.w * scale))
                .h(px(r.h * scale))
                .bg(paper_accent.opacity(0.24))
        };
        for i in visible {
            let pg = &view.pages[i];
            let bounds = pg.bounds.clone();
            let page_w = (pg.width * scale).round();
            let page_h = (pg.height * scale).floor();
            let mut paper = div()
                .id((if inline { "inline-page" } else { "pdf-page" }, i))
                .absolute()
                .top(px(pg.top))
                .left(px(((doc_width - page_w) / 2.).floor()))
                .w(px(page_w))
                .h(px(page_h))
                .bg(if self.settings.invert_pdf {
                    black()
                } else {
                    white()
                })
                .shadow_lg()
                .when(!view.capture, |s| s.cursor_text())
                .when(view.capture, |s| s.cursor_crosshair())
                .child(
                    canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                        .absolute()
                        .inset_0()
                        .size_full(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, event: &MouseDownEvent, w, cx| {
                        s.pdf_down(inline, i, event, w, cx)
                    }),
                );
            if let Some(r) = &pg.raster {
                paper = paper.child(img(r.image.clone()).size_full().object_fit(ObjectFit::Fill));
                if !view.capture {
                    for (n, link) in r.links.iter().enumerate() {
                        let target = link.destination.clone();
                        let description = match &target {
                            pdf::Destination::Page(i) => tr!("pdf.goto", page = i + 1),
                            pdf::Destination::External(url) => url.clone(),
                        };
                        paper = paper.child(
                            draw_region(link.area)
                                .id(("pdf-link", n))
                                .cursor_pointer()
                                .bg(transparent_black())
                                .hover(|s| s.bg(rgba(0xfacc1524)))
                                .tooltip(tip(description))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.follow_link(inline, &target, w, cx)
                                })),
                        );
                    }
                }
            }
            if let Some((page, sel)) = &view.selected
                && i == *page
            {
                for r in &sel.areas {
                    paper = paper.child(draw_region(*r));
                }
            }
            if let Some((page, y)) = view.highlight
                && page == i
            {
                paper = paper.child(draw_region(pdf::Region {
                    x: 12.,
                    y: (y - 16.).max(0.),
                    w: pg.width - 24.,
                    h: 20.,
                }));
            }
            if view.capture
                && let Some(drag) = view.drag.filter(|d| d.page == i)
            {
                paper = paper.child(
                    draw_region(pdf::Region::between(drag.from, drag.to))
                        .border_1()
                        .border_color(paper_accent),
                );
            }
            pages = pages.child(paper);
        }
        let scroll = col()
            .id(if inline {
                "inline-scroll"
            } else {
                "pdf-scroll"
            })
            .w_full()
            .flex_1()
            .overflow_scroll()
            .track_scroll(&view.scroll)
            .child(pages)
            .track_focus(&view.focus)
            .when(view.selected.is_some(), |scroll| {
                scroll.on_action(
                    cx.listener(move |s, _: &gpui_component::input::Copy, _, cx| {
                        s.pdf_copy(inline, cx);
                    }),
                )
            })
            .capture_any_mouse_down(cx.listener(move |s, _, w, cx| {
                if let Some(v) = s.pdf_ref(inline) {
                    v.focus.focus(w, cx)
                }
            }))
            .on_scroll(cx.listener(move |s, e: &ScrollEvent, w, cx| {
                if s.settings.pdf_zoom_shortcuts && (e.modifiers.platform || e.modifiers.control) {
                    let delta = f32::from(e.delta.pixel_delta(px(16.)).y) * 0.005;
                    s.pdf_zoom(inline, delta, cx);
                    w.prevent_default();
                    cx.stop_propagation();
                } else {
                    cx.defer_in(w, |_, _, cx| cx.notify());
                }
            }))
            .on_pinch(cx.listener(move |s, e: &PinchEvent, w, cx| {
                if s.settings.pdf_zoom_shortcuts
                    && let Some(v) = s.pdf_ref(inline)
                {
                    s.pdf_zoom(inline, e.delta * v.scale, cx);
                    w.prevent_default();
                    cx.stop_propagation()
                }
            }))
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    s.pdf_move(inline, e.position, cx)
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |s, _, w, cx| s.pdf_up(inline, w, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |s, _, w, cx| s.pdf_up(inline, w, cx)),
            );
        root = root.child(scroll);
        if !inline && view.capture {
            root = root.child(
                center().absolute().bottom(px(16.)).w_full().child(
                    button("stop-capture")
                        .bg(p.panel_control)
                        .text_color(p.text)
                        .px(px(14.))
                        .h(px(36.))
                        .shadow_md()
                        .text_size(px(12.))
                        .child(icon("scan", 14.))
                        .child(tr!("pdf.capture", key = crate::runtime::shortcut_label("")))
                        .on_click(cx.listener(|s, _, w, cx| s.toggle_capture(w, cx))),
                ),
            );
        } else if !inline && self.build.error.is_some() {
            root = root.child(
                center()
                    .absolute()
                    .bottom(px(12.))
                    .w_full()
                    .gap(px(6.))
                    .when_some(recovery, |el, action| {
                        el.child(
                            button("compiler-recovery")
                                .label(action)
                                .bg(p.panel_control)
                                .on_click(
                                    cx.listener(|s, _, w, cx| s.open_compiler_settings(w, cx)),
                                ),
                        )
                    })
                    .child(
                        button("show-log")
                            .rounded(px(10.))
                            .h(px(34.))
                            .px(px(12.))
                            .bg(p.danger_bg)
                            .text_color(p.danger)
                            .child(icon("circle-alert", 14.))
                            .child(tr!("pdf.failed"))
                            .on_click(cx.listener(|s, _, _, cx| s.show_panel(Panel::Log, cx))),
                    ),
            );
        }
        root
    }
}
