use super::*;
use crate::exercise::Driver;

impl Workspace {
    pub(in crate::workspace) fn check_chat_border(d: &mut Driver<'_, Self>) -> Result<()> {
        let (mode, frame, input) = d.read(|s, _| {
            let layout = &s.chat.layout;
            (s.chat.mode, layout.frame.get(), layout.input.get())
        })?;
        let (scale, image) =
            d.cx.update(|w, _| (w.scale_factor(), w.render_to_image()))?;
        let image = image?;
        let device = |p: Pixels| (f32::from(p) * scale).round() as u32;
        let left = device(frame.left());
        let right = device(frame.right()) - 1;
        let bottom = device(frame.bottom()) - 1;
        let top = device(frame.top());
        let y = device(input.top());
        let mid = device(input.center().x);
        let side = y + device(px(20.));
        let inside = image.get_pixel(mid, y + 3);
        let stroke = image.get_pixel(mid, bottom);
        let outside = image.get_pixel(left - 3, side);
        ensure!(
            stroke != inside && stroke != outside && inside != outside,
            "Chat border, input and editor should be distinct"
        );
        // Sample straight edges away from glyphs, controls and rounded corners.
        for (u, v) in [
            (mid, top),
            (left, side),
            (right, side),
            (left, top + device(px(20.))),
        ] {
            ensure!(
                image.get_pixel(u, v) == stroke,
                "Inconsistent {mode:?} chat border at {u},{v}"
            );
        }
        ensure!(
            image.get_pixel(left + 1, side) == inside
                && image.get_pixel(right - 1, side) == inside
                && image.get_pixel(mid, bottom - 1) == inside
                && image.get_pixel(mid, top + 1) == image.get_pixel(mid, top + 3),
            "Chat border should be one physical pixel wide"
        );
        if mode != ChatMode::Minimal {
            let above = image.get_pixel(mid, y - 1);
            ensure!(
                above != inside
                    && above == image.get_pixel(mid, y - 3)
                    && image.get_pixel(mid, y) == inside,
                "Use a change of fill at the chat boundary"
            );
        }
        Ok(())
    }

    async fn check_dock(
        d: &mut Driver<'_, Self>,
        mode: ChatMode,
        baseline: [Bounds<Pixels>; 3],
    ) -> Result<()> {
        let tolerance = d.cx.update(|w, _| hairline(w))?;
        for _ in 0..30 {
            d.frame().await?;
            let (animating, controls, frame, area, input) = d.read(|s, _| {
                let layout = &s.chat.layout;
                (
                    s.chat.animating(),
                    layout.controls.get(),
                    layout.frame.get(),
                    layout.available.get(),
                    layout.input.get(),
                )
            })?;
            for (i, (a, b)) in baseline.iter().zip(controls).enumerate() {
                let expands = mode == ChatMode::Maximum && area.size.width > px(MAX_CHAT_WIDTH);
                ensure!(
                    a.size.width > px(0.)
                        && (expands || {
                            (a.left() - b.left()).abs() <= tolerance
                                && (a.right() - b.right()).abs() <= tolerance
                        })
                        && (a.top() - b.top()).abs() <= tolerance
                        && (a.bottom() - b.bottom()).abs() <= tolerance,
                    "{mode:?} moved control {i} from {a:?} to {b:?}"
                );
            }
            let expected_width = if mode == ChatMode::Maximum {
                area.size.width
            } else {
                area.size.width.min(px(MAX_CHAT_WIDTH))
            };
            let expected_left = area.center().x - expected_width / 2.;
            ensure!(
                (frame.left() - expected_left).abs() <= tolerance
                    && (frame.size.width - expected_width).abs() <= tolerance
                    && frame.bottom() == area.bottom()
                    && input.bottom() == area.bottom(),
                "Misaligned or over-wide {mode:?} composer {frame:?} in {area:?}"
            );
            if !animating {
                let actual = d.read(|s, _| s.chat.mode)?;
                ensure!(actual == mode, "Expected {mode:?}, got {actual:?}");
                let expected = match mode {
                    ChatMode::Minimal => input.size.height,
                    ChatMode::Regular => (area.size.height * 0.45)
                        .max(input.size.height + px(96.))
                        .min(area.size.height),
                    ChatMode::Maximum => area.size.height,
                };
                ensure!(
                    (frame.size.height - expected).abs() <= tolerance,
                    "{mode:?} height {:?}, expected {expected:?}",
                    frame.size.height
                );
                return Ok(());
            }
        }
        anyhow::bail!("Chat animation never settled")
    }

    pub(in crate::workspace) async fn exercise_composer(d: &mut Driver<'_, Self>) -> Result<()> {
        d.frame().await?;
        let baseline = d.read(|s, _| s.chat.layout.controls.get())?;
        Self::check_dock(d, ChatMode::Maximum, baseline).await?;
        Self::check_chat_border(d)?;
        d.key("escape").await?;
        Self::check_dock(d, ChatMode::Regular, baseline).await?;
        Self::check_chat_border(d)?;
        d.shot("composer-regular")?;
        d.key("escape").await?;
        Self::check_dock(d, ChatMode::Minimal, baseline).await?;

        Self::check_chat_border(d)?;

        // A wrapped line and a pin must affect only the input's intrinsic height.
        let draft = "Please check the next paragraph and the references. ".repeat(4);
        d.change(|s, w, cx| {
            s.pin_text("main.tex".into(), "draft".into(), cx);
            s.chat.set(draft.clone(), w, cx);
        })?;
        d.frame().await?;
        d.frame().await?;
        let multiline = d.read(|s, _| s.chat.layout.controls.get())?;
        ensure!(
            multiline[0].size.height > baseline[0].size.height && multiline[2] == baseline[2],
            "Composer must grow up from the footer"
        );
        let at = multiline[0].center();
        d.click(at.x.into(), at.y.into()).await?;
        Self::check_dock(d, ChatMode::Regular, multiline).await?;
        d.change(|s, _, cx| {
            s.chat
                .input
                .update(cx, |input, cx| input.set_selected_range(2..8, cx));
            s.chat.scroll.set_offset(point(px(0.), px(-48.)));
            cx.notify();
        })?;
        let frame = d.read(|s, _| s.chat.layout.frame.get())?;
        d.click(f32::from(frame.right()) - 22., f32::from(frame.top()) + 20.)
            .await?;
        Self::check_dock(d, ChatMode::Maximum, multiline).await?;
        d.shot("composer-multiline")?;
        let reduced = d.change(|_, _, cx| {
            let reduced = cx.reduce_motion();
            cx.set_reduce_motion(true);
            reduced
        })?;
        d.key("escape").await?;
        ensure!(!d.read(|s, _| s.chat.animating())?, "Reduce Motion");
        Self::check_dock(d, ChatMode::Regular, multiline).await?;
        ensure!(
            d.read(|s, _| (s.chat.scroll.offset().y + px(48.)).abs() <= px(1.))?,
            "Reading position moved after expanding and shrinking history"
        );
        d.key("escape").await?;
        Self::check_dock(d, ChatMode::Minimal, multiline).await?;
        ensure!(
            d.read(|s, cx| s.chat.draft(cx) == draft
                && s.chat.pins.len() == 1
                && s.chat.input.read(cx).selected_range() == (2..8))?,
            "Lost composer state"
        );
        // Exercise the minimum editor width at a fractional display scale.
        let ratio = d.change(|s, w, cx| {
            let ratio = s.settings.editor;
            s.settings.editor = 0.1;
            #[cfg(prism_native_gpui)]
            w.set_content_zoom(1.1, cx);
            cx.notify();
            ratio
        })?;
        for _ in 0..3 {
            d.frame().await?;
        }
        let compact = d.read(|s, _| s.chat.layout.controls.get())?;
        ensure!(
            d.read(|s, _| s.editor_width <= 247.
                && compact[2].right() < s.chat.layout.input.get().right())?,
            "Send button clipped at minimum width"
        );
        Self::check_dock(d, ChatMode::Minimal, compact).await?;
        d.change(|s, w, cx| s.expand_chat(w, cx))?;
        Self::check_dock(d, ChatMode::Maximum, compact).await?;
        d.shot("composer-narrow")?;
        d.key("escape").await?;
        Self::check_dock(d, ChatMode::Regular, compact).await?;
        d.key("escape").await?;
        d.change(|s, w, cx| {
            s.settings.editor = ratio;
            #[cfg(prism_native_gpui)]
            w.set_content_zoom(s.settings.app_zoom, cx);
            cx.set_reduce_motion(reduced);
            s.chat.pins.clear();
            s.chat.set(String::new(), w, cx);
            cx.notify();
        })?;
        for _ in 0..3 {
            d.frame().await?;
        }
        Self::check_dock(d, ChatMode::Minimal, baseline).await?;

        // Simulate a wide full-screen editor and verify the chat stays centered.
        let original_viewport = d.cx.update(|w, _| w.viewport_size())?;
        d.cx.update(|w, _| w.resize(size(px(2200.), original_viewport.height)))?;
        for _ in 0..4 {
            d.frame().await?;
        }
        let wide_baseline = d.read(|s, _| s.chat.layout.controls.get())?;
        let wide_area = d.read(|s, _| s.chat.layout.available.get())?;
        ensure!(
            wide_area.size.width > px(MAX_CHAT_WIDTH),
            "Wide-window test did not exceed the chat width limit"
        );
        Self::check_dock(d, ChatMode::Minimal, wide_baseline).await?;
        d.change(|s, w, cx| s.expand_chat(w, cx))?;
        Self::check_dock(d, ChatMode::Maximum, wide_baseline).await?;
        d.shot("composer-wide-maximum")?;
        d.key("escape").await?;
        Self::check_dock(d, ChatMode::Regular, wide_baseline).await?;
        d.key("escape").await?;
        Self::check_dock(d, ChatMode::Minimal, wide_baseline).await?;
        d.cx.update(|w, _| w.resize(original_viewport))?;
        for _ in 0..3 {
            d.frame().await?;
        }
        Self::check_dock(d, ChatMode::Minimal, baseline).await?;
        eprintln!("✓ Composer width by mode, multiline draft, attachment and Reduce Motion");
        Ok(())
    }
}

impl Workspace {
    pub(in crate::workspace) async fn exercise_document_tools(
        d: &mut Driver<'_, Self>,
        root: &std::path::Path,
    ) -> Result<()> {
        use crate::agent::QuestionKind;
        let source = include_bytes!("../../../tests/documents/text.docx");
        fs::write(root.join("reference.docx"), source)?;
        fs::create_dir_all(root.join("exports"))?;
        let output = root.join("exports/proof.pdf");
        fs::write(&output, b"previous edition")?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.open_tab("reference.docx".into(), w, cx);
        })?;
        d.until("Office preview", |s, _| {
            s.active_tab()
                .is_some_and(|t| t.document.as_ref().is_some_and(|cell| cell.get().is_some()))
        })
        .await?;
        ensure!(
            d.read(|s, _| s.active_tab().is_some_and(|t| t.editor.is_none()
                && t.kind == Kind::Document
                && !t.dirty
                && t.document
                    .as_ref()
                    .and_then(|cell| cell.get())
                    .is_some_and(|m| !m.is_empty() && !m.contains("Preview unavailable"))))?,
            "Read-only Office preview"
        );
        d.shot("document")?;
        d.change(|s, w, cx| {
            s.new_chat(w, cx);
            s.settings.model = "publish".into();
            s.chat.set("@reference.docx".into(), w, cx);
            s.chat.suggest = true;
            s.select_completion(0, w, cx);
        })?;
        d.until("document mention", |s, _| s.chat.pending_pins == 0)
            .await?;
        ensure!(
            d.read(|s, _| s.chat.pins.len() == 1
                && s.chat.pins[0].label == "$reference.docx"
                && !s.chat.pins[0].text.is_empty())?,
            "Office mention not attached"
        );
        d.change(|s, w, cx| {
            s.chat.set("Compile and publish the document".into(), w, cx);
            s.submit_chat(w, cx);
        })?;
        d.until("PDF overwrite prompt", |s, _| {
            s.chat.question.is_some() || !s.chat.busy()
        })
        .await?;
        ensure!(
            d.read(|s, _| s.chat.question.as_ref().is_some_and(|q| q.kind
                == QuestionKind::Overwrite
                && q.text == "exports/proof.pdf"))?,
            "Missing PDF permission prompt"
        );
        ensure!(
            fs::read(&output)? == b"previous edition",
            "PDF changed before approval"
        );
        d.until("overwrite layout", |s, _| !s.chat.animating())
            .await?;
        d.frame().await?;
        d.shot("overwrite")?;
        let answer = d.read(|s, _| s.chat.layout.answer.get())?;
        d.click(answer.x.into(), answer.y.into()).await?;
        d.until("PDF export and readback", |s, _| !s.chat.busy())
            .await?;
        ensure!(
            d.read(|s, _| s.chat.error.is_empty()
                && s.chat
                    .current
                    .messages
                    .iter()
                    .any(|m| m.text.starts_with("Read  exports/proof.pdf")
                        && m.detail.contains("Page 1 of ")))?,
            "Failed to read PDF after export"
        );
        ensure!(
            fs::read(&output)? == fs::read(root.join("main.pdf"))?,
            "Export differs from build"
        );
        ensure!(
            fs::read(root.join("reference.docx"))? == source,
            "Original Office document changed"
        );
        d.change(|s, w, cx| {
            s.settings.model = "fixture".into();
            s.new_chat(w, cx);
            s.collapse_chat(w, cx);
            s.open_tab("main.tex".into(), w, cx);
        })?;
        eprintln!(
            "✓ Office tab → @ mention → native build → diagnostics → overwrite prompt → PDF round trip"
        );
        Ok(())
    }
}
