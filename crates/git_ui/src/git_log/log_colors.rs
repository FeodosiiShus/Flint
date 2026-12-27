use gpui::{App, Hsla};
use theme::ActiveTheme;
use ui::window_fills;

pub(crate) fn hovered_background_over(background: Hsla, cx: &App) -> Hsla {
    blend_over(background, window_fills(cx).hover)
}

pub(crate) fn current_branch_background(cx: &App) -> Hsla {
    let colors = cx.theme().colors();
    let opacity = if cx.theme().appearance().is_light() {
        0.12
    } else {
        0.14
    };
    colors
        .editor_background
        .blend(colors.text_accent.opacity(opacity))
}

pub(crate) fn unmatched_foreground(cx: &App) -> Hsla {
    cx.theme().colors().text_placeholder
}

pub(crate) fn reference_foreground(cx: &App) -> Hsla {
    cx.theme().colors().text_muted
}

fn blend_over(background: Hsla, fill: Hsla) -> Hsla {
    background.blend(fill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn translucent_fill_is_blended_over_the_background_by_its_alpha() {
        let background = Hsla::black();
        let fill = Hsla::white().opacity(0.5);
        let mixed = blend_over(background, fill);
        assert!(mixed.l > 0.45 && mixed.l < 0.55);
        assert_eq!(mixed.a, 1.0);
    }

    #[test]
    fn opaque_fill_replaces_the_background_and_transparent_keeps_it() {
        let background = Hsla::black();
        let opaque = Hsla::white();
        assert_eq!(blend_over(background, opaque), opaque);
        assert_eq!(
            blend_over(background, Hsla::white().opacity(0.0)),
            background
        );
    }
}
