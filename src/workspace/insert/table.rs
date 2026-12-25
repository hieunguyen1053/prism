use super::*;
use crate::table::{Existing, Table, tabular_at};

// Only instantiate input views for the current page, including when importing a large range.
const PAGE: [usize; 2] = [5, 4];

pub(super) struct Grid {
    original: Option<Existing>,
    model: Table,
    offset: [usize; 2],
    fields: Vec<Vec<Entity<TextareaState>>>,
    notice: Option<String>,
    caption: Entity<InputState>,
    label: Entity<InputState>,
}

impl Grid {
    fn new(model: Table, w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let mut grid = Self {
            caption: edit_field("Caption", &model.caption, w, cx),
            label: edit_field("Label (optional)", &model.label, w, cx),
            original: None,
            model,
            offset: [0, 0],
            fields: Vec::new(),
            notice: None,
        };
        grid.load(w, cx);
        grid
    }

    fn load(&mut self, w: &mut Window, cx: &mut Context<Workspace>) {
        let [r, c] = self.offset;
        self.fields = self
            .model
            .cells
            .iter()
            .skip(r)
            .take(PAGE[0])
            .map(|row| {
                row.iter()
                    .skip(c)
                    .take(PAGE[1])
                    .map(|v| {
                        let field =
                            cx.new(|cx| TextareaState::new(w, cx).soft_wrap(true).auto_grow(1, 3));
                        field.update(cx, |s, cx| s.set_value(v.clone(), w, cx));
                        cx.subscribe(&field, |_, _, _: &InputEvent, cx| cx.notify())
                            .detach();
                        field
                    })
                    .collect()
            })
            .collect();
        self.fields[0][0].update(cx, |s, cx| s.focus(w, cx));
    }

    fn snapshot(&self, cx: &App) -> Table {
        let mut model = self.model.clone();
        model.caption = value(&self.caption, cx);
        model.label = value(&self.label, cx);
        for (row, fields) in self.fields.iter().enumerate() {
            for (col, field) in fields.iter().enumerate() {
                model.cells[row + self.offset[0]][col + self.offset[1]] =
                    field.read(cx).value().to_string();
            }
        }
        model
    }

    pub(super) fn source(&self, cx: &App) -> Result<String> {
        let model = self.snapshot(cx);
        match &self.original {
            Some(source) => source.update(&model),
            None => model.latex(),
        }
    }

    pub(super) fn editing(&self) -> bool {
        self.original.is_some()
    }

    fn step(
        &mut self,
        axis: usize,
        delta: isize,
        resize: bool,
        w: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.model = self.snapshot(cx);
        let mut size = [self.model.cells.len(), self.model.align.len()];
        let page = PAGE[axis];
        if resize {
            size[axis] = size[axis].saturating_add_signed(delta).max(1);
            self.model.resize(size[0], size[1]);
            self.offset[axis] = (size[axis] - 1) / page * page;
        } else {
            self.offset[axis] = self.offset[axis]
                .saturating_add_signed(delta * page as isize)
                .min((size[axis] - 1) / page * page);
        }
        self.load(w, cx);
        cx.notify();
    }

    fn controls(&self, axis: usize, p: Palette, cx: &mut Context<Workspace>) -> Div {
        let size = [self.model.cells.len(), self.model.align.len()][axis];
        let name = ["Rows", "Columns"][axis];
        let first = self.offset[axis];
        let last = (first + PAGE[axis]).min(size);
        let mut controls = row().child(label(format!("{name}  {size}"), 13., 18.).mr(px(4.)));
        for (i, (symbol, delta, resize, disabled, tip)) in [
            ("minus", -1, true, size == 1, "Remove last"),
            ("plus", 1, true, false, "Add"),
            ("chevron-left", -1, false, first == 0, "Previous"),
            ("chevron-right", 1, false, last == size, "Next"),
        ]
        .into_iter()
        .enumerate()
        {
            if !resize && size <= PAGE[axis] {
                break;
            }
            if i == 2 {
                controls = controls.child(
                    label(format!("{}–{last}", first + 1), 12., 18.)
                        .ml(px(6.))
                        .text_color(p.muted),
                );
            }
            controls = controls.child(
                icon_btn(("table-dim", axis * 4 + i), symbol, p)
                    .tooltip(format!("{tip} {}", name.to_lowercase()))
                    .disabled(disabled)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some(Draft::Table(grid)) = s.insert.as_mut().map(|d| &mut d.draft) {
                            grid.step(axis, delta, resize, w, cx);
                        }
                    })),
            );
        }
        controls
    }

    pub(super) fn render(&self, p: Palette, cx: &mut Context<Workspace>) -> Div {
        let mut header = row().gap(px(6.)).child(div().w(px(24.)));
        for i in self.offset[1]..self.offset[1] + self.fields[0].len() {
            header = header.child(
                spacer().child(
                    button(("table-align", i))
                        .w_full()
                        .text_size(px(12.))
                        .child(format!("{} · {:?}", i + 1, self.model.align[i]))
                        .tooltip("Change column alignment")
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(Draft::Table(grid)) =
                                s.insert.as_mut().map(|d| &mut d.draft)
                            {
                                let a = &mut grid.model.align[i];
                                *a = a.next();
                                cx.notify();
                            }
                        })),
                ),
            );
        }
        let mut grid = col().flex_shrink_0().gap(px(5.)).child(header);
        for (i, fields) in self.fields.iter().enumerate() {
            let mut line = row().gap(px(6.)).child(
                label((i + self.offset[0] + 1).to_string(), 12., 18.)
                    .text_color(p.muted)
                    .w(px(24.)),
            );
            for cell in fields {
                line = line.child(
                    spacer()
                        .rounded(px(10.))
                        .bg(p.code)
                        .border_1()
                        .border_color(p.border)
                        .px(px(9.))
                        .py(px(7.))
                        .child(
                            Textarea::new(cell)
                                .w_full()
                                .p_0()
                                .appearance(false)
                                .bordered(false)
                                .text_size(px(14.))
                                .line_height(px(20.)),
                        ),
                );
            }
            grid = grid.child(line);
        }
        col()
            .flex_shrink_0()
            .gap(px(8.))
            .when_some(self.notice.clone(), |view, msg| {
                view.child(
                    label(msg, 13., 19.)
                        .text_color(p.text)
                        .bg(p.hover)
                        .rounded(px(8.))
                        .p(px(8.)),
                )
            })
            .child(
                row()
                    .justify_between()
                    .child(self.controls(0, p, cx))
                    .child(self.controls(1, p, cx)),
            )
            .child(grid)
            .when(!self.editing(), |view| {
                view.child(
                    row()
                        .gap(px(8.))
                        .mt(px(4.))
                        .child(spacer().child(field(&self.caption, p)))
                        .child(div().w(px(210.)).child(field(&self.label, p))),
                )
            })
    }
}

impl Workspace {
    pub(in crate::workspace) fn edit_table(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(editor) = self.active_editor() else {
            return;
        };
        let text = &self.active_tab().unwrap().syntax.text;
        let Some(range) = tabular_at(text, editor.read(cx).selected_range().start) else {
            self.msg("Place the cursor in a tabular environment.", false, cx);
            return;
        };
        match Existing::parse(&text[range.clone()]) {
            Ok(original) => {
                let mut grid = Grid::new(original.model.clone(), w, cx);
                grid.original = Some(original);
                grid.notice = Some(
                    "Only the tabular environment will change. Captions and labels stay in source."
                        .into(),
                );
                self.start_insert(Draft::Table(grid), cx);
                if let Some(insert) = &mut self.insert {
                    insert.range = range;
                }
            }
            Err(e) => {
                editor.update(cx, |ed, cx| ed.focus(w, cx));
                self.msg(format!("{e}. Edit this table in source."), false, cx);
            }
        }
    }

    pub(in crate::workspace) fn paste_spreadsheet(
        &mut self,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        match crate::table::spreadsheet(text) {
            Ok((model, notice)) => {
                let mut grid = Grid::new(model, w, cx);
                grid.notice = notice;
                self.start_insert(Draft::Table(grid), cx);
            }
            Err(e) => self.error(e, cx),
        }
    }

    pub(in crate::workspace) fn new_table(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut table = Table::default();
        table.resize(3, 3);
        let grid = Grid::new(table, w, cx);
        self.start_insert(Draft::Table(grid), cx);
    }

    #[cfg(feature = "visual-tests")]
    pub(in crate::workspace) async fn exercise_table(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let original = d.read(|s, _| s.active_tab().unwrap().syntax.text.clone())?;
        let table = r"\begin{table}\caption{Example}\label{t}\begin{tabular}{lr}R\&D & 10\% \\ End & 2\\\end{tabular}\end{table}";
        let at = table.find("R").unwrap();
        d.change(|s, w, cx| {
            s.replace(0..0, table.into(), Some(at..at), w, cx);
            s.edit_table(w, cx);
        })?;
        d.frame().await?;
        d.shot("table-edit")?;
        d.change(|s, w, cx| -> Result<()> {
            let Some(Draft::Table(grid)) = s.insert.as_ref().map(|i| &i.draft) else {
                anyhow::bail!("Edit grid unavailable")
            };
            ensure!(
                grid.editing() && grid.snapshot(cx).cells[0][0] == "R&D",
                "Decode escaped cells"
            );
            let unchanged = grid.source(cx)?;
            s.apply_insert(unchanged, w, cx);
            s.edit_table(w, cx);
            let Some(Draft::Table(grid)) = s.insert.as_ref().map(|i| &i.draft) else {
                anyhow::bail!("Reopen grid")
            };
            grid.fields[0][1].update(cx, |s, cx| s.set_value("25%", w, cx));
            s.apply_insert(grid.source(cx)?, w, cx);
            Ok(())
        })??;
        d.frame().await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text
                == format!("{}{original}", table.replace("10", "25")))?,
            "Table patch"
        );
        d.key("cmd-z").await?;
        d.key("cmd-z").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == original)?,
            "No-op table save left undo history intact"
        );
        let range = "Café\t\tR&D\t50%\r\n\"first\nsecond\"\t\"a\tb\"";
        d.change(|s, w, cx| s.paste_spreadsheet(range, w, cx))?;
        d.frame().await?;
        d.shot("spreadsheet-preview")?;
        d.change(|s, w, cx| -> Result<()> {
            let Some(Draft::Table(grid)) = s.insert.as_mut().map(|i| &mut i.draft) else {
                anyhow::bail!("Missing spreadsheet preview")
            };
            ensure!(
                grid.notice.is_some() && grid.snapshot(cx) == crate::table::spreadsheet(range)?.0,
                "Multiline clipboard preview"
            );
            grid.fields[0][1].update(cx, |s, cx| s.set_value("price", w, cx));
            ensure!(
                grid.source(cx)?.contains(r"Café & price & R\&D & 50\%"),
                "Edit pasted data"
            );
            Ok(())
        })??;
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| s.insert.is_none() && s.active_tab().unwrap().syntax.text == original)?,
            "Spreadsheet cancel"
        );
        let selection = 0..original.find('\n').context("First line in TeX fixture")?;
        let at = original.find("\n\n").context("Blank line in TeX fixture")? + 1;
        d.change(|s, _, cx| {
            s.notice = None;
            s.active_editor()
                .unwrap()
                .update(cx, |ed, cx| ed.set_selected_range(selection.clone(), cx));
        })?;
        d.frame().await?;
        // Right-click inside the selection, then on the first blank line outside it.
        for (x, y, target) in [(400., 85., selection), (600., 261., at..at)] {
            d.down(x, y, MouseButton::Right, 1).await?;
            d.up(x, y, MouseButton::Right, 1)?;
            d.frame().await?;
            ensure!(
                d.read(|s, _| matches!(s.menu, Some((Popup::Editor, _))))?,
                "Editor context menu"
            );
            if target.is_empty() {
                d.motion(x + 60., y + 220., None).await?;
                d.shot("editor-menu")?;
            }
            d.click(x + 60., y + 220.).await?;
            ensure!(
                d.read(|s, _| s.menu.is_none()
                    && s.dialog == Some(Dialog::Insert)
                    && s.insert.as_ref().is_some_and(|i| i.range == target))?,
                "Insert table at {target:?} from editor context menu"
            );
            d.type_text("R&D").await?;
            if !target.is_empty() {
                d.shot("table-grid")?;
                d.key("escape").await?;
                ensure!(
                    d.read(|s, _| s.insert.is_none()
                        && s.active_tab().unwrap().syntax.text == original)?,
                    "Table cancel"
                );
            }
        }
        d.change(|s, w, cx| {
            let Some(Draft::Table(grid)) = s.insert.as_mut().map(|d| &mut d.draft) else {
                return;
            };
            set_input(&grid.caption, "Results", w, cx);
            grid.step(0, 1, true, w, cx);
        })?;
        d.frame().await?;
        let source = d.read(|s, cx| -> Result<_> {
            let Some(Draft::Table(grid)) = s.insert.as_ref().map(|i| &i.draft) else {
                anyhow::bail!("No grid")
            };
            grid.source(cx)
        })??;
        ensure!(
            source.contains(r"R\&D")
                && source.contains(r"\caption{Results}")
                && source.matches(r"\\").count() == 4,
            "Table source"
        );
        let submit = d.read(|s, _| s.insert.as_ref().unwrap().submit_at.get())?;
        d.click(submit.x.into(), submit.y.into()).await?;
        let mut expected = original.clone();
        expected.insert_str(at, &source);
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == expected)?,
            "Table inserted at the right-click position"
        );
        d.key("cmd-z").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == original)?,
            "Table undo"
        );
        eprintln!("✓ Insert table from editor context menu, cancel, insert at click and undo");
        Ok(())
    }
}
