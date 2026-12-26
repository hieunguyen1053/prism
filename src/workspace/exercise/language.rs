use super::*;
use crate::{
    i18n::Language,
    menus::{self, Command},
};
use gpui::EntityInputHandler;
use unicode_normalization::UnicodeNormalization;

impl Workspace {
    pub(super) async fn exercise_language(d: &mut Driver<'_, Self>) -> Result<()> {
        if sandbox()?.join("language-restart").is_file() {
            ensure!(
                d.read(|s, cx| s.settings.language.code == "vi"
                    && cx.global::<Language>().code == "vi"
                    && Command::Compile.label() == "Biên dịch lại"
                    && &*gpui_component::locale() == "vi")?,
                "Restore Vietnamese after a full application restart"
            );
            d.until("initial build after restart", |s, _| s.build.job.is_none())
                .await?;
            d.key("f10").await?;
            d.shot("language-restart")?;
            d.key("escape").await?;
            d.menu("Công cụ", "Biên dịch lại").await?;
            d.until("recompile after restart", |s, _| s.build.job.is_none())
                .await?;
            d.change(|s, _, cx| {
                s.settings.language = Language::default();
                s.save_settings(cx);
            })?;
            d.frame().await?;
            d.key("f10").await?;
            d.shot("language-return-to-english")?;
            d.key("escape").await?;
            d.menu("Tools", "Recompile").await?;
            d.until("recompile in English", |s, _| s.build.job.is_none())
                .await?;
            return Ok(());
        }
        d.until("first PDF", |s, _| s.build.job.is_none()).await?;
        ensure!(
            d.read(|s, _| s.settings.language.code == "en" && !s.preview.data.is_empty())?,
            "New installation must start in English"
        );
        // The document selects the system's Vietnamese dictionary even
        // while the application UI is English. Host dictionaries vary.
        let misspelled = "Tiếnng".nfd().collect::<String>();
        let sample = format!("Tiếnng Việt {misspelled} \\cite{{Tiếnng}}");
        let [(_, other), (dictionary, words)] = crate::spelling::requests(&sample, &[], None);
        ensure!(other.is_empty() && words["Tiếnng"].len() == 1);
        let mut app = d.change(|_, _, cx| cx.to_async())?;
        let result = crate::spelling::check(dictionary, &words, &mut app).await?;
        ensure!(
            result.get("Tiếnng") == result.get(&misspelled),
            "The native checker must treat composed and decomposed words alike"
        );
        if let Some(guesses) = result.get(&misspelled) {
            let range = words[&misspelled][0].clone();
            ensure!(sample[range] == misspelled);
            eprintln!("System spelling for Tiếnng: {guesses:?}");
        }
        let draft = "Tóm tắt bản thảo Đà Nẵng";
        let editor = d.change(|s, w, cx| {
            s.settings.realtime = false;
            s.save_settings(cx);
            s.chat
                .input
                .update(cx, |field, cx| field.set_value(draft, w, cx));
            s.active_editor().unwrap()
        })?;
        let source = d.read(|_, cx| editor.read(cx).text().to_string())?;
        let pos = source.find("Một ống").context("Vietnamese fixture")?;
        let sample = "Đường về Huế";
        let nfd = sample.nfd().collect::<String>();
        let inserted = format!("{sample} / {nfd}. ");
        // Exercise GPUI's native input path. IME selections are UTF-16,
        // while the document's selection and cursor are UTF-8 offsets.
        d.change(|_, w, cx| {
            editor.focus_handle(cx).focus(w, cx);
            editor.update(cx, |state, cx| {
                state.set_selected_range(pos..pos, cx);
                for text in ["D", "Đ", "Đư", "Đươ", "Đường"] {
                    let end = text.encode_utf16().count();
                    state.replace_and_mark_text_in_range(None, text, Some(end..end), w, cx);
                    assert!(state.is_composing());
                }
                state.replace_text_in_range(None, &inserted, w, cx);
                assert!(!state.is_composing());
            });
        })?;
        d.frame().await?;
        let mut expected = source.clone();
        expected.insert_str(pos, &inserted);
        ensure!(
            d.read(|_, cx| editor.read(cx).text().to_string() == expected
                && editor.read(cx).cursor() == pos + inserted.len())?,
            "Composed text and caret"
        );
        d.key("cmd-z").await?;
        ensure!(
            d.read(|_, cx| editor.read(cx).text().to_string() == source)?,
            "Undo the composition as one change"
        );
        d.key("cmd-shift-z").await?;
        ensure!(
            d.read(|_, cx| editor.read(cx).text().to_string() == expected)?,
            "Redo composed text"
        );

        d.key("cmd-,").await?;
        d.until("Settings window", |_, cx| settings::current(cx).is_some())
            .await?;
        let (handle, view) = d.read(|_, cx| settings::current(cx))?.unwrap();
        let mut settings_cx = handle.update(&mut *d.cx, |_, w, cx| w.to_async(cx))?;
        let mut prefs = Driver::new(view, &mut settings_cx);
        prefs.frame().await?;
        prefs.shot("language-en")?;
        prefs.click(903., 168.).await?;
        prefs.frame().await?;
        prefs.shot("language-list")?;
        prefs.type_text("tieng viet").await?;
        prefs.frame().await?;
        prefs.shot("language-search")?;
        prefs.key("enter").await?;
        prefs.shot("language-vi")?;
        d.until("Vietnamese in the project window", |s, _| {
            s.settings.language.code == "vi"
        })
        .await?;
        ensure!(
            d.read(
                |s, cx| s.store.get::<Settings>("preferences").language.code == "vi"
                    && editor.read(cx).text().to_string() == expected
                    && s.chat.draft(cx) == draft
            )?,
            "Changing language must preserve the document and draft and persist the choice"
        );
        ensure!(
            Command::Compile.label() == "Biên dịch lại",
            "Translated compile command"
        );
        ensure!(tr!("pdf.page", page = 7) == "Trang 7", "Interpolation");
        #[cfg(target_os = "macos")]
        if menus::height() == 0. {
            menus::check_appkit()?;
        }
        prefs.dispatch_key("escape")?;
        d.until("close Settings", |_, cx| settings::current(cx).is_none())
            .await?;
        for query in ["tim trong du an", "project search"] {
            d.key("cmd-shift-p").await?;
            d.type_text(query).await?;
            d.shot("language-commands")?;
            d.key("enter").await?;
            ensure!(
                d.read(|s, _| s.dialog == Some(Dialog::ProjectSearch))?,
                "Command search for {query}"
            );
            d.key("escape").await?;
        }
        d.menu("Công cụ", "Biên dịch lại").await?;
        d.until("Vietnamese PDF", |s, _| s.build.job.is_none())
            .await?;
        let bytes = d.read(|s, _| s.preview.data.clone())?;
        let text: String = pdf::render_page(&bytes, 0, 900, false)?
            .glyphs
            .into_iter()
            .map(|g| g.value)
            .nfc()
            .filter(|c| !c.is_whitespace())
            .collect();
        ensure!(
            text.matches("ĐườngvềHuế").count() == 2,
            "NFC and NFD accents in the resulting PDF"
        );
        let main = sandbox()?.join("projects/sample/main.tex");
        ensure!(
            fs::read_to_string(&main)? == expected,
            "Source must remain byte-for-byte unchanged"
        );
        d.until("PDF raster", |s, _| s.preview.has_raster()).await?;
        d.shot("language-project")?;
        // The last toolbar control must still be reachable with translated
        // labels at the default panel width.
        let history_x =
            d.cx.update(|w, _| f32::from(w.viewport_size().width) - 2. * FRAME_GAP - 26.)?;
        let history_y = menus::height() + 2. * FRAME_GAP + 24.;
        d.click(history_x, history_y).await?;
        ensure!(
            d.read(|s, _| s.history_popover())?,
            "History is visible on the Vietnamese PDF toolbar"
        );
        d.click(history_x, history_y).await?;
        ensure!(d.read(|s, _| !s.history_popover())?, "Dismiss PDF history");
        Self::exercise_live(d).await?;

        // Legacy T1 is intentionally incompatible. The author still gets the
        // new PDF and can export it without Prism rewriting the preamble.
        let legacy = "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\\begin{document}\nTest Tiếng Việt. Thu\u{031b}\n\\end{document}\n";
        d.change(|s, w, cx| s.replace(0..expected.len(), legacy.into(), Some(0..0), w, cx))?;
        d.frame().await?;
        d.menu("Công cụ", "Biên dịch lại").await?;
        d.until("PDF with warnings", |s, _| s.build.job.is_none())
            .await?;
        ensure!(
            d.read(|s, _| s.can_export_final()
                && *s.preview.data != *bytes
                && s.build.report.as_ref().is_some_and(|r| {
                    ["U+1EBF", "U+1EC7", "U+031B"].iter().all(|code| {
                        r.issues
                            .iter()
                            .filter(|i| i.severity == "warning" && i.message.contains(code))
                            .count()
                            == 1
                    })
                }))?,
            "Missing glyphs must be warnings and publish the new PDF"
        );
        ensure!(
            fs::read_to_string(main)? == legacy,
            "An existing project must not be automatically modified"
        );
        d.until("new PDF raster with warning", |s, _| s.preview.has_raster())
            .await?;
        d.shot("language-legacy")?;
        let (x, y) = d.change(|s, w, _| {
            (
                f32::from(w.viewport_size().width) - s.right_width(w) / 2.,
                menus::height() + 2. * FRAME_GAP + 64.,
            )
        })?;
        d.click(x, y).await?;
        ensure!(
            d.read(|s, _| s.panel == Panel::Log)?,
            "Warning opens the problem and instructions"
        );
        d.frame().await?;
        d.shot("language-warnings")?;
        for &language in Language::ALL.iter().rev() {
            d.change(|s, _, cx| {
                s.settings.language = language;
                s.save_settings(cx);
            })?;
            d.frame().await?;
            let code = language.code;
            // Follow the same extension-aware lookup as the component's t! macro.
            let active = gpui_component::locale();
            ensure!(&*active == code, "GPUI language {code}");
            let (notice, show_usage) = super::super::compose::chat_error(
                &crate::storage::Provider::ChatGPT,
                crate::agent::PLAN_LIMIT,
            );
            ensure!(
                show_usage && notice.contains(tr!("chat.usage")),
                "Usage action in {code}"
            );
            for (key, expected) in crate::_rust_i18n_backend()
                .messages_for_locale(code)
                .unwrap()
            {
                if let Some(key) = key.strip_prefix("gpui_component.") {
                    let actual = gpui_component::_rust_i18n_translate(&active, key);
                    ensure!(
                        expected == actual,
                        "GPUI component {key} in {code}: {actual}"
                    );
                }
            }
            ensure!(
                d.read(
                    |s, cx| s.store.get::<Settings>("preferences").language == language
                        && *cx.global::<Language>() == language
                        && editor.read(cx).text().to_string() == legacy
                        && s.chat.draft(cx) == draft
                )?,
                "Content and preferences in {code}"
            );
            ensure!(
                Command::Compile.label()
                    == crate::i18n::text_in(code, Command::Compile.label_key()),
                "Command menu in {code}"
            );
            for &command in Command::ALL {
                let english = crate::i18n::text_in("en", command.label_key());
                for query in [english, command.label()] {
                    ensure!(
                        command.matches(&crate::i18n::search_key(query)),
                        "Command search in {code}: {query}"
                    );
                }
            }
            for template in &crate::project::REGISTRY.templates {
                ensure!(
                    template.matches(template.labels().0) && template.matches(template.labels().1),
                    "Template search in {code}: {}",
                    template.id
                );
            }
            let article = crate::project::REGISTRY
                .templates
                .iter()
                .find(|t| t.id == "paper-standard")
                .unwrap();
            ensure!(
                article.matches("research paper") && article.matches("academic paper"),
                "English template search in {code}"
            );
            #[cfg(target_os = "macos")]
            if menus::height() == 0. {
                menus::check_appkit()?;
            }
            d.shot(&format!("language-problems-{code}"))?;
            if code == "fi" {
                let saved = d.change(|s, w, cx| {
                    let saved = s.settings.sidebar;
                    s.settings.sidebar = 200. / f32::from(w.viewport_size().width);
                    cx.notify();
                    saved
                })?;
                d.frame().await?;
                d.shot("language-narrow")?;
                d.click(77., 70. + menus::height()).await?;
                ensure!(d.read(|s, _| s.side == Side::Chats)?, "Compact Chats tab");
                d.click(25., 70. + menus::height()).await?;
                ensure!(d.read(|s, _| s.side == Side::Files)?, "Compact Files tab");
                d.change(|s, _, cx| {
                    s.settings.sidebar = saved;
                    cx.notify();
                })?;
                d.frame().await?;
            }
        }
        ensure!(Command::Compile.label() == "Recompile");
        d.change(|s, _, cx| {
            s.settings.language = Language::ALL
                .iter()
                .copied()
                .find(|l| l.code == "vi")
                .unwrap();
            s.save_settings(cx);
        })?;
        Ok(())
    }
}
