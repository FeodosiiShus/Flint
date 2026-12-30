use std::sync::Arc;

use gpui::{SvgRenderer, rgb};

use super::*;

fn renderer() -> SvgRenderer {
    SvgRenderer::new(Arc::new(assets::Assets))
}

fn style(is_display: bool) -> FormulaStyle<'static> {
    FormulaStyle {
        font_size: 15.,
        color: rgb(0x123456).into(),
        fallback_family: "IBM Plex Sans",
        is_display,
    }
}

#[test]
fn formulas_are_drawn_in_the_color_of_the_text_with_their_baseline() {
    let renderer = renderer();
    for tex in [
        "E = mc^2",
        r"\frac{-b \pm \sqrt{b^2-4ac}}{2a}",
        r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
        r"\mathbb{R} \to \infty \text{ якщо } x > 0",
    ] {
        let formula = render(tex, style(true), &renderer).expect(tex);
        let tree = renderer.parse_svg(formula.svg.as_bytes()).expect(tex);
        assert!((tree.size().width - formula.width).abs() < 1., "{tex}");
        assert!(
            formula.baseline > 0. && formula.baseline < formula.height,
            "{tex}"
        );
        assert!(
            formula.svg.contains("rgba(18,52,86"),
            "{tex}: {}",
            formula.svg
        );
    }
}

#[test]
fn what_cannot_be_drawn_and_what_is_hostile_is_an_error() {
    let renderer = renderer();
    let deep = "{".repeat(3_000);
    let long = "x".repeat(10_000);
    for tex in [
        r"\frac{1}{",
        r"\def\a{\a\a}\a",
        r"\rule{100000em}{100000em}",
        r"\rule{500em}{500em}",
        r"\includegraphics{/etc/passwd}",
        deep.as_str(),
        long.as_str(),
    ] {
        assert!(render(tex, style(false), &renderer).is_err(), "{tex:.40}");
    }
}
