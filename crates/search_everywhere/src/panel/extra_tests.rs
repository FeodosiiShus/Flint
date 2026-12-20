use super::*;

macro_rules! preview_position_cases {
    ($($name:ident: $dock:expr => $position:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(preview_position_for_dock($dock), $position);
            }
        )*
    };
}

preview_position_cases!(
    preview_position_bottom_dock_is_right: DockPosition::Bottom => PanelPreviewPosition::Right,
    preview_position_left_dock_is_below: DockPosition::Left => PanelPreviewPosition::Below,
    preview_position_right_dock_is_below: DockPosition::Right => PanelPreviewPosition::Below,
);

#[test]
fn default_deploy_search_does_not_need_project_search_view() {
    assert!(!needs_project_search_view(&DeploySearch::default()));
}

#[test]
fn deploy_search_with_replace_enabled_needs_project_search_view() {
    let action = DeploySearch {
        replace_enabled: true,
        ..Default::default()
    };
    assert!(needs_project_search_view(&action));
}

#[test]
fn deploy_search_with_included_files_needs_project_search_view() {
    let action = DeploySearch {
        included_files: Some("*.rs".to_string()),
        ..Default::default()
    };
    assert!(needs_project_search_view(&action));
}

#[test]
fn deploy_search_with_excluded_files_needs_project_search_view() {
    let action = DeploySearch {
        excluded_files: Some("target/**".to_string()),
        ..Default::default()
    };
    assert!(needs_project_search_view(&action));
}

#[test]
fn deploy_search_with_regex_true_needs_project_search_view() {
    let action = DeploySearch {
        regex: Some(true),
        ..Default::default()
    };
    assert!(needs_project_search_view(&action));
}

#[test]
fn deploy_search_with_regex_false_needs_project_search_view() {
    let action = DeploySearch {
        regex: Some(false),
        ..Default::default()
    };
    assert!(needs_project_search_view(&action));
}

#[test]
fn deploy_search_with_case_sensitive_needs_project_search_view() {
    let action = DeploySearch {
        case_sensitive: Some(true),
        ..Default::default()
    };
    assert!(needs_project_search_view(&action));
}

#[test]
fn deploy_search_with_whole_word_needs_project_search_view() {
    let action = DeploySearch {
        whole_word: Some(true),
        ..Default::default()
    };
    assert!(needs_project_search_view(&action));
}

#[test]
fn deploy_search_with_include_ignored_needs_project_search_view() {
    let action = DeploySearch {
        include_ignored: Some(true),
        ..Default::default()
    };
    assert!(needs_project_search_view(&action));
}

#[test]
fn deploy_search_with_only_query_stays_in_search_panel() {
    let action = DeploySearch {
        query: Some("needle".to_string()),
        ..Default::default()
    };
    assert!(!needs_project_search_view(&action));
}

#[test]
fn deploy_search_with_empty_query_stays_in_search_panel() {
    let action = DeploySearch {
        query: Some(String::new()),
        ..Default::default()
    };
    assert!(!needs_project_search_view(&action));
}

#[test]
fn search_panel_activation_priority_is_five() {
    assert_eq!(SEARCH_PANEL_ACTIVATION_PRIORITY, 5);
}
