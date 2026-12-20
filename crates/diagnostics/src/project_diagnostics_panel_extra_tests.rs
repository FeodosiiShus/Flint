use super::*;

macro_rules! visible_problem_count_cases {
    ($($name:ident: $errors:expr, $warnings:expr, $include:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let summary = DiagnosticSummary {
                    error_count: $errors,
                    warning_count: $warnings,
                };
                assert_eq!(visible_problem_count(summary, $include), $expected);
            }
        )*
    };
}

visible_problem_count_cases! {
    visible_count_empty_without_warnings: 0, 0, false, 0;
    visible_count_empty_with_warnings: 0, 0, true, 0;
    visible_count_one_error_without_warnings: 1, 0, false, 1;
    visible_count_one_error_with_warnings: 1, 0, true, 1;
    visible_count_five_errors_without_warnings: 5, 0, false, 5;
    visible_count_five_errors_with_warnings: 5, 0, true, 5;
    visible_count_warning_only_hidden: 0, 1, false, 0;
    visible_count_warning_only_shown: 0, 1, true, 1;
    visible_count_three_warnings_hidden: 0, 3, false, 0;
    visible_count_three_warnings_shown: 0, 3, true, 3;
    visible_count_error_and_warning_hidden: 1, 1, false, 1;
    visible_count_error_and_warning_shown: 1, 1, true, 2;
    visible_count_mixed_counts_hidden: 4, 7, false, 4;
    visible_count_mixed_counts_shown: 4, 7, true, 11;
    visible_count_large_errors_hidden: 100, 250, false, 100;
    visible_count_large_errors_shown: 100, 250, true, 350;
    visible_count_zero_errors_many_warnings_hidden: 0, 99, false, 0;
    visible_count_zero_errors_many_warnings_shown: 0, 99, true, 99;
    visible_count_many_errors_zero_warnings_hidden: 99, 0, false, 99;
    visible_count_many_errors_zero_warnings_shown: 99, 0, true, 99;
    visible_count_single_warning_each_way: 1, 2, false, 1;
    visible_count_single_warning_each_way_shown: 1, 2, true, 3;
}

#[test]
fn problems_tab_all_contains_file_and_project() {
    assert_eq!(ProblemsTab::ALL.len(), 2);
    assert!(ProblemsTab::ALL.contains(&ProblemsTab::File));
    assert!(ProblemsTab::ALL.contains(&ProblemsTab::Project));
}

#[test]
fn problems_tab_all_order_is_file_then_project() {
    assert_eq!(ProblemsTab::ALL, [ProblemsTab::File, ProblemsTab::Project]);
}

#[test]
fn problems_tab_file_title_is_file() {
    assert_eq!(ProblemsTab::File.title(), "File");
}

#[test]
fn problems_tab_project_title_is_project() {
    assert_eq!(ProblemsTab::Project.title(), "Project");
}

#[test]
fn problems_tab_file_element_id_is_stable() {
    assert_eq!(ProblemsTab::File.element_id(), "problems-tab-file");
}

#[test]
fn problems_tab_project_element_id_is_stable() {
    assert_eq!(ProblemsTab::Project.element_id(), "problems-tab-project");
}

#[test]
fn problems_tab_element_ids_are_distinct() {
    assert_ne!(
        ProblemsTab::File.element_id(),
        ProblemsTab::Project.element_id()
    );
}

#[test]
fn problems_tab_titles_are_distinct() {
    assert_ne!(ProblemsTab::File.title(), ProblemsTab::Project.title());
}

#[test]
fn empty_state_no_selected_file_has_title() {
    assert_eq!(
        EmptyState::no_selected_file().title.as_ref(),
        NO_SELECTED_FILE_TEXT
    );
}

#[test]
fn empty_state_no_selected_file_has_no_detail() {
    assert_eq!(EmptyState::no_selected_file().detail, None);
}

#[test]
fn empty_state_no_selected_file_is_never_filtered_out_detail() {
    assert_ne!(
        EmptyState::no_selected_file().detail,
        Some(PROBLEMS_FILTERED_OUT_TEXT)
    );
}

#[test]
fn panel_key_and_persistent_name_match_constant() {
    assert_eq!(
        ProjectDiagnosticsPanel::persistent_name(),
        PROJECT_DIAGNOSTICS_PANEL_KEY
    );
    assert_eq!(
        ProjectDiagnosticsPanel::panel_key(),
        PROJECT_DIAGNOSTICS_PANEL_KEY
    );
}

#[test]
fn panel_key_constant_is_project_diagnostics_panel() {
    assert_eq!(PROJECT_DIAGNOSTICS_PANEL_KEY, "ProjectDiagnosticsPanel");
}

#[test]
fn panel_activation_priority_is_three() {
    assert_eq!(PROJECT_DIAGNOSTICS_PANEL_ACTIVATION_PRIORITY, 3);
}

#[test]
fn no_selected_file_text_is_actionable() {
    assert_eq!(NO_SELECTED_FILE_TEXT, "Open file in editor to see problems");
}

#[test]
fn problems_filtered_out_text_is_explanatory() {
    assert_eq!(PROBLEMS_FILTERED_OUT_TEXT, "Problems could be filtered out");
}

#[test]
fn panel_metrics_constants_are_non_zero() {
    assert!(TAB_PROBLEM_COUNT_GAP > Pixels::ZERO);
    assert!(TAB_HORIZONTAL_PADDING > Pixels::ZERO);
    assert!(TAB_UNDERLINE_HEIGHT > Pixels::ZERO);
}
