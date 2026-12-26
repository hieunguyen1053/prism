use super::*;
use crate::spelling;
use gpui_component::input::{InputHitArea, Misspelling, TextDecoration};

#[derive(Default)]
pub(in crate::workspace) struct State {
    job: Option<Task<()>>,
    found: Vec<Misspelling>,
    unavailable: Option<String>,
}

impl Workspace {
    pub(in crate::workspace) fn schedule_spelling(&mut self, cx: &mut Context<Self>) {
        self.spell.job = None;
        self.spell.found.clear();
        if matches!(self.menu, Some((Popup::Spelling(_), _))) {
            self.menu = None;
        }
        let Some(tab) = self.active_tab() else { return };
        if let Some(marks) = &tab.spelling {
            marks.clear(cx);
        }
        if !self.settings.spelling || tab.kind != Kind::Tex || tab.large {
            return;
        }
        let Some(editor) = tab.editor.clone() else {
            return;
        };
        let buffer = editor.read(cx).text().clone();
        let math = tab.syntax.math.clone();
        self.spell.job = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(475))
                .await;
            // Read at most the main file's header after the debounce. Prefer
            // unsaved edits. A closed file is read off the UI thread.
            const LIMIT: usize = 65_536;
            let Ok(main) = this.read_with(cx, |s, _| {
                let main = &s.build.root;
                if main.is_empty() || s.active_tab()?.rel == *main {
                    return None;
                }
                let open = s.tabs.iter().find(|tab| tab.rel == *main).map(|tab| {
                    let text = &tab.syntax.text;
                    text[..text.floor_char_boundary(LIMIT)].to_owned()
                });
                Some((s.root.clone(), main.clone(), open))
            }) else {
                return;
            };
            let text = buffer.clone();
            let requests = cx
                .background_spawn(async move {
                    let header = main.and_then(|(root, rel, open)| {
                        open.or_else(|| {
                            let file = project::project_path(&root, &rel).ok()?;
                            crate::reader::text_prefix(&file, LIMIT).ok()
                        })
                    });
                    spelling::requests(&text.to_string(), &math, header.as_deref())
                })
                .await;
            let mut checked = Vec::new();
            for (language, words) in requests {
                let corrections = spelling::check(language, &words, cx).await;
                checked.push((corrections, words));
            }
            let _ = this.update(cx, |s, cx| {
                if !s.settings.spelling
                    || s.active_editor().as_ref() != Some(&editor)
                    || editor.read(cx).text() != &buffer
                    || editor.read(cx).is_composing()
                {
                    return;
                }
                s.finish_spelling(checked, &editor, cx);
            });
        }));
    }

    fn finish_spelling(
        &mut self,
        checked: impl IntoIterator<Item = (Result<spelling::Corrections>, spelling::Words)>,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) {
        self.spell.found.clear();
        let mut failed = false;
        for (result, words) in checked {
            let found = match result {
                Err(e) => {
                    let message = tr!("document.spell", e = e);
                    if self.spell.unavailable.as_ref() != Some(&message) {
                        self.spell.unavailable = Some(message.clone());
                        self.msg(message, true, cx);
                    }
                    failed = true;
                    continue;
                }
                Ok(result) => result,
            };
            for (word, guesses) in found {
                let Some(ranges) = words.get(&word) else {
                    continue;
                };
                let guesses = guesses
                    .into_iter()
                    .map(SharedString::from)
                    .collect::<Vec<_>>();
                for range in ranges {
                    self.spell.found.push(Misspelling {
                        range: range.clone(),
                        word: word.clone().into(),
                        guesses: guesses.clone(),
                    });
                }
            }
        }
        if !failed {
            self.spell.unavailable = None;
        }
        let spelling_color = gpui_component::Theme::global(cx).danger;
        let decorations = self
            .spell
            .found
            .iter()
            .map(|item| {
                TextDecoration::new(
                    item.range.clone(),
                    HighlightStyle {
                        underline: Some(UnderlineStyle {
                            color: Some(spelling_color),
                            thickness: px(1.),
                            wavy: true,
                        }),
                        ..Default::default()
                    },
                )
            })
            .collect();
        let tab = &mut self.tabs[self.active.unwrap()];
        if let Some(marks) = &tab.spelling {
            marks.set(decorations, cx)
        } else {
            tab.spelling = Some(editor.update(cx, |ed, cx| {
                ed.create_decorations_collection(decorations, cx)
            }));
        }
        cx.notify();
    }

    pub(in crate::workspace) fn spelling_hit(
        &self,
        point: Point<Pixels>,
        cx: &App,
    ) -> Option<Misspelling> {
        let hit = self.active_editor()?.read(cx).hit_test(point)?;
        let InputHitArea::Text { offset, .. } = hit.area else {
            return None;
        };
        self.spell
            .found
            .iter()
            .find(|item| item.range.contains(&offset))
            .cloned()
    }

    pub(in crate::workspace) fn correct_word(
        &mut self,
        item: &Misspelling,
        replacement: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        if self
            .active_tab()
            .and_then(|t| t.syntax.text.get(item.range.clone()))
            != Some(item.word.as_ref())
        {
            return;
        }
        let at = item.range.start + replacement.len();
        self.replace(
            item.range.clone(),
            replacement.to_string(),
            Some(at..at),
            w,
            cx,
        );
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_spelling(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let sample = "Tiếng Việt \\cite{speling} speling.";
        let original = d.read(|s, _| s.active_tab().unwrap().syntax.text.clone())?;
        d.change(|s, w, cx| {
            s.settings.spelling = true;
            s.replace(0..original.len(), sample.into(), Some(0..0), w, cx);
        })?;
        d.until("system dictionary or fallback", |s, _| {
            s.spell.unavailable.is_some() || s.active_tab().unwrap().spelling.is_some()
        })
        .await?;
        let start = sample.rfind("speling").unwrap();
        let live = d.read(|s, _| {
            s.spell
                .found
                .iter()
                .find(|item| item.range.start == start)
                .cloned()
        })?;
        if let Some(item) = live {
            ensure!(item.range.end == start + 7, "Native spelling range");
            eprintln!(
                "Native provider reported the fixture word with {} suggestions",
                item.guesses.len()
            );
            d.change(|s, _, cx| s.menu(Popup::Spelling(item), point(px(610.), px(85.)), cx))?;
            d.frame().await?;
            d.shot("spelling")?;
        }
        // Host dictionaries vary. Replay two dictionary responses to exercise
        // refresh and undo deterministically, without changing system settings.
        d.change(|s, w, cx| -> Result<()> {
            let editor = s.active_editor().unwrap();
            let (_, words) = spelling::requests(sample, &[], None)
                .into_iter()
                .find(|(_, words)| words.contains_key("speling"))
                .context("Missing sample word in both dictionary requests")?;
            for suggestion in ["spieling", "spelling"] {
                s.finish_spelling(
                    [(
                        Ok(spelling::Corrections::from([(
                            "speling".to_owned(),
                            vec![suggestion.into()],
                        )])),
                        words.clone(),
                    )],
                    &editor,
                    cx,
                );
                ensure!(
                    s.spell.found.len() == 1 && s.spell.found[0].guesses[0].as_ref() == suggestion,
                    "New dictionary result"
                );
            }
            let item = s.spell.found[0].clone();
            ensure!(item.range == (start..start + 7), "Exclude citation keys");
            s.correct_word(&item, &item.guesses[0], w, cx);
            Ok(())
        })??;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text
                == "Tiếng Việt \\cite{speling} spelling.")?,
            "Only replace the selected word"
        );
        d.key("cmd-z").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == sample)?,
            "Undo correction"
        );
        d.change(|s, w, cx| {
            let editor = s.active_editor().unwrap();
            // A missing dictionary or optional system library returns an
            // empty result. It must not raise a notice or leave stale marks.
            let [_, (_, vietnamese)] = spelling::requests(sample, &[], None);
            assert!(!vietnamese.is_empty());
            s.finish_spelling(
                [(Ok(spelling::Corrections::new()), vietnamese)],
                &editor,
                cx,
            );
            assert!(s.spell.unavailable.is_none() && s.spell.found.is_empty());
            s.finish_spelling(
                [(
                    Err(anyhow::anyhow!("Spelling service interrupted")),
                    Default::default(),
                )],
                &editor,
                cx,
            );
            assert!(s.spell.unavailable.is_some());
            s.notice = None;
            s.settings.spelling = false;
            s.replace(0..sample.len(), original, Some(0..0), w, cx);
        })?;
        Ok(())
    }
}
