//! The editor continues to own the actual buffer. Deleted lines occupy
//! non-editable spacer rows and never become part of a save or a selection.
use super::*;
use crate::review::Proposal;
use gpui_component::input::{
    LineDecoration, LineDecorationCollection, LineDecorationProvider, Spacer, SpacerProvider,
};
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

struct Chunk {
    anchor: usize,
    line: usize,
    added: usize,
    deleted: Vec<SharedString>,
}
struct Diff {
    chunks: Vec<Chunk>,
    dark: bool,
}
impl Diff {
    fn new(proposal: &Proposal, text: &str, columns: usize, dark: bool) -> Self {
        let before = proposal.before.as_deref().unwrap_or_default();
        let mut cursor = 0;
        let mut line = 1;
        let chunks = proposal
            .hunks()
            .into_iter()
            .map(|h| {
                let anchor = cursor + latex::line_range(&text[cursor..], h.line - line + 1).start;
                cursor = anchor;
                line = h.line;
                let mut deleted = vec![];
                for old in before[h.old].lines() {
                    let mut row = String::new();
                    let mut width = 0;
                    for ch in old.graphemes(true) {
                        let cells = if ch == "\t" {
                            4
                        } else if ch.chars().next().is_some_and(|c| c >= '\u{2e80}') {
                            2
                        } else {
                            1
                        };
                        if width + cells > columns {
                            deleted.push(SharedString::from(std::mem::take(&mut row)));
                            width = 0
                        }
                        row.push_str(if ch == "\t" { "    " } else { ch });
                        width += cells;
                    }
                    deleted.push(SharedString::from(row));
                }
                let added = proposal.after[h.new].lines().count();
                Chunk {
                    line: line - 1,
                    anchor,
                    added,
                    deleted,
                }
            })
            .collect();
        Self { chunks, dark }
    }
    fn current(&self, cursor: usize) -> usize {
        self.chunks
            .partition_point(|h| h.anchor <= cursor)
            .saturating_sub(1)
    }
}

impl SpacerProvider for Diff {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        let bg = rgba(if self.dark { 0xef444438 } else { 0xef44441a });
        self.chunks
            .iter()
            .filter(|c| lines.contains(&c.line) && !c.deleted.is_empty())
            .map(|c| Spacer::above(c.line, c.deleted.len()).with_background(bg.into()))
            .collect()
    }
}
impl LineDecorationProvider for Diff {
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        let mut bands = vec![];
        let bg = rgba(if self.dark { 0x22c55e38 } else { 0x22c55e24 });
        let start = self
            .chunks
            .partition_point(|c| c.line + c.added <= rows.start);
        for chunk in &self.chunks[start..] {
            if chunk.line >= rows.end {
                break;
            }
            for line in chunk.line.max(rows.start)..(chunk.line + chunk.added).min(rows.end) {
                bands.push(LineDecoration::new(line).with_background(bg.into()))
            }
        }
        bands
    }
}
pub(super) struct Merge {
    diff: Rc<Diff>,
    bands: LineDecorationCollection,
    stamp: (u64, usize, bool),
}

impl Workspace {
    pub(super) fn prepare_merge(&mut self, p: Palette, cx: &mut Context<Self>) {
        let Some(i) = self.active else { return };
        let font = self.settings.font_size as f32 * self.font_scale();
        let columns = ((self.editor_width - 85.) / (font * 0.605)).floor().max(5.) as usize;
        let t = &mut self.tabs[i];
        let Some(editor) = t.editor.clone() else {
            return;
        };
        let change = self.chat.review.for_file(&t.rel).filter(|_| !t.dirty);
        let stamp = (self.chat.revision, columns, p.dark);
        if change.is_some() && t.merge.as_ref().is_some_and(|m| m.stamp == stamp) {
            return;
        }
        if let Some(old) = t.merge.take() {
            old.bands.dispose(cx);
            editor.update(cx, |s, cx| s.set_spacer_provider(None, cx));
        }
        let Some(change) = change.filter(|c| t.saved == c.after) else {
            return;
        };
        let diff = Rc::new(Diff::new(change, &t.syntax.text, columns, p.dark));
        if diff.chunks.is_empty() {
            return;
        }
        let bands = editor.update(cx, |s, cx| {
            s.set_spacer_provider(Some(diff.clone()), cx);
            s.create_line_decorations_collection(diff.clone(), cx)
        });
        t.merge = Some(Merge { diff, bands, stamp });
    }
    pub(super) fn go_to_change(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.active_tab() else { return };
        let Some(merge) = &t.merge else { return };
        let chunk = &merge.diff.chunks[index.min(merge.diff.chunks.len() - 1)];
        let line = chunk.line;
        self.chat.mode = ChatMode::Minimal;
        if let Some(editor) = self.active_editor() {
            editor.update(cx, |s, cx| {
                s.set_cursor_position(gpui_component::input::Position::new(line as u32, 0), w, cx);
                s.focus(w, cx);
            });
        }
        cx.notify()
    }
}

impl Workspace {
    pub(super) fn merge_layers(
        &self,
        view: Div,
        editor: &Entity<EditorState>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(merge) = self.active_tab().and_then(|t| t.merge.as_ref()) else {
            return view;
        };
        let diff = merge.diff.clone();
        let ed = editor.clone();
        let current = diff.current(ed.read(cx).cursor());
        let total = diff.chunks.len();
        let fs = px(self.settings.font_size as f32 * self.font_scale());
        let deleted = canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                let color: Hsla = rgb(if p.dark { 0xfca5a5 } else { 0x991b1b }).into();
                w.with_content_mask(Some(ContentMask { bounds }), |w| {
                    let line_height = ed.read(cx).line_height().unwrap_or(fs * 1.4);
                    let left = bounds.origin.x + px(67.);
                    for chunk in &diff.chunks {
                        if chunk.deleted.is_empty() {
                            continue;
                        }
                        let Some(row) = ed.read(cx).row_bounds(chunk.line) else {
                            continue;
                        };
                        let mut y = row.origin.y - line_height * (chunk.deleted.len() as f32);
                        let skip = (f32::from(bounds.origin.y - y) / f32::from(line_height))
                            .max(0.)
                            .floor() as usize;
                        y += line_height * (skip as f32);
                        for old in chunk.deleted.iter().skip(skip) {
                            if y > bounds.bottom() {
                                break;
                            }
                            if !old.is_empty() {
                                let run = TextRun {
                                    len: old.len(),
                                    font: font(MONO),
                                    color,
                                    background_color: None,
                                    underline: None,
                                    strikethrough: Some(StrikethroughStyle {
                                        thickness: px(1.),
                                        color: Some(color.opacity(0.5)),
                                    }),
                                };
                                let text =
                                    w.text_system().shape_line(old.clone(), fs, &[run], None);
                                let _ = text.paint(
                                    point(left, y),
                                    line_height,
                                    TextAlign::Left,
                                    None,
                                    w,
                                    cx,
                                );
                            }
                            y += line_height;
                        }
                    }
                })
            },
        )
        .absolute()
        .inset_0()
        .size_full();
        let view = view.child(deleted);
        if self.find.visible {
            return view;
        }
        let sep = || div().mx(px(2.)).h(px(16.)).w(px(1.)).bg(p.border);
        let mut controls = row()
            .absolute()
            .occlude()
            .top(px(12.))
            .right(px(12.))
            .rounded_full()
            .border_1()
            .border_color(p.border)
            .bg(p.card.opacity(0.97))
            .px(px(8.))
            .py(px(4.))
            .gap(px(4.))
            .shadow(panel_shadows().to_vec())
            .child(
                label(format!("+/- {}/{total}", current + 1), 12., 16.)
                    .font_family(MONO)
                    .px(px(4.))
                    .text_color(p.muted),
            )
            .child(sep());
        for (id, symbol, tooltip, next) in [
            (
                "previous-edit",
                "chevron-up",
                "Previous change",
                (current + total - 1) % total,
            ),
            (
                "next-edit",
                "chevron-down",
                "Next change",
                (current + 1) % total,
            ),
        ] {
            controls = controls.child(
                icon_btn(id, symbol, p)
                    .size(px(18.))
                    .rounded(px(4.))
                    .tooltip(tip(tooltip))
                    .on_click(cx.listener(move |s, _, w, cx| s.go_to_change(next, w, cx))),
            );
        }
        controls = controls.child(sep());
        for (keep, id, symbol, tooltip, color) in [
            (true, "accept-edit", "check", "Accept this change", 0x4ade80),
            (false, "reject-edit", "x", "Reject this change", 0xf87171),
        ] {
            controls = controls.child(
                icon_btn(id, symbol, p)
                    .size(px(18.))
                    .rounded(px(4.))
                    .text_color(rgb(color))
                    .tooltip(tip(tooltip))
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.decide_review(Some(current), keep, w, cx)),
                    ),
            );
        }
        view.child(controls)
    }
}
