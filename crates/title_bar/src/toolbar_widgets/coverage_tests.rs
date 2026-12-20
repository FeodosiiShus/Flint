use gpui::{CursorStyle, px};
use ui::{Clickable, Icon, IconName, Toggleable};

use super::*;

fn widget() -> ToolbarWidget {
    ToolbarWidget::text("widget", "main")
}

#[test]
fn toolbar_widget_text_initializes_defaults() {
    let widget = widget();
    assert_eq!(widget.id, gpui::ElementId::from("widget"));
    assert_eq!(widget.label, "main");
    assert!(widget.icon.is_none());
    assert!(widget.upstream.is_none());
    assert!(!widget.loading);
    assert!(!widget.toggled);
    assert_eq!(widget.tab_index, None);
    assert_eq!(widget.cursor_style, CursorStyle::PointingHand);
    assert!(widget.tooltip.is_none());
    assert!(widget.on_click.is_none());
}

#[test]
fn toolbar_widget_new_stores_icon_and_label() {
    let widget = ToolbarWidget::new("widget", Icon::new(IconName::GitBranch), "feature");
    assert_eq!(widget.id, gpui::ElementId::from("widget"));
    assert_eq!(widget.label, "feature");
    assert!(widget.icon.is_some());
}

#[test]
fn toolbar_widget_loading_sets_state() {
    let widget = widget().loading(true);
    assert!(widget.loading);
    let widget = widget.loading(false);
    assert!(!widget.loading);
}

#[test]
fn toolbar_widget_upstream_sets_tracking() {
    let tracking = UpstreamTracking {
        incoming: true,
        outgoing: false,
    };
    let widget = widget().upstream(Some(tracking));
    assert_eq!(widget.upstream, Some(tracking));
    let widget = widget.upstream(None);
    assert_eq!(widget.upstream, None);
}

#[test]
fn toolbar_widget_tab_index_sets_value() {
    let widget = widget().tab_index(5);
    assert_eq!(widget.tab_index, Some(5));
    let widget = widget.tab_index(-1);
    assert_eq!(widget.tab_index, Some(-1));
}

#[test]
fn toolbar_widget_tooltip_sets_callback() {
    let widget =
        widget().tooltip(|_, _| -> gpui::AnyView { unreachable!("tooltip is not rendered") });
    assert!(widget.tooltip.is_some());
}

#[test]
fn toolbar_widget_toggle_state_sets_toggled() {
    let widget = widget().toggle_state(true);
    assert!(widget.toggled);
    let widget = widget.toggle_state(false);
    assert!(!widget.toggled);
}

#[test]
fn toolbar_widget_on_click_sets_handler() {
    let widget = widget().on_click(|_, _, _| {});
    assert!(widget.on_click.is_some());
}

#[test]
fn toolbar_widget_cursor_style_sets_style() {
    let widget = widget().cursor_style(CursorStyle::Arrow);
    assert_eq!(widget.cursor_style, CursorStyle::Arrow);
}

#[test]
fn toolbar_widget_constants_have_expected_values() {
    assert_eq!(TOOLBAR_WIDGET_ICON_DEBUG_SELECTOR, "title_bar_widget_icon");
    assert_eq!(
        TOOLBAR_WIDGET_CHEVRON_DEBUG_SELECTOR,
        "title_bar_widget_chevron"
    );
    assert_eq!(TOOLBAR_WIDGET_ICON_SIDE, px(16.));
    assert_eq!(SEARCH_FIELD_DEBUG_SELECTOR, "title_bar_search_field");
}

#[test]
fn toolbar_search_field_new_stores_id_and_placeholder() {
    let action = Box::new(zed_actions::search_everywhere::Toggle { tab: None });
    let field = ToolbarSearchField::new("search", "Search everywhere", action);
    assert_eq!(field.id, gpui::ElementId::from("search"));
    assert_eq!(field.placeholder, "Search everywhere");
}
