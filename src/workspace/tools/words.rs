use super::*;
use crate::latex::words::{METRICS, metrics};

#[derive(Default)]
pub(super) struct Counts {
    values: [usize; METRICS.len()],
    pending: Option<Task<()>>,
}

impl Workspace {
    pub(in crate::workspace) fn update_metrics(&mut self, cx: &mut Context<Self>) {
        self.tools.counts.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let Ok(Some((root, sources))) = this.read_with(cx, |s, _| {
                if s.panel != Panel::Info {
                    return None;
                }
                // Preserve the project file order and prefer open buffers, including .bib and text.
                let sources = s
                    .files
                    .iter()
                    .filter(|f| f.kind.is_text() && !f.large())
                    .map(|f| {
                        let buffer = s
                            .tabs
                            .iter()
                            .find(|t| t.rel == f.rel)
                            .map(|t| t.syntax.text.clone());
                        (f.rel.clone(), buffer)
                    })
                    .collect::<Vec<_>>();
                Some((s.root.clone(), sources))
            }) else {
                return;
            };
            let values = cx
                .background_spawn(async move {
                    let mut text = String::new();
                    for (rel, buffer) in sources {
                        if let Some(part) = buffer.or_else(|| project::read(&root, &rel).ok()) {
                            if !text.is_empty() {
                                text.push_str("\n\n");
                            }
                            text.push_str(&part);
                        }
                    }
                    metrics(&text)
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.tools.counts.values = values;
                s.tools.counts.pending = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn summary_cards(&self, width: f32, p: Palette) -> Div {
        let (columns, padding) = if width < 380. { (2, 12.) } else { (3, 20.) };
        let mut cards = col().gap(px(8.)).w_full().flex_shrink_0();
        for (titles, values) in METRICS
            .chunks(columns)
            .zip(self.tools.counts.values.chunks(columns))
        {
            let mut line = row().items_stretch().gap(px(8.)).w_full().flex_shrink_0();
            for (name, value) in titles.iter().zip(values) {
                line = line.child(
                    col()
                        .flex_1()
                        .bg(p.code)
                        .min_h(px(114.))
                        .rounded(px(8.))
                        .p(px(padding))
                        .border_1()
                        .border_color(p.border)
                        .gap(px(12.))
                        .font_weight(FontWeight::LIGHT)
                        .child(label(tr!(*name), 12., 16.).text_color(p.nav).w_full())
                        .child(label(value.to_string(), 20., 28.)),
                );
            }
            for _ in titles.len()..columns {
                line = line.child(
                    col()
                        .flex_1()
                        .p(px(padding))
                        .border_1()
                        .border_color(transparent_black()),
                );
            }
            cards = cards.child(line);
        }
        cards
    }

    #[cfg(feature = "visual-tests")]
    pub(super) fn metrics_ready(&self) -> bool {
        self.tools.counts.pending.is_none()
    }

    #[cfg(feature = "visual-tests")]
    pub(in crate::workspace) async fn exercise_summary(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        d.until("project summary", |s, _| s.metrics_ready()).await?;
        let path = crate::exercise::sandbox()?.join("projects/sample/unlinked.tex");
        let text = r"\section{Chương mới} $x$";
        fs::write(&path, text)?;
        let initial = d.change(|s, _, cx| {
            let initial = s.tools.counts.values;
            s.load_files(cx);
            s.update_metrics(cx);
            initial
        })?;
        d.until("unlinked file in project totals", |s, _| {
            s.metrics_ready()
                && s.tools.counts.values[4] == initial[4] + 1
                && s.tools.counts.values[6] == initial[6] + 1
        })
        .await?;
        let (old, realtime, ratio) = d.change(|s, w, cx| {
            let old = s.active_tab().unwrap().syntax.text.clone();
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            let ratio = std::mem::replace(&mut s.settings.editor, 0.80);
            s.replace(
                old.len()..old.len(),
                "\n\\section{New}\n".into(),
                None,
                w,
                cx,
            );
            (old, realtime, ratio)
        })?;
        d.until("live summary", |s, _| {
            s.metrics_ready() && s.tools.counts.values[4] == initial[4] + 2
        })
        .await?;
        d.shot("project-info-narrow")?;
        fs::remove_file(path)?;
        d.change(|s, w, cx| {
            let len = s.active_tab().unwrap().syntax.text.len();
            s.replace(0..len, old, Some(0..0), w, cx);
            s.settings.editor = ratio;
            s.settings.realtime = realtime;
            s.load_files(cx);
            s.update_metrics(cx);
        })?;
        d.until("restored summary", |s, _| {
            s.metrics_ready() && s.tools.counts.values == initial
        })
        .await?;
        eprintln!("✓ Project Info includes unlinked sources and unsaved edits");
        Ok(())
    }
}
