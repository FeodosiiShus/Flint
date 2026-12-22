use super::*;
use gpui::{CursorStyle, ElementId, px};
use ui::{Clickable, Icon, IconName, Toggleable};

fn widget() -> ToolbarWidget {
    ToolbarWidget::text("widget", "main")
}

#[test]
fn chained_upstream_loading_and_tab_index_are_preserved() {
    let tracking = UpstreamTracking {
        incoming: true,
        outgoing: true,
    };
    let widget = widget()
        .upstream(Some(tracking))
        .loading(true)
        .tab_index(7)
        .toggle_state(true);
    assert_eq!(widget.upstream, Some(tracking));
    assert!(widget.loading);
    assert_eq!(widget.tab_index, Some(7));
    assert!(widget.toggled);
    assert_eq!(widget.label, "main");
    assert_eq!(widget.id, ElementId::from("widget"));
}

#[test]
fn chained_tooltip_click_and_cursor_are_preserved() {
    let widget = widget()
        .tooltip(|_, _| -> gpui::AnyView { unreachable!("tooltip not rendered") })
        .on_click(|_, _, _| {})
        .cursor_style(CursorStyle::IBeam);
    assert!(widget.tooltip.is_some());
    assert!(widget.on_click.is_some());
    assert_eq!(widget.cursor_style, CursorStyle::IBeam);
}

#[test]
fn setting_upstream_none_preserves_the_other_fields() {
    let widget = widget().loading(true).upstream(Some(UpstreamTracking {
        incoming: false,
        outgoing: true,
    }));
    let widget = widget.upstream(None);
    assert!(widget.loading);
    assert!(widget.upstream.is_none());
    assert_eq!(widget.label, "main");
}

#[test]
fn new_widget_with_empty_label_stores_the_icon_and_empty_string() {
    let widget = ToolbarWidget::new("empty", Icon::new(IconName::Plus), "");
    assert!(widget.icon.is_some());
    assert_eq!(widget.label, "");
    assert_eq!(widget.id, ElementId::from("empty"));
}

#[test]
fn text_widget_with_unicode_label_keeps_it() {
    let widget = ToolbarWidget::text("unicode", "ветка/日本");
    assert!(widget.icon.is_none());
    assert_eq!(widget.label, "ветка/日本");
}

#[test]
fn text_widget_with_empty_label_is_valid() {
    let widget = ToolbarWidget::text("empty", "");
    assert_eq!(widget.label, "");
    assert!(widget.icon.is_none());
}

#[test]
fn tab_index_zero_is_distinct_from_unset() {
    let widget = widget().tab_index(0);
    assert_eq!(widget.tab_index, Some(0));
    assert_ne!(widget.tab_index, None);
}

#[test]
fn tab_index_extreme_positive_is_stored() {
    let widget = widget().tab_index(isize::MAX);
    assert_eq!(widget.tab_index, Some(isize::MAX));
}

#[test]
fn tab_index_extreme_negative_is_stored() {
    let widget = widget().tab_index(isize::MIN);
    assert_eq!(widget.tab_index, Some(isize::MIN));
}

#[test]
fn loading_false_by_default_and_can_be_toggled_back() {
    let widget = widget();
    assert!(!widget.loading);
    let widget = widget.loading(true).loading(false);
    assert!(!widget.loading);
}

#[test]
fn toggle_state_can_be_reversed() {
    let widget = widget().toggle_state(true).toggle_state(false);
    assert!(!widget.toggled);
}

#[test]
fn cursor_style_defaults_to_pointing_hand() {
    assert_eq!(widget().cursor_style, CursorStyle::PointingHand);
}

#[test]
fn cursor_style_uses_last_value_assigned() {
    let widget = widget()
        .cursor_style(CursorStyle::Arrow)
        .cursor_style(CursorStyle::IBeam);
    assert_eq!(widget.cursor_style, CursorStyle::IBeam);
}

#[test]
fn tab_index_uses_last_value_assigned() {
    let widget = widget().tab_index(1).tab_index(99);
    assert_eq!(widget.tab_index, Some(99));
}

#[test]
fn loading_uses_last_value_assigned() {
    let widget = widget().loading(false).loading(true).loading(false);
    assert!(!widget.loading);
}

#[test]
fn upstream_uses_last_value_assigned() {
    let first = UpstreamTracking {
        incoming: true,
        outgoing: false,
    };
    let second = UpstreamTracking {
        incoming: false,
        outgoing: true,
    };
    let widget = widget().upstream(Some(first)).upstream(Some(second));
    assert_eq!(widget.upstream, Some(second));
    assert_ne!(widget.upstream, Some(first));
}

#[test]
fn toolbar_widget_layout_constants_match_the_design_metrics() {
    assert_eq!(TOOLBAR_WIDGET_ICON_SIDE, px(16.));
    assert_eq!(TOOLBAR_WIDGET_ARROW_SIDE, px(12.));
    assert_eq!(TOOLBAR_WIDGET_FOCUS_RING_WIDTH, px(2.));
    assert_eq!(TOOLBAR_WIDGET_PADDING_LEFT, px(8.));
    assert_eq!(TOOLBAR_WIDGET_PADDING_RIGHT, px(6.));
    assert_eq!(TOOLBAR_WIDGET_ICON_TEXT_GAP, px(6.));
    assert_eq!(TOOLBAR_WIDGET_CHEVRON_GAP, px(2.));
}

#[test]
fn focus_ring_leaves_exactly_eight_and_six_pixels_of_padding() {
    assert_eq!(
        TOOLBAR_WIDGET_PADDING_LEFT - TOOLBAR_WIDGET_FOCUS_RING_WIDTH,
        px(6.)
    );
    assert_eq!(
        TOOLBAR_WIDGET_PADDING_RIGHT - TOOLBAR_WIDGET_FOCUS_RING_WIDTH,
        px(4.)
    );
}

#[test]
fn search_field_metrics_match_the_title_bar_search_field() {
    assert_eq!(TOOLBAR_SEARCH_FIELD_WIDTH, px(260.));
    assert_eq!(TOOLBAR_SEARCH_FIELD_PADDING, px(8.));
    assert_eq!(SEARCH_FIELD_DEBUG_SELECTOR, "title_bar_search_field");
}

#[test]
fn chevron_gap_is_the_remaining_two_pixels_to_the_widget_edge() {
    assert_eq!(TOOLBAR_WIDGET_CHEVRON_GAP, px(2.));
    assert!(TOOLBAR_WIDGET_CHEVRON_GAP < TOOLBAR_WIDGET_ICON_TEXT_GAP);
}

#[test]
fn arrow_icon_is_smaller_than_the_branch_icon() {
    assert!(TOOLBAR_WIDGET_ARROW_SIDE < TOOLBAR_WIDGET_ICON_SIDE);
}

#[test]
fn search_field_new_preserves_empty_placeholder() {
    let action = Box::new(zed_actions::search_everywhere::Toggle { tab: None });
    let field = ToolbarSearchField::new("search", "", action);
    assert_eq!(field.id, ElementId::from("search"));
    assert_eq!(field.placeholder, "");
}

#[test]
fn search_field_new_preserves_unicode_placeholder() {
    let action = Box::new(zed_actions::search_everywhere::Toggle { tab: None });
    let field = ToolbarSearchField::new("search", "Поиск везде", action);
    assert_eq!(field.placeholder, "Поиск везде");
}

#[test]
fn search_field_new_uses_the_given_element_id() {
    let action = Box::new(zed_actions::search_everywhere::Toggle { tab: None });
    let field = ToolbarSearchField::new(("search", 42u32), "Search", action);
    assert_eq!(field.id, ElementId::from(("search", 42u32)));
}

macro_rules! tracking_case {
    ($name:ident, $ahead:expr, $behind:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let actual = upstream_tracking($ahead, $behind);
            let expected =
                $expected.map(|(incoming, outgoing)| UpstreamTracking { incoming, outgoing });
            assert_eq!(actual, expected);
        }
    };
}

tracking_case!(tracking_zero_zero_is_none, 0, 0, None::<(bool, bool)>);
tracking_case!(tracking_one_incoming, 0, 1, Some((true, false)));
tracking_case!(tracking_one_outgoing, 1, 0, Some((false, true)));
tracking_case!(tracking_one_each, 1, 1, Some((true, true)));
tracking_case!(tracking_incoming_two, 0, 2, Some((true, false)));
tracking_case!(tracking_outgoing_two, 2, 0, Some((false, true)));
tracking_case!(tracking_incoming_ten, 0, 10, Some((true, false)));
tracking_case!(tracking_outgoing_ten, 10, 0, Some((false, true)));
tracking_case!(tracking_both_hundred, 100, 100, Some((true, true)));
tracking_case!(tracking_ahead_max, u32::MAX, 0, Some((false, true)));
tracking_case!(tracking_behind_max, 0, u32::MAX, Some((true, false)));
tracking_case!(tracking_both_max, u32::MAX, u32::MAX, Some((true, true)));
tracking_case!(
    tracking_ahead_one_behind_max,
    1,
    u32::MAX,
    Some((true, true))
);
tracking_case!(
    tracking_ahead_max_behind_one,
    u32::MAX,
    1,
    Some((true, true))
);

#[test]
fn upstream_tracking_is_only_none_when_both_counts_are_zero() {
    for ahead in [0, 1, 2, 100, u32::MAX] {
        for behind in [0, 1, 2, 100, u32::MAX] {
            assert_eq!(
                upstream_tracking(ahead, behind).is_none(),
                ahead == 0 && behind == 0
            );
        }
    }
}

#[test]
fn upstream_tracking_flags_match_non_zero_counts() {
    for ahead in [0, 1, 7, u32::MAX] {
        for behind in [0, 1, 7, u32::MAX] {
            let tracking = upstream_tracking(ahead, behind);
            match tracking {
                None => assert!(ahead == 0 && behind == 0),
                Some(tracking) => {
                    assert_eq!(tracking.incoming, behind > 0);
                    assert_eq!(tracking.outgoing, ahead > 0);
                }
            }
        }
    }
}
