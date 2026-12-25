use super::*;
use gpui_component::input::RopeExt;

pub(super) fn sync(syntax: &latex::Syntax, ed: &mut EditorState, cx: &mut Context<EditorState>) {
    let ranges = syntax.folds();
    if ed.fold_candidates() == ranges {
        return;
    }
    let stale = ed
        .display_map()
        .folded_ranges()
        .iter()
        .filter(|r| {
            ranges
                .binary_search_by_key(&r.start_line, |other| other.start_line)
                .is_ok_and(|i| ranges[i].end_line != r.end_line)
        })
        .map(|r| r.start_line)
        .collect::<Vec<_>>();
    for &row in &stale {
        ed.set_folded(row, false, cx);
    }
    ed.apply_highlighter_fold_candidates(ranges, cx);
    for row in stale {
        ed.set_folded(row, true, cx);
    }
}

pub(super) fn reveal(ed: &mut EditorState, range: Range<usize>, cx: &mut Context<EditorState>) {
    for at in [range.start, range.end] {
        ed.unfold_at(ed.text().offset_to_position(at), cx);
    }
    ed.set_selected_range(range, cx);
}

impl Workspace {
    pub(super) fn fold_here(&mut self, fold: bool, cx: &mut Context<Self>) {
        if let Some(editor) = self.active_editor() {
            editor.update(cx, |ed, cx| {
                let row = ed.cursor_position().line as usize;
                let candidate = ed
                    .fold_candidates()
                    .iter()
                    .rev()
                    .find(|r| {
                        r.start_line <= row
                            && row < r.end_line
                            && ed.display_map().is_folded_at(r.start_line) != fold
                    })
                    .copied();
                if let Some(range) = candidate {
                    if fold && row > range.start_line {
                        let pos = ed.text().line_end_offset(range.start_line);
                        ed.set_selected_range(pos..pos, cx);
                    }
                    ed.set_folded(range.start_line, fold, cx);
                }
            })
        }
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(super) async fn exercise_folding(d: &mut crate::exercise::Driver<'_, Self>) -> Result<()> {
        let original = d.read(|s, _| s.active_tab().unwrap().syntax.text.clone())?;
        let sample = "\\begin{itemize}\n\\item A\n\\begin{enumerate}\n\\item needle\n\\end{enumerate}\n\\end{itemize}\n";
        d.change(|s, w, cx| s.replace(0..original.len(), sample.into(), Some(0..0), w, cx))?;
        let folded = |s: &Workspace, cx: &App| {
            s.active_editor()
                .unwrap()
                .read(cx)
                .display_map()
                .folded_ranges()
                .len()
        };
        d.change(|s, _, cx| {
            s.active_editor()
                .unwrap()
                .update(cx, |ed, cx| ed.set_folded(2, true, cx))
        })?;
        d.key("cmd-alt-[").await?;
        ensure!(d.read(folded)? == 2, "Nested folds");
        d.shot("folded-source")?;
        d.key("cmd-alt-]").await?;
        ensure!(d.read(folded)? == 1, "Keep child folded");
        d.key("cmd-alt-[").await?;
        d.key("cmd-f").await?;
        d.type_text("needle").await?;
        ensure!(d.read(folded)? == 0, "Find opens both folds");
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == sample)?,
            "Folds preserve source"
        );
        d.change(|s, w, cx| {
            s.active_editor()
                .unwrap()
                .update(cx, |ed, cx| ed.set_folded(2, true, cx));
            s.replace(0..0, "% new\n".into(), Some(0..0), w, cx);
        })?;
        d.key("cmd-z").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == sample)?,
            "Undo near fold"
        );
        d.change(|s, w, cx| {
            s.active_editor()
                .unwrap()
                .update(cx, |ed, cx| ed.unfold_all(cx));
            s.replace(0..sample.len(), original, Some(0..0), w, cx);
        })?;
        Ok(())
    }
}
