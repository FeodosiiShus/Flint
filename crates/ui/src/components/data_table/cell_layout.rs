use super::TableRenderContext;
use crate::TABLE_SIDE_PADDING;
use crate::prelude::*;
use gpui::{App, DefiniteLength, Length};

pub(super) fn base_cell_style(width: Option<Length>, share_fraction_widths: bool) -> Div {
    div()
        .when_some(width, |this, width| match (share_fraction_widths, width) {
            (true, Length::Definite(DefiniteLength::Fraction(fraction))) => {
                this.flex_grow(fraction).flex_basis(relative(0.)).min_w_0()
            }
            (true, width) => this.w(width).flex_none(),
            (false, width) => this.w(width),
        })
        .when(width.is_none(), |this| this.flex_1())
        .whitespace_nowrap()
        .text_ellipsis()
        .overflow_hidden()
}

fn base_cell_style_text(
    width: Option<Length>,
    share_fraction_widths: bool,
    use_ui_font: bool,
    cx: &App,
) -> Div {
    base_cell_style(width, share_fraction_widths).when(use_ui_font, |el| el.text_ui(cx))
}

pub(super) fn render_cell(
    width: Option<Length>,
    cell: AnyElement,
    ctx: &TableRenderContext,
    cx: &App,
) -> Div {
    if ctx.disable_base_cell_style {
        div()
            .when_some(width, |this, width| this.w(width))
            .when(width.is_none(), |this| this.flex_1())
            .overflow_hidden()
            .child(cell)
    } else {
        base_cell_style_text(width, ctx.share_fraction_widths, ctx.use_ui_font, cx)
            .px(TABLE_SIDE_PADDING)
            .py_0p5()
            .child(cell)
    }
}
