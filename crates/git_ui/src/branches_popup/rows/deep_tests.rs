use collections::{HashMap, HashSet};

use gpui::SharedString;
use project::git_store::RepositoryId;
use ui::{ContextMenu, PopoverMenuHandle};

use super::*;
use crate::branches_popup::top_actions::{TopAction, TopActionItem, TopActionKind};

fn choice(name: &str, branch: Option<&str>, index: usize) -> RepositoryChoice {
    RepositoryChoice {
        id: RepositoryId(index as u64),
        name: SharedString::from(name.to_string()),
        branch: branch.map(|branch| SharedString::from(branch.to_string())),
        is_active: index == 0,
        color_index: index,
    }
}

fn choices(names: &[&str]) -> Vec<RepositoryChoice> {
    names
        .iter()
        .enumerate()
        .map(|(index, name)| choice(name, Some("main"), index))
        .collect()
}

fn action(kind: TopActionKind, label: &str) -> TopAction {
    TopAction {
        kind,
        label: SharedString::from(label.to_string()),
        icon: None,
        enabled: true,
        disabled_reason: None,
    }
}

fn action_item(kind: TopActionKind, label: &str) -> TopActionItem {
    TopActionItem::Action(action(kind, label))
}

fn ref_row_value(section: SectionKind, name: &str, depth: usize, score: i64) -> RefRow {
    RefRow {
        target: RefTarget::local(name.to_string()),
        label: SharedString::from(name.to_string()),
        depth,
        section,
        is_current: false,
        is_favorite: false,
        tracked: None,
        incoming: 0,
        outgoing: 0,
        highlight_positions: Vec::new(),
        score,
    }
}

fn tree_ref(section: SectionKind, name: &str) -> TreeRow {
    let mut row = ref_row_value(section, name, 1, 0);
    row.target = match section {
        SectionKind::Recent | SectionKind::Local => RefTarget::local(name.to_string()),
        SectionKind::Remote => RefTarget::remote(name.to_string()),
        SectionKind::Tags => RefTarget::tag(name.to_string()),
    };
    TreeRow::Ref(row)
}

fn popup_ref(section: SectionKind, name: &str, depth: usize, score: i64) -> PopupRow {
    PopupRow::Ref(RefEntry {
        row: ref_row_value(section, name, depth, score),
        menu_handle: PopoverMenuHandle::default(),
    })
}

fn popup_action(matched: bool, score: i64) -> PopupRow {
    PopupRow::Action {
        action: action(TopActionKind::Commit, "Commit…"),
        highlight_positions: Vec::new(),
        score,
        matched,
    }
}

fn popup_repository(matched: bool, score: i64) -> PopupRow {
    PopupRow::Repository(RepositoryRow {
        choice: choice("repo", Some("main"), 0),
        highlight_positions: Vec::new(),
        score,
        matched,
    })
}

fn section_row(kind: SectionKind, expanded: bool) -> PopupRow {
    PopupRow::Section(SectionRow { kind, expanded })
}

fn folder_row(section: SectionKind, path: &str, depth: usize, expanded: bool) -> PopupRow {
    PopupRow::Folder(FolderRow {
        path: SharedString::from(path.to_string()),
        label: SharedString::from(path.rsplit('/').next().unwrap_or(path).to_string()),
        depth,
        section,
        expanded,
    })
}

struct BuildArgs<'a> {
    query: &'a str,
    show_actions: bool,
    show_repositories: bool,
    top_actions: &'a [TopActionItem],
    repositories: &'a [RepositoryChoice],
    tree_rows: Vec<TreeRow>,
}

impl Default for BuildArgs<'_> {
    fn default() -> Self {
        Self {
            query: "",
            show_actions: true,
            show_repositories: true,
            top_actions: &[],
            repositories: &[],
            tree_rows: Vec::new(),
        }
    }
}

fn build(
    args: BuildArgs<'_>,
    menu_handles: &mut HashMap<(SectionKind, RefTarget), PopoverMenuHandle<ContextMenu>>,
) -> Vec<PopupRow> {
    build_popup_rows(RowsInput {
        query: args.query,
        show_actions_in_search: args.show_actions,
        show_repositories_in_search: args.show_repositories,
        top_actions: args.top_actions,
        repositories: args.repositories,
        tree_rows: args.tree_rows,
        menu_handles,
    })
}

fn build_plain(args: BuildArgs<'_>) -> Vec<PopupRow> {
    build(args, &mut HashMap::default())
}

fn row_kind(row: &PopupRow) -> &'static str {
    match row {
        PopupRow::Separator => "separator",
        PopupRow::Action { .. } => "action",
        PopupRow::Repository(_) => "repository",
        PopupRow::Section(_) => "section",
        PopupRow::Folder(_) => "folder",
        PopupRow::Ref(_) => "ref",
    }
}

fn kinds(rows: &[PopupRow]) -> Vec<&'static str> {
    rows.iter().map(row_kind).collect()
}

#[test]
fn build_popup_rows_with_nothing_returns_empty() {
    assert!(build_plain(BuildArgs::default()).is_empty());
}

#[test]
fn unfiltered_actions_are_emitted_in_input_order() {
    let items = vec![
        action_item(TopActionKind::UpdateProject, "Update Project…"),
        action_item(TopActionKind::Commit, "Commit…"),
        TopActionItem::Separator,
        action_item(TopActionKind::Push, "Push…"),
    ];
    let rows = build_plain(BuildArgs {
        top_actions: &items,
        ..BuildArgs::default()
    });
    let labels: Vec<String> = rows
        .iter()
        .map(|row| match row {
            PopupRow::Action { action, .. } => action.label.to_string(),
            PopupRow::Separator => "---".to_string(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(labels, vec!["Update Project…", "Commit…", "---", "Push…"]);
}

#[test]
fn unfiltered_actions_are_marked_matched() {
    let items = vec![action_item(TopActionKind::Commit, "Commit…")];
    let rows = build_plain(BuildArgs {
        top_actions: &items,
        ..BuildArgs::default()
    });
    match &rows[0] {
        PopupRow::Action { matched, score, .. } => {
            assert!(*matched);
            assert_eq!(*score, 0);
        }
        _ => panic!("expected action row"),
    }
}

#[test]
fn single_repository_is_hidden_when_not_filtering() {
    let repos = choices(&["only"]);
    let rows = build_plain(BuildArgs {
        repositories: &repos,
        ..BuildArgs::default()
    });
    assert!(rows.is_empty());
}

#[test]
fn several_repositories_are_shown_and_marked_matched_when_not_filtering() {
    let repos = choices(&["alpha", "beta"]);
    let rows = build_plain(BuildArgs {
        repositories: &repos,
        ..BuildArgs::default()
    });
    let names: Vec<String> = rows
        .iter()
        .filter_map(|row| match row {
            PopupRow::Repository(row) => Some(row.choice.name.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(names, vec!["alpha", "beta"]);
    assert!(rows.iter().all(|row| match row {
        PopupRow::Repository(row) => row.matched && row.score == 0,
        _ => true,
    }));
}

#[test]
fn unfiltered_repository_rows_carry_choice_metadata() {
    let repos = choices(&["alpha", "beta"]);
    let rows = build_plain(BuildArgs {
        repositories: &repos,
        ..BuildArgs::default()
    });
    let first = rows
        .iter()
        .find_map(|row| match row {
            PopupRow::Repository(row) => Some(row),
            _ => None,
        })
        .expect("repository row");
    assert_eq!(first.choice.id, RepositoryId(0));
    assert!(first.choice.is_active);
    assert_eq!(first.choice.color_index, 0);
    assert_eq!(first.choice.branch.as_deref(), Some("main"));
}

#[test]
fn unfiltered_groups_are_separated_only_between_non_empty_groups() {
    let items = vec![action_item(TopActionKind::Commit, "Commit…")];
    let repos = choices(&["alpha", "beta"]);
    let rows = build_plain(BuildArgs {
        top_actions: &items,
        repositories: &repos,
        tree_rows: vec![tree_ref(SectionKind::Local, "main")],
        ..BuildArgs::default()
    });
    assert_eq!(
        kinds(&rows),
        vec![
            "action",
            "separator",
            "repository",
            "repository",
            "separator",
            "ref"
        ]
    );
}

#[test]
fn empty_action_group_does_not_add_a_leading_separator() {
    let repos = choices(&["alpha", "beta"]);
    let rows = build_plain(BuildArgs {
        repositories: &repos,
        tree_rows: vec![tree_ref(SectionKind::Local, "main")],
        ..BuildArgs::default()
    });
    assert_eq!(
        kinds(&rows),
        vec!["repository", "repository", "separator", "ref"]
    );
}

#[test]
fn filtering_emits_only_matching_actions() {
    let items = vec![
        action_item(TopActionKind::Commit, "Commit…"),
        action_item(TopActionKind::Push, "Push…"),
        action_item(TopActionKind::NewBranch, "New Branch…"),
    ];
    let rows = build_plain(BuildArgs {
        query: "new",
        top_actions: &items,
        ..BuildArgs::default()
    });
    assert_eq!(kinds(&rows), vec!["action"]);
    match &rows[0] {
        PopupRow::Action {
            action,
            matched,
            highlight_positions,
            ..
        } => {
            assert_eq!(action.label.as_ref(), "New Branch…");
            assert!(matched);
            assert_eq!(highlight_positions.as_slice(), &[0, 1, 2][..]);
        }
        _ => panic!("expected action row"),
    }
}

#[test]
fn filtering_unmatched_actions_are_dropped_when_search_enabled() {
    let items = vec![action_item(TopActionKind::Commit, "Commit…")];
    let rows = build_plain(BuildArgs {
        query: "zzz",
        top_actions: &items,
        ..BuildArgs::default()
    });
    assert!(rows.is_empty());
}

#[test]
fn filtering_keeps_unfiltered_actions_when_search_disabled_and_something_matches() {
    let items = vec![
        action_item(TopActionKind::Commit, "Commit…"),
        TopActionItem::Separator,
        action_item(TopActionKind::Push, "Push…"),
    ];
    let rows = build_plain(BuildArgs {
        query: "main",
        show_actions: false,
        top_actions: &items,
        tree_rows: vec![tree_ref(SectionKind::Local, "main")],
        ..BuildArgs::default()
    });
    assert_eq!(
        kinds(&rows),
        vec!["action", "separator", "action", "separator", "ref"]
    );
    assert!(rows.iter().all(|row| match row {
        PopupRow::Action {
            matched,
            highlight_positions,
            ..
        } => !*matched && highlight_positions.is_empty(),
        _ => true,
    }));
}

#[test]
fn filtering_omits_unfiltered_actions_when_nothing_matches() {
    let items = vec![action_item(TopActionKind::Commit, "Commit…")];
    let rows = build_plain(BuildArgs {
        query: "zzz",
        show_actions: false,
        top_actions: &items,
        ..BuildArgs::default()
    });
    assert!(rows.is_empty());
}

#[test]
fn filtering_matches_repository_names_only_with_several_repositories() {
    let single = choices(&["alpha"]);
    let rows = build_plain(BuildArgs {
        query: "alp",
        repositories: &single,
        ..BuildArgs::default()
    });
    assert!(rows.is_empty());

    let several = choices(&["alpha", "beta"]);
    let rows = build_plain(BuildArgs {
        query: "alp",
        repositories: &several,
        ..BuildArgs::default()
    });
    assert_eq!(kinds(&rows), vec!["repository"]);
    match &rows[0] {
        PopupRow::Repository(row) => {
            assert_eq!(row.choice.name.as_ref(), "alpha");
            assert!(row.matched);
            assert_eq!(row.highlight_positions.as_slice(), &[0, 1, 2][..]);
            assert!(row.score > 0);
        }
        _ => panic!("expected repository row"),
    }
}

#[test]
fn filtering_repositories_with_search_toggle_off_shows_them_only_with_other_matches() {
    let repos = choices(&["alpha", "beta"]);
    let rows = build_plain(BuildArgs {
        query: "zzz",
        show_repositories: false,
        repositories: &repos,
        ..BuildArgs::default()
    });
    assert!(rows.is_empty());

    let rows = build_plain(BuildArgs {
        query: "main",
        show_repositories: false,
        repositories: &repos,
        tree_rows: vec![tree_ref(SectionKind::Local, "main")],
        ..BuildArgs::default()
    });
    let repo_rows: Vec<_> = rows
        .iter()
        .filter_map(|row| match row {
            PopupRow::Repository(row) => Some(row),
            _ => None,
        })
        .collect();
    assert_eq!(repo_rows.len(), 2);
    assert!(
        repo_rows
            .iter()
            .all(|row| !row.matched && row.highlight_positions.is_empty() && row.score == 0)
    );
}

#[test]
fn filtering_repository_order_follows_input_order_and_score_is_reported() {
    let repos = choices(&["beta", "alpha"]);
    let rows = build_plain(BuildArgs {
        query: "a",
        repositories: &repos,
        ..BuildArgs::default()
    });
    let names: Vec<String> = rows
        .iter()
        .filter_map(|row| match row {
            PopupRow::Repository(row) => Some(row.choice.name.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(names, vec!["beta", "alpha"]);
    let alpha = rows
        .iter()
        .find_map(|row| match row {
            PopupRow::Repository(row) if row.choice.name.as_ref() == "alpha" => Some(row),
            _ => None,
        })
        .expect("alpha matches");
    assert!(alpha.score > 0);
}

#[test]
fn filtering_groups_actions_repositories_and_tree_with_separators() {
    let items = vec![action_item(TopActionKind::NewBranch, "New Branch…")];
    let repos = choices(&["new-repo", "other"]);
    let rows = build_plain(BuildArgs {
        query: "new",
        top_actions: &items,
        repositories: &repos,
        tree_rows: vec![tree_ref(SectionKind::Local, "new")],
        ..BuildArgs::default()
    });
    assert_eq!(
        kinds(&rows),
        vec!["action", "separator", "repository", "separator", "ref"]
    );
}

#[test]
fn filtering_tree_only_drops_empty_action_and_repository_groups() {
    let rows = build_plain(BuildArgs {
        query: "main",
        tree_rows: vec![tree_ref(SectionKind::Local, "main")],
        ..BuildArgs::default()
    });
    assert_eq!(kinds(&rows), vec!["ref"]);
}

#[test]
fn filtering_with_no_matches_anywhere_is_empty() {
    let items = vec![action_item(TopActionKind::Commit, "Commit…")];
    let repos = choices(&["alpha", "beta"]);
    let rows = build_plain(BuildArgs {
        query: "unmatched",
        top_actions: &items,
        repositories: &repos,
        ..BuildArgs::default()
    });
    assert!(rows.is_empty());
}

#[test]
fn slash_query_uses_unfiltered_rows() {
    let items = vec![action_item(TopActionKind::Commit, "Commit…")];
    let repos = choices(&["alpha", "beta"]);
    let rows = build_plain(BuildArgs {
        query: "/",
        top_actions: &items,
        repositories: &repos,
        tree_rows: vec![tree_ref(SectionKind::Local, "main")],
        ..BuildArgs::default()
    });
    assert_eq!(
        kinds(&rows),
        vec![
            "action",
            "separator",
            "repository",
            "repository",
            "separator",
            "ref"
        ]
    );
}

#[test]
fn whitespace_query_uses_unfiltered_rows() {
    let items = vec![action_item(TopActionKind::Commit, "Commit…")];
    let rows = build_plain(BuildArgs {
        query: "   ",
        top_actions: &items,
        ..BuildArgs::default()
    });
    assert_eq!(kinds(&rows), vec!["action"]);
    assert!(matches!(rows[0], PopupRow::Action { matched: true, .. }));
}

#[test]
fn filtering_tree_rows_as_sections_and_folders_pass_through() {
    let rows = build_plain(BuildArgs {
        query: "x",
        tree_rows: vec![
            TreeRow::Section(SectionRow {
                kind: SectionKind::Local,
                expanded: true,
            }),
            TreeRow::Folder(FolderRow {
                path: SharedString::new_static("feature"),
                label: SharedString::new_static("feature"),
                depth: 1,
                section: SectionKind::Local,
                expanded: true,
            }),
            tree_ref(SectionKind::Local, "x"),
        ],
        ..BuildArgs::default()
    });
    assert_eq!(kinds(&rows), vec!["section", "folder", "ref"]);
}

#[test]
fn menu_handles_are_created_for_every_ref_row() {
    let repos = choices(&["alpha", "beta"]);
    let mut handles = HashMap::default();
    let rows = build(
        BuildArgs {
            tree_rows: vec![
                tree_ref(SectionKind::Local, "main"),
                tree_ref(SectionKind::Remote, "origin/main"),
            ],
            repositories: &repos,
            ..BuildArgs::default()
        },
        &mut handles,
    );
    assert_eq!(handles.len(), 2);
    assert!(handles.contains_key(&(SectionKind::Local, RefTarget::local("main"))));
    assert!(handles.contains_key(&(SectionKind::Remote, RefTarget::remote("origin/main"))));
    let refs = rows
        .iter()
        .filter_map(|row| match row {
            PopupRow::Ref(entry) => Some((entry.row.section, entry.row.target.clone())),
            _ => None,
        })
        .collect::<Vec<_>>();
    for key in &refs {
        assert!(handles.contains_key(key));
    }
}

#[test]
fn menu_handles_for_removed_refs_are_pruned() {
    let mut handles = HashMap::default();
    build(
        BuildArgs {
            tree_rows: vec![tree_ref(SectionKind::Local, "main")],
            ..BuildArgs::default()
        },
        &mut handles,
    );
    assert_eq!(handles.len(), 1);
    build(
        BuildArgs {
            tree_rows: vec![tree_ref(SectionKind::Local, "dev")],
            ..BuildArgs::default()
        },
        &mut handles,
    );
    assert_eq!(handles.len(), 1);
    assert!(handles.contains_key(&(SectionKind::Local, RefTarget::local("dev"))));
    assert!(!handles.contains_key(&(SectionKind::Local, RefTarget::local("main"))));
}

#[test]
fn menu_handles_are_reused_for_same_ref_in_same_section() {
    let mut handles = HashMap::default();
    build(
        BuildArgs {
            tree_rows: vec![tree_ref(SectionKind::Local, "main")],
            ..BuildArgs::default()
        },
        &mut handles,
    );
    let old = handles
        .get(&(SectionKind::Local, RefTarget::local("main")))
        .cloned()
        .expect("handle");
    build(
        BuildArgs {
            tree_rows: vec![tree_ref(SectionKind::Local, "main")],
            ..BuildArgs::default()
        },
        &mut handles,
    );
    let new = handles
        .get(&(SectionKind::Local, RefTarget::local("main")))
        .cloned()
        .expect("handle");
    assert_eq!(old.is_deployed(), new.is_deployed());
    assert_eq!(handles.len(), 1);
}

#[test]
fn separate_sections_get_separate_menu_handles_for_the_same_branch() {
    let mut handles = HashMap::default();
    build(
        BuildArgs {
            tree_rows: vec![
                tree_ref(SectionKind::Recent, "main"),
                tree_ref(SectionKind::Local, "main"),
            ],
            ..BuildArgs::default()
        },
        &mut handles,
    );
    assert_eq!(handles.len(), 2);
}

#[test]
fn is_filtering_ignores_blank_and_lone_slash_only() {
    assert!(!is_filtering(""));
    assert!(!is_filtering(" "));
    assert!(!is_filtering("\n\t"));
    assert!(!is_filtering("/"));
    assert!(!is_filtering(" / "));
    assert!(is_filtering("//"));
    assert!(is_filtering("a"));
    assert!(is_filtering("/a"));
    assert!(is_filtering("a/"));
    assert!(is_filtering("ветка"));
}

#[test]
fn row_keys_identify_each_variant() {
    let action_row = popup_action(true, 0);
    let repository_row = popup_repository(true, 0);
    let section = section_row(SectionKind::Remote, false);
    let folder = folder_row(SectionKind::Remote, "origin/feature", 2, true);
    let reference = popup_ref(SectionKind::Remote, "origin/feature/x", 3, 0);
    assert_eq!(
        action_row.key(),
        Some(RowKey::Action(TopActionKind::Commit))
    );
    assert_eq!(
        repository_row.key(),
        Some(RowKey::Repository(RepositoryId(0)))
    );
    assert_eq!(section.key(), Some(RowKey::Section(SectionKind::Remote)));
    assert_eq!(
        folder.key(),
        Some(RowKey::Folder(
            SectionKind::Remote,
            SharedString::new_static("origin/feature")
        ))
    );
    assert_eq!(
        reference.key(),
        Some(RowKey::Ref(
            SectionKind::Remote,
            RefTarget::local("origin/feature/x")
        ))
    );
}

#[test]
fn separator_has_no_key_depth_or_expansion() {
    let separator = PopupRow::Separator;
    assert_eq!(separator.key(), None);
    assert_eq!(separator.tree_depth(), None);
    assert_eq!(separator.is_expanded(), None);
    assert_eq!(separator.node_id(), None);
    assert!(!separator.is_selectable());
    assert!(!separator.is_tree_container());
}

#[test]
fn action_and_repository_rows_have_no_tree_depth() {
    let action_row = popup_action(true, 0);
    let repository = popup_repository(true, 0);
    assert_eq!(action_row.tree_depth(), None);
    assert_eq!(repository.tree_depth(), None);
    assert_eq!(action_row.node_id(), None);
    assert_eq!(repository.node_id(), None);
    assert!(!action_row.is_tree_container());
    assert!(!repository.is_tree_container());
}

#[test]
fn section_and_folder_rows_are_containers_with_node_ids() {
    let section = section_row(SectionKind::Tags, false);
    let folder = folder_row(SectionKind::Tags, "release/v1", 1, true);
    assert!(section.is_tree_container());
    assert!(folder.is_tree_container());
    assert_eq!(section.tree_depth(), Some(0));
    assert_eq!(folder.tree_depth(), Some(1));
    assert_eq!(section.node_id().as_deref(), Some("section:Tags"));
    assert_eq!(folder.node_id().as_deref(), Some("folder:Tags:release/v1"));
    assert_eq!(section.is_expanded(), Some(false));
    assert_eq!(folder.is_expanded(), Some(true));
}

#[test]
fn ref_row_is_leaf_but_selectable() {
    let reference = popup_ref(SectionKind::Local, "main", 2, 0);
    assert!(reference.is_selectable());
    assert!(reference.is_selectable_while_filtering());
    assert!(!reference.is_tree_container());
    assert_eq!(reference.tree_depth(), Some(2));
    assert_eq!(reference.node_id(), None);
    assert_eq!(reference.is_expanded(), None);
}

#[test]
fn selectable_while_filtering_depends_on_match_flag() {
    assert!(popup_action(true, 10).is_selectable_while_filtering());
    assert!(!popup_action(false, 10).is_selectable_while_filtering());
    assert!(popup_repository(true, 10).is_selectable_while_filtering());
    assert!(!popup_repository(false, 10).is_selectable_while_filtering());
    assert!(!section_row(SectionKind::Local, true).is_selectable_while_filtering());
    assert!(!folder_row(SectionKind::Local, "f", 1, true).is_selectable_while_filtering());
}

#[test]
fn match_rank_reports_priority_and_score_for_matched_rows() {
    assert_eq!(match_rank(&popup_action(true, 5)), Some((0, 5)));
    assert_eq!(match_rank(&popup_repository(true, 7)), Some((1, 7)));
    assert_eq!(
        match_rank(&popup_ref(SectionKind::Recent, "a", 1, 3)),
        Some((2, 3))
    );
    assert_eq!(
        match_rank(&popup_ref(SectionKind::Local, "a", 1, 3)),
        Some((3, 3))
    );
    assert_eq!(
        match_rank(&popup_ref(SectionKind::Remote, "a", 1, 3)),
        Some((4, 3))
    );
    assert_eq!(
        match_rank(&popup_ref(SectionKind::Tags, "a", 1, 3)),
        Some((5, 3))
    );
}

#[test]
fn match_rank_ignores_unmatched_and_non_matchable_rows() {
    assert_eq!(match_rank(&popup_action(false, 100)), None);
    assert_eq!(match_rank(&popup_repository(false, 100)), None);
    assert_eq!(match_rank(&PopupRow::Separator), None);
    assert_eq!(match_rank(&section_row(SectionKind::Local, true)), None);
    assert_eq!(
        match_rank(&folder_row(SectionKind::Local, "f", 1, true)),
        None
    );
}

#[test]
fn best_match_prefers_priority_bands_over_score() {
    let rows = vec![
        popup_ref(SectionKind::Tags, "tag", 1, i64::MAX),
        popup_ref(SectionKind::Remote, "remote", 1, i64::MAX),
        popup_ref(SectionKind::Local, "local", 1, i64::MAX),
        popup_ref(SectionKind::Recent, "recent", 1, i64::MAX),
        popup_repository(true, i64::MAX),
        popup_action(true, i64::MAX),
    ];
    assert_eq!(best_match(&rows), Some(5));
}

#[test]
fn best_match_ignores_unmatched_actions_and_repositories() {
    let rows = vec![
        popup_action(false, 100),
        popup_repository(false, 100),
        popup_ref(SectionKind::Tags, "tag", 1, -5),
    ];
    assert_eq!(best_match(&rows), Some(2));
}

#[test]
fn best_match_with_all_ignored_rows_is_none() {
    let rows = vec![
        PopupRow::Separator,
        section_row(SectionKind::Local, true),
        folder_row(SectionKind::Local, "f", 1, true),
        popup_action(false, 0),
        popup_repository(false, 0),
    ];
    assert_eq!(best_match(&rows), None);
}

#[test]
fn best_match_keeps_first_on_equal_priority_and_score() {
    let rows = vec![
        popup_ref(SectionKind::Local, "first", 1, 10),
        popup_ref(SectionKind::Local, "second", 1, 10),
        popup_ref(SectionKind::Local, "third", 1, 9),
    ];
    assert_eq!(best_match(&rows), Some(0));
}

#[test]
fn best_match_prefers_higher_score_within_same_band() {
    let rows = vec![
        popup_ref(SectionKind::Local, "low", 1, 10),
        popup_ref(SectionKind::Local, "high", 1, 20),
    ];
    assert_eq!(best_match(&rows), Some(1));
}

#[test]
fn best_match_handles_negative_scores_in_matched_bands() {
    let rows = vec![
        popup_ref(SectionKind::Local, "a", 1, -100),
        popup_ref(SectionKind::Local, "b", 1, -10),
    ];
    assert_eq!(best_match(&rows), Some(1));
}

#[test]
fn first_selectable_returns_first_non_separator() {
    let rows = vec![
        PopupRow::Separator,
        PopupRow::Separator,
        section_row(SectionKind::Local, false),
        popup_action(true, 0),
    ];
    assert_eq!(first_selectable(&rows), Some(2));
}

#[test]
fn first_selectable_ignores_separator_only_rows() {
    assert_eq!(first_selectable(&[PopupRow::Separator]), None);
    assert_eq!(first_selectable(&[]), None);
}

#[test]
fn position_of_key_finds_section_folder_action_and_repository() {
    let rows = vec![
        PopupRow::Separator,
        popup_action(true, 0),
        popup_repository(true, 0),
        section_row(SectionKind::Remote, true),
        folder_row(SectionKind::Remote, "origin", 1, true),
        popup_ref(SectionKind::Remote, "origin/main", 2, 0),
    ];
    assert_eq!(
        position_of_key(&rows, &RowKey::Action(TopActionKind::Commit)),
        Some(1)
    );
    assert_eq!(
        position_of_key(&rows, &RowKey::Repository(RepositoryId(0))),
        Some(2)
    );
    assert_eq!(
        position_of_key(&rows, &RowKey::Section(SectionKind::Remote)),
        Some(3)
    );
    assert_eq!(
        position_of_key(
            &rows,
            &RowKey::Folder(SectionKind::Remote, SharedString::new_static("origin"))
        ),
        Some(4)
    );
    assert_eq!(
        position_of_key(
            &rows,
            &RowKey::Ref(SectionKind::Remote, RefTarget::local("origin/main"))
        ),
        Some(5)
    );
}

#[test]
fn position_of_key_returns_none_for_missing_key() {
    let rows = vec![popup_ref(SectionKind::Local, "main", 1, 0)];
    assert_eq!(
        position_of_key(
            &rows,
            &RowKey::Ref(SectionKind::Local, RefTarget::local("dev"))
        ),
        None
    );
    assert_eq!(
        position_of_key(
            &rows,
            &RowKey::Ref(SectionKind::Recent, RefTarget::local("main"))
        ),
        None
    );
}

#[test]
fn position_of_local_branch_skips_remote_and_tag_rows() {
    let rows = vec![
        PopupRow::Ref(RefEntry {
            row: RefRow {
                target: RefTarget::remote("origin/main"),
                ..ref_row_value(SectionKind::Local, "origin/main", 1, 0)
            },
            menu_handle: PopoverMenuHandle::default(),
        }),
        PopupRow::Ref(RefEntry {
            row: RefRow {
                target: RefTarget::tag("main"),
                ..ref_row_value(SectionKind::Local, "main", 1, 0)
            },
            menu_handle: PopoverMenuHandle::default(),
        }),
        popup_ref(SectionKind::Local, "main", 1, 0),
    ];
    assert_eq!(position_of_local_branch(&rows, "main"), Some(2));
    assert_eq!(position_of_local_branch(&rows, "dev"), None);
}

#[test]
fn position_of_current_branch_ignores_current_tag() {
    let mut row = ref_row_value(SectionKind::Tags, "v1", 1, 0);
    row.target = RefTarget::tag("v1");
    row.is_current = true;
    let rows = vec![PopupRow::Ref(RefEntry {
        row,
        menu_handle: PopoverMenuHandle::default(),
    })];
    assert_eq!(position_of_current_branch(&rows), None);
}

#[test]
fn position_of_current_branch_accepts_remote_current_row() {
    let mut row = ref_row_value(SectionKind::Remote, "origin/main", 1, 0);
    row.target = RefTarget::remote("origin/main");
    row.is_current = true;
    let rows = vec![PopupRow::Ref(RefEntry {
        row,
        menu_handle: PopoverMenuHandle::default(),
    })];
    assert_eq!(position_of_current_branch(&rows), Some(0));
}

#[test]
fn parent_index_finds_nearest_container_at_previous_depth() {
    let rows = vec![
        section_row(SectionKind::Local, true),
        folder_row(SectionKind::Local, "feature", 1, true),
        folder_row(SectionKind::Local, "feature/logic", 2, true),
        popup_ref(SectionKind::Local, "feature/logic/leaf", 3, 0),
    ];
    assert_eq!(parent_index(&rows, 0), None);
    assert_eq!(parent_index(&rows, 1), Some(0));
    assert_eq!(parent_index(&rows, 2), Some(1));
    assert_eq!(parent_index(&rows, 3), Some(2));
}

#[test]
fn parent_index_returns_none_for_depth_zero_ref_or_missing_index() {
    let rows = vec![popup_ref(SectionKind::Local, "root", 0, 0)];
    assert_eq!(parent_index(&rows, 0), None);
    assert_eq!(parent_index(&rows, 5), None);
}

#[test]
fn parent_index_skips_non_container_rows() {
    let rows = vec![
        popup_action(true, 0),
        section_row(SectionKind::Local, true),
        popup_ref(SectionKind::Local, "main", 1, 0),
    ];
    assert_eq!(parent_index(&rows, 2), Some(1));
}

#[test]
fn first_child_index_requires_next_row_at_one_deeper_depth() {
    let rows = vec![
        section_row(SectionKind::Local, true),
        folder_row(SectionKind::Local, "feature", 1, true),
        popup_ref(SectionKind::Local, "feature/x", 2, 0),
        section_row(SectionKind::Remote, true),
    ];
    assert_eq!(first_child_index(&rows, 0), Some(1));
    assert_eq!(first_child_index(&rows, 1), Some(2));
    assert_eq!(first_child_index(&rows, 2), None);
    assert_eq!(first_child_index(&rows, 3), None);
}

#[test]
fn first_child_index_returns_none_for_non_container() {
    let rows = vec![
        popup_ref(SectionKind::Local, "main", 1, 0),
        popup_ref(SectionKind::Local, "dev", 2, 0),
    ];
    assert_eq!(first_child_index(&rows, 0), None);
    assert_eq!(first_child_index(&rows, 1), None);
    assert_eq!(first_child_index(&rows, 9), None);
}

#[test]
fn unfiltered_action_rows_keep_separators_and_match_flag() {
    let items = vec![
        action_item(TopActionKind::Commit, "Commit…"),
        TopActionItem::Separator,
        action_item(TopActionKind::Push, "Push…"),
    ];
    let rows = unfiltered_action_rows(&items, false);
    assert_eq!(kinds(&rows), vec!["action", "separator", "action"]);
    assert!(rows.iter().all(|row| match row {
        PopupRow::Action {
            matched,
            highlight_positions,
            score,
            ..
        } => !*matched && highlight_positions.is_empty() && *score == 0,
        PopupRow::Separator => true,
        _ => false,
    }));
}

#[test]
fn unfiltered_action_rows_can_mark_actions_matched() {
    let items = vec![action_item(TopActionKind::Commit, "Commit…")];
    let rows = unfiltered_action_rows(&items, true);
    assert!(matches!(rows[0], PopupRow::Action { matched: true, .. }));
}

#[test]
fn unfiltered_repository_rows_preserve_choices() {
    let repos = choices(&["one", "two"]);
    let rows = unfiltered_repository_rows(&repos, false);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| match row {
        PopupRow::Repository(row) => {
            !row.matched && row.highlight_positions.is_empty() && row.score == 0
        }
        _ => false,
    }));
}

#[test]
fn build_popup_rows_retains_unrelated_deployed_free_handles() {
    let mut handles = HashMap::default();
    build(
        BuildArgs {
            tree_rows: vec![tree_ref(SectionKind::Local, "main")],
            ..BuildArgs::default()
        },
        &mut handles,
    );
    assert_eq!(handles.len(), 1);
    build(
        BuildArgs {
            query: "zzz",
            tree_rows: Vec::new(),
            ..BuildArgs::default()
        },
        &mut handles,
    );
    assert!(handles.is_empty());
}

#[test]
fn build_popup_rows_query_matches_repository_name_with_score_not_zero() {
    let repos = choices(&["feature-repo", "other"]);
    let rows = build_plain(BuildArgs {
        query: "feature",
        repositories: &repos,
        ..BuildArgs::default()
    });
    let scores: Vec<i64> = rows
        .iter()
        .filter_map(|row| match row {
            PopupRow::Repository(row) => Some(row.score),
            _ => None,
        })
        .collect();
    assert_eq!(scores.len(), 1);
    assert!(scores[0] > 0);
}

#[test]
fn build_popup_rows_actions_only_with_query_and_toggle_off_is_empty() {
    let items = vec![action_item(TopActionKind::Commit, "Commit…")];
    let rows = build_plain(BuildArgs {
        query: "com",
        show_actions: false,
        top_actions: &items,
        ..BuildArgs::default()
    });
    assert!(rows.is_empty());
}

#[test]
fn build_popup_rows_no_toggle_groups_but_tree_match_still_shows_unfiltered_actions() {
    let items = vec![action_item(TopActionKind::Commit, "Commit…")];
    let repos = choices(&["alpha", "beta"]);
    let rows = build_plain(BuildArgs {
        query: "main",
        show_actions: false,
        show_repositories: false,
        top_actions: &items,
        repositories: &repos,
        tree_rows: vec![tree_ref(SectionKind::Local, "main")],
    });
    assert_eq!(
        kinds(&rows),
        vec![
            "action",
            "separator",
            "repository",
            "repository",
            "separator",
            "ref"
        ]
    );
}

#[test]
fn several_repositories_without_search_filters_repository_names() {
    let repos = choices(&["alpha", "beta"]);
    let rows = build_plain(BuildArgs {
        query: "beta",
        repositories: &repos,
        show_repositories: false,
        ..BuildArgs::default()
    });
    assert!(rows.is_empty());
}

#[test]
fn tree_row_menu_handle_keys_use_section_and_target() {
    let tree_rows = vec![
        tree_ref(SectionKind::Recent, "main"),
        tree_ref(SectionKind::Local, "feature/x"),
        tree_ref(SectionKind::Tags, "v1"),
    ];
    let mut handles = HashSet::default();
    let mut _menu_handles = HashMap::default();
    let rows = build(
        BuildArgs {
            tree_rows,
            ..BuildArgs::default()
        },
        &mut _menu_handles,
    );
    for row in &rows {
        if let PopupRow::Ref(entry) = row {
            handles.insert((entry.row.section, entry.row.target.clone()));
        }
    }
    assert_eq!(handles.len(), 3);
    assert_eq!(_menu_handles.len(), 3);
}

#[test]
fn popup_row_key_for_ref_target_distinguishes_kinds() {
    let local = popup_ref(SectionKind::Local, "main", 1, 0);
    let mut remote_row = ref_row_value(SectionKind::Local, "main", 1, 0);
    remote_row.target = RefTarget::remote("main");
    let remote = PopupRow::Ref(RefEntry {
        row: remote_row,
        menu_handle: PopoverMenuHandle::default(),
    });
    assert_ne!(local.key(), remote.key());
}

#[test]
fn build_rows_with_action_separators_keeps_them_only_when_actions_present() {
    let items = vec![
        action_item(TopActionKind::Commit, "Commit…"),
        TopActionItem::Separator,
    ];
    let rows = build_plain(BuildArgs {
        top_actions: &items,
        ..BuildArgs::default()
    });
    assert_eq!(kinds(&rows), vec!["action", "separator"]);
}
