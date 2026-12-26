use super::{Hsla, Palette};

// Measure the composited color as painted, including hover/press overlays.
fn contrast(foreground: Hsla, background: Hsla) -> f32 {
    fn linear(v: f32) -> f32 {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    fn luminance(color: Hsla) -> f32 {
        let rgb = color.to_rgb();
        0.2126 * linear(rgb.r) + 0.7152 * linear(rgb.g) + 0.0722 * linear(rgb.b)
    }
    let ink = luminance(background.blend(foreground));
    let paper = luminance(background);
    (ink.max(paper) + 0.05) / (ink.min(paper) + 0.05)
}

#[test]
fn small_text_and_focus_contrast_in_both_themes() {
    for dark in [false, true] {
        let p = Palette::new(dark);
        for surface in [
            p.app,
            p.side,
            p.code,
            p.panel,
            p.right_panel,
            p.card,
            p.composer,
        ] {
            assert!(contrast(p.input_border, surface) >= 3.);
            for bg in [
                surface,
                surface.blend(p.hover),
                surface.blend(p.active),
                p.selected,
            ] {
                for ink in [
                    p.text,
                    p.secondary,
                    p.muted,
                    p.accent,
                    p.success,
                    p.warning,
                    p.danger,
                ] {
                    let ratio = contrast(ink, bg);
                    assert!(ratio >= 4.5, "{ink:?} on {bg:?} has contrast {ratio}");
                }
                assert!(contrast(p.focus, bg) >= 3.);
            }
        }
        for (fg, bg) in [
            (p.btn_text, p.btn),
            (p.btn_text, p.danger),
            (p.btn_text, p.success),
            (p.btn_text, p.warning),
            (p.btn_text, p.accent),
            (Palette::paper_accent(false), gpui::white()),
            (Palette::paper_accent(true), gpui::black()),
            (p.success, p.success_bg),
            (p.warning, p.warning_bg),
            (p.danger, p.danger_bg),
            (p.user_message_text, p.conversation.blend(p.user_message)),
        ] {
            assert!(contrast(fg, bg) >= 4.5, "{fg:?} on {bg:?}");
        }
    }
}
