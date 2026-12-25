//! Snippets keep ordinary editable LaTeX in the buffer. Only the active
//! editor has a short-lived list of tab stops, expressed as UTF-8 byte ranges.
use super::*;

const FIGURE: &str = r"\begin{figure}[htbp]
  \centering
  \includegraphics[width=\linewidth]{«image.pdf»}
  \caption{«Caption»}
  \label{fig:«name»}
\end{figure}";
const EQUATION: &str = r"\begin{equation}
  «a = b»
  \label{eq:«name»}
\end{equation}";
const ALIGN: &str = r"\begin{align}
  «a» &= «b» \\
  «c» &= «d»
\end{align}";

#[derive(Debug)]
pub(super) struct Stops {
    fields: Vec<Range<usize>>,
    current: usize,
    end: usize,
}

impl Stops {
    fn expand(text: &str, at: usize) -> Option<(Range<usize>, String, Self)> {
        let before = text.get(..at)?;
        let line = before.rsplit('\n').next()?;
        let trigger = line.trim_start_matches([' ', '\t']);
        let template = match trigger {
            "fig" => FIGURE,
            "eq" => EQUATION,
            "align" => ALIGN,
            _ => return None,
        };
        if !text[at..].split('\n').next()?.trim().is_empty()
            || !latex::code_only(before).ends_with(trigger)
        {
            return None;
        }
        let indent = &line[..line.len() - trigger.len()];
        let from = at - trigger.len();
        let mut body = String::new();
        let mut fields = Vec::new();
        let mut start = 0;
        for ch in template.chars() {
            match ch {
                '«' => start = from + body.len(),
                '»' => fields.push(start..from + body.len()),
                '\n' => {
                    body.push(ch);
                    body.push_str(indent);
                }
                _ => body.push(ch),
            }
        }
        let end = from + body.len();
        Some((
            from..at,
            body,
            Self {
                fields,
                current: 0,
                end,
            },
        ))
    }

    // Editing outside the selected placeholder (including undoing an
    // expansion or replacing the file) ends navigation instead of guessing.
    pub(super) fn track(&mut self, old: &str, new: &str) -> bool {
        let field = &self.fields[self.current];
        let delta = new.len() as isize - old.len() as isize;
        let Some(end) = field.end.checked_add_signed(delta) else {
            return false;
        };
        if end < field.start
            || self.end > old.len()
            || !new.starts_with(&old[..field.start])
            || !new.ends_with(&old[field.end..])
        {
            return false;
        }
        self.fields[self.current].end = end;
        for f in self.fields.iter_mut().skip(self.current + 1) {
            f.start = f.start.saturating_add_signed(delta);
            f.end = f.end.saturating_add_signed(delta);
        }
        self.end = self.end.saturating_add_signed(delta);
        true
    }

    fn next(&mut self, selection: Range<usize>, back: bool) -> Option<Range<usize>> {
        let field = &self.fields[self.current];
        if selection.start < field.start || selection.end > field.end {
            return None;
        }
        self.current = if back {
            self.current.saturating_sub(1)
        } else {
            self.current + 1
        };
        Some(
            self.fields
                .get(self.current)
                .cloned()
                .unwrap_or(self.end..self.end),
        )
    }
}

impl Workspace {
    pub(super) fn snippet_key(
        &mut self,
        e: &KeystrokeEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        if !matches!(key, "tab" | "escape")
            || m.platform
            || m.control
            || m.alt
            || self.dialog.is_some()
            || self.menu.is_some()
        {
            return false;
        }
        let Some(t) = self
            .active_tab()
            .filter(|t| t.kind == Kind::Tex && t.merge.is_none())
        else {
            return false;
        };
        let Some(editor) = t
            .editor
            .clone()
            .filter(|ed| ed.focus_handle(cx).is_focused(w))
        else {
            return false;
        };
        let state = editor.read(cx);
        if state.is_composing()
            || state.completion_menu_state().open
            || state.selections().len() != 1
        {
            return false;
        }
        if key == "escape" {
            return self.stops.take().is_some();
        }
        let selection = state.selected_range();
        if let Some(mut stops) = self.stops.take() {
            let Some(next) = stops.next(selection, m.shift) else {
                return false;
            };
            editor.update(cx, |ed, cx| ed.set_selected_range(next, cx));
            if stops.current < stops.fields.len() {
                self.stops = Some(stops);
            }
            return true;
        }
        if m.shift || !selection.is_empty() {
            return false;
        }
        let Some((range, body, stops)) =
            Stops::expand(&self.active_tab().unwrap().syntax.text, selection.start)
        else {
            return false;
        };
        editor.update(cx, |ed, _| ed.begin_undo_group());
        self.replace(range, body, Some(stops.fields[0].clone()), w, cx);
        editor.update(cx, |ed, _| ed.end_undo_group());
        self.stops = Some(stops);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Stops;
    #[test]
    fn figure_tracks_unicode_replacements_backward_and_forward() {
        let src = "Việt\n  fig";
        let (r, body, mut stops) = Stops::expand(src, src.len()).unwrap();
        let before = src[..r.start].to_owned() + &body;
        assert!(before.contains("\n    \\centering\n"));
        assert!(before.ends_with("\n  \\end{figure}"));
        assert!(!before.contains(['«', '»']));
        let image = stops.fields[0].clone();
        assert_eq!(&before[image.clone()], "image.pdf");
        let mut after = before.clone();
        after.replace_range(image.clone(), "ảnh/đỏ.png");
        assert!(stops.track(&before, &after));
        let caption = stops.next(stops.fields[0].clone(), false).unwrap();
        assert_eq!(&after[caption.clone()], "Caption");
        let again = stops.next(caption, true).unwrap();
        assert_eq!(&after[again], "ảnh/đỏ.png");
        assert_eq!(&after[stops.fields[2].clone()], "name");
        assert!(!stops.track(&after, src));
    }
    #[test]
    fn only_explicit_triggers_expand() {
        for src in [
            "",
            "  ",
            "myfig",
            "a fig",
            r"\fig",
            "% fig",
            "\\begin{verbatim}\nfig",
        ] {
            assert!(Stops::expand(src, src.len()).is_none());
        }
        assert!(Stops::expand("figment", 3).is_none());
        for (src, env) in [("eq", "equation"), ("align", "align")] {
            let (_, body, stops) = Stops::expand(src, src.len()).unwrap();
            assert!(body.starts_with(&format!("\\begin{{{env}}}")));
            assert!(body.ends_with(&format!("\\end{{{env}}}")));
            assert!(stops.fields.len() >= 2);
        }
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(super) async fn exercise_snippets(
        d: &mut crate::exercise::Driver<'_, Self>,
        original: &str,
    ) -> Result<()> {
        d.change(|s, w, cx| s.replace(0..original.len(), "fig".into(), Some(3..3), w, cx))?;
        d.key("tab").await?;
        let selected = |s: &Workspace, cx: &App| {
            let r = s.active_editor().unwrap().read(cx).selected_range();
            s.active_tab().unwrap().syntax.text[r].to_owned()
        };
        ensure!(d.read(selected)? == "image.pdf", "Select image");
        d.shot("figure-snippet")?;
        d.key("tab").await?;
        ensure!(d.read(selected)? == "Caption", "Select caption");
        d.key("tab").await?;
        ensure!(d.read(selected)? == "name", "Select label");
        d.key("shift-tab").await?;
        ensure!(d.read(selected)? == "Caption", "Previous placeholder");
        d.key("escape").await?;
        ensure!(d.read(|s, _| s.stops.is_none())?, "Exit navigation");
        d.key("cmd-z").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == "fig")?,
            "Undo snippet"
        );
        d.change(|s, w, cx| s.replace(0..3, original.into(), Some(0..0), w, cx))?;
        Ok(())
    }
}
