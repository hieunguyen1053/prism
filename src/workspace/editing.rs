//! Optional input modes, scoped to the focused source editor.
use super::*;
use crate::storage::Keymap;
use gpui_component::input as action;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub(super) struct Editing {
    pub insert: bool,
    register: String,
    kill: String,
    pending: Option<char>,
}

fn line(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let end = text[at..].find('\n').map_or(text.len(), |n| at + n);
    start..end
}
fn forward(text: &str, at: usize) -> usize {
    at + text[at..].graphemes(true).next().map_or(0, str::len)
}
fn kill(text: &str, at: usize) -> Range<usize> {
    let end = line(text, at).end;
    at..if end == at { forward(text, at) } else { end }
}

impl Workspace {
    pub(super) fn editor_binding(
        &mut self,
        event: &KeystrokeEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let map = self.settings.keymap;
        if map == Keymap::Default
            || self.dialog.is_some()
            || self.menu.is_some()
            || self.chat.mode == ChatMode::Maximum
        {
            return false;
        }
        let Some(editor) = self
            .active_editor()
            .filter(|e| e.focus_handle(cx).is_focused(w))
        else {
            self.editing.pending = None;
            return false;
        };
        let state = editor.read(cx);
        if state.is_composing() || !state.is_editable() || state.completion_menu_state().open {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let m = event.keystroke.modifiers;
        if m.platform || m.alt || (key == "escape" && self.find.visible) {
            return false;
        }
        let selected = state.selected_range();
        let at = state.cursor();
        let source = &self.tabs[self.active.unwrap()].syntax.text;
        if !source.is_char_boundary(at) {
            return false;
        }
        let current = line(source, at);
        if map == Keymap::Emacs {
            if !m.control || m.shift {
                return false;
            }
            match key {
                "n" => w.dispatch_action(Box::new(action::MoveDown), cx),
                "p" => w.dispatch_action(Box::new(action::MoveUp), cx),
                "b" => w.dispatch_action(Box::new(action::MoveLeft), cx),
                "f" => w.dispatch_action(Box::new(action::MoveRight), cx),
                "d" => w.dispatch_action(Box::new(action::Delete), cx),
                "a" | "e" => {
                    let pos = if key == "a" {
                        current.start
                    } else {
                        current.end
                    };
                    editor.update(cx, |s, cx| s.set_selected_range(pos..pos, cx));
                }
                "k" => {
                    let range = if selected.is_empty() {
                        kill(source, at)
                    } else {
                        selected
                    };
                    if !range.is_empty() {
                        let value = source[range.clone()].to_owned();
                        self.editing.kill = value;
                        self.replace(range, String::new(), None, w, cx);
                    }
                }
                "y" => {
                    if !self.editing.kill.is_empty() {
                        self.replace(selected, self.editing.kill.clone(), None, w, cx);
                    }
                }
                _ => return false,
            }
            return true;
        }
        if m.control {
            return false;
        }
        if self.editing.insert {
            if key != "escape" {
                return false;
            }
            self.editing.insert = false;
            self.editing.pending = None;
            return true;
        }
        let pending = self.editing.pending.take();
        let place = |point: usize, cx: &mut Context<Workspace>| {
            editor.update(cx, |ed, cx| ed.set_selected_range(point..point, cx));
        };
        match (key, m.shift) {
            ("escape", _) => place(at, cx),
            ("h", false) => w.dispatch_action(Box::new(action::MoveLeft), cx),
            ("j", false) => w.dispatch_action(Box::new(action::MoveDown), cx),
            ("k", false) => w.dispatch_action(Box::new(action::MoveUp), cx),
            ("l", false) => w.dispatch_action(Box::new(action::MoveRight), cx),
            ("b", false) => place(
                source[..at]
                    .unicode_word_indices()
                    .last()
                    .map_or(0, |(i, _)| i),
                cx,
            ),
            ("w", false) => place(
                source
                    .unicode_word_indices()
                    .find(|(i, _)| *i > at)
                    .map_or(source.len(), |(i, _)| i),
                cx,
            ),
            ("0", false) => place(current.start, cx),
            ("4", true) | ("$", _) => place(current.end, cx),
            ("g", true) | ("G", _) => place(source.rfind('\n').map_or(0, |n| n + 1), cx),
            ("g", false) if pending == Some('g') => place(0, cx),
            ("i", _) | ("a", _) => {
                let pos = match (key, m.shift) {
                    ("i", true) => current.end - source[current.clone()].trim_start().len(),
                    ("a", true) => current.end,
                    ("a", false) => forward(source, at).min(current.end),
                    _ => at,
                };
                place(pos, cx);
                self.editing.insert = true;
            }
            ("o", _) => {
                let pos = if m.shift { current.start } else { current.end };
                let cursor = pos + usize::from(!m.shift);
                self.replace(pos..pos, "\n".into(), Some(cursor..cursor), w, cx);
                self.editing.insert = true;
            }
            ("x", false) if at < current.end => {
                self.replace(at..forward(source, at), String::new(), Some(at..at), w, cx);
            }
            ("d", false) | ("y", false) if pending == key.chars().next() => {
                let end = (current.end + 1).min(source.len());
                let line = source[current.clone()].to_owned();
                self.editing.register = line + "\n";
                if key == "d" {
                    let from = if end == current.end {
                        current.start.saturating_sub(1)
                    } else {
                        current.start
                    };
                    self.replace(from..end, String::new(), Some(from..from), w, cx);
                }
            }
            ("g" | "d" | "y", false) => self.editing.pending = key.chars().next(),
            ("p", false) if !self.editing.register.is_empty() => {
                let last = current.end == source.len();
                let pos = if last { current.end } else { current.end + 1 };
                let inserted = if last {
                    format!("\n{}", self.editing.register.trim_end_matches('\n'))
                } else {
                    self.editing.register.clone()
                };
                let cursor = pos + usize::from(last);
                self.replace(pos..pos, inserted, Some(cursor..cursor), w, cx);
            }
            ("u", false) => w.dispatch_action(Box::new(action::Undo), cx),
            ("up" | "down" | "left" | "right" | "pageup" | "pagedown" | "home" | "end", _) => {
                return false;
            }
            _ => {
                return key.chars().count() == 1
                    || matches!(key, "space" | "enter" | "tab" | "backspace" | "delete");
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Keymap, forward, kill, line};
    use crate::storage::Settings;
    #[test]
    fn unicode_motion_and_line_kills() {
        let text = "a\u{301}bc\nTiếng Việt";
        assert_eq!(forward(text, 0), "a\u{301}".len());
        let end = text.find('\n').unwrap();
        assert_eq!(&text[kill(text, end)], "\n");
        assert_eq!(&text[line(text, text.len())], "Tiếng Việt");
        assert!(kill(text, text.len()).is_empty());
    }
    #[test]
    fn keymap_is_optional_and_persisted() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.keymap, Keymap::Default);
        for map in [Keymap::Vim, Keymap::Emacs] {
            settings.keymap = map;
            let saved = serde_json::to_vec(&settings).unwrap();
            assert_eq!(
                serde_json::from_slice::<Settings>(&saved).unwrap().keymap,
                map
            );
        }
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(super) async fn exercise_keymaps(d: &mut crate::exercise::Driver<'_, Self>) -> Result<()> {
        let original = d.read(|s, _| s.active_tab().unwrap().syntax.text.clone())?;
        let sample = "one\ntwo";
        d.change(|s, w, cx| {
            s.settings.keymap = Keymap::Vim;
            s.replace(0..original.len(), sample.into(), Some(0..0), w, cx);
        })?;
        d.key("j").await?;
        d.key("i").await?;
        d.type_text("a").await?;
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| !s.editing.insert && s.active_tab().unwrap().syntax.text == "one\natwo")?,
            "Vim insert and escape"
        );
        d.shot("vim-normal")?;
        d.key("u").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == sample)?,
            "Vim undo"
        );
        d.change(|s, w, cx| s.focus_chat(w, cx))?;
        d.type_text("hjkl").await?;
        ensure!(
            d.read(|s, cx| s.chat.input.read(cx).value().as_ref() == "hjkl")?,
            "Vim stays out of chat"
        );
        d.change(|s, w, cx| {
            s.chat
                .input
                .update(cx, |field, cx| field.set_value("", w, cx))
        })?;
        d.key("cmd-p").await?;
        d.type_text("hjk").await?;
        ensure!(
            d.read(|s, cx| value(&s.search, cx) == "hjk")?,
            "Vim stays out of search"
        );
        d.key("escape").await?;
        d.change(|s, w, cx| {
            s.settings.keymap = Keymap::Emacs;
            s.active_editor().unwrap().update(cx, |ed, cx| {
                ed.focus(w, cx);
                ed.set_selected_range(0..0, cx)
            });
        })?;
        d.key("ctrl-n").await?;
        d.key("ctrl-k").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == "one\n")?,
            "Kill line"
        );
        d.key("ctrl-y").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == sample)?,
            "Yank"
        );
        d.change(|s, w, cx| {
            s.settings.keymap = Keymap::Default;
            s.replace(0..sample.len(), original, Some(0..0), w, cx);
        })?;
        Ok(())
    }
}
