use super::*;
use crate::exercise::Driver;

impl Picker {
    pub(super) fn prepare_scene(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let name = scene();
        if matches!(
            name.as_str(),
            "recent" | "picker-dark" | "picker-small" | "picker-wide"
        ) {
            self.recent = [
                "Research Paper",
                "Literature Review",
                "Thesis",
                "Technical Report",
                "Curriculum Vitae",
            ]
            .map(|name| PathBuf::from("~/Documents/Prism").join(name))
            .to_vec();
        }
        if matches!(
            name.as_str(),
            "picker-dark" | "gallery-dark" | "preview-dark" | "blank"
        ) {
            self.settings.theme = "Dark".into();
            Palette::for_theme("Dark", w).apply(w, cx);
        }
        match name.as_str() {
            "new" | "gallery" | "gallery-small" | "gallery-wide" | "gallery-dark" => {
                self.step = Step::Gallery
            }
            "open" => self.step = Step::Open,
            "preview" | "details" | "preview-small" | "preview-dark" => {
                cx.on_next_frame(w, |s, w, cx| s.begin_setup(TEMPLATES.first(), w, cx));
            }
            "blank" => cx.on_next_frame(w, |s, w, cx| s.begin_setup(None, w, cx)),
            _ => {}
        }
    }
    pub(super) async fn expect_size(
        d: &mut crate::exercise::Driver<'_, Self>,
        (width, height): (f32, f32),
    ) -> anyhow::Result<()> {
        // macOS schedules content size changes on the foreground executor.
        let expected = size(px(width), px(height + crate::menus::height()));
        for _ in 0..40 {
            d.frame().await?;
            if d.cx.update(|w, _| w.viewport_size())? == expected {
                return Ok(());
            }
        }
        anyhow::bail!(
            "Picker size {:?}, expected {expected:?}",
            d.cx.update(|w, _| w.viewport_size())?
        )
    }

    async fn resize_picker(d: &mut Driver<'_, Self>, dimensions: (f32, f32)) -> anyhow::Result<()> {
        let (width, height) = dimensions;
        d.cx.update(|w, _| w.resize(size(px(width), px(height + crate::menus::height()))))?;
        Self::expect_size(d, dimensions).await
    }

    async fn exercise_navigation(d: &mut Driver<'_, Self>) -> anyhow::Result<()> {
        use anyhow::ensure;
        let top = crate::menus::height();
        Self::resize_picker(d, MIN_SIZE).await?;
        d.shot("picker-small")?;
        d.click(77., 230. + top).await?;
        ensure!(d.read(|s, _| s.step == Step::Open)?, "Open sidebar");
        Self::expect_size(d, MIN_SIZE).await?;
        d.click(75., 184. + top).await?;
        ensure!(d.read(|s, _| s.step == Step::Gallery)?, "New sidebar");
        d.shot("gallery-small")?;
        // The last category wraps onto a second line at the minimum size.
        d.click(440., 152. + top).await?;
        ensure!(
            d.read(|s, _| s.category == Some("template.vietnamese"))?,
            "Category filter"
        );
        d.click(292., 260. + top).await?;
        d.until("Vietnamese report in filtered results", |s, _| {
            s.setup.as_ref().is_some_and(|v| {
                v.preview.is_some() && v.template.is_some_and(|t| t.id == "vietnamese-report")
            })
        })
        .await?;
        d.shot("preview-small")?;
        Self::resize_picker(d, (1440., 900.)).await?;
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| s.setup.is_none()
                && s.step == Step::Gallery
                && s.category == Some("template.vietnamese"))?,
            "Return to the filtered gallery after resizing"
        );
        d.click(317., 125. + top).await?;
        ensure!(d.read(|s, _| s.category.is_none())?, "Show all templates");
        d.shot("gallery-wide")?;
        d.key("escape").await?;
        Self::expect_size(d, (1440., 900.)).await?;
        d.shot("picker-wide")?;
        Self::resize_picker(d, DEFAULT_SIZE).await?;
        eprintln!(
            "✓ Resize Home, Open and New, filter templates, preserve selection after preview"
        );
        Ok(())
    }

    fn check_brand(d: &mut Driver<'_, Self>, dark: bool) -> anyhow::Result<()> {
        let (scale, image, bg) = d.cx.update(|w, _| {
            let p = Palette::for_theme(if dark { "Dark" } else { "Light" }, w);
            (w.scale_factor(), w.render_to_image(), p.code.to_rgb())
        })?;
        let image = image?;
        let at = |x: f32, y: f32| {
            image
                .get_pixel(
                    (x * scale).round() as u32,
                    ((y + crate::menus::height()) * scale).round() as u32,
                )
                .0
        };
        anyhow::ensure!(
            at(1120., 60.)[..3] == [bg.r, bg.g, bg.b].map(|v| (v * 255.).round() as u8),
            "Picker theme"
        );
        anyhow::ensure!(
            (52..88).any(|y| (24..58).any(|x| {
                let [r, g, b, _] = at(x as f32, y as f32);
                r > 220 && g < 145 && b < 146
            })),
            "Prism app symbol"
        );
        Ok(())
    }

    pub(super) async fn exercise(d: &mut Driver<'_, Self>) -> anyhow::Result<()> {
        use crate::workspace::settings;
        use anyhow::{Context as _, ensure};
        Self::expect_size(d, DEFAULT_SIZE).await?;
        let top = crate::menus::height();
        d.until("All preview thumbnails", |s, _| {
            s.thumbnails.len() == TEMPLATES.len() && s.thumbnails.iter().all(Option::is_some)
        })
        .await?;
        d.frame().await?;
        d.shot("picker-empty")?;
        d.change(|s, _, cx| {
            s.recent = (0..10)
                .map(|i| s.folder.join(format!("Project {i}")))
                .collect();
            cx.notify()
        })?;
        d.frame().await?;
        d.shot("picker-recent")?;
        Self::exercise_navigation(d).await?;
        d.click(970., 432. + top).await?;
        d.type_text("Project 7").await?;
        ensure!(
            d.read(|s, cx| s.recent_query.read(cx).value() == "Project 7")?,
            "Recent search"
        );
        d.click(1128., 502. + top).await?;
        ensure!(
            d.read(|s, _| s.recent.len() == 9
                && !s.recent.contains(&s.folder.join("Project 7"))
                && s.error.is_none())?,
            "Remove filtered recent without opening it"
        );
        d.change(|s, w, cx| s.recent_query.update(cx, |q, cx| q.set_value("", w, cx)))?;
        d.frame().await?;
        for count in (0..9).rev() {
            d.click(1128., 502. + top).await?;
            ensure!(
                d.read(|s, _| s.recent.len() == count)?,
                "Removing recent project"
            );
        }
        Self::expect_size(d, DEFAULT_SIZE).await?;
        d.click(514., 242. + top).await?;
        d.until("Home preview", |s, _| {
            s.setup.as_ref().is_some_and(|v| v.preview.is_some())
        })
        .await?;
        d.key("right").await?;
        ensure!(
            d.read(|s, _| s.setup.as_ref().is_some_and(|v| v.page == 1))?,
            "Next preview page"
        );
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| s.step == Step::Home && s.setup.is_none())?,
            "Dismiss to Home"
        );
        eprintln!("✓ Home → filter recent projects → remove → preview → Home");
        if top > 0. {
            d.key("f10").await?;
            d.shot("picker-menu")?;
            d.key("up").await?;
            d.key("up").await?;
            d.shot("picker-settings")?;
            d.key("enter").await?;
        } else {
            d.key(crate::runtime::shortcut_static("cmd-,", "ctrl-,"))
                .await?;
        }
        d.until("Settings from the project chooser", |_, cx| {
            settings::current(cx).is_some() && cx.windows().len() == 2
        })
        .await?;
        let (handle, view) = d.read(|_, cx| settings::current(cx))?.unwrap();
        let mut settings_cx = handle
            .update(&mut *d.cx, |_, w, cx| w.to_async(cx))
            .context("create settings GUI test context")?;
        let mut prefs = crate::exercise::Driver::new(view, &mut settings_cx);
        prefs.frame().await?;
        ensure!(
            prefs
                .cx
                .update(|w, _| w.is_minimizable() && w.is_resizable())?,
            "Settings should be a resizable and minimizable window"
        );
        if top > 0. {
            prefs.key("f10").await?;
            prefs.key("right").await?;
            prefs.shot("settings-menu")?;
            prefs.key("escape").await?;
            ensure!(
                d.read(|_, cx| settings::current(cx).is_some())?,
                "Escape keeps Settings open"
            );
            ensure!(
                !prefs
                    .cx
                    .update(|w, cx| w.is_action_available(&crate::menus::Compile, cx))?,
                "No build commands in Settings"
            );
        }
        prefs.setting("Interface theme").await?;
        prefs.key("escape").await?;
        ensure!(
            d.read(|_, cx| settings::current(cx).is_some())?,
            "Escape should close the theme menu before closing the window"
        );
        prefs.setting("Interface theme").await?;
        prefs.key("down").await?;
        prefs.key("enter").await?;
        d.until("Apply Dark theme to the project chooser", |s, _| {
            s.settings.theme == "Dark"
        })
        .await?;
        d.frame().await?;
        Self::check_brand(d, true)?;
        d.shot("picker-dark")?;
        prefs.shot("settings-dark")?;
        prefs.setting("Interface theme").await?;
        prefs.key("up").await?;
        prefs.key("enter").await?;
        d.until("Apply Light theme to the project chooser", |s, _| {
            s.settings.theme == "Light"
        })
        .await?;
        d.frame().await?;
        Self::check_brand(d, false)?;
        d.shot("picker")?;
        prefs.dispatch_key(crate::runtime::shortcut_static("cmd-w", "ctrl-w"))?;
        d.until("Return to the project chooser", |s, cx| {
            s.step == Step::Home && settings::current(cx).is_none() && cx.windows().len() == 1
        })
        .await?;
        ensure!(
            !d.cx
                .update(|w, cx| w.is_action_available(&crate::menus::Compile, cx))?,
            "Compile in project picker"
        );
        eprintln!("✓ Settings from picker → theme menu → dark and light → close");
        if top > 0. {
            d.key("f10").await?;
            d.key("down").await?;
            d.key("down").await?;
            d.key("enter").await?;
        } else {
            d.menu("File", "New Project…").await?;
        }

        ensure!(
            d.read(|s, _| s.step == Step::Gallery)?,
            "New Project opens gallery"
        );
        Self::expect_size(d, DEFAULT_SIZE).await?;
        Self::exercise_import(d).await?;
        d.click(340., 235. + top).await?;
        ensure!(
            d.read(|s, _| s.setup.as_ref().is_some_and(|v| v.template.is_none()))?,
            "Independent blank document"
        );
        d.shot("picker-blank")?;
        d.change(|s, w, cx| {
            s.setup
                .as_ref()
                .unwrap()
                .name
                .update(cx, |name, cx| name.set_value("../outside", w, cx))
        })?;
        d.frame().await?;
        d.click(598., 634. + top).await?;
        ensure!(
            d.read(|s, _| s.setup.is_some() && s.error.is_some())?,
            "Invalid project name keeps the form open"
        );
        d.key("escape").await?;
        d.click(1080., 128. + top).await?;
        ensure!(d.read(|s, _| s.step == Step::Gallery)?, "More templates");
        d.shot("gallery")?;
        d.key(crate::runtime::shortcut_static("cmd-k", "ctrl-k"))
            .await?;
        d.type_text("xyznotfound").await?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, cx| s.gallery_results(cx).is_empty() && s.setup.is_none())?,
            "Empty template results"
        );
        d.key("escape").await?;
        d.key(crate::runtime::shortcut_static("cmd-k", "ctrl-k"))
            .await?;
        d.type_text("natbib").await?;
        ensure!(
            d.read(|s, cx| s.query.read(cx).value() == "natbib")?,
            "Template search"
        );
        d.key("enter").await?;
        d.until("Research paper preview", |s, _| {
            s.setup.as_ref().is_some_and(|v| {
                v.preview.is_some() && v.template.is_some_and(|t| t.id == "research-article")
            })
        })
        .await?;
        d.change(|s, w, cx| {
            s.setup
                .as_ref()
                .unwrap()
                .name
                .update(cx, |n, cx| n.set_value("sample", w, cx))
        })?;
        d.frame().await?;
        d.shot("picker-create")?;
        d.down(940., 728. + top, MouseButton::Left, 1).await?;
        d.up(940., 728. + top, MouseButton::Left, 1)?;
        let root = crate::exercise::sandbox()?.join("projects/sample");
        ensure!(
            root.join("main.tex").is_file() && root.join("references.bib").is_file(),
            "Create complete template"
        );
        eprintln!("✓ Home → blank document → New → search → preview and create");
        Ok(())
    }
}
