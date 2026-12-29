//! Use the exact image in the outgoing message for the crop preview.
//! Preparing a transcription changes the request on that pin, never its count.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::conversation::Transcription;

pub(super) struct PreviewImage {
    index: usize,
    image: Arc<Image>,
    large: bool,
}

fn preview(url: &str) -> Result<Arc<Image>> {
    let (mime, data) = url.split_once(',').context(tr!("transcribe.invalid"))?;
    let format = match mime {
        "data:image/png;base64" => ImageFormat::Png,
        "data:image/jpeg;base64" => ImageFormat::Jpeg,
        _ => anyhow::bail!("{}", tr!("transcribe.choose")),
    };
    Ok(Arc::new(Image::from_bytes(format, STANDARD.decode(data)?)))
}

impl Chat {
    pub(super) fn preview_image(&mut self, index: usize) {
        self.image = self
            .pins
            .get(index)
            .and_then(|pin| preview(pin.image.as_deref()?).ok())
            .map(|image| PreviewImage {
                index,
                image,
                large: false,
            });
    }

    pub(super) fn removed_image(&mut self, index: usize) {
        let Some(active) = &mut self.image else {
            return;
        };
        if active.index == index {
            self.image = None;
            if let Some(i) = self.pins.iter().rposition(|p| p.image.is_some()) {
                self.preview_image(i);
            }
        } else if active.index > index {
            active.index -= 1;
        }
    }

    pub(in crate::workspace) fn transcribing(&self) -> bool {
        self.pins.iter().any(|p| p.transcription.is_some())
    }
}

impl Workspace {
    fn transcribe_image(&mut self, target: Transcription, w: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = &self.chat.image else {
            return;
        };
        let i = active.index;
        if self.can_prepare(w, cx) && self.chat.pins.get(i).is_some_and(|pin| pin.image.is_some()) {
            self.chat.pins[i].text = "Selected image for transcription.".into();
            self.chat.pins[i].transcription = Some(target);
            self.prepare_pin(i, target.prompt(), w, cx);
        }
    }

    fn replace_image(&mut self, old: Arc<Image>, path: PathBuf, cx: &mut Context<Self>) {
        let generation = self.chat.pin_generation;
        self.chat.pending_pins += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let label = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    Attachment::image(label, &crate::reader::bytes(&path)?)
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                if generation != s.chat.pin_generation {
                    return;
                }
                s.chat.pending_pins -= 1;
                cx.notify();
                let Some(current) = s
                    .chat
                    .image
                    .as_ref()
                    .filter(|a| Arc::ptr_eq(&a.image, &old))
                else {
                    return;
                };
                let i = current.index;
                let mut pin = match result {
                    Ok(pin) => pin,
                    Err(e) => return s.error(e, cx),
                };
                let other: usize = s
                    .chat
                    .pins
                    .iter()
                    .enumerate()
                    .filter(|(n, _)| *n != i)
                    .map(|(_, p)| p.image_bytes())
                    .sum();
                if other + pin.image_bytes() > crate::reader::MAX_IMAGES {
                    return s.msg(tr!("transcribe.size"), true, cx);
                }
                let Some(previous) = s.chat.pins.get_mut(i) else {
                    return;
                };
                pin.instruction = previous.instruction.take();
                pin.transcription = previous.transcription;
                pin.text = std::mem::take(&mut previous.text);
                *previous = pin;
                s.chat.preview_image(i);
            });
        })
        .detach();
    }

    pub(super) fn image_card(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let active = self.chat.image.as_ref()?;
        let pin = self.chat.pins.get(active.index)?;
        let image = active.image.clone();
        let prepared = pin.transcription;
        let available = f32::from(self.chat.layout.available.get().size.height);
        let height = if active.large {
            (available - 300.).clamp(96., 360.)
        } else {
            88.
        };
        let actions = row()
            .gap(px(4.))
            .flex_wrap()
            .w_full()
            .when(prepared.is_none(), |row| {
                row.children(
                    [
                        (
                            Transcription::Table,
                            "image-to-table",
                            "grid-2x2",
                            tr!("transcribe.table"),
                        ),
                        (
                            Transcription::Equation,
                            "image-to-equation",
                            "sigma",
                            tr!("transcribe.equation"),
                        ),
                    ]
                    .into_iter()
                    .map(|(target, id, glyph, title)| {
                        button(id)
                            .px(px(9.))
                            .h(px(26.))
                            .bg(p.hover)
                            .child(icon(glyph, 14.))
                            .child(label(title, 12., 16.))
                            .on_click(
                                cx.listener(move |s, _, w, cx| s.transcribe_image(target, w, cx)),
                            )
                    }),
                )
            })
            .when_some(prepared, |row, target| {
                let name = match target {
                    Transcription::Table => tr!("transcribe.table_pin"),
                    Transcription::Equation => tr!("transcribe.equation_pin"),
                };
                row.child(label(name, 12., 16.).text_color(p.muted))
            })
            .child(spacer())
            .child(
                button("replace-image")
                    .px(px(8.))
                    .h(px(26.))
                    .child(label(tr!("common.replace"), 12., 16.))
                    .on_click(cx.listener(move |_, _, w, cx| {
                        let old = image.clone();
                        paths(false, false, w, cx, move |s, mut files, _, cx| {
                            if let Some(file) = files.pop() {
                                s.replace_image(old, file, cx)
                            }
                        });
                    })),
            );
        #[cfg(feature = "visual-tests")]
        let actions = actions.on_children_prepainted({
            let layout = self.chat.layout.clone();
            move |bounds, _, _| {
                if prepared.is_none() {
                    layout.table.set(bounds[0].center());
                    layout.equation.set(bounds[1].center());
                }
            }
        });
        Some(
            col()
                .px(px(12.))
                .pt(px(8.))
                .w_full()
                .gap(px(5.))
                .flex_shrink_0()
                .child(
                    div()
                        .id("inspect-image")
                        .relative()
                        .flex()
                        .justify_center()
                        .items_center()
                        .w_full()
                        .h(px(height))
                        .flex_shrink_0()
                        .rounded(px(7.))
                        .overflow_hidden()
                        .border_1()
                        .border_color(p.border)
                        .bg(white())
                        .cursor_pointer()
                        .tooltip(tip(tr!("transcribe.resize")))
                        .child(
                            img(active.image.clone())
                                .h(px(height - 2.))
                                .max_h(px(height - 2.))
                                .min_w_0()
                                .max_w_full()
                                .object_fit(ObjectFit::Contain),
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(a) = &mut s.chat.image {
                                a.large = !a.large;
                                cx.notify()
                            }
                        })),
                )
                .child(actions),
        )
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_table_image(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let source = d.read(|s, _| s.root.join("main.tex"))?;
        let original = fs::read(&source)?;
        d.change(|s, w, cx| s.chat.set("Use booktabs.".into(), w, cx))?;
        d.frame().await?;
        let at = d.read(|s, _| s.chat.layout.table.get())?;
        d.click(at.x.into(), at.y.into()).await?;
        d.until("Table transcription draft", |s, _| {
            s.chat.mode == ChatMode::Maximum && !s.chat.animating()
        })
        .await?;
        ensure!(
            d.read(|s, cx| s.chat.transcribing()
                && s.chat.pins.len() == 1
                && s.chat.pins[0]
                    .image
                    .as_deref()
                    .is_some_and(|url| url.starts_with("data:image/png;base64,"))
                && s.chat.draft(cx)
                    == format!("{}\n\nUse booktabs.", Transcription::Table.prompt())
                && s.chat.request_permission() == conversation::PermissionMode::ReadOnly
                && !s.chat.busy()
                && s.chat.current.messages.is_empty())?,
            "Inspect one image and existing draft"
        );
        let image = d.read(|s, _| s.chat.image.as_ref().unwrap().image.clone())?;
        let pixels = image::load_from_memory(image.bytes())?.into_luma8();
        ensure!(
            pixels.as_raw().iter().filter(|v| **v < 110).count() > 50,
            "Crop is missing the selected text"
        );
        d.shot("image-to-table")?;
        d.click(525., 610.).await?;
        ensure!(
            d.read(|s, _| s.chat.image.as_ref().unwrap().large)?,
            "Enlarge the crop"
        );
        d.shot("image-enlarged")?;
        d.change(|s, w, cx| {
            s.chat.input.update(cx, |f, cx| f.focus(w, cx));
        })?;
        d.type_text(" please").await?;
        let new = crate::exercise::sandbox()?.join("replacement.png");
        let bytes = crate::pdf::crop_png(
            &image::RgbaImage::from_pixel(36, 18, image::Rgba([30, 40, 50, 255])),
            crate::pdf::Region::between((0., 0.), (26., 12.)),
        )?;
        fs::write(&new, &bytes)?;
        d.change(|s, _, cx| {
            s.replace_image(s.chat.image.as_ref().unwrap().image.clone(), new, cx)
        })?;
        d.until("Replace attached image", |s, _| s.chat.pending_pins == 0)
            .await?;
        ensure!(
            d.read(|s, cx| s.chat.pins.len() == 1
                && s.chat.pins[0].label == "replacement.png"
                && s.chat.image.as_ref().unwrap().image.bytes() == bytes.as_slice()
                && s.chat.draft(cx).ends_with("Use booktabs. please")
                && s.chat.transcribing())?,
            "Keep prompt on replacement"
        );
        d.change(|s, w, cx| {
            s.remove_pin(0, w, cx);
            s.toggle_capture(w, cx);
        })?;
        d.key("escape").await?;
        ensure!(
            d.read(|s, cx| s.chat.pins.is_empty()
                && !s.preview.capture
                && s.chat.draft(cx) == "Use booktabs. please")?
                && fs::read(&source)? == original,
            "Remove and cancel preserve the draft and source"
        );
        eprintln!("✓ Captured table → edit instruction → replace, remove and cancel");
        Self::exercise_equation_image(d).await
    }

    async fn exercise_equation_image(d: &mut crate::exercise::Driver<'_, Self>) -> Result<()> {
        let dir = crate::exercise::sandbox()?.join("formula");
        let crop =
            d.cx.background_spawn(async move {
                fs::create_dir_all(&dir)?;
                fs::write(
                    dir.join("sample.tex"),
                    include_str!("../../../tests/tex-resources/aligned.tex"),
                )?;
                let (tx, _rx) = async_channel::unbounded();
                let build = crate::compiler::compile(
                    &dir,
                    "sample.tex",
                    &false.into(),
                    &tx,
                    Default::default(),
                )?;
                crate::pdf::capture_page(
                    &build.data,
                    0,
                    crate::pdf::Region::between((220., 107.), (395., 200.)),
                )
            })
            .await?;
        let pixels = image::load_from_memory(&crop)?.into_luma8();
        ensure!(
            pixels.as_raw().iter().filter(|v| **v < 110).count() > 50,
            "Missing equation"
        );
        d.change(|s, w, cx| {
            s.chat.set("Use amsmath.".into(), w, cx);
            s.pin_image("Formula".into(), crop, cx);
            s.chat.permission_mode = conversation::PermissionMode::FullAccess;
        })?;
        d.frame().await?;
        let at = d.read(|s, _| s.chat.layout.equation.get())?;
        d.click(at.x.into(), at.y.into()).await?;
        d.frame().await?;
        ensure!(
            d.read(|s, cx| s.chat.pins.len() == 1
                && s.chat.pins[0].transcription == Some(Transcription::Equation)
                && s.chat.draft(cx).contains("uncertain symbols")
                && s.chat.draft(cx).ends_with("Use amsmath.")
                && !s.chat.busy()
                && s.chat.current.messages.is_empty()
                && s.chat.request_permission() == conversation::PermissionMode::ReadOnly)?,
            "Prepare equation transcription without sending"
        );
        d.shot("image-to-equation")?;
        d.type_text(" please").await?;
        d.change(|s, w, cx| {
            s.remove_pin(0, w, cx);
            s.chat.permission_mode = conversation::PermissionMode::AskForApproval;
        })?;
        ensure!(
            d.read(|s, cx| s.chat.draft(cx) == "Use amsmath. please")?,
            "Keep the author's instruction"
        );
        eprintln!("✓ Editable aligned equation request with a real PDF crop");
        Ok(())
    }
}
