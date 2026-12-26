mod definition;
use super::*;
use crate::references::lookup::{self, Target};
use gpui_component::input::InputHitArea;

pub(super) struct Peek {
    point: Point<Pixels>,
    offset: usize,
    key: Option<(String, Range<usize>)>,
    selection: Option<usize>,
    scroll: ScrollHandle,
    matches: Vec<Target>,
    error: Option<String>,
    math: Option<Arc<Image>>,
    _load: Task<()>,
}

impl Workspace {
    pub(in crate::workspace) fn close_reference(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(old) = self.find.peek.take() else {
            return false;
        };
        if let Some(img) = old.math {
            img.remove_asset(cx)
        }
        if old.key.is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }

    pub(in crate::workspace) fn reference_at(
        &mut self,
        event: &MouseMoveEvent,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .find
            .peek
            .as_ref()
            .is_some_and(|peek| peek.selection.is_some())
        {
            return;
        }
        let point = event.position;
        let hit = self
            .active_tab()
            .filter(|t| {
                t.kind == Kind::Tex
                    && !t.large
                    && self.dialog.is_none()
                    && self.menu.is_none()
                    && event.pressed_button.is_none()
                    && self.find.selection.is_none()
                    && self.chat.mode != ChatMode::Maximum
            })
            .and_then(|t| {
                let editor = t.editor.as_ref()?.read(cx);
                if !editor.input_bounds().contains(&point) || editor.completion_menu_state().open {
                    return None;
                }
                let InputHitArea::Text { offset, .. } = editor.hit_test(point)?.area else {
                    return None;
                };
                Some((offset, editor.text().clone()))
            });
        let Some((offset, text)) = hit else {
            self.close_reference(cx);
            return;
        };
        if let Some(old) = &self.find.peek
            && (old.offset == offset
                || old.key.as_ref().is_some_and(|k| {
                    k.1.contains(&offset)
                        || (f32::from(point.x - old.point.x).abs() < 22.
                            && f32::from(point.y - old.point.y).abs() < 16.)
                }))
        {
            return;
        }
        self.close_reference(cx);
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(290))
                .await;
            let check = text.clone();
            let Some(key) = cx
                .background_spawn(async move { lookup::at(&check.to_string(), offset) })
                .await
            else {
                return;
            };
            let Ok((project, bibs)) =
                this.read_with(cx, |s, _| (s.reference_project(), s.bib_buffers()))
            else {
                return;
            };
            let name = key.clone();
            let (targets, math) = cx
                .background_spawn(async move {
                    let targets = lookup::targets(&project, bibs, &name);
                    let math = targets
                        .as_ref()
                        .ok()
                        .filter(|ts| ts.len() == 1)
                        .and_then(|ts| ts[0].formula.as_deref())
                        .and_then(|source| pdf::formula(source).ok());
                    (targets, math)
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                if !s
                    .active_editor()
                    .is_some_and(|e| e.read(cx).text() == &text)
                {
                    return;
                }
                let Some(peek) = &mut s.find.peek else { return };
                if peek.offset != offset {
                    return;
                }
                peek.key = Some((key.name, key.range));
                match targets {
                    Ok(matches) => peek.matches = matches,
                    Err(e) => peek.error = Some(e.to_string()),
                }
                peek.math = math;
                s.find.hover_id += 1;
                if let Some((_, _, Some(img))) = s.find.hover.take() {
                    img.remove_asset(cx)
                }
                cx.notify();
            });
        });
        self.find.peek = Some(Peek {
            point,
            offset,
            selection: None,
            scroll: ScrollHandle::new(),
            key: None,
            matches: vec![],
            error: None,
            math: None,
            _load: task,
        });
    }

    pub(in crate::workspace) fn visit_target(
        &mut self,
        name: &str,
        target: &Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_reference(cx);
        let path = &target.path;
        let current = self
            .tabs
            .iter()
            .find(|t| &t.rel == path)
            .map(|t| t.syntax.text.clone())
            .or_else(|| {
                project::read(&self.root, path)
                    .ok()
                    .map(|s| s.replace("\r\n", "\n"))
            });
        if current.as_ref().and_then(|s| s.get(target.range.clone())) != Some(name) {
            self.msg(tr!("editor.target_changed"), true, cx);
            return;
        }
        self.jump(path, target.line, w, cx);
        if self.active_tab().is_some_and(|t| &t.rel == path)
            && let Some(e) = self.active_editor()
        {
            e.update(cx, |s, cx| s.set_selected_range(target.range.clone(), cx))
        }
    }

    pub(in crate::workspace) fn reference_card(
        &self,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let peek = self.find.peek.as_ref()?;
        let key = peek.key.as_ref()?;
        let bounds = w.viewport_size();
        let width = 392f32.min(f32::from(bounds.width) - 24.);
        let left = (f32::from(peek.point.x) - 32.)
            .clamp(8., (f32::from(bounds.width) - width - 8.).max(8.));
        let below = f32::from(peek.point.y) + 10.;
        let above = below + 265. > f32::from(bounds.height);
        let mut card = col()
            .absolute()
            .left(px(left))
            .w(px(width))
            .occlude()
            .when(!above, |s| s.top(px(below)))
            .when(above, |s| s.bottom(bounds.height - peek.point.y + px(10.)))
            .shadow_lg()
            .rounded(px(12.))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .p(px(10.))
            .gap(px(6.))
            .on_mouse_move(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                s.close_reference(cx);
            }))
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("book-open", 15.).text_color(p.muted))
                    .child(
                        label(key.0.clone(), 13., 19.)
                            .font_family(MONO)
                            .text_color(p.accent)
                            .truncate(),
                    )
                    .child(spacer())
                    .child(icon_btn("close-reference", "x", p).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.close_reference(cx);
                        },
                    ))),
            );
        if let Some(e) = &peek.error {
            card = card.child(
                label(e.clone(), 13., 18.)
                    .text_color(p.secondary)
                    .truncate(),
            )
        } else if peek.matches.is_empty() {
            card = card.child(label(tr!("editor.no_match"), 13., 19.).text_color(p.secondary));
        } else {
            if peek.matches.len() > 1 {
                card = card.child(
                    label(
                        crate::i18n::count("noun.definitions", peek.matches.len()),
                        13.,
                        18.,
                    )
                    .text_color(p.secondary),
                );
            }
            let mut list = col()
                .id("reference-targets")
                .track_scroll(&peek.scroll)
                .max_h(px(156.))
                .overflow_y_scroll()
                .gap(px(3.));
            for (i, target) in peek.matches.iter().enumerate() {
                let target = target.clone();
                let name = key.0.clone();
                list = list.child(
                    col()
                        .when(peek.selection == Some(i), |s| s.bg(p.selected))
                        .id(("open-target", i))
                        .p(px(6.))
                        .gap(px(3.))
                        .rounded(px(7.))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .when(peek.selection != Some(i), |s| {
                            s.hover(move |s| s.bg(p.hover))
                        })
                        .child(title(target.title.clone()).truncate())
                        .when(!target.description.is_empty(), |s| {
                            s.child(
                                label(target.description.clone(), 13., 18.)
                                    .truncate()
                                    .text_color(p.secondary),
                            )
                        })
                        .child(
                            row()
                                .gap(px(6.))
                                .text_color(p.accent)
                                .child(icon("arrow-up-right", 14.))
                                .child(
                                    label(format!("{}:{}", target.path, target.line), 12., 17.)
                                        .truncate(),
                                ),
                        )
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.visit_target(&name, &target, w, cx)),
                        ),
                );
            }
            card = card.child(list);
            if let Some(image) = &peek.math {
                card = card.child(
                    img(image.clone())
                        .max_w(px(width - 26.))
                        .max_h(px(92.))
                        .object_fit(ObjectFit::Contain),
                )
            }
        }
        Some(card)
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_reference_card(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let path = root.join("peek.bib");
        let data =
            "@book{notes, title={The Analytical Engine}, author={Lovelace, Ada}, year={1843}}\n";
        fs::write(&path, data)?;
        let sample = "\\cite{notes} and \\ref{fig:test}\n\\begin{figure}\\caption{Engine schematic}\\label{fig:test}\\end{figure}";
        let (original, realtime) = d.change(|s, w, cx| {
            let original = s.active_tab().unwrap().syntax.text.clone();
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            s.load_files(cx);
            s.replace(0..original.len(), sample.into(), Some(0..0), w, cx);
            (original, realtime)
        })?;
        d.frame().await?;
        let position = |s: &Workspace, cx: &App| {
            let e = s.active_editor().unwrap();
            (e.read(cx).selected_range(), e.read(cx).scroll_offset())
        };
        let before = d.read(position)?;
        for (word, expected) in [
            ("fig:test", "Engine schematic"),
            ("notes", "Lovelace, Ada · 1843"),
        ] {
            let start = sample.find(word).unwrap();
            let pt = d
                .read(|s, cx| {
                    s.active_editor()
                        .unwrap()
                        .read(cx)
                        .range_to_bounds(&(start..start + word.len()))
                })?
                .context("Visible key")?
                .center();
            d.motion(pt.x.into(), pt.y.into(), None).await?;
            d.until("Hover reference", |s, _| {
                s.find
                    .peek
                    .as_ref()
                    .and_then(|v| v.matches.first())
                    .is_some_and(|t| t.description == expected)
            })
            .await?;
            if word == "fig:test" {
                d.key("escape").await?;
                ensure!(
                    d.read(position)? == before && d.read(|s, _| s.find.peek.is_none())?,
                    "Dismiss keeps selection and viewport"
                );
            } else {
                d.shot("reference-preview")?;
                d.click(f32::from(pt.x) + 35., f32::from(pt.y) + 68.)
                    .await?;
                ensure!(
                    d.read(|s, cx| s.active_tab().unwrap().rel == "peek.bib"
                        && s.active_editor().unwrap().read(cx).selected_range() == (6..11))?,
                    "Jump to BibTeX key"
                );
            }
        }
        d.change(|s, w, cx| s.close_tab(s.active.unwrap(), w, cx))?;
        fs::remove_file(&path)?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.replace(0..sample.len(), original, Some(0..0), w, cx);
            s.settings.realtime = realtime;
        })?;
        d.frame().await?;
        eprintln!("✓ hover, dismiss and jump to a reference");
        Ok(())
    }
}
