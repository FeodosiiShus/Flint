use gpui::AnyElement;
use ui::{Tooltip, prelude::*};

use crate::link_opener;

pub(crate) fn image_fallback_element(
    dest_url: SharedString,
    alt_text: Option<SharedString>,
    open_image_url_on_click: bool,
    warning_color: Color,
) -> AnyElement {
    let link_label = alt_text
        .filter(|alt| !alt.is_empty())
        .unwrap_or_else(|| dest_url.clone());

    let label = format!("Failed to Load: {link_label}");

    h_flex()
        .id("image-fallback")
        .min_w_0()
        .items_center()
        .gap(px(8.))
        .child(
            Icon::new(IconName::Warning)
                .size(IconSize::Medium)
                .color(warning_color),
        )
        .child(
            Label::new(label)
                .size(LabelSize::Custom(rems(1.0)))
                .color(warning_color),
        )
        .tooltip(Tooltip::text(
            "Image failed to load. Open the Flint log for more details.",
        ))
        .when(open_image_url_on_click, |this| {
            this.cursor_pointer()
                .on_click(move |_, window, cx| link_opener::follow(&dest_url, window, cx))
        })
        .into_any_element()
}
