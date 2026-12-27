use gpui::{AppContext as _, InteractiveText, StyledText};

use crate::{
    LabelLike, ListItem, POPUP_MENU_METRICS, PopupRowStyle, Tooltip, prelude::*, separator_color,
};

/// The text of an entry, which ends with an ellipsis where the menu is too narrow for it. With
/// `show_whole_text` a tooltip has the rest. Whether it is needed is asked only when the mouse
/// rests on the text, so that drawing a menu measures nothing.
pub(super) fn entry_label(
    index: usize,
    text: SharedString,
    color: Color,
    show_whole_text: bool,
) -> AnyElement {
    if !show_whole_text {
        return Label::new(text).color(color).truncate().into_any_element();
    }
    let styled_text = StyledText::new(text.clone());
    let layout = styled_text.layout().clone();
    LabelLike::new()
        .color(color)
        .truncate()
        .child(
            InteractiveText::new(("menu-entry-text", index), styled_text).tooltip(
                move |_, _, cx| {
                    (layout.text() != *text).then(|| cx.new(|_| Tooltip::new(text.clone())).into())
                },
            ),
        )
        .into_any_element()
}

pub(super) fn empty_menu_row() -> ListItem {
    ListItem::new("no-items")
        .inset(true)
        .popup_row_style(PopupRowStyle::Menu)
        .disabled(true)
        .child(Label::new("No items").color(Color::Muted))
}

pub(super) fn menu_separator(cx: &App) -> AnyElement {
    div()
        .w_full()
        .flex_none()
        .h(POPUP_MENU_METRICS.separator_height)
        .pt(POPUP_MENU_METRICS.separator_line_offset)
        .px(POPUP_MENU_METRICS.separator_inset)
        .child(
            div()
                .w_full()
                .h(POPUP_MENU_METRICS.separator_line_thickness)
                .bg(separator_color(cx)),
        )
        .into_any_element()
}
