//! Choose a built-in workflow without sending or replacing the current draft.
use super::*;
use crate::conversation::research::{ACTIONS, Builtin};

impl Chat {
    pub(in crate::workspace) fn builtin(&self) -> Option<Builtin> {
        self.pins.iter().find_map(|pin| pin.builtin)
    }
}

impl Workspace {
    pub(super) fn research_menu(
        &self,
        mut menu: Div,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> (Div, usize, f32) {
        for (i, &task) in ACTIONS.iter().enumerate() {
            menu = menu.child(
                menu_item(("research-action", i), "sparkles", task.title(), p)
                    .on_click(cx.listener(move |s, _, w, cx| s.prepare_research(task, w, cx))),
            );
        }
        #[cfg(feature = "visual-tests")]
        let menu = menu.on_children_prepainted({
            let layout = self.chat.layout.clone();
            move |bounds, _, _| {
                *layout.research_items.borrow_mut() = bounds.iter().map(|b| b.center()).collect()
            }
        });
        (menu, ACTIONS.len(), 220.)
    }

    pub(in crate::workspace) fn prepare_research(
        &mut self,
        task: Builtin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let prompt = if self.chat.draft(cx).trim().is_empty() {
            task.prompt()
        } else {
            "Synthesize the selected studies around my research question."
        };
        self.prepare_chat(task.pin(), prompt, w, cx);
    }

    pub(super) fn sources_bar(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let task = self.chat.builtin()?;
        let n = self.chat.pins.iter().filter(|pin| pin.source()).count();
        let count = if n == 1 {
            "1 source".into()
        } else {
            format!("{n} sources")
        };
        let invalid = self.chat.pins.iter().filter(|p| p.unavailable).count();
        let mut status = format!("{} · {count}", task.title());
        if invalid > 0 {
            status.push_str(&format!(" · {invalid} unreadable"));
        }

        Some(
            row()
                .w_full()
                .gap(px(6.))
                .px(px(12.))
                .pt(px(6.))
                .flex_shrink_0()
                .child(
                    label(status, 12., 16.)
                        .truncate()
                        .flex_1()
                        .text_color(p.secondary),
                )
                .child(
                    button("add-sources")
                        .px(px(8.))
                        .h(px(26.))
                        .bg(p.hover)
                        .child(icon("paperclip", 13.))
                        .child(label("Add sources", 12., 16.))
                        .tooltip("Choose papers or use @ for project files")
                        .on_click(cx.listener(|_, _, w, cx| {
                            paths(false, true, w, cx, |s, files, w, cx| {
                                s.attach_chat(files, w, cx)
                            })
                        })),
                ),
        )
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    async fn choose_research(
        d: &mut crate::exercise::Driver<'_, Self>,
        task: Builtin,
    ) -> Result<()> {
        let at = d.read(|s, _| s.chat.layout.research.get())?;
        d.click(at.x.into(), at.y.into()).await?;
        d.until("Open research actions", |s, _| {
            matches!(s.menu, Some((Popup::Research, _)))
        })
        .await?;
        d.shot("research-menu")?;
        let i = ACTIONS.iter().position(|t| *t == task).unwrap();
        let at = d.read(|s, _| s.chat.layout.research_items.borrow()[i])?;
        d.click(at.x.into(), at.y.into()).await?;
        d.until("Inspectable research draft", |s, _| {
            s.chat.builtin() == Some(task) && !s.chat.animating()
        })
        .await
    }

    pub(in crate::workspace) async fn exercise_literature(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let folder = root.clone();
        d.cx.background_spawn(async move { conversation::research::fixtures::papers(&folder) })
            .await?;
        let old = fs::read(root.join("main.tex"))?;
        d.change(|s, w, cx| {
            s.settings.model = "literature".into();
            s.settings.use_responses = true;
            s.refresh_project(w, cx);
            s.new_chat(w, cx);
            s.chat.set("Does feedback improve recall?".into(), w, cx);
        })?;
        d.until("New chat", |s, _| !s.chat.animating()).await?;
        Self::choose_research(d, Builtin::Literature).await?;
        d.change(|s, w, cx| {
            s.submit_chat(w, cx);
        })?;
        ensure!(
            d.read(|s, _| s.chat.error.contains("Select papers") && !s.chat.busy())?,
            "Require source selection"
        );
        d.change(|s, w, cx| {
            s.attach_chat(
                ["alfa.pdf", "beta.pdf", "damaged.pdf"]
                    .map(|file| root.join(file))
                    .to_vec(),
                w,
                cx,
            );
        })?;
        d.until("Read two papers and identify the third", |s, _| {
            s.chat.pending_pins == 0
        })
        .await?;
        ensure!(
            d.read(|s, cx| !s.chat.busy()
                && s.chat.pins.len() == 4
                && s.chat.pins.iter().any(|p| p.unavailable)
                && s.chat.draft(cx).contains("Does feedback improve recall?"))?,
            "Chosen papers and question should be visible"
        );
        d.change(|s, w, cx| {
            let i = s
                .chat
                .pins
                .iter()
                .position(|p| p.label == "beta.pdf")
                .unwrap();
            s.remove_pin(i, w, cx);
            s.queue_attachment(
                "$beta.pdf".into(),
                root.join("beta.pdf"),
                Some("beta.pdf".into()),
                cx,
            );
            s.focus_chat(w, cx);
        })?;
        d.until("Reattach project source", |s, _| s.chat.pending_pins == 0)
            .await?;
        d.type_text(" compare").await?;
        d.shot("literature-draft")?;
        d.key("enter").await?;
        d.until("Source-grounded synthesis", |s, _| !s.chat.busy())
            .await?;
        ensure!(
            d.read(|s, _| s.chat.error.is_empty()
                && s.chat
                    .current
                    .messages
                    .last()
                    .is_some_and(|m| m.text.contains("trial, p. 1")
                        && m.text.contains("beta, p. 2")
                        && m.text.contains("damaged.pdf")))?
                && fs::read(root.join("main.tex"))? == old,
            "Missing traceable synthesis or unexpected edit"
        );
        d.shot("literature-result")?;
        eprintln!(
            "✓ Two selected studies, independent bibliography keys, PDF page labels and unreadable source"
        );
        Ok(())
    }
}
