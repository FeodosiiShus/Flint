use super::*;

const SEPARATOR: &str = "---";

fn labels(items: &[TabMenuItem]) -> Vec<&'static str> {
    items
        .iter()
        .map(|item| match item {
            TabMenuItem::Entry { label, .. } | TabMenuItem::Submenu { label, .. } => *label,
            TabMenuItem::Separator => SEPARATOR,
        })
        .collect()
}

fn submenu<'a>(items: &'a [TabMenuItem], submenu_label: &str) -> Option<&'a [TabMenuItem]> {
    items.iter().find_map(|item| match item {
        TabMenuItem::Submenu { label, items } if *label == submenu_label => Some(items.as_slice()),
        _ => None,
    })
}

fn entry_enabled(items: &[TabMenuItem], entry_label: &str) -> Option<bool> {
    items.iter().find_map(|item| match item {
        TabMenuItem::Entry { label, enabled, .. } if *label == entry_label => Some(*enabled),
        _ => None,
    })
}

fn single_tab() -> TabMenuSnapshot {
    TabMenuSnapshot {
        tab_count: 1,
        pinned_tab_count: 0,
        clicked_index: 0,
        is_preview: false,
        can_split: true,
        split_pane_count: 1,
        file: None,
    }
}

fn local_file() -> TabFileSnapshot {
    TabFileSnapshot {
        has_content_root_path: true,
        has_repository_path: false,
        is_local: true,
        has_parent_directory: true,
    }
}

fn assert_well_formed(items: &[TabMenuItem]) {
    assert!(
        !matches!(items.first(), Some(TabMenuItem::Separator)),
        "a menu never starts with a separator: {:?}",
        labels(items)
    );
    assert!(
        !matches!(items.last(), Some(TabMenuItem::Separator)),
        "a menu never ends with a separator: {:?}",
        labels(items)
    );
    for pair in items.windows(2) {
        assert!(
            !matches!(pair, [TabMenuItem::Separator, TabMenuItem::Separator]),
            "a menu never shows two separators in a row: {:?}",
            labels(items)
        );
    }
    for item in items {
        if let TabMenuItem::Submenu { items, .. } = item {
            assert!(!items.is_empty(), "a submenu is never empty");
            assert_well_formed(items);
        }
    }
}

#[test]
fn tab_context_menu_single_unpinned_tab_follows_intellij_order() {
    let items = tab_context_menu_items(&single_tab());
    assert_eq!(
        labels(&items),
        vec![
            "Close",
            "Close Other Tabs",
            "Close All Tabs",
            SEPARATOR,
            "Split Right",
            "Split Down",
            SEPARATOR,
            "Pin Tab",
            "Configure Editor Tabs…",
            SEPARATOR,
            "Reopen Closed Tab",
        ]
    );
    assert_eq!(
        entry_enabled(&items, "Close Other Tabs"),
        Some(false),
        "Close Other Tabs stays visible but is disabled with a single tab"
    );
    assert_well_formed(&items);
}

#[test]
fn tab_context_menu_close_other_tabs_is_enabled_with_several_tabs() {
    let items = tab_context_menu_items(&TabMenuSnapshot {
        tab_count: 2,
        ..single_tab()
    });
    assert_eq!(entry_enabled(&items, "Close Other Tabs"), Some(true));
}

#[test]
fn tab_context_menu_shows_close_all_but_pinned_only_with_pinned_and_unpinned_tabs() {
    let mixed = tab_context_menu_items(&TabMenuSnapshot {
        tab_count: 3,
        pinned_tab_count: 1,
        clicked_index: 1,
        ..single_tab()
    });
    assert!(labels(&mixed).contains(&"Close All but Pinned"));

    let all_pinned = tab_context_menu_items(&TabMenuSnapshot {
        tab_count: 2,
        pinned_tab_count: 2,
        ..single_tab()
    });
    assert!(!labels(&all_pinned).contains(&"Close All but Pinned"));

    let none_pinned = tab_context_menu_items(&TabMenuSnapshot {
        tab_count: 2,
        ..single_tab()
    });
    assert!(!labels(&none_pinned).contains(&"Close All but Pinned"));
}

#[test]
fn tab_context_menu_left_and_right_entries_follow_unpinned_neighbors() {
    let first = tab_context_menu_items(&TabMenuSnapshot {
        tab_count: 3,
        clicked_index: 0,
        ..single_tab()
    });
    assert!(!labels(&first).contains(&"Close Tabs to the Left"));
    assert!(labels(&first).contains(&"Close Tabs to the Right"));

    let last = tab_context_menu_items(&TabMenuSnapshot {
        tab_count: 3,
        clicked_index: 2,
        ..single_tab()
    });
    assert!(labels(&last).contains(&"Close Tabs to the Left"));
    assert!(!labels(&last).contains(&"Close Tabs to the Right"));

    let middle = tab_context_menu_items(&TabMenuSnapshot {
        tab_count: 3,
        clicked_index: 1,
        ..single_tab()
    });
    assert_eq!(
        labels(&middle)[..5],
        [
            "Close",
            "Close Other Tabs",
            "Close All Tabs",
            "Close Tabs to the Left",
            "Close Tabs to the Right",
        ]
    );

    let first_unpinned_after_pinned = tab_context_menu_items(&TabMenuSnapshot {
        tab_count: 3,
        pinned_tab_count: 2,
        clicked_index: 2,
        ..single_tab()
    });
    assert!(
        !labels(&first_unpinned_after_pinned).contains(&"Close Tabs to the Left"),
        "only pinned tabs sit to the left, so nothing there can be closed"
    );

    let pinned_before_unpinned = tab_context_menu_items(&TabMenuSnapshot {
        tab_count: 3,
        pinned_tab_count: 2,
        clicked_index: 0,
        ..single_tab()
    });
    assert!(!labels(&pinned_before_unpinned).contains(&"Close Tabs to the Left"));
    assert!(
        labels(&pinned_before_unpinned).contains(&"Close Tabs to the Right"),
        "an unpinned tab sits to the right of the pinned neighbor"
    );

    let last_pinned = tab_context_menu_items(&TabMenuSnapshot {
        tab_count: 2,
        pinned_tab_count: 2,
        clicked_index: 0,
        ..single_tab()
    });
    assert!(!labels(&last_pinned).contains(&"Close Tabs to the Right"));
    assert!(labels(&last_pinned).contains(&"Unpin Tab"));
}

#[test]
fn tab_context_menu_split_entries_follow_split_ability_and_tab_count() {
    let cannot_split = tab_context_menu_items(&TabMenuSnapshot {
        can_split: false,
        ..single_tab()
    });
    for label in [
        "Split Right",
        "Split and Move Right",
        "Split Down",
        "Split and Move Down",
    ] {
        assert!(!labels(&cannot_split).contains(&label));
    }

    let two_tabs = tab_context_menu_items(&TabMenuSnapshot {
        tab_count: 2,
        ..single_tab()
    });
    let two_tab_labels = labels(&two_tabs);
    let split_right = two_tab_labels
        .iter()
        .position(|label| *label == "Split Right")
        .expect("Split Right is shown for a splittable tab");
    assert_eq!(
        two_tab_labels[split_right..split_right + 4],
        [
            "Split Right",
            "Split and Move Right",
            "Split Down",
            "Split and Move Down",
        ]
    );

    let two_tabs_cannot_split = tab_context_menu_items(&TabMenuSnapshot {
        tab_count: 2,
        can_split: false,
        ..single_tab()
    });
    let labels_without_split = labels(&two_tabs_cannot_split);
    assert!(!labels_without_split.contains(&"Split Right"));
    assert!(labels_without_split.contains(&"Split and Move Right"));
    assert!(labels_without_split.contains(&"Split and Move Down"));
}

#[test]
fn tab_context_menu_unsplit_entries_and_group_labels_follow_pane_count() {
    let one_pane = labels(&tab_context_menu_items(&single_tab()));
    assert!(!one_pane.contains(&"Unsplit"));
    assert!(!one_pane.contains(&"Unsplit All"));
    assert!(one_pane.contains(&"Close All Tabs"));

    let two_panes = labels(&tab_context_menu_items(&TabMenuSnapshot {
        split_pane_count: 2,
        tab_count: 2,
        pinned_tab_count: 1,
        clicked_index: 1,
        ..single_tab()
    }));
    assert!(two_panes.contains(&"Unsplit"));
    assert!(!two_panes.contains(&"Unsplit All"));
    assert!(two_panes.contains(&"Close All Tabs In Group"));
    assert!(two_panes.contains(&"Close All but Pinned In Group"));
    assert!(!two_panes.contains(&"Close All Tabs"));

    let three_panes = labels(&tab_context_menu_items(&TabMenuSnapshot {
        split_pane_count: 3,
        ..single_tab()
    }));
    let unsplit = three_panes
        .iter()
        .position(|label| *label == "Unsplit")
        .expect("Unsplit is shown while split");
    assert_eq!(three_panes[unsplit + 1], "Unsplit All");
    assert_eq!(
        three_panes[unsplit - 1],
        "Split Down",
        "Unsplit follows the split entries without a separator"
    );
}

#[test]
fn tab_context_menu_copy_path_submenu_lists_file_references() {
    let with_content_root = tab_context_menu_items(&TabMenuSnapshot {
        file: Some(local_file()),
        ..single_tab()
    });
    let copy_path = submenu(&with_content_root, COPY_PATH_SUBMENU_LABEL)
        .expect("file tabs offer the Copy Path/Reference submenu");
    assert_eq!(
        labels(copy_path),
        vec![
            "Absolute Path",
            "File Name",
            SEPARATOR,
            "Path from Content Root"
        ]
    );
    assert_eq!(
        labels(&with_content_root)[..5],
        [
            "Close",
            "Close Other Tabs",
            "Close All Tabs",
            SEPARATOR,
            COPY_PATH_SUBMENU_LABEL
        ]
    );

    let single_file_worktree = tab_context_menu_items(&TabMenuSnapshot {
        file: Some(TabFileSnapshot {
            has_content_root_path: false,
            ..local_file()
        }),
        ..single_tab()
    });
    let copy_path = submenu(&single_file_worktree, COPY_PATH_SUBMENU_LABEL)
        .expect("file tabs offer the Copy Path/Reference submenu");
    assert_eq!(labels(copy_path), vec!["Absolute Path", "File Name"]);

    let in_repository = tab_context_menu_items(&TabMenuSnapshot {
        file: Some(TabFileSnapshot {
            has_repository_path: true,
            ..local_file()
        }),
        ..single_tab()
    });
    let copy_path = submenu(&in_repository, COPY_PATH_SUBMENU_LABEL)
        .expect("file tabs offer the Copy Path/Reference submenu");
    assert_eq!(
        labels(copy_path),
        vec![
            "Absolute Path",
            "File Name",
            SEPARATOR,
            "Path from Content Root",
            "Path from Repository Root",
        ]
    );

    let without_file = tab_context_menu_items(&single_tab());
    assert!(submenu(&without_file, COPY_PATH_SUBMENU_LABEL).is_none());
}

#[test]
fn tab_context_menu_open_in_and_git_submenus_follow_file_state() {
    let local_in_repository = tab_context_menu_items(&TabMenuSnapshot {
        file: Some(TabFileSnapshot {
            has_repository_path: true,
            ..local_file()
        }),
        ..single_tab()
    });
    let open_in = submenu(&local_in_repository, OPEN_IN_SUBMENU_LABEL)
        .expect("local file tabs offer Open In");
    assert_eq!(labels(open_in), vec!["Finder", "Terminal"]);
    let git = submenu(&local_in_repository, GIT_SUBMENU_LABEL)
        .expect("files in a repository offer the Git submenu");
    assert_eq!(
        labels(git),
        vec!["Open File Permalink", "Copy File Permalink"]
    );
    assert_eq!(
        labels(&local_in_repository)[labels(&local_in_repository).len() - 6..],
        [
            SEPARATOR,
            "Reopen Closed Tab",
            SEPARATOR,
            OPEN_IN_SUBMENU_LABEL,
            SEPARATOR,
            GIT_SUBMENU_LABEL,
        ]
    );

    let local_outside_repository = tab_context_menu_items(&TabMenuSnapshot {
        file: Some(local_file()),
        ..single_tab()
    });
    assert!(submenu(&local_outside_repository, GIT_SUBMENU_LABEL).is_none());
    assert!(submenu(&local_outside_repository, OPEN_IN_SUBMENU_LABEL).is_some());

    let remote_in_repository = tab_context_menu_items(&TabMenuSnapshot {
        file: Some(TabFileSnapshot {
            is_local: false,
            has_repository_path: true,
            ..local_file()
        }),
        ..single_tab()
    });
    assert!(submenu(&remote_in_repository, OPEN_IN_SUBMENU_LABEL).is_none());
    assert!(submenu(&remote_in_repository, GIT_SUBMENU_LABEL).is_some());

    let without_parent = tab_context_menu_items(&TabMenuSnapshot {
        file: Some(TabFileSnapshot {
            has_parent_directory: false,
            ..local_file()
        }),
        ..single_tab()
    });
    let open_in =
        submenu(&without_parent, OPEN_IN_SUBMENU_LABEL).expect("local file tabs offer Open In");
    assert_eq!(labels(open_in), vec!["Finder"]);

    let without_file = tab_context_menu_items(&single_tab());
    assert!(submenu(&without_file, OPEN_IN_SUBMENU_LABEL).is_none());
    assert!(submenu(&without_file, GIT_SUBMENU_LABEL).is_none());
}

#[test]
fn tab_context_menu_preview_tab_offers_keep_tab_open() {
    let preview = labels(&tab_context_menu_items(&TabMenuSnapshot {
        is_preview: true,
        ..single_tab()
    }));
    let pin = preview
        .iter()
        .position(|label| *label == "Pin Tab")
        .expect("Pin Tab is always shown");
    assert_eq!(
        preview[pin..pin + 3],
        ["Pin Tab", "Keep Tab Open", "Configure Editor Tabs…"]
    );

    let regular = labels(&tab_context_menu_items(&single_tab()));
    assert!(!regular.contains(&"Keep Tab Open"));
}

#[test]
fn tab_context_menu_is_well_formed_for_every_state() {
    let files = [
        None,
        Some(local_file()),
        Some(TabFileSnapshot {
            has_content_root_path: false,
            has_repository_path: true,
            is_local: false,
            has_parent_directory: false,
        }),
    ];
    for tab_count in 1..=3 {
        for pinned_tab_count in 0..=tab_count {
            for clicked_index in 0..tab_count {
                for split_pane_count in 1..=3 {
                    for can_split in [false, true] {
                        for is_preview in [false, true] {
                            for file in files {
                                let items = tab_context_menu_items(&TabMenuSnapshot {
                                    tab_count,
                                    pinned_tab_count,
                                    clicked_index,
                                    is_preview,
                                    can_split,
                                    split_pane_count,
                                    file,
                                });
                                assert_eq!(
                                    items.first(),
                                    Some(&TabMenuItem::entry("Close", TabMenuCommand::Close))
                                );
                                assert_well_formed(&items);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn tab_bar_more_menu_lists_intellij_entries() {
    let one_pane = tab_bar_more_menu_items(1);
    assert_eq!(
        labels(&one_pane),
        vec![
            "Recent Files",
            "Go to File…",
            SEPARATOR,
            "Close All Tabs",
            "Reopen Closed Tab",
            SEPARATOR,
            "Configure Editor Tabs…",
        ]
    );
    assert_well_formed(&one_pane);

    let three_panes = tab_bar_more_menu_items(3);
    assert_eq!(
        labels(&three_panes),
        vec![
            "Recent Files",
            "Go to File…",
            SEPARATOR,
            "Close All Tabs In Group",
            "Reopen Closed Tab",
            SEPARATOR,
            "Unsplit",
            "Unsplit All",
            SEPARATOR,
            "Configure Editor Tabs…",
        ]
    );
    assert_well_formed(&three_panes);

    let two_panes = labels(&tab_bar_more_menu_items(2));
    assert!(two_panes.contains(&"Unsplit"));
    assert!(!two_panes.contains(&"Unsplit All"));
}

#[gpui::test]
fn commands_without_a_pane_method_dispatch_their_action(cx: &mut gpui::TestAppContext) {
    let dispatched = Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|cx| {
        let log = dispatched.clone();
        cx.on_action(move |_: &zed_actions::OpenSettingsAt, _| log.borrow_mut().push("settings"));
        let log = dispatched.clone();
        cx.on_action(move |_: &ToggleFileFinder, _| log.borrow_mut().push("recent files"));
        let log = dispatched.clone();
        cx.on_action(move |_: &search_everywhere::Toggle, _| log.borrow_mut().push("go to file"));
    });
    let cx = cx.add_empty_window();
    let target = TabMenuTarget {
        pane: WeakEntity::new_invalid(),
        workspace: WeakEntity::new_invalid(),
        item_id: None,
        file: None,
    };
    for command in [
        TabMenuCommand::ConfigureEditorTabs,
        TabMenuCommand::RecentFiles,
        TabMenuCommand::GoToFile,
    ] {
        cx.update(|window, cx| target.run(command, window, cx));
        cx.run_until_parked();
    }
    assert_eq!(
        *dispatched.borrow(),
        ["settings", "recent files", "go to file"]
    );
}
