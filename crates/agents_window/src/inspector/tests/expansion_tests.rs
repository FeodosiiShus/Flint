use super::*;

#[gpui::test]
async fn exiting_folder_expansion_keeps_loaded_listing(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        if let Some(to_load) = crate::inspector::file_tree::selection::toggle_directory(
            &mut crate::inspector::file_tree::selection::SelectionParts {
                selection: &mut inspector.file_tree.selection,
                listings: &mut inspector.file_tree.listings,
                display: &mut inspector.file_tree.display,
            },
            &path("src"),
        ) {
            for directory in to_load {
                inspector
                    .file_tree
                    .listings
                    .load(inspector.disk_sync.fs.clone(), directory, cx);
            }
        }
        {
            let folders = crate::inspector::file_tree::folders_to_watch(
                &mut inspector.file_tree,
                crate::inspector::file_tree::WatchArgs {
                    changes: &inspector.changes,
                    edit: inspector.file_actions.edit(),
                    tab_parents: crate::inspector::file_tree::tab_parents(&inspector.tabs),
                },
            );
            inspector.disk_sync.sync_watch(folders, &inspector.tabs, cx);
        }
        cx.notify();
    });
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        if let Some(to_load) = crate::inspector::file_tree::selection::toggle_directory(
            &mut crate::inspector::file_tree::selection::SelectionParts {
                selection: &mut inspector.file_tree.selection,
                listings: &mut inspector.file_tree.listings,
                display: &mut inspector.file_tree.display,
            },
            &path("src"),
        ) {
            for directory in to_load {
                inspector
                    .file_tree
                    .listings
                    .load(inspector.disk_sync.fs.clone(), directory, cx);
            }
        }
        {
            let folders = crate::inspector::file_tree::folders_to_watch(
                &mut inspector.file_tree,
                crate::inspector::file_tree::WatchArgs {
                    changes: &inspector.changes,
                    edit: inspector.file_actions.edit(),
                    tab_parents: crate::inspector::file_tree::tab_parents(&inspector.tabs),
                },
            );
            inspector.disk_sync.sync_watch(folders, &inspector.tabs, cx);
        }
        cx.notify();
        assert!(!inspector.file_tree.listings.is_expanded(&path("src")));
        if let Some(to_load) = crate::inspector::file_tree::selection::toggle_directory(
            &mut crate::inspector::file_tree::selection::SelectionParts {
                selection: &mut inspector.file_tree.selection,
                listings: &mut inspector.file_tree.listings,
                display: &mut inspector.file_tree.display,
            },
            &path("src"),
        ) {
            for directory in to_load {
                inspector
                    .file_tree
                    .listings
                    .load(inspector.disk_sync.fs.clone(), directory, cx);
            }
        }
        {
            let folders = crate::inspector::file_tree::folders_to_watch(
                &mut inspector.file_tree,
                crate::inspector::file_tree::WatchArgs {
                    changes: &inspector.changes,
                    edit: inspector.file_actions.edit(),
                    tab_parents: crate::inspector::file_tree::tab_parents(&inspector.tabs),
                },
            );
            inspector.disk_sync.sync_watch(folders, &inspector.tabs, cx);
        }
        cx.notify();
        assert!(inspector.file_tree.listings.is_expanded(&path("src")));
        assert_eq!(listing(inspector, &path("src")), ["deep/", "main.rs"]);
    });
}
