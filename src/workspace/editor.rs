pub(super) mod symbols;
use super::*;
use gpui_component::{Disableable as _, Sizable as _};
use regex::RegexBuilder;

mod peek;

type EquationPreview = (Range<usize>, Point<Pixels>, Option<Arc<Image>>);
pub(super) struct Find {
    pub visible: bool,
    pressed: bool,
    search: Entity<InputState>,
    replace: Entity<InputState>,
    expanded: bool,
    exact: bool,
    regex: bool,
    pub selection: Option<(Point<Pixels>, Range<usize>)>,
    pub hover: Option<EquationPreview>,
    peek: Option<peek::Peek>,
    pub hover_id: u64,
}
impl Find {
    pub fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let search = input("input.search", w, cx);
        let replace = input("input.replace", w, cx);
        cx.subscribe_in(&search, w, |s, _, ev: &InputEvent, w, cx| match ev {
            InputEvent::Change if s.find.visible => s.find_next(0, w, cx),
            InputEvent::PressEnter { shift, .. } => s.find_next(if *shift { -1 } else { 1 }, w, cx),
            _ => {}
        })
        .detach();
        cx.subscribe_in(&replace, w, |s, _, ev: &InputEvent, w, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                s.replace_match(false, w, cx)
            }
        })
        .detach();
        Self {
            visible: false,
            pressed: false,
            expanded: false,
            exact: false,
            regex: false,
            search,
            replace,
            selection: None,
            hover: None,
            peek: None,
            hover_id: 0,
        }
    }
    fn matches(&self, text: &str, cx: &App) -> Vec<Range<usize>> {
        let s = value(&self.search, cx);
        if s.is_empty() {
            return vec![];
        }
        let pattern = if self.regex { s } else { regex::escape(&s) };
        RegexBuilder::new(&pattern)
            .case_insensitive(!self.exact)
            .multi_line(true)
            .build()
            .map(|r| {
                r.find_iter(text)
                    .filter(|m| !m.is_empty())
                    .take(100000)
                    .map(|m| m.range())
                    .collect()
            })
            .unwrap_or_default()
    }
}
pub(super) const WRAPS: [(&str, &str, &str, &str); 9] = [
    ("command.bold", "bold", "\\textbf{", "}"),
    ("command.italic", "italic", "\\textit{", "}"),
    ("command.code", "code", "\\texttt{", "}"),
    ("editor.heading1", "heading-1", "\\section{", "}"),
    ("editor.heading2", "heading-2", "\\subsection{", "}"),
    ("command.list_item", "list", "\\item ", ""),
    ("command.inline_math", "sigma", "$", "$"),
    (
        "command.display_math",
        "square-function",
        "\\[\n  ",
        "\n\\]",
    ),
    ("command.insert_citation", "quote", "\\cite{", "}"),
];

impl Workspace {
    pub(super) fn format(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.active_tab().filter(|t| t.kind == Kind::Tex) else {
            return;
        };
        match crate::runtime::format_tex(&t.syntax.text, &self.root) {
            Ok(result) if result != t.syntax.text => {
                let caret = t
                    .editor
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .cursor()
                    .min(result.len());
                let at = result.floor_char_boundary(caret);
                self.replace(0..t.syntax.text.len(), result, Some(at..at), w, cx);
            }
            Err(e) => self.error(e, cx),
            _ => {}
        }
    }
    pub(super) fn replace(
        &mut self,
        r: Range<usize>,
        text: String,
        selection: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(e) = self.active_editor() {
            if !e.read(cx).is_editable() {
                return;
            }
            self.find.selection = None;
            e.update(cx, |s, cx| {
                s.set_selected_range(r, cx);
                s.replace(text, w, cx);
                if let Some(selection) = selection {
                    s.set_selected_range(selection, cx);
                }
                s.focus(w, cx)
            });
            self.changed(&e, w, cx);
        }
    }
    pub(super) fn wrap(&mut self, which: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.active_editor() else {
            return;
        };
        let selected = e.read(cx).selected_range();
        let text = &self.active_tab().unwrap().syntax.text;
        let Some(slice) = text.get(selected.clone()) else {
            return;
        };
        let (_, _, left, right) = WRAPS[which];
        let inner = selected.start + left.len()..selected.end + left.len();
        let replacement = format!("{left}{slice}{right}");
        self.replace(selected, replacement, Some(inner), w, cx)
    }
    pub(super) fn comment(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.active_editor() else {
            return;
        };
        let r = e.read(cx).selected_range();
        let text = &self.active_tab().unwrap().syntax.text;
        let (r, value) = latex::toggle_comment(text, r);
        let selected = r.start..r.start + value.len();
        self.replace(r, value, Some(selected), w, cx)
    }
    pub(super) fn search_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else {
            return;
        };
        let selected = editor.read(cx).selected_range();
        if let Some(text) = self.active_tab().unwrap().syntax.text.get(selected)
            && !text.is_empty()
            && !text.contains('\n')
        {
            set_input(&self.find.search, text.to_string(), w, cx);
        }
        self.find.expanded = false;
        self.find.regex = false;
        self.find.exact = false;
        self.find.visible = true;
        self.find.selection = None;
        self.mark_matches(cx);
        let len = value(&self.find.search, cx).len();
        self.find.search.update(cx, |f, cx| {
            f.focus(w, cx);
            f.set_selected_range(0..len, cx)
        });
        cx.notify()
    }
    pub(super) fn reset_find(&mut self, cx: &mut Context<Self>) {
        self.close_reference(cx);
        if self.find.visible
            && let Some(m) = self.active_tab().and_then(|t| t.matches.as_ref())
        {
            m.clear(cx);
        }
        self.find.visible = false;
    }
    pub(super) fn advanced_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.find.visible {
            self.search_editor(w, cx)
        }
        self.find.expanded = true;
        focus_input(&self.find.replace, w, cx);
        cx.notify();
    }
    pub(super) fn mark_matches(&mut self, cx: &mut Context<Self>) {
        let Some(i) = self.active else { return };
        let Some(e) = self.tabs[i].editor.clone() else {
            return;
        };
        let ranges = self.find.matches(&self.tabs[i].syntax.text, cx);
        let marks = ranges
            .into_iter()
            .map(|r| {
                gpui_component::input::TextDecoration::new(
                    r,
                    HighlightStyle {
                        background_color: Some(rgba(0xffc00055).into()),
                        ..Default::default()
                    },
                )
            })
            .collect();
        if let Some(m) = &self.tabs[i].matches {
            m.set(marks, cx)
        } else {
            self.tabs[i].matches =
                Some(e.update(cx, |s, cx| s.create_decorations_collection(marks, cx)))
        }
    }
    pub(super) fn hide_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.reset_find(cx);
        set_input(&self.find.search, "", w, cx);
        if let Some(editor) = self.active_editor() {
            editor.update(cx, |s, cx| s.focus(w, cx));
        }
        cx.notify()
    }
    fn find_next(&mut self, dir: i32, _w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else {
            return;
        };
        if dir == 0 {
            self.mark_matches(cx);
        }
        let matches = self
            .find
            .matches(&self.active_tab().unwrap().syntax.text, cx);
        let sel = editor.read(cx).selected_range();
        let range = match dir {
            -1 => matches
                .iter()
                .rev()
                .find(|m| m.start < sel.start)
                .or(matches.last()),
            0 => matches
                .iter()
                .find(|m| m.start >= sel.start)
                .or(matches.first()),
            _ => matches
                .iter()
                .find(|m| m.start > sel.start)
                .or(matches.first()),
        };
        if let Some(r) = range {
            editor.update(cx, |s, cx| folding::reveal(s, r.clone(), cx));
        }
        cx.notify()
    }
    fn replace_match(&mut self, all: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else {
            return;
        };
        let text = &self.active_tab().unwrap().syntax.text;
        let mut matches = self.find.matches(text, cx);
        let replacement = value(&self.find.replace, cx);
        if matches.is_empty() {
            return;
        }
        if all {
            let mut result = text.clone();
            for r in matches.drain(..).rev() {
                result.replace_range(r, &replacement);
            }
            self.replace(0..text.len(), result, None, w, cx);
        } else {
            let sel = editor.read(cx).selected_range();
            let current = matches
                .iter()
                .find(|m| m.start >= sel.start)
                .unwrap_or(&matches[0]);
            self.replace(current.clone(), replacement, None, w, cx);
        }
        self.find_next(0, w, cx);
        focus_input(&self.find.replace, w, cx)
    }
    fn find_bar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let query = value(&self.find.search, cx);
        let matches = self
            .active_tab()
            .map(|t| self.find.matches(&t.syntax.text, cx))
            .unwrap_or_default();
        let selected = self.active_editor().map(|e| e.read(cx).selected_range());
        let index = matches
            .iter()
            .position(|r| Some(r) == selected.as_ref())
            .unwrap_or(0)
            + 1;
        let count = if matches.is_empty() {
            tr!("editor.empty").to_string()
        } else {
            tr!("editor.match", index = index, total = matches.len())
        };
        let field_width = (self.editor_width - 200.).clamp(96., 240.);
        let field = |search: &Entity<InputState>| {
            row()
                .h(px(COMPACT_HEIGHT))
                .w(px(field_width))
                .flex_shrink_0()
                .child(field_input(search, p).small().min_h(px(COMPACT_HEIGHT)))
        };
        let step = |sym: &'static str, key: &'static str| {
            icon_btn(key, sym, p)
                .size(px(24.))
                .text_color(p.muted)
                .disabled(matches.is_empty())
        };
        let bar = row()
            .w_full()
            .h(px(CONTROL_HEIGHT + 4.))
            .gap(px(4.))
            .px(px(8.))
            .child(field(&self.find.search))
            .child(
                row()
                    .gap(px(2.))
                    .child(
                        step("chevron-up", "f-prev")
                            .tooltip(tr!("common.previous"))
                            .on_click(cx.listener(|s, _, w, cx| s.find_next(-1, w, cx))),
                    )
                    .child(
                        step("chevron-down", "f-next")
                            .tooltip(tr!("common.next"))
                            .on_click(cx.listener(|s, _, w, cx| s.find_next(1, w, cx))),
                    ),
            )
            .when(!query.is_empty(), |d| {
                d.child(
                    label(count.clone(), 12., 16.)
                        .truncate()
                        .text_color(p.muted)
                        .id("find-count")
                        .tooltip(tip(count)),
                )
            })
            .child(spacer())
            .child(
                icon_btn("f-close", "x", p)
                    .size(px(24.))
                    .tooltip(tr!("common.close"))
                    .on_click(cx.listener(|s, _, w, cx| s.hide_search(w, cx))),
            );
        col()
            .w_full()
            .flex_shrink_0()
            .bg(p.code)
            .border_b_1()
            .border_color(p.border)
            .child(bar)
            .when(self.find.expanded, |d| {
                d.child(
                    row()
                        .h(px(CONTROL_HEIGHT + 4.))
                        .px(px(8.))
                        .gap(px(4.))
                        .child(field(&self.find.replace))
                        .child(
                            icon_btn("exact", "case-sensitive", p)
                                .size(px(26.))
                                .tooltip(tr!("editor.match_case"))
                                .toggled(self.find.exact)
                                .when(self.find.exact, |d| d.bg(p.selected).text_color(p.accent))
                                .on_click(cx.listener(|v, _, w, cx| {
                                    v.find.exact = !v.find.exact;
                                    v.find_next(0, w, cx)
                                })),
                        )
                        .child(
                            icon_btn("regex", "regex", p)
                                .size(px(26.))
                                .tooltip(tr!("editor.regex"))
                                .toggled(self.find.regex)
                                .when(self.find.regex, |d| d.bg(p.selected).text_color(p.accent))
                                .on_click(cx.listener(|v, _, w, cx| {
                                    v.find.regex = !v.find.regex;
                                    v.find_next(0, w, cx)
                                })),
                        )
                        .child(
                            icon_btn("replace", "replace", p)
                                .size(px(26.))
                                .disabled(matches.is_empty())
                                .tooltip(tr!("input.replace"))
                                .on_click(cx.listener(|s, _, w, cx| s.replace_match(false, w, cx))),
                        )
                        .child(
                            icon_btn("replace-all", "replace-all", p)
                                .size(px(26.))
                                .disabled(matches.is_empty())
                                .tooltip(tr!("editor.replace_all"))
                                .on_click(cx.listener(|s, _, w, cx| s.replace_match(true, w, cx))),
                        ),
                )
            })
    }

    fn toolbar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let compact = self.editor_width < 390.;
        let show_tools_label = self.editor_width >= 330.;
        let mut strip = row()
            .id("tabstrip")
            .role(Role::TabList)
            .flex_1()
            .overflow_x_scroll()
            .track_scroll(&self.tab_scroll)
            .gap(px(4.))
            .h(px(ICON_BUTTON_SIZE));
        let mut counts = std::collections::HashMap::new();
        for tab in &self.tabs {
            *counts.entry(basename(&tab.rel)).or_insert(0usize) += 1;
        }
        for (i, t) in self.tabs.iter().enumerate() {
            let selected = self.active == Some(i);
            let description = file_description(&t.rel, t.dirty);
            let name = basename(&t.rel);
            let duplicate = counts[name] > 1;
            let caption = if duplicate { t.rel.as_str() } else { name };
            strip = strip.child(
                button(("tab", i))
                    .group("tab")
                    .role(Role::Tab)
                    .aria_selected(selected)
                    .accessibility_label(description.clone())
                    .tooltip(description)
                    .h(px(ICON_BUTTON_SIZE))
                    .flex_shrink_0()
                    .max_w(relative(1.))
                    .px(px(if compact { 6. } else { 10. }))
                    .gap(px(if compact { 4. } else { 6. }))
                    .rounded(px(12.))
                    .text_size(px(13.))
                    .text_color(if selected { p.accent } else { p.muted })
                    .when(!compact || !duplicate, |b| b.icon(icon("file-text", 14.)))
                    .child(
                        label(caption.to_owned(), 13., 20.)
                            .min_w_0()
                            .max_w(px(157.))
                            .truncate()
                            .when(duplicate, |s| s.text_ellipsis_start()),
                    )
                    .when(t.dirty, |s| s.child(unsaved_dot(p)))
                    .child(
                        icon_btn(("close", i), "x", p)
                            .size(px(20.))
                            .when(!selected, |s| s.opacity(0.))
                            .group_hover("tab", |s| s.opacity(1.))
                            .tooltip(tr!("editor.close", file = t.rel))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                cx.stop_propagation();
                                v.close_tab(i, w, cx)
                            })),
                    )
                    .when(selected, |s| {
                        s.bg(p.selected)
                            .border_1()
                            .border_color(p.accent.opacity(0.18))
                    })
                    .on_click(cx.listener(move |v, _, w, cx| v.switch_tab(i, w, cx))),
            );
        }
        row()
            .flex_shrink_0()
            .w_full()
            .h(px(64.))
            .px(px(6.))
            .gap(px(6.))
            .child(
                icon_btn("chat", "message-square", p)
                    .tooltip(tr!("command.full_chat"))
                    .on_click(cx.listener(|v, _, w, cx| v.expand_chat(w, cx))),
            )
            .when(
                self.settings.keymap == crate::storage::Keymap::Vim
                    && self.active_editor().is_some(),
                |r| {
                    r.child(
                        label(
                            if self.editing.insert {
                                tr!("editor.insert")
                            } else {
                                tr!("editor.normal")
                            },
                            11.,
                            18.,
                        )
                        .font_family(MONO)
                        .text_color(p.secondary)
                        .px(px(6.))
                        .rounded(px(5.))
                        .bg(p.hover),
                    )
                },
            )
            .child(strip)
            .when(self.is_note(), |bar| self.note_controls(bar, p, cx))
            .child(
                button("tools")
                    .h(px(ICON_BUTTON_SIZE))
                    .min_w(px(if show_tools_label { 81. } else { 48. }))
                    .flex_shrink_0()
                    .px(px(10.))
                    .text_size(px(12.))
                    .aria_expanded(self.panel != Panel::Pdf)
                    .when(self.panel != Panel::Pdf, |b| {
                        b.bg(p.selected).text_color(p.accent)
                    })
                    .when(self.panel == Panel::Pdf, |b| {
                        b.bg(p.hover).text_color(p.secondary)
                    })
                    .child(icon("grid-2x2", 14.))
                    .when(show_tools_label, |s| s.child(tr!("menu.tools")))
                    .tooltip(tr!("menu.tools"))
                    .accessibility_label(tr!("menu.tools"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.show_panel(
                            if v.panel == Panel::Pdf {
                                Panel::Info
                            } else {
                                Panel::Pdf
                            },
                            cx,
                        )
                    })),
            )
    }

    pub(super) fn selected_text(&self, cx: &App) -> Option<(String, String)> {
        let t = self.active_tab()?;
        let range = t.editor.as_ref()?.read(cx).selected_range();
        if range.is_empty() {
            return None;
        }
        let text = t.syntax.text.get(range.clone())?.to_string();
        let (l, c) = latex::line_col(&t.syntax.text, range.start);
        let (end, col) = latex::line_col(&t.syntax.text, range.end);
        Some((format!("@{}:{l}:{c}-{end}:{col}", t.rel), text))
    }
    pub(super) fn selection_prompt(
        &mut self,
        suggest: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prepare_passage(suggest, crate::conversation::passage::Intent::Revise, w, cx);
    }
    fn text_view(&self, editor: Entity<EditorState>, p: Palette, cx: &mut Context<Self>) -> Div {
        let fs = self.settings.font_size as f32 * self.font_scale();
        let code_bg = p.code;
        let gutter_bg = if p.dark { p.code } else { p.side };
        let gutter = GutterStyle::default()
            .with_gap(px(24.))
            .with_line_number_color(p.muted)
            .with_active_line_number_color(p.muted)
            .with_line_number_font_family(MONO)
            .with_line_number_font_size(px(fs));
        let full = Editor::new(&editor)
            .readonly(
                self.active_tab()
                    .is_some_and(|t| self.links.contains(&t.rel)),
            )
            .appearance(false)
            .bordered(false)
            .h(relative(1.))
            .font_family(MONO)
            .text_size(px(fs))
            .line_height(px((fs * 1.4 * 64.).floor() / 64.))
            .text_color(p.text)
            .gutter_style(gutter);
        let mut view = col()
            .map(|root| self.command_actions(root, actions::Target::Editor, cx))
            .relative()
            .size_full()
            .bg(code_bg)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(px(53.))
                    .bg(gutter_bg)
                    .border_r_1()
                    .border_color(p.border),
            )
            .child(
                col()
                    .absolute()
                    .top(px(-5.))
                    .left(px(-6.))
                    .right(px(2.))
                    // Keep the source viewport above the floating chat dock.
                    .bottom(if self.previewing_note() {
                        px(0.)
                    } else {
                        self.chat.dock_height()
                    })
                    .child(full),
            )
            .overflow_hidden()
            .capture_any_mouse_down(cx.listener(|s, event: &MouseDownEvent, w, cx| {
                if event.button == MouseButton::Right {
                    let popup = s
                        .spelling_hit(event.position, cx)
                        .map(Popup::Spelling)
                        .unwrap_or(Popup::Editor);
                    s.menu(popup, event.position, cx);
                    cx.stop_propagation();
                    w.prevent_default()
                } else if event.button == MouseButton::Left {
                    if (event.modifiers.platform || event.modifiers.control)
                        && s.definition_click(event.position, w, cx)
                    {
                        w.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                    s.find.pressed = true;
                    if s.find.selection.take().is_some() {
                        cx.notify()
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, w, cx| {
                    if !std::mem::take(&mut s.find.pressed) {
                        return;
                    }
                    let pos = e.position;
                    cx.defer_in(w, move |s, _w, cx| {
                        s.find.selection = s
                            .active_editor()
                            .map(|e| e.read(cx).selected_range())
                            .filter(|r| !r.is_empty())
                            .map(|r| (pos, r));
                        cx.notify();
                    });
                }),
            )
            .on_scroll(cx.listener(|s, _, _, cx| {
                s.close_reference(cx);
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.find.pressed = false),
            )
            .on_mouse_move(
                cx.listener(|s, e: &MouseMoveEvent, w, cx| s.math_at(e.position, w, cx)),
            );
        view = self.merge_layers(view, &editor, p, cx);
        if let Some((_, pos, Some(img_data))) = &self.find.hover {
            view = view.child(
                col()
                    .absolute()
                    .left(px((f32::from(pos.x) - self.sidebar_width)
                        .clamp(6., (self.editor_width - 396.).max(6.))))
                    .top(pos.y - px(54. + crate::menus::height()))
                    .px(px(12.))
                    .py(px(8.))
                    .max_w(px(384.))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .rounded(px(8.))
                    .shadow(panel_shadows().to_vec())
                    .child(label(tr!("editor.preview"), 12., 16.).text_color(p.muted))
                    .child(
                        img(img_data.clone())
                            .max_w(px(355.))
                            .max_h(px(110.))
                            .object_fit(ObjectFit::Contain),
                    ),
            );
        }
        view
    }
    pub(super) fn render_editor(
        &mut self,
        p: Palette,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.prepare_merge(p, cx);
        let active = self.active_tab();
        let review = self.tools.compare.is_none()
            && active
                .is_some_and(|t| t.editor.is_some() && self.chat.review.for_file(&t.rel).is_some());
        let editor = if self.tools.compare.is_some() {
            self.comparison(p, cx)
        } else if let Some(t) = active {
            if t.large {
                let size = self
                    .files
                    .iter()
                    .find(|f| f.rel == t.rel)
                    .map(|f| f.size)
                    .unwrap_or_default() as f32
                    / 1048576.;
                center()
                    .size_full()
                    .flex_col()
                    .gap(px(14.))
                    .child(icon("triangle-alert", 28.))
                    .child(title(t.rel.clone()))
                    .child(
                        label(tr!("editor.large", size = format!("{size:.1}")), 13., 20.)
                            .text_color(p.muted),
                    )
                    .child(
                        button("open-anyway")
                            .border_1()
                            .border_color(p.border)
                            .px(px(16.))
                            .h(px(32.))
                            .child(tr!("editor.open"))
                            .on_click(cx.listener(|s, _, w, cx| s.confirm_large(w, cx))),
                    )
            } else if let Some(doc) = &t.document {
                let text = doc
                    .get()
                    .cloned()
                    .unwrap_or_else(|| tr!("editor.reading").into());
                col()
                    .size_full()
                    // End the scrollable preview above the floating chat input.
                    .pb(self.chat.dock_height())
                    .overflow_hidden()
                    .child(
                        row()
                            .px(px(18.))
                            .h(px(36.))
                            .flex_shrink_0()
                            .gap(px(6.))
                            .text_color(p.muted)
                            .child(icon("file-text", 14.))
                            .child(label(tr!("editor.read_only"), 13., 18.)),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("document-preview-{}", t.rel)))
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .px(px(18.))
                            .pb(px(12.))
                            .child(
                                gpui_component::text::TextView::markdown("reference-text", text)
                                    .w_full()
                                    .selectable(true)
                                    .image_source(|_| ImageSource::Custom(Arc::new(|_, _| None)))
                                    .on_link_click(|_, _, _, _| {}),
                            ),
                    )
            } else if let Some(e) = t.editor.clone() {
                let source = self.text_view(e, p, cx);
                if let Some(link) = self.links.0.get(&t.rel) {
                    col()
                        .size_full()
                        .child(self.linked_bar(&t.rel, link, p, cx))
                        .child(div().flex_1().min_h_0().child(source))
                } else if self.previewing_note() {
                    self.note_split(source, &t.syntax.text, p)
                } else {
                    source
                }
            } else if t.kind == Kind::Image {
                self.image_view(p, w, cx)
            } else {
                self.render_pdf(true, p, w, cx)
            }
        } else {
            center()
                .size_full()
                .text_color(p.muted)
                .child(tr!("editor.select"))
        };
        let bar = if self
            .active_tab()
            .is_some_and(|t| t.kind == Kind::Image && !t.large)
            && self.chat.mode != ChatMode::Maximum
            && self.tools.compare.is_none()
        {
            self.image_toolbar(p, cx)
        } else {
            self.toolbar(p, cx)
        };
        col()
            .h_full()
            .relative()
            .w(px(self.editor_width))
            .flex_shrink_0()
            .rounded(px(WORKSPACE_RADIUS))
            .overflow_hidden()
            .bg(p.code)
            .child(bar)
            .when(
                self.find.visible
                    && self.chat.mode != ChatMode::Maximum
                    && self.tools.compare.is_none(),
                |s| s.child(self.find_bar(p, cx)),
            )
            .child(
                col()
                    .relative()
                    .flex_1()
                    .w_full()
                    .child(editor)
                    .when(self.tools.compare.is_none(), |s| {
                        s.child(self.dock(p, w, cx))
                    }),
            )
            .when(review, |d| d.child(self.review_bar(p, cx)))
    }
}

impl Workspace {
    fn math_at(&mut self, point: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.hover {
            return;
        }
        let hovered = self.active_tab().and_then(|t| {
            let hit = t.editor.as_ref()?.read(cx).hit_test(point)?;
            if let gpui_component::input::InputHitArea::Text { offset, .. } = hit.area {
                t.syntax
                    .math
                    .iter()
                    .find(|r| r.contains(&offset))
                    .map(|r| (r.clone(), t.syntax.text[r.clone()].to_string()))
            } else {
                None
            }
        });
        if self.find.hover.as_ref().map(|h| &h.0) == hovered.as_ref().map(|h| &h.0) {
            return;
        }
        self.find.hover_id += 1;
        let id = self.find.hover_id;
        if let Some((_, _, Some(old))) = self.find.hover.take() {
            old.remove_asset(cx);
        }
        if let Some((r, source)) = hovered {
            self.find.hover = Some((r, point, None));
            cx.spawn_in(w, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
                if this
                    .update(cx, |v, _| v.find.hover_id != id)
                    .unwrap_or(true)
                {
                    return;
                }
                let result = cx
                    .background_spawn(async move { pdf::formula(&source) })
                    .await;
                let _ = this.update(cx, |v, cx| {
                    if v.find.hover_id == id
                        && let Some(data) = &mut v.find.hover
                    {
                        data.2 = result.ok();
                        cx.notify()
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }
}
