use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use fs::FakeFs;
use gpui::{Entity, TestAppContext};
use serde_json::json;
use settings::{Settings as _, SettingsStore};
use util::{
    path_list::PathList,
    paths::{PathMatcher, PathStyle},
    rel_path::{RelPath, rel_path},
};
use worktree::{Entry, EntryKind, Snapshot, Worktree, WorktreeSettings};

use crate::{
    Project, ProjectEntryId, ProjectPath, project_search::PathInclusionMatcher,
    worktree_store::WorktreePaths,
};
use search_query::SearchQuery;

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let store = SettingsStore::test(cx);
        cx.set_global(store);
    });
}

async fn project_with_tree(
    cx: &mut TestAppContext,
    tree: serde_json::Value,
) -> (Entity<Project>, Arc<FakeFs>) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root", tree).await;
    let project = Project::test(fs.clone(), [Path::new("/root")], cx).await;
    (project, fs)
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn worktree_id(project: &Entity<Project>, cx: &mut TestAppContext) -> settings::WorktreeId {
    project.read_with(cx, |project, cx| {
        project.worktrees(cx).next().unwrap().read(cx).id()
    })
}

async fn inclusion_fixture(cx: &mut TestAppContext) -> (Entity<Project>, Entity<Worktree>) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/root",
        json!({
            ".gitignore": "ignored/\n",
            "ignored": { "data.txt": "ignored content" },
            "src": { "lib": { "main.rs": "fn main() {}" } }
        }),
    )
    .await;
    let project = Project::test(fs, [Path::new("/root")], cx).await;
    let worktree = project.update(cx, |project, cx| {
        project.worktrees(cx).next().expect("a worktree")
    });
    (project, worktree)
}

fn snapshot_and_settings(
    worktree: &Entity<Worktree>,
    cx: &mut TestAppContext,
) -> (WorktreeSettings, Snapshot) {
    worktree.update(cx, |worktree, cx| {
        let location = worktree.settings_location(cx);
        (
            WorktreeSettings::get(Some(location), cx).clone(),
            worktree.snapshot(),
        )
    })
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn inclusion_entry(path: &str, kind: EntryKind, is_ignored: bool) -> Entry {
    Entry {
        id: ProjectEntryId::from_proto(1),
        kind,
        path: Arc::from(RelPath::from_unix_str(path).unwrap()),
        inode: 0,
        mtime: None,
        canonical_path: None,
        is_ignored,
        is_hidden: false,
        is_always_included: false,
        is_external: false,
        is_private: false,
        size: 0,
        char_bag: Default::default(),
        is_fifo: false,
    }
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn inclusion_matcher(
    include_ignored: bool,
    include: &[&str],
    exclude: &[&str],
) -> PathInclusionMatcher {
    let query = SearchQuery::text(
        "needle",
        false,
        false,
        include_ignored,
        PathMatcher::new(include.to_vec(), PathStyle::Unix).unwrap(),
        PathMatcher::new(exclude.to_vec(), PathStyle::Unix).unwrap(),
        false,
        None,
    )
    .unwrap();
    PathInclusionMatcher::new(Arc::new(query))
}

#[gpui::test]
async fn a_typed_path_is_found_in_the_project(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "src": { "main.rs": "" } })).await;
    let id = worktree_id(&project, cx);
    for (typed, expected) in [
        ("/root", Some("")),
        ("/root/src/main.rs", Some("src/main.rs")),
        ("root/src/main.rs", Some("src/main.rs")),
        ("root/missing/file.rs", Some("missing/file.rs")),
        ("src/main.rs", Some("src/main.rs")),
        ("lib/unknown.rs", None),
    ] {
        let found = project.read_with(cx, |project, cx| project.find_project_path(typed, cx));
        let expected = expected.map(|path| ProjectPath {
            worktree_id: id,
            path: rel_path(path).into(),
        });
        assert_eq!(found, expected, "{typed}");
    }
}

#[gpui::test]
async fn a_short_path_names_the_folder_only_when_there_are_several(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root", json!({ "one": { "a.rs": "" }, "two": {} }))
        .await;
    let project = Project::test(fs, [Path::new("/root/one")], cx).await;
    let short = |cx: &mut TestAppContext| {
        project.read_with(cx, |project, cx| {
            let path = project.find_project_path("/root/one/a.rs", cx)?;
            project.short_full_path_for_project_path(&path, cx)
        })
    };
    assert_eq!(short(cx).as_deref(), Some("a.rs"));

    project
        .update(cx, |project, cx| {
            project.find_or_create_worktree("/root/two", true, cx)
        })
        .await
        .unwrap();
    assert_eq!(short(cx).as_deref(), Some("one/a.rs"));
}

#[gpui::test]
async fn operations_on_entries_that_do_not_exist_fail(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({})).await;
    let id = worktree_id(&project, cx);
    let missing_worktree = settings::WorktreeId::from_usize(999_999);
    let missing_entry = ProjectEntryId::from_proto(999_999);

    let created = project.update(cx, |project, cx| {
        project.create_entry((missing_worktree, rel_path("a.txt")), false, cx)
    });
    assert!(created.await.is_err());
    let renamed = project.update(cx, |project, cx| {
        project.rename_entry(missing_entry, (id, rel_path("b.txt")).into(), cx)
    });
    assert!(renamed.await.is_err());
    let opened = project.update(cx, |project, cx| {
        project.open_buffer((missing_worktree, rel_path("a.txt")), cx)
    });
    assert!(opened.await.is_err());
    let deleted = project.update(cx, |project, cx| {
        project.delete_file((id, rel_path("a.txt")).into(), cx)
    });
    assert!(deleted.is_none());
    let expanded = project.update(cx, |project, cx| {
        project.expand_all_for_entry(id, missing_entry, cx)
    });
    let Some(expanded) = expanded else {
        panic!("a valid worktree should return an expand-all task");
    };
    assert!(expanded.await.is_err());
}

#[gpui::test]
async fn a_search_scans_ignored_folders_only_where_the_query_can_match(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    for (include_ignored, include, exclude, path, kind, expected) in [
        (
            false,
            &[][..],
            &[][..],
            "ignored",
            EntryKind::UnloadedDir,
            false,
        ),
        (true, &[], &[], "ignored", EntryKind::UnloadedDir, true),
        (true, &[], &[], "ignored", EntryKind::Dir, false),
        (
            true,
            &[],
            &[],
            "packages/node_modules",
            EntryKind::UnloadedDir,
            false,
        ),
        (true, &["src/lib"], &[], "src", EntryKind::UnloadedDir, true),
        (
            true,
            &["src/lib"],
            &[],
            "src/lib/sub",
            EntryKind::UnloadedDir,
            true,
        ),
        (
            true,
            &["src/lib"],
            &[],
            "ignored",
            EntryKind::UnloadedDir,
            false,
        ),
        (
            true,
            &[],
            &["ignored"],
            "ignored/sub/deep",
            EntryKind::UnloadedDir,
            false,
        ),
        (
            true,
            &["src"],
            &["src/generated"],
            "src/generated",
            EntryKind::UnloadedDir,
            false,
        ),
    ] {
        let matcher = inclusion_matcher(include_ignored, include, exclude);
        let entry = inclusion_entry(path, kind, true);
        assert_eq!(
            matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings),
            expected,
            "{path} included: {include:?}, excluded: {exclude:?}"
        );
    }
}

#[test]
fn a_linked_worktree_stays_paired_with_its_repository() {
    let pairs = |paths: &WorktreePaths| {
        paths
            .ordered_pairs()
            .map(|(main, folder)| format!("{} {}", main.display(), folder.display()))
            .collect::<Vec<_>>()
    };
    let mut paths = WorktreePaths::default();
    assert!(paths.is_empty());
    paths.add_path(Path::new("/z"), Path::new("/z-feature"));
    paths.add_path(Path::new("/z"), Path::new("/z-feature"));
    paths.add_path(Path::new("/a"), Path::new("/a"));
    paths.add_path(Path::new("/m"), Path::new("/m-fix"));
    assert_eq!(pairs(&paths), ["/z /z-feature", "/a /a", "/m /m-fix"]);
    assert_eq!(
        paths.folder_path_list().ordered_paths().next(),
        Some(&PathBuf::from("/z-feature"))
    );
    assert_eq!(
        paths.main_worktree_path_list().ordered_paths().next(),
        Some(&PathBuf::from("/z"))
    );

    paths.remove_main_path(Path::new("/z"));
    paths.remove_folder_path(Path::new("/m-fix"));
    paths.remove_folder_path(Path::new("/missing"));
    assert_eq!(pairs(&paths), ["/a /a"]);

    let list = |paths: &[&str]| PathList::new(paths);
    assert!(WorktreePaths::from_path_lists(list(&["/a", "/b"]), list(&["/a"])).is_err());
    assert_eq!(
        WorktreePaths::from_path_lists(list(&["/a"]), list(&["/a"])).unwrap(),
        WorktreePaths::from_folder_paths(&list(&["/a"]))
    );
}
