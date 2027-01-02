use fs::FakeFs;
use gpui::TestAppContext;
use serde_json::json;
use settings::SettingsStore;
use util::{path, paths::PathMatcher};

use search_query::{CLEARED_BLOCKS, SearchQuery, SearchResult};

use crate::{
    Project,
    search_history::{QueryInsertionBehavior, SearchHistory, SearchHistoryCursor},
};

#[test]
fn the_search_history_keeps_the_newest_queries_up_to_its_limit() {
    use QueryInsertionBehavior::{AlwaysInsert, ReplacePreviousIfContains};
    for (limit, behavior, added, expected) in [
        (None, AlwaysInsert, &["a", "a", ""][..], &["", "a", "a"][..]),
        (Some(0), AlwaysInsert, &["a", "b"], &["b"]),
        (Some(2), AlwaysInsert, &["a", "b", "c"], &["c", "b"]),
        (
            None,
            ReplacePreviousIfContains,
            &["lang", "rust"],
            &["rust", "lang"],
        ),
        (
            None,
            ReplacePreviousIfContains,
            &["abc", "x", "abcx"],
            &["abcx", "abc"],
        ),
        (
            Some(2),
            ReplacePreviousIfContains,
            &["a", "ab", "c"],
            &["c", "ab"],
        ),
    ] {
        let mut history = SearchHistory::new(limit, behavior);
        let mut cursor = SearchHistoryCursor::default();
        for query in added {
            history.add(&mut cursor, query.to_string());
        }
        let mut entries = vec![history.current(&cursor).unwrap().to_string()];
        while let Some(entry) = history.previous(&mut cursor, &entries[entries.len() - 1]) {
            entries.push(entry.to_string());
        }
        assert_eq!(entries, expected, "{limit:?} {added:?}");
    }
}

#[test]
fn going_back_in_the_search_history_keeps_what_was_typed() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    assert_eq!(history.previous(&mut cursor, "draft"), None);
    assert_eq!(cursor.take_draft(), Some("draft".to_string()));
    assert_eq!(cursor.take_draft(), None);

    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    assert_eq!(history.previous(&mut cursor, "b"), Some("a"));
    assert_eq!(
        cursor.take_draft(),
        None,
        "the query is in the history already"
    );

    cursor.reset();
    assert_eq!(history.next(&mut cursor), None);
    assert_eq!(history.previous(&mut cursor, "b"), Some("b"));
    assert_eq!(history.previous(&mut cursor, "b"), Some("a"));
    assert_eq!(history.next(&mut cursor), Some("b"));
    assert_eq!(cursor.take_draft(), Some("b".to_string()));
}

#[gpui::test]
async fn project_search_clears_memory_once_for_each_worker(cx: &mut TestAppContext) {
    const FILES: usize = 100;
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
    });
    let fs = FakeFs::new(cx.executor());
    let files = (0..FILES)
        .map(|index| (format!("{index}.txt"), json!(format!("needle {index}\n"))))
        .collect::<serde_json::Map<_, _>>();
    fs.insert_tree(path!("/root"), files.into()).await;
    let project = Project::test(fs, [path!("/root").as_ref()], cx).await;

    let query = SearchQuery::text(
        "needle",
        false,
        true,
        false,
        PathMatcher::default(),
        PathMatcher::default(),
        false,
        None,
    )
    .unwrap();
    CLEARED_BLOCKS.set(0);
    let search = project.update(cx, |project, cx| project.search(query, cx));
    let mut found_files = 0;
    while let Ok(result) = search.rx.recv().await {
        found_files += found_file_count(result);
    }
    assert_eq!(found_files, FILES);

    let cleared = CLEARED_BLOCKS.get();
    assert!(
        (1..=cx.executor().num_cpus()).contains(&cleared),
        "cleared {cleared} blocks for {FILES} files"
    );
}

fn found_file_count(result: SearchResult) -> usize {
    if let SearchResult::Buffer { ranges, .. } = result {
        assert_eq!(ranges.len(), 1);
        1
    } else {
        0
    }
}
