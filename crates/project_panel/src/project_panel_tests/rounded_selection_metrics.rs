use pretty_assertions::assert_eq;

use super::*;

#[test]
fn rounded_selection_tree_metrics_follow_the_design() {
    let default = TreeRowMetrics::for_density(UiDensity::Default);
    let compact = TreeRowMetrics::for_density(UiDensity::Compact);
    assert_eq!(default.row_height, px(24.));
    assert_eq!(compact.row_height, px(22.));
    assert_eq!(
        TreeRowMetrics::for_density(UiDensity::Comfortable),
        default,
        "the comfortable density keeps the non-compact tree"
    );
    assert_eq!(
        default.entry_height(ProjectPanelEntrySpacing::Standard),
        px(22.),
        "standard spacing is two pixels denser"
    );
    assert_eq!(
        compact.entry_height(ProjectPanelEntrySpacing::Standard),
        px(20.)
    );

    let indent = px(16.);
    assert_eq!(default.control_left(indent, 0), px(16.));
    assert_eq!(default.control_left(indent, 3), px(64.));
    assert_eq!(default.guide_left(), px(24.));
    assert_eq!(
        default.end_slot_padding(),
        px(16.),
        "indicators end 16px before the edge, 8px inside the fill"
    );
}
