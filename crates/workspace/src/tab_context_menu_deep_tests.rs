use super::*;
use zed_actions::search_everywhere;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn labels(items: &[TabMenuItem]) -> Vec<String> {
    items
        .iter()
        .map(|item| match item {
            TabMenuItem::Entry { label, .. } => (*label).to_string(),
            TabMenuItem::Separator => "-".to_string(),
            TabMenuItem::Submenu { label, .. } => format!("{label}>"),
        })
        .collect()
}

fn snapshot(
    tab_count: usize,
    pinned_tab_count: usize,
    clicked_index: usize,
    is_preview: bool,
    can_split: bool,
    split_pane_count: usize,
    file: Option<TabFileSnapshot>,
) -> TabMenuSnapshot {
    TabMenuSnapshot {
        tab_count,
        pinned_tab_count,
        clicked_index,
        is_preview,
        can_split,
        split_pane_count,
        file,
    }
}

fn menu_labels(snapshot: &TabMenuSnapshot) -> Vec<String> {
    labels(&tab_context_menu_items(snapshot))
}

fn file_snapshot(
    has_content_root_path: bool,
    has_repository_path: bool,
    is_local: bool,
    has_parent_directory: bool,
) -> TabFileSnapshot {
    TabFileSnapshot {
        has_content_root_path,
        has_repository_path,
        is_local,
        has_parent_directory,
    }
}

#[test]
fn close_all_tabs_label_without_split() {
    assert_eq!(close_all_tabs_label(false), "Close All Tabs");
}

#[test]
fn close_all_tabs_label_with_split() {
    assert_eq!(close_all_tabs_label(true), "Close All Tabs In Group");
}

#[test]
fn unsplit_items_zero_panes() {
    assert!(unsplit_items(0).is_empty());
}

#[test]
fn unsplit_items_one_pane() {
    assert!(unsplit_items(1).is_empty());
}

#[test]
fn unsplit_items_two_panes_has_unsplit_only() {
    assert_eq!(labels(&unsplit_items(2)), strings(&["Unsplit"]));
}

#[test]
fn unsplit_items_three_panes_has_unsplit_all() {
    assert_eq!(
        labels(&unsplit_items(3)),
        strings(&["Unsplit", "Unsplit All"])
    );
}

#[test]
fn unsplit_items_many_panes_has_both_entries() {
    assert_eq!(
        labels(&unsplit_items(99)),
        strings(&["Unsplit", "Unsplit All"])
    );
}

#[test]
fn copy_path_items_keep_only_requested_paths() {
    let none = file_snapshot(false, false, true, true);
    let both = file_snapshot(true, true, true, true);
    let content = file_snapshot(true, false, true, true);
    let repo = file_snapshot(false, true, true, true);
    let base = strings(&["Absolute Path", "File Name", "-"]);
    assert_eq!(labels(&copy_path_items(&none)), base);
    let mut with_content = base.clone();
    with_content.push("Path from Content Root".to_string());
    assert_eq!(labels(&copy_path_items(&content)), with_content);
    let mut with_repo = base.clone();
    with_repo.push("Path from Repository Root".to_string());
    assert_eq!(labels(&copy_path_items(&repo)), with_repo);
    let mut with_both = base;
    with_both.push("Path from Content Root".to_string());
    with_both.push("Path from Repository Root".to_string());
    assert_eq!(labels(&copy_path_items(&both)), with_both);
}

#[test]
fn open_in_items_always_offer_finder() {
    let file = file_snapshot(false, false, true, false);
    assert_eq!(labels(&open_in_items(&file)), strings(&["Finder"]));
}

#[test]
fn open_in_items_offer_terminal_when_there_is_a_parent_directory() {
    let file = file_snapshot(false, false, true, true);
    assert_eq!(
        labels(&open_in_items(&file)),
        strings(&["Finder", "Terminal"])
    );
}

#[test]
fn open_in_items_ignore_non_parent_fields() {
    let file = file_snapshot(true, true, false, false);
    assert_eq!(labels(&open_in_items(&file)), strings(&["Finder"]));
}

#[test]
fn open_in_items_terminal_only_controlled_by_parent_flag() {
    let file = file_snapshot(true, true, false, true);
    assert_eq!(
        labels(&open_in_items(&file)),
        strings(&["Finder", "Terminal"])
    );
}

#[test]
fn normalized_empty_items() {
    assert!(normalized(Vec::new()).is_empty());
}

#[test]
fn normalized_drops_leading_separator() {
    let items = vec![
        TabMenuItem::Separator,
        TabMenuItem::entry("A", TabMenuCommand::Close),
    ];
    assert_eq!(labels(&normalized(items)), strings(&["A"]));
}

#[test]
fn normalized_drops_trailing_separator() {
    let items = vec![
        TabMenuItem::entry("A", TabMenuCommand::Close),
        TabMenuItem::Separator,
    ];
    assert_eq!(labels(&normalized(items)), strings(&["A"]));
}

#[test]
fn normalized_collapses_consecutive_separators() {
    let items = vec![
        TabMenuItem::entry("A", TabMenuCommand::Close),
        TabMenuItem::Separator,
        TabMenuItem::Separator,
        TabMenuItem::Separator,
        TabMenuItem::entry("B", TabMenuCommand::Close),
    ];
    assert_eq!(labels(&normalized(items)), strings(&["A", "-", "B"]));
}

#[test]
fn normalized_drops_empty_submenu() {
    let items = vec![
        TabMenuItem::entry("A", TabMenuCommand::Close),
        TabMenuItem::Submenu {
            label: "Empty",
            items: Vec::new(),
        },
    ];
    assert_eq!(labels(&normalized(items)), strings(&["A"]));
}

#[test]
fn normalized_drops_submenu_containing_only_empty_submenu() {
    let items = vec![TabMenuItem::Submenu {
        label: "Outer",
        items: vec![TabMenuItem::Submenu {
            label: "Inner",
            items: Vec::new(),
        }],
    }];
    assert!(normalized(items).is_empty());
}

#[test]
fn normalized_keeps_nonempty_submenu() {
    let items = vec![TabMenuItem::Submenu {
        label: "Sub",
        items: vec![TabMenuItem::entry("A", TabMenuCommand::Close)],
    }];
    assert_eq!(labels(&normalized(items)), strings(&["Sub>"]));
}

#[test]
fn normalized_removes_separators_inside_submenu() {
    let items = vec![TabMenuItem::Submenu {
        label: "Sub",
        items: vec![
            TabMenuItem::Separator,
            TabMenuItem::entry("A", TabMenuCommand::Close),
            TabMenuItem::Separator,
            TabMenuItem::Separator,
            TabMenuItem::entry("B", TabMenuCommand::Close),
            TabMenuItem::Separator,
        ],
    }];
    let result = normalized(items);
    let [TabMenuItem::Submenu { items, .. }] = result.as_slice() else {
        panic!("expected submenu, got {:?}", labels(&result));
    };
    assert_eq!(labels(items), strings(&["A", "-", "B"]));
}

#[test]
fn normalized_keeps_single_separator_between_submenus() {
    let items = vec![
        TabMenuItem::Submenu {
            label: "A",
            items: vec![TabMenuItem::entry("a", TabMenuCommand::Close)],
        },
        TabMenuItem::Separator,
        TabMenuItem::Submenu {
            label: "B",
            items: vec![TabMenuItem::entry("b", TabMenuCommand::Close)],
        },
    ];
    assert_eq!(labels(&normalized(items)), strings(&["A>", "-", "B>"]));
}

#[test]
fn normalized_drops_only_separators() {
    let items = vec![TabMenuItem::Separator, TabMenuItem::Separator];
    assert!(normalized(items).is_empty());
}

#[test]
fn normalized_collapses_separator_around_dropped_submenu() {
    let items = vec![
        TabMenuItem::entry("A", TabMenuCommand::Close),
        TabMenuItem::Separator,
        TabMenuItem::Submenu {
            label: "Empty",
            items: Vec::new(),
        },
        TabMenuItem::Separator,
        TabMenuItem::entry("B", TabMenuCommand::Close),
    ];
    assert_eq!(labels(&normalized(items)), strings(&["A", "-", "B"]));
}

#[test]
fn single_unpinned_tab_menu_has_intellij_order() {
    let labels = menu_labels(&snapshot(1, 0, 0, false, true, 1, None));
    assert_eq!(
        labels,
        strings(&[
            "Close",
            "Close Other Tabs",
            "Close All Tabs",
            "-",
            "Split Right",
            "Split Down",
            "-",
            "Pin Tab",
            "Configure Editor Tabs…",
            "-",
            "Reopen Closed Tab",
        ])
    );
}

#[test]
fn two_tabs_add_right_and_split_move_entries() {
    let labels = menu_labels(&snapshot(2, 0, 0, false, true, 1, None));
    assert_eq!(
        labels,
        strings(&[
            "Close",
            "Close Other Tabs",
            "Close All Tabs",
            "Close Tabs to the Right",
            "-",
            "Split Right",
            "Split and Move Right",
            "Split Down",
            "Split and Move Down",
            "-",
            "Pin Tab",
            "Configure Editor Tabs…",
            "-",
            "Reopen Closed Tab",
        ])
    );
}

#[test]
fn middle_tab_with_tabs_both_sides_offers_both_close_directions() {
    let labels = menu_labels(&snapshot(3, 0, 1, false, true, 1, None));
    assert_eq!(
        labels,
        strings(&[
            "Close",
            "Close Other Tabs",
            "Close All Tabs",
            "Close Tabs to the Left",
            "Close Tabs to the Right",
            "-",
            "Split Right",
            "Split and Move Right",
            "Split Down",
            "Split and Move Down",
            "-",
            "Pin Tab",
            "Configure Editor Tabs…",
            "-",
            "Reopen Closed Tab",
        ])
    );
}

#[test]
fn pinned_clicked_tab_offers_unpin_and_close_all_but_pinned() {
    let labels = menu_labels(&snapshot(2, 1, 0, false, true, 1, None));
    assert_eq!(
        labels,
        strings(&[
            "Close",
            "Close Other Tabs",
            "Close All Tabs",
            "Close All but Pinned",
            "Close Tabs to the Right",
            "-",
            "Split Right",
            "Split and Move Right",
            "Split Down",
            "Split and Move Down",
            "-",
            "Unpin Tab",
            "Configure Editor Tabs…",
            "-",
            "Reopen Closed Tab",
        ])
    );
}

#[test]
fn first_unpinned_tab_after_pinned_tab_has_no_left_close_entry() {
    let labels = menu_labels(&snapshot(3, 1, 1, false, true, 1, None));
    assert!(!labels.contains(&"Close Tabs to the Left".to_string()));
    assert!(labels.contains(&"Close Tabs to the Right".to_string()));
    assert!(labels.contains(&"Close All but Pinned".to_string()));
    assert!(labels.contains(&"Pin Tab".to_string()));
}

#[test]
fn unpinned_tab_with_unpinned_left_neighbour_offers_left_close() {
    let labels = menu_labels(&snapshot(5, 2, 3, false, true, 1, None));
    assert!(labels.contains(&"Close Tabs to the Left".to_string()));
    assert!(labels.contains(&"Close Tabs to the Right".to_string()));
    assert!(labels.contains(&"Close All but Pinned".to_string()));
    assert!(labels.contains(&"Pin Tab".to_string()));
}

#[test]
fn last_unpinned_tab_offers_left_close_only() {
    let labels = menu_labels(&snapshot(5, 2, 4, false, true, 1, None));
    assert!(labels.contains(&"Close Tabs to the Left".to_string()));
    assert!(!labels.contains(&"Close Tabs to the Right".to_string()));
}

#[test]
fn all_pinned_tabs_have_no_close_all_but_pinned_entry() {
    let labels = menu_labels(&snapshot(2, 2, 1, false, true, 1, None));
    assert!(!labels.contains(&"Close All but Pinned".to_string()));
    assert!(labels.contains(&"Unpin Tab".to_string()));
    assert!(!labels.contains(&"Close Tabs to the Right".to_string()));
}

#[test]
fn pinned_count_is_clamped_to_tab_count() {
    let labels = menu_labels(&snapshot(2, 9, 0, false, true, 1, None));
    assert!(!labels.contains(&"Close All but Pinned".to_string()));
    assert!(labels.contains(&"Unpin Tab".to_string()));
}

#[test]
fn split_pane_uses_in_group_close_all_label_and_unsplit() {
    let labels = menu_labels(&snapshot(1, 0, 0, false, true, 2, None));
    assert_eq!(
        labels,
        strings(&[
            "Close",
            "Close Other Tabs",
            "Close All Tabs In Group",
            "-",
            "Split Right",
            "Split Down",
            "Unsplit",
            "-",
            "Pin Tab",
            "Configure Editor Tabs…",
            "-",
            "Reopen Closed Tab",
        ])
    );
}

#[test]
fn split_menu_adds_unsplit_all_and_hides_split_when_not_allowed() {
    let labels = menu_labels(&snapshot(1, 0, 0, false, false, 3, None));
    assert_eq!(
        labels,
        strings(&[
            "Close",
            "Close Other Tabs",
            "Close All Tabs In Group",
            "-",
            "Unsplit",
            "Unsplit All",
            "-",
            "Pin Tab",
            "Configure Editor Tabs…",
            "-",
            "Reopen Closed Tab",
        ])
    );
}

#[test]
fn preview_tab_offers_keep_tab_open() {
    let labels = menu_labels(&snapshot(1, 0, 0, true, true, 1, None));
    let pin = labels.iter().position(|label| label == "Pin Tab").unwrap();
    let keep = labels
        .iter()
        .position(|label| label == "Keep Tab Open")
        .unwrap();
    let configure = labels
        .iter()
        .position(|label| label == "Configure Editor Tabs…")
        .unwrap();
    assert!(pin < keep && keep < configure);
}

#[test]
fn local_file_menu_offers_copy_path_open_in_and_git_submenus() {
    let file = file_snapshot(true, true, true, true);
    let labels = menu_labels(&snapshot(1, 0, 0, false, false, 1, Some(file)));
    assert_eq!(
        labels,
        strings(&[
            "Close",
            "Close Other Tabs",
            "Close All Tabs",
            "-",
            "Copy Path/Reference…>",
            "-",
            "Pin Tab",
            "Configure Editor Tabs…",
            "-",
            "Reopen Closed Tab",
            "-",
            "Open In>",
            "-",
            "Git>",
        ])
    );
}

#[test]
fn remote_file_menu_offers_copy_path_but_no_open_in() {
    let file = file_snapshot(true, true, false, true);
    let labels = menu_labels(&snapshot(1, 0, 0, false, false, 1, Some(file)));
    assert!(labels.contains(&"Copy Path/Reference…>".to_string()));
    assert!(!labels.contains(&"Open In>".to_string()));
    assert!(labels.contains(&"Git>".to_string()));
}

#[test]
fn file_without_repository_omits_git_submenu() {
    let file = file_snapshot(true, false, true, true);
    let labels = menu_labels(&snapshot(1, 0, 0, false, false, 1, Some(file)));
    assert!(!labels.contains(&"Git>".to_string()));
    assert!(labels.contains(&"Open In>".to_string()));
}

#[test]
fn no_file_omits_copy_path_submenu() {
    let labels = menu_labels(&snapshot(1, 0, 0, false, false, 1, None));
    assert!(!labels.contains(&"Copy Path/Reference…>".to_string()));
}

macro_rules! more_menu_case {
    ($name:ident, $split:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(labels(&tab_bar_more_menu_items($split)), strings($expected));
        }
    };
}

more_menu_case!(
    more_menu_single_pane,
    1,
    &[
        "Recent Files",
        "Go to File…",
        "-",
        "Close All Tabs",
        "Reopen Closed Tab",
        "-",
        "Configure Editor Tabs…",
    ]
);
more_menu_case!(
    more_menu_two_panes,
    2,
    &[
        "Recent Files",
        "Go to File…",
        "-",
        "Close All Tabs In Group",
        "Reopen Closed Tab",
        "-",
        "Unsplit",
        "-",
        "Configure Editor Tabs…",
    ]
);
more_menu_case!(
    more_menu_three_panes,
    3,
    &[
        "Recent Files",
        "Go to File…",
        "-",
        "Close All Tabs In Group",
        "Reopen Closed Tab",
        "-",
        "Unsplit",
        "Unsplit All",
        "-",
        "Configure Editor Tabs…",
    ]
);
more_menu_case!(
    more_menu_many_panes,
    12,
    &[
        "Recent Files",
        "Go to File…",
        "-",
        "Close All Tabs In Group",
        "Reopen Closed Tab",
        "-",
        "Unsplit",
        "Unsplit All",
        "-",
        "Configure Editor Tabs…",
    ]
);

macro_rules! command_action_case {
    ($name:ident, $variant:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!($variant.action().is_some(), $expected);
        }
    };
}

command_action_case!(action_close, TabMenuCommand::Close, true);
command_action_case!(
    action_close_other_tabs,
    TabMenuCommand::CloseOtherTabs,
    true
);
command_action_case!(action_close_all_tabs, TabMenuCommand::CloseAllTabs, true);
command_action_case!(
    action_close_all_but_pinned,
    TabMenuCommand::CloseAllButPinned,
    true
);
command_action_case!(
    action_close_tabs_left,
    TabMenuCommand::CloseTabsToTheLeft,
    true
);
command_action_case!(
    action_close_tabs_right,
    TabMenuCommand::CloseTabsToTheRight,
    true
);
command_action_case!(
    action_copy_absolute_path,
    TabMenuCommand::CopyAbsolutePath,
    true
);
command_action_case!(
    action_copy_file_name_is_handler_only,
    TabMenuCommand::CopyFileName,
    false
);
command_action_case!(
    action_copy_content_root_path,
    TabMenuCommand::CopyContentRootPath,
    true
);
command_action_case!(
    action_copy_repository_root_path_is_handler_only,
    TabMenuCommand::CopyRepositoryRootPath,
    false
);
command_action_case!(action_split_right, TabMenuCommand::SplitRight, true);
command_action_case!(
    action_split_and_move_right,
    TabMenuCommand::SplitAndMoveRight,
    true
);
command_action_case!(action_split_down, TabMenuCommand::SplitDown, true);
command_action_case!(
    action_split_and_move_down,
    TabMenuCommand::SplitAndMoveDown,
    true
);
command_action_case!(action_unsplit, TabMenuCommand::Unsplit, true);
command_action_case!(action_unsplit_all, TabMenuCommand::UnsplitAll, true);
command_action_case!(action_pin_tab, TabMenuCommand::PinTab, true);
command_action_case!(action_unpin_tab, TabMenuCommand::UnpinTab, true);
command_action_case!(
    action_keep_tab_open_is_handler_only,
    TabMenuCommand::KeepTabOpen,
    false
);
command_action_case!(
    action_configure_editor_tabs,
    TabMenuCommand::ConfigureEditorTabs,
    true
);
command_action_case!(
    action_reopen_closed_tab,
    TabMenuCommand::ReopenClosedTab,
    true
);
command_action_case!(
    action_reveal_in_finder,
    TabMenuCommand::RevealInFinder,
    true
);
command_action_case!(
    action_open_in_terminal,
    TabMenuCommand::OpenInTerminal,
    true
);
command_action_case!(
    action_open_file_permalink,
    TabMenuCommand::OpenFilePermalink,
    true
);
command_action_case!(
    action_copy_file_permalink,
    TabMenuCommand::CopyFilePermalink,
    true
);
command_action_case!(action_recent_files, TabMenuCommand::RecentFiles, true);
command_action_case!(action_go_to_file, TabMenuCommand::GoToFile, true);

#[test]
fn close_other_tabs_action_targets_the_clicked_tab() {
    let action = close_other_tabs_action();
    assert_eq!(action.close_pinned, false);
}

#[test]
fn close_other_tabs_action_has_no_save_intent() {
    assert!(close_other_tabs_action().save_intent.is_none());
}

#[test]
fn close_all_tabs_action_can_close_pinned_tabs() {
    assert!(close_all_tabs_action(true).close_pinned);
}

#[test]
fn close_all_tabs_action_can_keep_pinned_tabs() {
    assert!(!close_all_tabs_action(false).close_pinned);
}

#[test]
fn close_all_tabs_actions_have_no_save_intent() {
    assert!(close_all_tabs_action(true).save_intent.is_none());
    assert!(close_all_tabs_action(false).save_intent.is_none());
}

#[test]
fn configure_editor_tabs_action_opens_the_tab_bar_setting() {
    let action = configure_editor_tabs_action();
    assert_eq!(action.path, CONFIGURE_EDITOR_TABS_SETTING_PATH);
    assert!(action.target.is_none());
}

#[test]
fn go_to_file_action_targets_the_files_tab() {
    let action = go_to_file_action();
    assert_eq!(action.tab, Some(search_everywhere::Tab::Files));
}

#[test]
fn tab_bar_more_menu_tooltip_is_descriptive() {
    assert_eq!(
        TAB_BAR_MORE_MENU_TOOLTIP,
        "Recent Files, Tab Actions, and More"
    );
}

#[test]
fn submenu_label_constants_match_the_menu() {
    assert_eq!(COPY_PATH_SUBMENU_LABEL, "Copy Path/Reference…");
    assert_eq!(OPEN_IN_SUBMENU_LABEL, "Open In");
    assert_eq!(GIT_SUBMENU_LABEL, "Git");
}
