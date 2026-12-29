use gpui::{
    AnyElement, Hsla, InteractiveElement as _, IntoElement as _, ParentElement as _, Pixels,
    Styled as _, div, px,
};

const LIST_MARKER_GAP: Pixels = px(4.);

pub(crate) fn numbered(
    bullet_index: u64,
    marker_start: usize,
    marker_width: Option<Pixels>,
    wide_marker_width: Option<Pixels>,
    marker_color: Option<Hsla>,
) -> AnyElement {
    let mut marker = div().debug_selector(move || format!("markdown-list-marker-{marker_start}"));
    let width = if bullet_index >= 100 {
        wide_marker_width.or(marker_width)
    } else {
        marker_width
    };
    if let Some(width) = width {
        marker = marker
            .min_w(width)
            .flex_none()
            .whitespace_nowrap()
            .pr(LIST_MARKER_GAP);
    }
    if let Some(color) = marker_color {
        marker = marker.text_color(color);
    }
    marker
        .child(format!("{}.", bullet_index))
        .into_any_element()
}
