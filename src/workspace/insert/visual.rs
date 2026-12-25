use super::*;
mod layout;
use gpui_component::input::{Redo, Undo};
use layout::{Block, Body, Span, Style};
use std::collections::HashMap;

pub(in crate::workspace) struct Visual {
    editor: EntityId,
    source: Rope,
    blocks: Vec<Block>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    images: HashMap<usize, Arc<Image>>,
    attempted: HashSet<usize>,
    busy: bool,
}

pub(super) struct Prose {
    span: Span,
    original: String,
    input: Entity<TextareaState>,
}

impl Prose {
    pub(super) fn source(&self, cx: &App) -> String {
        let text = self.input.read(cx).value();
        if text.as_ref() == self.span.text {
            return self.original.clone();
        }
        text.split('\n')
            .map(latex::plain::escape)
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(super) fn render(&self, p: Palette) -> Div {
        col()
            .flex_shrink_0()
            .gap(px(8.))
            .child(
                label(
                    match self.span.style {
                        Style::Strong => "Bold text",
                        Style::Emphasis => "Emphasis",
                        _ => "Plain text",
                    },
                    13.,
                    18.,
                )
                .text_color(p.muted),
            )
            .child(
                div()
                    .w_full()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(p.border)
                    .p(px(10.))
                    .child(
                        Textarea::new(&self.input)
                            .w_full()
                            .appearance(false)
                            .bordered(false)
                            .text_size(px(16.))
                            .line_height(px(24.)),
                    ),
            )
            .child(label("LaTeX preview", 12., 18.).text_color(p.muted))
    }
}

impl Workspace {
    fn close_visual(&mut self, cx: &mut App) {
        if let Some(view) = self.visual.take() {
            for image in view.images.into_values() {
                image.remove_asset(cx);
            }
        }
    }

    pub(in crate::workspace) fn toggle_visual(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else {
            return;
        };
        if self.visual.is_some() {
            self.close_visual(cx);
            editor.update(cx, |ed, cx| ed.focus(w, cx));
        } else {
            if !self.active_tab().is_some_and(|t| t.kind == Kind::Tex) {
                return;
            }
            self.reset_find(cx);
            self.find.selection = None;
            self.visual = Some(self.visual_document(&editor, cx));
            self.visual.as_ref().unwrap().focus.focus(w, cx);
        }
        cx.notify();
    }

    fn visual_document(&self, editor: &Entity<EditorState>, cx: &mut Context<Self>) -> Visual {
        let tab = self.active_tab().unwrap();
        let blocks = layout::parse(&tab.syntax.text, &tab.syntax.math);
        let caret = editor.read(cx).cursor();
        let scroll = ScrollHandle::new();
        let anchor = blocks
            .partition_point(|b| b.range.end < caret)
            .min(blocks.len().saturating_sub(1));
        if !blocks.is_empty() {
            scroll.scroll_to_item(anchor);
        }
        Visual {
            editor: editor.entity_id(),
            source: editor.read(cx).text().clone(),
            blocks,
            scroll,
            focus: cx.focus_handle(),
            images: HashMap::new(),
            attempted: HashSet::new(),
            busy: false,
        }
    }

    pub(in crate::workspace) fn prepare_visual(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.visual.as_ref() else {
            return;
        };
        let Some(editor) = self.active_editor().filter(|e| {
            e.entity_id() == view.editor && !self.find.visible && self.tools.compare.is_none()
        }) else {
            self.close_visual(cx);
            return;
        };
        if self.dialog.is_none() && editor.focus_handle(cx).is_focused(w) {
            view.focus.focus(w, cx);
        }
        if view.source != *editor.read(cx).text() {
            let focused = view.focus.is_focused(w);
            self.close_visual(cx);
            self.visual = Some(self.visual_document(&editor, cx));
            if focused {
                self.visual.as_ref().unwrap().focus.focus(w, cx);
            }
        }
        self.load_visual_image(cx);
    }

    // Resolve only visible objects. Keep a single offline renderer busy at a time.
    fn load_visual_image(&mut self, cx: &mut Context<Self>) {
        let Some(v) = &mut self.visual else {
            return;
        };
        if v.busy {
            return;
        }
        let first = v.scroll.top_item().saturating_sub(2);
        let end = (v.scroll.bottom_item() + 5).min(v.blocks.len());
        let Some(i) = (first..end).find(|&i| {
            !v.attempted.contains(&i)
                && matches!(v.blocks[i].body, Body::Equation | Body::Figure(..))
        }) else {
            return;
        };
        let path = if let Body::Figure(name, _) = &v.blocks[i].body {
            Some(name.clone())
        } else {
            None
        };
        let range = v.blocks[i].range.clone();
        v.attempted.insert(i);
        v.busy = true;
        let id = v.focus.clone();
        let root = self.root.clone();
        let Some(tab) = self.active_tab() else {
            return;
        };
        let expr = tab.syntax.text[range].to_string();
        let main = if self.build.root.is_empty() {
            tab.rel.clone()
        } else {
            self.build.root.clone()
        };
        cx.spawn(async move |this, cx| {
            let preview = cx
                .background_spawn(async move {
                    if let Some(path) = path {
                        figure::project_thumbnail(&root, &main, &path)
                    } else {
                        pdf::formula(&expr)
                    }
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Some(v) = &mut s.visual
                    && v.focus == id
                {
                    if let Ok(image) = preview {
                        v.images.insert(i, image);
                    }
                    v.busy = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn activate_span(&mut self, span: Span, w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor() else {
            return;
        };
        if !self
            .visual
            .as_ref()
            .is_some_and(|v| v.editor == editor.entity_id() && v.source == *editor.read(cx).text())
        {
            return;
        }
        let range = span.range.clone();
        if span.style == Style::Source {
            self.toggle_visual(w, cx);
            editor.update(cx, |ed, cx| {
                ed.set_selected_range(range.start..range.start, cx)
            });
            return;
        }
        if span.style == Style::Math {
            editor.update(cx, |ed, cx| {
                ed.set_selected_range(range.start..range.start, cx)
            });
            self.open_equation(false, w, cx);
            return;
        }
        let original = self.active_tab().unwrap().syntax.text[range.clone()].to_string();
        let input = cx.new(|cx| TextareaState::new(w, cx).soft_wrap(true).auto_grow(2, 8));
        input.update(cx, |s, cx| {
            s.set_value(span.text.clone(), w, cx);
            s.focus(w, cx);
        });
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        self.start_insert(
            Draft::Prose(Prose {
                span,
                original,
                input,
            }),
            cx,
        );
        if let Some(state) = &mut self.insert {
            state.range = range;
        }
        cx.notify();
    }

    fn visual_table(&mut self, at: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.active_editor() {
            editor.update(cx, |ed, cx| ed.set_selected_range(at..at, cx));
            self.edit_table(w, cx);
        }
    }
}

impl Visual {
    fn prose(
        index: usize,
        level: usize,
        marker: &str,
        spans: &[Span],
        p: Palette,
        cx: &Context<Workspace>,
    ) -> Div {
        let mut text = marker.to_string();
        let mut styles = Vec::new();
        let mut ranges = Vec::new();
        for span in spans {
            let start = text.len();
            text.push_str(&span.text);
            let range = start..text.len();
            let mut hi = HighlightStyle::default();
            match span.style {
                Style::Strong => hi.font_weight = Some(FontWeight::BOLD),
                Style::Emphasis => {
                    hi.font_style = Some(FontStyle::Italic);
                    hi.font_weight = Some(FontWeight::MEDIUM);
                }
                Style::Math => {
                    hi.font_style = Some(FontStyle::Italic);
                    hi.color = Some(p.focus);
                }
                Style::Source => {
                    hi.color = Some(p.muted);
                    hi.background_color = Some(p.hover);
                }
                _ => {}
            }
            styles.push((range.clone(), hi));
            ranges.push(range);
        }
        let fs = [16., 25., 21., 18.][level];
        let spans = spans.to_vec();
        let workspace = cx.weak_entity();
        div()
            .w_full()
            .text_size(px(fs))
            .line_height(px(fs * 1.48))
            .when(level != 0, |s| {
                s.font_weight(FontWeight::SEMIBOLD).mt(px(8.))
            })
            .when(!marker.is_empty(), |s| s.pl(px(16.)))
            .child(
                InteractiveText::new(
                    ("visual-prose", index),
                    StyledText::new(text).with_highlights(styles),
                )
                .on_click(ranges, move |i, w, cx| {
                    let _ = workspace.update(cx, |s, cx| s.activate_span(spans[i].clone(), w, cx));
                }),
            )
    }

    fn object(&self, i: usize, fallback: &str, p: Palette) -> Div {
        let frame = center().w_full().min_h(px(58.)).rounded(px(9.)).bg(p.hover);
        if let Some(image) = self.images.get(&i) {
            frame
                .bg(rgb(0xffffff))
                .h(px(if matches!(self.blocks[i].body, Body::Figure(..)) {
                    174.
                } else {
                    70.
                }))
                .p(px(10.))
                .child(
                    img(image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
        } else {
            frame.child(
                label(fallback.to_string(), 14., 20.)
                    .font_family(MONO)
                    .text_color(p.muted),
            )
        }
    }

    fn block(&self, i: usize, source: &str, p: Palette, cx: &mut Context<Workspace>) -> Div {
        let block = &self.blocks[i];
        let range = block.range.clone();
        let raw = &source[range.clone()];
        let show = Span {
            range: range.clone(),
            style: Style::Source,
            text: String::new(),
        };
        let mut content = col().w_full().gap(px(6.));
        match &block.body {
            Body::Source => {
                let first = raw.lines().next().unwrap_or_default();
                let name = if raw.lines().count() > 1 {
                    format!("{first}   …   {} lines", raw.lines().count())
                } else {
                    first.to_string()
                };
                content = content.child(
                    row()
                        .id(("visual-source", i))
                        .w_full()
                        .gap(px(10.))
                        .px(px(10.))
                        .py(px(6.))
                        .bg(p.hover)
                        .rounded(px(8.))
                        .text_color(p.muted)
                        .cursor_pointer()
                        .child(icon("code", 14.))
                        .child(label(name, 12., 18.).font_family(MONO).truncate())
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.activate_span(show.clone(), w, cx)),
                        ),
                );
            }
            Body::Text {
                level,
                marker,
                spans,
            } => content = content.child(Self::prose(i, *level, marker, spans, p, cx)),
            Body::Equation => {
                content = content.child(
                    self.object(i, raw, p)
                        .id(("visual-math", i))
                        .cursor_pointer()
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.activate_span(
                                Span {
                                    style: Style::Math,
                                    ..show.clone()
                                },
                                w,
                                cx,
                            )
                        })),
                );
            }
            Body::Table(table, caption) => {
                let mut grid = col()
                    .w_full()
                    .id(("visual-grid", i))
                    .cursor_pointer()
                    .border_1()
                    .border_color(p.border)
                    .rounded(px(7.))
                    .overflow_hidden();
                for (r, cells) in table.cells.iter().take(8).enumerate() {
                    let mut tr = row().w_full().when(r % 2 == 0, |line| line.bg(p.hover));
                    for (c, cell) in cells.iter().take(6).enumerate() {
                        let align = match table.align[c] {
                            crate::table::Align::Left => TextAlign::Left,
                            crate::table::Align::Center => TextAlign::Center,
                            crate::table::Align::Right => TextAlign::Right,
                        };
                        tr = tr.child(
                            label(cell.clone(), 14., 20.)
                                .min_w_0()
                                .flex_1()
                                .px(px(8.))
                                .py(px(4.))
                                .text_align(align)
                                .truncate(),
                        );
                    }
                    grid = grid.child(tr);
                }
                let at = range.start;
                content = content.child(
                    grid.on_click(cx.listener(move |s, _, w, cx| s.visual_table(at, w, cx))),
                );
                if table.cells.len() > 8 || table.align.len() > 6 {
                    content = content.child(
                        label(
                            format!(
                                "{} rows × {} columns · Click to edit all",
                                table.cells.len(),
                                table.align.len()
                            ),
                            12.,
                            18.,
                        )
                        .text_color(p.muted),
                    );
                }
                if let Some(caption) = caption {
                    content = content.child(Self::prose(
                        i,
                        0,
                        "Table · ",
                        std::slice::from_ref(caption),
                        p,
                        cx,
                    ));
                }
            }
            Body::Figure(path, caption) => {
                content = content.child(
                    self.object(i, path, p)
                        .id(("visual-figure", i))
                        .cursor_pointer()
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.activate_span(show.clone(), w, cx)),
                        ),
                );
                if let Some(caption) = caption {
                    content = content.child(Self::prose(
                        i,
                        0,
                        "Figure · ",
                        std::slice::from_ref(caption),
                        p,
                        cx,
                    ));
                }
            }
        }
        content
            .flex_shrink_0()
            .rounded(px(8.))
            .px(px(6.))
            .py(px(4.))
    }

    pub(in crate::workspace) fn render(
        &self,
        editor: Entity<EditorState>,
        source: &str,
        dock: Pixels,
        p: Palette,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let handle = editor.focus_handle(cx);
        let mut body = col()
            .id("visual-surface")
            .track_focus(&self.focus)
            .track_scroll(&self.scroll)
            .size_full()
            .overflow_y_scroll()
            .px(px(24.))
            .pt(px(15.))
            .pb(px(32.))
            .gap(px(4.))
            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            .on_key_down(move |key: &KeyDownEvent, w, cx| {
                let m = key.keystroke.modifiers;
                if m.platform || m.control {
                    match key.keystroke.key.as_str() {
                        "z" if !m.shift => handle.dispatch_action(&Undo, w, cx),
                        "y" | "z" => handle.dispatch_action(&Redo, w, cx),
                        _ => return,
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                }
            });
        for i in 0..self.blocks.len() {
            body = body.child(self.block(i, source, p, cx));
        }
        if self.blocks.is_empty() {
            let empty = Span {
                range: 0..0,
                text: String::new(),
                style: Style::Plain,
            };
            body =
                body.child(button("start-prose").child("Write a paragraph").on_click(
                    cx.listener(move |s, _, w, cx| s.activate_span(empty.clone(), w, cx)),
                ));
        }
        col()
            .absolute()
            .inset_0()
            .bottom(dock)
            .occlude()
            .bg(p.code)
            .child(body)
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_visual(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let original = d.read(|s, _| s.active_tab().unwrap().syntax.text.clone())?;
        let fixture = "% untouched\n\\section{Methods}\nA paragraph with \\emph{emphasis} and $x$.\n\n\\begin{itemize}\n\\item First\n\\item Second\n\\end{itemize}\n\\begin{tabular}{lr}Value & 60\\% \\\\ R\\&D & 2\\\\\\end{tabular}\n\\custom{keep}\n";
        let pos = fixture.find("paragraph").unwrap();
        d.change(|s, w, cx| {
            s.replace(0..original.len(), fixture.to_owned(), Some(pos..pos), w, cx);
            s.toggle_visual(w, cx);
        })?;
        d.frame().await?;
        d.shot("visual-editor")?;
        d.change(|s, w, cx| s.toggle_visual(w, cx))?;
        d.frame().await?;
        ensure!(
            d.read(|s, cx| s.active_tab().unwrap().syntax.text == fixture
                && s.active_editor().unwrap().read(cx).cursor() == pos)?,
            "Visual round trip"
        );
        d.change(|s, w, cx| s.toggle_visual(w, cx))?;
        d.frame().await?;
        d.click(349., 202.).await?;
        ensure!(
            d.read(|s, _| s.dialog == Some(Dialog::Insert))?,
            "Click visual paragraph"
        );
        d.key("cmd-a").await?;
        d.type_text("R&D with ").await?;
        d.change(|s, w, cx| -> Result<()> {
            let Some(Draft::Prose(prose)) = s.insert.as_ref().map(|v| &v.draft) else {
                anyhow::bail!("No prose editor")
            };
            s.apply_insert(prose.source(cx), w, cx);
            Ok(())
        })??;
        d.frame().await?;
        let expected = fixture.replace("A paragraph with ", r"R\&D with ");
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == expected && s.visual.is_some())?,
            "Visual edit isolated"
        );
        d.key("cmd-z").await?;
        ensure!(
            d.read(|s, cx| s.active_tab().unwrap().syntax.text == fixture
                && s.visual.is_some()
                && s.active_editor().unwrap().read(cx).cursor() == pos)?,
            "Visual undo"
        );
        d.change(|s, w, cx| s.toggle_visual(w, cx))?;
        d.frame().await?;
        d.key("cmd-z").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == original)?,
            "Restore visual fixture"
        );
        Ok(())
    }
}
