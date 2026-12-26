use super::*;
use crate::menus::Command;

fn group(name: &'static str) -> Stateful<Div> {
    col()
        .id(name)
        .role(Role::Group)
        .aria_label(name)
        .flex_shrink_0()
}

fn item(id: impl Into<ElementId>, icon: &str, name: &'static str, p: Palette) -> Button {
    menu_item(id, icon, name, p)
        .h(px(30.))
        .accessibility_label(name)
}

impl Workspace {
    pub(super) fn editor_menu(
        &self,
        menu: Div,
        at: Point<Pixels>,
        p: Palette,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let tab = self.active_tab().filter(|t| t.editor.is_some());
        let kind = tab.map(|t| t.kind);
        let tex = kind == Some(Kind::Tex);
        let latex = matches!(kind, Some(Kind::Tex | Kind::Style));
        let has_selection = tab
            .and_then(|t| t.editor.as_ref())
            .is_some_and(|e| !e.read(cx).selected_range().is_empty());
        let wrap = |i: usize| {
            let (name, icon, _, _) = editor::WRAPS[i];
            item(("wrap", i), icon, tr!(name), p).on_click(cx.listener(move |s, _, w, cx| {
                s.menu = None;
                s.wrap(i, w, cx)
            }))
        };
        let shortcut = |cmd: Command| {
            label(cmd.shortcut_label(cx), 12., 18.)
                .text_color(p.muted)
                .flex_shrink_0()
        };

        let formatting = group(tr!("editor.formatting"))
            .child(wrap(0).when(latex, |b| b.child(shortcut(Command::Bold))))
            .child(wrap(1).when(latex, |b| b.child(shortcut(Command::Italic))))
            .child(wrap(2));
        let structure = group(tr!("editor.structure"))
            .children((3..6).map(wrap))
            .when(tex, |g| {
                g.child(
                    item("new-table", "grid-2x2", tr!("editor.table"), p)
                        .on_click(cx.listener(|s, _, w, cx| s.new_table(w, cx))),
                )
            });
        let math = group(tr!("editor.math"))
            .children((6..8).map(wrap))
            .when(latex, |g| {
                g.child(
                    item("symbol-palette", "sigma", tr!("editor.symbols"), p)
                        .child(shortcut(Command::Symbols))
                        .on_click(cx.listener(|s, _, w, cx| s.modal(Dialog::Symbols, w, cx))),
                )
            });
        let references = group(tr!("editor.citations"))
            .child(wrap(8))
            .when(tex, |g| {
                g.child(
                    item("citation", "search", tr!("editor.reference"), p)
                        .child(shortcut(Command::Citation))
                        .on_click(cx.listener(|s, _, w, cx| s.open_citations(w, cx))),
                )
            })
            .when(matches!(kind, Some(Kind::Tex | Kind::Bib)), |g| {
                g.child(
                    item("doi", "book-open", tr!("command.doi"), p)
                        .on_click(cx.listener(|s, _, w, cx| s.open_doi(w, cx))),
                )
            });
        let review = group(tr!("editor.review"))
            .when(has_selection, |g| {
                g.child(
                    item("discussion", "message-square", tr!("comments.new"), p)
                        .on_click(cx.listener(|s, _, w, cx| s.open_collaboration(true, w, cx))),
                )
            })
            .child(
                item("proof", "spell-check", tr!("editor.proofread"), p).on_click(cx.listener(
                    |s, _, w, cx| {
                        s.menu = None;
                        s.selection_prompt("Proofread and fix any errors in this text", w, cx)
                    },
                )),
            );
        let mut source = group(tr!("editor.source")).child(
            item("forward", "locate-fixed", tr!("command.show_in_pdf"), p)
                .on_click(cx.listener(|s, _, _, cx| s.show_in_pdf(cx))),
        );
        if matches!(kind, Some(Kind::Tex | Kind::Bib | Kind::Style)) {
            source = source.child(
                item("rename-symbol", "pencil", tr!("editor.rename"), p)
                    .child(shortcut(Command::Rename))
                    .on_click(cx.listener(|s, _, w, cx| s.open_rename(false, w, cx))),
            );
            if self.rename.can_undo() {
                source = source.child(
                    item("undo-rename", "undo-2", tr!("editor.revert"), p)
                        .on_click(cx.listener(|s, _, w, cx| s.open_rename(true, w, cx))),
                );
            }
        }

        let mut list = col()
            .id("editor-menu")
            .role(Role::Menu)
            .aria_label(tr!("editor.actions"))
            .max_h(w.viewport_size().height - px(24.))
            .overflow_y_scroll();
        for (i, section) in [formatting, structure, math, references, review, source]
            .into_iter()
            .enumerate()
        {
            if i != 0 {
                list = list.child(div().flex_shrink_0().my(px(4.)).h(px(1.)).bg(p.border));
            }
            list = list.child(section);
        }
        div().absolute().inset_0().child(
            anchored()
                .attach(Bounds::new(at, Size::default()), Anchor::BottomLeft)
                .offset(point(px(-15.), px(10.)))
                .snap_to_window_with_margin(px(6.))
                .child(menu.w(px(256.)).child(list)),
        )
    }

    #[cfg(feature = "visual-tests")]
    pub(in crate::workspace) async fn exercise_editor_menu(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        // Open near the bottom without a selection. The groups must fit above the click.
        d.click(600., 730.).await?;
        for (y, dialog) in [(492., Dialog::Symbols), (561., Dialog::Citations)] {
            d.down(600., 730., MouseButton::Right, 1).await?;
            d.up(600., 730., MouseButton::Right, 1)?;
            d.frame().await?;
            if dialog == Dialog::Symbols {
                d.shot("editor-menu-bottom")?;
            }
            d.click(660., y).await?;
            ensure!(
                d.read(|s, _| s.menu.is_none() && s.dialog.as_ref() == Some(&dialog))?,
                "Open {dialog:?} from the editor menu above the click"
            );
            d.key("escape").await?;
        }
        Ok(())
    }
}
