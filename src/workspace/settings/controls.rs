//! Shared settings rows for normal browsing and filtered results.
use super::*;
use crate::storage::Keymap;
use gpui_component::button::Button;

pub(super) fn section_label(name: &str, p: Palette) -> Div {
    label(name.to_uppercase(), 12., 17.)
        .font_family(MONO)
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.secondary)
        .whitespace_normal()
        .pb(px(7.))
        .flex_shrink_0()
}

pub(super) fn summary(name: &'static str, note: impl Into<SharedString>, p: Palette) -> Div {
    col()
        .gap(px(2.))
        .flex_1()
        .child(title(name).text_color(p.text).whitespace_normal())
        .child(
            label(note, 13., 18.)
                .font_weight(FontWeight::NORMAL)
                .w_full()
                .whitespace_normal()
                .text_color(p.secondary),
        )
}

pub(super) fn line(p: Palette) -> Div {
    row()
        .w_full()
        .flex_shrink_0()
        .gap(px(18.))
        .border_t_1()
        .border_color(p.border)
        .py(px(12.))
}

pub(super) fn option_row(name: &'static str, note: impl Into<SharedString>, p: Palette) -> Div {
    line(p).child(summary(name, note, p))
}

pub(super) fn action(id: impl Into<ElementId>, name: &'static str, p: Palette) -> Button {
    button(id)
        .small()
        .rounded(px(CONTROL_RADIUS))
        .border_1()
        .border_color(p.border_heavy)
        .bg(p.app)
        .h(px(COMPACT_HEIGHT))
        .px(px(10.))
        .text_size(px(13.))
        .accessibility_label(name)
        .label(name)
}

pub(super) fn small_input(state: &Entity<InputState>, name: &'static str) -> Input {
    Input::new(state)
        .aria_label(name)
        .small()
        .min_h(px(COMPACT_HEIGHT))
        .rounded(px(CONTROL_RADIUS))
        .text_size(px(13.))
}

impl SettingsWindow {
    pub(super) fn preference(
        &self,
        field: Field,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let (name, note) = field.labels(self.settings.language.code);
        let note: SharedString = if field == Field::Zoom {
            tr!(
                "settings.zoom_note",
                plus = crate::runtime::shortcut_label("="),
                minus = crate::runtime::shortcut_label("−"),
                reset = crate::runtime::shortcut_label("0")
            )
            .into()
        } else {
            note.into()
        };
        let option = || option_row(name, note.clone(), p);
        macro_rules! toggle {
            ($id:literal, $($field:ident).+) => {
                option().child(
                    Switch::new($id)
                        .checked(self.settings.$($field).+)
                        .accessibility_label(name)
                        .on_change(cx.listener(|s, checked, _, cx| {
                            s.settings.$($field).+ = *checked;
                            s.save_settings(cx);
                            cx.notify();
                        })),
                )
            };
        }
        let number = |input: &Entity<InputState>| {
            option().child(
                div()
                    .w(px(88.))
                    .flex_shrink_0()
                    .child(small_input(input, name)),
            )
        };
        let select = || div().w(px(184.)).flex_shrink_0();
        match field {
            Field::Theme => option().child(
                select().child(Select::new(&self.prefs.theme_select).accessibility_label(name)),
            ),
            Field::Language => option().child(
                select().child(
                    Select::new(&self.prefs.language_select)
                        .accessibility_label(name)
                        .search_placeholder(tr!("settings.find_language")),
                ),
            ),
            Field::Font => number(&self.prefs.font),
            Field::Keys => {
                let mut choices = row()
                    .gap(px(2.))
                    .p(px(2.))
                    .bg(p.hover)
                    .rounded(px(CONTROL_RADIUS))
                    .flex_shrink_0();
                for (label, map) in [
                    (tr!("chat.default"), Keymap::Default),
                    ("Vim", Keymap::Vim),
                    ("Emacs", Keymap::Emacs),
                ] {
                    let active = self.settings.keymap == map;
                    choices = choices.child(
                        button(("keymap", map as usize))
                            .label(label)
                            .aria_selected(active)
                            .small()
                            .h(px(26.))
                            .px(px(9.))
                            .rounded(px(4.))
                            .when(active, |b| b.bg(p.card).border_1().border_color(p.border))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.settings.keymap = map;
                                s.save_settings(cx);
                                cx.notify();
                            })),
                    );
                }
                option().child(choices)
            }
            Field::Format => toggle!("autofmt", auto_format),
            Field::Compile => toggle!("autocompile", realtime),
            Field::Engine | Field::MainDocument | Field::StrictOffline | Field::Packages => {
                self.compiler_setting(field, name, note, p, cx)
            }
            Field::Equations => toggle!("hover", hover),
            Field::Spelling => toggle!("spelling", spelling),
            Field::NoWrap => toggle!("wrap", nowrap),
            Field::DarkPdf => toggle!("invert", invert_pdf),
            Field::Zoom => toggle!("pdf-zoom", pdf_zoom_shortcuts),
            Field::Hide => toggle!("filter", hide_files),
            Field::Record => toggle!("local-history", local_history.enabled),
            Field::WebSearch => toggle!("web-search", web_search),
            Field::CheckUpdates => toggle!("check-updates", automatic_update_checks),
            Field::CheckNow => line(p)
                .justify_between()
                .child(title(concat!("Prism ", env!("CARGO_PKG_VERSION"))).text_color(p.text))
                .child(
                    action("check-for-updates", name, p)
                        .on_click(|_, _, cx| crate::updates::check(cx)),
                ),
            Field::Size => number(&self.prefs.history.size),
            Field::Entries => number(&self.prefs.history.entries),
            Field::MergeWindow => number(&self.prefs.history.window),
            Field::Patterns | Field::Exclude => {
                let patterns = field == Field::Patterns;
                let (state, height) = if patterns {
                    (&self.prefs.patterns, 180.)
                } else {
                    (&self.prefs.history.exclude, 84.)
                };
                col()
                    .w_full()
                    .flex_shrink_0()
                    .child(option().when(patterns, |r| {
                        r.child(action("reset-patterns", tr!("settings.reset"), p).on_click(
                            cx.listener(|s, _, w, cx| {
                                s.settings.patterns = Settings::default().patterns;
                                s.save_settings(cx);
                                s.prefs.patterns.update(cx, |f, cx| {
                                    f.set_value(s.settings.patterns.clone(), w, cx)
                                });
                                cx.notify();
                            }),
                        ))
                    }))
                    .child(
                        Textarea::new(state)
                            .aria_label(name)
                            .font_family(MONO)
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .rounded(px(CONTROL_RADIUS))
                            .h(px(height)),
                    )
                    .when(
                        !patterns && self.settings.local_history.exclusions().is_err(),
                        |r| {
                            r.child(
                                label(tr!("history.invalid"), 13., 18.)
                                    .mt(px(6.))
                                    .text_color(p.danger)
                                    .whitespace_normal(),
                            )
                        },
                    )
            }
            Field::Account(_) | Field::GitHubSync | Field::Git => {
                self.integration_row(field, width, p, cx)
            }
        }
    }
}
