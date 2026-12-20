use super::*;
use gpui::{TestAppContext, VisualTestContext};
use project::{FakeFs, Project};
use serde_json::json;
use std::time::Duration;
use util::{path, rel_path::rel_path};
use workspace::{AppState, MultiWorkspace, Workspace};

fn init_test(cx: &mut TestAppContext) -> Arc<AppState> {
    cx.update(|cx| {
        let state = AppState::test(cx);
        crate::init(cx);
        editor::init(cx);
        state
    })
}

async fn outline_workspace<'a>(
    source: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, Entity<Editor>, &'a mut VisualTestContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/dir"), json!({ "a.rs": source }))
        .await;
    let project = Project::test(fs, [path!("/dir").as_ref()], cx).await;
    project.read_with(cx, |project, _| {
        project.languages().add(language::rust_lang());
    });
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = cx.read(|cx| multi_workspace.read(cx).workspace().clone());
    let worktree_id = workspace.update(cx, |workspace, cx| {
        workspace.project().update(cx, |project, cx| {
            project.worktrees(cx).next().unwrap().read(cx).id()
        })
    });
    let _buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer(path!("/dir/a.rs"), cx)
        })
        .await
        .unwrap();
    let editor = workspace
        .update_in(cx, |workspace, window, cx| {
            workspace.open_path((worktree_id, rel_path("a.rs")), None, true, window, cx)
        })
        .await
        .unwrap()
        .downcast::<Editor>()
        .unwrap();
    (workspace, editor, cx)
}

fn open_outline_view(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Entity<Picker<OutlineViewDelegate>> {
    cx.dispatch_action(zed_actions::outline::ToggleOutline);
    cx.executor().advance_clock(Duration::from_millis(200));
    workspace.update(cx, |workspace, cx| {
        workspace
            .active_modal::<OutlineView>(cx)
            .expect("outline modal is open")
            .read(cx)
            .picker
            .clone()
    })
}

fn outline_names(
    picker: &Entity<Picker<OutlineViewDelegate>>,
    cx: &mut VisualTestContext,
) -> Vec<String> {
    picker.read_with(cx, |picker, _| {
        let items = &picker.delegate.outline.items;
        picker
            .delegate
            .matches
            .iter()
            .map(|hit| items[hit.candidate_id()].text.to_string())
            .collect()
    })
}

fn selected_outline_name(
    picker: &Entity<Picker<OutlineViewDelegate>>,
    cx: &mut VisualTestContext,
) -> Option<String> {
    picker.read_with(cx, |picker, _| {
        let delegate = &picker.delegate;
        let entry = delegate.matches.get(delegate.selected_match_index)?;
        Some(
            delegate
                .outline
                .items
                .get(entry.candidate_id())?
                .text
                .to_string(),
        )
    })
}

fn outline_item_depths(
    picker: &Entity<Picker<OutlineViewDelegate>>,
    cx: &mut VisualTestContext,
) -> Vec<(String, usize)> {
    picker.read_with(cx, |picker, _| {
        picker
            .delegate
            .outline
            .items
            .iter()
            .map(|item| (item.text.to_string(), item.depth))
            .collect()
    })
}

fn set_caret(editor: &Entity<Editor>, row: u32, cx: &mut VisualTestContext) {
    editor.update_in(cx, |editor, window, cx| {
        editor.change_selections(SelectionEffects::no_scroll(), window, cx, |selections| {
            selections.select_ranges([rope::Point::new(row, 0)..rope::Point::new(row, 0)]);
        });
    });
}

fn caret_row(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> u32 {
    let selections = editor.update(cx, |editor, cx| {
        editor
            .selections
            .all::<rope::Point>(&editor.display_snapshot(cx))
            .into_iter()
            .map(|selection| selection.start..selection.end)
            .collect::<Vec<_>>()
    });
    assert_eq!(selections.len(), 1, "expected single selection");
    let selection = &selections[0];
    assert_eq!(selection.start, selection.end, "expected caret");
    selection.start.row
}

fn highlighted_display_rows(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<u32> {
    editor.update_in(cx, |editor, window, cx| {
        editor
            .highlighted_display_rows(window, cx)
            .into_keys()
            .map(|row| row.0)
            .collect()
    })
}

async fn run_query_actions(
    picker: &Entity<Picker<OutlineViewDelegate>>,
    query: &str,
    cx: &mut VisualTestContext,
) {
    picker
        .update_in(cx, |picker, window, cx| {
            picker
                .delegate
                .update_matches(query.to_string(), window, cx)
        })
        .await;
    cx.run_until_parked();
}

const SYMBOLS_SOURCE: &str = "struct Alpha {\n    alpha_field: i32,\n}\nstruct Beta {\n    beta_field: i32,\n}\nstruct Gamma {\n    gamma_field: i32,\n}\n";

async fn query_names_for(source: &str, query: &str, cx: &mut TestAppContext) -> Vec<String> {
    let (workspace, _editor, cx) = outline_workspace(source, cx).await;
    let picker = open_outline_view(&workspace, cx);
    run_query_actions(&picker, query, cx).await;
    outline_names(&picker, cx)
}

macro_rules! query_cases {
    ($($name:ident: $source:expr, $query:expr, $expected:expr;)*) => {
        $(
            #[gpui::test]
            async fn $name(cx: &mut TestAppContext) {
                let mut actual = query_names_for($source, $query, cx).await;
                actual.sort();
                let expected_slice: &[&str] = $expected;
                let mut expected: Vec<String> = expected_slice
                    .iter()
                    .map(|name| (*name).to_string())
                    .collect();
                expected.sort();
                assert_eq!(actual, expected);
            }
        )*
    };
}

query_cases! {
    outline_query_unique_alpha_field_with_ancestor: SYMBOLS_SOURCE, "alpha_field", &["alpha_field", "struct Alpha"];
    outline_query_unique_beta_field_with_ancestor: SYMBOLS_SOURCE, "beta_field", &["beta_field", "struct Beta"];
    outline_query_unique_gamma_field_with_ancestor: SYMBOLS_SOURCE, "gamma_field", &["gamma_field", "struct Gamma"];
    outline_query_struct_beta: SYMBOLS_SOURCE, "struct Beta", &["struct Beta", "beta_field"];
    outline_query_struct_alpha: SYMBOLS_SOURCE, "struct Alpha", &["struct Alpha", "alpha_field"];
    outline_query_struct_gamma: SYMBOLS_SOURCE, "struct Gamma", &["struct Gamma", "gamma_field"];
    outline_query_struct_keyword_matches_all_structs: SYMBOLS_SOURCE, "struct", &["struct Alpha", "struct Beta", "struct Gamma"];
    outline_query_field_keyword_matches_all_fields_and_ancestors: SYMBOLS_SOURCE, "field", &["alpha_field", "beta_field", "gamma_field", "struct Alpha", "struct Beta", "struct Gamma"];
    outline_query_lowercase_alpha_matches_alpha_symbols: SYMBOLS_SOURCE, "alpha", &["struct Alpha", "alpha_field"];
    outline_query_lowercase_beta_matches_beta_symbols: SYMBOLS_SOURCE, "beta", &["struct Beta", "beta_field"];
    outline_query_lowercase_gamma_matches_gamma_symbols: SYMBOLS_SOURCE, "gamma", &["struct Gamma", "gamma_field"];
    outline_query_letter_s_matches_struct_headers: SYMBOLS_SOURCE, "s", &["struct Alpha", "struct Beta", "struct Gamma"];
    outline_query_empty_matches_every_item: SYMBOLS_SOURCE, "", &["struct Alpha", "alpha_field", "struct Beta", "beta_field", "struct Gamma", "gamma_field"];
    outline_query_unknown_letters_match_nothing: SYMBOLS_SOURCE, "zzz", &[] as &[&str];
    outline_query_unknown_letters_q_matches_nothing: SYMBOLS_SOURCE, "qqq", &[] as &[&str];
    outline_query_letter_a_matches_struct_headers: SYMBOLS_SOURCE, "a", &["struct Alpha", "struct Beta", "struct Gamma"];
}

macro_rules! query_selection_cases {
    ($($name:ident: $query:expr, $expected:expr;)*) => {
        $(
            #[gpui::test]
            async fn $name(cx: &mut TestAppContext) {
                let (workspace, _editor, cx) = outline_workspace(SYMBOLS_SOURCE, cx).await;
                let picker = open_outline_view(&workspace, cx);
                run_query_actions(&picker, $query, cx).await;
                assert_eq!(
                    selected_outline_name(&picker, cx).as_deref(),
                    Some($expected)
                );
            }
        )*
    };
}

query_selection_cases! {
    outline_query_selects_unique_alpha_field: "alpha_field", "alpha_field";
    outline_query_selects_unique_beta_field: "beta_field", "beta_field";
    outline_query_selects_unique_gamma_field: "gamma_field", "gamma_field";
    outline_query_selects_exact_struct_beta: "struct Beta", "struct Beta";
    outline_query_selects_exact_struct_gamma: "struct Gamma", "struct Gamma";
}

#[gpui::test]
async fn outline_query_with_no_matches_selects_nothing(cx: &mut TestAppContext) {
    let (workspace, _editor, cx) = outline_workspace(SYMBOLS_SOURCE, cx).await;
    let picker = open_outline_view(&workspace, cx);
    run_query_actions(&picker, "zzz", cx).await;
    picker.read_with(cx, |picker, _| {
        assert!(picker.delegate.matches.is_empty());
        assert_eq!(picker.delegate.selected_match_index, 0);
    });
}

const CURSOR_SOURCE: &str =
    "struct Alpha {\nfield_one: i32,\nfield_two: i32,\n}\nstruct Beta {\nfield_three: i32,\n}\n\n";

macro_rules! cursor_selection_cases {
    ($($name:ident: $row:expr, $expected:expr;)*) => {
        $(
            #[gpui::test]
            async fn $name(cx: &mut TestAppContext) {
                let (workspace, editor, cx) = outline_workspace(CURSOR_SOURCE, cx).await;
                set_caret(&editor, $row, cx);
                let picker = open_outline_view(&workspace, cx);
                cx.run_until_parked();
                assert_eq!(
                    selected_outline_name(&picker, cx).as_deref(),
                    Some($expected)
                );
            }
        )*
    };
}

cursor_selection_cases! {
    outline_empty_query_at_struct_header_selects_struct: 0, "struct Alpha";
    outline_empty_query_at_first_field_selects_field: 1, "field_one";
    outline_empty_query_at_second_field_selects_field: 2, "field_two";
    outline_empty_query_at_second_struct_header_selects_struct: 4, "struct Beta";
    outline_empty_query_at_nested_field_selects_field: 5, "field_three";
    outline_empty_query_blank_row_falls_back_to_first_item: 7, "struct Alpha";
}

#[derive(Copy, Clone)]
enum OutlineAction {
    Next,
    Previous,
    Confirm,
}

fn dispatch_outline_action(action: OutlineAction, cx: &mut VisualTestContext) {
    match action {
        OutlineAction::Next => cx.dispatch_action(menu::SelectNext),
        OutlineAction::Previous => cx.dispatch_action(menu::SelectPrevious),
        OutlineAction::Confirm => cx.dispatch_action(menu::Confirm),
    }
    cx.run_until_parked();
}

async fn confirm_caret_row(
    source: &str,
    initial_row: u32,
    actions: &[OutlineAction],
    cx: &mut TestAppContext,
) -> u32 {
    let (workspace, editor, cx) = outline_workspace(source, cx).await;
    set_caret(&editor, initial_row, cx);
    let _picker = open_outline_view(&workspace, cx);
    cx.run_until_parked();
    for &action in actions {
        dispatch_outline_action(action, cx);
    }
    caret_row(&editor, cx)
}

macro_rules! confirm_navigation_cases {
    ($($name:ident: $row:expr, $actions:expr, $expected_row:expr;)*) => {
        $(
            #[gpui::test]
            async fn $name(cx: &mut TestAppContext) {
                assert_eq!(
                    confirm_caret_row(CURSOR_SOURCE, $row, $actions, cx).await,
                    $expected_row
                );
            }
        )*
    };
}

confirm_navigation_cases! {
    outline_confirm_at_struct_header_moves_to_header: 0, &[OutlineAction::Confirm], 0;
    outline_confirm_after_next_moves_to_first_field: 0, &[OutlineAction::Next, OutlineAction::Confirm], 1;
    outline_confirm_after_two_next_moves_to_second_field: 0, &[OutlineAction::Next, OutlineAction::Next, OutlineAction::Confirm], 2;
    outline_confirm_after_three_next_moves_to_second_struct: 0, &[OutlineAction::Next, OutlineAction::Next, OutlineAction::Next, OutlineAction::Confirm], 4;
    outline_confirm_after_four_next_moves_to_third_field: 0, &[OutlineAction::Next, OutlineAction::Next, OutlineAction::Next, OutlineAction::Next, OutlineAction::Confirm], 5;
    outline_confirm_from_first_field_previous_moves_to_struct: 1, &[OutlineAction::Previous, OutlineAction::Confirm], 0;
    outline_confirm_from_second_field_next_moves_to_second_struct: 2, &[OutlineAction::Next, OutlineAction::Confirm], 4;
    outline_confirm_from_second_field_previous_previous_moves_to_struct: 2, &[OutlineAction::Previous, OutlineAction::Previous, OutlineAction::Confirm], 0;
    outline_confirm_from_second_struct_moves_to_second_struct: 4, &[OutlineAction::Confirm], 4;
    outline_confirm_from_nested_field_moves_to_nested_field: 5, &[OutlineAction::Confirm], 5;
    outline_confirm_from_nested_field_previous_next_returns: 5, &[OutlineAction::Previous, OutlineAction::Next, OutlineAction::Confirm], 5;
    outline_confirm_from_blank_fallback_moves_to_first_struct: 7, &[OutlineAction::Confirm], 0;
    outline_confirm_from_blank_after_next_moves_to_first_field: 7, &[OutlineAction::Next, OutlineAction::Confirm], 1;
    outline_confirm_after_next_previous_moves_to_struct: 0, &[OutlineAction::Next, OutlineAction::Previous, OutlineAction::Confirm], 0;
    outline_confirm_after_next_next_previous_moves_to_first_field: 0, &[OutlineAction::Next, OutlineAction::Next, OutlineAction::Previous, OutlineAction::Confirm], 1;
    outline_confirm_from_second_struct_after_previous_moves_to_second_field: 4, &[OutlineAction::Previous, OutlineAction::Confirm], 2;
}

#[gpui::test]
async fn outline_navigation_updates_highlighted_rows(cx: &mut TestAppContext) {
    let (workspace, editor, cx) = outline_workspace(CURSOR_SOURCE, cx).await;
    set_caret(&editor, 0, cx);
    let _picker = open_outline_view(&workspace, cx);
    cx.run_until_parked();
    assert!(highlighted_display_rows(&editor, cx).is_empty());
    cx.dispatch_action(menu::SelectNext);
    cx.run_until_parked();
    assert_eq!(highlighted_display_rows(&editor, cx), vec![1]);
    cx.dispatch_action(menu::SelectNext);
    cx.run_until_parked();
    assert_eq!(highlighted_display_rows(&editor, cx), vec![2]);
}

#[gpui::test]
async fn outline_navigation_to_struct_highlights_all_struct_rows(cx: &mut TestAppContext) {
    let (workspace, editor, cx) = outline_workspace(CURSOR_SOURCE, cx).await;
    set_caret(&editor, 0, cx);
    let _picker = open_outline_view(&workspace, cx);
    cx.run_until_parked();
    cx.dispatch_action(menu::SelectNext);
    cx.run_until_parked();
    cx.dispatch_action(menu::SelectNext);
    cx.run_until_parked();
    cx.dispatch_action(menu::SelectNext);
    cx.run_until_parked();
    assert_eq!(highlighted_display_rows(&editor, cx), vec![4, 5, 6]);
}

#[gpui::test]
async fn outline_cancel_closes_modal_without_moving_caret(cx: &mut TestAppContext) {
    let (workspace, editor, cx) = outline_workspace(CURSOR_SOURCE, cx).await;
    set_caret(&editor, 1, cx);
    let _picker = open_outline_view(&workspace, cx);
    cx.run_until_parked();
    cx.dispatch_action(menu::SelectNext);
    cx.run_until_parked();
    cx.dispatch_action(menu::Cancel);
    cx.run_until_parked();
    assert!(!workspace.read_with(cx, |workspace, cx| {
        workspace.active_modal::<OutlineView>(cx).is_some()
    }));
    assert_eq!(caret_row(&editor, cx), 1);
    assert!(highlighted_display_rows(&editor, cx).is_empty());
}

#[gpui::test]
async fn outline_confirm_closes_modal_and_clears_highlights(cx: &mut TestAppContext) {
    let (workspace, editor, cx) = outline_workspace(CURSOR_SOURCE, cx).await;
    set_caret(&editor, 0, cx);
    let _picker = open_outline_view(&workspace, cx);
    cx.run_until_parked();
    cx.dispatch_action(menu::SelectNext);
    cx.run_until_parked();
    assert_eq!(highlighted_display_rows(&editor, cx), vec![1]);
    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    assert!(!workspace.read_with(cx, |workspace, cx| {
        workspace.active_modal::<OutlineView>(cx).is_some()
    }));
    assert_eq!(caret_row(&editor, cx), 1);
    assert!(highlighted_display_rows(&editor, cx).is_empty());
}

#[gpui::test]
async fn outline_toggle_action_dismisses_open_modal(cx: &mut TestAppContext) {
    let (workspace, editor, cx) = outline_workspace(CURSOR_SOURCE, cx).await;
    set_caret(&editor, 1, cx);
    let _picker = open_outline_view(&workspace, cx);
    cx.run_until_parked();
    cx.dispatch_action(zed_actions::outline::ToggleOutline);
    cx.run_until_parked();
    assert!(!workspace.read_with(cx, |workspace, cx| {
        workspace.active_modal::<OutlineView>(cx).is_some()
    }));
    assert_eq!(caret_row(&editor, cx), 1);
}

#[gpui::test]
async fn outline_item_depths_place_fields_under_structs(cx: &mut TestAppContext) {
    let (workspace, _editor, cx) = outline_workspace(SYMBOLS_SOURCE, cx).await;
    let picker = open_outline_view(&workspace, cx);
    assert_eq!(
        outline_item_depths(&picker, cx),
        vec![
            ("struct Alpha".to_string(), 0),
            ("alpha_field".to_string(), 1),
            ("struct Beta".to_string(), 0),
            ("beta_field".to_string(), 1),
            ("struct Gamma".to_string(), 0),
            ("gamma_field".to_string(), 1),
        ]
    );
}

#[gpui::test]
async fn outline_match_count_matches_outline_items_for_empty_query(cx: &mut TestAppContext) {
    let (workspace, _editor, cx) = outline_workspace(SYMBOLS_SOURCE, cx).await;
    let picker = open_outline_view(&workspace, cx);
    picker.read_with(cx, |picker, _| {
        assert_eq!(picker.delegate.match_count(), 6);
        assert_eq!(
            picker.delegate.match_count(),
            picker.delegate.outline.items.len()
        );
    });
}

#[gpui::test]
async fn outline_match_count_tracks_filtered_results(cx: &mut TestAppContext) {
    let (workspace, _editor, cx) = outline_workspace(SYMBOLS_SOURCE, cx).await;
    let picker = open_outline_view(&workspace, cx);
    run_query_actions(&picker, "field", cx).await;
    picker.read_with(cx, |picker, _| {
        let real_match_count = picker
            .delegate
            .matches
            .iter()
            .filter(|entry| {
                entry
                    .as_match()
                    .is_some_and(|string_match| !string_match.positions.is_empty())
            })
            .count();
        assert_eq!(real_match_count, 3);
        assert_eq!(picker.delegate.match_count(), 6);
    });
}

#[gpui::test]
async fn outline_can_select_accepts_existing_indices(cx: &mut TestAppContext) {
    let (workspace, _editor, cx) = outline_workspace(SYMBOLS_SOURCE, cx).await;
    let picker = open_outline_view(&workspace, cx);
    let can_select = picker.update_in(cx, |picker, window, cx| {
        picker.delegate.can_select(0, window, cx) && picker.delegate.can_select(5, window, cx)
    });
    assert!(can_select);
}

#[gpui::test]
async fn outline_can_select_rejects_out_of_range_indices(cx: &mut TestAppContext) {
    let (workspace, _editor, cx) = outline_workspace(SYMBOLS_SOURCE, cx).await;
    let picker = open_outline_view(&workspace, cx);
    let can_select = picker.update_in(cx, |picker, window, cx| {
        picker.delegate.can_select(6, window, cx)
            || picker.delegate.can_select(usize::MAX, window, cx)
    });
    assert!(!can_select);
}

#[gpui::test]
async fn outline_selected_index_starts_at_deepest_symbol(cx: &mut TestAppContext) {
    let (workspace, editor, cx) = outline_workspace(CURSOR_SOURCE, cx).await;
    set_caret(&editor, 2, cx);
    let picker = open_outline_view(&workspace, cx);
    cx.run_until_parked();
    picker.read_with(cx, |picker, _| {
        assert_eq!(picker.delegate.selected_index(), 2);
    });
}

#[gpui::test]
async fn outline_selected_index_updates_after_set_selected_index(cx: &mut TestAppContext) {
    let (workspace, _editor, cx) = outline_workspace(SYMBOLS_SOURCE, cx).await;
    let picker = open_outline_view(&workspace, cx);
    picker.update_in(cx, |picker, window, cx| {
        <OutlineViewDelegate as PickerDelegate>::set_selected_index(
            &mut picker.delegate,
            4,
            window,
            cx,
        );
    });
    picker.read_with(cx, |picker, _| {
        assert_eq!(picker.delegate.selected_index(), 4);
    });
}

#[gpui::test]
async fn outline_placeholder_text_mentions_buffer_symbols(cx: &mut TestAppContext) {
    let (workspace, _editor, cx) = outline_workspace(SYMBOLS_SOURCE, cx).await;
    let picker = open_outline_view(&workspace, cx);
    let placeholder = picker.update_in(cx, |picker, window, cx| {
        picker.delegate.placeholder_text(window, cx).to_string()
    });
    assert_eq!(placeholder, "Search buffer symbols...");
}

#[test]
fn outline_delegate_name_is_outline_view() {
    assert_eq!(
        <OutlineViewDelegate as PickerDelegate>::name(),
        "outline view"
    );
}
