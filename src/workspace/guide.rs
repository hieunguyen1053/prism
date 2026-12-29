//! Searchable, bundled error reference shared with the Problems panel.
use super::*;
use crate::latex::errors::{ARTICLES, Article, Topic};

pub(super) struct Guide {
    input: Entity<InputState>,
    selected: usize,
    list: ScrollHandle,
    body: ScrollHandle,
}

impl Guide {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let input = input("guide.search", w, cx);
        cx.subscribe_in(&input, w, |s, _, event: &InputEvent, _, cx| {
            if s.dialog != Some(Dialog::ErrorReference) {
                return;
            }
            if matches!(event, InputEvent::Change) {
                s.guide.select(0);
                cx.notify();
            }
        })
        .detach();
        Self {
            input,
            selected: 0,
            list: ScrollHandle::new(),
            body: ScrollHandle::new(),
        }
    }

    fn results(&self, cx: &App) -> Vec<&'static Article> {
        let query = value(&self.input, cx);
        let locale = rust_i18n::locale();
        let topic = Topic::compiler(&query);
        ARTICLES
            .iter()
            .filter(|a| Some(a.topic) == topic || a.matches(&query, &locale))
            .collect()
    }

    pub(super) fn select(&mut self, i: usize) {
        self.selected = i;
        self.list.scroll_to_item(i);
        self.body.set_offset(Point::default());
    }
}

pub(super) fn example(bad: bool, code: &str, p: Palette) -> Div {
    let (name, symbol, color, bg) = if bad {
        (tr!("guide.before"), "x", p.danger, p.danger_bg)
    } else {
        (tr!("guide.after"), "check", p.success, p.success_bg)
    };
    col()
        .gap(px(4.))
        .flex_shrink_0()
        .p(px(9.))
        .bg(bg)
        .rounded(px(8.))
        .child(
            row()
                .gap(px(5.))
                .text_color(color)
                .child(icon(symbol, 14.))
                .child(label(name, 12., 17.).font_weight(FontWeight::MEDIUM)),
        )
        .child(
            label(code.to_string(), 13., 19.)
                .font_family(MONO)
                .whitespace_normal(),
        )
}

impl Workspace {
    pub(super) fn open_guide(
        &mut self,
        topic: Option<Topic>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.modal(Dialog::ErrorReference, w, cx);
        // set_value emits Change. Select the requested topic after that event.
        cx.defer_in(w, move |s, _, cx| {
            if s.dialog == Some(Dialog::ErrorReference) {
                s.guide.select(topic.map_or(0, |t| t as usize));
                cx.notify();
            }
        });
    }

    pub(super) fn guide_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let step = match key {
            "up" => -1,
            "down" => 1,
            "enter" => 0,
            _ => return false,
        };
        let n = self.guide.results(cx).len();
        if n > 0 {
            self.guide
                .select((self.guide.selected as isize + step).rem_euclid(n as isize) as usize);
            cx.notify()
        }
        true
    }

    pub(super) fn guide_card(&self, card: Div, p: Palette, cx: &mut Context<Self>) -> Div {
        let results = self.guide.results(cx);
        let selected = self.guide.selected.min(results.len().saturating_sub(1));
        let mut list = result_list("guide-results", tr!("guide.title"))
            .track_scroll(&self.guide.list)
            .overflow_y_scroll()
            .h_full()
            .w(relative(0.38))
            .pr(px(8.))
            .gap(px(2.));
        for (i, article) in results.iter().enumerate() {
            let title = article.title;
            let group = tr!(article.group);
            list = list.child(
                result_row(("guide-item", i), selected == i, p)
                    .aria_label(format!("{group} · {title}"))
                    .flex_shrink_0()
                    .p(px(8.))
                    .child(
                        col()
                            .flex_1()
                            .gap(px(2.))
                            .child(label(group, 12., 16.).text_color(if i == selected {
                                p.accent
                            } else {
                                p.muted
                            }))
                            .child(label(title, 13., 19.).truncate()),
                    )
                    .tooltip(tip(title))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.guide.select(i);
                        cx.notify()
                    })),
            );
        }
        let mut body = col()
            .id("guide-body")
            .track_scroll(&self.guide.body)
            .overflow_y_scroll()
            .flex_1()
            .h_full()
            .pl(px(16.))
            .pr(px(4.))
            .gap(px(12.))
            .border_l_1()
            .border_color(p.border);
        if let Some(a) = results.get(selected) {
            body = body
                .child(
                    label(a.title, 18., 24.)
                        .font_weight(FontWeight::SEMIBOLD)
                        .whitespace_normal()
                        .flex_shrink_0(),
                )
                .child(
                    label(tr!(a.explanation), 14., 20.)
                        .whitespace_normal()
                        .flex_shrink_0(),
                )
                .child(example(true, a.before, p))
                .child(example(false, a.after, p))
                .child(
                    label(tr!("guide.verify"), 13., 19.)
                        .whitespace_normal()
                        .text_color(p.secondary)
                        .flex_shrink_0(),
                );
            if self.panel != Panel::Log
                && !self.build.logs.is_empty()
                && self.chat.mode != ChatMode::Maximum
            {
                body = body.child(
                    secondary_button("guide-log", p)
                        .child(tr!("command.log"))
                        .self_start()
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.dismiss(w, cx);
                            s.show_panel(Panel::Log, cx);
                        })),
                );
            }
        } else {
            body = body.child(label(tr!("editor.empty"), 14., 20.).text_color(p.secondary));
        }
        overlay().child(
            card.id("error-reference")
                .role(Role::Dialog)
                .aria_label(tr!("guide.title"))
                .w(px(814.))
                .h(px(564.))
                .max_h(relative(0.92))
                .gap(px(12.))
                .p(px(18.))
                .child(
                    row()
                        .flex_shrink_0()
                        .gap(px(8.))
                        .child(icon("book-open", 18.))
                        .child(title(tr!("guide.title")))
                        .child(spacer())
                        .child(
                            icon_btn("close-guide", "x", p)
                                .tooltip(tr!("common.close"))
                                .accessibility_label(tr!("common.close"))
                                .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                        ),
                )
                .child(search_field(&self.guide.input, p).flex_shrink_0())
                .child(
                    row()
                        .flex_1()
                        .min_h_0()
                        .items_stretch()
                        .child(list)
                        .child(body),
                ),
        )
    }

    pub(super) fn start_guide(&self, w: &mut Window, cx: &mut Context<Self>) {
        set_input(&self.guide.input, "", w, cx);
        focus_input(&self.guide.input, w, cx);
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(super) async fn exercise_guide(d: &mut crate::exercise::Driver<'_, Self>) -> Result<()> {
        d.menu("Help", "LaTeX Error Reference").await?;
        d.until("error library", |s, cx| {
            s.dialog == Some(Dialog::ErrorReference) && s.guide.results(cx).len() == ARTICLES.len()
        })
        .await?;
        d.key("down").await?;
        ensure!(d.read(|s, _| s.guide.selected == 1)?);
        d.type_text("unknowntext").await?;
        ensure!(d.read(|s, cx| s.guide.results(cx).is_empty())?);
        d.key("escape").await?;
        d.change(|s, w, cx| s.open_guide(Some(Topic::Citation), w, cx))?;
        d.until("deep link to citation", |s, _| {
            s.guide.selected == Topic::Citation as usize
        })
        .await?;
        d.shot("latex-error-reference")?;
        d.type_text("missing $").await?;
        d.until("search diagnostic", |s, cx| {
            s.guide
                .results(cx)
                .first()
                .is_some_and(|a| a.topic == Topic::Dollar)
        })
        .await?;
        d.shot("latex-error-search")?;
        d.key("escape").await?;
        ensure!(d.read(|s, _| s.dialog.is_none())?);
        if crate::exercise::sandbox()?
            .join("problems-activity")
            .exists()
        {
            use crate::i18n::Language;
            let previous = d.change(|s, w, cx| {
                let previous = (s.settings.theme.clone(), s.settings.language);
                s.settings.theme = "Dark".into();
                s.settings.language = *Language::ALL.iter().find(|l| l.code == "vi").unwrap();
                s.p(w).apply(w, cx);
                s.restyle(w, cx);
                s.save_settings(cx);
                previous
            })?;
            d.key("cmd-shift-p").await?;
            d.type_text("tra cuu loi latex").await?;
            d.key("enter").await?;
            ensure!(d.read(|s, _| s.dialog == Some(Dialog::ErrorReference))?);
            d.type_text("khoa trich dan").await?;
            ensure!(
                d.read(|s, cx| s
                    .guide
                    .results(cx)
                    .first()
                    .is_some_and(|a| a.topic == Topic::Citation))?,
                "Vietnamese error search without diacritics"
            );
            d.shot("latex-error-vi")?;
            d.key("escape").await?;
            d.change(|s, w, cx| {
                (s.settings.theme, s.settings.language) = previous;
                s.p(w).apply(w, cx);
                s.restyle(w, cx);
                s.save_settings(cx);
            })?;
            d.frame().await?;
        }
        Ok(())
    }
}
