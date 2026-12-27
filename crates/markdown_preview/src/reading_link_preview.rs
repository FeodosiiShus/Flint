use gpui::{App, IntoElement, ParentElement as _, Pixels, SharedString, Styled as _, div, px};
use ui::utils::WithRemSize;
use ui::{Label, LabelCommon as _, LabelSize, StyledSurface as _, TOOLTIP_METRICS, relative, rems};

const LINK_PREVIEW_EDGE: Pixels = px(8.);
const LINK_PREVIEW_MAX_CHARS: usize = 500;

pub(crate) fn link_preview_label(url: &str) -> SharedString {
    let mut label = String::new();
    for (index, ch) in url.chars().enumerate() {
        if index == LINK_PREVIEW_MAX_CHARS {
            label.push('…');
            break;
        }
        label.push(ch);
    }
    label.into()
}

pub(crate) fn reading_link_preview(
    label: SharedString,
    preview_font_size: Pixels,
    cx: &App,
) -> impl IntoElement {
    WithRemSize::new(preview_font_size)
        .absolute()
        .bottom(LINK_PREVIEW_EDGE)
        .left(LINK_PREVIEW_EDGE)
        .right(LINK_PREVIEW_EDGE)
        .flex()
        .items_start()
        .child(
            div()
                .tooltip_surface(cx)
                .max_w_full()
                .min_w_0()
                .pt(TOOLTIP_METRICS.padding_top)
                .pb(TOOLTIP_METRICS.padding_bottom)
                .px(TOOLTIP_METRICS.padding_x)
                .line_height(relative(20. / 13.))
                .child(
                    Label::new(label)
                        .size(LabelSize::Custom(rems(13. / 15.)))
                        .truncate(),
                ),
        )
}
