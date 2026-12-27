use gpui::{AnyView, AppContext as _, EmptyView, StyledText};

use crate::{
    LabelLike, ListItem, POPUP_MENU_METRICS, PopupRowStyle, Tooltip, prelude::*, separator_color,
};

/// The text of an entry, which ends with an ellipsis where the menu is too narrow for it, and
/// the tooltip for its row, which then has the whole text and otherwise shows nothing. Whether
/// the text is cut off is asked only when the mouse rests on the row, so that drawing a menu
/// measures nothing.
pub(super) fn entry_label(
    text: SharedString,
    color: Color,
) -> (
    AnyElement,
    impl Fn(&mut Window, &mut App) -> AnyView + 'static,
) {
    let styled_text = StyledText::new(text.clone());
    let layout = styled_text.layout().clone();
    let label = LabelLike::new()
        .color(color)
        .truncate()
        .child(styled_text)
        .into_any_element();
    let whole_text = move |_: &mut Window, cx: &mut App| {
        if layout.text() == *text {
            cx.new(|_| EmptyView).into()
        } else {
            Tooltip::simple(text.clone(), cx)
        }
    };
    (label, whole_text)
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
