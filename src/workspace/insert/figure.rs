use super::*;
mod model;
use model::{Asset, ContextInfo, supported};

pub(super) fn project_thumbnail(root: &Path, main: &str, path: &str) -> Result<Arc<Image>> {
    let dir = Path::new(main).parent().unwrap_or(Path::new(""));
    let rel = project::source_reference(dir, path).context("Image outside the project")?;
    let file = project::project_path(root, rel.to_str().context("Invalid image name")?)?;
    Ok(Asset::open(root, &file, main)?.preview)
}

pub(super) struct Figure {
    info: ContextInfo,
    width: Entity<InputState>,
    place: Entity<InputState>,
    caption: Entity<InputState>,
    label: Entity<InputState>,
    asset: Option<Asset>,
    pending: bool,
    request: u64,
    error: Option<String>,
}

impl Figure {
    pub(super) fn release(&mut self, cx: &mut App) {
        if let Some(asset) = self.asset.take() {
            asset.preview.remove_asset(cx);
        }
    }

    fn latex(&self, info: &ContextInfo, cx: &App) -> Result<String> {
        let asset = self
            .asset
            .as_ref()
            .context("Select an image to preview the LaTeX.")?;
        info.source(
            &asset.rel,
            &value(&self.width, cx),
            &value(&self.place, cx),
            &value(&self.caption, cx),
            &value(&self.label, cx),
        )
    }

    pub(super) fn source(&self, cx: &App) -> Result<String> {
        self.latex(&self.info, cx)
    }

    pub(super) fn commit(&self, workspace: &Workspace, source: &str, cx: &App) -> Result<()> {
        let current = workspace.figure_info();
        ensure!(
            self.info.main == current.main && self.latex(&current, cx)? == source,
            "The figure preview changed. Review it and try again."
        );
        self.asset
            .as_ref()
            .context("Choose an image first.")?
            .commit(&workspace.root)
    }

    pub(super) fn render(&self, files: &[Entry], p: Palette, cx: &mut Context<Workspace>) -> Div {
        let output = self.info.output_pdf();
        let mut found = false;
        let mut choices = col()
            .id("project-graphics")
            .h(px(130.))
            .overflow_y_scroll()
            .gap(px(4.));
        for (idx, file) in files.iter().enumerate().filter(|(_, item)| {
            item.kind != Kind::Folder
                && !item.rel.eq_ignore_ascii_case(&output)
                && supported(Path::new(&item.rel))
        }) {
            found = true;
            let rel = file.rel.clone();
            choices = choices.child(
                menu_item(("project-image", idx), "image", rel.clone(), p)
                    .flex_shrink_0()
                    .tooltip(rel.clone())
                    .when(self.asset.as_ref().is_some_and(|a| a.rel == rel), |b| {
                        b.bg(p.active)
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Ok(path) = project::project_path(&s.root, &rel) {
                            s.choose_figure(path, cx);
                        }
                    })),
            );
        }
        if !found {
            choices = choices.child(
                label(
                    "No images in this project yet. Choose a file or drop one into the preview.",
                    13.,
                    19.,
                )
                .p(px(10.))
                .text_color(p.muted),
            );
        }
        let preview = center()
            .id("drop-figure")
            .h(px(176.))
            .flex_1()
            .rounded(px(12.))
            .bg(p.hover)
            .border_1()
            .border_color(p.border)
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(p.active))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, _, cx| {
                cx.stop_propagation();
                if let [path] = paths.0.as_slice() {
                    s.choose_figure(path.clone(), cx);
                } else {
                    s.error("Drop one image at a time.", cx);
                }
            }));
        let preview = if let Some(asset) = &self.asset {
            preview.child(
                img(asset.preview.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
        } else {
            preview.child(
                label(
                    if self.pending {
                        "Loading preview…"
                    } else {
                        "Drop a PNG, JPEG or PDF here"
                    },
                    13.,
                    19.,
                )
                .text_color(p.muted),
            )
        };
        let note = if self.info.graphicx {
            format!("graphicx loaded in {}", self.info.main)
        } else {
            format!(
                "Add \\usepackage{{graphicx}} to the preamble of {}",
                self.info.main
            )
        };
        col()
            .flex_shrink_0()
            .gap(px(8.))
            .child(
                row()
                    .gap(px(12.))
                    .child(
                        col().w(px(240.)).gap(px(8.)).child(choices).child(
                            button("browse-figure")
                                .bg(p.hover)
                                .child("Choose image…")
                                .on_click(cx.listener(|_, _, w, cx| {
                                    paths(false, false, w, cx, |s, files, _, cx| {
                                        s.choose_figure(files[0].clone(), cx)
                                    })
                                })),
                        ),
                    )
                    .child(preview),
            )
            .when_some(self.error.clone(), |view, e| {
                view.child(label(e, 13., 18.).text_color(rgb(0xe06652)))
            })
            .when_some(self.asset.as_ref(), |view, asset| {
                view.child(
                    label(
                        format!(
                            "{} {}",
                            if asset.external {
                                "Copy on insert →"
                            } else {
                                "Reuse"
                            },
                            asset.rel
                        ),
                        13.,
                        18.,
                    )
                    .truncate(),
                )
            })
            .child(
                row()
                    .gap(px(8.))
                    .child(label("Width (%)", 13., 18.))
                    .child(div().w(px(94.)).child(field(&self.width, p)))
                    .child(label("Placement", 13., 18.).ml(px(12.)))
                    .child(spacer().child(field(&self.place, p))),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(spacer().child(field(&self.caption, p)))
                    .child(div().w(px(202.)).child(field(&self.label, p))),
            )
            .child(label(note, 12., 18.).text_color(p.muted))
    }
}

impl Workspace {
    fn figure_info(&self) -> ContextInfo {
        let text = |file: &Entry| {
            self.tabs
                .iter()
                .find(|t| t.rel == file.rel && t.editor.is_some())
                .map(|t| t.syntax.text.clone())
                .or_else(|| project::read(&self.root, &file.rel).ok())
        };
        let active = self.active_tab().map_or("", |t| t.rel.as_str());
        let main = project::tex_root_with(&self.root, &self.files, active, text)
            .unwrap_or_else(|| active.into());
        ContextInfo::new(
            main,
            self.files
                .iter()
                .filter(|e| e.kind == Kind::Tex)
                .filter_map(|e| text(e).map(|t| (e.rel.clone(), t))),
        )
    }

    pub(in crate::workspace) fn new_figure(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let figure = Figure {
            info: self.figure_info(),
            width: edit_field("Width", "80", w, cx),
            place: edit_field("Placement", "htbp", w, cx),
            caption: edit_field("Caption", "", w, cx),
            label: edit_field("Label (optional)", "", w, cx),
            asset: None,
            request: 0,
            error: None,
            pending: false,
        };
        focus_input(&figure.caption, w, cx);
        self.start_insert(Draft::Figure(figure), cx);
    }

    fn choose_figure(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(Draft::Figure(f)) = self.insert.as_mut().map(|d| &mut d.draft) else {
            return;
        };
        f.release(cx);
        f.error = None;
        f.request += 1;
        f.pending = true;
        let id = (f.caption.entity_id(), f.request);
        let root = self.root.clone();
        let main = f.info.main.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let asset = cx
                .background_spawn(async move { Asset::open(&root, &path, &main) })
                .await;
            let _ = this.update(cx, |s, cx| {
                if let Some(Draft::Figure(f)) = s.insert.as_mut().map(|d| &mut d.draft)
                    && (f.caption.entity_id(), f.request) == id
                {
                    f.pending = false;
                    match asset {
                        Ok(a) => f.asset = Some(a),
                        Err(e) => f.error = Some(e.to_string()),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    #[cfg(feature = "visual-tests")]
    pub(in crate::workspace) async fn exercise_figure(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let original = d.read(|s, _| s.active_tab().unwrap().syntax.text.clone())?;
        let picture = crate::exercise::sandbox()?.join("chart.png");
        image::RgbImage::from_pixel(32, 20, image::Rgb([18, 103, 171])).save(&picture)?;
        d.change(|s, w, cx| {
            s.new_figure(w, cx);
            s.choose_figure(picture, cx);
        })?;
        d.until("figure preview", |s,_|matches!(s.insert.as_ref().map(|d|&d.draft),Some(Draft::Figure(f)) if f.asset.is_some())).await?;
        d.type_text("Cost & time").await?;
        d.shot("figure-preview")?;
        ensure!(d.read(|s,cx|matches!(s.insert.as_ref().map(|d|&d.draft),Some(Draft::Figure(f)) if f.source(cx).is_ok_and(|src|src.contains(r"\caption{Cost \& time}"))))?, "Figure preview caption");
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| !s.root.join("figures/chart.png").exists()
                && s.active_tab().unwrap().syntax.text == original)?,
            "Cancel external figure"
        );
        Ok(())
    }
}
