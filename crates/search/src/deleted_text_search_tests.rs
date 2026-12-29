use std::sync::Arc;

use editor::test::editor_test_context::EditorTestContext;
use gpui::TestAppContext;
use project::search::SearchQuery;
use settings::SettingsStore;
use workspace::searchable::SearchableItem as _;

#[gpui::test]
async fn search_finds_text_in_the_deleted_lines_of_an_expanded_diff(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
    });
    let mut cx = EditorTestContext::new(cx).await;
    cx.set_state("ˇone\nthree\n");
    cx.set_head_text("one\ntwo\nthree\n");
    cx.run_until_parked();
    cx.update_editor(|editor, window, cx| {
        editor.expand_all_diff_hunks(&Default::default(), window, cx);
    });
    cx.run_until_parked();

    let query = SearchQuery::text(
        "two",
        false,
        false,
        false,
        Default::default(),
        Default::default(),
        false,
        None,
    )
    .expect("the query is valid");
    let matches = cx
        .update_editor(|editor, window, cx| editor.find_matches(Arc::new(query), window, cx))
        .await;

    let found = cx.update_editor(|editor, _, cx| {
        let snapshot = editor.buffer().read(cx).snapshot(cx);
        matches
            .into_iter()
            .map(|range| snapshot.text_for_range(range).collect::<String>())
            .collect::<Vec<_>>()
    });
    assert_eq!(found, ["two"]);
}
