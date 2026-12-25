use std::{ops::Range, path::Path, sync::Arc};

use crate::init_test;
use fs::FakeFs;
use gpui::{Entity, TestAppContext};
use language::OffsetRangeExt as _;
use project::{
    Project, ProjectEntryId,
    project_search::PathInclusionMatcher,
    search::{SearchQuery, SearchResult},
};
use serde_json::json;
use settings::Settings;
use util::{
    path,
    paths::{PathMatcher, PathStyle},
    rel_path::RelPath,
};
use worktree::{Entry, EntryKind, WorktreeSettings};

#[gpui::test]
async fn test_path_inclusion_matcher(cx: &mut gpui::TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        "/root",
        json!({
            ".gitignore": "src/data/\n",
            "src": {
                "data": {
                    "main.csv": "field_1,field_2,field_3",
                },
                "lib": {
                    "main.txt": "Are you familiar with fields?",
                },
            },
        }),
    )
    .await;

    let project = Project::test(fs.clone(), [path!("/root").as_ref()], cx).await;
    let worktree = project.update(cx, |project, cx| project.worktrees(cx).next().unwrap());
    let (worktree_settings, worktree_snapshot) = worktree.update(cx, |worktree, cx| {
        let settings_location = worktree.settings_location(cx);
        return (
            WorktreeSettings::get(Some(settings_location), cx).clone(),
            worktree.snapshot(),
        );
    });

    // Manually create a test entry for the gitignored directory since it won't
    // be loaded by the worktree
    let entry = Entry {
        id: ProjectEntryId::from_proto(1),
        kind: EntryKind::UnloadedDir,
        path: Arc::from(RelPath::from_unix_str(Path::new("src/data")).unwrap()),
        inode: 0,
        mtime: None,
        canonical_path: None,
        is_ignored: true,
        is_hidden: false,
        is_always_included: false,
        is_external: false,
        is_private: false,
        size: 0,
        char_bag: Default::default(),
        is_fifo: false,
        read_error: None,
    };

    // 1. Test searching for `field`, including ignored files without any
    // inclusion and exclusion filters.
    let include_ignored = true;
    let files_to_include = PathMatcher::default();
    let files_to_exclude = PathMatcher::default();
    let match_full_paths = false;
    let search_query = SearchQuery::text(
        "field",
        false,
        false,
        include_ignored,
        files_to_include,
        files_to_exclude,
        match_full_paths,
        None,
    )
    .unwrap();

    let path_matcher = PathInclusionMatcher::new(Arc::new(search_query));
    assert!(path_matcher.should_scan_gitignored_dir(
        &entry,
        &worktree_snapshot,
        &worktree_settings
    ));

    // 2. Test searching for `field`, including ignored files but updating
    // `files_to_include` to only include files under `src/lib`.
    let include_ignored = true;
    let files_to_include = PathMatcher::new(vec!["src/lib"], PathStyle::Unix).unwrap();
    let files_to_exclude = PathMatcher::default();
    let match_full_paths = false;
    let search_query = SearchQuery::text(
        "field",
        false,
        false,
        include_ignored,
        files_to_include,
        files_to_exclude,
        match_full_paths,
        None,
    )
    .unwrap();

    let path_matcher = PathInclusionMatcher::new(Arc::new(search_query));
    assert!(!path_matcher.should_scan_gitignored_dir(
        &entry,
        &worktree_snapshot,
        &worktree_settings
    ));
}

async fn matched_ranges(
    project: &Entity<Project>,
    query: SearchQuery,
    cx: &mut TestAppContext,
) -> Vec<(String, Vec<Range<usize>>)> {
    let results = project.update(cx, |project, cx| project.search(query, cx));
    let mut matches = Vec::new();
    while let Ok(result) = results.rx.recv().await {
        match result {
            SearchResult::Buffer { buffer, ranges } => matches.push((buffer, ranges)),
            SearchResult::LimitReached | SearchResult::WaitingForScan | SearchResult::Searching => {
            }
        }
    }
    let mut matches = matches
        .into_iter()
        .filter(|(_, ranges)| !ranges.is_empty())
        .map(|(buffer, ranges)| {
            buffer.read_with(cx, |buffer, cx| {
                let path = buffer
                    .file()
                    .map(|file| file.full_path(cx).to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let ranges = ranges
                    .iter()
                    .map(|range| range.to_offset(buffer))
                    .collect::<Vec<_>>();
                (path, ranges)
            })
        })
        .collect::<Vec<_>>();
    matches.sort_by(|(a, _), (b, _)| a.cmp(b));
    matches
}

#[gpui::test]
async fn test_open_files_search_with_full_path_filters(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/first"), json!({ "a.rs": "needle" }))
        .await;
    fs.insert_tree(path!("/second"), json!({ "b.rs": "needle" }))
        .await;
    let project = Project::test(
        fs,
        [path!("/first").as_ref(), path!("/second").as_ref()],
        cx,
    )
    .await;
    let mut buffers = Vec::new();
    for path in [path!("/first/a.rs"), path!("/second/b.rs")] {
        buffers.push(
            project
                .update(cx, |project, cx| project.open_local_buffer(path, cx))
                .await
                .unwrap(),
        );
    }

    let query = SearchQuery::text(
        "needle",
        false,
        true,
        false,
        PathMatcher::new(["first"], PathStyle::Unix).unwrap(),
        PathMatcher::default(),
        true,
        Some(buffers),
    )
    .unwrap();
    assert_eq!(
        matched_ranges(&project, query, cx).await,
        vec![("first/a.rs".to_string(), vec![0..6])]
    );
}

#[gpui::test]
async fn test_search_unsaved_new_file_respects_path_filters(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/dir"), json!({ "a.rs": "needle" }))
        .await;
    let project = Project::test(fs, [path!("/dir").as_ref()], cx).await;
    let new_file = project
        .update(cx, |project, cx| {
            project.open_local_buffer(path!("/dir/new.txt"), cx)
        })
        .await
        .unwrap();
    new_file.update(cx, |buffer, cx| buffer.edit([(0..0, "needle")], None, cx));

    let query = SearchQuery::text(
        "needle",
        false,
        true,
        false,
        PathMatcher::new(["*.rs"], PathStyle::Unix).unwrap(),
        PathMatcher::default(),
        false,
        None,
    )
    .unwrap();
    assert_eq!(
        matched_ranges(&project, query, cx).await,
        vec![("dir/a.rs".to_string(), vec![0..6])]
    );
}

#[gpui::test]
async fn test_search_ignored_dir_with_root_name_in_include(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/first"),
        json!({
            ".gitignore": "generated\n",
            "generated": { "a.rs": "needle" },
        }),
    )
    .await;
    fs.insert_tree(path!("/second"), json!({ "b.rs": "needle" }))
        .await;
    let project = Project::test(
        fs,
        [path!("/first").as_ref(), path!("/second").as_ref()],
        cx,
    )
    .await;

    let query = SearchQuery::text(
        "needle",
        false,
        true,
        true,
        PathMatcher::new(["first/generated/**"], PathStyle::Unix).unwrap(),
        PathMatcher::default(),
        true,
        None,
    )
    .unwrap();
    assert_eq!(
        matched_ranges(&project, query, cx).await,
        vec![("first/generated/a.rs".to_string(), vec![0..6])]
    );
}
