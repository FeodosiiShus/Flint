use gpui::SharedString;
use pretty_assertions::assert_eq;

use super::{
    DisplayRow, RawUsage, USAGES_PAGE_SIZE, UsageAccess, UsageFilters, UsageScope, UsagesModel,
};

fn raw_usage(location: usize, row: u32, access: UsageAccess) -> RawUsage<usize> {
    RawUsage {
        location,
        worktree_order: 0,
        file_path: SharedString::new_static("a.ts"),
        file_name: SharedString::new_static("a.ts"),
        row,
        column: 0,
        offset: row as usize * 100,
        line_text: SharedString::new_static("foo"),
        match_range: 0..3,
        syntax_highlights: Vec::new(),
        structure: Vec::new(),
        access,
        is_import: false,
        is_comment: false,
        is_origin: false,
        in_project: true,
        in_open_file: false,
        in_current_file: false,
    }
}

fn model(raw_usages: Vec<RawUsage<usize>>) -> UsagesModel<usize> {
    UsagesModel::new(
        raw_usages,
        UsageScope::ProjectFiles,
        UsageFilters::default(),
    )
}

#[test]
fn initial_selection_chooses_the_row_after_the_origin() {
    let origin_first = model(vec![
        RawUsage {
            is_origin: true,
            ..raw_usage(0, 0, UsageAccess::Unknown)
        },
        raw_usage(1, 1, UsageAccess::Unknown),
    ]);
    assert_eq!(origin_first.initial_selection(), Some(1));

    let origin_middle = model(vec![
        raw_usage(0, 0, UsageAccess::Unknown),
        RawUsage {
            is_origin: true,
            ..raw_usage(1, 1, UsageAccess::Unknown)
        },
        raw_usage(2, 2, UsageAccess::Unknown),
    ]);
    assert_eq!(origin_middle.initial_selection(), Some(2));

    let origin_second = model(vec![
        raw_usage(0, 0, UsageAccess::Unknown),
        RawUsage {
            is_origin: true,
            ..raw_usage(1, 1, UsageAccess::Unknown)
        },
    ]);
    assert_eq!(origin_second.initial_selection(), Some(0));

    let origin_only = model(vec![RawUsage {
        is_origin: true,
        ..raw_usage(0, 0, UsageAccess::Unknown)
    }]);
    assert_eq!(origin_only.initial_selection(), Some(0));

    assert_eq!(model(Vec::new()).initial_selection(), None);
}

#[test]
fn initial_selection_skips_a_filtered_out_row_at_the_end() {
    let filters = UsageFilters {
        show_write_access: false,
        ..UsageFilters::default()
    };
    let mut origin_in_middle = model(vec![
        raw_usage(0, 0, UsageAccess::Unknown),
        RawUsage {
            is_origin: true,
            ..raw_usage(1, 1, UsageAccess::Read)
        },
        raw_usage(2, 2, UsageAccess::Write),
    ]);
    origin_in_middle.set_filters(filters);
    assert_eq!(
        origin_in_middle.display_rows(),
        &[
            DisplayRow::Usage(0),
            DisplayRow::Usage(1),
            DisplayRow::FilteredOut(1),
        ]
    );
    assert_eq!(origin_in_middle.initial_selection(), Some(0));

    let mut origin_alone = model(vec![
        RawUsage {
            is_origin: true,
            ..raw_usage(0, 0, UsageAccess::Read)
        },
        raw_usage(1, 1, UsageAccess::Write),
    ]);
    origin_alone.set_filters(filters);
    assert_eq!(
        origin_alone.display_rows(),
        &[DisplayRow::Usage(0), DisplayRow::FilteredOut(1)]
    );
    assert_eq!(origin_alone.initial_selection(), Some(0));
}

#[test]
fn initial_selection_skips_an_out_of_scope_row_at_the_end() {
    let origin_in_middle = model(vec![
        raw_usage(0, 0, UsageAccess::Unknown),
        RawUsage {
            is_origin: true,
            ..raw_usage(1, 1, UsageAccess::Unknown)
        },
        RawUsage {
            in_project: false,
            ..raw_usage(2, 2, UsageAccess::Unknown)
        },
    ]);
    assert_eq!(
        origin_in_middle.display_rows(),
        &[
            DisplayRow::Usage(0),
            DisplayRow::Usage(1),
            DisplayRow::OutOfScope(1),
        ]
    );
    assert_eq!(origin_in_middle.initial_selection(), Some(0));

    let origin_alone = model(vec![
        RawUsage {
            is_origin: true,
            ..raw_usage(0, 0, UsageAccess::Unknown)
        },
        RawUsage {
            in_project: false,
            ..raw_usage(1, 1, UsageAccess::Unknown)
        },
    ]);
    assert_eq!(
        origin_alone.display_rows(),
        &[DisplayRow::Usage(0), DisplayRow::OutOfScope(1)]
    );
    assert_eq!(origin_alone.initial_selection(), Some(0));
}

#[test]
fn initial_selection_skips_more_usages_at_the_end() {
    let mut raw_usages = (0..=USAGES_PAGE_SIZE)
        .map(|index| raw_usage(index, index as u32, UsageAccess::Unknown))
        .collect::<Vec<_>>();
    raw_usages[USAGES_PAGE_SIZE / 2].is_origin = true;
    let origin_in_middle = model(raw_usages);
    assert_eq!(
        origin_in_middle.display_rows().last(),
        Some(&DisplayRow::MoreUsages)
    );
    assert_eq!(
        origin_in_middle.initial_selection(),
        Some(USAGES_PAGE_SIZE / 2 + 1)
    );

    let mut raw_usages = (0..=USAGES_PAGE_SIZE)
        .map(|index| raw_usage(index, index as u32, UsageAccess::Unknown))
        .collect::<Vec<_>>();
    raw_usages[USAGES_PAGE_SIZE - 1].is_origin = true;
    let origin_at_the_end_of_the_page = model(raw_usages);
    assert_eq!(
        origin_at_the_end_of_the_page.display_rows().last(),
        Some(&DisplayRow::MoreUsages)
    );
    assert_eq!(origin_at_the_end_of_the_page.initial_selection(), Some(0));
}
