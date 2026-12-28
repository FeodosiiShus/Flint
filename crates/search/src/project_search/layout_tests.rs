use gpui::{TestAppContext, UpdateGlobal as _, VisualTestContext};
use serde_json::json;
use settings::SettingsStore;
use util::path;
use workspace::Item as _;

use super::SearchMode;
use super::tests::{
    SearchBarTest, dispatch_replace_all, init_test, read_files, set_search_inputs,
    setup_search_bar_test,
};

fn draw_project_search(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn draw_project_search_until_layout_settles(cx: &mut VisualTestContext) {
    for _ in 0..6 {
        draw_project_search(cx);
        let scheduled = cx.update(|window, cx| window.simulate_next_frame(cx));
        if scheduled == 0 {
            break;
        }
    }
}

#[gpui::test]
async fn the_project_search_bar_stacks_its_buttons_in_a_narrow_pane(cx: &mut TestAppContext) {
    init_test(cx);
    let SearchBarTest { cx, .. } =
        &mut setup_search_bar_test(json!({ "one.txt": "one" }), cx).await;
    for width in [360., 1200.] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(600.)));
        draw_project_search_until_layout_settles(cx);
        let field = cx
            .debug_bounds("project-search-query")
            .expect("query field is drawn");
        let nav = cx
            .debug_bounds("ICON-ChevronLeft")
            .expect("navigation is drawn");
        if width < 700. {
            assert!(
                nav.top() >= field.bottom(),
                "a narrow bar puts the buttons and the count on a row of their own: field {field:?}, nav {nav:?}"
            );
            assert!(
                nav.right() <= gpui::px(width),
                "the narrow bar keeps its buttons inside the window"
            );
        } else {
            assert!(
                nav.top() < field.bottom(),
                "a wide bar keeps the buttons beside the field"
            );
        }
    }
}

#[gpui::test]
async fn the_options_of_an_empty_search_fit_a_narrow_pane(cx: &mut TestAppContext) {
    init_test(cx);
    let SearchBarTest { cx, .. } =
        &mut setup_search_bar_test(json!({ "one.txt": "one" }), cx).await;
    cx.simulate_resize(gpui::size(gpui::px(270.), gpui::px(600.)));
    draw_project_search_until_layout_settles(cx);

    let options = cx
        .debug_bounds("project-search-options")
        .expect("the options are drawn");
    assert!(
        options.left() >= gpui::px(8.) && options.right() <= gpui::px(262.),
        "{options:?}"
    );
}

#[gpui::test]
async fn a_wrong_path_marks_its_field_and_shows_one_reason_under_the_filter_row(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    let SearchBarTest {
        search_view, cx, ..
    } = &mut setup_search_bar_test(json!({ "one.txt": "one" }), cx).await;
    set_search_inputs(search_view, "one", "", "", cx);
    search_view.update_in(cx, |view, window, cx| {
        view.included_files_editor.update(cx, |editor, cx| {
            editor.set_text("[", window, cx);
        });
        cx.notify();
    });
    search_view.update(cx, |view, cx| view.search(SearchMode::Manual, cx));
    cx.run_until_parked();
    draw_project_search_until_layout_settles(cx);

    let query = cx
        .debug_bounds("project-search-query")
        .expect("query field is drawn");
    let error = cx
        .debug_bounds("project-search-filter-error")
        .expect("the reason is drawn under the filter row");
    assert_eq!(
        error.left() - query.left(),
        gpui::px(8.),
        "the reason starts at the text of the field"
    );
    assert!(
        cx.debug_bounds("INPUT_FIELD_ERROR").is_none(),
        "the reason must not stand inside the path field"
    );
}

#[gpui::test]
async fn unsaved_results_ask_with_three_answers_and_cancel_or_dont_save_act_as_chosen(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.autosave = Some(settings::AutosaveSetting::Off);
            });
        });
    });
    let SearchBarTest {
        project,
        search_view,
        cx,
        ..
    } = &mut setup_search_bar_test(json!({ "one.txt": "one\n", "two.txt": "two\n" }), cx).await;

    set_search_inputs(search_view, "one", "changed", "", cx);
    search_view.update(cx, |view, cx| view.search(SearchMode::Manual, cx));
    cx.run_until_parked();
    dispatch_replace_all(search_view, cx);
    assert!(search_view.read_with(cx, |view, cx| view.is_dirty(cx)));

    set_search_inputs(search_view, "two", "replaced", "", cx);
    dispatch_replace_all(search_view, cx);
    assert_eq!(
        cx.pending_prompt(),
        Some((
            "Do you want to save it?".to_string(),
            "Project search buffer contains unsaved edits.".to_string(),
        ))
    );
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(search_view.read_with(cx, |view, cx| view.is_dirty(cx)));
    assert_eq!(
        read_files(&project, &[path!("/dir/one.txt")], cx).await,
        ["one\n"],
        "Cancel does not save the edits or start the new search"
    );

    dispatch_replace_all(search_view, cx);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Don't Save");
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(
        read_files(&project, &[path!("/dir/one.txt")], cx).await,
        ["one\n"],
        "Don't Save starts the new search without writing the edits"
    );
}
