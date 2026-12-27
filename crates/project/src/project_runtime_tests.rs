use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use fs::{FakeFs, Fs as _};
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
    Project, ProjectEntryId, ProjectGroupKey, ProjectPath, project_search::PathInclusionMatcher,
    search::SearchQuery, worktree_store::WorktreePaths,
};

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

#[gpui::test]
async fn project_find_project_path_absolute(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(
        cx,
        json!({
            "src": { "main.rs": "fn main() {}" },
            "README.md": "hello"
        }),
    )
    .await;
    let id = worktree_id(&project, cx);
    let found = project.read_with(cx, |project, cx| {
        project.find_project_path("/root/src/main.rs", cx)
    });
    assert_eq!(
        found,
        Some(ProjectPath {
            worktree_id: id,
            path: rel_path("src/main.rs").into(),
        })
    );
}

#[gpui::test]
async fn project_find_project_path_absolute_root(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "src": { "main.rs": "" } })).await;
    let id = worktree_id(&project, cx);
    let found = project.read_with(cx, |project, cx| project.find_project_path("/root", cx));
    assert_eq!(found, Some(ProjectPath::root_path(id)));
}

#[gpui::test]
async fn project_find_project_path_root_prefixed_existing(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "src": { "main.rs": "" } })).await;
    let id = worktree_id(&project, cx);
    let found = project.read_with(cx, |project, cx| {
        project.find_project_path("root/src/main.rs", cx)
    });
    assert_eq!(
        found,
        Some(ProjectPath {
            worktree_id: id,
            path: rel_path("src/main.rs").into(),
        })
    );
}

#[gpui::test]
async fn project_find_project_path_root_prefixed_nonexistent(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "src": { "main.rs": "" } })).await;
    let id = worktree_id(&project, cx);
    let found = project.read_with(cx, |project, cx| {
        project.find_project_path("root/missing/file.rs", cx)
    });
    assert_eq!(
        found,
        Some(ProjectPath {
            worktree_id: id,
            path: rel_path("missing/file.rs").into(),
        })
    );
}

#[gpui::test]
async fn project_find_project_path_relative_existing(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "src": { "main.rs": "" } })).await;
    let id = worktree_id(&project, cx);
    let found = project.read_with(cx, |project, cx| {
        project.find_project_path("src/main.rs", cx)
    });
    assert_eq!(
        found,
        Some(ProjectPath {
            worktree_id: id,
            path: rel_path("src/main.rs").into(),
        })
    );
}

#[gpui::test]
async fn project_find_project_path_relative_unknown(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "src": { "main.rs": "" } })).await;
    let found = project.read_with(cx, |project, cx| {
        project.find_project_path("lib/unknown.rs", cx)
    });
    assert_eq!(found, None);
}

#[gpui::test]
async fn project_absolute_path_roundtrip(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "src": { "main.rs": "" } })).await;
    let found = project.read_with(cx, |project, cx| {
        project.find_project_path("/root/src/main.rs", cx)
    });
    let absolute = found
        .and_then(|path| project.read_with(cx, |project, cx| project.absolute_path(&path, cx)));
    assert_eq!(absolute, Some(PathBuf::from("/root/src/main.rs")));
}

#[gpui::test]
async fn project_entry_for_path_and_path_for_entry(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "src": { "main.rs": "" } })).await;
    let id = worktree_id(&project, cx);
    let pp = ProjectPath {
        worktree_id: id,
        path: rel_path("src/main.rs").into(),
    };
    let entry_id = project.read_with(cx, |project, cx| {
        let entry = project.entry_for_path(&pp, cx).unwrap();
        assert!(entry.is_file());
        assert!(!entry.is_dir());
        entry.id
    });
    let restored = project.read_with(cx, |project, cx| project.path_for_entry(entry_id, cx));
    assert_eq!(restored, Some(pp));
}

#[gpui::test]
async fn project_directory_entry_is_dir(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "src": { "main.rs": "" } })).await;
    let id = worktree_id(&project, cx);
    let pp = ProjectPath {
        worktree_id: id,
        path: rel_path("src").into(),
    };
    project.read_with(cx, |project, cx| {
        let entry = project.entry_for_path(&pp, cx).unwrap();
        assert!(entry.is_dir());
        assert!(!entry.is_file());
    });
}

#[gpui::test]
async fn project_short_full_path_single_worktree(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "src": { "main.rs": "" } })).await;
    let id = worktree_id(&project, cx);
    let pp = ProjectPath {
        worktree_id: id,
        path: rel_path("src/main.rs").into(),
    };
    let short = project.read_with(cx, |project, cx| {
        project.short_full_path_for_project_path(&pp, cx)
    });
    assert_eq!(short.as_deref(), Some("src/main.rs"));
}

#[gpui::test]
async fn project_short_full_path_multiple_worktrees(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/root",
        json!({
            "one": { "a.rs": "" },
            "two": { "b.rs": "" }
        }),
    )
    .await;
    let project = Project::test(fs, [Path::new("/root/one"), Path::new("/root/two")], cx).await;
    let first = project.read_with(cx, |project, cx| {
        project.find_project_path("/root/one/a.rs", cx).unwrap()
    });
    let second = project.read_with(cx, |project, cx| {
        project.find_project_path("/root/two/b.rs", cx).unwrap()
    });
    let first_short = project.read_with(cx, |project, cx| {
        project.short_full_path_for_project_path(&first, cx)
    });
    let second_short = project.read_with(cx, |project, cx| {
        project.short_full_path_for_project_path(&second, cx)
    });
    assert_eq!(first_short.as_deref(), Some("one/a.rs"));
    assert_eq!(second_short.as_deref(), Some("two/b.rs"));
}

#[gpui::test]
async fn project_worktree_paths_and_group_key(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "src": { "main.rs": "" } })).await;
    let paths = project.read_with(cx, |project, cx| project.worktree_paths(cx));
    let mains: Vec<_> = paths
        .main_worktree_path_list()
        .ordered_paths()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    assert_eq!(mains, vec!["/root"]);
    let groups: Vec<_> = paths
        .ordered_pairs()
        .map(|(_, folder)| folder.clone())
        .collect();
    assert_eq!(groups, vec![PathBuf::from("/root")]);
    let key = project.read_with(cx, |project, cx| ProjectGroupKey::from_project(project, cx));
    assert_eq!(
        key.display_name(&std::collections::HashMap::new())
            .to_string(),
        "root"
    );
}

#[gpui::test]
async fn project_default_path_list_single_worktree(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({})).await;
    let ordered = project.read_with(cx, |project, cx| {
        project
            .default_path_list(cx)
            .ordered_paths()
            .cloned()
            .collect::<Vec<_>>()
    });
    assert_eq!(ordered, vec![PathBuf::from("/root")]);
}

#[gpui::test]
async fn project_worktree_root_names_single(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({})).await;
    let names = project.read_with(cx, |project, cx| {
        project
            .worktree_root_names(cx)
            .collect::<Vec<_>>()
            .join(",")
    });
    assert_eq!(names, "root");
}

#[gpui::test]
async fn project_create_file_entry(cx: &mut TestAppContext) {
    let (project, fs) = project_with_tree(cx, json!({})).await;
    let id = worktree_id(&project, cx);
    project
        .update(cx, |project, cx| {
            project.create_entry((id, rel_path("created.txt")), false, cx)
        })
        .await
        .unwrap();
    assert!(fs.is_file(Path::new("/root/created.txt")).await);
    let entry = project.read_with(cx, |project, cx| {
        project
            .entry_for_path(
                &ProjectPath {
                    worktree_id: id,
                    path: rel_path("created.txt").into(),
                },
                cx,
            )
            .unwrap()
            .clone()
    });
    assert!(entry.is_file());
}

#[gpui::test]
async fn project_create_directory_entry(cx: &mut TestAppContext) {
    let (project, fs) = project_with_tree(cx, json!({})).await;
    let id = worktree_id(&project, cx);
    project
        .update(cx, |project, cx| {
            project.create_entry((id, rel_path("created_dir")), true, cx)
        })
        .await
        .unwrap();
    assert!(fs.is_dir(Path::new("/root/created_dir")).await);
    let entry = project.read_with(cx, |project, cx| {
        project
            .entry_for_path(
                &ProjectPath {
                    worktree_id: id,
                    path: rel_path("created_dir").into(),
                },
                cx,
            )
            .unwrap()
            .clone()
    });
    assert!(entry.is_dir());
}

#[gpui::test]
async fn project_create_entry_missing_worktree_errors(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({})).await;
    let missing = settings::WorktreeId::from_usize(999_999);
    let result = project
        .update(cx, |project, cx| {
            project.create_entry((missing, rel_path("file.txt")), false, cx)
        })
        .await;
    assert!(result.is_err());
}

#[gpui::test]
async fn project_rename_file_entry(cx: &mut TestAppContext) {
    let (project, fs) = project_with_tree(cx, json!({ "old.txt": "content" })).await;
    let id = worktree_id(&project, cx);
    let old = ProjectPath {
        worktree_id: id,
        path: rel_path("old.txt").into(),
    };
    let entry_id = project.read_with(cx, |project, cx| {
        project.entry_for_path(&old, cx).unwrap().id
    });
    project
        .update(cx, |project, cx| {
            project.rename_entry(entry_id, (id, rel_path("new.txt")).into(), cx)
        })
        .await
        .unwrap();
    project.read_with(cx, |project, cx| {
        assert!(project.entry_for_path(&old, cx).is_none());
        let new = ProjectPath {
            worktree_id: id,
            path: rel_path("new.txt").into(),
        };
        assert!(project.entry_for_path(&new, cx).is_some());
    });
    assert_eq!(
        fs.load(Path::new("/root/new.txt")).await.unwrap(),
        "content"
    );
}

#[gpui::test]
async fn project_rename_file_into_new_directory(cx: &mut TestAppContext) {
    let (project, fs) = project_with_tree(cx, json!({ "old.txt": "content" })).await;
    let id = worktree_id(&project, cx);
    let entry_id = project.read_with(cx, |project, cx| {
        project
            .entry_for_path(
                &ProjectPath {
                    worktree_id: id,
                    path: rel_path("old.txt").into(),
                },
                cx,
            )
            .unwrap()
            .id
    });
    project
        .update(cx, |project, cx| {
            project.rename_entry(entry_id, (id, rel_path("nested/dir/new.txt")).into(), cx)
        })
        .await
        .unwrap();
    project.read_with(cx, |project, cx| {
        assert!(
            project
                .entry_for_path(
                    &ProjectPath {
                        worktree_id: id,
                        path: rel_path("nested/dir/new.txt").into(),
                    },
                    cx,
                )
                .is_some()
        );
    });
    assert_eq!(
        fs.load(Path::new("/root/nested/dir/new.txt"))
            .await
            .unwrap(),
        "content"
    );
}

#[gpui::test]
async fn project_rename_missing_entry_errors(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({})).await;
    let id = worktree_id(&project, cx);
    let missing = ProjectEntryId::from_proto(999_999);
    let result = project
        .update(cx, |project, cx| {
            project.rename_entry(missing, (id, rel_path("new.txt")).into(), cx)
        })
        .await;
    assert!(result.is_err());
}

#[gpui::test]
async fn project_delete_file(cx: &mut TestAppContext) {
    let (project, fs) = project_with_tree(cx, json!({ "delete_me.txt": "bye" })).await;
    let id = worktree_id(&project, cx);
    let path = ProjectPath {
        worktree_id: id,
        path: rel_path("delete_me.txt").into(),
    };
    project
        .update(cx, |project, cx| project.delete_file(path.clone(), cx))
        .unwrap()
        .await
        .unwrap();
    assert!(!fs.is_file(Path::new("/root/delete_me.txt")).await);
    project.read_with(cx, |project, cx| {
        assert!(project.entry_for_path(&path, cx).is_none());
    });
}

#[gpui::test]
async fn project_delete_missing_path_returns_none(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({})).await;
    let id = worktree_id(&project, cx);
    let path = ProjectPath {
        worktree_id: id,
        path: rel_path("missing.txt").into(),
    };
    let task = project.update(cx, |project, cx| project.delete_file(path, cx));
    assert!(task.is_none());
}

#[gpui::test]
async fn project_open_buffer_loads_and_reuses(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "file.txt": "initial text" })).await;
    let path = "/root/file.txt";
    let first = project
        .update(cx, |project, cx| project.open_local_buffer(path, cx))
        .await
        .unwrap();
    let second = project
        .update(cx, |project, cx| project.open_local_buffer(path, cx))
        .await
        .unwrap();
    assert_eq!(first, second);
    first.read_with(cx, |buffer, _| {
        assert_eq!(buffer.text(), "initial text");
        assert!(!buffer.is_dirty());
        assert!(buffer.file().is_some());
    });
}

#[gpui::test]
async fn project_edit_and_save_buffer(cx: &mut TestAppContext) {
    let (project, fs) = project_with_tree(cx, json!({ "file.txt": "initial" })).await;
    let buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer("/root/file.txt", cx)
        })
        .await
        .unwrap();
    buffer.update(cx, |buffer, cx| {
        buffer.edit([(0..0, "changed ")], None, cx);
    });
    buffer.read_with(cx, |buffer, _| assert!(buffer.is_dirty()));
    project
        .update(cx, |project, cx| project.save_buffer(buffer.clone(), cx))
        .await
        .unwrap();
    buffer.read_with(cx, |buffer, _| assert!(!buffer.is_dirty()));
    assert_eq!(
        fs.load(Path::new("/root/file.txt")).await.unwrap(),
        "changed initial"
    );
}

#[gpui::test]
async fn project_open_buffer_unknown_worktree_errors(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({})).await;
    let missing = settings::WorktreeId::from_usize(999_999);
    let result = project
        .update(cx, |project, cx| {
            project.open_buffer((missing, rel_path("file.txt")), cx)
        })
        .await;
    assert!(result.is_err());
}

#[gpui::test]
async fn project_create_local_buffer_and_save_as(cx: &mut TestAppContext) {
    let (project, fs) = project_with_tree(cx, json!({})).await;
    let id = worktree_id(&project, cx);
    let buffer = project.update(cx, |project, cx| {
        project.create_local_buffer("", None, false, cx)
    });
    buffer.update(cx, |buffer, cx| {
        buffer.edit([(0..0, "new content")], None, cx);
    });
    let target = ProjectPath {
        worktree_id: id,
        path: rel_path("saved.txt").into(),
    };
    project
        .update(cx, |project, cx| {
            project.save_buffer_as(buffer.clone(), target.clone(), cx)
        })
        .await
        .unwrap();
    assert_eq!(
        fs.load(Path::new("/root/saved.txt")).await.unwrap(),
        "new content"
    );
    buffer.read_with(cx, |buffer, _| {
        assert!(!buffer.is_dirty());
        assert!(buffer.file().is_some());
    });
}

#[gpui::test]
async fn project_saved_as_buffer_matches_opened_buffer(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({})).await;
    let id = worktree_id(&project, cx);
    let buffer = project.update(cx, |project, cx| {
        project.create_local_buffer("", None, false, cx)
    });
    buffer.update(cx, |buffer, cx| {
        buffer.edit([(0..0, "abc")], None, cx);
    });
    project
        .update(cx, |project, cx| {
            project.save_buffer_as(
                buffer.clone(),
                ProjectPath {
                    worktree_id: id,
                    path: rel_path("saved_as.txt").into(),
                },
                cx,
            )
        })
        .await
        .unwrap();
    let reopened = project
        .update(cx, |project, cx| {
            project.open_local_buffer("/root/saved_as.txt", cx)
        })
        .await
        .unwrap();
    assert_eq!(reopened, buffer);
}

#[gpui::test]
async fn project_find_or_create_worktree_returns_existing(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({})).await;
    let original_id = worktree_id(&project, cx);
    let (tree, _) = project
        .update(cx, |project, cx| {
            project.find_or_create_worktree("/root", true, cx)
        })
        .await
        .unwrap();
    assert_eq!(tree.read_with(cx, |tree, _| tree.id()), original_id);
}

#[gpui::test]
async fn project_find_or_create_worktree_adds_new_tree(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/base",
        json!({
            "one": { "a.txt": "" },
            "two": { "b.txt": "" }
        }),
    )
    .await;
    let project = Project::test(fs, [Path::new("/base/one")], cx).await;
    let (tree, _) = project
        .update(cx, |project, cx| {
            project.find_or_create_worktree("/base/two", true, cx)
        })
        .await
        .unwrap();
    assert_eq!(
        tree.read_with(cx, |tree, _| tree.root_name().as_unix_str().to_string()),
        "two"
    );
    let count = project.read_with(cx, |project, cx| project.worktrees(cx).count());
    assert_eq!(count, 2);
}

#[gpui::test]
async fn project_set_active_path_updates_active_entry(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "file.txt": "" })).await;
    let id = worktree_id(&project, cx);
    let pp = ProjectPath {
        worktree_id: id,
        path: rel_path("file.txt").into(),
    };
    let entry_id = project.read_with(cx, |project, cx| {
        project.entry_for_path(&pp, cx).unwrap().id
    });
    project.update(cx, |project, cx| {
        project.set_active_path(Some(pp.clone()), cx)
    });
    assert_eq!(
        project.read_with(cx, |project, _| project.active_entry()),
        Some(entry_id)
    );
    project.update(cx, |project, cx| project.set_active_path(None, cx));
    assert_eq!(
        project.read_with(cx, |project, _| project.active_entry()),
        None
    );
}

#[gpui::test]
async fn project_set_active_path_unknown_entry_clears_active(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(cx, json!({ "file.txt": "" })).await;
    let id = worktree_id(&project, cx);
    let existing = ProjectPath {
        worktree_id: id,
        path: rel_path("file.txt").into(),
    };
    project.update(cx, |project, cx| {
        project.set_active_path(Some(existing), cx)
    });
    assert!(
        project
            .read_with(cx, |project, _| project.active_entry())
            .is_some()
    );
    let missing = ProjectPath {
        worktree_id: id,
        path: rel_path("missing.txt").into(),
    };
    project.update(cx, |project, cx| project.set_active_path(Some(missing), cx));
    assert_eq!(
        project.read_with(cx, |project, _| project.active_entry()),
        None
    );
}

#[gpui::test]
async fn project_gitignored_entries_are_not_loaded(cx: &mut TestAppContext) {
    let (project, _) = project_with_tree(
        cx,
        json!({
            ".gitignore": "ignored/\n",
            "ignored": { "data.txt": "hidden" },
            "src": { "lib": { "main.rs": "fn main() {}" } }
        }),
    )
    .await;
    let worktree = project.update(cx, |project, cx| project.worktrees(cx).next().unwrap());
    worktree.read_with(cx, |worktree, _| {
        assert!(
            worktree
                .entry_for_path(rel_path("src/lib/main.rs"))
                .is_some()
        );
        let ignored = worktree.entry_for_path(rel_path("ignored"));
        assert!(
            ignored.is_none() || ignored.is_some_and(|entry| entry.is_ignored),
            "gitignored directory must not be scanned as a regular entry"
        );
    });
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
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
    let worktree = project.update(cx, |project, cx| project.worktrees(cx).next().unwrap());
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
async fn inclusion_rejects_when_ignored_not_included(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    let matcher = inclusion_matcher(false, &[], &[]);
    let entry = inclusion_entry("ignored", EntryKind::UnloadedDir, true);
    assert!(!matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings));
}

#[gpui::test]
async fn inclusion_rejects_non_ignored_entry(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    let matcher = inclusion_matcher(true, &[], &[]);
    let entry = inclusion_entry("src", EntryKind::UnloadedDir, false);
    assert!(!matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings));
}

#[gpui::test]
async fn inclusion_rejects_loaded_entry(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    let matcher = inclusion_matcher(true, &[], &[]);
    let entry = inclusion_entry("ignored", EntryKind::Dir, true);
    assert!(!matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings));
}

#[gpui::test]
async fn inclusion_accepts_ignored_unloaded_without_filters(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    let matcher = inclusion_matcher(true, &[], &[]);
    let entry = inclusion_entry("ignored", EntryKind::UnloadedDir, true);
    assert!(matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings));
}

#[gpui::test]
async fn inclusion_descends_into_include_ancestor(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    let matcher = inclusion_matcher(true, &["src/lib"], &[]);
    let entry = inclusion_entry("src", EntryKind::UnloadedDir, true);
    assert!(matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings));
}

#[gpui::test]
async fn inclusion_rejects_directory_outside_include(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    let matcher = inclusion_matcher(true, &["src/lib"], &[]);
    let entry = inclusion_entry("ignored", EntryKind::UnloadedDir, true);
    assert!(!matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings));
}

#[gpui::test]
async fn inclusion_accepts_directory_inside_include(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    let matcher = inclusion_matcher(true, &["src/lib"], &[]);
    let entry = inclusion_entry("src/lib/sub", EntryKind::UnloadedDir, true);
    assert!(matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings));
}

#[gpui::test]
async fn inclusion_rejects_excluded_directory(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    let matcher = inclusion_matcher(true, &[], &["ignored"]);
    let entry = inclusion_entry("ignored", EntryKind::UnloadedDir, true);
    assert!(!matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings));
}

#[gpui::test]
async fn inclusion_rejects_descendant_of_excluded_directory(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    let matcher = inclusion_matcher(true, &[], &["ignored"]);
    let entry = inclusion_entry("ignored/sub/deep", EntryKind::UnloadedDir, true);
    assert!(!matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings));
}

#[gpui::test]
async fn inclusion_accepts_when_include_matches_and_exclude_does_not(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    let matcher = inclusion_matcher(true, &["src"], &["ignored"]);
    let entry = inclusion_entry("src/lib", EntryKind::UnloadedDir, true);
    assert!(matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings));
}

#[gpui::test]
async fn inclusion_rejects_when_exclude_overrides_include(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    let matcher = inclusion_matcher(true, &["src"], &["src/generated"]);
    let entry = inclusion_entry("src/generated", EntryKind::UnloadedDir, true);
    assert!(!matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings));
}

#[gpui::test]
async fn inclusion_rejects_worktree_excluded_directory(cx: &mut TestAppContext) {
    let (_project, worktree) = inclusion_fixture(cx).await;
    let (settings, snapshot) = snapshot_and_settings(&worktree, cx);
    let matcher = inclusion_matcher(true, &[], &[]);
    let entry = inclusion_entry("packages/node_modules", EntryKind::UnloadedDir, true);
    assert!(!matcher.should_scan_gitignored_dir(&entry, &snapshot, &settings));
}

#[test]
fn worktree_paths_default_is_empty() {
    let paths = WorktreePaths::default();
    assert!(paths.is_empty());
    assert!(paths.folder_path_list().is_empty());
    assert!(paths.main_worktree_path_list().is_empty());
}

#[test]
fn worktree_paths_from_folder_paths_copies_both_lists() {
    let list = PathList::new(&["/a/one", "/b/two"]);
    let paths = WorktreePaths::from_folder_paths(&list);
    assert!(!paths.is_empty());
    let ordered: Vec<_> = paths
        .ordered_pairs()
        .map(|(main, folder)| (main.clone(), folder.clone()))
        .collect();
    assert_eq!(
        ordered,
        vec![
            (PathBuf::from("/a/one"), PathBuf::from("/a/one")),
            (PathBuf::from("/b/two"), PathBuf::from("/b/two")),
        ]
    );
}

#[test]
fn worktree_paths_add_path_tracks_linked_pair() {
    let mut paths = WorktreePaths::default();
    paths.add_path(Path::new("/main/repo"), Path::new("/worktrees/feature"));
    let pairs: Vec<_> = paths
        .ordered_pairs()
        .map(|(main, folder)| (main.clone(), folder.clone()))
        .collect();
    assert_eq!(
        pairs,
        vec![(
            PathBuf::from("/main/repo"),
            PathBuf::from("/worktrees/feature")
        )]
    );
}

#[test]
fn worktree_paths_add_path_deduplicates_existing_pair() {
    let mut paths = WorktreePaths::default();
    paths.add_path(Path::new("/main/repo"), Path::new("/worktrees/feature"));
    paths.add_path(Path::new("/main/repo"), Path::new("/worktrees/feature"));
    assert_eq!(paths.ordered_pairs().count(), 1);
}

#[test]
fn worktree_paths_add_path_preserves_insertion_order() {
    let mut paths = WorktreePaths::default();
    paths.add_path(Path::new("/z/repo"), Path::new("/z/folder"));
    paths.add_path(Path::new("/a/repo"), Path::new("/a/folder"));
    let ordered: Vec<_> = paths
        .ordered_pairs()
        .map(|(main, _)| main.clone())
        .collect();
    assert_eq!(
        ordered,
        vec![PathBuf::from("/z/repo"), PathBuf::from("/a/repo")]
    );
}

#[test]
fn worktree_paths_remove_main_path_removes_pair() {
    let mut paths = WorktreePaths::default();
    paths.add_path(Path::new("/main/one"), Path::new("/folder/one"));
    paths.add_path(Path::new("/main/two"), Path::new("/folder/two"));
    paths.remove_main_path(Path::new("/main/one"));
    let ordered: Vec<_> = paths
        .ordered_pairs()
        .map(|(main, folder)| (main.clone(), folder.clone()))
        .collect();
    assert_eq!(
        ordered,
        vec![(PathBuf::from("/main/two"), PathBuf::from("/folder/two"))]
    );
}

#[test]
fn worktree_paths_remove_folder_path_removes_pair() {
    let mut paths = WorktreePaths::default();
    paths.add_path(Path::new("/main/one"), Path::new("/folder/one"));
    paths.add_path(Path::new("/main/two"), Path::new("/folder/two"));
    paths.remove_folder_path(Path::new("/folder/two"));
    let ordered: Vec<_> = paths
        .ordered_pairs()
        .map(|(main, folder)| (main.clone(), folder.clone()))
        .collect();
    assert_eq!(
        ordered,
        vec![(PathBuf::from("/main/one"), PathBuf::from("/folder/one"))]
    );
}

#[test]
fn worktree_paths_remove_missing_path_is_noop() {
    let mut paths = WorktreePaths::default();
    paths.add_path(Path::new("/main/one"), Path::new("/folder/one"));
    paths.remove_main_path(Path::new("/missing"));
    paths.remove_folder_path(Path::new("/missing"));
    assert_eq!(paths.ordered_pairs().count(), 1);
}

#[test]
fn worktree_paths_from_path_lists_accepts_matching_lengths() {
    let mains = PathList::new(&["/main/one", "/main/two"]);
    let folders = PathList::new(&["/folder/one", "/folder/two"]);
    let paths = WorktreePaths::from_path_lists(mains, folders).unwrap();
    let ordered: Vec<_> = paths
        .ordered_pairs()
        .map(|(main, folder)| (main.clone(), folder.clone()))
        .collect();
    assert_eq!(
        ordered,
        vec![
            (PathBuf::from("/main/one"), PathBuf::from("/folder/one")),
            (PathBuf::from("/main/two"), PathBuf::from("/folder/two")),
        ]
    );
}

#[test]
fn worktree_paths_from_path_lists_rejects_mismatched_lengths() {
    let mains = PathList::new(&["/main/one", "/main/two"]);
    let folders = PathList::new(&["/folder/one"]);
    assert!(WorktreePaths::from_path_lists(mains, folders).is_err());
}

#[test]
fn worktree_paths_equality_compares_pairs() {
    let mut first = WorktreePaths::default();
    first.add_path(Path::new("/main/one"), Path::new("/folder/one"));
    let mut second = WorktreePaths::default();
    second.add_path(Path::new("/main/one"), Path::new("/folder/one"));
    assert_eq!(first, second);
    let mut third = WorktreePaths::default();
    third.add_path(Path::new("/main/one"), Path::new("/folder/two"));
    assert_ne!(first, third);
}

#[test]
fn worktree_paths_folder_and_main_lists_differ_for_linked_worktree() {
    let mut paths = WorktreePaths::default();
    paths.add_path(Path::new("/main/repo"), Path::new("/worktrees/feature"));
    let folders: Vec<_> = paths.folder_path_list().ordered_paths().cloned().collect();
    let mains: Vec<_> = paths
        .main_worktree_path_list()
        .ordered_paths()
        .cloned()
        .collect();
    assert_eq!(folders, vec![PathBuf::from("/worktrees/feature")]);
    assert_eq!(mains, vec![PathBuf::from("/main/repo")]);
}
