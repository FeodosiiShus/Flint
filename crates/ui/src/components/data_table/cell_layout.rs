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

/// A cell with the side padding of the table around `content`.
pub(super) fn padded_cell(
    width: Option<Length>,
    share_fraction_widths: bool,
    content: AnyElement,
) -> Div {
    let cell = base_cell_style(width, share_fraction_widths);
    let shares_fraction = share_fraction_widths
        && matches!(
            width,
            Some(Length::Definite(DefiniteLength::Fraction(_)))
        );
    if shares_fraction {
        // Padding on the flex item would count into its basis and move the column away from
        // its resize line, so it goes inside.
        cell.child(
            div()
                .overflow_hidden()
                .text_ellipsis()
                .px(TABLE_SIDE_PADDING)
                .child(content),
        )
    } else {
        cell.px(TABLE_SIDE_PADDING).child(content)
    }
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
        padded_cell(width, ctx.share_fraction_widths, cell)
            .when(ctx.use_ui_font, |el| el.text_ui(cx))
            .py_0p5()
    }
}
