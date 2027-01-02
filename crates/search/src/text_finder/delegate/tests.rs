use super::*;
use gpui::{AppContext, TestAppContext};
use project::search::{SearchQuery, SearchResult};
use project::{FakeFs, Project, Search};
use serde_json::json;
use settings::SettingsStore;
use util::path;
use util::paths::PathMatcher;

pub(super) fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
        crate::init(cx);
    });
}

pub(super) async fn project_with_file(
    cx: &mut TestAppContext,
    contents: String,
) -> Entity<Project> {
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(path!("/dir"), json!({ "sample.js": contents }))
        .await;
    Project::test(fs, [path!("/dir").as_ref()], cx).await
}

#[gpui::test]
async fn test_finder_caps_matches_on_long_line(cx: &mut TestAppContext) {
    use workspace::MultiWorkspace;

    init_test(cx);

    let line = "return ".repeat(Search::MAX_SEARCH_RESULT_RANGES * 2);
    let project = project_with_file(cx, line).await;

    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window
        .read_with(cx, |mw, _| mw.workspace().clone())
        .unwrap();

    let delegate = window
        .update(cx, |_mw, window, cx| {
            workspace.update(cx, |workspace, cx| Delegate::new(workspace, window, cx))
        })
        .unwrap()
        .await;
    let picker = window
        .update(cx, |_mw, window, cx| {
            cx.new(|cx| Picker::list(delegate, window, cx))
        })
        .unwrap();

    window
        .update(cx, |_mw, window, cx| {
            picker.update(cx, |picker, cx| picker.set_query("return", window, cx))
        })
        .unwrap();

    // Search is debounced; advance past the debounce and let results stream in.
    cx.executor()
        .advance_clock(SEARCH_DEBOUNCE + Duration::from_millis(50));
    cx.run_until_parked();

    picker.read_with(cx, |picker, _| {
        assert_eq!(
            picker.delegate.matches.len(),
            Search::MAX_SEARCH_RESULT_RANGES
        );
    });
}

#[gpui::test]
async fn test_builds_one_match_per_occurrence(cx: &mut TestAppContext) {
    init_test(cx);

    let line = "return ".repeat(2_000);
    let expected_matches = line.matches("return").count();
    let project = project_with_file(cx, line).await;

    let query = SearchQuery::text(
        "return",
        false,
        false,
        false,
        PathMatcher::default(),
        PathMatcher::default(),
        false,
        None,
    )
    .unwrap();

    let search = project.update(cx, |project, cx| project.search(query, cx));
    let async_cx = cx.to_async();
    let mut matches = Vec::new();
    while let Ok(SearchResult::Buffer { buffer, ranges }) = search.rx.recv().await {
        matches.extend(process_search_result(&buffer, &ranges, &async_cx));
    }

    assert_eq!(matches.len(), expected_matches);
    assert!(matches.iter().all(|m| m.line_number == 1));
    assert!(
        matches
            .windows(2)
            .all(|pair| pair[0].match_start_byte_column < pair[1].match_start_byte_column)
    );
}

#[gpui::test]
fn test_matched_line_window_is_bounded(cx: &mut gpui::TestAppContext) {
    let long_line = "abcdefghij".repeat(1_000_000);
    let buffer = cx.new(|cx| language::Buffer::local(long_line, cx));
    buffer.read_with(cx, |buffer, _| {
        let snapshot = buffer.snapshot();
        let match_range = 5_000_000..5_000_003;
        let column = match_range.start as u32; // single line, so column equals the offset
        let window = matched_line_window(&snapshot, &match_range, column);

        assert!(window.start <= match_range.start && window.end >= match_range.end);
        assert!(window.len() <= 2 * MAX_MATCH_CONTEXT_BYTES + match_range.len());
    });

    let buffer = cx.new(|cx| language::Buffer::local("    let foo = bar;", cx));
    buffer.read_with(cx, |buffer, _| {
        let snapshot = buffer.snapshot();
        let match_range = 8..11; // "foo"
        let window = matched_line_window(&snapshot, &match_range, match_range.start as u32);
        assert_eq!(window, 0..snapshot.len());
    });
}
