use super::*;
use local_history::Options;

pub(super) struct Fields {
    size: Entity<InputState>,
    entries: Entity<InputState>,
    window: Entity<InputState>,
    exclude: Entity<TextareaState>,
    pub(super) scroll: ScrollHandle,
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
            scroll: ScrollHandle::new(),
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

impl SettingsWindow {
    pub(super) fn local_history_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let fields = &self.prefs.history;
        let number = |name: &'static str, desc: &'static str, field: &Entity<InputState>| {
            option_row(name, desc, p).child(
                row()
                    .w(px(96.))
                    .h(px(36.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(p.hover)
                    .px(px(13.))
                    .child(
                        Input::new(field)
                            .appearance(false)
                            .bordered(false)
                            .text_size(px(14.))
                            .p_0(),
                    ),
            )
        };
        col()
            .w_full()
            .flex_shrink_0()
            .gap(px(14.))
            .child(section_label(tr!("history.title"), p))
            .child(self.toggle(
                "local-history",
                tr!("history.enable"),
                tr!("history.note"),
                |s| &mut s.local_history.enabled,
                p,
                cx,
            ))
            .child(number(
                tr!("history.max_size"),
                tr!("history.size_note"),
                &fields.size,
            ))
            .child(number(
                tr!("history.max_entries"),
                tr!("history.entries_note"),
                &fields.entries,
            ))
            .child(number(
                tr!("history.window"),
                tr!("history.window_note"),
                &fields.window,
            ))
            .child(
                col()
                    .w_full()
                    .gap(px(5.))
                    .child(title(tr!("history.exclude")))
                    .child(label(tr!("history.exclude_note"), 14., 20.).text_color(p.muted))
                    .child(
                        col()
                            .w_full()
                            .h(px(88.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.hover)
                            .rounded(px(12.))
                            .child(
                                Textarea::new(&fields.exclude)
                                    .appearance(false)
                                    .bordered(false)
                                    .font_family(MONO)
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .h(px(88.)),
                            ),
                    )
                    .when(self.settings.local_history.exclusions().is_err(), |s| {
                        s.child(label(tr!("history.invalid"), 13., 18.).text_color(rgb(0xdc2626)))
                    }),
            )
    }
}
