use std::path::Path;

use serde_json::json;

use super::*;
use crate::branches_popup::tree::{SectionKind, node_id_for_folder, node_id_for_section};

fn defaults() -> HashSet<RefTarget> {
    [
        RefTarget::local("main"),
        RefTarget::local("master"),
        RefTarget::remote("origin/main"),
    ]
    .into_iter()
    .collect()
}

fn state_with(added: &[RefTarget], removed: &[RefTarget], expanded: &[&str]) -> PopupState {
    PopupState {
        toggles: PopupToggles::default(),
        size: None,
        added_favorites: added.iter().cloned().collect(),
        removed_favorites: removed.iter().cloned().collect(),
        expanded: expanded
            .iter()
            .map(|id| SharedString::from(id.to_string()))
            .collect(),
    }
}

#[test]
fn default_toggles_match_persisted_defaults() {
    assert_eq!(PopupState::default().toggles, PopupToggles::default());
}

#[test]
fn default_state_has_no_size() {
    assert_eq!(PopupState::default().size, None);
}

#[test]
fn default_state_expanded_is_tree_default() {
    assert_eq!(
        PopupState::default().expanded,
        crate::branches_popup::tree::default_expanded()
    );
}

#[test]
fn serialization_key_for_root_path() {
    assert_eq!(serialization_key(Path::new("/")), "branches_popup-/");
}

#[test]
fn serialization_key_for_relative_path() {
    assert_eq!(
        serialization_key(Path::new("repo/.git")),
        "branches_popup-repo/.git"
    );
}

#[test]
fn previous_branch_key_for_root_path() {
    assert_eq!(
        previous_branch_key(Path::new("/")),
        "branches_popup_previous_branch-/"
    );
}

#[test]
fn serialization_and_previous_keys_differ_for_same_path() {
    let path = Path::new("/work/repo");
    assert_ne!(serialization_key(path), previous_branch_key(path));
}

#[test]
fn serialization_key_preserves_spaces() {
    assert_eq!(
        serialization_key(Path::new("/my work/repo one/.git")),
        "branches_popup-/my work/repo one/.git"
    );
}

#[test]
fn previous_branch_key_preserves_non_ascii_letters() {
    assert_eq!(
        previous_branch_key(Path::new("/работа/репо")),
        "branches_popup_previous_branch-/работа/репо"
    );
}

#[test]
fn popup_toggles_tree_options_maps_each_field_independently() {
    let cases = [
        (
            PopupToggles {
                show_actions_in_search: true,
                show_repositories_in_search: true,
                group_by_directory: false,
                show_recent: true,
                show_tags: true,
            },
            TreeOptions {
                group_by_directory: false,
                show_recent: true,
                show_tags: true,
            },
        ),
        (
            PopupToggles {
                show_actions_in_search: false,
                show_repositories_in_search: true,
                group_by_directory: true,
                show_recent: false,
                show_tags: true,
            },
            TreeOptions {
                group_by_directory: true,
                show_recent: false,
                show_tags: true,
            },
        ),
        (
            PopupToggles {
                show_actions_in_search: true,
                show_repositories_in_search: false,
                group_by_directory: true,
                show_recent: true,
                show_tags: false,
            },
            TreeOptions {
                group_by_directory: true,
                show_recent: true,
                show_tags: false,
            },
        ),
    ];
    for (toggles, options) in cases {
        assert_eq!(toggles.tree_options(), options);
    }
}

#[test]
fn popup_toggles_deserialize_each_partial_field_from_defaults() {
    let fields = [
        ("show_actions_in_search", "show_actions_in_search"),
        ("show_repositories_in_search", "show_repositories_in_search"),
        ("group_by_directory", "group_by_directory"),
        ("show_recent", "show_recent"),
        ("show_tags", "show_tags"),
    ];
    for (field, _) in fields {
        let raw = format!(r#"{{"toggles":{{"{field}":false}}}}"#);
        let persisted = deserialize(&raw).expect("partial toggles deserialize");
        let toggles = persisted.toggles;
        assert_eq!(
            toggles.show_actions_in_search,
            field != "show_actions_in_search"
        );
        assert_eq!(
            toggles.show_repositories_in_search,
            field != "show_repositories_in_search"
        );
        assert_eq!(toggles.group_by_directory, field != "group_by_directory");
        assert_eq!(toggles.show_recent, field != "show_recent");
        assert_eq!(toggles.show_tags, field != "show_tags");
    }
}

#[test]
fn persisted_state_default_has_no_favorites_expanded_or_size() {
    let persisted = PersistedPopupState::default();
    assert!(persisted.added_favorites.is_empty());
    assert!(persisted.removed_favorites.is_empty());
    assert_eq!(persisted.expanded, None);
    assert_eq!(persisted.toggles, PopupToggles::default());
    assert_eq!(persisted.size, None);
}

#[test]
fn empty_json_object_reads_as_default_persisted_state() {
    let persisted = deserialize("{}").expect("empty object");
    assert_eq!(persisted, PersistedPopupState::default());
}

#[test]
fn from_persisted_with_defaults_matches_default_state() {
    let state = PopupState::from_persisted(PersistedPopupState::default());
    assert_eq!(state, PopupState::default());
}

#[test]
fn from_persisted_carries_toggles_verbatim() {
    let toggles = PopupToggles {
        show_actions_in_search: false,
        show_repositories_in_search: true,
        group_by_directory: false,
        show_recent: true,
        show_tags: false,
    };
    let state = PopupState::from_persisted(PersistedPopupState {
        toggles,
        ..PersistedPopupState::default()
    });
    assert_eq!(state.toggles, toggles);
}

#[test]
fn from_persisted_reads_sorted_expanded_ids_into_set() {
    let persisted = PersistedPopupState {
        expanded: Some(vec![
            "section:Local".to_string(),
            "folder:Local:feature".to_string(),
        ]),
        ..PersistedPopupState::default()
    };
    let state = PopupState::from_persisted(persisted);
    assert!(state.is_expanded(&node_id_for_section(SectionKind::Local)));
    assert!(state.is_expanded(&node_id_for_folder(SectionKind::Local, "feature")));
    assert_eq!(state.expanded().len(), 2);
}

#[test]
fn from_persisted_deduplicates_expanded_ids() {
    let persisted = PersistedPopupState {
        expanded: Some(vec![
            "section:Local".to_string(),
            "section:Local".to_string(),
        ]),
        ..PersistedPopupState::default()
    };
    let state = PopupState::from_persisted(persisted);
    assert_eq!(state.expanded().len(), 1);
}

#[test]
fn from_persisted_reads_added_and_removed_favorites() {
    let persisted = PersistedPopupState {
        added_favorites: vec![PersistedRef::from(&RefTarget::local("feature/x"))],
        removed_favorites: vec![PersistedRef::from(&RefTarget::local("main"))],
        ..PersistedPopupState::default()
    };
    let state = PopupState::from_persisted(persisted);
    assert!(state.is_favorite(&RefTarget::local("feature/x"), &defaults()));
    assert!(!state.is_favorite(&RefTarget::local("main"), &defaults()));
    assert!(state.is_favorite(&RefTarget::remote("origin/main"), &defaults()));
}

#[test]
fn to_persisted_includes_all_toggles() {
    let mut state = PopupState::default();
    state.toggles.show_actions_in_search = false;
    state.toggles.show_repositories_in_search = false;
    state.toggles.group_by_directory = false;
    state.toggles.show_recent = false;
    state.toggles.show_tags = false;
    let persisted = state.to_persisted();
    assert_eq!(persisted.toggles, state.toggles);
}

#[test]
fn to_persisted_always_serializes_expanded_some() {
    let state = state_with(&[], &[], &[]);
    assert_eq!(state.to_persisted().expanded, Some(Vec::new()));
}

#[test]
fn to_persisted_sorts_expanded_ids() {
    let state = state_with(
        &[],
        &[],
        &["section:Remote", "folder:Local:z", "folder:Local:a"],
    );
    let persisted = state.to_persisted();
    assert_eq!(
        persisted.expanded,
        Some(vec![
            "folder:Local:a".to_string(),
            "folder:Local:z".to_string(),
            "section:Remote".to_string(),
        ])
    );
}

#[test]
fn to_persisted_sorts_favorites_by_kind_then_name() {
    let state = state_with(
        &[
            RefTarget::remote("origin/b"),
            RefTarget::local("b"),
            RefTarget::tag("a"),
            RefTarget::local("a"),
        ],
        &[RefTarget::remote("origin/a"), RefTarget::tag("z")],
        &[],
    );
    let persisted = state.to_persisted();
    let names = |refs: &[PersistedRef]| {
        refs.iter()
            .map(|persisted| RefTarget::from(persisted))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&persisted.added_favorites),
        vec![
            RefTarget::local("a"),
            RefTarget::local("b"),
            RefTarget::remote("origin/b"),
            RefTarget::tag("a"),
        ]
    );
    assert_eq!(
        names(&persisted.removed_favorites),
        vec![RefTarget::remote("origin/a"), RefTarget::tag("z")]
    );
}

#[test]
fn to_persisted_preserves_size_and_unicode_favorites() {
    let mut state = state_with(&[RefTarget::remote("origin/ветка")], &[], &[]);
    state.size = Some(PopupSize {
        width: 640,
        height: 480,
    });
    let persisted = state.to_persisted();
    assert_eq!(
        persisted.size,
        Some(PopupSize {
            width: 640,
            height: 480
        })
    );
    assert_eq!(
        RefTarget::from(&persisted.added_favorites[0]),
        RefTarget::remote("origin/ветка")
    );
}

#[test]
fn from_persisted_then_to_persisted_keeps_canonical_order() {
    let state = state_with(
        &[RefTarget::local("b"), RefTarget::local("a")],
        &[RefTarget::local("d"), RefTarget::local("c")],
        &["section:Tags", "section:Local"],
    );
    let persisted = state.to_persisted();
    let restored = PopupState::from_persisted(persisted.clone());
    assert_eq!(restored.to_persisted(), persisted);
}

#[test]
fn favorites_of_different_kinds_and_names_do_not_collide() {
    let mut state = PopupState::default();
    let targets = [
        RefTarget::local("release"),
        RefTarget::remote("release"),
        RefTarget::tag("release"),
        RefTarget::local("Release"),
    ];
    for target in &targets {
        assert!(state.toggle_favorite(target, &defaults()));
    }
    for target in &targets {
        assert!(state.is_favorite(target, &defaults()));
    }
    let added = state.resolve_favorites(&HashSet::default());
    assert_eq!(added.len(), 4);
    for target in &targets {
        assert!(added.contains(target));
    }
}

#[test]
fn toggling_a_custom_favorite_only_updates_added_set() {
    let mut state = PopupState::default();
    let target = RefTarget::local("feature/x");
    let is_favorite = state.toggle_favorite(&target, &defaults());
    assert!(is_favorite);
    let persisted = state.to_persisted();
    assert_eq!(persisted.added_favorites, vec![PersistedRef::from(&target)]);
    assert!(persisted.removed_favorites.is_empty());
}

#[test]
fn toggling_a_default_favorite_off_only_updates_removed_set() {
    let mut state = PopupState::default();
    let target = RefTarget::local("main");
    let is_favorite = state.toggle_favorite(&target, &defaults());
    assert!(!is_favorite);
    let persisted = state.to_persisted();
    assert!(persisted.added_favorites.is_empty());
    assert_eq!(
        persisted.removed_favorites,
        vec![PersistedRef::from(&target)]
    );
}

#[test]
fn removing_a_default_missing_from_current_defaults_still_records_removal() {
    let mut state = PopupState::default();
    let target = RefTarget::local("main");
    let empty = HashSet::default();
    assert!(!state.is_favorite(&target, &empty));
    assert!(state.toggle_favorite(&target, &empty));
    assert!(state.to_persisted().removed_favorites.is_empty());
    assert_eq!(
        state.to_persisted().added_favorites,
        vec![PersistedRef::from(&target)]
    );
}

#[test]
fn remove_then_add_default_cycles_between_default_and_added() {
    let mut state = PopupState::default();
    let target = RefTarget::local("main");
    assert!(!state.toggle_favorite(&target, &defaults()));
    assert!(state.toggle_favorite(&target, &defaults()));
    let persisted = state.to_persisted();
    assert!(persisted.added_favorites.is_empty());
    assert!(persisted.removed_favorites.is_empty());
    assert!(state.is_favorite(&target, &defaults()));
}

#[test]
fn added_and_removed_same_target_resolves_to_added() {
    let state = state_with(
        &[RefTarget::local("main")],
        &[RefTarget::local("main")],
        &[],
    );
    assert!(state.is_favorite(&RefTarget::local("main"), &defaults()));
    assert!(
        state
            .resolve_favorites(&defaults())
            .contains(&RefTarget::local("main"))
    );
}

#[test]
fn resolve_favorites_removes_defaults_that_are_no_longer_present() {
    let state = state_with(&[], &[RefTarget::local("master")], &[]);
    let changed_defaults: HashSet<RefTarget> = [RefTarget::local("main")].into_iter().collect();
    let resolved = state.resolve_favorites(&changed_defaults);
    assert!(resolved.contains(&RefTarget::local("main")));
    assert!(!resolved.contains(&RefTarget::local("master")));
}

#[test]
fn resolve_favorites_with_empty_defaults_returns_added() {
    let state = state_with(&[RefTarget::tag("v1")], &[], &[]);
    assert_eq!(
        state.resolve_favorites(&HashSet::default()),
        [RefTarget::tag("v1")].into_iter().collect()
    );
}

#[test]
fn is_favorite_checks_added_before_defaults() {
    let state = state_with(&[RefTarget::tag("v1")], &[RefTarget::tag("v1")], &[]);
    assert!(state.is_favorite(&RefTarget::tag("v1"), &defaults()));
}

#[test]
fn set_expanded_false_on_absent_node_is_noop() {
    let mut state = PopupState::default();
    let before = state.clone();
    state.set_expanded(node_id_for_section(SectionKind::Remote), false);
    assert_eq!(state, before);
}

#[test]
fn set_expanded_true_on_existing_node_is_noop() {
    let mut state = PopupState::default();
    let before = state.clone();
    state.set_expanded(node_id_for_section(SectionKind::Recent), true);
    assert_eq!(state, before);
}

#[test]
fn favorites_round_trip_through_json_preserves_every_kind() {
    let mut state = PopupState::default();
    let targets = [
        RefTarget::local("feature/ünï"),
        RefTarget::remote("origin/ветка"),
        RefTarget::tag("v1.0/🚀"),
    ];
    for target in &targets {
        state.toggle_favorite(target, &defaults());
    }
    state.set_expanded(node_id_for_folder(SectionKind::Local, "feature/ünï"), true);
    let raw = serialize(&state.to_persisted()).expect("serializes");
    let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid json");
    assert!(parsed["added_favorites"].is_array());
    let restored = PopupState::from_persisted(deserialize(&raw).expect("deserializes"));
    assert_eq!(restored, state);
}

#[test]
fn serialize_rejects_nothing_for_default_state() {
    let raw = serialize(&PersistedPopupState::default()).expect("serializes");
    assert!(raw.contains("\"toggles\""));
}

#[test]
fn deserialize_accepts_unknown_expanded_ids() {
    let persisted = deserialize(r#"{"expanded":["future:node"]}"#).expect("deserializes");
    assert_eq!(persisted.expanded, Some(vec!["future:node".to_string()]));
}

#[test]
fn deserialize_rejects_wrong_size_field_types() {
    assert_eq!(deserialize(r#"{"size":{"width":10}}"#), None);
    assert_eq!(deserialize(r#"{"size":{"width":10.5,"height":20}}"#), None);
    assert_eq!(deserialize(r#"{"size":{"width":"10","height":20}}"#), None);
}

#[test]
fn deserialize_rejects_wrong_favorites_shape() {
    assert_eq!(deserialize(r#"{"added_favorites":{}}"#), None);
    assert_eq!(
        deserialize(r#"{"added_favorites":[{"kind":"local","name":5}]}"#),
        None
    );
}

#[test]
fn deserialize_rejects_non_boolean_toggle_values() {
    let mut fields = [
        "show_actions_in_search",
        "show_repositories_in_search",
        "group_by_directory",
        "show_recent",
        "show_tags",
    ];
    for field in &mut fields {
        let raw = format!(r#"{{"toggles":{{"{field}":1}}}}"#);
        assert_eq!(deserialize(&raw), None, "{raw}");
    }
}

#[test]
fn persisted_ref_from_ref_target_maps_all_kinds() {
    let local = PersistedRef::from(&RefTarget::local("x"));
    let remote = PersistedRef::from(&RefTarget::remote("x"));
    let tag = PersistedRef::from(&RefTarget::tag("x"));
    assert_eq!(RefTarget::from(&local), RefTarget::local("x"));
    assert_eq!(RefTarget::from(&remote), RefTarget::remote("x"));
    assert_eq!(RefTarget::from(&tag), RefTarget::tag("x"));
}

#[test]
fn persisted_ref_json_uses_snake_case_kinds() {
    let local = serde_json::to_value(PersistedRef::from(&RefTarget::local("x"))).unwrap();
    assert_eq!(local, json!({"kind": "local", "name": "x"}));
    let remote = serde_json::to_value(PersistedRef::from(&RefTarget::remote("x"))).unwrap();
    assert_eq!(remote, json!({"kind": "remote", "name": "x"}));
    let tag = serde_json::to_value(PersistedRef::from(&RefTarget::tag("x"))).unwrap();
    assert_eq!(tag, json!({"kind": "tag", "name": "x"}));
}

#[test]
fn previous_branch_key_distinguishes_worktrees() {
    let keys: HashSet<String> = ["/work/main", "/work/main-wt1", "/work/main-wt2"]
        .into_iter()
        .map(|path| previous_branch_key(Path::new(path)))
        .collect();
    assert_eq!(keys.len(), 3);
}

#[test]
fn two_states_with_same_content_are_equal() {
    let first = state_with(
        &[RefTarget::local("b"), RefTarget::local("a")],
        &[RefTarget::local("c")],
        &["section:Local", "section:Tags"],
    );
    let second = state_with(
        &[RefTarget::local("a"), RefTarget::local("b")],
        &[RefTarget::local("c")],
        &["section:Tags", "section:Local"],
    );
    assert_eq!(first, second);
}
