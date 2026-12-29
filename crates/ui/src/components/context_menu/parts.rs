use gpui::{AppContext as _, FontWeight, InteractiveText, StyledText};

use crate::{
    LabelLike, ListItem, POPUP_MENU_METRICS, PopupRowMetrics, PopupRowStyle, Tooltip, prelude::*,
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

pub(super) fn detail_label(detail: SharedString) -> Label {
    Label::new(detail)
        .size(LabelSize::Small)
        .color(Color::Placeholder)
        .truncate()
        .flex_1()
}

pub(super) fn empty_menu_row() -> ListItem {
    ListItem::new("no-items")
        .inset(true)
        .popup_row_style(PopupRowStyle::Menu)
        .disabled(true)
        .child(Label::new("No items").color(Color::Disabled))
}

pub(super) fn menu_icon_column(icon: Option<AnyElement>) -> Div {
    h_flex()
        .flex_none()
        .w(POPUP_MENU_METRICS.icon_column_width)
        .justify_center()
        .children(icon)
}

pub(super) fn menu_submenu_icon(icon: IconName, color: Color) -> AnyElement {
    div()
        .debug_selector(|| "SUBMENU_ICON".into())
        .child(Icon::new(icon).size(IconSize::Medium).color(color))
        .into_any_element()
}

pub(super) fn menu_row_content(reserve_icon_column: bool, icon: Option<AnyElement>) -> Div {
    h_flex()
        .w_full()
        .gap(POPUP_MENU_METRICS.icon_column_gap)
        .when(reserve_icon_column, |this| {
            this.child(menu_icon_column(icon))
        })
}

pub(super) fn menu_header(
    header: SharedString,
    end_slot: Option<AnyElement>,
    reserve_icon_column: bool,
) -> AnyElement {
    let row = PopupRowMetrics::for_style(PopupRowStyle::Menu);
    let row_content_inset = row.pill_inset_x + row.content_padding_x;
    let icon_column_offset = if reserve_icon_column {
        POPUP_MENU_METRICS.icon_column_width + POPUP_MENU_METRICS.icon_column_gap
    } else {
        px(0.)
    };
    h_flex()
        .w_full()
        .flex_none()
        .h(px(24.))
        .pl(row_content_inset + icon_column_offset)
        .pr(row_content_inset)
        .gap(px(8.))
        .justify_between()
        .child(
            Label::new(header)
                .size(LabelSize::Small)
                .weight(FontWeight::SEMIBOLD)
                .color(Color::Muted)
                .truncate(),
        )
        .children(end_slot)
        .into_any_element()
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
                .bg(crate::surface_border(cx)),
        )
        .into_any_element()
}
