use super::*;
mod template;
use template::Template;

pub(super) struct Equation {
    pub editing: bool,
    template: Template,
    fields: Vec<Entity<TextareaState>>,
    revision: u64,
    rendered: Option<(String, Arc<Image>)>,
    diagnostic: Option<String>,
}

impl Equation {
    pub(super) fn release(&mut self, cx: &mut App) {
        if let Some((_, old)) = self.rendered.take() {
            old.remove_asset(cx);
        }
    }

    fn content(&self, cx: &App) -> (String, String) {
        let values = self
            .fields
            .iter()
            .map(|field| field.read(cx).value().to_string())
            .collect::<Vec<_>>();
        self.template.render(&values)
    }

    pub(super) fn source(&self, cx: &App) -> String {
        self.content(cx).0
    }

    pub(super) fn ready(&self, source: &str, cx: &App) -> bool {
        self.rendered
            .as_ref()
            .is_some_and(|(s, _)| s == source && self.source(cx) == source)
    }

    pub(super) fn render(&self, p: Palette) -> Div {
        let mut content = col().gap(px(8.)).flex_shrink_0().child(
            label(
                if self.template.display {
                    "Display math"
                } else {
                    "Inline math"
                },
                13.,
                18.,
            )
            .text_color(p.muted),
        );
        for (idx, field) in self.fields.iter().enumerate() {
            if idx > 0 {
                let between = &self.template.original
                    [self.template.fields[idx - 1].end..self.template.fields[idx].start];
                content = content.child(
                    label(between.trim().to_string(), 12., 18.)
                        .font_family(MONO)
                        .text_color(p.muted),
                );
            }
            content = content.child(
                div()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.code)
                    .px(px(12.))
                    .py(px(8.))
                    .font_family(MONO)
                    .child(
                        Textarea::new(field)
                            .w_full()
                            .p_0()
                            .appearance(false)
                            .bordered(false)
                            .text_size(px(15.))
                            .line_height(px(22.)),
                    ),
            );
        }
        let preview = center()
            .h(px(98.))
            .bg(p.hover)
            .rounded(px(10.))
            .p(px(14.))
            .border_1()
            .border_color(p.border);
        content.child(if let Some((_, image)) = &self.rendered {
            preview.bg(rgb(0xffffff)).child(
                img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
        } else if let Some(error) = &self.diagnostic {
            preview.child(label(error.clone(), 13., 19.).text_color(p.text))
        } else {
            preview.child(label("Rendering…", 13., 19.).text_color(p.muted))
        })
    }

    fn id(&self) -> (EntityId, u64) {
        (self.fields[0].entity_id(), self.revision)
    }
}

impl Workspace {
    pub(super) fn math_target(&self, cx: &App) -> Option<Range<usize>> {
        let tab = self.active_tab()?;
        let sel = tab.editor.as_ref()?.read(cx).selected_range();
        tab.syntax
            .math
            .iter()
            .filter(|r| r.contains(&sel.start) && sel.end <= r.end)
            .min_by_key(|r| r.len())
            .cloned()
    }

    pub(in crate::workspace) fn open_equation(
        &mut self,
        display: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let Some(tab) = self.active_tab() else {
            return;
        };
        let Some(editor) = &tab.editor else {
            return;
        };
        let target = self.math_target(cx);
        let editing = target.is_some();
        let range = target.unwrap_or_else(|| editor.read(cx).selected_range());
        let Some(text) = tab.syntax.text.get(range.clone()) else {
            return;
        };
        let template = if editing {
            match Template::parse(text) {
                Ok(t) => t,
                Err(e) => {
                    self.error(e, cx);
                    return;
                }
            }
        } else {
            Template::new(text, display)
        };
        let fields = template
            .fields
            .iter()
            .map(|r| {
                let field = cx.new(|cx| {
                    TextareaState::new(w, cx)
                        .soft_wrap(true)
                        .auto_grow(2, 6)
                        .placeholder("Type a LaTeX expression")
                });
                field.update(cx, |s, cx| {
                    s.set_value(template.original[r.clone()].to_string(), w, cx)
                });
                cx.subscribe(&field, |s, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        s.refresh_equation(cx);
                    }
                })
                .detach();
                field
            })
            .collect::<Vec<_>>();
        fields[0].update(cx, |s, cx| s.focus(w, cx));
        self.start_insert(
            Draft::Equation(Equation {
                editing,
                template,
                fields,
                revision: 0,
                rendered: None,
                diagnostic: None,
            }),
            cx,
        );
        if let Some(state) = &mut self.insert {
            state.range = range;
        }
        self.refresh_equation(cx);
    }

    fn equation_mut(&mut self) -> Option<&mut Equation> {
        if let Draft::Equation(eq) = &mut self.insert.as_mut()?.draft {
            Some(eq)
        } else {
            None
        }
    }

    fn refresh_equation(&mut self, cx: &mut Context<Self>) {
        let Some(eq) = self.equation_mut() else {
            return;
        };
        eq.release(cx);
        eq.revision += 1;
        let id = eq.id();
        let (source, preview) = eq.content(cx);
        eq.diagnostic = None;
        cx.notify();
        if latex::parse_math(&preview).is_none() {
            eq.diagnostic = Some("Enter an expression for a preview.".into());
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(230))
                .await;
            if !this
                .update(cx, |s, _| s.equation_mut().is_some_and(|eq| eq.id() == id))
                .unwrap_or(false)
            {
                return;
            }
            let image = cx
                .background_spawn(async move { pdf::formula(&preview) })
                .await;
            let _=this.update(cx,|s,cx|{
                if let Some(eq)=s.equation_mut() && eq.id()==id {
                    match image {
                        Ok(img)=>eq.rendered=Some((source,img)),
                        Err(e)=>eq.diagnostic=Some(format!(
                            "{e}. Check braces and commands. The preview uses amsmath and amssymb."
                        )),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_equation(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let original = d.read(|s, _| s.active_tab().unwrap().syntax.text.clone())?;
        let fixture = "α $x$ and \\begin{equation}\\label{energy}x+1\\end{equation}.\n";
        d.change(|s, w, cx| s.replace(0..0, fixture.into(), Some(0..0), w, cx))?;
        for needle in ["$x", "x+1"] {
            let start = fixture.find(needle).unwrap() + usize::from(needle == "$x");
            d.change(|s, w, cx| {
                s.active_editor()
                    .unwrap()
                    .update(cx, |ed, cx| ed.set_selected_range(start..start, cx));
                s.open_equation(false, w, cx);
            })?;
            d.frame().await?;
            d.key("cmd-a").await?;
            d.type_text("z+2").await?;
            d.until("equation preview", |s, _| {
                matches!(
                    s.insert.as_ref().map(|i|&i.draft),
                    Some(Draft::Equation(eq)) if eq.editing && eq.rendered.is_some()
                )
            })
            .await?;
            // Give GPUI an additional frame to decode the returned PNG.
            d.frame().await?;
            d.frame().await?;
            d.shot(if needle == "$x" {
                "equation-inline"
            } else {
                "equation-display"
            })?;
            d.change(|s, w, cx| {
                let src = s.equation_mut().unwrap().source(cx);
                s.apply_insert(src, w, cx);
            })?;
            let mut expected = fixture.to_string();
            expected.replace_range(start..start + if needle == "$x" { 1 } else { 3 }, "z+2");
            ensure!(
                d.read(
                    |s, _| s.active_tab().unwrap().syntax.text == format!("{expected}{original}")
                )?,
                "Edit intended formula only"
            );
            d.key("cmd-z").await?;
            ensure!(
                d.read(
                    |s, _| s.active_tab().unwrap().syntax.text == format!("{fixture}{original}")
                )?,
                "Undo equation"
            );
        }
        d.change(|s, w, cx| {
            s.active_editor()
                .unwrap()
                .update(cx, |ed, cx| ed.set_selected_range(0..0, cx));
            s.open_equation(true, w, cx);
        })?;
        d.frame().await?;
        d.type_text("x^{").await?;
        d.until("malformed equation diagnostic",|s,cx|matches!(s.insert.as_ref().map(|i|&i.draft),Some(Draft::Equation(eq)) if eq.diagnostic.is_some() && eq.source(cx).contains("x^{"))).await?;
        d.shot("equation-error")?;
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == format!("{fixture}{original}"))?,
            "Cancel equation"
        );
        d.key("cmd-z").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == original)?,
            "Restore equation test source"
        );
        Ok(())
    }
}
