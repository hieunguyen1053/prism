//! Home and New share the same paper previews, grid and selection behavior.
use super::*;

pub(super) struct Layout {
    side: f32,
    inset: f32,
    width: f32,
    gap: f32,
    columns: usize,
    card: f32,
    height: f32,
    compact: bool,
}

impl Layout {
    pub(super) fn new(w: &Window) -> Self {
        Self::for_size(
            w.viewport_size().width.into(),
            crate::menus::content_height(w),
        )
    }
    fn for_size(window: f32, height: f32) -> Self {
        let compact = height < 680.;
        // Leave room for four columns before widening the navigation and margins.
        let (side, inset, gap) = if window < 1000. {
            (176., 24., 14.)
        } else {
            (216., 44., 20.)
        };
        let width = (window - side - 2. * inset).min(1220.);
        let columns = (((width + gap) / (155. + gap)).floor() as usize).clamp(3, 6);
        let card = ((width - (columns - 1) as f32 * gap) / columns as f32).floor();
        let height = (card * 1.18).min(if compact { 152. } else { 218. }).floor();
        Self {
            side,
            inset,
            width,
            gap,
            columns,
            card,
            height,
            compact,
        }
    }

    pub(super) fn content(&self) -> Div {
        col()
            .w_full()
            .h_full()
            .px(px(self.inset))
            .max_w(px(self.width + 2. * self.inset))
            .mx_auto()
            .pt(px(if self.compact { 38. } else { 48. }))
            .pb(px(16.))
    }
}

pub(super) fn heading(text: &'static str) -> Div {
    label(text, 30., 40.)
        .font_weight(FontWeight::SEMIBOLD)
        .truncate()
}

fn section(text: &'static str) -> Div {
    label(text, 19., 28.)
        .font_weight(FontWeight::SEMIBOLD)
        .truncate()
}

fn search(input: &Entity<InputState>, width: f32, p: Palette) -> Div {
    row()
        .w(px(width))
        .flex_shrink_0()
        .h(px(36.))
        .px(px(10.))
        .gap(px(8.))
        .rounded(px(9.))
        .border_1()
        .border_color(p.border_heavy)
        .bg(p.code)
        .child(icon("search", 16.).text_color(p.muted))
        .child(
            Input::new(input)
                .p_0()
                .appearance(false)
                .bordered(false)
                .cleanable(true)
                .text_size(px(14.)),
        )
}

impl Picker {
    pub(super) fn sidebar(&self, layout: &Layout, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut side = col()
            .w(px(layout.side))
            .h_full()
            .flex_shrink_0()
            .bg(p.side)
            .border_r_1()
            .border_color(p.border)
            .px(px(14.))
            .pt(px(48.))
            .pb(px(20.))
            .gap(px(4.))
            .child(
                row()
                    .h(px(40.))
                    .px(px(10.))
                    .gap(px(11.))
                    .mb(px(26.))
                    .child(
                        center()
                            .size(px(34.))
                            .bg(rgb(0x2d3748))
                            .rounded(px(8.))
                            .child(img(self.logo.clone()).size(px(34.))),
                    )
                    .child(label("Prism", 22., 30.).font_weight(FontWeight::SEMIBOLD)),
            );
        for (id, symbol, text, step) in [
            ("home", "house", tr!("picker.home"), Step::Home),
            ("new", "file-plus", tr!("picker.new_tab"), Step::Gallery),
            ("open", "folder-open", tr!("picker.open_tab"), Step::Open),
            ("github", "github", "GitHub", Step::GitHub),
        ] {
            let active = self.step == step;
            side = side.child(
                row()
                    .id(id)
                    .tab_index(0)
                    .gap(px(12.))
                    .px(px(13.))
                    .h(px(42.))
                    .rounded(px(9.))
                    .cursor_pointer()
                    .text_color(p.nav)
                    .when(active, |r| {
                        r.bg(rgb(BLUE).opacity(if p.dark { 0.2 } else { 0.11 }))
                            .text_color(rgb(if p.dark { 0x90bbff } else { 0x245ec7 }))
                    })
                    .when(!active, |r| r.hover(move |r| r.bg(p.hover)))
                    .focus_visible(move |s| s.border_1().border_color(p.focus))
                    .child(icon(symbol, 18.))
                    .child(title(text).truncate())
                    .on_click(cx.listener(move |s, _, w, cx| s.go(step, w, cx))),
            );
        }
        side.child(spacer())
            .child(
                row()
                    .id("settings")
                    .tab_index(0)
                    .h(px(42.))
                    .px(px(13.))
                    .gap(px(12.))
                    .rounded(px(9.))
                    .text_color(p.nav)
                    .cursor_pointer()
                    .hover(move |r| r.bg(p.hover))
                    .focus_visible(move |s| s.bg(p.hover))
                    .child(icon("settings", 18.))
                    .child(title(tr!("picker.settings")).truncate())
                    .on_click(cx.listener(|s, _, w, cx| {
                        crate::workspace::settings::open_from_picker(s.store.clone(), w, cx)
                    })),
            )
            .child(self.version_badge(p, cx).mx(px(13.)).mt(px(8.)))
    }

    pub(super) fn home(&self, layout: &Layout, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut line = row()
            .gap(px(layout.gap))
            .flex_shrink_0()
            .child(self.card(None, layout, p, cx));
        for i in 0..(layout.columns - 1).min(TEMPLATES.len()) {
            line = line.child(self.card(Some(i), layout, p, cx));
        }
        layout
            .content()
            .child(heading(tr!("picker.home")))
            .child(
                row()
                    .mt(px(if layout.compact { 12. } else { 26. }))
                    .mb(px(14.))
                    .h(px(30.))
                    .flex_shrink_0()
                    .child(section(tr!("picker.new_tab")))
                    .child(spacer())
                    .child(
                        row()
                            .id("more-templates")
                            .tab_index(0)
                            .cursor_pointer()
                            .gap(px(6.))
                            .text_color(rgb(if p.dark { 0x90bbff } else { 0x245ec7 }))
                            .hover(|s| s.underline())
                            .focus_visible(|s| s.underline())
                            .child(title(tr!("picker.more")))
                            .child(icon("chevron-right", 16.))
                            .on_click(cx.listener(|s, _, w, cx| s.go(Step::Gallery, w, cx))),
                    ),
            )
            .child(line)
            .child(self.recents(layout, p, cx))
    }

    pub(super) fn open_panel(&self, layout: &Layout, p: Palette, cx: &mut Context<Self>) -> Div {
        layout
            .content()
            .child(heading(tr!("picker.open_tab")))
            .child(
                row()
                    .mt(px(24.))
                    .gap(px(12.))
                    .flex_shrink_0()
                    .child(self.open_folder(p, cx))
                    .child(
                        button("open-file")
                            .h(px(38.))
                            .px(px(16.))
                            .bg(p.hover)
                            .child(icon("file-text", 17.))
                            .child(tr!("picker.open_file"))
                            .on_click(cx.listener(|s, _, w, cx| s.choose_path(false, w, cx))),
                    ),
            )
            .child(self.recents(layout, p, cx))
    }

    fn open_folder(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        button("open-folder")
            .h(px(38.))
            .px(px(18.))
            .bg(p.btn)
            .text_color(p.btn_text)
            .child(icon("folder-open", 17.))
            .child(tr!("picker.open"))
            .on_click(cx.listener(|s, _, w, cx| s.choose_path(true, w, cx)))
    }

    pub(super) fn recent_results(&self, cx: &App) -> impl Iterator<Item = (usize, &PathBuf)> {
        let query = crate::i18n::search_key(self.recent_query.read(cx).value().trim());
        self.recent.iter().enumerate().filter(move |(_, path)| {
            query.is_empty() || crate::i18n::search_key(&path.to_string_lossy()).contains(&query)
        })
    }

    fn recents(&self, layout: &Layout, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut list = col()
            .id("recents")
            .flex_1()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.recent_scroll);
        let mut found = false;
        for (i, path) in self.recent_results(cx) {
            let full = path.display().to_string();
            found = true;
            let path = path.clone();
            let title_text = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            list = list.child(
                row()
                    .id(("recent", i))
                    .group("recent")
                    .tab_index(0)
                    .w_full()
                    .flex_shrink_0()
                    .h(px(64.))
                    .gap(px(14.))
                    .px(px(12.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .focus_visible(move |s| s.bg(p.hover))
                    .child(icon("folder", 22.).text_color(rgb(BLUE)))
                    .child(
                        col()
                            .id(("path", i))
                            .tooltip(tip(full.clone()))
                            .gap(px(2.))
                            .flex_1()
                            .child(title(title_text).truncate())
                            .child(label(full, 12., 17.).text_color(p.secondary).truncate()),
                    )
                    .child(
                        icon_btn(("remove", i), "x", p)
                            .tooltip(tr!("picker.remove_recent"))
                            .opacity(0.)
                            .group_hover("recent", |s| s.opacity(1.))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                s.recent.remove(i);
                                if let Err(err) = s.store.set("recent", &s.recent) {
                                    s.error = Some(err.to_string());
                                }
                                cx.notify();
                            })),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.launch(path.clone(), None, w, cx))),
            );
        }
        if !found {
            let empty = self.recent.is_empty();
            list = list.child(
                col()
                    .items_center()
                    .justify_center()
                    .flex_1()
                    .gap(px(10.))
                    .py(px(14.))
                    .flex_shrink_0()
                    .child(
                        icon(if empty { "folder-clock" } else { "search" }, 28.)
                            .text_color(p.muted),
                    )
                    .child(
                        title(if empty {
                            tr!("picker.empty_recent")
                        } else {
                            tr!("picker.no_recent")
                        })
                        .text_color(p.secondary),
                    )
                    .when(empty && self.step == Step::Home, |d| {
                        d.child(self.open_folder(p, cx))
                    }),
            );
        }
        col()
            .flex_1()
            .mt(px(if layout.compact { 20. } else { 38. }))
            .child(
                row()
                    .h(px(36.))
                    .flex_shrink_0()
                    .child(section(tr!("picker.recent")))
                    .child(spacer())
                    .when(!self.recent.is_empty(), |r| {
                        r.child(search(&self.recent_query, 250., p))
                    }),
            )
            .child(
                div()
                    .h(px(1.))
                    .bg(p.border)
                    .mt(px(12.))
                    .mb(px(4.))
                    .flex_shrink_0(),
            )
            .child(list.vertical_scrollbar(&self.recent_scroll))
    }

    pub(super) fn gallery_results(&self, cx: &App) -> Vec<Option<usize>> {
        let query = self.query.read(cx).value();
        let mut matches = Vec::new();
        if self.category.is_none()
            && (query.trim().is_empty()
                || crate::i18n::search_key(tr!("picker.blank"))
                    .contains(&crate::i18n::search_key(query.trim())))
        {
            matches.push(None);
        }
        for (i, t) in TEMPLATES.iter().enumerate() {
            if self.category.is_none_or(|category| category == t.category) && t.matches(&query) {
                matches.push(Some(i));
            }
        }
        matches
    }

    pub(super) fn gallery(&self, layout: &Layout, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut filters = row()
            .w_full()
            .flex_wrap()
            .gap(px(6.))
            .mt(px(22.))
            .mb(px(18.))
            .flex_shrink_0();
        for (i, category) in std::iter::once(None)
            .chain(CATEGORIES.iter().copied().map(Some))
            .enumerate()
        {
            let active = self.category == category;
            let text = category.map(crate::i18n::text).unwrap_or(tr!("picker.all"));
            filters = filters.child(
                row()
                    .id(("category", i))
                    .tab_index(0)
                    .cursor_pointer()
                    .rounded(px(16.))
                    .h(px(30.))
                    .px(px(12.))
                    .border_1()
                    .border_color(p.border)
                    .text_color(p.secondary)
                    .when(active, |r| {
                        r.bg(p.btn).text_color(p.btn_text).border_color(p.btn)
                    })
                    .when(!active, |r| r.hover(move |s| s.bg(p.hover)))
                    .focus_visible(move |s| s.border_color(p.focus))
                    .child(label(text, 13., 18.).font_weight(FontWeight::MEDIUM))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.category = category;
                        s.gallery_scroll.set_offset(point(px(0.), px(0.)));
                        cx.notify();
                    })),
            );
        }
        let matches = self.gallery_results(cx);
        let mut grid = col()
            .id("template-grid")
            .flex_1()
            .w_full()
            .gap(px(24.))
            .pb(px(18.))
            .overflow_y_scroll()
            .track_scroll(&self.gallery_scroll);
        if matches.is_empty() {
            grid = grid.child(
                col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .child(icon("search", 30.).text_color(p.muted))
                    .child(section(tr!("picker.no_templates")))
                    .child(label(tr!("picker.try_again"), 14., 20.).text_color(p.secondary)),
            );
        }
        for group in matches.chunks(layout.columns) {
            let mut line = row().items_start().gap(px(layout.gap)).flex_shrink_0();
            for &index in group {
                line = line.child(self.card(index, layout, p, cx));
            }
            grid = grid.child(line);
        }
        layout
            .content()
            .child(
                row()
                    .gap(px(12.))
                    .flex_shrink_0()
                    .child(heading(tr!("picker.new_tab")))
                    .child(spacer())
                    .child(search(&self.query, layout.width.min(340.), p)),
            )
            .child(filters)
            .child(grid.vertical_scrollbar(&self.gallery_scroll))
    }

    fn card(
        &self,
        index: Option<usize>,
        layout: &Layout,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let template = index.map(|i| &TEMPLATES[i]);
        let name = template.map(Template::name).unwrap_or(tr!("picker.blank"));
        let thumb = index
            .and_then(|i| self.thumbnails.get(i))
            .and_then(Option::as_ref);
        let ratio = thumb.map(|v| v.ratio).unwrap_or(0.73);
        let h = (layout.height - 30.)
            .min((layout.card - 28.) / ratio)
            .floor();
        let width = (h * ratio).round();
        let paper = center()
            .w(px(width))
            .h(px(h))
            .bg(white())
            .shadow_sm()
            .border_1()
            .border_color(rgb(0xe1e4e8))
            .overflow_hidden()
            .when_some(thumb, |d, t| {
                d.child(
                    img(t.image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
            })
            .when(template.is_none(), |d| {
                d.child(icon("plus", 32.).text_color(rgb(BLUE)))
            });
        let tint = match template.map(|t| t.category) {
            Some("template.academic") => 0x7398ce,
            Some("template.professional") => 0x52ab99,
            Some("template.presentations") => 0x8874cf,
            Some("template.education") => 0xda9f54,
            Some("template.vietnamese") => 0xcf8370,
            _ => 0x98a3b5,
        };
        col()
            .id(template.map(|t| t.id).unwrap_or("blank"))
            .tab_index(0)
            .group("template")
            .w(px(layout.card))
            .flex_shrink_0()
            .gap(px(9.))
            .cursor_pointer()
            .focus_visible(|s| s.underline())
            .child(
                center()
                    .w_full()
                    .h(px(layout.height))
                    .rounded(px(10.))
                    .bg(rgb(tint).opacity(if p.dark { 0.19 } else { 0.14 }))
                    .border_1()
                    .border_color(p.border_light)
                    .group_hover("template", move |s| s.border_color(p.focus))
                    .child(paper),
            )
            .child(title(name).truncate())
            .tooltip(tip(template
                .map(Template::description)
                .unwrap_or(tr!("picker.blank_note"))))
            .on_click(cx.listener(move |s, _, w, cx| s.begin_setup(template, w, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::Layout;
    #[test]
    fn grid_fits_resized_windows() {
        for (width, height, cols) in [(800., 560., 3), (1200., 800., 5), (1440., 900., 6)] {
            assert_eq!(Layout::for_size(width, height).columns, cols);
        }
        let mut previous = 0;
        for width in 800..=2000 {
            let l = Layout::for_size(width as f32, 800.);
            assert!(l.columns >= previous, "Lost a column at {width}px");
            assert!(l.card * l.columns as f32 + l.gap * (l.columns - 1) as f32 <= l.width);
            assert!(l.width + l.side + l.inset * 2. <= width as f32);
            previous = l.columns;
        }
    }
}
