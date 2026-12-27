//! What the worktree ignores after its rules have changed.

use super::*;
use pretty_assertions::assert_eq;

#[gpui::test]
async fn test_new_folders_follow_the_rules_that_changed_with_them(cx: &mut TestAppContext) {
    init_test(cx);

    // Switching a branch changes the rules and creates folders at once. The first folder comes
    // before the file with the rules, and the second after it.
    let mut still_ignored = Vec::new();
    for new_rules in [None, Some("")] {
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(path!("/root"), json!({ ".gitignore": "*.log\n" }))
            .await;
        let worktree = Worktree::local(
            path!("/root").as_ref(),
            true,
            fs.clone(),
            Default::default(),
            true,
            WorktreeId::from_proto(0),
            &mut cx.to_async(),
        )
        .await
        .unwrap();
        worktree
            .update(cx, |tree, _| tree.as_local().unwrap().scan_complete())
            .await;

        fs.pause_events();
        match new_rules {
            Some(rules) => {
                fs.insert_file(path!("/root/.gitignore"), rules.into())
                    .await
            }
            None => fs
                .remove_file(path!("/root/.gitignore").as_ref(), Default::default())
                .await
                .unwrap(),
        }
        for folder in [".config", "output"] {
            fs.insert_tree(
                Path::new(path!("/root")).join(folder),
                json!({ "one.log": "" }),
            )
            .await;
        }
        fs.unpause_events_and_flush();
        cx.executor().run_until_parked();

        worktree.read_with(cx, |tree, _| {
            for path in [".config/one.log", "output/one.log"] {
                if tree.entry_for_path(rel_path(path)).unwrap().is_ignored {
                    still_ignored.push((path, new_rules));
                }
            }
        });
    }
    assert_eq!(still_ignored, []);
}

#[gpui::test]
async fn test_dirs_no_longer_ignored(cx: &mut TestAppContext) {
    init_test(cx);
    stop_excluding_node_modules(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        "/root",
        json!({
            ".gitignore": "node_modules\n",
            "a": {
                "a.js": "",
            },
            "b": {
                "b.js": "",
            },
            "node_modules": {
                "c": {
                    "c.js": "",
                },
                "d": {
                    "d.js": "",
                    "e": {
                        "e1.js": "",
                        "e2.js": "",
                    },
                    "f": {
                        "f1.js": "",
                        "f2.js": "",
                    }
                },
            },
        }),
    )
    .await;

    let tree = Worktree::local(
        Path::new("/root"),
        true,
        fs.clone(),
        Default::default(),
        true,
        WorktreeId::from_proto(0),
        &mut cx.to_async(),
    )
    .await
    .unwrap();

    cx.read(|cx| tree.read(cx).as_local().unwrap().scan_complete())
        .await;

    // Open a file within the gitignored directory, forcing some of its
    // subdirectories to be read, but not all.
    let read_dir_count_1 = fs.read_dir_call_count();
    tree.read_with(cx, |tree, _| {
        tree.as_local()
            .unwrap()
            .refresh_entries_for_paths(vec![rel_path("node_modules/d/d.js").into()])
    })
    .recv()
    .await;

    // Those subdirectories are now loaded.
    tree.read_with(cx, |tree, _| {
        assert_eq!(
            tree.entries(true, 0)
                .map(|e| (e.path.as_ref(), e.is_ignored))
                .collect::<Vec<_>>(),
            &[
                (rel_path(""), false),
                (rel_path(".gitignore"), false),
                (rel_path("a"), false),
                (rel_path("a/a.js"), false),
                (rel_path("b"), false),
                (rel_path("b/b.js"), false),
                (rel_path("node_modules"), true),
                (rel_path("node_modules/c"), true),
                (rel_path("node_modules/d"), true),
                (rel_path("node_modules/d/d.js"), true),
                (rel_path("node_modules/d/e"), true),
                (rel_path("node_modules/d/f"), true),
            ]
        );
    });
    let read_dir_count_2 = fs.read_dir_call_count();
    assert_eq!(read_dir_count_2 - read_dir_count_1, 2);

    // Update the gitignore so that node_modules is no longer ignored,
    // but a subdirectory is ignored
    fs.save("/root/.gitignore".as_ref(), &"e".into(), Default::default())
        .await
        .unwrap();
    cx.executor().run_until_parked();

    // All of the directories that are no longer ignored are now loaded.
    tree.read_with(cx, |tree, _| {
        assert_eq!(
            tree.entries(true, 0)
                .map(|e| (e.path.as_ref(), e.is_ignored))
                .collect::<Vec<_>>(),
            &[
                (rel_path(""), false),
                (rel_path(".gitignore"), false),
                (rel_path("a"), false),
                (rel_path("a/a.js"), false),
                (rel_path("b"), false),
                (rel_path("b/b.js"), false),
                // This directory is no longer ignored
                (rel_path("node_modules"), false),
                (rel_path("node_modules/c"), false),
                (rel_path("node_modules/c/c.js"), false),
                (rel_path("node_modules/d"), false),
                (rel_path("node_modules/d/d.js"), false),
                // This subdirectory is now ignored
                (rel_path("node_modules/d/e"), true),
                (rel_path("node_modules/d/f"), false),
                (rel_path("node_modules/d/f/f1.js"), false),
                (rel_path("node_modules/d/f/f2.js"), false),
            ]
        );
    });

    // Each of the newly-loaded directories is scanned only once.
    let read_dir_count_3 = fs.read_dir_call_count();
    assert_eq!(read_dir_count_3 - read_dir_count_2, 2);
}

#[gpui::test]
fn extra_for_local_worktree_without_global_exclusions(cx: &mut TestAppContext) {
    init_test(cx);
    let root = path!("/root");
    cx.update(|cx| {
        let location = settings::SettingsLocation {
            worktree_id: WorktreeId::from_proto(1),
            path: RelPath::empty(),
        };
        let settings =
            worktree::WorktreeSettings::for_local_worktree(location, Path::new(root), cx);
        assert!(!settings.is_directory_excluded(rel_path("generated")));
    });
}
