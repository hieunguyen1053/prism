use super::*;
use crate::references::definition::{self, Definition};

impl Workspace {
    pub(in crate::workspace) fn definition_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self
            .active_editor()
            .is_some_and(|e| e.focus_handle(cx).is_focused(w))
        {
            return false;
        }
        if !self
            .active_tab()
            .is_some_and(|t| matches!(t.kind, Kind::Tex | Kind::Style))
        {
            return false;
        }
        let Some(peek) = &mut self.find.peek else {
            return false;
        };
        let Some(i) = peek.selection else {
            return false;
        };
        let Some((name, _)) = &peek.key else {
            return false;
        };
        match key {
            "up" | "down" => {
                let len = peek.matches.len();
                let next = if key == "up" {
                    (i + len - 1) % len
                } else {
                    (i + 1) % len
                };
                peek.selection = Some(next);
                peek.scroll.scroll_to_item(next);
                cx.notify()
            }
            "enter" => {
                let name = name.clone();
                let target = peek.matches[i].clone();
                self.visit_target(&name, &target, w, cx)
            }
            _ => {
                self.close_reference(cx);
                return false;
            }
        }
        true
    }

    pub(in crate::workspace) fn go_to_definition(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = self.active_editor() {
            let e = editor.read(cx);
            self.definition_at(
                e.cursor(),
                e.range_to_bounds(&(e.cursor()..e.cursor()))
                    .unwrap_or_else(|| e.input_bounds())
                    .center(),
                w,
                cx,
            );
        }
    }

    pub(in crate::workspace) fn definition_click(
        &mut self,
        point: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self
            .active_tab()
            .is_some_and(|t| matches!(t.kind, Kind::Tex | Kind::Style))
        {
            return false;
        }
        let Some(InputHitArea::Text { offset, .. }) = self
            .active_editor()
            .and_then(|e| e.read(cx).hit_test(point))
            .map(|h| h.area)
        else {
            return false;
        };
        self.definition_at(offset, point, w, cx);
        true
    }

    fn definition_at(
        &mut self,
        offset: usize,
        point: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_reference(cx);
        self.find.selection = None;
        let Some(editor) = self.active_editor() else {
            return;
        };
        let text = editor.read(cx).text().clone();
        editor.update(cx, |s, cx| s.focus(w, cx));
        let p = self.reference_project();
        let bibs = self.bib_buffers();
        let load = cx.spawn_in(w, async move |view, cx| {
            let result = cx
                .background_spawn(async move { definition::resolve(&p, bibs, offset) })
                .await;
            let _ = view.update_in(cx, |s, w, cx| {
                if s.active_editor().as_ref() != Some(&editor) || editor.read(cx).text() != &text {
                    return;
                }
                match result {
                    Ok(Definition::File(path)) => {
                        s.close_reference(cx);
                        s.open_tab(path, w, cx)
                    }
                    Ok(Definition::Matches(name, items)) if items.len() == 1 => {
                        s.visit_target(&name, &items[0], w, cx)
                    }
                    Ok(Definition::Matches(name, items)) if items.len() > 1 => {
                        if let Some(peek) = &mut s.find.peek {
                            peek.key = Some((name, offset..offset));
                            peek.matches = items;
                            cx.notify();
                        }
                    }
                    other => {
                        s.close_reference(cx);
                        let message = match other {
                            Err(e) => e.to_string(),
                            Ok(Definition::Matches(name, _)) => {
                                format!("No project definition found for {name}.")
                            }
                            _ => unreachable!(),
                        };
                        s.msg(message, true, cx)
                    }
                }
            });
        });
        self.find.peek = Some(Peek {
            point,
            offset,
            key: None,
            matches: vec![],
            selection: Some(0),
            scroll: ScrollHandle::new(),
            math: None,
            error: None,
            _load: load,
        });
        cx.notify()
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_definition(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let path = root.join("defs.tex");
        fs::write(&path, r"\newcommand{\term}{T} \label{repeat}")?;
        let sample =
            "\\documentclass{article}\n\\input{defs}\n\\term \\ref{repeat}\n\\label{repeat}";
        let offset = sample.find("term").unwrap();
        let (original, realtime) = d.change(|s, w, cx| {
            let original = s.active_tab().unwrap().syntax.text.clone();
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            s.load_files(cx);
            s.replace(
                0..original.len(),
                sample.into(),
                Some(offset..offset),
                w,
                cx,
            );
            (original, realtime)
        })?;
        d.key("f12").await?;
        d.until("F12 macro", |s, cx| {
            s.active_tab().unwrap().rel == "defs.tex"
                && s.active_editor().unwrap().read(cx).selected_range() == (12..17)
        })
        .await?;
        d.change(|s, w, cx| s.close_tab(s.active.unwrap(), w, cx))?;
        d.frame().await?;
        let start = sample.find("repeat").unwrap();
        let pt = d
            .read(|s, cx| {
                s.active_editor()
                    .unwrap()
                    .read(cx)
                    .range_to_bounds(&(start..start + 6))
            })?
            .context("Visible reference")?
            .center();
        d.cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    click_count: 1,
                    first_mouse: false,
                    position: pt,
                    modifiers: Modifiers {
                        platform: true,
                        ..Default::default()
                    },
                }),
                cx,
            );
        })?;
        d.up(pt.x.into(), pt.y.into(), MouseButton::Left, 1)?;
        d.until("Duplicate label choice", |s, _| {
            s.find.peek.as_ref().is_some_and(|p| p.matches.len() == 2)
        })
        .await?;
        d.key("down").await?;
        d.shot("definition-chooser")?;
        d.key("enter").await?;
        ensure!(d.read(|s, cx| s.active_tab().unwrap().rel == "main.tex"
            && s.active_editor().unwrap().read(cx).selected_range().start
                == sample.rfind("repeat").unwrap())?);
        fs::remove_file(path)?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.replace(0..sample.len(), original, Some(0..0), w, cx);
            s.settings.realtime = realtime;
        })?;
        d.frame().await?;
        eprintln!("✓ F12 project macro and Cmd+Click on duplicate references");
        Ok(())
    }
}
