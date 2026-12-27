use gpui::{App, IntoElement, ParentElement as _, Pixels, SharedString, Styled as _, div, px};
use ui::utils::WithRemSize;
use ui::{Label, LabelCommon as _, LabelSize, StyledSurface as _, TOOLTIP_METRICS, relative, rems};

const LINK_PREVIEW_EDGE: Pixels = px(8.);
const LINK_PREVIEW_MAX_WIDTH: Pixels = px(274.);

pub(crate) fn reading_link_preview(
    url: SharedString,
    preview_font_size: Pixels,
    cx: &App,
) -> impl IntoElement {
    WithRemSize::new(preview_font_size)
        .absolute()
        .bottom(LINK_PREVIEW_EDGE)
        .left(LINK_PREVIEW_EDGE)
        .max_w(LINK_PREVIEW_MAX_WIDTH)
        .min_w_0()
        .child(
            div()
                .tooltip_surface(cx)
                .max_w_full()
                .pt(TOOLTIP_METRICS.padding_top)
                .pb(TOOLTIP_METRICS.padding_bottom)
                .px(TOOLTIP_METRICS.padding_x)
                .line_height(relative(20. / 13.))
                .child(Label::new(url).size(LabelSize::Custom(rems(13. / 15.)))),
        )
}
