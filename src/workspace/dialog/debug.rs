use super::*;

// The preview and clipboard share this text. Compiler output can still contain
// document excerpts, file names and paths outside the two known directories.
fn log_for_sharing(mut log: String, project: &Path, home: Option<&Path>) -> String {
    for (dir, alias) in [(Some(project), "<project>"), (home, "~")] {
        let Some(dir) = dir.filter(|p| p.parent().is_some()) else {
            continue;
        };
        let native = dir.to_string_lossy();
        let unc;
        let plain = if let Some(share) = native.strip_prefix(r"\\?\UNC\") {
            unc = format!(r"\\{share}");
            &unc
        } else {
            native.strip_prefix(r"\\?\").unwrap_or(&native)
        };
        log = log.replace(native.as_ref(), alias);
        if plain != native {
            log = log.replace(plain, alias);
        }
        if plain.contains('\\') {
            log = log.replace(&plain.replace('\\', "/"), alias);
        }
    }
    log
}

impl Workspace {
    pub(super) fn debug_card(&self, card: Div, p: Palette, cx: &mut Context<Self>) -> Div {
        let info = format!(
            "Prism v{}   ·   {}\n{}   ·   {}\n\n{}",
            env!("CARGO_PKG_VERSION"),
            crate::runtime::platform_label(),
            crate::i18n::count("noun.files", self.files.len()),
            crate::i18n::count("noun.tabs", self.tabs.len()),
            log_for_sharing(
                self.build.logs.join("\n"),
                &self.root,
                dirs::home_dir().as_deref()
            )
        );
        overlay().child(
            card.id("debug-dialog")
                .role(Role::Dialog)
                .aria_label(tr!("dialog.debug"))
                .w(px(760.))
                .max_h(relative(0.94))
                .p(px(20.))
                .gap(px(12.))
                .child(
                    row()
                        .child(title(tr!("dialog.debug")))
                        .child(spacer())
                        .child(
                            icon_btn("close-debug", "x", p)
                                .tooltip(tr!("common.close"))
                                .on_click(cx.listener(|s, _, w, cx| s.dismiss(w, cx))),
                        ),
                )
                .child(
                    col()
                        .id("debug-log")
                        .h(px(370.))
                        .overflow_y_scroll()
                        .bg(p.code)
                        .rounded(px(CONTROL_RADIUS))
                        .p(px(10.))
                        .font_family(MONO)
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .child(info.clone()),
                )
                .child(
                    row()
                        .gap(px(12.))
                        .flex_shrink_0()
                        .child(icon("info", 16.).text_color(p.secondary))
                        .child(
                            label(tr!("dialog.review_log"), 13., 18.)
                                .text_color(p.secondary)
                                .flex_1()
                                .whitespace_normal(),
                        )
                        .child(
                            primary_button("copy-logs")
                                .label(tr!("dialog.copy"))
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(info.clone()))
                                }),
                        ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Path, log_for_sharing};

    #[test]
    fn debug_preview_masks_known_paths_but_keeps_diagnostic_locations() {
        let home = Path::new("/Users/Writer");
        let project = Path::new("/Users/Writer/Thesis");
        let log = "/Users/Writer/Thesis/main.tex:42\n/Users/Writer/Library/cache\nplain text";
        assert_eq!(
            log_for_sharing(log.into(), project, Some(home)),
            "<project>/main.tex:42\n~/Library/cache\nplain text"
        );
        let project = Path::new(r"\\?\C:\Users\Writer\Draft");
        let log = r"\\?\C:\Users\Writer\Draft\a.tex C:\Users\Writer\Draft\b.tex C:/Users/Writer/Draft/c.tex";
        assert_eq!(
            log_for_sharing(log.into(), project, None),
            r"<project>\a.tex <project>\b.tex <project>/c.tex"
        );
        let network = Path::new(r"\\?\UNC\server\papers\Draft");
        let log = r"\\?\UNC\server\papers\Draft\a.tex \\server\papers\Draft\b.tex //server/papers/Draft/c.tex";
        assert_eq!(
            log_for_sharing(log.into(), network, None),
            r"<project>\a.tex <project>\b.tex <project>/c.tex"
        );
        assert_eq!(log_for_sharing("a/b".into(), Path::new("/"), None), "a/b");
    }
}
