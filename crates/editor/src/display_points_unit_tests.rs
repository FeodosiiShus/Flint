use crate::MultiBufferOffset;
use crate::display_map::{
    BlockStyle, Crease, CreaseMetadata, DisplayPoint, DisplayRow, FoldPlaceholder, FoldPoint,
    InlayOffset, InlayPoint, WrapPoint, WrapRow,
};
use gpui::{IntoElement as _, div};
use language::Point;
use std::sync::Arc;

#[test]
fn display_point_new_sets_row_and_column() {
    let point = DisplayPoint::new(DisplayRow(3), 7);
    assert_eq!(point.row(), DisplayRow(3));
    assert_eq!(point.column(), 7);
}

#[test]
fn display_point_zero_is_origin() {
    let point = DisplayPoint::zero();
    assert_eq!(point, DisplayPoint::new(DisplayRow(0), 0));
    assert!(point.is_zero());
}

#[test]
fn display_point_default_is_zero() {
    assert_eq!(DisplayPoint::default(), DisplayPoint::zero());
    assert!(DisplayPoint::default().is_zero());
}

#[test]
fn display_point_with_nonzero_column_is_not_zero() {
    assert!(!DisplayPoint::new(DisplayRow(0), 1).is_zero());
}

#[test]
fn display_point_with_nonzero_row_is_not_zero() {
    assert!(!DisplayPoint::new(DisplayRow(1), 0).is_zero());
}

#[test]
fn display_point_row_mut_updates_row() {
    let mut point = DisplayPoint::new(DisplayRow(2), 4);
    *point.row_mut() = 9;
    assert_eq!(point.row(), DisplayRow(9));
    assert_eq!(point.column(), 4);
}

#[test]
fn display_point_column_mut_updates_column() {
    let mut point = DisplayPoint::new(DisplayRow(2), 4);
    *point.column_mut() = 11;
    assert_eq!(point.row(), DisplayRow(2));
    assert_eq!(point.column(), 11);
}

#[test]
fn display_point_add_zero_row_offsets_column() {
    let left = DisplayPoint::new(DisplayRow(1), 2);
    let right = DisplayPoint::new(DisplayRow(0), 4);
    assert_eq!(left + right, DisplayPoint::new(DisplayRow(1), 6));
}

#[test]
fn display_point_add_nonzero_row_advances_row_and_takes_rhs_column() {
    let left = DisplayPoint::new(DisplayRow(1), 2);
    let right = DisplayPoint::new(DisplayRow(3), 4);
    assert_eq!(left + right, DisplayPoint::new(DisplayRow(4), 4));
}

#[test]
fn display_point_sub_same_row_yields_column_delta_on_row_zero() {
    let left = DisplayPoint::new(DisplayRow(5), 7);
    let right = DisplayPoint::new(DisplayRow(5), 3);
    assert_eq!(left - right, DisplayPoint::new(DisplayRow(0), 4));
}

#[test]
fn display_point_sub_different_rows_keeps_lhs_column() {
    let left = DisplayPoint::new(DisplayRow(5), 7);
    let right = DisplayPoint::new(DisplayRow(2), 3);
    assert_eq!(left - right, DisplayPoint::new(DisplayRow(3), 7));
}

#[test]
fn display_point_orders_by_row_then_column() {
    assert!(DisplayPoint::new(DisplayRow(1), 5) < DisplayPoint::new(DisplayRow(2), 0));
    assert!(DisplayPoint::new(DisplayRow(1), 4) < DisplayPoint::new(DisplayRow(1), 5));
}

#[test]
fn display_point_debug_formats_row_and_column() {
    let point = DisplayPoint::new(DisplayRow(12), 34);
    assert_eq!(format!("{point:?}"), "DisplayPoint(12, 34)");
}

#[test]
fn display_row_adds_rows() {
    assert_eq!(DisplayRow(2) + DisplayRow(5), DisplayRow(7));
}

#[test]
fn display_row_adds_u32() {
    assert_eq!(DisplayRow(2) + 5, DisplayRow(7));
}

#[test]
fn display_row_subtracts_rows() {
    assert_eq!(DisplayRow(9) - DisplayRow(4), DisplayRow(5));
}

#[test]
fn display_row_subtracts_u32() {
    assert_eq!(DisplayRow(9) - 4, DisplayRow(5));
}

#[test]
fn display_row_as_display_point_is_column_zero() {
    assert_eq!(
        DisplayRow(6).as_display_point(),
        DisplayPoint::new(DisplayRow(6), 0)
    );
}

#[test]
fn display_row_default_is_zero() {
    assert_eq!(DisplayRow::default(), DisplayRow(0));
}

#[test]
fn display_row_orders_by_index() {
    assert!(DisplayRow(1) < DisplayRow(2));
}

#[test]
fn fold_point_new_exposes_row_and_column() {
    let point = FoldPoint::new(4, 8);
    assert_eq!(point.row(), 4);
    assert_eq!(point.column(), 8);
}

#[test]
fn fold_point_row_mut_updates_row() {
    let mut point = FoldPoint::new(4, 8);
    *point.row_mut() = 1;
    assert_eq!(point, FoldPoint::new(1, 8));
}

#[test]
fn fold_point_column_mut_updates_column() {
    let mut point = FoldPoint::new(4, 8);
    *point.column_mut() = 2;
    assert_eq!(point, FoldPoint::new(4, 2));
}

#[test]
fn fold_point_default_is_zero() {
    assert_eq!(FoldPoint::default(), FoldPoint::new(0, 0));
}

#[test]
fn fold_point_wraps_point_in_tuple_field() {
    let point = FoldPoint::new(2, 3);
    assert_eq!(point.0, Point::new(2, 3));
}

#[test]
fn fold_point_orders_by_point() {
    assert!(FoldPoint::new(1, 9) < FoldPoint::new(2, 0));
    assert!(FoldPoint::new(1, 2) < FoldPoint::new(1, 3));
}

#[test]
fn wrap_point_new_exposes_row_and_column() {
    let point = WrapPoint::new(WrapRow(3), 5);
    assert_eq!(point.row(), WrapRow(3));
    assert_eq!(point.column(), 5);
}

#[test]
fn wrap_point_row_mut_updates_row() {
    let mut point = WrapPoint::new(WrapRow(3), 5);
    *point.row_mut() = 7;
    assert_eq!(point, WrapPoint::new(WrapRow(7), 5));
}

#[test]
fn wrap_point_column_mut_updates_column() {
    let mut point = WrapPoint::new(WrapRow(3), 5);
    *point.column_mut() = 9;
    assert_eq!(point, WrapPoint::new(WrapRow(3), 9));
}

#[test]
fn wrap_point_default_is_zero() {
    assert_eq!(WrapPoint::default(), WrapPoint::new(WrapRow(0), 0));
}

#[test]
fn wrap_point_wraps_point_in_tuple_field() {
    let point = WrapPoint::new(WrapRow(2), 3);
    assert_eq!(point.0, Point::new(2, 3));
}

#[test]
fn wrap_point_orders_by_point() {
    assert!(WrapPoint::new(WrapRow(1), 9) < WrapPoint::new(WrapRow(2), 0));
}

#[test]
fn wrap_row_default_is_zero() {
    assert_eq!(WrapRow::default(), WrapRow(0));
}

#[test]
fn wrap_row_orders_by_index() {
    assert!(WrapRow(4) < WrapRow(5));
}

#[test]
fn wrap_row_adds_rows() {
    assert_eq!(WrapRow(2) + WrapRow(5), WrapRow(7));
}

#[test]
fn inlay_point_add_zero_row_offsets_column() {
    let left = InlayPoint(Point::new(1, 2));
    let right = InlayPoint(Point::new(0, 4));
    assert_eq!(left + right, InlayPoint(Point::new(1, 6)));
}

#[test]
fn inlay_point_add_nonzero_row_resets_column() {
    let left = InlayPoint(Point::new(1, 2));
    let right = InlayPoint(Point::new(3, 4));
    assert_eq!(left + right, InlayPoint(Point::new(4, 4)));
}

#[test]
fn inlay_point_sub_same_row_yields_column_delta_on_row_zero() {
    let left = InlayPoint(Point::new(5, 7));
    let right = InlayPoint(Point::new(5, 3));
    assert_eq!(left - right, InlayPoint(Point::new(0, 4)));
}

#[test]
fn inlay_point_sub_different_rows_keeps_lhs_column() {
    let left = InlayPoint(Point::new(5, 7));
    let right = InlayPoint(Point::new(2, 3));
    assert_eq!(left - right, InlayPoint(Point::new(3, 7)));
}

#[test]
fn inlay_point_default_is_zero() {
    assert_eq!(InlayPoint::default(), InlayPoint(Point::new(0, 0)));
}

#[test]
fn inlay_point_orders_by_point() {
    assert!(InlayPoint(Point::new(1, 5)) < InlayPoint(Point::new(2, 0)));
}

#[test]
fn inlay_offset_add_sums_buffer_offsets() {
    let left = InlayOffset(MultiBufferOffset(10));
    let right = InlayOffset(MultiBufferOffset(32));
    assert_eq!(left + right, InlayOffset(MultiBufferOffset(42)));
}

#[test]
fn inlay_offset_add_assign_sums_buffer_offsets() {
    let mut offset = InlayOffset(MultiBufferOffset(10));
    offset += InlayOffset(MultiBufferOffset(5));
    assert_eq!(offset, InlayOffset(MultiBufferOffset(15)));
}

#[test]
fn inlay_offset_default_is_zero() {
    assert_eq!(InlayOffset::default(), InlayOffset(MultiBufferOffset(0)));
}

#[test]
fn inlay_offset_orders_by_buffer_offset() {
    assert!(InlayOffset(MultiBufferOffset(1)) < InlayOffset(MultiBufferOffset(2)));
}

#[test]
fn crease_simple_preserves_range() {
    let crease = Crease::simple(3..8, FoldPlaceholder::test());
    assert_eq!(crease.range(), &(3..8));
}

#[test]
fn crease_simple_has_no_metadata() {
    let crease = Crease::simple(3..8, FoldPlaceholder::test());
    assert!(crease.metadata().is_none());
}

#[test]
fn crease_simple_is_inline_without_toggles() {
    let crease = Crease::simple(3..8, FoldPlaceholder::test());
    assert!(matches!(
        crease,
        Crease::Inline {
            render_toggle: None,
            render_trailer: None,
            metadata: None,
            ..
        }
    ));
}

#[test]
fn crease_simple_keeps_placeholder_properties() {
    let placeholder = FoldPlaceholder::test();
    let crease = Crease::simple(0..2, placeholder);
    let Crease::Inline { placeholder, .. } = crease else {
        panic!("expected inline crease");
    };
    assert!(placeholder.constrain_width);
    assert!(placeholder.merge_adjacent);
}

#[test]
fn crease_with_metadata_attaches_metadata_to_inline() {
    let metadata = CreaseMetadata {
        icon_path: "icons/fold.svg".into(),
        label: "Folded".into(),
    };
    let crease = Crease::simple(3..8, FoldPlaceholder::test()).with_metadata(metadata.clone());
    assert_eq!(crease.metadata(), Some(&metadata));
    assert_eq!(crease.range(), &(3..8));
}

#[test]
fn crease_block_preserves_range() {
    let crease = Crease::block(
        1..4,
        2,
        BlockStyle::Fixed,
        Arc::new(|_| div().into_any_element()),
    );
    assert_eq!(crease.range(), &(1..4));
}

#[test]
fn crease_block_has_no_metadata() {
    let crease = Crease::block(
        1..4,
        2,
        BlockStyle::Fixed,
        Arc::new(|_| div().into_any_element()),
    );
    assert!(crease.metadata().is_none());
}

#[test]
fn crease_block_keeps_height_style_and_priority() {
    let crease = Crease::block(
        1..4,
        3,
        BlockStyle::Flex,
        Arc::new(|_| div().into_any_element()),
    );
    match crease {
        Crease::Block {
            block_height,
            block_style,
            block_priority,
            render_toggle,
            ..
        } => {
            assert_eq!(block_height, 3);
            assert_eq!(block_style, BlockStyle::Flex);
            assert_eq!(block_priority, 0);
            assert!(render_toggle.is_none());
        }
        _ => panic!("expected block crease"),
    }
}

#[test]
fn crease_block_with_metadata_leaves_block_unchanged() {
    let metadata = CreaseMetadata {
        icon_path: "icons/fold.svg".into(),
        label: "Folded".into(),
    };
    let crease = Crease::block(
        1..4,
        2,
        BlockStyle::Sticky,
        Arc::new(|_| div().into_any_element()),
    )
    .with_metadata(metadata);
    assert!(crease.metadata().is_none());
    assert_eq!(crease.range(), &(1..4));
}

#[test]
fn crease_inline_supplies_toggle_and_trailer() {
    let crease = Crease::inline(
        2..6,
        FoldPlaceholder::test(),
        |_, _, _, _, _| div(),
        |_, _, _, _| div(),
    );
    assert!(matches!(
        crease,
        Crease::Inline {
            render_toggle: Some(_),
            render_trailer: Some(_),
            metadata: None,
            ..
        }
    ));
}

#[test]
fn crease_inline_with_metadata_preserves_callbacks() {
    let metadata = CreaseMetadata {
        icon_path: "icons/fold.svg".into(),
        label: "Region".into(),
    };
    let crease = Crease::inline(
        2..6,
        FoldPlaceholder::test(),
        |_, _, _, _, _| div(),
        |_, _, _, _| div(),
    )
    .with_metadata(metadata.clone());
    assert_eq!(crease.metadata(), Some(&metadata));
    assert!(matches!(
        crease,
        Crease::Inline {
            render_toggle: Some(_),
            render_trailer: Some(_),
            ..
        }
    ));
}

#[test]
fn crease_metadata_clone_equals_original() {
    let metadata = CreaseMetadata {
        icon_path: "icons/fold.svg".into(),
        label: "Folded".into(),
    };
    assert_eq!(metadata.clone(), metadata);
}

#[test]
fn crease_metadata_fields_are_accessible() {
    let metadata = CreaseMetadata {
        icon_path: "icons/fold.svg".into(),
        label: "Folded".into(),
    };
    assert_eq!(metadata.icon_path.to_string(), "icons/fold.svg");
    assert_eq!(metadata.label.to_string(), "Folded");
}

#[test]
fn fold_placeholder_default_properties() {
    let placeholder = FoldPlaceholder::default();
    assert!(placeholder.constrain_width);
    assert!(placeholder.merge_adjacent);
    assert!(placeholder.type_tag.is_none());
    assert!(placeholder.collapsed_text.is_none());
}

#[test]
fn fold_placeholder_test_properties() {
    let placeholder = FoldPlaceholder::test();
    assert!(placeholder.constrain_width);
    assert!(placeholder.merge_adjacent);
    assert!(placeholder.type_tag.is_none());
    assert!(placeholder.collapsed_text.is_none());
}

#[test]
fn fold_placeholder_clone_compares_equal() {
    let placeholder = FoldPlaceholder::test();
    assert!(placeholder == placeholder.clone());
}

#[test]
fn fold_placeholder_default_clone_compares_equal() {
    let placeholder = FoldPlaceholder::default();
    assert!(placeholder == placeholder.clone());
}

#[test]
fn fold_placeholder_differs_after_collapsed_text_change() {
    let mut placeholder = FoldPlaceholder::test();
    placeholder.collapsed_text = Some("...".into());
    assert!(placeholder != FoldPlaceholder::test());
}

#[test]
fn fold_placeholder_differs_after_constrain_width_change() {
    let mut placeholder = FoldPlaceholder::default();
    placeholder.constrain_width = false;
    assert!(placeholder != FoldPlaceholder::default());
}

#[test]
fn fold_placeholder_differs_after_merge_adjacent_change() {
    let mut placeholder = FoldPlaceholder::default();
    placeholder.merge_adjacent = false;
    assert!(placeholder != FoldPlaceholder::default());
}

#[test]
fn fold_placeholder_debug_mentions_configuration() {
    let mut placeholder = FoldPlaceholder::test();
    placeholder.collapsed_text = Some("folded".into());
    let debug = format!("{placeholder:?}");
    assert!(debug.contains("constrain_width"));
    assert!(debug.contains("folded"));
}

#[test]
fn crease_block_style_variants_compare() {
    assert_ne!(BlockStyle::Fixed, BlockStyle::Flex);
    assert_ne!(BlockStyle::Flex, BlockStyle::Spacer);
    assert_ne!(BlockStyle::Spacer, BlockStyle::Sticky);
}

#[test]
fn crease_simple_with_spacer_style_range_is_cloneable() {
    let crease = Crease::simple(0..0, FoldPlaceholder::test());
    let cloned = crease.clone();
    assert_eq!(cloned.range(), &(0..0));
    assert_eq!(crease.range(), &(0..0));
}

#[test]
fn crease_inline_with_empty_range_preserves_range() {
    let crease = Crease::inline(
        5..5,
        FoldPlaceholder::test(),
        |_, _, _, _, _| div(),
        |_, _, _, _| div(),
    );
    assert_eq!(crease.range(), &(5..5));
}
