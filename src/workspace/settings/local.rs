use super::*;
use local_history::Options;

pub(super) struct Fields {
    pub(super) size: Entity<InputState>,
    pub(super) entries: Entity<InputState>,
    pub(super) window: Entity<InputState>,
    pub(super) exclude: Entity<TextareaState>,
}

impl Fields {
    pub(super) fn new(options: &Options, w: &mut Window, cx: &mut Context<SettingsWindow>) -> Self {
        let mut number = |initial: usize, min: usize, property: fn(&mut Options) -> &mut usize| {
            let field = cx.new(|cx| InputState::new(w, cx).default_value(initial.to_string()));
            cx.subscribe_in(&field, w, move |s, field, event: &InputEvent, w, cx| {
                if !matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    return;
                }
                let current = *property(&mut s.settings.local_history);
                let n = value(field, cx)
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(current)
                    .max(min);
                if n != current {
                    *property(&mut s.settings.local_history) = n;
                    s.save_settings(cx);
                    cx.notify();
                }
                set_input(field, n.to_string(), w, cx);
            })
            .detach();
            field
        };
        let size = number(options.max_file_size_kb, 1, |o| &mut o.max_file_size_kb);
        let entries = number(options.max_entries, 1, |o| &mut o.max_entries);
        let window = number(options.merge_window, 0, |o| &mut o.merge_window);
        let exclude = cx.new(|cx| {
            TextareaState::new(w, cx)
                .rows(3)
                .default_value(options.exclude.clone())
        });
        cx.subscribe(&exclude, |s, field, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let text = field.read(cx).value().to_string();
                if s.settings.local_history.exclude != text {
                    s.settings.local_history.exclude = text;
                    s.save_settings(cx);
                    cx.notify();
                }
            }
        })
        .detach();
        Self {
            size,
            entries,
            window,
            exclude,
        }
    }

    pub(super) fn update(
        &self,
        options: &Options,
        w: &mut Window,
        cx: &mut Context<SettingsWindow>,
    ) {
        set_input(&self.size, options.max_file_size_kb.to_string(), w, cx);
        set_input(&self.entries, options.max_entries.to_string(), w, cx);
        set_input(&self.window, options.merge_window.to_string(), w, cx);
        self.exclude
            .update(cx, |f, cx| f.set_value(options.exclude.clone(), w, cx));
    }
}
